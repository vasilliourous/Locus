#!/usr/bin/env node
// R13 — the override flag's lifecycle: setter, reader, clearer, in both directions.
//
// WHY THIS EXISTS
//
// The release eviction is the one feature where BOTH failure directions are
// defects, and neither is visible to a test that only checks the state label:
//
//   * ALERTS FOREVER — `force_state`/`evict_requested_at` set, the situation
//     resolved, and the probe still flags "Override active" on every run. An
//     operator learns to ignore the alert, which is how a real one is missed.
//   * LOSES THE ALERT — the fields cleared (or never set) while the override is
//     still in force, so the probe reports a healthy code that is actually
//     pinned. The release "worked" and nothing shows it.
//
// `state-matrix.js` (§67) proves the resulting LABEL. This proves the FIELDS and
// the probe's own predicate, by driving the REAL handlers and evaluating the
// probe's REAL `hasOverride` expression against the row they leave behind. A
// label can be right while the flag is wrong, and that was the C5 lesson.
//
// WHAT IT DOES NOT PROVE: that the deployed hub runs this code (§17 is that
// check) or that a device obeys. Those are Tier B.
//
// Run: node server/scripts/flag-lifecycle.js

'use strict'

const fs = require('node:fs')
const path = require('node:path')

const REPO = path.resolve(__dirname, '..', '..')
const HOOK = path.join(REPO, 'server', 'pb_hooks', 'admin_console.pb.js')
const PROBE = path.join(REPO, 'server', 'pb_hooks', 'session_probe.pb.js')
const src = fs.readFileSync(HOOK, 'utf8')
const probeSrc = fs.readFileSync(PROBE, 'utf8')

const results = []
const ok = (m) => results.push(`  OK  ${m}`)
const bad = (m) => results.push(`  BAD ${m}`)

/** Lift `function name(...) { ... }`, braces balanced. */
function grabFunction(body, name) {
  const start = body.indexOf(`function ${name}(`)
  if (start < 0) throw new Error(`no function ${name}`)
  let depth = 0
  for (let k = body.indexOf('{', start); k < body.length; k++) {
    if (body[k] === '{') depth++
    else if (body[k] === '}') {
      depth--
      if (depth === 0) return body.slice(start, k + 1)
    }
  }
  throw new Error(`unbalanced braces in ${name}`)
}

/** Lift `if (action === "x") { ... }`. */
function grabAction(body, action) {
  const marker = action === 'codes.unsuspend' ? 'codes.suspend' : action
  const start = body.indexOf(`if (action === "${marker}"`)
  if (start < 0) throw new Error(`no branch for ${action}`)
  const open = body.indexOf('{', start)
  let depth = 0
  for (let k = open; k < body.length; k++) {
    if (body[k] === '{') depth++
    else if (body[k] === '}') {
      depth--
      if (depth === 0) return body.slice(open, k + 1)
    }
  }
  throw new Error(`unbalanced braces in ${action}`)
}

// ── The probe's own predicate, lifted so the test cannot restate it ──────────
const hasOverrideLine = probeSrc.match(/var hasOverride = ([^;]+);/)
if (!hasOverrideLine) throw new Error('the probe no longer defines hasOverride — this harness is blind')
const hasOverrideExpr = hasOverrideLine[1]
const hasOverride = (row) =>
  // eslint-disable-next-line no-new-func
  new Function('forceState', 'evictAt', `return (${hasOverrideExpr})`)(
    String(row.force_state || '').trim(),
    String(row.evict_requested_at || '').trim(),
  )

// ── Stub PocketBase (the same minimal shape state-matrix.js uses) ────────────
const NOW = Date.now()
class StubRecord {
  constructor(fields) {
    this.fields = { ...fields }
    this.kind = 'codes'
  }
  get(k) {
    return Object.prototype.hasOwnProperty.call(this.fields, k) ? this.fields[k] : null
  }
  getString(k) {
    const v = this.fields[k]
    return v === null || v === undefined ? '' : String(v)
  }
  getBool(k) {
    return !!this.fields[k]
  }
  set(k, v) {
    this.fields[k] = v
  }
  // Mirror PocketBase 0.22.21 EXACTLY: the field list is `collection.schema`
  // with `getFieldByName`, and there is NO `collection.fields` property (that
  // name arrived in 0.23). This fidelity is the point: the previous stub
  // answered `fields.getByName`, so `setIfPresent` passed HERE while writing
  // nothing on the real hub -- `codes.release` recorded its audit row and left
  // `force_state`/`evict_requested_at` empty, so no device was ever evicted.
  // Found live 2026-11-29. A stub that does not match the runtime cannot catch a
  // runtime bug.
  collection() {
    return {
      name: 'codes',
      schema: {
        getFieldByName: (name) => ({ name }),
      },
    }
  }
}
function world(fields) {
  const row = new StubRecord(fields)
  const audit = []
  const dao = {
    findFirstRecordByData: (coll) => {
      if (coll === 'codes') return row
      throw new Error('no rows in result set')
    },
    findRecordById: () => row,
    findFirstRecordByFilter: () => {
      throw new Error('no rows in result set')
    },
    findCollectionByNameOrId: (name) => ({ name }),
    findRecordsByExpr: (name) => (name === 'codes' ? [row] : []),
    saveRecord: (rec) => {
      if (rec && rec.kind === 'code_overrides') audit.push(rec.fields)
    },
  }
  const $app = { dao: () => dao }
  const $dbx = { exp: () => ({}) }
  // A real constructor: the hook calls `new Record(coll)`, so an arrow would
  // throw "Record is not a constructor".
  function RecordStub(coll) {
    const r = new StubRecord({})
    r.kind = coll && coll.name === 'code_overrides' ? 'code_overrides' : 'code_events'
    return r
  }
  // eslint-disable-next-line no-eval
  const parsePBDate = eval(`(${grabFunction(src, 'parsePBDate')})`)
  const prelude = [
    'canonical',
    'setIfPresent',
    'livenessForConfirmation',
    'writeOverride',
    'findOverride',
    'nowISO',
    'logEvent',
  ]
    .map((n) => grabFunction(src, n))
    .join('\n')
  function run(action, body) {
    const branch = grabAction(src, action)
    let out = null
    const okFn = (d) => ((out = { ok: true, ...(d || {}) }), out)
    const badFn = (s, m) => ((out = { ok: false, status: s, message: m }), out)
    // eslint-disable-next-line no-new-func
    const fn = new Function(
      'body',
      '$app',
      '$dbx',
      'parsePBDate',
      'ok',
      'bad',
      'Record',
      'action',
      `${prelude}\n${branch}`,
    )
    fn(body, $app, $dbx, parsePBDate, okFn, badFn, RecordStub, action)
    return out
  }
  return { row, audit, run }
}

const iso = (ms) => new Date(ms).toISOString()
const LIVE_CLAIMED = {
  code: 'RQ-TEST-TEST-TEST-9',
  tier: 'strike',
  activated_at: iso(NOW - 3 * 86400000),
  expires_at: iso(NOW + 30 * 86400000),
  last_seen_at: iso(NOW - 60 * 1000), // live
  first_seen_at: iso(NOW - 3 * 86400000),
  term_days: 70,
  suspended: false,
  force_state: '',
  evict_requested_at: null,
  evict_reason: '',
  release_count: 0,
}

// ── 1. Release on a LIVE code sets BOTH fields, and the probe sees them ─────
{
  const w = world({ ...LIVE_CLAIMED })
  const r = w.run('codes.release', { code: LIVE_CLAIMED.code, override_id: 'rel-1' })
  const row = w.row.fields
  okIf(r.ok, 'release on a live code succeeds', JSON.stringify(r))
  okIf(row.force_state === 'released', 'release sets force_state=released', row.force_state)
  okIf(!!row.evict_requested_at, 'release on a LIVE code sets evict_requested_at', row.evict_requested_at)
  okIf(hasOverride(row), 'the probe flags the override after a release (no lost alert)', JSON.stringify(row).slice(0, 80))
  okIf(w.audit.length === 1, 'release writes exactly one audit row', `${w.audit.length}`)
  okIf(row.activated_at === null, 'release clears activated_at (the claim is freed)', String(row.activated_at))
  okIf(!!row.first_seen_at, 'release KEEPS first_seen_at (the card was sold once)', String(row.first_seen_at))
}

// ── 2. Re-activate clears all three, and the probe stops alerting ───────────
{
  const w = world({ ...LIVE_CLAIMED, force_state: 'released', evict_requested_at: iso(NOW), evict_reason: '', override_id: 'rel-1' })
  const r = w.run('codes.reactivate', { code: LIVE_CLAIMED.code, override_id: 'rea-1' })
  const row = w.row.fields
  okIf(r.ok, 'reactivate succeeds', JSON.stringify(r))
  okIf(row.force_state === '' && !row.evict_requested_at && row.evict_reason === '',
    'reactivate clears force_state, evict_requested_at AND evict_reason', JSON.stringify({ f: row.force_state, e: row.evict_requested_at, r: row.evict_reason }))
  okIf(row.override_id === '', 'reactivate clears override_id too (no phantom key)', String(row.override_id))
  okIf(!hasOverride(row), 'the probe STOPS alerting after reactivate (no forever-alert)', String(hasOverride(row)))
}

// ── 3. Mark-in-term clears the flags (it is the undo of a release) ──────────
{
  const w = world({ ...LIVE_CLAIMED, activated_at: null, force_state: 'released', evict_requested_at: iso(NOW), override_id: 'rel-1' })
  const r = w.run('codes.override', { code: LIVE_CLAIMED.code, to_state: 'in_term', override_id: 'it-1' })
  const row = w.row.fields
  okIf(r.ok, 'mark-in-term on a released code succeeds', JSON.stringify(r).slice(0, 120))
  okIf(row.force_state === '' && !row.evict_requested_at, 'mark-in-term clears both override fields', JSON.stringify({ f: row.force_state, e: row.evict_requested_at }))
  okIf(!hasOverride(row), 'the probe stops alerting after mark-in-term', String(hasOverride(row)))
  // override_id is SET here on purpose (it names the in_term audit row), and the
  // probe must NOT treat a lone override_id as an alert — that would be the
  // forever-alert in the other shape.
  okIf(!!row.override_id, 'mark-in-term records its own override_id', String(row.override_id))
  okIf(!hasOverride(row), 'a lone override_id is NOT an alert (the predicate reads only force_state/evict_requested_at)', hasOverrideExpr)
}

// ── 4. Release on an ABSENT code: alert, but claims no eviction ─────────────
{
  const w = world({ ...LIVE_CLAIMED, last_seen_at: iso(NOW - 40 * 86400000) })
  const r = w.run('codes.release', { code: LIVE_CLAIMED.code, override_id: 'rel-2' })
  const row = w.row.fields
  okIf(r.ok, 'release on an absent code succeeds', JSON.stringify(r).slice(0, 80))
  okIf(row.force_state === 'released', 'an absent release still pins force_state=released', row.force_state)
  okIf(!row.evict_requested_at, 'an absent release sets NO eviction (a false suspension outlives the mistake)', String(row.evict_requested_at))
  okIf(hasOverride(row), 'the probe still alerts on the override itself (released is a decision)', String(hasOverride(row)))
}

// ── 5. Idempotency: the same override_id is a replay, not a second row ──────
{
  const w = world({ ...LIVE_CLAIMED })
  w.run('codes.release', { code: LIVE_CLAIMED.code, override_id: 'rel-3' })
  const second = w.run('codes.release', { code: LIVE_CLAIMED.code, override_id: 'rel-3' })
  okIf(second && second.replay === true, 'a repeated release with the same override_id replays', JSON.stringify(second).slice(0, 80))
  okIf(w.audit.length === 1, 'the replay writes no second audit row', `${w.audit.length}`)
}

// ── 6. A release that the hub refuses must not leave a partial flag ────────
// A never-issued code has nothing to release; the handler must refuse BEFORE any
// save, so no half-set override can exist.
{
  const w = world({ ...LIVE_CLAIMED, activated_at: null, first_seen_at: '' })
  const r = w.run('codes.release', { code: LIVE_CLAIMED.code, override_id: 'rel-4' })
  okIf(r && r.ok === false, 'releasing a never-issued code is refused', JSON.stringify(r).slice(0, 90))
  okIf(!w.row.fields.force_state, 'a refused release sets no force_state', String(w.row.fields.force_state))
  okIf(w.audit.length === 0, 'a refused release writes no audit row', `${w.audit.length}`)
}

function okIf(cond, label, detail) {
  if (cond) ok(`${label}${detail ? ` [${detail}]` : ''}`)
  else bad(`${label}${detail ? ` — got ${detail}` : ''}`)
}

console.log(results.join('\n'))
process.exit(results.some((l) => l.startsWith('  BAD')) ? 1 : 0)
