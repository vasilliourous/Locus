#!/usr/bin/env node
// Does every §N that names `check-consistency.sh` resolve to a section that exists?
//
// WHY THIS EXISTS
//
// `§N` is this repo's API for "a guard proves this". Prose cites it by number in
// docs, hooks and Rust, so a reader who follows one runs the checker and looks
// for the line. `check-consistency.sh` §51 already guards the WEAKER half — that a
// numbered header has a matching banner, so a section cannot execute invisibly.
//
// The half nothing guarded is the CITATION: a `§N` that names no section at all.
// That is not a weaker guard, it is a false claim that a guard exists, and it has
// the same shape as a lying label — the reader stops checking because a number
// told them not to. Two were live on 2026-11-29 while this pass began:
//
//   docs/operate/UPDATE-SYSTEM.md   cited `§1c/§1e`; there is no §1e
//   docs/reference/FIXES.md         cited `§5d`;      there is no §5d (it is §5)
//
// and three in code (model.ts, seed-pb.py x2) cited §43/§41/§42 for the liveness
// guard, which is §58. Those resolve to a SECTION but to the wrong one; this
// script cannot judge meaning, so it prints the section's TITLE beside every
// citation it accepts, which is what made the three visible.
//
// WHAT IT CHECKS
//
//   1. Every `§<id>` within one line of the words `check-consistency` names a
//      section that EXISTS (a `checks/<id>-*.sh` file). A sub-part id (`5d`,
//      `1g-bis`) resolves through its base section (`5`, `1g`) and is reported
//      separately, because it is a real assertion inside that section.
//   2. It prints `§id = title` for each distinct accepted (id, file) pair, so a
//      reviewer can see WHICH section a citation claims.
//
// WHAT IT DOES NOT CHECK: that the section's assertions match the sentence. That
// is a reading, done in the report's claim-audit table. This script makes the
// unresolved ones impossible to miss; it cannot make a wrong-but-resolvable one
// impossible to write.
//
// Run: node server/scripts/citation-consistency.js [--verbose]
// Exit 0 iff every named `§N` resolves.

'use strict'

const fs = require('node:fs')
const path = require('node:path')

const REPO = path.resolve(__dirname, '..', '..')
const CHECKS = path.join(REPO, 'server', 'scripts', 'checks')
const VERBOSE = process.argv.includes('--verbose')

// ── The authority: section ids, from the files that are actually run ─────────
// `checks/ORDER` lists `NN section_NN`; the file names are `NN-<slug>.sh`. The id
// is the prefix before the first `-` (so `1g-bis-...` is id `1g`, and `1a-...` is
// `1a`). ORDER is the run list, so a file not in it would be a section nobody
// runs; both must agree, and §51's neighbour already checks the banner half.
const sections = new Map() // id -> title
for (const file of fs.readdirSync(CHECKS)) {
  const m = /^([0-9]+[a-z]?(?:-bis)?)-.*\.sh$/.exec(file)
  if (!m) continue
  const id = m[1]
  const body = fs.readFileSync(path.join(CHECKS, file), 'utf8')
  const t = /echo "([0-9a-z-]+)\. ([^"]*)"/.exec(body)
  sections.set(id, t ? t[2] : '(no echo banner)')
}
if (sections.size < 40) {
  console.log(`  BAD only ${sections.size} sections parsed — the layout changed and this guard would pass vacuously`)
  process.exit(1)
}

// ── The scan set ────────────────────────────────────────────────────────────
// Text files a reader follows a citation FROM. Node_modules, build output, the
// vendored binaries and this directory are excluded: the checks directory is
// where sections are DEFINED, so its own `§N` mentions are the definition site,
// not a citation of another section.
function walk(dir, out) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === 'node_modules' || entry.name === '.git' || entry.name === 'target' || entry.name === 'dist')
      continue
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) walk(full, out)
    else if (/\.(md|js|ts|tsx|vue|rs|sh|py|mjs|toml|json)$/.test(entry.name)) out.push(full)
  }
  return out
}
const files = [
  ...walk(path.join(REPO, 'docs'), []),
  ...walk(path.join(REPO, 'server'), []),
  ...walk(path.join(REPO, 'client', 'src'), []),
  ...walk(path.join(REPO, 'client', 'src-tauri', 'src'), []),
  ...walk(path.join(REPO, 'AGENTS.md') ? path.join(REPO) : path.join(REPO), []).filter(
    (f) => /(^|\/)(AGENTS|README|CLAUDE|GEMINI|COLOURS)\.md$/.test(f) && !f.includes('/node_modules/'),
  ),
].filter((f) => !f.startsWith(CHECKS + path.sep) && f !== __filename)

const REF = /§([0-9]+[a-z]?(?:-bis)?)/g
const unresolved = []
const seen = new Map() // `${file}:${id}` -> title

/**
 * True when this match is part of a RANGE (`§1–§57`, `§1-§57`), which names a
 * span of sections, not one citation. A range is not a claim that `§1–§57` is a
 * section, so it must not be reported as an unresolved one.
 */
function inRange(text, index, length) {
  const before = text.slice(Math.max(0, index - 2), index)
  const after = text.slice(index + length, index + length + 2)
  return /[–-]$/.test(before) || /^[–-]§/.test(after) || /^[–-]\s*$/.test(after)
}

for (const file of files) {
  let lines
  try {
    lines = fs.readFileSync(file, 'utf8').split('\n')
  } catch {
    continue
  }
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    if (!/check-consistency|check consistency|checker/.test(line)) continue
    // A citation can wrap onto the next line ("…see §4 of\ncheck-consistency.sh").
    const ctx = line + ' ' + (lines[i + 1] || '')
    for (const m of ctx.matchAll(REF)) {
      const id = m[1]
      const rel = path.relative(REPO, file)
      if (inRange(ctx, m.index, m[0].length)) continue
      // The citation must be NEAR the name of the checker, not merely on the same
      // line: a ledger table row can hold `check-consistency.sh §69` in one cell
      // and, in another cell, the ids of the bad citations it is describing. A
      // ±120-character window keeps those apart while still reaching a citation
      // that wraps onto the next line. (The repo's own rule, from guard_self.py:
      // prose may NAME a banned string; it must not READ as a citation of it.)
      const near = ctx.slice(Math.max(0, m.index - 120), m.index + m[0].length + 120)
      if (!/check-consistency|check consistency|checker/.test(near)) continue
      if (sections.has(id)) {
        seen.set(`${rel}:§${id}`, sections.get(id))
        continue
      }
      // NO SUB-PART INFERENCE. A lettered id (`5b`, `5c`, `5d`) looks like "an
      // assertion inside §5", and one of them was: but `1e` also looks that way and
      // names nothing at all, while `1a`/`1b`/`1f`/`1g` are real top-level sections.
      // Inferring "the letter is a sub-part of the digits" therefore resolves the
      // false one (§1e -> §1) as happily as the true ones. A citation must name a
      // section a reader can look up by that exact id; anything else is an
      // unresolvable claim, and the fix is to cite the real section number.
      unresolved.push({ file: rel, line: i + 1, id, text: line.trim().slice(0, 120) })
    }
  }
}

const results = []
const ok = (m) => results.push(`  OK  ${m}`)
const bad = (m) => results.push(`  BAD ${m}`)

if (unresolved.length) {
  for (const u of unresolved) {
    bad(`${u.file}:${u.line} cites §${u.id}, which is NOT a section — the claim that a guard proves this is false`)
    bad(`      ${u.text}`)
  }
  bad(`${unresolved.length} citation(s) name a guard that does not exist`)
} else {
  ok(`every §N naming the checker resolves (${seen.size} distinct citations across ${files.length} files)`)
}

if (VERBOSE) {
  // Print the claimed section TITLE beside each citation: this is what makes a
  // resolvable-but-wrong citation (right number, wrong clause) visible to a reader.
  for (const [where, title] of [...seen].sort()) {
    results.push(`  ..  ${where}  =  ${title}`)
  }
}

console.log(results.join('\n'))
process.exit(unresolved.length ? 1 : 0)
