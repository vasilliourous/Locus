#!/usr/bin/env node
// Do the admin handlers treat 0, -1 and "absent" as the three different things
// they are?
//
// WHY THIS EXISTS
//
// `body.count || "1"` looks like "default to one" and is, for every value except
// the one that matters: `0 || "1"` is `"1"`, so a request for ZERO codes minted
// one. Found live on 2026-11-29 -- the sweep asked for 0 and got
// `RQ-DWHT-FCS8-99TM-E`, an unlabelled sellable code. The `codes.list` window had
// the mirror-image defect: its comment said a negative value "is refused", and
// the code silently treated it as absent and listed everything.
//
// Both are the same root as the live `setIfPresent`/`first_seen_at` bugs: a value
// that is legitimate-but-falsy being read as "absent". A local suite that never
// sends 0 cannot see either, so this drives the REAL handlers with the edge
// inputs and asserts the documented outcome.
//
// WHAT IT DOES NOT PROVE: the deployed copy (§17 is that check), or the console's
// own form guard. It proves the HANDLER behaviour for these three inputs.
//
// Run: node server/scripts/request-params.js

'use strict'

const fs = require('node:fs')
const path = require('node:path')

const REPO = path.resolve(__dirname, '..', '..')
const HOOK = path.join(REPO, 'server', 'pb_hooks', 'admin_console.pb.js')
const src = fs.readFileSync(HOOK, 'utf8')

const results = []
const ok = (m) => results.push(`  OK  ${m}`)
const bad = (m) => results.push(`  BAD ${m}`)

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
  collection() {
    return { name: 'codes', schema: { getFieldByName: (name) => ({ name }) } }
  }
}

function world(seedRow) {
  const row = new StubRecord(seedRow || {})
  const created = []
  const saved = []
  const dao = {
    // Honour the lookup value: generate() probes each candidate code to avoid a
    // collision, and a stub that returned the row for ANY value would make every
    // candidate look taken, so generate would create nothing and this harness
    // would report a false defect. (Same trap probe-hook-consistency.js records.)
    findFirstRecordByData: (coll, field, value) => {
      if (coll === 'codes') {
        const stored = row.getString('code')
        // No stored code (a generate world) means every candidate is free.
        if (!stored || String(value) !== stored) throw new Error('sql: no rows in result set')
        return row
      }
      throw new Error('no rows in result set')
    },
    findFirstRecordByFilter: () => {
      throw new Error('no rows in result set')
    },
    findCollectionByNameOrId: (name) => ({ name }),
    findRecordsByExpr: (name) => (name === 'tier_configs' ? [tierRow('strike')] : [row]),
    // Count only CODE saves: `logEvent` also calls saveRecord for a code_events row,
    // so a raw count would report 2 writes for one code.
    saveRecord: (rec) => { if (rec && rec.kind === 'codes') saved.push(rec.fields) },
  }
  function tierRow(t) {
    const r = new StubRecord({ tier: t, active: true, config: '{}' })
    r.kind = 'tier_configs'
    return r
  }
  const $app = { dao: () => dao }
  const $dbx = { exp: () => ({}) }
  function RecordStub(coll) {
    const r = new StubRecord({})
    const n = coll && coll.name
    r.kind = n === 'code_overrides' ? 'code_overrides' : n === 'codes' ? 'codes' : 'code_events'
    if (r.kind === 'codes') created.push(r)
    return r
  }
  // eslint-disable-next-line no-eval
  const parsePBDate = eval(`(${grabFunction(src, 'parsePBDate')})`)
  // `CHARSET`/`N` are module-scope vars declared just above the helpers in the
  // handler, so `randomBody` closes over them. Lifted from the source rather than
  // restated, so a changed alphabet cannot silently diverge from what this drives.
  const charsetDecl = (() => {
    const m = /var CHARSET = "([^"]+)";\s*\n\s*var N = CHARSET\.length;/.exec(src)
    if (!m) throw new Error('CHARSET/N declaration not found in admin_console.pb.js')
    return m[0]
  })()
  const prelude = charsetDecl + '\n' + [
    'canonical',
    'setIfPresent',
    'livenessForConfirmation',
    'writeOverride',
    'findOverride',
    'nowISO',
    'logEvent',
    'randomBody',
    'formatCode',
    'checksum',
  ]
    .filter((n) => src.includes(`function ${n}(`))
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
  return { row, created, saved, run }
}

// ── codes.generate: count is 1..500, and 0 is NOT "absent" ──────────────────
{
  const w = world()
  const r = w.run('codes.generate', { count: 0, tier: 'strike' })
  if (r && r.ok === false && r.status === 400 && w.saved.length === 0) ok('generate(count: 0) is refused and mints nothing (0 is not "absent")')
  else bad(`generate(count: 0) answered ${JSON.stringify(r).slice(0, 90)} — a request for zero codes minted one`)

  const w2 = world()
  const r2 = w2.run('codes.generate', { tier: 'strike' }) // count absent
  if (r2 && r2.ok === true && r2.created.length === 1 && w2.saved.length === 1) ok('generate(count absent) defaults to exactly one code')
  else bad(`generate(count absent) created ${(r2 && r2.created || []).length} code(s), saved ${w2.saved.length}`)

  const w3 = world()
  const r3 = w3.run('codes.generate', { count: 3, tier: 'strike' })
  if (r3 && r3.ok === true && (r3.created || []).length === 3 && w3.saved.length === 3) ok('generate(count: 3) creates exactly three')
  else bad(`generate(count: 3) created ${(r3 && r3.created || []).length}, saved ${w3.saved.length}`)

  const w4 = world()
  const r4 = w4.run('codes.generate', { count: 501, tier: 'strike' })
  if (r4 && r4.ok === false) ok('generate(count: 501) is refused')
  else bad('generate(count: 501) was accepted')

  const w5 = world()
  const r5 = w5.run('codes.generate', { count: 'abc', tier: 'strike' })
  if (r5 && r5.ok === false) ok('generate(count: "abc") is refused rather than silently defaulted')
  else bad('generate(count: "abc") was accepted')
}

// ── codes.list: the window is 0/absent = none, negative = refused ───────────
{
  const seed = { code: 'RQ-ABCD-EFGH-JKMN-T', tier: 'strike', activated_at: null, expires_at: null }
  const w = world(seed)
  const r = w.run('codes.list', { expiring_within_days: -1 })
  if (r && r.ok === false && r.status === 400) ok('codes.list(window: -1) is refused, as the comment always claimed')
  else bad(`codes.list(window: -1) answered ${JSON.stringify(r).slice(0, 80)} — it listed everything instead of refusing`)

  const w2 = world(seed)
  const r2 = w2.run('codes.list', {})
  if (r2 && r2.ok === true) ok('codes.list(window absent) lists without a window')
  else bad('codes.list(window absent) was refused')

  const w3 = world(seed)
  const r3 = w3.run('codes.list', { expiring_within_days: 0 })
  if (r3 && r3.ok === true) ok('codes.list(window: 0) means "no window", not "refused"')
  else bad('codes.list(window: 0) was refused — 0 is the documented "no window" value')

  const w4 = world(seed)
  const r4 = w4.run('codes.list', { expiring_within_days: 4000 })
  if (r4 && r4.ok === false) ok('codes.list(window: 4000) is refused (> 10 years)')
  else bad('codes.list(window: 4000) was accepted')
}

// ── codes.expire: a date is validated, "" means never (LE-407) ──────────────
{
  const seed = { code: 'RQ-ABCD-EFGH-JKMN-T', expires_at: null }
  const bad1 = world(seed).run('codes.expire', { code: 'RQ-ABCD-EFGH-JKMN-T', expires_at: 'next tuesday' })
  if (bad1 && bad1.ok === false && bad1.status === 400) ok('expire("next tuesday") is refused, not stored verbatim')
  else bad(`expire("next tuesday") answered ${JSON.stringify(bad1).slice(0, 80)} — a garbled date would read as "no expiry" in every layer`)

  const bad2 = world(seed).run('codes.expire', { code: 'RQ-ABCD-EFGH-JKMN-T', expires_at: '2027-13-45' })
  if (bad2 && bad2.ok === false) ok('expire("2027-13-45") (impossible date) is refused')
  else bad('expire("2027-13-45") was accepted')

  const w3 = world(seed)
  const good = w3.run('codes.expire', { code: 'RQ-ABCD-EFGH-JKMN-T', expires_at: '2027-06-30T00:00:00.000Z' })
  if (good && good.ok === true && w3.row.getString('expires_at').startsWith('2027-06-30')) {
    ok('expire(a real date) is stored in the canonical form')
  } else bad(`expire(a real date) stored ${JSON.stringify(w3.row.getString('expires_at'))}`)

  // A caller sending the space-separated PocketBase dialect must be normalised to
  // the ISO form the other writers use, not stored as-is.
  const w4 = world(seed)
  const sp = w4.run('codes.expire', { code: 'RQ-ABCD-EFGH-JKMN-T', expires_at: '2027-06-30 00:00:00.000Z' })
  const stored = w4.row.getString('expires_at')
  if (sp && sp.ok === true && stored === '2027-06-30T00:00:00.000Z') ok('expire(space-dialect) is normalised to the one stored form')
  else bad(`expire(space-dialect) stored ${JSON.stringify(stored)}`)

  const w5 = world(seed)
  const cleared = w5.run('codes.expire', { code: 'RQ-ABCD-EFGH-JKMN-T', expires_at: '' })
  if (cleared && cleared.ok === true && w5.row.get('expires_at') === null) ok('expire("") clears the date to null (never expires)')
  else bad(`expire("") left ${JSON.stringify(w5.row.get('expires_at'))}`)
}

// ── codes.set-term: 0 is the documented "never expires" and must be accepted ─
{
  const w = world({ code: 'RQ-ABCD-EFGH-JKMN-T', term_days: 30 })
  const r = w.run('codes.set-term', { code: 'RQ-ABCD-EFGH-JKMN-T', term_days: 0 })
  if (r && r.ok === true) ok('set-term(0) is ACCEPTED as "never expires" (0 is meaningful here, not absent)')
  else bad(`set-term(0) was refused: ${JSON.stringify(r).slice(0, 80)}`)
  if (w.row.fields.term_days === null) ok('set-term(0) clears the term to null')
  else bad(`set-term(0) left term_days = ${JSON.stringify(w.row.fields.term_days)}`)
}

console.log(results.join('\n'))
process.exit(results.some((l) => l.startsWith('  BAD')) ? 1 : 0)
