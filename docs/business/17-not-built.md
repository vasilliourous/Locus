# 17. What is NOT built

```
audience:    human-operator
status:      live
authoritative-for: the anti-drift guard — what is absent, and must not be described as working
verified-against: server/pb_hooks/, client/src-tauri/src/chrysalis/
```

Claims that appeared in the legacy business documents or have been floated in
planning, and which **do not exist in the current code**.

Verified by grep: `referred_by`, `referral`, `warp`, `trial`, `free_week`
across `server/`, `scripts/`, and `client/src-tauri/src/chrysalis/` return
nothing; `"protocol"`, `v2ray`, `trojan` in the hooks and Chrysalis modules
return nothing.

> **This file is updated *with* a change, never after it.** The term model,
> renewal and search-by-name are built ([`10-lifecycle.md`](10-lifecycle.md),
> [`09-console.md`](09-console.md)); **device binding was removed, not
> finished** — the live model is a single-use, unbound code
> ([`../reference/DEVICE-IDENTITY.md`](../reference/DEVICE-IDENTITY.md)).
> Anything still listed below is genuinely absent.

## 17.0 Still not built

| Thing | Status |
|---|---|
| **Free-tier quota that the operator controls** | **NOT BUILT.** The allowance is counted client-side and is not configurable from the console ([`09-console.md`](09-console.md) §9.3, [`04-tiers.md`](04-tiers.md#443-why-enforcement-is-client-side-and-what-that-means)). |
| **A middleman ledger** | **NOT BUILT.** Renewal detail records optional `price`/`middleman`, but nothing aggregates them ([`09-console.md`](09-console.md)). |
| **Renewal prompting / notification** | **NOT BUILT.** Nothing tells the operator a given student is due; the worklist is passive ([`redesign/01-identity-without-pii.md`](redesign/01-identity-without-pii.md) §1.2). |
| **A verified live migration** | **NOT DONE.** The term backfill script exists with a dry-run, but it has never been run against the deployed hub ([`redesign/05-migration-and-live-data.md`](redesign/05-migration-and-live-data.md)). |
| **A verified end-to-end renewal** | **NOT DONE.** The arithmetic and the wire handling are tested; a renewal reaching a *running* client is not. |
| **Per-user traffic accounting** | **NOT BUILT — and structurally blocked.** One code per tier shares a single Shadowsocks password, so free users are indistinguishable on the wire ([`04-tiers.md`](04-tiers.md#443-why-enforcement-is-client-side-and-what-that-means)). This is what forces the client-side quota. |
| **Server-enforced free *quota*** | **NOT BUILT — only the free *rate* is enforced server-side.** Free UDP and TCP are both capped at 1 Mbps by `tc` at the hub, but the 10 GB allowance is still counted by the client ([`04-tiers.md`](04-tiers.md#410-the-free-plans-udp-abuse-surface-accepted-and-bounded)). A modified client can exceed the allowance at 1 Mbps indefinitely. |

| Claim | Verdict |
|---|---|
| **Brutal-CC tier differentiation** | **DEAD** — module removed 2026-08-01. All tiers are BBR ([`04-tiers.md`](04-tiers.md#421-the-brutal-cc-differentiation-is-gone)). |
| **Referral cards** (`referred_by`, discount/free-week) | **NOT BUILT — and rejected.** Does not fit a code-gated, physical-distribution product; the middleman already is the referral mechanism ([`11-growth.md`](11-growth.md#112-referral-cards--re-derived-and-rejected)). |
| **Tier bundling** (Strike → free code) | **NOT BUILT — reconsider.** Survives the carrier critique; kept as proposal P3 ([`18-open-items.md`](18-open-items.md)). |
| **Warp Lite / Cloudflare Warp tier** | **NOT BUILT** (no `warp` anywhere). |
| **Protocol swapping via heartbeat** | **NOT BUILT** ([`15-continuity.md`](15-continuity.md#151-the-gap-stated-plainly)). |
| **Server-side free-tier quota** | **NOT BUILT** — no per-user accounting exists; the quota is client-side ([`04-tiers.md`](04-tiers.md#443-why-enforcement-is-client-side-and-what-that-means)). |
| **Fake protocol names in UI** | *Partially honoured* — the UI simply shows tier names; no rename logic needed. |
| **Client-side bandwidth throttling** | **Changed** — caps are enforced **server-side** by `tc`. The *quota* is the one client-side control. |

## 17.1 The free tier's build status

The free tier is **partly built and partly not** — this table is the boundary.
The honest summary: the *enforcement* works end to end; the *purchase* does not.

| Piece | Status |
|---|---|
| The 8443 cap at 1 Mbps | **BUILT** — `04-tc.sh`, both the applied class and the reboot unit, held in agreement by `check-consistency.sh` §23. |
| The `free` tier row | **BUILT** — seeded as the free plan's only row. |
| The allowance, sent by the hub | **BUILT** — `free_allowance_mb` / `free_throttle_mbps` on the heartbeat, gated to the free/eco tiers. |
| Client-side counting of the 10 GB allowance | **BUILT (fixed 2026-11-23)** — `client/src-tauri/src/chrysalis/usage.rs` (pure, fake-clock tested) plus `chrysalis/meter.rs`, which is the **producer**: it folds the Core's lifetime `upTotal`/`downTotal` from the `/traffic` stream into the stored window. The *number* is the hub's (`free_allowance_mb`). **This row was previously wrong in a way that hid a shipped defect:** the pure module was tested and documented as BUILT while `Usage::record` and `store::store_usage` had **no caller**, so the counter in the field never moved and the usage bar read a permanent zero. Only the wiring could have caught it, which is why `check-consistency.sh` §23(h) now asserts the producer, the flush, the allowance mirror and the gate each have a caller. |
| The usage bar | **BUILT** — `components/connection/usage-bar.tsx`, wired into the connection screen. Renders nothing for a paying tier. |
| The 80% warning and the throttle banner | **BUILT** — as the bar's colour and its summary line. |
| **The upgrade route beside the throttle state** | **BUILT (3.2.26)** — the throttle line is followed by a sentence naming the action (contact the middleman about Full). There is no self-serve checkout to link to; a code is a physical card ([`08-distribution.md`](08-distribution.md)). |
| **The throttle's act** | **BUILT (2026-11-23), and not as a speed cap.** The free plan's 1 Mbps ceiling is the **hub's** per-port `tc` class and applies either way; a client-side *speed* reduction is impossible at the config level (the engine accepts `rate-limit`/`max-rate` and enforces neither — measured) and a per-OS shaper would risk the paying tiers, which share the client build. What the client enforces instead is the **decision**: a spent allowance refuses a *new* free tunnel (`usage::allows_new_connection`, checked on the connect path). A live tunnel is never torn down. `Unlimited` — a paying tier, or a hub sending no allowance — never refuses, which is what makes the gate structurally incapable of touching a paid plan. |
| **Operator control of the allowance from the console** | **NOT BUILT.** The value is in the hook, so it is changeable without a release but not from the console UI ([`09-console.md`](09-console.md) §9.3). |
| **Whether the throttle actually slows a real connection** | **NOT APPLICABLE, restated 2026-11-23.** There is no client-side slowdown to verify: the ceiling is the hub's `tc` class, which is already in force. What *is* unverified is the gate itself — that a real device crossing the allowance is refused on the next connect — because that needs a live hub and a spent code ([`../reference/STILL-OPEN.md`](../reference/STILL-OPEN.md)). |

> **Inert until the hooks are deployed.** The hub runs its own copy from
> `/root/server/`, not this checkout, so a merge alone changes nothing a student
> feels. `server/scripts/deploy.sh` is the routine path (diff-based, atomic,
> verifies afterwards); `setup.sh` re-runs remain how a blank VPS is provisioned
> and how a drifted `/root/server/` is restored. `deploy.sh` stages its upload
> under `/root/server/`, so a later `setup.sh` re-run does not revert it. A
> heartbeat whose response lacks `free_allowance_mb` is proof the hook is still
> stale. The *client* half is live as soon as the matching version installs.
>
> **As of 2026-11-29 the deployed hooks match this tree** — all 10 in sync, and
> the free-tier/override work is therefore live rather than merely merged
> ([`../operate/CLAIMS.md`](../operate/CLAIMS.md) A39).

See [`18-open-items.md`](18-open-items.md) for the implementation items.

## 17.2 The merge's build status

The Free/Full merge is **mostly documentation and config**, and this is the
boundary between what the tree now says and what the hub now does.

| Piece | Status |
|---|---|
| `04-tc.sh` — 8444 retired, 8445 at 100mbit | **BUILT** — and the module's existing filter flush drops the stale 8444 class on its next run. |
| `02-shadowsocks.sh` — no `stealth` service | **BUILT** — a fresh box gets three shadowsocks instances (Free, Budget, Full), none of them `stealth`. |
| `seed-pb.py` — no `stealth` row | **BUILT** — the seed loop enumerates three tiers; `stealth` is not one of them. |
| The client's tier name | **BUILT** — the badge and palette carry the merged tier's key; the hub keeps emitting `strike`. |
| `check-consistency.sh` §23 for the paid tier, and §27 for the console list | **BUILT** — asserted and observed failing against the pre-merge tree. |
| **The retired `stealth` service on a live box** | **NOT DONE — and cannot be, from the tree.** `setup.sh` is skip-if-exists and will not remove it. This is an operator step ([`14-risks.md`](14-risks.md#148-the-tier-merge-strands-a-live-endpoint-and-nothing-removes-it)). |
| **Existing `stealth` codes in the field** | **UNKNOWN — a world claim.** Whether any code carries `tier: "stealth"` is not answerable from this checkout; the probe and the re-verify command are in [`../operate/CLAIMS.md`](../operate/CLAIMS.md) §5. Until it is answered, the merge ships with a known unknown about real students' codes. |
| **That the merged tier connects on the redeployed hub** | **NOT VERIFIED.** The cap, the row and the client's reader agree *in the tree*; that a student's client reaches 8445 and gets UDP on the live hub has not been run here. |

> **Nothing in the hub half is live until `setup.sh` re-runs.** A paid code whose
> heartbeat still resolves a 200 Mbps class, or a `shadowsocks-stealth` that is
> still `is-active`, is proof the box has not taken the merge
> ([`15-continuity.md`](15-continuity.md#153-what-this-merge-changed-about-continuity)).

See [`18-open-items.md`](18-open-items.md) for the implementation items.
