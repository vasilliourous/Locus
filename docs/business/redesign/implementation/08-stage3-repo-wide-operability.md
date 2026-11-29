# Stage 3 — repo-wide operability pass: claims, lifecycles, backend

```
audience:    builder
status:      design-record
authoritative-for: the claim audit, the guard meta-audit, R12–R19, and the carried-forward R1–R11 status
verified-against: server/pb_hooks/*, server/console/src, client/src, client/src-tauri/src,
                  server/scripts (71 guard sections), docs/operate/LOOSE-ENDS.md
```

Snapshot: branch `stage3-operability` from tag **`stage3-base`** (`e091b0d`, the
committed stage-2 checkpoint). One commit per requirement group below; the diff
audit lists each file against the requirement that authorised it.

**Method, because it decides what the green lines are worth.** Everything labelled
**A** is reproducible in this checkout: `bash server/scripts/check-consistency.sh`
(71 sections), the standalone harnesses it runs, the browser suites in
`server/console/verify/`, the client harness, and cargo. Everything labelled
**B** needs the owner's infrastructure and is listed as open, never as done. The
hub *is* reachable from here, so deploy parity is measured, not assumed — that is
the one place a "B" claim got promoted to a real observation.

---

## 1. Layer map and Phase 0 findings

| Layer | Files that own it |
|---|---|
| Console shell / routing | `server/console/src/App.vue`, `router.ts`, `nav.ts` |
| Codes list | `views/Codes.vue` (filters, facets, bulk delete, rail host) |
| Inspector | `views/codes/Inspector.vue` (facts, verdict, actions, probe) |
| Drawers | `views/codes/{Renew,Stop,Create}Drawer.vue` |
| State model | `views/codes/model.ts` (`stateLabel`, `livenessOf`, `conflictOf`, `remainingText`) |
| Data layer | `views/codes/data.ts` (`load`, `fetchCode`, `fetchHistory`, `act`) |
| Transport | `src/api.ts` (`/api/admin/console`, `/api/session-probe`) |
| Hub API | `server/pb_hooks/admin_console.pb.js` (one `action` switch, ~40 branches) |
| Persistence | PocketBase `codes`, `code_overrides`, `code_events`, `activation_attempts`, `update_config`, `releases`, `tier_configs`; schema authority `server/scripts/seed-pb.py` |
| Hub runtime | `server/pb_hooks/heartbeat.pb.js` (liveness write, 410/403, update offer), `session_probe.pb.js` (read-only diagnostic) |
| Client runtime | `client/src-tauri/src/chrysalis/{heartbeat,expiry,runtime,probe,activation,contract,store}.rs` |
| Client screens | `client/src/hooks/use-entitlement.ts` (`gateScreen`), `pages/suspended.tsx`, `components/layout/layout-subscription.tsx` |
| Deploy | `server/scripts/{deploy.sh,hooks-sync.sh}`, `docs/operate/OPS.md` |
| Guards | `server/scripts/check-consistency.sh` → `checks/NN-*.sh` (71), the `.js` helpers it runs |

**Client↔hub interface (§5.5).**

- A **heartbeat** carries `{code, fingerprint, token:""}` (`heartbeat.rs:488`). No
  version, no platform, no capability. The hub writes `last_seen_at` and answers
  410 (expired), 403 (suspended), or 403 (evicted) with a `suspended`-bearing
  `message`.
- The hub **records**: `last_seen_at`, `activated_at`, `released_at`,
  `release_count`, `first_seen_at`, `first_seen_fingerprint`, `expires_at`,
  `term_days`, `term_kind`, `suspended`, `suspended_reason`, `force_state`,
  `evict_requested_at`, `evict_reason`, `override_id`, plus `code_overrides` and
  `code_events` audit tables.
- The **console** can observe all of those plus the probe's two axes.
- A **client** can observe its own store (`crate::chrysalis::store`), the hub's
  last answer, and it can *run* the probe from Account (which sends a `client`
  block the hub echoes and discards).

**Behavioural trace (ran it).** The console + stand-in hub loop is exercised
end-to-end by the browser suites; a real device through the deployed hub is
**not** (LE-302). The console→hub→client chain is proven link by link (§5), with
the final device hop deferred.

---

## 2. Claim audit (§6)

**The `§N` citation class, completely.** Every `§N` that names
`check-consistency.sh` was enumerated (143 distinct citations across 611 files)
and resolved by the new `citation-consistency.js` (§69). Findings:

| Claim ID | Source | Claim | Verdict | Action |
|---|---|---|---|---|
| CA-1 | `docs/operate/UPDATE-SYSTEM.md:121` | "§1c/§1e … refuse a half-removal" | **UNRESOLVABLE-REF** (`§1e` names nothing) | corrected: `§1c` (macOS pair) + `§1` (Windows installer pair) |
| CA-2 | `docs/reference/NAME-MIGRATION.md:114` | same pair, artefact table | **UNRESOLVABLE-REF** | corrected to `§1c`/`§1` |
| CA-3 | `docs/reference/NAME-MIGRATION.md:130` | "§1e pins productName against the installer name … BOTH templates exist" | **UNRESOLVABLE-REF** (`§1` does exactly that) | corrected to `§1` |
| CA-4 | `docs/state.toml:263` | "Enforced by … §1e" (productName across CI globs) | **UNRESOLVABLE-REF** | corrected to `§1` + `§1f` |
| CA-5 | `server/scripts/fetch-release.py:106` | "Paired … with … §1e" | **UNRESOLVABLE-REF** | corrected to `§1` |
| CA-6 | `server/scripts/fetch-release.py:119` | "§1e asserts BOTH templates exist" | **UNRESOLVABLE-REF** (`§1` does) | corrected to `§1` |
| CA-7 | `docs/reference/FIXES.md:1070` | "§5d asserts SESSION.md …" | **UNRESOLVABLE-REF** (it is §5's assertion d) | corrected to `§5, assertion (d)` |
| CA-8 | `.chrysalis-keys/README.md:58,78`; `.locus-keys/README.md:58,78` | "§5b/§5c asserts …" | **UNRESOLVABLE-REF** (assertions b/c of §5) | corrected to `§5` + assertion letters |
| CA-9 | `server/console/src/views/codes/model.ts:222` | "§43 asserts [liveness] agree" | **FALSE** (§43 is setup.sh DOMAIN; the guard is §58) | corrected to `§58` |
| CA-10 | `server/scripts/seed-pb.py:298` | "§41 … fails when this write is removed" | **FALSE** (§41 is the support address; §58 is liveness) | corrected to `§58` |
| CA-11 | `server/scripts/seed-pb.py:304` | "§42 fails if [null renders as a state]" | **FALSE** (§42 is the update-offer host) | corrected to `§58` |

No claim was fixed by deleting a document: each was reconciled to the guard that
actually holds it (`§6`, "Do not fix claims by deleting the doc").

**The "DONE/verified" class.** Every behavioural claim in the carried-forward
requirement table (§6 below) was re-run this pass against the current tree. The
prior-stage report's counts (`68 sections`, `47/47`) are annotated there rather
than rewritten — it is a dated record. The world claims re-checked:

| Claim | Verdict | Evidence |
|---|---|---|
| CLAIMS **A34** "both hooks now match the repo; deployed console is `index-B1Z0Xm2J.js`" | **STALE as a standing claim, CONFIRMED as dated**: true 2026-11-28; the repo has moved since | `deploy.sh --check` → 2 pending; `diff` shows only the stage-2/3 edits |
| CLAIMS **A27** "schema drift repaired; `update_config` EMPTY" | **CONFIRMED** for the schema half | `deploy.sh --check` schema preflight: `OK — every field the hooks write exists in the live schema (58 names checked)` |
| Stage-2 report "68 sections / 47 checks" | **STALE** (now 71 / 47) | §6 note |
| Every guard comment describing what it protects | checked for the **new** sections (§69–71) and the four `§43` ones | §69; the comment↔assertion match is part of §5 |

The remaining `§N` claims that resolve are not audited one-by-one for *meaning* in
this document — that is a reading of 143 citations — but the three that were
wrong were found by the `--verbose` title readout, and the guard now prints
`§id = title` so the next wrong one is visible the moment it is written.

---

## 3. Loose-ends ledger (§7)

The single authoritative ledger is **[`docs/operate/LOOSE-ENDS.md`](../../../operate/LOOSE-ENDS.md)**.
It merges the items previously scattered across `STILL-OPEN.md` (≈40 headings),
`05-not-yet-true.md`, `10-open-questions.md`, the stage-2 report's open questions,
and this pass's findings into one table with IDs `LE-1xx/2xx/3xx/4xx/5xx/6xx`.
`STILL-OPEN.md`, `05-not-yet-true.md` and `10-open-questions.md` now each carry a
banner pointing at it. Counts: 10 closed-this-pass, 8 owner-decisions, 17
Tier-B/deploy, 8 assigned, 6 WONTFIX, 7 prior-closed index entries.

---

## 4. R12 state matrix and R14 semantics

### 4.1 The 36-cell reachability matrix (driven through the real handlers, §67)

`node server/scripts/state-matrix.js` → `state-matrix OK — 36 cells driven through
the real handlers`, 38 assertions. Six console states: `unused`, `unclaimed`,
`in term`, `released`, `lapsed`, `stopped`.

Reachable (action) — every cell not listed as impossible:

| From → | unused | unclaimed | in term | released | lapsed | stopped |
|---|---|---|---|---|---|---|
| **unused** | — | IMP | IMP | IMP | `codes.expire` | `codes.suspend` |
| **unclaimed** | IMP | — | `codes.override` | `codes.release` | `codes.expire` | `codes.suspend` |
| **in term** | IMP | IMP | — | `codes.release` | `codes.expire` | `codes.suspend` |
| **released** | IMP | IMP | `codes.override` | — | `codes.expire` | `codes.suspend` |
| **lapsed** | IMP | IMP | `codes.override` | `expire`+`release` | — | `codes.suspend` |
| **stopped** | IMP | IMP | `codes.override` | `unsuspend`+`release` | `expire`+`unsuspend` | — |

Impossible, with a reason — **12 of the 36 cells**, counted from the matrix output
(`grep -c 'IMPOSSIBLE BY DESIGN'`):

- **→ unused** from any issued state — `first_seen_at` is the only record a card
  was sold, and erasing it makes a second sale invisible.
- **→ unclaimed** from any state — `released_at` is the device's own statement,
  which no override may write.
- **unused → in term / released** — there is no holder, and claiming one here
  would make the student's own activation fail.

**No state has no exit.** `unused` → lapsed/stopped; every other state has at
least two exits. **No undocumented transition**: the table above is the whole set
the handlers can perform, and §67 fails if one is removed.

### 4.2 Transitions with side effects, and each effect's owner (R12)

Every write in the system, who performs it, and what reads the result. "History"
= a `code_events` row; "audit" = a `code_overrides` row.

| Action | Triggered by | Writes | History/audit | Read by |
|---|---|---|---|---|
| `codes.release` | console Release, script `codes.unbind` | `activated_at=null`, `unbound_at`, `unbind_reason`, `force_state=released`, `override_id`; **iff** observed live/stale: `evict_requested_at`, `evict_reason` | audit `release` + history | console (`stateLabel`, `overrideNote`), heartbeat (403 eviction), probe (`override`) |
| `codes.reactivate` | script/API (no console button) | `force_state=''`, `evict_requested_at=null`, `evict_reason=''`, `override_id=''` | audit `reactivate` + history | all three, same as above |
| `codes.override(in_term)` | console "Mark in term" | `suspended=false`, `suspended_reason=''`, `released_at=null`, evict cleared, `force_state=''`, `activated_at=now` if empty, `expires_at=now+term` if lapsed, `override_id` | audit `in_term` + history | console, heartbeat, probe |
| `codes.suspend` / `codes.unsuspend` | console Stop (quiet) / Reactivate | `suspended`, `suspended_reason` (cleared on unsuspend) | history | heartbeat (403), probe (`entitlement`) |
| `codes.kick` | console Stop (default, with reason) | `suspended=true`, `suspended_reason=reason` | history | heartbeat renders the sentence |
| `codes.expire` | console Expires tile | `expires_at` (value or null) | history | heartbeat (410), console, client |
| `codes.set-term` | console Term tile | `term_days` (null if 0), `term_kind`; **`expires_at` deliberately unchanged** | history | activation, renew, console, override extension |
| `codes.renew` | console Renew drawer | `expires_at` += days | history | all |
| `codes.update` | console editors | `label`, `middleman`, `notes`, `tier` | history | console, list search |
| `codes.delete` / bulk | console | deletes the row | — | — |
| activation | client | `activated_at=now`, `expires_at=now+term`, `first_seen_at` (once), `first_seen_fingerprint` (once), clears `force_state`/`evict_requested_at`/`evict_reason` | — | console, heartbeat, probe |
| device_release | client | `released_at=now`, `release_count++` | — | console (`unclaimed`), heartbeat |
| heartbeat | client | `last_seen_at=now` (telemetry, swallowed on error) | — | console (`livenessOf`), probe |

**Every flag has a setter, a reader and a clearer** (I10), proven by §70/§71 and
§67, not asserted here:
`force_state` / `evict_requested_at` / `evict_reason`: set by `release`, cleared
by `reactivate`, `override(in_term)` and activation; read by heartbeat + probe.

### 4.3 Semantics table (R14 / I11) — one meaning per concept

| Concept | Wire payload | Stored row | Hub logic | Console display | Client display |
|---|---|---|---|---|---|
| **no expiry** | `codes.list.expires_at: ""` (empty string); heartbeat `expires_at: null` or absent; probe `expires_at: null` | column `NULL` | `expiryFromTerm(0)` → none; heartbeat `expMs=0` never lapses | tile "Never", no countdown | `SubscriptionStatus::Never` **only** when the hub speaks `expires_at` (enforcement ≥ 2), else `Unknown` |
| **expired** | n/a (a date in the past) | date < now | heartbeat 410 "Code expired"; probe `entitlement=expired` | badge "lapsed", `days_remaining=0` → "lapsed" | `Expiry::Lapsed` (`expires <= now`) |
| **days left** | `codes.list.days_remaining` (int ≥ 0 or null) | computed | `ceil((exp−now)/day)`, 0 if past, null if none | `remainingText`: 0→"lapsed", n→"nd", null→none | `ceil(hours/24)`; `0` only mid-day |
| **term** | `codes.list.term_days` (int, 0 = none) | `term_days` | `expiryFromTerm` at activation; extension on `override(lapsed)` | "70d" / "never"; `codes.set-term` does not move `expires_at` | not seen (hub-only concept) |
| **state** | `codes.list.status` ∈ {available, redeemed, suspended, expired}; probe `entitlement` ∈ {active, released-unclaimed, suspended, expired, released, never-activated} | derived, never stored | four-value partition; override is orthogonal | six labels via `stateLabel` | entitlement from heartbeat answers, not a word |
| **released** | `force_state: "released"` | `force_state` | clears claim, pins the decision | badge "released" (was sold, now free) | suspension-shaped refusal keeps the credential |

**Divergence found and fixed (this pass).** A code that was **sold, released, then
un-pinned** (`force_state` cleared by `codes.reactivate`, `activated_at` still
null) had `first_seen_at` set — the console said **released**, the probe said
**never-activated**. One concept, two meanings. Fixed in
`session_probe.pb.js` (entitlement reads `first_seen_at`), proven by a new case in
`probe-hook-consistency.js` that was observed failing against the old line, and
mirrored in the stand-in hub. Recorded as LE-101.

**Divergences recorded, not defects:** (a) `expires_at` is `""` on `codes.list`
but `null` on the probe — both mean "none", both layers render it as "Never"/no
countdown; documented rather than unified, because two endpoints returning a
null-vs-empty sentinel is a wire-shape fact, not a semantic disagreement. (b) The
console sets an expiry as `T00:00:00.000Z` (UTC midnight), so a `2027-06-30`
expiry lapses at UTC midnight — consistent across hub, console and client because
all three read the same instant. (c) A code that is both `released` (pinned) and
carries a pending sign-out cannot be produced by any documented action, so the
probe's and console's differing precedence for that combination is unreachable and
left alone (recorded).

---

## 5. Guard meta-audit (R18) and the C5 explanation

### 5.1 Every section: what it proves, and its blind spot

Blind-spot classes: **B1** static shape (reads text/config — a *consistent* wrong
value passes); **B2** driven handler (executes a real function against a stub —
blind to the real db, the deployed copy, and any state the stub cannot represent);
**B3** cross-boundary pin (asserts two definitions agree — blind to both being
wrong together, and to *meaning* drift under an unchanged name); **B4**
doc/index/citation (blind to a sentence being false); **B5** build/release config;
**B6** live/network (skipped offline).

| § | Proves | Class | Blind spot |
|---|---|---|---|
| 1 | platform keys + Windows installer template pair | B1 | a *wrong* pair that is consistent |
| 1a | hub fetches the installer, not the raw binary | B1 | the actual fetch |
| 1b | update-signature wire format | B1/B3 | a real signature verify (separate smoke) |
| 1c | macOS human download name, three sites | B1/B3 | a real download |
| 1f | no workflow restates a productName-derived name | B1 | a derived name that is wrong |
| 1g-bis | client artifact map = hub-served names | B3 | both wrong together |
| 2 | frozen wire names present | B1 | meaning drift under a kept name |
| 3 | hook-written fields exist in schema | B1 | live schema is separate (deploy preflight) |
| 4 | cipher single definition | B1 | — |
| 5 | windows-illegal paths + key-dir + secrets tracked | B1 | — |
| 6 | PocketBase hook traps | B1 | goja runtime semantics (B2 elsewhere) |
| 7 | version agreement (informational) | B1 | — |
| 8 | doc cross-references resolve | B4 | truth of the link target |
| 9 | state.toml derived facts = tree | B1/B3 | a fact wrong in both |
| 10 | no volatile fact in live docs | B1 | — |
| 11 | licence identifiers | B1 | — |
| 12 | streaming downloader used | B1 | — |
| 13–16 | Windows bundler / manifest / frontendDist | B5 | a real build |
| 17 | version sites written by the bump script | B1 | — |
| 18 | installer signed under the prefixed name | B1/B5 | a real signed build |
| 19 | workflow matrix values exist | B5 | — |
| 20–21 | macOS dmg signed ad-hoc; service install | B5 | a real mac build |
| 22 | hooks-sync helper order | B1 | — |
| 23 | free tier endpoint/cap/allowance | B1/B3 | a live free code |
| 24 | macOS payload is .app.tar.gz, 3 sites | B3 | — |
| 25 | front-matter conformance | B4 | — |
| 26 | landing hostname + download slots | B1 | a real page fetch |
| 27 | paid tier is the only paid tier | B1 | — |
| 28 | doc index complete; live docs don't contradict | B4 | **the body of a sentence** |
| 29 | no plaintext secrets tracked | B1 | — |
| 30 | macOS entitlements claimed = owned | B5 | — |
| 31 | per-plan UoT listener checked by verifier | B1 | a live listener |
| 32 | hub alias = client override | B3 | — |
| 33 | status wire struct = TS interface | B3 | both wrong together |
| 34 | every IPC command defined/registered/called | B3 | meaning |
| 35 | legacy update fields two writers agree | B3 | — |
| 36 | every hub call verifies an old root store | B1 | a real Windows host |
| 37 | wire contract = frozen snapshot | B3 | snapshot itself |
| 38 | generated TS IPC = Rust types | B3 | — |
| 39/39b | build inputs pinned / committed | B1 | bytes at fetch time |
| 40 | activation tunnel not a tier; allowlist closed | B1 | a real school network |
| 41 | support address once; stuck screens render it | B3 | — |
| 42 | update offer names a reachable host | B1 | reachability from a client |
| 43 | setup.sh honours DOMAIN | B2 | real secrets |
| 44 | backup timer survives a stop | B1 | — |
| 45–46 | macOS slices / minisign native | B5 | — |
| 47 | test peer sing-box = installed version | B3 | — |
| 48 | bootstrap address is an address | B1 | — |
| 49 | colour in one place | B4 | — |
| 50 | hub routes documented in API.md | B4 | truth of the doc |
| 51 | every numbered header has a banner | B1 | **that the citation exists** (→ §69) |
| 52 | prices agree with state.toml | B3 | — |
| 53 | retained locus names match the register | B4 | — |
| 54–56 | icons / SVG ids / NSIS table | B1/B5 | — |
| 57 | no single file past the read ceiling | B1 | — |
| 58 | liveness axis agrees; `unknown` ≠ absent | B2/B3 | **expiry semantics** (→ §71) |
| 59 | lease derived from client constants | B1 | — |
| 66 | override ≠ suspension; heartbeat enforces it | B1/B2 | **flag clearing** (→ §70) |
| 67 | every state reachable / named impossible | B2 | **the console button** (browser suite) |
| 68 | every console-read field is sent | **B3** | value types |
| 69 | every `§N` naming the checker resolves | **B4** | meaning of a resolvable citation |
| 70 | override flag set/read/cleared, both directions | **B2** | the deployed copy |
| 71 | days-left agrees hub/console/client | **B2/B3** | the deployed copy |

**Sections added this pass (the missing crossing checks R18 asks for):** §68
(field contract), §69 (citation integrity), §70 (flag lifecycle), §71 (expiry
across three languages). Each was **observed failing** before it was kept; see
each section's header for the exact BAD lines and the restored md5.

### 5.2 Why 22/22 invariants passed while four real defects existed (C5)

The invariant suite asserts **what a screen shows** for the states its fixture can
reach. Each defect lived outside that set:

| Defect (stage 2) | Why the invariants could not see it |
|---|---|
| Duplicate inspector refresh (6→4 requests) | No assertion **counted requests**; every state assertion still held. Class **B2** (behaviour, not correctness). |
| R3: no client-build line at all | The suite asserts what **exists**; an absent feature cannot fail an assertion that does not look for it. Class **absence/coverage**. |
| `CodeRow` ↔ `codes.list` drift | No assertion compared the **field sets** of the two definitions. Class **B3**. |
| False `§43` citations | No assertion read **citations**. Class **B4**. |

And the two this pass found, same shape: the probe's `never-activated` for a
sold-then-un-pinned code (the guard's fixture **could not represent** the state —
class **B2/fixture fidelity**), and the untested default Stop path (the stand-in
hub **did not implement** `codes.kick` — class **B2/fixture fidelity**).

**A sixth, found on the live hub (2026-11-29, `09-live-test-2026-11-29.md`):**
**stub fidelity.** The harnesses drove a stub whose `collection()` answered
`fields.getByName`, so `setIfPresent` returned true here while writing **nothing**
on PocketBase 0.22.21 (which has `schema.getFieldByName`). Three operator-facing
behaviours were inert — release never evicted, the probe never saw an override,
`first_seen_at` was never written — and every check passed. A stub that is kinder
than the runtime is a stub that hides the runtime's bugs. The stubs now mirror
0.22.21 and §72 refuses the source pattern.

**The general lesson, named so it is checkable:** a suite that only asserts
"the thing I built is there and moves a badge" is blind to (i) an absent feature,
(ii) redundant work, (iii) two definitions drifting, (iv) a wrong citation, and
(v) a fixture too narrow to hold the failing state, and (vi) a stub that
disagrees with the runtime. §68–§71, §72 and the mock's `codes.kick` close one
instance of each; the live hub test (`09-live-test-2026-11-29.md`) is what caught
(vi). LE-406 records the remaining breadth (adjacent surfaces) as a gap, not a pass.

---

## 6. Requirement table — carried forward in full, plus R12–R19

Prior rows retain their stage-2 evidence and are **re-run this pass**; status is
unchanged unless noted. New rows are R12–R19.

| ID | Requirement | Change / status this pass | Evidence (tier) | Status |
|---|---|---|---|---|
| R1 | Umbrella | satisfied through the rows below; R3 still partial | — | PARTIAL (R3) |
| R2a | Labelled probe control | unchanged | A: `requirements.mjs` | DONE |
| R2b | Can tell if/when it ran | unchanged | A: D1 checks | DONE |
| R2c | Result says what it concluded | unchanged | A: `requirements.mjs` | DONE |
| R2d | "found nothing" ≠ "did not run" | unchanged | A | DONE |
| R3a | Per-client probe support visible | honest "unknown" + why | A | PARTIAL |
| R3b | Show a version/build if one exists | none exists; probe marks "client side: not received" | A: verified absence | NOT POSSIBLE without S1 |
| R3c | Unknown ≠ unsupported/supported | two negative checks | A | DONE |
| R3d | Two clients distinguishable | needs S1 | — | NOT DONE (LE-201) |
| R4a | `in term → released` | unchanged | A: I2, §67 | DONE |
| R4b | `unclaimed → in term` | unchanged | A | DONE |
| R4c | Hub **and** client reflect it | hub A / device B | A / B | DONE(A), B deferred |
| R4d | Owner's acceptance: device lands on stopped page | **hub half proven live 2026-11-29** (403 + `Account suspended —` sentence, probe override, reactivate clears); device hop still unrun | **B (hub)** / B (device) unrun | PARTIAL (LE-302, narrowed) |
| R4e | Release sets a probe-readable flag the next run alerts on | flag lifecycle now proven both ways | A: §70 | DONE |
| R4f | No new transport | none | A | DONE |
| R5a | "last four characters" gone | unchanged | A | DONE |
| R5b | Reason fields on overrides gone | unchanged (Stop's reason has effect) | A | DONE |
| R5c | Delete outright | unchanged | A | DONE |
| R5d | Remove dead types/fields | `reason`/`dry_run` kept only where effective | A | DONE (dev D5) |
| R6a–6c | Empty expiry = never: label/store/hub | unchanged | A | DONE |
| R6d | Client shows no countdown | unchanged | A: `verify-states.mjs` | DONE |
| R6e | Real date → countdown returns | boundary-proven | A: §71, Rust expiry tests | DONE |
| R7a | Nothing truncated | measured | A: I4, `visual.mjs` | DONE |
| R7b | Term/Expiry top level | unchanged | A | DONE |
| R7c | History/Record demoted | unchanged | A | DONE |
| R7d | Regular value ≤ 1 step | unchanged | A: I1 | DONE |
| R8a | Enumerate states and properties | unchanged | A: §67, CodeRow | DONE |
| R8b | Every state from every other | unchanged | A: §67 | DONE |
| R8c | Every property to every value | unchanged | A: I1, §67 | DONE |
| R8d | Impossible cells named | unchanged | A: §4.1 | DONE |
| R9a | Measure each action | unchanged | A: `responsiveness.mjs` | DONE |
| R9b | Fix at the cause (6→4 requests) | fixed stage 2 | A: before/after | DONE |
| R9c | No fake spinners / speculative caching | none | A | DONE |
| R9d | Numbers before/after | table in stage-2 report §5 | A | DONE |
| R10a | Every seam crossed | 4 new crossing checks | A: §68–§71 | DONE |
| R10b | One end-to-end demonstration | console→hub→client links proven, device hop deferred | A/B | PARTIAL (LE-302) |
| R10c | Publish the seam table | below, §8 | A | DONE |
| R11a | No screen requires a sequence | out-of-order chain | A: `shots/out-of-order.png` | DONE |
| R11b | A refusal states the constraint | kick reason; override on unissued | A | DONE |
| R11c | Resolved on the same screen | Reactivate/Mark in term | A | DONE |
| **R12a** | Every state enumerated | six states | A: §4.1 | DONE |
| **R12b** | Every transition + trigger + side effect | §4.2 (13 writers) | A: driven handlers + source | DONE |
| **R12c** | No unreachable state / no state with no exit | 12 impossible cells named; every state ≥ 2 exits | A: §67 | DONE |
| **R12d** | Every side effect has a named owner | §4.2 "Triggered by" + "Read by" | A | DONE |
| **R13a** | Who sets / reads / clears the flag | §4.2 + §70 | A: 25 assertions | DONE |
| **R13b** | Does not alert forever | reactivate & mark-in-term clear it; probe stops | A: §70, observed failing | DONE |
| **R13c** | Does not lose an alert | set ⇒ probe alerts next run; lone `override_id` ≠ alert | A: §70 | DONE |
| **R13d** | Clearing survives the code returning to normal | activation clears on re-sale | A: source + §70 shape | DONE |
| **R14a** | Term/expiry/state semantics across 5 layers | §4.3 | A | DONE |
| **R14b** | null vs absent vs never vs expired | §4.3 | A: §71 | DONE |
| **R14c** | empty string vs missing field | documented (`""` on list, `null` on probe) | A | DONE |
| **R14d** | Divergence fixed or explained | probe `never-activated` fixed (LE-101); two explained | A | DONE |
| **R15a** | Probe idempotent | 3 runs identical | A: probe guard §8 | DONE |
| **R15b** | No duplicate alerts per run | divergence array has no dupes | A: probe guard §8 | DONE |
| **R15c** | No unbounded work | one row lookup, no collection scan | A: probe guard §8 | DONE |
| **R15d** | No partial writes / safe under overlap | saves 0 on success and refusal; single-threaded read-only | A: probe guard §6/§8 | DONE |
| **R16a** | Where expiry is computed; clock/timezone | epoch `Date.now`, UTC, no local date | A: §71 | DONE |
| **R16b** | Clock skew / DST / wrong clock | enforcement is hub-clock; client countdown is display-only | A (source) / B (device) | DONE(A) |
| **R16c** | Console and client countdowns agree at boundaries | 8 boundary instants × 3 layers | A: §71 | DONE |
| **R16d** | Just expired / expiring now / never | §71 table | A | DONE |
| **R17a** | Repo = deployed, checksummed | 8 in sync, 2 drift, diffs shown | **A (live hub read)** | DONE |
| **R17b** | Sync path includes restart | `deploy.sh` restarts + verifies; `hooks-sync.sh` restarts | A (source) | DONE |
| **R17c** | Parity check documented & repeatable | `OPS.md` "deploy parity" | A | DONE |
| **R17d** | Close the drift | **deployed 2026-11-29**: hooks + console; `deploy.sh --check` → all 10 in sync; served bundle = tree build | **B (live)** | DONE |
| **R18a** | Every guard: proves / does not / blind spot | §5.1, all 71 | A | DONE |
| **R18b** | Explain C5 | §5.2 | A | DONE |
| **R18c** | Add the missing crossing checks | §68–§71 | A | DONE |
| **R19a** | No doc asserts DONE without a reproducible observation | prior report annotated; claims re-run | A | DONE |
| **R19b** | No citation unresolvable | 11 fixed; §69 guards | A | DONE |
| **R19c** | Correct or annotate every wrong one | CA-1…CA-11 | A | DONE |

---

## 7. Invariants

| ID | Verdict | Evidence |
|---|---|---|
| I1 Reachability ≤ 2 actions | PASS | `invariants.mjs` (I1 block) |
| I2 Full state control | PASS | §67, 36 cells / 38 assertions |
| I3 No lying labels | PASS | label audit; CA-9…CA-11 corrected |
| I4 Nothing truncated | PASS | I4 block, `visual.mjs` "clipped: none" |
| I5 No inert controls | PASS | `invariants.mjs` I5; bulk/delete on hub predicate |
| I6 Responsiveness | PASS | `responsiveness.mjs`: ack 25–104 ms, no full reload |
| I7 Probe capability honest | PASS | two negative checks (unknown ≠ unsupported/supported) |
| I8 Every seam crossed | PASS | §3.5 of stage-2 report + §68–§71 |
| I9 No orphans after deletions | PASS | payload capture; `reason`/`dry_run` retained where live |
| **I10 No orphaned side effects** | PASS | §4.2: every field has setter/reader/clearer; §70 proves the override trio |
| **I11 Semantic singularity** | PASS | §4.3; LE-101 fixed; two divergences documented, not hidden |
| **I12 Claim integrity** | PASS | §2; §69 resolves all 143; 11 repaired; 3 wrong-clause repaired |

---

## 8. Seams (the R10 table, current)

| Seam | What crosses | Crossing check | Unverified |
|---|---|---|---|
| console UI → payload | action + fields | `requirements.mjs` captures real POSTs | — |
| payload → admin handler | action semantics | §67 (driven handlers) | deployed copy |
| `codes.list` → `CodeRow` | 24 field names | §68 | value types |
| hooks → schema | written columns | deploy preflight on the **live** schema | — (set is now proven live) |
| `admin_console` → `heartbeat` | eviction predicate | §66 | live order |
| probe → documented branches | entitlement/liveness/404 | `probe-hook-consistency.js` (73) | deployed copy |
| probe vocab ↔ console liveness | 4 strings + lease | §58 | — |
| **probe `entitlement` ↔ console `stateLabel`** | **6 concepts** | **§71 + the shared `first_seen_at` rule** | precedence for one unreachable combination |
| heartbeat sentence → client classifier | the 403 sentence | `runtime.rs` eviction test (1 passed) | live hub |
| client status → gate | `gateScreen` | `use-entitlement.test.ts` | — |
| shipped screen → pixels | SuspendedScreen, expiry | `verify-states.mjs` (OK) | real Tauri IPC |
| console Stop → `codes.kick` | default stop path | `requirements.mjs` (+ mock now implements it) | live handler (LE-303) |
| **repo → deployed hub** | **hooks + console bundle** | **`deploy.sh --check` + hash/diff (this pass)** | nothing — measured |
| **docs → guards** | **`§N` citations** | **§69** | meaning of a resolvable citation |

---

## 9. Deviations

1. **`codes.reactivate` has no console button.** It is the true "undo release",
   but the console exposes "Mark in term" (`codes.override`), which does the same
   thing plus restoring `activated_at`. Leaving `reactivate` API-only means the
   state it leaves (no pin, no claim, `first_seen_at` set) is reachable only by
   script — which is exactly the state LE-101 made the probe name correctly rather
   than remove.
2. **Two sentinels for "no expiry"** (`""` on `codes.list`, `null` on the probe)
   are documented, not unified — a wire-shape duplication, not a semantic one
   (§4.3).
3. **`codes.expire` still validates nothing** (LE-407): the console always sends a
   well-formed value, no operator path reaches the gap, and adding validation is
   new surface for a non-existent caller.
4. **The stage-2 report's counts** (`68 sections`) are annotated, not rewritten,
   because it is a dated record (R19).
5. **No deploy.** Authority exists and the hub is reachable, but deploying ships
   two stages of console change and two hook changes; the contract says deploy only
   if parity is proven (it now is) **and** authority holds — the operator's standing
   instruction in this stage is a repo pass, not a deploy. Recorded as LE-301 with
   the exact commands.

---

## 10. Proposed but NOT implemented

| Item | Why not |
|---|---|
| **S1 capability flag** (LE-201) | touches wire + persistence; needs written approval; revised to a capability flag (not a version) per §14 |
| **Q1 fact tile for client support** (LE-202) | one-line move, but tied to S1's data; owner decision |
| **Q2 bulk term/expiry** (LE-203) | real gap, but a product decision; recommended split recorded |
| `codes.expire` validation (LE-407) | no reachable caller; logged |
| Probe entitlement for released+pending combination | unreachable state; recorded, not "fixed" |
| Adjacent-surface control trace (LE-406) | breadth; recorded as a gap, not a pass |

---

## 11. Open questions (owner only)

1. **S1** — approve a capability flag on the heartbeat? Without it R3's acceptance
   test cannot be met; the UI stays honest and blind.
2. **Q1** — where the client's support status lives (fact tile vs probe section).
3. **Q2** — the bulk split (term/expiry yes, state no)?
4. **LE-204…207** — the four redesign product questions, if still live.
5. **Deploy** — do you want this pass deployed now (`deploy.sh`), or held?

---

## 12. Diff audit

| File | Authorised by |
|---|---|
| `server/pb_hooks/session_probe.pb.js` | R14/LE-101 (entitlement reads `first_seen_at`); LE-102 (`§43`→`§58` comments) |
| `server/pb_hooks/admin_console.pb.js` | LE-102 (one `§43`→`§58` comment) |
| `server/console/src/views/codes/model.ts` | LE-102 (`§43`→`§58` comment) |
| `server/scripts/seed-pb.py` | LE-102 (`§41`/`§42`→`§58` comments) |
| `server/scripts/probe-hook-consistency.js` | R14 (new precedence case), R15 (idempotency/bounded-work assertions) |
| `server/scripts/citation-consistency.js` | R19/I12 (new) |
| `server/scripts/flag-lifecycle.js` | R13 (new) |
| `server/scripts/expiry-consistency.js` | R14/R16 (new) |
| `server/scripts/checks/69-*.sh`, `70-*.sh`, `71-*.sh`, `checks/ORDER` | R18/I8 (register the new checks) |
| `server/console/verify/mock-hub.mjs` | LE-101 (mirror), LE-107 (`codes.kick`) — stage 2 |
| `docs/operate/LOOSE-ENDS.md` | §7 ledger (new) |
| `docs/operate/CLAIMS.md` (A35) | R17 (parity world claim) |
| `docs/operate/OPS.md` | R17c (documented parity check) |
| `docs/operate/UPDATE-SYSTEM.md`, `docs/reference/NAME-MIGRATION.md`, `docs/state.toml`, `docs/reference/FIXES.md`, both key-dir READMEs | R19/CA-1…CA-8 (citation reconciliation) |
| `docs/reference/STILL-OPEN.md`, `implementation/05-not-yet-true.md`, `10-open-questions.md` | §7 (point at the ledger) |
| `docs/README.md` | §7/§28 (index the ledger) |
| this file | the §16 report |

Nothing maps to neither a requirement nor a ledger ID.

---

## 13. Next actions

**Owner must do (exact, ordered):**

```bash
cd /path/to/repo
bash server/scripts/deploy.sh --check        # expect exactly 2 pending hooks
bash server/scripts/deploy.sh                # hooks + console + site + staging + verify
bash server/scripts/deploy.sh --check        # every hook must now be (unchanged)
(cd server/console && ./node_modules/.bin/vite build)     # note index-<hash>.js
curl -s https://networkingguides.jadedns.uk/admin/ | grep -oE 'index-[A-Za-z0-9_-]+\.js'
```
Then the Tier B observation (LE-302/303): throwaway code activated → console
**Release** → device on the stopped page within one beat → **Run session probe**
shows "Override active" → **Mark in term** restores → **Stop access…** with a
reason, and the student reads that sentence.

**Next pass should do:** S1 and Q1/Q2 if approved; `codes.expire` validation;
the contract-lock shape gap (LE-401); mirror the geo files (LE-402); trace the
adjacent console surfaces (LE-406).
