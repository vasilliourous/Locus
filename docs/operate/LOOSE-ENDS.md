# Loose ends — the single authoritative ledger

```
audience:    builder
status:      live
authoritative-for: which loose ends exist, who owns each, and whether a decision is needed
verified-against: docs/reference/STILL-OPEN.md, docs/business/redesign/implementation/05-not-yet-true.md,
                  docs/business/redesign/10-open-questions.md,
                  docs/business/redesign/implementation/07-console-operability-report.md,
                  docs/operate/CLAIMS.md, and the guard suite (check-consistency.sh, 71 sections)
```

**This file replaces the scatter.** Prior open-items documents are now narratives
behind rows here; each carries a banner pointing back. Add a new loose end HERE,
as a row with an ID, or it does not exist. Close a row HERE, with its evidence
tier, or it is still open.

Status vocabulary (fixed):

- **CLOSED-THIS-PASS** — fixed in the stage-3 pass; evidence tier named.
- **CLOSED-PRIOR** — already closed before this pass; kept as an index entry so
  nothing is dropped.
- **OPEN-ASSIGNED** — work with a known owner and no decision needed.
- **OPEN-OWNER-DECISION** — blocked on the owner; nothing else can move it.
- **WONTFIX(reason)** — deliberately not doing it.

Evidence tiers: **A** = provable in this checkout (tests, guards, measured
numbers, a locally running stack); **B** = needs the owner's infrastructure (a
deployed hub, a real installed client, a real in-use code).

---

## 1. Closed in this pass (stage 3, 2026-11-29)

| ID | Loose end | Origin | Layer | Evidence tier | Status |
|---|---|---|---|---|---|
| LE-101 | The probe called a sold-then-un-pinned code `never-activated` while the console showed `released` — one concept, two meanings (R14). | `session_probe.pb.js` precedence; found this pass | hub runtime | A: `probe-hook-consistency.js` new case + observed failing against the old line | CLOSED-THIS-PASS |
| LE-102 | Four `§43` citations named the wrong guard for the liveness/probe vocabulary; the guard is §58. | `model.ts:222`, `session_probe.pb.js` ×3, `admin_console.pb.js:757` (the last fixed in stage 2) | docs/code comments | A: `citation-consistency.js --verbose` | CLOSED-THIS-PASS |
| LE-103 | Eleven unresolvable `§N` citations named sections that do not exist (`§1e` ×6, `§5b` ×4, `§5d` ×1), asserting guards that are not there. | `UPDATE-SYSTEM.md`, `NAME-MIGRATION.md` ×2, `state.toml`, `fetch-release.py` ×2, both key-dir READMEs, `FIXES.md` | docs | A: `check-consistency.sh` §69 (new), observed failing | CLOSED-THIS-PASS |
| LE-104 | Nothing prevented a new `§N` citation from naming a section that does not exist. | C5/claim-integrity class | guards | A: `checks/69-*`, `citation-consistency.js` | CLOSED-THIS-PASS |
| LE-105 | Nothing proved the override flag had a setter, reader and clearer in BOTH directions (alert-forever / lost alert). | R13 | guards | A: `checks/70-*`, `flag-lifecycle.js` (24 assertions), observed failing | CLOSED-THIS-PASS |
| LE-106 | Nothing proved the hub, console and client agree on "days left" at the boundary. | R14/R16 | guards | A: `checks/71-*`, `expiry-consistency.js`, observed failing on ceil→floor | CLOSED-THIS-PASS |
| LE-107 | The stand-in hub did not implement `codes.kick`, so the console's DEFAULT stop path was never exercised. | stage 2 harness gap | console harness | A: `mock-hub.mjs` + `requirements.mjs` | CLOSED-THIS-PASS |
| LE-108 | Deploy parity had no repeatable, documented, measured procedure. | C1/R17 | deploy | A: `OPS.md` "deploy parity" + measured 2026-11-29 | CLOSED-THIS-PASS |
| LE-109 | The console refreshed the inspector twice per action (6 requests where 4 suffice). | R9, found stage 2 | console | A: `responsiveness.mjs` before/after | CLOSED-PRIOR (stage 2) |
| LE-110 | `CodeRow` and the `codes.list` row literal could disagree with nothing noticing (the `codes.bound` class). | R10/I8, found stage 2 | seam | A: `checks/68-*`, `console-row-consistency.js` | CLOSED-PRIOR (stage 2) |
| LE-111 | **`setIfPresent` wrote nothing on every field** — it asked `collection.fields.getByName`, undefined on PB 0.22.21. `codes.release` recorded its audit row and left `force_state`/`evict_requested_at`/`override_id` empty, so no device was ever evicted and the probe never saw an override. 33 call sites across 4 hooks. | **live test 2026-11-29** | hub runtime | **B (observed on the running hub) + A: §72** | CLOSED-THIS-PASS |
| LE-112 | **`first_seen_at` was never written** — `!rec.get("first_seen_at")` is always false for a new code because an empty date is a truthy object in goja; the probe's machine gate 404'd every caller. | **live test 2026-11-29** | hub runtime | **B + A: §72** | CLOSED-THIS-PASS |
| LE-113 | **An evicting release returned two JSON bodies** — `ok()`'s already-serialised response was mutated (`reply.note`, `replyS.warning`), so PocketBase appended `{"message":"Cannot convert undefined…"}` to a 200 and the console showed an error for work that succeeded. | **live test 2026-11-29** | hub runtime | **B + A: §72** | CLOSED-THIS-PASS |
| LE-115 | **`codes.generate` with `count: 0` minted a code** — `parseInt(body.count || "1")` turns 0 into 1, so the `count < 1` guard never saw it; the request for zero produced an unlabelled sellable code (`RQ-DWHT-FCS8-99TM-E`). Falsy-zero family. | **live sweep 2026-11-29** | hub runtime | **B + A: §73** | CLOSED-THIS-PASS |
| LE-116 | **`codes.list` with a negative window listed everything** while its own comment said it was refused — a comment asserting behaviour the code did not have. | **live sweep 2026-11-29** | hub runtime | **B + A: §73** | CLOSED-THIS-PASS |
| LE-117 | **The stand-in hub lacked `tiers.update`, `releases.set`, `releases.publish`, `codes.import`** — so every save in the three settings panels read as a UI failure, and those controls were never traced. | **LE-406** | console harness | A: `adjacent-surfaces.mjs` 21/21 | CLOSED-THIS-PASS |
| LE-114 | **The local suites' stubs were kinder than the runtime** — they answered `collection().fields.getByName`, so D1 passed here and failed live. A new C5 blind spot: stub fidelity. | **live test 2026-11-29** | guards | A: `state-matrix.js`/`flag-lifecycle.js` now use `schema.getFieldByName`, and reverting the hook fails them | CLOSED-THIS-PASS |

---

## 2. Open — needs the owner's decision

| ID | Loose end | Origin | Layer | Blocking? | Owner | Status | Decision needed |
|---|---|---|---|---|---|---|---|
| LE-201 | **S1 — a client must report whether this build can run the probe.** | R3; report 07 §7.1 | wire + persistence | no | — | **CLOSED-THIS-PASS.** Implemented as an approved CAPABILITY FLAG, not a version: `probe_capable: bool` on `POST /api/heartbeat` (additive; the contract lock records it), stored in a new **text** column `codes.probe_support` ∈ {`""`, `"yes"`, `"no"`}. **Why text and not a nullable bool:** PocketBase reads a NULL bool as `false`, so a nullable bool holds two states, and "never reported" would become "unsupported" for every installed client. The hub writes only when the key is PRESENT and boolean, so absence stays unknown. `codes.list` passes the raw value; `model.ts: probeSupportOf` maps it in one place; the tile sits beside "Last seen" (Q1). **Verified live:** no flag → `''` → tile "unknown · predates the flag"; `true` → `yes` → "supported"; `false` → `no` → "not supported"; two clients distinguishable in the deployed console. Schema applied additively to the live hub (`probe_support`, 1 column). | none |
| LE-202 | **Q1 — where the client's support status lives.** | stage 2 §8; stage 3 §14 | console | no | — | **CLOSED-THIS-PASS.** Owner approved the recommendation; implemented in S1 as a fact tile **beside "Last seen"**, because it is a property of the installed build rather than of a probe run. The per-run "client side: not received" line stays inside the probe result, unchanged. | none |
| LE-203 | **Q2 — bulk operations.** | C6; stage 3 §14 | console | no | — | **CLOSED for the approved half; the declined half is refused by design.** Bulk **term** and bulk **expiry** (including the clear-to-never path) apply to any ticked row, in ONE round-trip per code through the existing `codes.set-term`/`codes.expire` — no batch endpoint, because both are reversible and neither disturbs a connected client, and reusing the audited actions avoids a second implementation of their rules. No confirmation step (setting it back IS the undo). **Bulk STATE change is not built and not stubbed**, as declined: it evicts every affected device. **I5 holds:** every control changes real state — verified by a harness check that two ticking rows produce two `set-term` calls and the Term tile then reads the new value. The bulk tick no longer means only "delete", so the invariant that refused ticking issued rows was retargeted to the property that still matters (every ticked row is selectable for term/expiry and armed for Delete). **Updated 2026-11-30:** Delete is no longer disabled on touched rows — `codes.delete` stopped refusing a merely-issued code (see `../reference/OVERRIDES.md`), because a test client's sign-in stamped `first_seen_at` and made live-test residue undeletable. The batch still leaves alone a code a student holds right now (`activated_at > released_at`), and the hub enforces that same rule. | none (state-bulk: declined) |
| LE-204 | **Does the free tier get a term?** (Q1 of the redesign questions.) Affects whether a free code can lapse. | `10-open-questions.md` §10.1 Q1 | product | no | owner | OPEN-OWNER-DECISION | Answer |
| LE-205 | **Default term at mint time** (Q2). | `10-open-questions.md` §10.1 Q2 | product | no | owner | OPEN-OWNER-DECISION | Answer |
| LE-206 | **Is a manual renewal routine acceptable?** (Q3) — the hub holds no identity, so nothing can prompt a renewal. | `10-open-questions.md` §10.1 Q3 | product | no | owner | OPEN-OWNER-DECISION | Answer |
| LE-207 | **Should a second code stack, or refuse?** (Q4) — one code per device today. | `10-open-questions.md` §10.1 Q4 | product | no | owner | OPEN-OWNER-DECISION | Answer |
| LE-208 | **Rolling-tag release process** (Q5) — commit to it or not. | `10-open-questions.md` §10.1 Q5 | release | no | owner | OPEN-OWNER-DECISION | Answer |
| LE-209 | **One transient hub failure latches the connection screen to "Not connected".** `prefer_maintenance()` is set by `note_transport_failure(true)`, which `note_failure_and_decide_retry` calls for **any** `reqwest::Error` with no HTTP status — a timeout, a DNS failure, a connection reset, not only a filtered network — and it is never cleared outside tests (`activation_tunnel.rs`: "set for the life of the process by design"; every `store(false)` is `forget_prefer_maintenance_for_tests`). `ChrysalisStatus.bootstrapping` reads it; `phaseFromStatus` checks `bootstrapping` before the connected/ready split; `pages/connection.tsx` derives its label, status text and accent from `phase === 'connected'`. So after one blip the screen reads **"Not connected"** with a grey dot for the rest of the session even with a ready plan tunnel. **The blip need not be a censored network** — a heartbeat beats at most every 5 minutes, so any dropped `send()` latches it. One escape exists but is inconsistent with itself: while the phase is still `'connecting'`, a read with `ready` returns `'connected'` directly (`use-connection.ts`, the `current === 'connecting'` branch), bypassing `phaseFromStatus` — **yet the same read then writes `statusSeed` via `phaseFromStatus`, which yields `'bootstrapping'`.** So the screen can read "Connected" on the live session and flip to "Not connected" the moment the student navigates away and back (the hook seeds its phase from `statusSeed` on remount). Every later read after settling returns `'bootstrapping'`. | found 2026-12-02 while auditing the free-tier key defect (`FIXES.md`, 3.6.2) | client UI | no | owner | OPEN — pinned by `a stuck bootstrap flag hides a ready plan tunnel from the phase` (`phase.test.ts`) | Decide whether the *display* should follow the preference (current) or the tunnel's readiness. Fix likely: render `bootstrapping` as a working route, or stop deriving the label from the phase. |

---

## 3. Open — needs the owner's infrastructure (Tier B) or a deploy

| ID | Loose end | Origin | Layer | Blocking? | Owner | Status | Decision needed |
|---|---|---|---|---|---|---|---|
| LE-301 | **Nothing was deployed.** Stage-2/3 console work and the drifted hooks sat in the repo while the hub ran older code. | C1; measured 2026-11-29 | deploy | was yes, now closed | operator | **CLOSED-THIS-PASS (B)** — hooks and console deployed 2026-11-29; `deploy.sh --check` → `all 10 hooks in sync`; served bundle = tree build | none |
| LE-302 | **The device half is unobserved** — the hub was live-tested on 2026-11-29: release sets the eviction, the heartbeat answers `403 "Account suspended — …"`, the probe reports the override, reactivate clears it. What has NOT run is a **real device** obeying that and landing on the stopped page. | C2 | end-to-end | **narrowed** — hub half proven (B) | operator | OPEN-ASSIGNED | Install a build on a device, release its code, watch it stop |
| LE-303 | **`codes.kick` on the hub** | stage 3 | hub runtime | no | operator | **CLOSED-THIS-PASS (B)** — ran live 2026-11-29: 200 `suspended:true`, `suspended_reason` stored, heartbeat then answered `403 "Account suspended — <reason>"`. What remains is the DEVICE rendering it (LE-302). | none |
| LE-304 | **The activation code's durability** has never been exercised against a real machine (reinstall keeps access). | `STILL-OPEN.md` "activation code durability" | client | no | operator | OPEN-ASSIGNED | Reinstall test on a real device |
| LE-305 | **No update has ever successfully been installed** — signature chain proven, installer handoff never observed. | `STILL-OPEN.md` "No update has ever …" | update | no | operator | OPEN-ASSIGNED | Publish `active=false`, flip, watch one Linux client |
| LE-306 | **The student sign-out hook has never run on the hub.** | `STILL-OPEN.md` "student sign-out" | hub runtime | no | operator | OPEN-ASSIGNED | Activate + sign out a throwaway code, read `released_at` |
| LE-307 | **The term/renewal/single-use rule has never met a database.** | `STILL-OPEN.md` "never met a database" | hub runtime | no | operator | OPEN-ASSIGNED | First activation then re-activation on a throwaway code |
| LE-308 | **The activation tunnel has never run on a school network.** | `STILL-OPEN.md` "activation tunnel" | client | no | operator | OPEN-ASSIGNED | Run on a blocked network |
| LE-309 | **macOS auto-update has the right shape, never run on a Mac.** | `STILL-OPEN.md` | client | no | operator | OPEN-ASSIGNED | Update on a Mac |
| LE-310 | **The macOS Gatekeeper bypass is argued, never observed.** | `STILL-OPEN.md` | client | no | operator | OPEN-ASSIGNED | Download + open on a Mac |
| LE-311 | **The stranded Windows cohort** — clients on the pre-rename release cannot receive the update (version in `STILL-OPEN.md`; one home per fact). | `STILL-OPEN.md` | client | no | operator | OPEN-ASSIGNED | Manual reinstall |
| LE-312 | **The free tier's hub half is not deployed and no free code has been exercised.** | `STILL-OPEN.md` | hub runtime | no | operator | OPEN-ASSIGNED | Exercise a free code |
| LE-313 | **The Budget third tier and the Free/Full merge are verified in the tree, never run on the hub.** | `STILL-OPEN.md` | hub | no | operator | OPEN-ASSIGNED | Exercise a tier |
| LE-314 | **The key recovery path is documented but has never been run.** | `STILL-OPEN.md` | release | no | operator | OPEN-ASSIGNED | Round-trip the key on a throwaway host |
| LE-315 | **Binding-key migration ordering** — the hook must ship with or before the client. | `STILL-OPEN.md` | wire | no | operator | OPEN-ASSIGNED | Follow the release order |
| LE-316 | **The Windows update crash is instrumented, not proven fixed.** | `STILL-OPEN.md` | client | no | operator | OPEN-ASSIGNED | Field log |
| LE-317 | **The Windows icon report is half proven.** | `STILL-OPEN.md` | client | no | operator | OPEN-ASSIGNED | Installer icon on Windows |
| LE-318 | **A censored-network report is now reported honestly and still not shown fixed** — the 2026-12-01 work made "no route formed" distinguishable from "the route failed", but nothing has shown a connection succeeding where it previously failed. | `STILL-OPEN.md` "The censored-network report" | client | no | operator | OPEN-ASSIGNED | A support log plus one hand-driven engine run from that network (falsification register F1/F3 in [`../reference/MAINTENANCE-TUNNEL.md`](../reference/MAINTENANCE-TUNNEL.md) §8.3) |

---

## 4. Open — assigned work, no decision needed

| ID | Loose end | Origin | Layer | Blocking? | Owner | Status | Decision needed |
|---|---|---|---|---|---|---|---|
| LE-401 | **The contract lock records names, not shapes.** | `STILL-OPEN.md` "contract lock" | contract | no | — | **Gap 2 CLOSED** (live bodies deserialised into the client's structs). **Gap 1 CLOSED**: every `HeartbeatResponse` and `TierConfig` field is asserted by value (mutating `server_port` fails it). **Extended for S1 (this commit):** fixtures re-captured from the live hub after the flag went in — response shapes unchanged, as designed, because the flag is request-only — and `the_heartbeat_request_carries_the_probe_capability_flag` asserts the REQUEST carries `probe_capable: true`, including a source assertion on `beat()` so a declared-but-unsent field fails. Proven by flipping the call site to `false`. | none |
| LE-402 | **The four geo database files are not mirrored**; `clash-verge-service-ipc` is unpinned and unhashed. | `STILL-OPEN.md` | build | no | — | **Geo half was ALREADY CLOSED** (2026-11-03): all four files are committed in `vendor/build-inputs/resources/` (36.7 MB) and verified against their pins; the ledger said otherwise and was stale. **Service half CLOSED-THIS-PASS**: the three helpers ARE pinned per platform in `sidecar.lock.json` (linux: `1e682e17…`/`d855ec9d…`/`596911fd…`), but the check only ran when the file already existed — a fresh extraction recorded its hash and moved on, accepting a poisoned archive for one build. `prebuild.mjs` now calls `assertPinned` on the extracted bytes before they can be bundled, and **warns loudly where no pin exists** rather than silently passing (only linux has entries). **WONTFIX-by-constraint, named:** the *archive* itself stays unpinned. Pinning it means vendoring ~3.5 MB × 4 platforms of another project's release assets, which is the dependency on upstream hygiene this repo has already been burned by; the output pin now fails closed instead. | none |
| LE-403 | **The inherited dead surface** — Clash Verge Rev files/exports with no call site in this product. | `STILL-OPEN.md` §121 | client | no | — | **CLOSED for files and `cmds.ts`** (48 files; 51 wrappers). This commit trims the internal helpers: `utils/network.ts` 6, `types/proxy-view.ts` 0 (see below), `services/states.ts` 2, `theme.ts` 1, `use-subscription.ts` 1, `use-profiles.ts` 2, `use-clash.ts` 2, `_layout/utils/index.ts` 1 — and drops `cidr-block`, orphaned by the network.ts trim. Exports 43 → 33. **Two blockers, named not papered over:** (a) `chrysalis.ts`'s `chrysalisHubUrl`/`chrysalisUpdateStagingDir` invoke `chrysalis_*` commands, so §34 genuinely forbids deleting them without also removing the Rust command — a separate decision about the IPC surface; (b) `types/proxy-view.ts` has 9 dead helpers INTERLEAVED with live ones (`memberDetails`, `providerNameOf` sit between them), so name-by-name removal broke the file twice and was reverted — it needs a read, not a regex. Remaining: 33 exports + 22 types. | (a) IPC decision, (b) next pass |
| LE-404 | **The 2026-11-25 name move left four things behind the commit.** | `STILL-OPEN.md` §153 | release | no | — | **CLOSED-THIS-PASS.** (1) hub hooks deployed, 10 in sync, dual bootstrap header live; (2) release fetcher deployed via `--fetch-service` and matching; (3) `CHRYSALIS_UPDATE_KEY` created after proving the local key is byte-identical to the compiled pubkey; **(4) the bundle key entry — the alias is gone**: decrypted, `LOCUS_UPDATE_KEY_B64` renamed to `CHRYSALIS_UPDATE_KEY_B64`, re-encrypted, and the extracted key re-verified against `plugins.updater.pubkey` (`4DA9B48F39251CEF`). Both scripts now REFUSE the retired spelling, `client.yml` no longer references it, and §53 fails the build if either returns. | none |
| LE-405 | **Operator housekeeping:** delete `/root/data.db.pre-updateconfig-fix-*` and `/root/admin_console.pb.js.pre-guard-*` on the hub. | `STILL-OPEN.md` §1694 | host | no | operator | OPEN-ASSIGNED | none |
| LE-406 | **Adjacent console surfaces** (Today, Renewals, Distribution, settings). | C4 | console | no | — | **CLOSED-THIS-PASS (A)** — `adjacent-surfaces.mjs`: 21/21 controls traced, each to an observable effect; the four missing mock actions added. **Re-run 2026-11-29 against this branch** (Playwright + Chromium, mock hub reset first): 21/21 again, alongside `requirements.mjs` 58/58, `invariants.mjs` 24/24, `workflows.mjs` 16/16, `drive.mjs` 48/48, `responsiveness.mjs` all PASS, `audit.mjs` and `visual.mjs` clean. **Run order matters:** `invariants.mjs` and `requirements.mjs` mutate the fixture, so restart `mock-hub.mjs` before each — rerunning `responsiveness.mjs` on a fixture `invariants.mjs` had already released fails at "Release" for a reason that is not a defect (a released code correctly offers *Mark in term*, not *Release*). | none |
| LE-407 | **`codes.expire` stored any non-empty `expires_at` string verbatim.** No operator path reached it (the console sends `<date>T00:00:00.000Z` or `''`), but a script could store garbage, which the heartbeat reads as "no expiry", `codes.list` as null and the client as Unknown — a date the console shows that does not exist. | stage 3, R14 audit | hub runtime | no | — | **CLOSED-THIS-PASS** — validated via `parsePBDate` (400 on unparseable), canonicalised to ISO so all writers share one dialect; `""` still clears. §73 covers it with 5 cases, observed failing against the old code. | none |
| LE-408 | **`existence-oracle` hardening is by `first_seen_fingerprint` only.** A row with no fingerprint (pre-migration) answers the uniform 404 to everyone, so the probe is unusable for it. Known and deliberate; recorded so it is not re-diagnosed. | `session_probe.pb.js` header | hub runtime | no | — | WONTFIX(documented trade) | none |

---

## 5. Deliberately not doing (WONTFIX, with reason)

| ID | Item | Reason |
|---|---|---|
| LE-501 | A compatibility matrix / version mapping for client builds. | §11 forbids; S1's capability flag is the minimal form, if approved. |
| LE-502 | Bulk state change (eviction across a selection). | **Declined by the owner 2026-11-29** (Q2). Each affected client is evicted and needs re-provisioning; "reversible by overriding back" holds for one code, not twenty. Not built, not stubbed. |
| LE-503 | A new transport / push channel to make state changes land faster. | R4a forbids; the heartbeat path already delivers within one beat. |
| LE-504 | A rules engine / plugin system / config layer for the state model. | §11; six states do not need machinery. |
| LE-505 | Removing `reason`/`dry_run` from `codes.release`. | They are live for `codes.unbind` script callers and `dry_run` answers the consequence preview; the console sends neither. Removing them would break a caller for no operator gain. |
| LE-506 | Restoring `activated_at` on "Undo release". | A freed claim is a real fact; if the code was re-redeemed, that claim must survive (`OVERRIDES.md`). The probe now names the resulting state truthfully (LE-101). |

---

## 6. Closed before this pass (index entries, so nothing is dropped)

| ID | Item | Closed |
|---|---|---|
| LE-601 | macOS runner: both slices start and are publishable. | 2026-11-08 |
| LE-602 | The free tier's counter had no writer. | 2026-11-23 |
| LE-603 | Nothing in the UI could clear a selected theme. | prior |
| LE-604 | The theme dropdown and `theme_mode` dropdown could disagree. | prior (by deletion) |
| LE-605 | The publish guard called `atob`, which goja does not have. | prior |
| LE-606 | Three documents described behaviour the code did not have. | 2026-11-01 |
| LE-607 | CI now runs the tests, and has been watched doing so. | 2026-09-29 / watched |

---

## 7. What the owner must run (exact, ordered)

1. **Deploy** (closes LE-301, and makes LE-101/LE-102/LE-103 real):
   ```bash
   cd /path/to/repo
   bash server/scripts/deploy.sh --check     # expect exactly the 2 pending hooks
   bash server/scripts/deploy.sh             # hooks + console + site + staging + verify
   ```
2. **Confirm parity after deploy** — `deploy.sh --check` must report every hook
   `(unchanged)`, and `curl -s https://<hub>/admin/ | grep -oE 'index-[A-Za-z0-9_-]+\.js'`
   must name the bundle your `vite build` just produced.
3. **The Tier B observation** (closes LE-302, LE-303): a throwaway code activated
   on a device → console **Release** → the device leaves its normal screen for the
   stopped page within one beat → console **Run session probe** shows
   "Override active" → **Mark in term** restores it. Then **Stop access…** with a
   reason and confirm the student sees that sentence.
4. **Take one support log from a filtered network** (closes LE-318's first half,
   and rules two of the three candidates in the tunnel document in or out). A
   release build on that network, then read, in order:
   `[maintenance] engine started` / `tunnel bootstrap candidates candidates=…` /
   `[hub] direct failed (no status)` / `retry via maintenance ok|failed` **or**
   `no maintenance route could be formed`. The reading is in
   [`../reference/MAINTENANCE-TUNNEL.md`](../reference/MAINTENANCE-TUNNEL.md) §8.
   Nothing new needs building for this — which is what the 2026-12-01 work
   changed about the log.
5. **Decide** the four redesign questions LE-204–207 if they are still live.
   LE-201 (S1), LE-202 (Q1) and LE-203 (Q2) are already settled and built
   (§1 and §4 above): S1 ships as the request-only `probe_capable` flag, Q1 as
   the capability tile beside "Last seen", Q2 as bulk term/expiry with bulk
   *state* change declined. Nothing is outstanding on them.

---

## 8. Where the narratives live

Every prior open-items document now points here:

| Document | What it still holds |
|---|---|
| [`../reference/STILL-OPEN.md`](../reference/STILL-OPEN.md) | the long-form history and reasoning behind LE-3xx / LE-4xx |
| [`../business/redesign/implementation/05-not-yet-true.md`](../business/redesign/implementation/05-not-yet-true.md) | the deployment/end-to-end detail behind LE-301, LE-302, LE-307 |
| [`../business/redesign/10-open-questions.md`](../business/redesign/10-open-questions.md) | the product questions LE-204–LE-208 |
| [`../business/redesign/implementation/07-console-operability-report.md`](../business/redesign/implementation/07-console-operability-report.md) | the R1–R11 evidence and the §10 nominations |
| [`CLAIMS.md`](CLAIMS.md) §5 | the dated world claims; A35 records the 2026-11-29 parity measurement |
