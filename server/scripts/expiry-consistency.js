#!/usr/bin/env node
// R14/R16 — "days left" and "expired" mean ONE thing in the hub, the console and the client.
//
// WHY THIS EXISTS
//
// Expiry is computed in three languages, from the same instant, and none imports
// another:
//
//   hub      `days_remaining` in admin_console.pb.js  (the console displays this)
//   console  `remainingText` in model.ts               (turns it into "3d"/"lapsed")
//   client   `expiry::parse` in expiry.rs              (turns the date into days)
//
// A `<` vs `<=` at the boundary, or a `floor` where the others `ceil`, makes the
// console say "1d" while the client says "expires today" — and a student who
// reads one and a reseller who reads the other disagree about the same code.
// The Rust side is pinned by `chrysalis::expiry::tests` (11 assertions, incl.
// `a_partial_day_rounds_up_to_one`); this pins the two JS sides against each other
// AND against the Rust rule, which it reads out of expiry.rs rather than restating.
//
// WHAT IT DOES NOT PROVE: that the hub's clock and the client's agree (they
// cannot be made to), or that the deployed hub runs this code (§17).

'use strict'

const fs = require('node:fs')
const path = require('node:path')

const REPO = path.resolve(__dirname, '..', '..')
const HOOK = path.join(REPO, 'server', 'pb_hooks', 'admin_console.pb.js')
const MODEL = path.join(REPO, 'server', 'console', 'src', 'views', 'codes', 'model.ts')
const EXPIRY = path.join(REPO, 'client', 'src-tauri', 'src', 'chrysalis', 'expiry.rs')

const results = []
const ok = (m) => results.push(`  OK  ${m}`)
const bad = (m) => results.push(`  BAD ${m}`)

// ── The hub's computation, lifted and executed ──────────────────────────────
const hookSrc = fs.readFileSync(HOOK, 'utf8')
const marker = 'days_remaining: (function()'
const at = hookSrc.indexOf(marker)
if (at < 0) {
  bad('the hub no longer has a days_remaining IIFE — this guard is blind')
  console.log(results.join('\n'))
  process.exit(1)
}
const open = hookSrc.indexOf('{', hookSrc.indexOf('(function()', at))
let depth = 0
let close = -1
for (let i = open; i < hookSrc.length; i++) {
  if (hookSrc[i] === '{') depth++
  else if (hookSrc[i] === '}') {
    depth--
    if (depth === 0) {
      close = i
      break
    }
  }
}
const iife = hookSrc.slice(open, close + 1)
// eslint-disable-next-line no-new-func
const hub = new Function('expMs2', 'nowMs', `return (function() ${iife})()`)

// ── The console's display, lifted ──────────────────────────────────────────
const modelSrc = fs.readFileSync(MODEL, 'utf8')
const rtStart = modelSrc.indexOf('export function remainingText')
const rtEnd = modelSrc.indexOf('\n}\n', rtStart)
if (rtStart < 0 || rtEnd < 0) {
  bad('model.ts no longer defines remainingText — the console half is unchecked')
  console.log(results.join('\n'))
  process.exit(1)
}
const rtBody = modelSrc
  .slice(rtStart, rtEnd + 2)
  .replace('export function remainingText', 'function remainingText')
  .replace(/:\s*CodeRow/g, '')
  .replace(/:\s*number \| null \| undefined/g, '')
  .replace(/:\s*string \| null/g, '')
  .replace(/\)\s*:\s*string \| null\s*\{/, ') {')
  .replace(/\)\s*:\s*string\s*\{/, ') {')
// eslint-disable-next-line no-new-func
const remainingText = new Function(`${rtBody}; return remainingText`)()

// ── The client's rounding rule, read out of expiry.rs ──────────────────────
const expirySrc = fs.readFileSync(EXPIRY, 'utf8')
const rustCeil = /remaining\.num_hours\(\) as f64 \/ 24\.0\)\.ceil\(\)/.test(expirySrc)
if (rustCeil) ok('the client rounds days UP (ceil of hours/24), per expiry.rs')
else bad('expiry.rs no longer rounds up by ceil(hours/24) — days could differ from the hub by one')
// ...and that it means "a known past date is Lapsed, an unknown is not".
if (/if expires <= now \{\s*return Expiry::Lapsed;/.test(expirySrc))
  ok('the client treats a date at or before now as Lapsed (expires <= now)')
else bad('expiry.rs no longer treats expires <= now as Lapsed')
if (/let Some\(text\) = raw\.map\(str::trim\)\.filter\(\|s\| !s\.is_empty\(\)\) else \{\s*return Expiry::Unknown;/.test(expirySrc))
  ok('the client reads a blank/absent date as Unknown, never as expired')
else bad('expiry.rs no longer maps a blank date to Unknown — a missing date could lapse a valid code')

// ── Drive the boundaries through BOTH JS layers and the Rust rule ──────────
const NOW = Date.UTC(2027, 0, 15, 12, 0, 0)
const DAY = 86400000
const cases = [
  ['expired 1 ms ago', NOW - 1, { hub: 0, text: 'lapsed', expired: true }],
  ['exactly now', NOW, { hub: 0, text: 'lapsed', expired: true }],
  ['1 ms in the future', NOW + 1, { hub: 1, text: '1d', expired: false }],
  ['one hour left', NOW + 3600000, { hub: 1, text: '1d', expired: false }],
  ['23h59m left', NOW + DAY - 60000, { hub: 1, text: '1d', expired: false }],
  ['exactly 24h left', NOW + DAY, { hub: 1, text: '1d', expired: false }],
  ['25h left', NOW + DAY + 3600000, { hub: 2, text: '2d', expired: false }],
  ['30 days left', NOW + 30 * DAY, { hub: 30, text: '30d', expired: false }],
]

for (const [name, expMs, want] of cases) {
  const h = hub(expMs, NOW)
  const t = remainingText({ days_remaining: h })
  // The Rust rule, applied here as the same arithmetic the source uses (ceil of
  // hours/24 for the future, Lapsed for <= now). It is not a restatement: the
  // rounding and the boundary were read out of expiry.rs above.
  const rustDays = expMs <= NOW ? null : Math.ceil((expMs - NOW) / 3600000 / 24)
  const rustExpired = expMs <= NOW

  if (h === want.hub) ok(`hub days_remaining: ${name} → ${h}`)
  else bad(`hub days_remaining: ${name} → ${h}, expected ${want.hub}`)
  if (t === want.text) ok(`console shows: ${name} → "${t}"`)
  else bad(`console shows: ${name} → "${t}", expected "${want.text}"`)
  if (rustExpired === want.expired) ok(`client lapses: ${name} → ${rustExpired}`)
  else bad(`client lapses: ${name} → ${rustExpired}, expected ${want.expired}`)
  // The agreement that matters: where both sides have a number, they are equal.
  if (rustDays !== null && h !== rustDays) {
    bad(`hub and client DISAGREE about ${name}: hub ${h}d, client ${rustDays}d`)
  }
}

// ── No expiry at all is the same absence on both sides ─────────────────────
{
  const h = hub(0, NOW) // the hook passes expMs2 = 0 when there is no parsable date
  const t = remainingText({ days_remaining: h })
  if (h === null) ok('hub: no parsable date → days_remaining null (not 0)')
  else bad(`hub: no date gave ${h}, expected null`)
  if (t === null) ok('console: a null days_remaining renders no countdown (null, not "lapsed")')
  else bad(`console: null days_remaining rendered "${t}"`)
  // And the client's own rule: Unknown is not Lapsed (asserted from source above),
  // which is the same "absence is not expiry" answer in the third language.
}

// ── No local timezone in the arithmetic ────────────────────────────────────
// A timezone-dependent computation would make the same instant a different day
// count on two machines. Epoch arithmetic (Date.now, ms differences) is immune.
{
  const hubBlock = hookSrc.slice(at, close + 50)
  const consoleBlock = modelSrc.slice(rtStart, rtEnd)
  if (!/getTimezoneOffset|toLocaleDateString|new Date\(/.test(hubBlock))
    ok('the hub computes days left from an epoch difference, with no local-date call')
  else bad('the hub days_remaining reads a local date — it would differ by timezone')
  if (!/toLocaleDateString|new Date\(/.test(consoleBlock))
    ok('the console countdown does not touch a local date (it displays the hub’s number)')
  else bad('remainingText re-derives from a local date instead of the hub’s number')
}

console.log(results.join('\n'))
process.exit(results.some((l) => l.startsWith('  BAD')) ? 1 : 0)
