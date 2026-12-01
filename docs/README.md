# Chrysalis documentation index

```
audience:    all
status:      live
authoritative-for: the map of the doc set (what each document is, and where it lives)
verified-against: docs/state.toml, docs/operate/CLAIMS.md
```

This is the **single index** for the whole doc set, including `client/docs/`.
Every live document appears below exactly once. If you are looking for something
and it is not here, the index is wrong — fix it in the same change
(`check-consistency.sh` §28 fails the build when a live document is orphaned
from this page).

Five rules, each enforced by a guard:

1. **Status is structure.** A live document opens with front-matter; a retired one
   lives in `archive/` or `history/`, where **the folder carries the status**. Read
   those for *why*, never for *what is*. (§25, §28)
2. **The code wins.** Where a document and the code disagree, the document is the
   bug — fix it in the same change.
3. **Know which kind of fact you are writing** — read
   [`operate/CLAIMS.md`](operate/CLAIMS.md) first. A fact recomputable from this
   checkout is **data** ([`state.toml`](state.toml), guarded); a fact about the
   deployed system is a **world claim** ([`operate/CLAIMS.md`](operate/CLAIMS.md)
   §5, dated). **Neither belongs in a sentence.** (§9, §10)
4. **One home per topic.** [`STATE.md`](STATE.md) is the ownership map; a second
   copy of a fact is a second thing that can disagree. Link to the owner.
   **Colour is one of those topics and it is not in `docs/`**: every value, palette
   and rule lives in [`/COLOURS.md`](../COLOURS.md) at the workspace root, and a
   colour written into any document here is a build failure (§49).
5. **Every live document is reachable from this page**, and none may announce its
   own retirement. (§28)

The facts this set has actually rotted on are an **IP address** and a **count of
live codes or customers**. Both are build failures (§10) and are explained in
[`operate/CLAIMS.md`](operate/CLAIMS.md) §4 — the rule that survives is *never
bulk-delete `codes` or `code_events`; revoke with Suspend, move with Unbind.*

---

## Start here

| Document | `status` | What it is |
|---|---|---|
| [`../README.md`](../README.md) | live | **The front door.** What Chrysalis is, the layout, and where to go next. |
| [`../AGENTS.md`](../AGENTS.md) | live | **Agents read this first.** Repo map, the fact rules, and the release procedure (bump → commit → tag). |
| [`STATE.md`](STATE.md) | live | **Where a fact goes.** The two claim classes and the ownership map — one canonical home per topic. Not a fact table. |
| [`state.toml`](state.toml) | data | The derived facts (version, domain, console path, platform list) as **data**, each with a `source` and `provenance`. Guard-enforced by §9. |
| [`operate/CLAIMS.md`](operate/CLAIMS.md) | live | **Read before writing any fact.** The two claim classes, the decision procedure, and the dated register of world claims (§5). |
| [`CONTEXT.md`](CONTEXT.md) | live | **Orientation in one page:** the product, the glossary, the repo layout, the legacy-name rule (`myvpn`/`Locus` names that stay), the pitfalls index. |
| [`operate/LOOSE-ENDS.md`](operate/LOOSE-ENDS.md) | live | **The single ledger of loose ends** — one row per item, who owns it, and whether a decision is needed. Prior open-items docs point here. |
| [`../DEFECTS.md`](../DEFECTS.md) | live | **The 2026-12-01 audit record** — one row per defect found in that audit, with severity, disposition and the evidence for it. A closed record, not a second loose-ends ledger: it holds no open work. |
| [`reference/STILL-OPEN.md`](reference/STILL-OPEN.md) | live | What is unfinished or unvalidated, and what was deliberately left alone. |

## Operate the hub — `docs/operate/`

| Document | `status` | What it is |
|---|---|---|
| [`operate/SESSION.md`](operate/SESSION.md) | live | **Starting a working session** — checkout → dependencies → secrets → signing key → the gates. Read this first on a fresh clone. |
| [`operate/DEPLOY.md`](operate/DEPLOY.md) | live | Deploying the hub to a VPS, from scratch or to a new host. |
| [`operate/OPS.md`](operate/OPS.md) | live | Running it: health checks, backups, restore, the things you do at 2am. |
| [`operate/RUNBOOK-DESYNC.md`](operate/RUNBOOK-DESYNC.md) | live | **"The hub says signed-out, the client says logged-in"** — the ordered diagnosis using the session probe, with the `reason_code` → action table. Start here for that ticket, not at the code. |
| [`operate/PROSE.md`](operate/PROSE.md) | live | **How a wording change travels into a shipped build** — edit `client/PROSE.md`, apply, gate, push, and what it does *not* reach (the other 12 languages). |
| [`operate/POCKETBASE-SETUP.md`](operate/POCKETBASE-SETUP.md) | live | PocketBase specifics, including the admin console at `/admin/`. |
| [`operate/SECRETS-MANAGEMENT.md`](operate/SECRETS-MANAGEMENT.md) | live | age-encrypted secrets: what is plaintext, what must never be committed. |
| [`operate/UPDATE-SYSTEM.md`](operate/UPDATE-SYSTEM.md) | live | How an update reaches a client, end to end, and what is verified vs not. |
| [`operate/RELEASING.md`](operate/RELEASING.md) | live | **Cutting a client release** (bump → commit → tag → CI) and publishing it to the hub. |
| [`operate/VENDORED-BUILD-INPUTS.md`](operate/VENDORED-BUILD-INPUTS.md) | live | **The build inputs committed to the repository** — which ones, where, how to move one, and the four that are pinned but not yet mirrored. |
| [`../server/scripts/release-gate.sh`](../server/scripts/release-gate.sh) | live | **The release order, enforced** — refuses to tag on a dirty tree, mismatched version sites, a missing or wrong signing key, or a failing contract. Run before every tag. |
| [`operate/RELEASE-RECOVERY.md`](operate/RELEASE-RECOVERY.md) | live | **When the signing key, the CI secret or the fleet is broken** — the three recoveries, and which one you have. Read before generating a replacement key. |
| [`operate/RECOVER-WINDOWS-UPDATE.md`](operate/RECOVER-WINDOWS-UPDATE.md) | live | **When Windows clients cannot update** — the hub serving the raw PE instead of the installer, and the ordered recovery (sign → deploy → publish). |
| [`operate/RECOVER-MACOS-UPDATE.md`](operate/RECOVER-MACOS-UPDATE.md) | live | **When macOS clients cannot update** — the hub serving a bare Mach-O instead of the `.app.tar.gz`, and the ordered recovery. |
| [`operate/CI-CD.md`](operate/CI-CD.md) | live | The client CI pipeline (`.github/workflows/client.yml`). |
| [`../server/scripts/README.md`](../server/scripts/README.md) | live | Index of every script in `server/scripts/` — what it does, and whether it is safe to re-run. |

## Reference — `docs/reference/`

| Document | `status` | What it is |
|---|---|---|
| [`reference/API.md`](reference/API.md) | live | HTTP API reference for the hub (activation, heartbeat, code lookup, releases). |
| [`reference/NAME-MIGRATION.md`](reference/NAME-MIGRATION.md) | live | **Which names are Chrysalis and which are still `locus`, with what retires each one.** Read before "fixing" a `locus` you found by grepping — many are load-bearing aliases. §53 guards the list. |
| [`reference/CONTRACT.md`](reference/CONTRACT.md) | live | **The frozen wire contract** — every field, endpoint, platform key and proxy name an installed client depends on, held as data in `contract.lock.json`. Read before renaming anything on the wire. |
| [`reference/contract.lock.json`](reference/contract.lock.json) | live | The machine-readable half of the above. Generated; enforced by `check-consistency.sh` §37. |
| [`../server/data/sidecar.lock.json`](../server/data/sidecar.lock.json) | live | **The pinned build inputs** — sha256 of the mihomo engine, the service bundle and the four geo databases, plus the engine versions. Enforced by §39 and by `prebuild.mjs` at download time. Read before bumping an engine. |
| [`reference/DEVICE-IDENTITY.md`](reference/DEVICE-IDENTITY.md) | live | **How a student keeps their entitlement** across an update, an uninstall or a reset, and why device identity was removed. Read before touching the activation gate. |
| [`reference/ACTIVATION-TUNNEL.md`](reference/ACTIVATION-TUNNEL.md) | live | **When a censored network blocks enrolment** — the measured traces, why no existing override can rescue a new device, and the pre-activation Shadowsocks listener that carries the three enrolment endpoints. Read before changing the activation transport, the allowlist or the activation rate limit. |
| [`reference/MAINTENANCE-TUNNEL.md`](reference/MAINTENANCE-TUNNEL.md) | live | **The free-tier route used when the hub cannot be reached by name** — what it carries, the "no HTTP status" switch rule, the lifecycle, and why the plan dials an address instead of chaining. §6 names every sentence the client can say about this route, including the four that mean "not tried" — read that table before diagnosing a blocked-network report. Read before changing the switch, the lifecycle or `tier.rs::dial_server`. |
| [`reference/TUNNEL-SUPERVISOR.md`](reference/TUNNEL-SUPERVISOR.md) | live | **When the maintenance tunnel may be stopped** — the four states, why an instantaneous `Ready` sample caused the engine to flap across TUN-up, and the hold that replaced it. §4b is the drain: what it waits for, and why both engines share one in-flight count. Read before touching the lifecycle in `cmd/chrysalis.rs` or the hold constants. |
| [`reference/SUSPENSION.md`](reference/SUSPENSION.md) | live | **The four entitlement states and the invariant between them** — why a suspension can only be true of a device that still holds its code, why a suspended device keeps beating, and the deployment fact that decides whether the hub enforces any of it. Read before touching `handle_refusal`, `clear_entitlement`, `sign_out` or the gate. |
| [`reference/AUTH-STATE.md`](reference/AUTH-STATE.md) | live | **Entitlement × liveness, and why the two sides disagreed** — the state model behind "the hub says signed-out, the client says logged-in", the six named desync cases, and the lease that makes absence detectable without a quit message. Read before touching `last_seen_at`, `stateLabel` or `livenessOf`. |
| [`reference/OVERRIDES.md`](reference/OVERRIDES.md) | live | **Releasing a code that is still in use** — why status stays derived and the override is an input, the eviction sequence, and the frozen-wire reason an eviction is delivered as a suspension response. Read before touching `evict_requested_at`, `codes.release` or the heartbeat refusal block. |
| [`reference/adr/`](reference/adr/) | reference | The decisions behind the above, with their rejected alternatives: [0001](reference/adr/0001-hub-owns-entitlement-client-owns-liveness.md) (two authorities), [0002](reference/adr/0002-liveness-is-a-lease-not-a-quit-message.md) (lease, not quit message), [0003](reference/adr/0003-no-outbox-scalar-stamps-are-already-idempotent.md) (no outbox). |
| [`reference/DEBUGGING-METHOD.md`](reference/DEBUGGING-METHOD.md) | live | **How to diagnose a defect here** — the reproduce→locate→prove→fix→guard order, two-sided contracts, and checks that cannot fail. Read before fixing anything that "should work". |
| [`reference/EGRESS-READINESS.md`](reference/EGRESS-READINESS.md) | live | **Why the button says "connecting"** — the readiness chain from probe to rendered phase, and how to localise a stall. Read before touching `probe.rs`. |
| [`reference/FIXES.md`](reference/FIXES.md) | live | Dated defect log — what broke, what fixed it, and the rule it produced. **Historical** — later entries sometimes correct earlier ones. |
| [`reference/STILL-OPEN.md`](reference/STILL-OPEN.md) | live | What is unfinished or unvalidated. |
| [`reference/DOC-AUDIT.md`](reference/DOC-AUDIT.md) | live | **The state of this doc set** as of 2026-10-18 — the defects found, what a guard cannot see, and the one guard change still worth making. |

## Business — `docs/business/`

The commercial plan: the product as it ships, and how it is run as a business.

| Document | `status` | What it is |
|---|---|---|
| [`business/README.md`](business/README.md) | live | The playbook index — start here. |
| [`business/01-overview.md`](business/01-overview.md) | live | The business in one page. |
| [`business/02-market.md`](business/02-market.md) | live | Who the customer is, and why the incumbents fail them. |
| [`business/03-product.md`](business/03-product.md) | live | What the product is: client, hub, activation code. |
| [`business/04-tiers.md`](business/04-tiers.md) | live | **The tier table** — Free, Budget and Full, ports, caps, the free tier's design in full. The owner of the live UoT facts. |
| [`business/05-pricing.md`](business/05-pricing.md) | live | The price ladder, re-derived, with reasoning and sensitivity. |
| [`business/06-unit-economics.md`](business/06-unit-economics.md) | live | Cost base, breakeven, and the one unvalidated estimate. |
| [`business/07-billing.md`](business/07-billing.md) | live | Monthly vs term pass. |
| [`business/08-distribution.md`](business/08-distribution.md) | live | The middleman network. |
| [`business/09-console.md`](business/09-console.md) | live | The operator console — what the business runs on. |
| [`business/10-lifecycle.md`](business/10-lifecycle.md) | live | Expiry, suspension, unbind, audit trail. |
| [`business/11-growth.md`](business/11-growth.md) | live | Growth channels, and the referral verdict. |
| [`business/12-scale-and-ceiling.md`](business/12-scale-and-ceiling.md) | live | How big this can get, and the honest ambition. |
| [`business/13-competition.md`](business/13-competition.md) | live | The moat, and the free-VPN competition. |
| [`business/14-risks.md`](business/14-risks.md) | live | Actionable risks and mitigations. |
| [`business/15-continuity.md`](business/15-continuity.md) | live | What survives what. |
| [`business/16-metrics.md`](business/16-metrics.md) | live | What the console actually reports. |
| [`business/17-not-built.md`](business/17-not-built.md) | live | Legacy claims that are prose only. |
| [`business/18-open-items.md`](business/18-open-items.md) | live | Proposals awaiting a decision. |
| [`business/19-cross-reference.md`](business/19-cross-reference.md) | live | Question → file index. |
| [`business/20-client-business-risks.md`](business/20-client-business-risks.md) | live | What in the client risks the business, ranked, with evidence. |

### The design record — `docs/business/redesign/`

**Read it for *why*, never as a spec for *what is*.** It is `status: design-record`
throughout, and parts of it were **superseded rather than shipped**: its
device-binding design was **removed** in 2026-10 and now sits in
[`business/redesign/archive/`](business/redesign/archive/), separated by folder
like every other retired material. The live model is a single-use, unbound code
that the client keeps in a machine store —
[`reference/DEVICE-IDENTITY.md`](reference/DEVICE-IDENTITY.md).

| Document | `status` | What it is |
|---|---|---|
| [`business/redesign/00-README.md`](business/redesign/00-README.md) | design-record | **Start here.** The entry point: what is built, what was removed, what is not yet true. |
| [`business/redesign/01-identity-without-pii.md`](business/redesign/01-identity-without-pii.md) | design-record | Identity without PII. |
| [`business/redesign/02-term-and-renewal.md`](business/redesign/02-term-and-renewal.md) | design-record | Term model and renewal. |
| [`business/redesign/04-card-and-credential.md`](business/redesign/04-card-and-credential.md) | design-record | The card and the credential. |
| [`business/redesign/05-migration-and-live-data.md`](business/redesign/05-migration-and-live-data.md) | design-record | Migration, and the live data it must not damage. |
| [`business/redesign/06-console-and-operator.md`](business/redesign/06-console-and-operator.md) | design-record | The operator surface. |
| [`business/redesign/07-wire-contract-and-compatibility.md`](business/redesign/07-wire-contract-and-compatibility.md) | design-record | Wire contract and compatibility. |
| [`business/redesign/08-metrics-and-instrumentation.md`](business/redesign/08-metrics-and-instrumentation.md) | design-record | Metrics and instrumentation. |
| [`business/redesign/09-impact-on-the-live-plan.md`](business/redesign/09-impact-on-the-live-plan.md) | design-record | Impact on the live plan. |
| [`business/redesign/10-open-questions.md`](business/redesign/10-open-questions.md) | design-record | Open questions. |
| [`business/redesign/11-phased-implementation.md`](business/redesign/11-phased-implementation.md) | design-record | Phased implementation. |
| [`business/redesign/implementation/00-README.md`](business/redesign/implementation/00-README.md) | design-record | The implementation reference — entry point for the detail below. |
| [`business/redesign/implementation/01-data-model.md`](business/redesign/implementation/01-data-model.md) | design-record | Data model — what was added, and who touches it. |
| [`business/redesign/implementation/02-term-and-renewal.md`](business/redesign/implementation/02-term-and-renewal.md) | design-record | Term and renewal — the arithmetic, exactly. |
| [`business/redesign/implementation/04-operations.md`](business/redesign/implementation/04-operations.md) | design-record | Operations — the job, in order. |
| [`business/redesign/implementation/05-not-yet-true.md`](business/redesign/implementation/05-not-yet-true.md) | design-record | **What is not yet true** — the largest unverified surface in the repo. |
| [`business/redesign/implementation/06-verification.md`](business/redesign/implementation/06-verification.md) | design-record | Verification — the commands, and what each one proves. |
| [`business/redesign/implementation/07-console-operability-report.md`](business/redesign/implementation/07-console-operability-report.md) | design-record | **Console operability audit** — R1–R11 / I1–I9, measured, with the seams and the one blocked acceptance test. |
| [`business/redesign/implementation/08-stage3-repo-wide-operability.md`](business/redesign/implementation/08-stage3-repo-wide-operability.md) | design-record | **Stage 3 repo-wide audit** — claim audit, R12–R19, guard meta-audit, semantics tables, deploy parity. |
| [`business/redesign/implementation/09-live-test-2026-11-29.md`](business/redesign/implementation/09-live-test-2026-11-29.md) | design-record | **Live test on the hub** — three defects found and fixed on the running system, and what was deployed. |
| [`business/redesign/archive/`](business/redesign/archive/) | retired | Device binding: the design that was **removed, not shipped**. Folder carries the status. |

## The client's own documents — `client/docs/`

| Document | `status` | What it is |
|---|---|---|
| [`client/CONTRIBUTING.md`](../client/CONTRIBUTING.md) | live | **How to set up and submit a change to the client** — the human-facing setup and submission guide. |
| [`client/docs/UPSTREAM-CHANGES.md`](../client/docs/UPSTREAM-CHANGES.md) | live | **Authoritative** — how the client differs from Clash Verge Rev, and the load-bearing details that look like mistakes. Read before changing anything in `client/`. |
| [`client/docs/FRONTEND.md`](../client/docs/FRONTEND.md) | live | The shipping two-tab UI, its routing, and the rules each surface obeys. |
| [`client/src-tauri/icons/README.md`](../client/src-tauri/icons/README.md) | live | **Every application and tray mark** — which files are generated, from what, the state × platform tray matrix, and the one artifact (`icon.icns`) that still needs a Mac. Guarded by §54. |
| [`client/.harness/README.md`](../client/.harness/README.md) | live | The browser harness that **measures the sidebar marks**. Four of the six ways an icon has gone wrong here are invisible to `vitest`; `verify.mjs` renders the real component in Chromium and asserts the pair's ratio, ink weight and fit. |
| [`client/PROSE.md`](../client/PROSE.md) | live | **Every user-facing string**, where in the app a student meets it, and the `file:line` that references it. Generated; edit the wording there and run `pnpm prose:apply`. |
| [`client/docs/SIGNING.md`](../client/docs/SIGNING.md) | live | Key custody, rotation, and the release signing pipeline. |
| [`client/docs/IDENTITY-MIGRATION.md`](../client/docs/IDENTITY-MIGRATION.md) | live | The app-id migration and what must NOT be renamed. |
| [`client/docs/CONTRIBUTING_i18n.md`](../client/docs/CONTRIBUTING_i18n.md) | live | Adding or changing a translated string. |
| [`client/TODO-I18N.md`](../client/TODO-I18N.md) | live | **Which surfaces are asserted to be translated, and which are not yet.** `prose:apply` writes `en` only, so a screen can ship English in twelve languages with every other gate green. A surface leaves this list only when it is translated, and the list IS the subject of the test that fails the build. |
| [`client/docs/LOGIC-INVENTORY.md`](../client/docs/LOGIC-INVENTORY.md) | design-record | The module map — what each `chrysalis/` module owns. Partly a to-do: where it and the code disagree, the code wins. |
| [`client/docs/UPDATE-ARCHITECTURE.md`](../client/docs/UPDATE-ARCHITECTURE.md) | design-record | Why the updater is hub-mediated, and how it differs from Tauri's. Implemented, with two documented corrections. |
| [`client/docs/UPDATE-INSTALL-MIGRATION.md`](../client/docs/UPDATE-INSTALL-MIGRATION.md) | design-record | **Updating across an identity move.** Why no client-side change could have prevented the duplicate-application defect, what the bundler's own installer does, and the split between the client's detection and the Windows installer's migration. Guarded by §56. |
| [`client/docs/ARCHITECTURE.md`](../client/docs/ARCHITECTURE.md) | design-record | The pre-port rework plan: what to cut from upstream, where Chrysalis logic goes, and the old client's bugs not to re-earn. |
| [`client/docs/RESTRUCTURE.md`](../client/docs/RESTRUCTURE.md) | design-record | The repo layout after the 2026-09 separation, and the paths that do not exist. |

## The repo-root script tree — `scripts/`

`server/scripts/` is indexed under **Operate** above, where it belongs — those are
the commands that touch the live hub, and the direction that matters. This tree is
different: nothing in `scripts/` reaches the server.

| Document | `status` | What it is |
|---|---|---|
| [`scripts/README.md`](../scripts/README.md) | live | Activation-code generation, card printing, and `check-rust-deps.sh` (the dead-dependency gate that `-D warnings` structurally cannot see). |

## Archived and historical

| Directory | What it is |
|---|---|
| [`archive/`](archive/) | Retired material: the Wails client's architecture and build guide, a completed deployment packet, and the Gaming-UDP implementation plan. **Read for why, never for what is.** Links into it are one-way — nothing in `archive/` is current. |
| [`history/`](history/) | Curated pre-V5 research: the first business plan, the N4L attacker/defender analysis, and the blocklist research. Start at [`history/README.md`](history/README.md). |

---

## How this doc set is organised

`docs/` is split by **what you are trying to do**, and the split is load-bearing:

| Directory | For | Contents |
|---|---|---|
| `docs/` (root) | Everyone | Navigation and rules only — this index, `STATE.md`, `CONTEXT.md`, `state.toml`. No procedure lives here. |
| `docs/operate/` | The operator | Running, deploying, releasing, recovering the hub. |
| `docs/reference/` | The builder | Contracts, internals, and the diagnosis method. |
| `docs/business/` | The operator | The commercial plan. |
| `client/docs/` | The builder | Client internals, kept beside the client. |
| `docs/archive/`, `docs/history/` | Nobody, yet | Retired material. **The folder carries the status.** |

---

## Layout history

`docs/` was reorganised in 2026-09 (live material split into `operate/` and
`reference/`, front-matter replacing status banners, volatile facts moved to
`state.toml` + `CLAIMS.md`; `client/`, `server/` and `legacy/` separated), and
reshaped on 2026-10-05 (this page became the single index, retired material moved
to `archive/`). [`history/LAYOUT.md`](history/LAYOUT.md) lists the dead paths and
where each file went; documents dated before a move may name old paths — that is
history, not rot.
