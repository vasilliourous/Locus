#!/usr/bin/env node
// Does the hook code match the PocketBase JSVM it actually runs on?
//
// WHY THIS EXISTS
//
// Three defects shipped together and every one of them was invisible to a suite
// that drives a hand-written stub:
//
//   1. `setIfPresent` asked `record.collection().fields.getByName(name)`. On
//      PocketBase 0.22.21 the field list is `collection.schema.getFieldByName`;
//      `fields` is the 0.23 name and is `undefined` here, so the call THREW, the
//      catch returned false, and the helper wrote NOTHING for every field. Live,
//      `codes.release` recorded its audit row and cleared `activated_at` while
//      `force_state` / `evict_requested_at` / `override_id` stayed empty: no
//      device was ever evicted and the probe never saw an override.
//   2. `if (!rec.get("first_seen_at"))` — an EMPTY date field is a zero-value
//      OBJECT that is TRUTHY in goja while serialising to "". The guard was
//      therefore false for a brand-new code, so `first_seen_at` and
//      `first_seen_fingerprint` were never written and the probe's machine gate
//      answered the opaque 404 to everyone.
//   3. `var reply = ok({...}); reply.note = "..."` — `ok()` returns the
//      ALREADY-SERIALISED response, so mutating it made PocketBase serialise a
//      second body (`{"message":"Cannot convert undefined or null to object"}`)
//      onto a 200; the console's JSON.parse failed and showed an error for work
//      that succeeded.
//
// All three were found by running against the live hub on 2026-11-29. The
// harnesses now carry faithful stubs (they would catch 1 and partly 3), but a
// stub is only as good as its fidelity, so this checks the SOURCE against the
// PINNED runtime, which no stub can do.
//
// Output: one OK/BAD line per assertion. Exit 0 iff all pass.

'use strict'

const fs = require('node:fs')
const path = require('node:path')

const REPO = path.resolve(__dirname, '..', '..')
const HOOKS = path.join(REPO, 'server', 'pb_hooks')
const PB_SH = path.join(REPO, 'server', 'modules', '06-pocketbase.sh')

const results = []
const ok = (m) => results.push(`  OK  ${m}`)
const bad = (m) => results.push(`  BAD ${m}`)

// ── The pinned runtime, read rather than assumed ────────────────────────────
let pbVersion = null
try {
  const sh = fs.readFileSync(PB_SH, 'utf8')
  const m = /^PB_VERSION="([^"]+)"/m.exec(sh)
  if (m) pbVersion = m[1]
} catch {
  /* reported below */
}
if (!pbVersion) {
  console.log(`  BAD cannot read PB_VERSION from ${path.relative(REPO, PB_SH)} — this guard would be guessing`)
  process.exit(1)
}
const [major, minor] = pbVersion.split('.').map(Number)
// 0.22 -> `collection.schema.getFieldByName`. 0.23+ -> `collection.fields.getByName`.
const wantsSchema = major === 0 && minor <= 22
const ACCESSOR = wantsSchema ? 'schema.getFieldByName' : 'fields.getByName'
ok(`the pinned runtime is PocketBase ${pbVersion} — the field accessor must be \`collection.${ACCESSOR}\``)

const hookFiles = fs.readdirSync(HOOKS).filter((f) => f.endsWith('.pb.js'))
const sources = new Map(hookFiles.map((f) => [f, fs.readFileSync(path.join(HOOKS, f), 'utf8')]))

// ── 1. setIfPresent must use the accessor the pinned version actually has ───
{
  const definers = hookFiles.filter((f) => /function setIfPresent\s*\(/.test(sources.get(f)))
  if (definers.length === 0) {
    bad('no hook defines setIfPresent — either it was removed or this guard is looking in the wrong place')
  }
  let offending = 0
  for (const f of definers) {
    const src = sources.get(f)
    const fn = /function setIfPresent[\s\S]*?\n    \}/.exec(src)
    const body = fn ? fn[0] : src
    const usesWrongOnly = /collection\(\)\.fields\.getByName/.test(body) && !/getFieldByName/.test(body)
    if (usesWrongOnly) {
      bad(`${f}: setIfPresent asks \`collection().fields.getByName\` — undefined on ${pbVersion}, so it silently writes nothing`)
      offending++
      continue
    }
    if (!wantsSchema || /getFieldByName/.test(body)) {
      // fine: either the pinned accessor, or a both-shape lookup that includes it
    } else {
      bad(`${f}: setIfPresent does not use \`getFieldByName\`, which ${pbVersion} requires — every field write would be skipped`)
      offending++
    }
  }
  if (offending === 0) ok(`all ${definers.length} setIfPresent helper(s) use the accessor ${pbVersion} provides`)
}

// ── 2. No bare truthiness on a date field ───────────────────────────────────
//
// An empty PB date is a truthy zero-value object in goja, so `!rec.get("…_at")`
// is ALWAYS false and `if (rec.get("…_at"))` is ALWAYS true. Any such guard is
// wrong regardless of the row. The fix is `getString(...)` (returns "") or
// `String(rec.get(...) || "")`.
{
  const DATE_FIELDS = new Set([
    'activated_at',
    'expires_at',
    'released_at',
    'last_seen_at',
    'first_seen_at',
    'unbound_at',
    'evict_requested_at',
    'created',
    'updated',
  ])
  let hits = 0
  for (const [f, src] of sources) {
    const lines = src.split('\n')
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i]
      if (/^\s*\/\//.test(line)) continue
      // `!x.get("field")` and `if (x.get("field"))`, but NOT when wrapped in
      // String()/getString()/a comparison.
      const bang = /!\s*[A-Za-z_$][\w$]*\.get\(\s*"([a-z_]+)"\s*\)/.exec(line)
      const ifTrue = /if\s*\(\s*[A-Za-z_$][\w$]*\.get\(\s*"([a-z_]+)"\s*\)\s*\)/.exec(line)
      const field = (bang && bang[1]) || (ifTrue && ifTrue[1])
      if (field && DATE_FIELDS.has(field)) {
        bad(`${f}:${i + 1} tests the truthiness of date field "${field}" — an empty date is TRUTHY in goja, so this guard never behaves as written`)
        hits++
      }
    }
  }
  if (hits === 0) ok('no hook tests the truthiness of a bare date field (they use getString/String)')
}

// ── 3. No mutation of an already-serialised response ────────────────────────
//
// `ok(x)` is `e.json(200, …)` — the response is already on its way. Assigning a
// field to its return value appends a second, malformed body to the 200.
{
  let hits = 0
  for (const [f, src] of sources) {
    for (const m of src.matchAll(/var\s+([A-Za-z_$][\w$]*)\s*=\s*ok\s*\(/g)) {
      const name = m[1]
      const after = src.slice(m.index)
      // A later `name.field = ` at line start (indented), within the same block.
      const mutate = new RegExp(`^\\s*${name}\\.[A-Za-z_$][\\w$]*\\s*=`, 'm')
      if (mutate.test(after)) {
        bad(`${f}: \`${name}\` is \`ok(...)\` (already serialised) and then mutated — PocketBase appends a second body to the 200`)
        hits++
      }
    }
  }
  if (hits === 0) ok('no hook mutates the return value of ok() (payloads are built before serialising)')
}

console.log(results.join('\n'))
process.exit(results.some((l) => l.startsWith('  BAD')) ? 1 : 0)
