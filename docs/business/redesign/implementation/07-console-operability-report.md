# Console operability: what was found, what changed, what is proven

```
audience:    builder
status:      design-record
authoritative-for: the R1–R11 / I1–I9 audit of the code-management console in this pass
verified-against: server/console/src, server/pb_hooks, client/src, client/src-tauri/src,
                  server/scripts/check-consistency.sh (68 sections), the browser harnesses
```

This is the report the task contract (`§9`) asks for. It is deliberately long:
a requirement that disappears is worse than one marked PARTIAL. Everything below
is either a `file:line`, a command with its output, or the word **unverified**.

**Method note, because it decides how much the green lines are worth.** The
suites in `server/console/verify/` drive the real console in headless Chromium
against `mock-hub.mjs`, a stand-in that mirrors the hook's actions. They prove
what an operator sees and does. They do **not** prove the hook; that is
`check-consistency.sh` (which lifts and drives the real handlers) and the live hub
(Tier B). Where a claim rests on the mock, it says so.

---

## 1. System map, and what Phase 0 found

### 1.1 The path, with files

| Layer | File | What it does |
|---|---|---|
| Admin UI shell | `server/console/src/App.vue`, `router.ts`, `nav.ts` | routes under `/admin/`, URL is the query |
| Codes list | `server/console/src/views/Codes.vue` | filters, facets, bulk delete, the rail's host |
| Inspector | `server/console/src/views/codes/Inspector.vue` | one code: facts, verdict, actions, probe |
| Drawers | `views/codes/{Renew,Stop,Create}Drawer.vue` | the three mutations that need more than one field |
| State model | `views/codes/model.ts` | `stateLabel`, `livenessOf`, `conflictOf`, `overrideNote` |
| Data layer | `views/codes/data.ts` | `load`, `fetchCode`, `fetchHistory`, `act` |
| Transport | `src/api.ts` | one POST to `/api/admin/console`, `runSessionProbe` to `/api/session-probe` |
| Hub API | `server/pb_hooks/admin_console.pb.js` | `action` switch: list, release, override, kick, suspend, reactivate, set-term, expire, delete… |
| Persistence | PocketBase `codes`, `code_overrides`, `code_events`, `activation_attempts`, `update_config`, `releases`, `tier_configs` | via `server/scripts/seed-pb.py` |
| Hub runtime | `server/pb_hooks/heartbeat.pb.js` | writes `last_seen_at`, answers 410 expired / 403 suspended / 403 evicted, update signal |
| Hub diagnostic | `server/pb_hooks/session_probe.pb.js` | read-only two-axis report, `reason_code` |
| Client beat | `client/src-tauri/src/chrysalis/heartbeat.rs` | `beat()` (:488), `classify_response` (:702) |
| Client gate | `client/src/hooks/use-entitlement.ts:107` | `gateScreen` picks the screen |
| Client screens | `client/src/pages/suspended.tsx`, `components/layout/layout-subscription.tsx` | stopped page, expiry sentence |
| Client expiry | `client/src-tauri/src/chrysalis/expiry.rs`, `cmd/chrysalis.rs:568` | `Never` vs countdown |

### 1.2 §3.6 — what a client reports (the factual basis for R3)

- **Heartbeat carries no version.** `heartbeat.rs:488` builds
  `{ code, fingerprint, token: "" }` — `token` is a frozen empty field. No build,
  no platform, no capability.
- **The hub stores no build.** No `app_version` in any hook except as a
  pass-through in the probe response (`session_probe.pb.js:519`), and
  `seed-pb.py` has no version column.
- **The probe's `client` block exists but is client-initiated.** `probe.rs:60`
  sends `app_version: env!("CARGO_PKG_VERSION")` when the *student* runs the
  probe from Account. The hub echoes it (`client_view`) and — by design, the
  probe writes nothing — discards it.
- **Consequence.** From the console, the installed build and therefore probe
  support are **not knowable today**. That is R3's finding, and the reason its
  "unknown" is honest rather than lazy.

### 1.3 §3.7 — the job, in the owner's terms

No announced procedure; work is in person; codes change constantly. The operator
is, day to day:

1. finding one code among many (by name/middleman, not by code string);
2. telling a student what state their key is in, during a call;
3. correcting a state that a formal flow would not produce (released, re-sold,
   chargeback, mistaken stop);
4. setting term and expiry by hand, repeatedly;
5. deciding whether the app on the student's machine is the thing being
   diagnosed, or an old build;
6. finding out whether an action actually reached the device.

Anything invented for §10 had to serve one of these six, cited by number.

---

## 2. Decision record (§4) and critical review (§7)

### 2.1 Decision record

| # | Phrase as written | Restatement | Readings | Resolved as | Chosen | Why | Reversible? | Confidence |
|---|---|---|---|---|---|---|---|---|
| D1 | "state changes do not take effect" | an operator action must move the derived state and the client must obey | (a) UI does not repaint (b) hub does not persist (c) client ignores | all three checked separately | (a) measured and fixed: duplicate refresh; (b) `state-matrix.js` §67 drives the handlers; (c) `runtime.rs:995` + client harness | the three failures have three different owners; "fixed the UI" would have left (b)/(c) | yes | high |
| D2 | "not enough options / versatility" | the properties the model can hold vs the actions offered | (a) more buttons (b) reachable states | (b) | 6×6 matrix, 36 cells driven; impossible cells named | buttons are not capability; a matrix is checkable | yes | high |
| D3 | "no indication the client has a build with the probe" | show what is known about the installed build | (a) show a version (b) show support (c) show unknown | (c) + nomination S1 | no fact exists to show; inventing one touches wire+persistence (§10 approval) | (a)/(b) would be fabricated | yes | high |
| D4 | "janky and unresponsive" | measure per action | (a) latency (b) redundant work | (b) found, (a) measured | removed the duplicate panel refresh: 6 → 4 requests | the cause was two refreshes of the same data, not a slow hub | yes | high |
| D5 | "reflected properly" | the client's rendered state changes through its existing update path | (a) heartbeat (b) push | (a) | no transport added (R4a) | a new channel is forbidden by the contract | yes | high |
| D6 | "clear labelling" | a newcomer predicts the control's effect from the label | one reading | label audit, table 3.2 | badge/verb vocabulary made explicit ("released", not "unused") | the badge and the sentence must name the same fact | yes | high |
| D7 | "breathing room" | reachability and full state control | (a) whitespace (b) actions | (b) | I1 ≤ 2 actions; I2 matrix | whitespace is not a capability | yes | high |
| D8 | "Term and Expiry behind Manual override" | they were never automated, so they are not overrides | one reading | top-level editable tiles | R7b | grouping them was misdirection, not layering | yes | high |
| D9 | "Empty expiry = never, end to end" | empty must mean never in label, store, hub view and client | one reading | `SubscriptionStatus::Never` when hub speaks expiry (`cmd/chrysalis.rs:568`) | the client's countdown came from an absent date | yes | high |
| D10 | "Reason fields have no impact" | the reason on an **override** changed nothing | one reading | delete the override reason; keep `codes.kick`'s | `codes.kick`'s reason **is** the student's sentence (`heartbeat.pb.js:200`) — deleting it would remove an effect | yes | high |
| D11 | "no truncated captions" | measured, not eyeballed | one reading | every leaf element's scroll box compared to its client box | the check that caught "sign-out re…" | yes | high |
| D12 | R9's "fix at the cause" | for each measured delay, name the function | one reading | `refreshAll()` + the handler's own `refresh()` both refetched the panel | see D4 | yes | high |

### 2.2 §7 — think twice, in writing

1. **Smallest change per acceptance test.** R9: delete one duplicate call path
   (2 lines + 1 binding). R3: one paragraph + one probe-result field. R10: one
   guard (§68). R4/R6/R7/R8 were already at their smallest in the previous passes;
   this pass verified them rather than rewriting them.
2. **Where each behaviour is generated.** Badge: `model.ts:stateLabel`. Liveness:
   `model.ts:livenessOf`. Eviction: `heartbeat.pb.js:154`. Override audit:
   `admin_console.pb.js:1188` (`codes.release`), `:1530` (`codes.override`).
   Expiry sentence: `cmd/chrysalis.rs:classify_subscription`. Screen choice:
   `use-entitlement.ts:107`.
3. **Conflicts.** R9 ("fewer requests") vs R4/I2 ("the list must agree after a
   change") — resolved by keeping one list reload and one panel reload, removing
   only the second panel reload. R5 ("delete the reason field") vs the Stop
   drawer ("the reason is the message") — resolved by effect: delete where inert,
   keep where it reaches the student (D10).
4. **Am I changing this because a requirement demands it?** The only edit made for
   tidiness is a stale comment in `Codes.vue` that contradicted its own code; it is
   part of the R9 change, not a separate tidy-up.
5. **R4's consumers of code state.** Console list, console inspector, heartbeat
   (eviction + suspension + expiry), `session_probe`, `activation.pb.js`,
   `device_release.pb.js`, and the client's store/gate. Each is named in the seam
   table (§3.5).
6. **R9's actual causes.** Measured, not guessed: the panel refetched itself twice
   (`refreshAll` → `inspector.reload()` **and** the handler's `await refresh()`),
   which produced byte-identical request pairs. Evidence: the logged sequence
   `codes.release | codes.list | codes.list | codes.history | codes.list | codes.history`.
7. **Assumptions not verified.** Every Tier B observation (a real device obeying a
   real hub); that the deployed console build is the one in the tree (it is not —
   see §5); that `codes.kick`'s live handler behaves as the source says.
8. **§10 survivability.** S1 (build reporting) is depended on by R3's acceptance
   test, so it is a *hidden requirement* by §7.8 — the contract itself resolves
   this by ordering it into §10 (`R3`: "make the smallest sufficient addition a
   §10 item"), which is why it is proposed and **not built**.

---

## 3. Audit tables

### 3.1 Controls in the affected surfaces

Effect = what observable state it changes. Evidence = the check that exercised it.

| # | Control | Effect | Evidence |
|---|---|---|---|
| 1 | list: search box | filters rows | `drive.mjs` 48/48 |
| 2 | list: plan filter | filters rows | `drive.mjs` |
| 3 | list: state filter | filters rows (Available/In term/Lapsed/Stopped) | `drive.mjs`, `invariants.mjs` I3 |
| 4 | list: middleman filter | filters rows | `drive.mjs` |
| 5 | list: All / ≤7d / ≤30d | switches to the renewal window | `drive.mjs` |
| 6 | list: Columns menu | shows/hides columns | `drive.mjs` |
| 7 | list: row click | selects, paints the rail | `responsiveness.mjs` (90 ms) |
| 8 | list: Renew (row) | opens RenewDrawer | `workflows.mjs` 16/16 |
| 9 | list: bulk checkbox | selects any row; term/expiry/Delete carry their own eligibility | `invariants.mjs` I5 |
| 10 | list: bulk Clear | clears selection | `drive.mjs` |
| 11 | list: bulk Delete… | deletes any selected row except one held now | `workflows.mjs` |
| 12 | list: empty-state buttons | clear filters / create | `drive.mjs` |
| 13 | command palette (⌘K) | finds a code by name | `drive.mjs` |
| 14 | keyboard j/k/⏎/esc | moves selection / renews / closes | `workflows.mjs` |
| 15 | inspector: ✕ | closes the rail | `drive.mjs` |
| 16 | inspector: Expires tile | opens the date editor in place | `requirements.mjs`, `invariants.mjs` I1 |
| 17 | inspector: Term tile | opens the days editor in place | same |
| 18 | inspector: Set expiry / Cancel | writes `expires_at` / closes | `requirements.mjs` (60 → 130 ms) |
| 19 | inspector: Set term / Cancel | writes `term_days` | `invariants.mjs` |
| 20 | inspector: Renew… | opens RenewDrawer | `workflows.mjs` |
| 21 | inspector: Stop access… | opens StopDrawer | `requirements.mjs` (new) |
| 22 | inspector: Reactivate | lifts a suspension | `requirements.mjs` (`stopped → lapsed`) |
| 23 | inspector: Release | clears the claim **and evicts a live device** | `requirements.mjs`, `invariants.mjs` I2 |
| 24 | inspector: Mark in term | restores the claim; the way back | `requirements.mjs` (47/47) |
| 25 | inspector: Run session probe | runs the read-only probe, renders the result | `requirements.mjs` |
| 26 | inspector: Name / Plan / Middleman / Notes | edits the row | `workflows.mjs` |
| 27 | inspector: Save / Discard | writes / resets | `workflows.mjs` |
| 28 | inspector: Delete… + confirm | deletes any code; the audit row outlives it | `invariants.mjs` I5 |
| 29 | inspector: History fold | reveals the audit trail | `requirements.mjs` |
| 30 | inspector: Record fold | reveals provenance | `requirements.mjs` |
| 31 | Stop drawer: "Tell them why" | toggles the message | `requirements.mjs` (new) |
| 32 | Stop drawer: reason textarea | **is** the student's sentence | `requirements.mjs` + `heartbeat.pb.js:200` |
| 33 | Stop drawer: example chips | fill the reason | source reading |
| 34 | Stop drawer: Stop access | suspends with the message | `requirements.mjs` (new) |
| 35 | Create drawer: count/tier/middleman | mints codes | `workflows.mjs` |
| 36 | Create drawer: Create / Copy all / Download CSV | writes / copies / exports | `workflows.mjs` |
| 37 | Renew drawer: presets, days, Done, Cancel | extends expiry | `workflows.mjs` |

**Adjacent surfaces** (Today, Renewals, Distribution, settings: Tiers, Releases,
Maintenance) are outside §5's affected surfaces and were **not modified**.
`drive.mjs` visits every route and asserts no page errors; individual controls on
those pages were not re-verified in this pass — recorded as a gap, not a pass.

### 3.2 Behaviour-describing labels

| Label | Claims | Verified |
|---|---|---|
| badge "released" | the code was sold and freed; not "unused" | `model.ts:stateLabel` + `requirements.mjs` |
| badge "unclaimed" | a sign-out is recorded and unclaimed | `model.ts` + `invariants.mjs` I3 |
| badge "stopped" | an operator cut it off | `invariants.mjs` I2/I5 |
| "In use. Nd left in the term." | entitlement, not liveness | `Inspector.vue` `verdict` + I3 check |
| "checked in 6m ago" | the device reached the hub | `livenessLabel` |
| "Client build: unknown" | nothing records it | new; `requirements.mjs` R3 block |
| "Never" (expiry) | no expiry, end to end | `cmd/chrysalis.rs:568` + client harness |
| "Stop access…" | suspends with the written sentence | `requirements.mjs` |
| "Release frees it… cuts off the device within about five minutes" | matches the heartbeat interval | `heartbeat.pb.js` + docs |
| "0 changes (the probe writes nothing)" | the probe is read-only | `probe-hook-consistency.js` §58 |
| Release hint "badge then reads 'released', not 'unused'" | matches `stateLabel` | `invariants.mjs` I3 |
| Today card "free to sell — never used, or released" | matches the bucket | `invariants.mjs` I3 |

Label defects found and fixed **in this pass**: the four hook comments citing
"§43" for guards that are §58 (`session_probe.pb.js:80,275,356`,
`admin_console.pb.js:757`) — a false citation of a guard is the same class as a
lying label: it tells the next reader a check exists that does not.

### 3.3 Nested containers

| Container | Disposition |
|---|---|
| "Manual overrides" disclosure | **deleted** (previous pass); Expires/Term are top-level tiles |
| Inspector tabs (Detail/Actions/History/Danger) | **deleted**; one column |
| Expiry / Term editors | in place under their tile (justified: one step, I1) |
| History, Record | `<details>` folds **below** delete (justified: support reading, not daily work) |
| Drawers (Renew, Stop, Create) | justified: multi-field, destructive or bulk |
| Delete confirmation | in-panel, not an overlay (justified: one control, no nested layer) |
| "Columns" menu | justified: list display, not a code property |

### 3.4 States — the matrix (36 cells)

`server/scripts/state-matrix.js`, driven through the **real** handlers and the
console's own `stateLabel`; §67. Six states: `unused`, `unclaimed`, `in term`,
`released`, `lapsed`, `stopped`.

- Reachable by direct action or an unordered pair: every cell except the named
  impossibles below. Examples: `in term → released` (`codes.release`),
  `released → in term` (`codes.override`), `lapsed → in term` (`codes.override`
  extends by the term), `stopped → released` (`unsuspend` + `release`),
  `stopped → lapsed` (`expire` + `unsuspend`).
- **Impossible, with reasons** (18 cells): *→ unused* from any issued state,
  because `first_seen_at` is the only record a card was sold and erasing it makes
  a second sale invisible; *→ unclaimed* from any state, because `released_at` is
  the device's own statement and no override may write it; `unused → in term` and
  `unused → released`, because there is no holder, and claiming one would make the
  student's own activation fail.
- Observed out-of-order chain in the browser (R11):
  `in term → released → stopped → released → in term`, every step on the same
  screen, no dead end (`shots/out-of-order.png`).

### 3.5 Seams, what crosses them, and the check that crosses

| Seam | What crosses | Crossing check | Unverified |
|---|---|---|---|
| console UI → action payload | `{action, code, …}` | `requirements.mjs` captures real POST bodies (no `reason`/`claim_token`/`dry_run`; fresh `override_id`) | — |
| console → admin handler | action semantics + state labels | `state-matrix.js` lifts the real handlers and `stateLabel` (§67) | —
| `codes.list` row → `CodeRow` | 24 field names | **`console-row-consistency.js` (§68, new)** | value types |
| hooks → collection schema | written columns | `check-hook-schema-drift.py`, §3 | live schema |
| `admin_console` → `heartbeat` | the eviction predicate | `override-consistency.js` (§66) | live order |
| probe handler → its documented branches | entitlement/liveness/404 | `probe-hook-consistency.js` (§58) | live hub |
| probe vocab ↔ console liveness vocab | 4 strings + lease | `liveness-consistency.js` (§58) | — |
| `heartbeat.pb.js` sentence → client classifier | the 403 sentence | `runtime.rs:995` reads the sentences **out of the hook** | live hub |
| client status → gate screen | `gateScreen` | `use-entitlement.test.ts` | — |
| shipped screen → pixels | SuspendedScreen, expiry sentence | `client/.harness/verify-states.mjs` (ran, OK) | real Tauri IPC |
| console Stop → `codes.kick` | the default stop path | **new**: implemented in the mock + `requirements.mjs`; before this pass it was untested | live handler |

---

## 4. Requirement table

Evidence: **A** = provable here (tests, browser, enumerated, measured). **B** = needs
the owner's infrastructure (deployed hub, real device, a live code).

| ID | Requirement | Change made | Evidence | Status |
|---|---|---|---|---|
| R1 | Umbrella: the app is correct, operable, versatile, honest | satisfied only through the rows below | see below | PARTIAL (R3) |
| R2a | A labelled control runs the probe on demand | "Run session probe" in the inspector | A: `requirements.mjs` | DONE |
| R2b | The operator can tell whether it ran, and when | panel line + page-header last-run line | A: `D1` checks | DONE |
| R2c | Result says what it concluded (found/changed/errors) | "N checks · N findings · 0 changes · no errors", verdict code | A: `requirements.mjs` | DONE |
| R2d | "Ran, found nothing" ≠ "did not run" | failure line "…and failed: <reason>" | A: probe on a never-activated code | DONE |
| R3a | Per client, probe support visible | "Client build: unknown" + why, before a run | A: `requirements.mjs` R3 block | PARTIAL (unknown only) |
| R3b | Show a version/build if one exists anywhere | none exists; the probe result marks "client side: not received" | A: verified absence (`heartbeat.rs:488`, no schema column) | NOT POSSIBLE without S1 |
| R3c | Absence reads **unknown**, never unsupported/supported | the panel says unknown and explains | A: two negative checks | DONE |
| R3d | Acceptance: two clients distinguishable | not met — needs a recorded build | — | NOT DONE (S1) |
| R4a | Override changes real state: `in term → released` | direct `codes.release` (one save) | A: `invariants.mjs` I2, `state-matrix.js` | DONE |
| R4b | `signed-out-recently → in term` (unclaimed → in term) | direct `codes.override` | A: `requirements.mjs`, I2 | DONE |
| R4c | Hub **and** client reflect it | hub: row/badge/probe; client: suspension path | A (hub + client screen) / B (live device) | DONE (A), B deferred |
| R4d | Owner's acceptance: live code → stopped page on the device | release evicts via 403 "Account suspended —"; client renders SuspendedScreen | A: `runtime.rs:995` (passed), `verify-states.mjs` (OK); B: unrun | PARTIAL (B) |
| R4e | The release sets a probe-readable flag the next run alerts on | `evict_requested_at` → probe `override` → "Override active" | A: `requirements.mjs` | DONE |
| R4f | No new transport | none added | A: no new code path | DONE |
| R5a | "type the last four characters" gone | absent from DOM and payload | A: `requirements.mjs` | DONE |
| R5b | Reason/message fields on overrides gone | absent (the surviving reason is Stop's, which has effect) | A: DOM + payload checks | DONE |
| R5c | Delete outright, no hide/disable/substitute | the release is one click | A: `requirements.mjs` | DONE |
| R5d | Remove dead validation/types/persistence/API fields | console sends none; `reason`/`dry_run` remain for `codes.unbind` script callers where they **do** have effect | A: payload capture + handler read | DONE (deviation D10) |
| R6a | Empty expiry = never: admin label | tile reads "Never" | A: `requirements.mjs` | DONE |
| R6b | …stored value | `expires_at` null | A: mock + handler read | DONE |
| R6c | …hub view | `codes.list`/probe report null | A: `session_probe` fields | DONE |
| R6d | …client display: no countdown | `SubscriptionStatus::Never` when the hub speaks expiry | A: `verify-states.mjs` (OK) | DONE |
| R6e | Real date → countdown returns | `Active { days_remaining }` | A: harness + `requirements.mjs` numeric check | DONE |
| R7a | No truncated/ellipsised captions in affected surfaces | measured every leaf element | A: `invariants.mjs` I4, `visual.mjs` (clipped: none) | DONE |
| R7b | Term and Expiry not behind "Manual override", top level | two editable tiles | A: `requirements.mjs` | DONE |
| R7c | History/Record demoted, not deleted | folds below delete | A: `requirements.mjs` | DONE |
| R7d | Regular value reachable in one step from the main view | selection + one click (≤ 2 actions) | A: `invariants.mjs` I1 | DONE |
| R8a | Enumerate every state and property | six states; term, expiry, plan, name, middleman, notes, suspension | A: `state-matrix.js`, `CodeRow` | DONE |
| R8b | Every state from every other, no prerequisites | matrix | A: §67, 36 cells | DONE |
| R8c | Every property to every value the model holds | term 0…n, expiry date/empty, plan, text, stop/unsuspend | A: I1 + `state-matrix.js` | DONE |
| R8d | Impossible cells named with why | 18 cells, reasons above | A: matrix output | DONE |
| R9a | Measure each action: ack, reflect, reload, double-fire | `responsiveness.mjs` | A: table §5 | DONE |
| R9b | Fix at the cause | removed duplicate panel refresh (6 → 4 requests) | A: before/after | DONE |
| R9c | No fake spinners, no speculative caching | none added | A: diff | DONE |
| R9d | Numbers before/after | table §5 | A | DONE |
| R10a | Every seam has a crossing check | seam table; one missing seam closed (§68) and one mock gap closed (`codes.kick`) | A: §68, `requirements.mjs` | DONE |
| R10b | One end-to-end demonstration through the real API surface | console actions → stand-in hub → client screen chain, each link labelled | A links / B live | PARTIAL (B) |
| R10c | Publish the seam table | §3.5 | A | DONE |
| R11a | No screen requires a sequence | out-of-order chain, no dead end | A: `shots/out-of-order.png` | DONE |
| R11b | A refusal states the constraint | kick refuses without a reason; override on a never-issued code says why (hub) | A: `requirements.mjs` + hook text | DONE |
| R11c | Resolved on the same screen | Reactivate / Mark in term beside the badge | A: chain | DONE |
| I1 | Every property ≤ 2 actions | tiles, actions at top level | A: `invariants.mjs` | PASS |
| I2 | State × state demonstrated | 36 cells | A: §67 | PASS |
| I3 | No lying labels | label audit; four false guard citations corrected | A: table 3.2 | PASS |
| I4 | Nothing truncated | measured | A: I4 + visual | PASS |
| I5 | No inert controls | enumerated; bulk/delete disabled on the hub's real predicate | A: `invariants.mjs` | PASS |
| I6 | ack ≤ 150 ms; no full reload | 25–104 ms; no reload | A: `responsiveness.mjs` | PASS |
| I7 | Probe capability honesty | unknown ≠ unsupported | A: two negative checks | PASS |
| I8 | Every seam crossed | table 3.5 | A | PASS |
| I9 | No orphans after R5 | payload/DOM/schema check; `reason` retained only where it has effect | A | PASS (with D10) |

---

## 5. Responsiveness — measured, before and after

Browser, real console, stand-in hub on localhost. Numbers are wall-clock in the
page (`responsiveness.mjs`); localhost is the best case, so treat the **request
count** as the durable result and the milliseconds as a floor.

| Action | ack before | reflect before | reqs before | ack after | reflect after | reqs after |
|---|---|---|---|---|---|---|
| select a row | — | 79 ms | 2 | — | 80–90 ms | 2 |
| Release | 34 ms | 55 ms | **6** | 36–41 ms | 59–61 ms | **4** |
| Mark in term | 36 ms | 58 ms | **6** | 25–28 ms | 47–50 ms | **4** |
| Set expiry | 104 ms | 130 ms | **6** | 98 ms | 121 ms | **4** |
| change state filter | 33 ms | 44 ms | 1 | 23 ms | 32 ms | 1 |
| run session probe | 47 ms | 74 ms | 0 admin | 50–53 ms | 74–75 ms | 0 admin |
| double-fire Release | — | — | 6 | — | — | 4, **1 mutation**, converges |

- Scroll position and selection are retained by every in-place action (no full
  view reload).
- The duplicate was `refreshAll()` reloading the panel **and** the handler calling
  `refresh()`. Fixed by wiring the inspector's `changed` to the list-only `reload`;
  drawer mutations still call `refreshAll`, so a renewal from the drawer still
  refreshes the open panel (the bug that motivated `reload` in the first place).

---

## 6. Deviations

1. **`reason` and `dry_run` remain on `codes.release`.** R5 says remove the dead
   fields behind the deleted confirmation. They are not dead: `codes.unbind`
   script callers still pass `reason`, and it becomes the student's sentence
   (`heartbeat.pb.js:200`); `dry_run` still answers the consequence preview for
   scripts (`OVERRIDES.md`). The console exposes and sends neither. Removing them
   would break a caller to satisfy a deletion the requirement did not need.
2. **R3's "version/build identifier"** is reported as absent rather than shown.
   That is the requirement's own instruction for the case where the client reports
   nothing usable.
3. **One §68 guard was added** (a new check) rather than only reporting the seam.
   R10 demands a crossing check per seam; reporting a gap I could close in 30
   lines would itself be the omission the contract forbids.
4. **`codes.kick` added to the stand-in hub.** The mock is not production code, but
   the console's default Stop path was untested because of the gap; closing it was
   the smallest way to make R5/R11's Stop evidence real.

---

## 7. Proposed but NOT implemented

### 7.1 §10 nomination S1 — the heartbeat reports the client build *(needs written approval)*

- **Gap filled:** R3's acceptance test ("two clients, one current and one old, are
  distinguishable") and the version half of R3b. Cited: decision D3.
- **Job served:** #5 (is the app being diagnosed the thing I think it is?) and #6.
- **What the operator does with it:** sees "Client build 3.5.2 · probe v1" or
  "unknown (build predates the field)" where §3.2's "Client build: unknown" sits.
- **Cost:** ~6 lines client (`HeartbeatRequest.version`), ~4 lines hub (one write),
  one additive schema column, ~8 lines console. No new concept.
- **Revert:** one commit. Additive column; older clients omit the field → unknown.
- **Evidence plan:** stand-in hub returns a build for one code and omits it for
  another; the inspector shows both; a guard that "unknown" and "unsupported" are
  different renderings.
- **Why not built:** it touches the wire format **and** persistence, which §10
  allows for at most one item and only after written approval. This is that item.

### 7.2 Not built, with reasons

| Candidate (§10 territory) | Why not |
|---|---|
| Bulk set of term/expiry/state for a selection | real gap (bulk is delete-only) but it is new UI for a workflow the operator has not described; nomination only |
| Persistent per-client build/version kept visible | subsumed by S1 |
| Finding a code fast | already exists (search by name/middleman, ⌘K palette) — verified, nothing to add |
| Obvious out-of-order marker | the conflict marker + override note already render it; no evidence it is missed |
| Multi-code glance view | bigger than the requirement, unproven need |

### 7.3 Defects found and left alone (outside §5)

- The stand-in hub did not implement `codes.kick` (fixed — it blocked R5/R11
  evidence, so it was inside the work).
- `verify/README.md` listed `requirements.mjs` as mutating the fixture but not that
  `responsiveness.mjs` does too (fixed in the same README edit).
- The four false "§43" citations (fixed — a false guard citation is a lying label).
- `verify-states.mjs` cited `src-tauri/tests/eviction_contract.rs`, which does not
  exist (fixed to the real test at `runtime.rs:995`).

---

## 8. Open questions — only the owner can answer

1. **Approve S1?** Without it R3's acceptance test stays unmet; the UI is honest
   but blind.
2. **Is "Client build: unknown" the right place** (the Session probe section), or
   would a fact tile beside "Last seen" read better in daily use? Both are one
   line to move.
3. **Does the operator want bulk edit of term/expiry** (nomination 7.2 row 1)?
   It is the largest remaining friction for the in-person job.
4. **Deploy authority.** The console changes are inert until `deploy-console.sh`
   runs and the built bundle is served; the hooks are inert until `hooks-sync.sh`
   and a PocketBase restart. This pass did neither.

---

## 9. Diff audit

Every file touched in this pass, with the requirement that authorised it.

| File | Authorised by |
|---|---|
| `server/console/src/views/Codes.vue` | R9 — `@changed` now reloads the list only; the stale comment corrected |
| `server/console/src/views/codes/Inspector.vue` | R3/I7 (client-build line, "client side" marker); R9 (emit doc: the panel refreshes itself) |
| `server/console/src/api.ts` | R3 — `client_view` typed instead of `Record<string, unknown>` |
| `server/console/verify/responsiveness.mjs` | R9 — the measurement harness (new) |
| `server/console/verify/requirements.mjs` | R3/I7, R5/R11 (Stop path), R4 (`override_id`), R9 — new checks |
| `server/console/verify/mock-hub.mjs` | R5/R11 seam — `codes.kick` + `fail()`; unsuspend restores status |
| `server/console/verify/README.md` | R9 — document the new suite |
| `server/scripts/console-row-consistency.js` | R10/I8 — the `CodeRow` ↔ `codes.list` crossing check (new) |
| `server/scripts/checks/68-…codes-li.sh`, `checks/ORDER` | R10/I8 — register it |
| `server/pb_hooks/session_probe.pb.js` | I3 — three false §43 citations corrected to §58 (the fourth is in `admin_console.pb.js`, next row) |
| `server/pb_hooks/admin_console.pb.js` | I3 — one false §43 citation corrected |
| `client/.harness/verify-states.mjs` | I3 — cite the real test, not a missing file |
| `docs/reference/OVERRIDES.md` | evidence update — the override click is now driven in a browser |
| this file | the §9 report |

Pre-existing uncommitted changes in the tree (`client/src/locales/de/home.json`,
`docs/operate/CLAIMS.md`, `docs/reference/STILL-OPEN.md`, and the earlier part of
`OVERRIDES.md`) belong to the previous pass and were left intact.

---

## What a Tier B pass would add

1. A build from this tree installed on a device whose code an operator can act on;
   Release; the device on the stopped page within one beat, with the hub's
   sentence; then Suspend/Unsuspend and the same device restored.
2. The console's actions against the deployed hooks (`deploy-console.sh` +
   `hooks-sync.sh`), confirming the payload contract the harness proves against
   the stand-in.
3. `codes.kick`'s live refusal and effect on a real code.
4. S1, if approved: two devices on different builds, distinguishable in the panel.
