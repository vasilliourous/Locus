#!/usr/bin/env node
// Does every field the console READS come back from `codes.list`?
//
// WHY THIS EXISTS
//
// `CodeRow` in `server/console/src/views/codes/model.ts` is the console's
// contract with `codes.list`. The two live in different languages and neither
// imports the other, so nothing enforces agreement — the same incident class this
// repository has paid for four times (`uot_port`, `download_*`,
// `bound_this_device`, `macos_intel`).
//
// One of those four is exactly this seam: the Overview's "Activated on a device"
// card read `codes.bound` after the hook stopped returning it. The card rendered
// blank, and a blank number reads as "no data" rather than as a bug — it sat
// there for weeks. `console-card-consistency.js` caught the COUNTS; `state-matrix.js`
// catches the STATE LABELS; `liveness-consistency.js` catches the LIVENESS RULE.
// None of them catches a field the console reads and the hub no longer sends.
//
// WHAT THIS CHECKS
//
//   1. Every field declared in `CodeRow` appears as a key of the object literal
//      `codes.list` pushes (`out.push({ ... })` in admin_console.pb.js).
//   2. Every field the console's TEMPLATE reads is a declared `CodeRow` field
//      (so a template cannot quietly depend on a field the type does not have,
//      which `tsc` cannot see in a `.vue` binding it has not typed).
//
// It does not prove the value is right — only that it is sent. The behaviour is
// driven by state-matrix.js and the browser harnesses.
//
// Output: one `OK`/`BAD` line per assertion. Exit 0 iff every assertion passes.

'use strict'

const fs = require('node:fs')
const path = require('node:path')

const REPO = path.resolve(__dirname, '..', '..')
const HOOK = path.join(REPO, 'server', 'pb_hooks', 'admin_console.pb.js')
const MODEL = path.join(REPO, 'server', 'console', 'src', 'views', 'codes', 'model.ts')

const results = []
const ok = (msg) => results.push(`  OK  ${msg}`)
const bad = (msg) => results.push(`  BAD ${msg}`)

/** Strip `//` line comments (the literal is dense with them). */
function stripLineComments(src) {
  return src
    .split('\n')
    .map((line) => {
      // Keep a `//` inside a string: the object literal has URLs? It does not,
      // but `https://` appears elsewhere in the file. Track quotes crudely.
      let out = ''
      let quote = null
      for (let i = 0; i < line.length; i++) {
        const ch = line[i]
        if (quote) {
          out += ch
          if (ch === '\\') {
            out += line[++i] || ''
            continue
          }
          if (ch === quote) quote = null
          continue
        }
        if (ch === '"' || ch === "'" || ch === '`') {
          quote = ch
          out += ch
          continue
        }
        if (ch === '/' && line[i + 1] === '/') break
        out += ch
      }
      return out
    })
    .join('\n')
}

/** Top-level keys of the object literal inside `out.push({ ... })`. */
function rowKeys(hookSrc) {
  const marker = 'out.push({'
  const start = hookSrc.indexOf(marker)
  if (start < 0) throw new Error('no `out.push({` in admin_console.pb.js — has codes.list changed shape?')
  const bodyStart = hookSrc.indexOf('{', start)
  let depth = 0
  let end = -1
  for (let i = bodyStart; i < hookSrc.length; i++) {
    const ch = hookSrc[i]
    if (ch === '{') depth++
    else if (ch === '}') {
      depth--
      if (depth === 0) {
        end = i
        break
      }
    }
  }
  if (end < 0) throw new Error('unbalanced braces in the codes.list row literal')
  const literal = stripLineComments(hookSrc.slice(bodyStart + 1, end))

  const keys = new Set()
  depth = 0
  let lineStart = 0
  // The key is decided by the depth AT THE START of the line, not at its end: a
  // top-level member whose value opens a nested call (`days_remaining: (function() {`)
  // is still a top-level key, but by the newline the depth has already risen.
  let depthAtLineStart = 0
  for (let i = 0; i <= literal.length; i++) {
    const ch = literal[i]
    if (ch === '\n' || i === literal.length) {
      if (depthAtLineStart === 0) {
        const line = literal.slice(lineStart, i)
        const m = /^\s*([A-Za-z_$][A-Za-z0-9_$]*)\s*:/.exec(line)
        if (m) keys.add(m[1])
      }
      lineStart = i + 1
      depthAtLineStart = depth
      continue
    }
    if (ch === '{' || ch === '(' || ch === '[') depth++
    else if (ch === '}' || ch === ')' || ch === ']') depth--
  }
  return keys
}

/** Field names declared on the `CodeRow` interface. */
function codeRowFields(modelSrc) {
  const start = modelSrc.indexOf('export interface CodeRow {')
  if (start < 0) throw new Error('no `export interface CodeRow` in model.ts')
  const bodyStart = modelSrc.indexOf('{', start)
  let depth = 0
  let end = -1
  for (let i = bodyStart; i < modelSrc.length; i++) {
    if (modelSrc[i] === '{') depth++
    else if (modelSrc[i] === '}') {
      depth--
      if (depth === 0) {
        end = i
        break
      }
    }
  }
  if (end < 0) throw new Error('unbalanced braces in CodeRow')
  const body = stripLineComments(modelSrc.slice(bodyStart + 1, end)).replace(/\/\*[\s\S]*?\*\//g, '')
  const fields = new Set()
  for (const line of body.split('\n')) {
    const m = /^\s*([A-Za-z_][A-Za-z0-9_]*)\??\s*:/.exec(line)
    if (m) fields.add(m[1])
  }
  return fields
}

const hookSrc = fs.readFileSync(HOOK, 'utf8')
const modelSrc = fs.readFileSync(MODEL, 'utf8')

let sent
let declared
try {
  sent = rowKeys(hookSrc)
  declared = codeRowFields(modelSrc)
} catch (err) {
  console.log(`  BAD ${err.message}`)
  process.exit(1)
}

if (declared.size < 10) {
  bad(`only ${declared.size} CodeRow field(s) parsed — the interface has changed shape and this guard would pass vacuously`)
}
if (sent.size < 10) {
  bad(`only ${sent.size} codes.list key(s) parsed — the row literal has changed shape and this guard would pass vacuously`)
}

// 1. Declared by the console, therefore required from the hub.
const missing = [...declared].filter((f) => !sent.has(f)).sort()
if (missing.length) {
  bad(`CodeRow declares field(s) that codes.list does NOT send: ${missing.join(', ')}`)
  bad('the console would render them blank, which reads as "no data" rather than as a bug')
} else {
  ok(`every one of ${declared.size} CodeRow field(s) is sent by codes.list`)
}

// 2. Read by the template, therefore required to be declared.
//
// Only `row.<name>` / `r.<name>` reads are collected: both are the row object in
// Inspector.vue and Codes.vue (the two files that render a code).
const readers = ['views/codes/Inspector.vue', 'views/Codes.vue'].map((rel) =>
  fs.readFileSync(path.join(REPO, 'server', 'console', 'src', rel), 'utf8'),
)
const read = new Set()
for (const src of readers) {
  for (const m of src.matchAll(/\b(?:row|r)\.([A-Za-z_][A-Za-z0-9_]*)/g)) read.add(m[1])
}
// `row.value?.x` and optional-chained reads are the same field; the regex above
// already captures the identifier after the dot.
const undeclared = [...read].filter((f) => !declared.has(f)).sort()
// A handful of legitimate non-row uses share the `r.` prefix (a request result,
// a response). They are listed rather than silently dropped, so adding one is a
// decision: `status`/`data`/`ok`/`message` are `ApiResult`, `divergence` is a
// ProbeResponse field read off `probeResult`, not the row.
const ALLOWED = new Set([
  'ok',
  'data',
  'message',
  'status',
  'code',
  'days_remaining',
  'divergence',
  'client_view',
  'evict_reason',
  'force_state',
  'entitlement',
  'liveness',
  'reason_code',
  'override',
  'hub_view',
  'lease_expires_at',
  'transportError',
  'first_seen_fingerprint',
  // `row.value` is a Vue ref unwrapped in a setup() body, not a row field.
  'value',
])
const realUndeclared = undeclared.filter((f) => !ALLOWED.has(f))
if (realUndeclared.length) {
  bad(`the console's templates read row field(s) CodeRow does not declare: ${realUndeclared.join(', ')}`)
} else {
  ok(`every row field the templates read is declared on CodeRow (${read.size} identifiers checked)`)
}

console.log(results.join('\n'))
process.exit(results.some((line) => line.startsWith('  BAD')) ? 1 : 0)
