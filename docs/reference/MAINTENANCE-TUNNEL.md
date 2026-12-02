# The client's tunnels to the hub

```
audience:    builder + human-operator
status:      live
authoritative-for: the client's two tunnels to the hub on a network that blocks it by name — the
                   pre-activation bootstrap tunnel (§10-§14) and the free-tier maintenance tunnel
                   (§1-§9) — and what is not yet proven about either
verified-against: client/src-tauri/src/chrysalis/activation_tunnel.rs, client/src-tauri/src/chrysalis/tier.rs,
                  client/src-tauri/src/chrysalis/hub/client.rs, client/src-tauri/src/chrysalis/probe.rs,
                  client/src-tauri/build.rs, server/modules/09-activation-tunnel.sh,
                  server/modules/08-firewall.sh, client/src-tauri/tests/activation_tunnel_end_to_end.rs
```

```
evidence tiers used in this file
  RESOLVED      reproduced or measured from this checkout, with the test or command named
  DE-RISKED     covered by a simulation; explicitly NOT evidence about a real appliance
  PROVISIONAL   reasoned from the code; no test
  UNPROVABLE    cannot be tested from a checkout; see §8.3 for the measurement that would settle it
```

> **Two tunnels, one file, one shared cause.** §1–§9 are the **maintenance tunnel**
> (`:8443`, the free tier, available only to a device that has already enrolled);
> §10–§14 are the **activation tunnel** (`:8453`, the bootstrap listener, the one
> route a device that has *never* enrolled has). They were two documents until
> 2026-12-01 and have been merged, because they are one mechanism seen at two stages
> of the same device's life, they share one code module
> (`chrysalis/activation_tunnel.rs`), and their "what is not yet proven" sections
> had drifted into disagreeing with each other about the same measurements. The
> section numbers of both originals are unchanged, so a citation written before the
> merge still resolves — the activation tunnel's §3.1 is §11.1 here, §6.6 is §13.6,
> and `§10.4` was `§1.4`.
>
> **Which one a support report is about** is decided by the sentence the client
> printed, not by guesswork: §6 enumerates every sentence about the maintenance
> route, and §11.1 lists the closed set of paths the activation tunnel can carry at
> all. A request to a path outside that set never went through it.

# Part I — the maintenance tunnel (`:8443`)

## 1. What it is

A shadowsocks connection to the hub's **free tier** (`:8443`, `ECO_PASS`), dialled
with credentials compiled into the binary. It needs no discovery handshake and no
hub round-trip to form, which is the whole point: it is the one route available to
a device that cannot reach the hub's name.

The generated document carries two candidates for the same listener: the hub's
compiled address first, and the hub's name second. The address comes first because
that is the form measured working on the network this route exists for (§2) and it
needs no resolver. The name is a second **form**, not a second presentation: a
Shadowsocks stream carries no destination name on the wire, so the only thing a
name candidate changes is which address the engine dials — whatever the name
resolves to. It helps exactly when that resolution differs from the compiled
constant (a rotated constant, several A records, or a DNS-based allowlist that
hands out a permitted address for the allowlisted name) and is dead weight when it
does not. `url-test` moves off a failing first member; see §8.1 for the evidence
this rests on and what is unproven.

Split scope: it carries **this process's hub-bound traffic only** — activation,
heartbeat, the session probe, the update download, and the plan tunnel's own
outbound. It never carries a student's traffic; user traffic goes through the
plan tunnel.

**The session probe is the one caller that does not wait for a failure.** Every
other hub call tries the tunnel only after a direct attempt has failed in a way
that had no HTTP status at all (§3). The probe tries both routes on every
invocation, starting an engine if none is warm, because it is a single
human-initiated request on the exact network the tunnel exists for — see
[`AUTH-STATE.md`](AUTH-STATE.md) and the transport note in
`chrysalis/probe.rs`. The practical consequence for an operator: **a probe on a
blocked network can take several seconds the first time, and that is the engine
starting, not the hub hanging.**

## 2. The failure it addresses

A Palo Alto appliance inspects HTTPS and kills the connection to the hub's domain,
so anything that names it is blocked. Ports are not blocked, and a tunnel formed
before joining the network keeps working — which is the proof that the transport
is fine and only *discovery* is broken. The maintenance tunnel bypasses discovery
rather than fixing it.

> ### ✅ "Ports are not blocked" is CORRECT — measured on that network, 2026-11-19.
>
> An earlier revision of this section asserted the opposite. It was wrong, and the
> way it was wrong is worth keeping: it tested **plaintext `GET`s** and inferred
> that the destination was unreachable.
>
> **What the appliance actually does.** A plaintext `GET` to `:8443` or `:8445`
> returns `HTTP/1.1 503` carrying the filter's own *"category of high-risk"* page,
> because plaintext is something it can read. A `GET` to a port nothing serves
> returns no HTTP status at all. So it answers in place **on the ports it has
> classified** — and classification is of the *content it can read*, not of the
> port number.
>
> **What the tunnel does.** A Shadowsocks stream presents no name and no
> plaintext, so there is nothing to classify. Driving this tunnel's exact
> generated config (`ss` / `2022-blake3-aes-256-gcm` / `ECO_PASS` / the hub
> address / `:8443`) through the vendored engine **from that network**:
> `/api/health` returned the path filter's `403` (decrypted, path refused —
> exactly right) and `POST /api/activate` returned **`400`**, PocketBase's own
> invalid-code answer. The plan port behaved the same way: `:8445` with
> `STRIKE_PASS` carried `https://example.com` to **`http=200`**.
>
> **So this tunnel works on the network it was built for.** A24 in
> [`../operate/CLAIMS.md`](../operate/CLAIMS.md) §5 is the measurement. What is
> still unknown is why the *app* does not form the same connection when an
> equivalent hand-built raw-address config does — see §8.

## 3. The switch rule

```rust
if error.status().is_none() { retry_through_maintenance() }  // nothing answered
else { /* the hub answered; a 4xx/5xx is not a blocked network */ }
```

**The classifier is not the trigger.** `hub/client.rs:392`
(`retryable_over_tunnel`) matches `ResetDuringHandshake | Refused | Dns`. TLS
inspection truncates the stream, which arrives as a decode error and classifies as
`Transport` — so that gate never fires on the network this exists for. The rule is
"no HTTP status at all", recorded once per session and never re-tested.

## 4. Lifecycle

**Owned by a state machine**, not by a two-branch `if`. See
[`TUNNEL-SUPERVISOR.md`](TUNNEL-SUPERVISOR.md) for the states, the constants and
the reasoning; the short version is that the engine is stopped only after the plan
tunnel has carried traffic for a **sustained** `TUNNEL_HOLD`, not on the first
sample that says so.

Warm at app setup (`lib.rs`, `setup`); driven from `chrysalis_status` via
`activation_tunnel::supervise`, which is the only hook that observes both
transitions. The 60 s idle TTL in `endpoint()` governs the per-request activation
engine, **not** this one — they occupy separate slots, so the maintenance engine is
never idle-killed.

**Changed 2026-11-19.** This section used to say the engine "is stopped when the
plan tunnel is carrying traffic", which was true but unstable: it acted on one
sample. The measured consequence was a start/stop cycle across every TUN-up on the
network this exists for.

Nothing auto-reconnects (`use-connection.ts:315` is the only `chrysalisConnect`
caller), so a dropped tunnel is re-warmed within one poll of the drop — up to 15 s
on the idle interval. Do not expect the drop itself to wake maintenance.

## 5. Why the plan dials an address, not a chain

The plan's `server` comes from the hub as a **hostname**. Once the session has seen
a transport failure, `tier.rs::dial_server` substitutes the hub's compiled address
for the name; both the plan proxy and the UoT proxy (`UOT_PROXY_NAME`,
`Chrysalis-UoT`) take it, since they share one builder.

Chaining via `dialer-proxy` was rejected for two independent reasons: it severs
the plan's TCP when the maintenance engine stops at TUN-up (a tunnel that dies the
moment it succeeds), and `config/runtime.rs:65-68` strips every `dialer-proxy`
when the profile is enhanced, so the emitted chain never survives to the engine
anyway. Substitution is one field and has neither problem.

**What substitution can and cannot break.** Two separate things are usually
conflated here, so they are stated separately.

*The argument.* The plan outbound is `ss`: an AEAD stream that presents no
destination name to anything on the path. Substituting the address therefore
cannot remove a name an SNI filter would otherwise have matched, because no name
was on the wire in either case. This is reasoned from the transport, not from a
network measurement, and it is the reason the substitution is kept: what it
reliably removes is the DNS lookup, the one remedy a DNS-filtered network has.
**Tier: PROVISIONAL** (reasoned from the code; the wire measurement below is
consistent with it but cannot test an SNI filter).

*The measurement, and what it does not show.* Three plan documents differing only
in the outbound's `server` — the hub's name, the same address, and a name that
does not resolve — were carried to a **loopback** SS2022 listener with the
vendored engine: name `200`, address `200`, unresolvable name `502`. That shows
the engine treats the two forms identically when the name resolves, and fails
only when it cannot resolve. It says nothing about a filtering appliance, because
no filter was present. **Tier: DE-RISKED**, explicitly not evidence about a real
network. What would test the SNI question on the network is a name-form plan run
from it (Falsification register F2).

## 6. Operating it

**The key.** `CHRYSALIS_FREE_TIER_KEY` is the hub's `ECO_PASS` from
`server/secrets.env.age`, injected at build time (`build.rs`) and compiled in.

```bash
gh secret set LOCUS_FREE_TIER_KEY --repo <owner>/<repo>
```

**The Actions secret is `LOCUS_FREE_TIER_KEY`; the env var it feeds is
`CHRYSALIS_FREE_TIER_KEY`.** The two names differ deliberately — a secret's name
is a handle to something outside this repository, so it is a deployment contract
rather than a label (`NAME-MIGRATION.md` §3). Setting the secret under the
`CHRYSALIS_*` spelling creates a secret nothing reads.

A tagged build fails without it, and **the failure that matters is on the
artifact, not on the secret**. The check runs in the `Build` job, after compiling,
by grepping the produced binary for **the secret value itself** — `build.rs`
compiles it in via `rustc-env`, so the bytes are present in a keyed artifact and
absent in an unkeyed one. A branch build without the key simply has no maintenance
tunnel.

> **Do not verify this by scanning for `NOT COMPILED IN` (2026-12-02).**
> `build_stamp()` is a runtime `if`, not a `cfg`, so *every* binary — keyed or not
> — contains `available`, `NOT COMPILED IN` and `INCONSISTENT BUILD`. Measured: an
> unkeyed build and a keyed build each contain `NOT COMPILED IN` exactly once. A
> literal scan therefore proves nothing. The capability is still genuinely
> compile-time (`option_env!`), so the *conclusion* "unkeyed builds cannot form
> the tunnel" is true — but that is a fact about `rustc`, not something the
> artifact's string table can show you.

> **Why the guard had to move (2026-12-02).** The check used to live in the
> `verify` job alone, reading the secret from its own `env:` block. That job does
> not compile anything, so it proved the secret *existed* and said nothing about
> whether it *reached the compiler* — and it passed while the `Build` job's
> `env:` block omitted the key entirely. **Every tagged release since the feature
> landed (`v3.4.0`) through `v3.6.2` shipped that way** — ten releases, measured
> from the tag objects on both the local checkout and `origin`: their `Build` step
> contains zero occurrences of the *free-tier* key, under either spelling
> (`LOCUS_FREE_TIER_KEY` at `v3.4.x`, `CHRYSALIS_FREE_TIER_KEY` from `v3.5.0`). For
> `v3.5.0` onward the *activation* key was in the Build step, so enrolment over
> `:8453` still worked while the free route — heartbeat after enrolment, the
> session probe, the plan's `server=` substitution — was dead with nothing on
> screen saying so. That contrast is why it went unnoticed. **`v3.4.x` differs,
> and the difference is small:** its Build step names no `CHRYSALIS_*` spelling
> because the whole file still used the pre-rename `LOCUS_*` spelling — including
> `LOCUS_ACTIVATION_TUNNEL_KEY`, which the `v3.4.x` `build.rs` reads. So the
> **activation tunnel worked** on those four releases and only the free route was
> dead; they were not keyless builds. (An earlier draft said v3.4.x "had neither
> tunnel" — measured with the post-rename spelling, so wrong. `FIXES.md` records
> the correction.) The free-tier key defect and the spelling change are separate;
> this entry fixes the former. A guard that watches a value that is not the value
> being consumed cannot fail.

**School-network test, three scenarios:**

1. **Fresh start** — cold launch on the school network, enter a code. Expected:
   enrolment succeeds, and the activation screen shows *"Using the Chrysalis backup
   route to reach the server."*
2. **Tunnel drop** — press Disconnect, then Connect. Expected: the plan tunnel
   re-establishes without leaving the network.
3. **Home regression** — on an unfiltered network, connect normally. Expected:
   unchanged behaviour, no maintenance engine started.

**Expected log lines:**

```
[maintenance] engine started proxy=socks5h://127.0.0.1:<port>
[maintenance] no key, direct only        (a build without the free-tier key)
[hub] direct failed (no status), switching to maintenance
[hub] retry via maintenance ok           (or: failed err=None, meaning nothing answered)
[plan] server=<ip> (prefer_maintenance)  (or: <domain> (default))
```

A route that could not be **formed** is logged as exactly that, and is never
reported as a route that failed:

```
no maintenance route could be formed; <the call> was not retried through it
```

The probe has its own sentence for the same state: *"The free tunnel could not be
started, so the second route was not tried; that is not evidence that your network
blocks it."* Before 2026-12-01 the client sent that retry direct and reported the
result as "the free tunnel failed too", which named a test it had not run.

`err=None` means the retry also produced no HTTP status; a status there means the
hub answered and the route works but the call did not.

**The probe adds one line and two failure sentences:**

```
[probe] answered via the free tunnel
```

That line means the direct route failed with no status and the tunnel carried the
diagnostic — the same condition, on the same network, as `[hub] retry via
maintenance ok` above. It is logged only on the tunnel path, so its presence is
proof the second route was needed and worked.

The probe's failures are written to be told apart, because "both blocked",
"this build has no tunnel" and "the tunnel was not tried" are three different
answers and an operator chasing the wrong one is how a client defect becomes a
network report. The sentences below are `NoRoute::sentence`'s exact arms:

| Text | Means |
|---|---|
| "This build carries no free-tier key, so the free tunnel was not available. This is very likely your network refusing `<hub>`" | the build has no `CHRYSALIS_FREE_TIER_KEY`; the network is a guess, not a finding |
| "The free tunnel could not be started, so the second route was not tried; that is not evidence that your network blocks it." | a start was attempted and produced no engine — the tunnel was **not** tried |
| "A handover is replacing the free tunnel with the plan tunnel, so the second route was not tried." | a drain was in progress; the engine was deliberately not used |
| "The free tunnel's proxy handle could not be used, so the second route was not tried." | the proxy URL was rejected before any request |
| "Your network is blocking both" | both routes were actually tried and neither answered |

## 7. Known limitations

- **The app does not form this connection on that network, although the
  tunnel itself demonstrably works there (§2, §8).** That gap is a client defect
  and is the open item. It remains open after 2026-12-01: that round fixed ways
  the route could *decline to try* and ways a request could be *reported* as
  having tried (§9.4–§9.7), not the forming itself. No run since has shown a
  connection succeeding where it previously failed.
- The engine's successful start is not covered by a test: it needs a build-time
  key a test binary does not carry.
- The hub's `:8443` **has now been dialled from that network and WORKED**
  (2026-11-19) when driven directly. This line used to say "never dialled".
- The poll intervals live in React and cannot be asserted from Rust.
- The switch wiring is reviewed, not exercised end to end; the rule it calls is
  tested against a real HTTP server.

## 8. The open defect: the app does not form what the config does

**Measured 2026-11-19, from the school network, in one session.** The tunnel's
own generated config, run by hand through the vendored engine, carries
`/api/activate` to the hub and `https://example.com` end to end. A raw-address
Shadowsocks profile in Clash Verge Rev does the same. **The app does not.**

So every premise this document rests on holds on that network, and the failure
is in the app's own path. The candidates, none yet eliminated:

- **The engine is never warm when it is needed.** `warm_maintenance` runs from
  `lib.rs` setup and from `chrysalis_status`; enrolment can be submitted before
  either has finished loading a 60 MB sidecar. *(Partly addressed since: the
  retry path starts an engine on demand — §9.2 — and §9.4/§9.5 removed two ways
  a slot could misreport itself. Not eliminated: the warm race itself is
  unchanged.)*
- **The switch never fires.** The rule is "no HTTP status at all"; the direct
  call must actually produce that, and `retry_over_maintenance` must be reached
  before the response is parsed.
- **The build carries no free-tier key.** `CHRYSALIS_FREE_TIER_KEY` is
  `option_env!`; `Bootstrap::maintenance()` returns `None` silently and the
  routing rule takes the direct branch forever. The Actions secret exists
  (2026-11-13) but the *installed* binary is only as good as the build that
  produced it. *(Since 2026-12-01 this case is no longer silent: the retry
  answers `NoRoute::NoKey` and the probe says so in a sentence of its own —
  §6. A report from a keyless build now names itself.)*
  **This candidate is ELIMINATED for every tag that shipped the feature
  (2026-12-02).** It was real: at the `v3.6.2` commit (`b7a053a`) the workflow's
  **Build** step — the only step whose `env:` reaches the compiler — did not name
  `CHRYSALIS_FREE_TIER_KEY` at all; the key appeared only in the `verify` job,
  which does not compile. The same holds for every tag from `v3.4.0` through
  `v3.6.2` (ten releases, local and `origin` agree). So none of them could form
  the maintenance tunnel, independent of the network. The Build step now sets it
  and `check-consistency.sh` §74 guards the class (`FIXES.md`, 3.6.2). What this
  does **not** explain is whether the app would form the tunnel on the school
  network *with* a keyed build — the other two candidates above are untouched by
  this, and the §8 next-measurement still stands.

**The next measurement is one support log**, and it is decisive: the startup line
for the maintenance engine, then `[hub] direct failed (no status), switching to
maintenance`. Then, in dial order: `tunnel bootstrap candidates
candidates=<a>,<b>` (§9.7), and whatever the retry answered — `retry via
maintenance ok|failed`, or `no maintenance route could be formed`. Absent the
first, the build or the warm path is at fault; absent the second, the switch rule
is; present-but-refused means the route was formed and the far side answered.
Everything here is logged already — nothing new needs building to find out which,
which is the whole reason §9.4–§9.7 changed what is logged and when.

### 8.1 The free tunnel now carries the hub's name as a second candidate (2026-12-01)

The document used to carry the compiled address alone, and the source said so as a
property of its construction. That left the free tunnel with one **form** where the
activation tunnel — which has carried the name since 2026-11-09 — had two.

**What the second candidate is for, stated once.** Not "presenting a name to the
filter" — a Shadowsocks stream presents none. A name candidate matters only when
resolving it yields an address different from the compiled constant: a rotated
constant, several A records, or a DNS-based allowlist that permits the address it
hands out for an allowlisted name and refuses a bare address it did not. That is
DNS address diversity, and it is the only mechanism by which the second form can
help. Where the name resolves to the compiled address, the second candidate dials
the same place and is simply redundant.

**What was measured.** Locally, with the vendored engine. The two documents were
rendered by `render_config` with the real builder's candidate list, differing only
in that list, and each handed to `verge-mihomo` against a loopback SS2022 listener
whose address the first candidate could not reach: the address-only document
answered `502`; the address-then-name document answered `200`, and the engine log
named the second member as the one it used. The same harness was run with the
`url-test` group and confirmed it moves off a failing first member, and treats a
`403` health answer as alive. **Tier: DE-RISKED** — loopback only, no appliance;
it shows the engine's selection behaves as intended, not that a censored network
permits either form.

**How it generalises.** Not "a name is better than an address" — it is neither.
The rule is: wherever a tunnel dials the hub, carry both forms and let the engine
prefer the one this route was measured on. The value of the second form is
entirely in what the resolver returns, so a second candidate that resolves to the
compiled address buys nothing and costs a health check.

**What is unproven.** That a real network exists which permits the hub's name and
refuses the compiled address, and that the name there resolves to a permitted one.
No such network has been measured; A24 records the opposite shape, where the
address works. The decision logic is pinned by
`the_maintenance_tunnel_carries_the_hub_name_after_the_address` and the routing
table; the network claim is **UNPROVABLE HERE**. Falsification register F1.

### 8.2 A torn TLS record is classified `Transport`, not `ResetDuringHandshake` (2026-12-01)

`Failure::is_reset_kind` lists `UnexpectedEof` and `InvalidData` on the stated
grounds that a middlebox which proxies the ClientHello and then drops the flow
produces them. Measured 2026-12-01 with the in-process hostile harness
(`hub/client.rs::hostile`): a record torn mid-handshake and injected garbage both
arrive as `io::Error(Other)` **wrapping** `io::Error(UnexpectedEof | InvalidData)`,
and `io::Error::source()` returns the inner error's source rather than the inner
error, so the classification walk sees only `Other` and returns `Transport`.

Consequences, stated at their tier:

- The **maintenance** retry does not depend on it: that rule is "no HTTP status",
  which both shapes produce. **DE-RISKED** (harness).
- The **activation-tunnel** retry does: `retryable_over_tunnel()` excludes
  `Transport`, so a torn handshake does not reach `:8453`. **PROVISIONAL** — read
  from the code and the measured classification, not observed on a network.
- A fix that descends nested `io::Error`s would also make injected garbage a reset
  (it carries `InvalidData`), which is why it was not taken this round:
  the code has no way to tell "corrupt bytes" from "cut flow". Recorded in
  [`STILL-OPEN.md`](STILL-OPEN.md), not fixed.

Pinned by `a_torn_record_reaches_the_client_as_transport` and
`injected_garbage_is_not_classified_as_a_reset`, so a future change to the
classifier must update them deliberately.

### 8.3 Falsification register

Each row is a claim this document makes that cannot be tested from the checkout,
the measurement that would settle it, and the artifact that carries the
measurement. None of these is a plan to build something; each is a run someone on
the affected network can do with what ships today.

**F1 — the second candidate can help.** *Claim:* a network permits the hub's name
and refuses the compiled address, and the name resolves to an address it permits.
*Measurement:* the hand-driven engine run used in A24, once with the maintenance
document's candidate list cut to the **name only**. Passing is the path filter's
`403` on `/api/health` and PocketBase's `400` on `POST /api/activate`, i.e. the
same result A24 got from the address. *Artifact:* the engine command and its log,
plus the two HTTP answers. *Cheapest route:* one engine run on that network.
*Recorded here; result goes in [`../operate/CLAIMS.md`](../operate/CLAIMS.md) §5 as
a new dated row.*

**F2 — the plan reset is not the substitution.** *Claim:* the TLS reset on `:8445`
is a property of the network, not of dialling the address. *Measurement:* the app's
generated plan document run twice from that network, `server:` set to the hub's
hostname and then to the compiled address, carrying the same HTTPS request.
*Artifact:* both engine runs, plus the client support log lines `[plan] server=…`,
`[hub] direct failed (no status)…` and `[hub] retry via maintenance ok|failed`.
*Cheapest route:* a support log from one connect first — `[plan] server=<ip>
(prefer_maintenance)` plus a failed connect already shows the substitution was
active when it failed, which is the half that matters. *Recorded here and in
[`STILL-OPEN.md`](STILL-OPEN.md).*

**F3 — the reported "free tunnel failed too" was the never-tried path.** *Claim:*
the incident's second line named a route that was never formed. *Measurement:* the
incident's support log. A pre-fix log shows it only by **absence**: no
`[hub] retry via maintenance failed err=None`, and no `[maintenance] engine
started` before it. A post-fix log says it in words: `no maintenance route could
be formed (<reason>)`. *Artifact:* the support log already collected. *Cheapest
route:* read the existing log.

**F4 — a keyed build forms the route.** *Claim:* a release build carrying
`CHRYSALIS_FREE_TIER_KEY` starts the maintenance engine and dials through it.
*Measurement:* one `[maintenance] engine started proxy=…` line at startup and one
`[hub] retry via maintenance ok` after a block. *Artifact:* one support log from a
release build. *Not testable here:* this checkout's test binary carries no key.

**F5 — a torn handshake never reaches the activation tunnel.** *Claim:* §8.2's
consequence for `retryable_over_tunnel`. *Measurement:* a support log from a
network whose appliance tears the handshake, showing whether
`the direct connection to the hub was reset; retrying … through the activation
tunnel` appears. *Artifact:* that line, or its absence, beside
`[hub] direct failed (no status)`. *Recorded here and in
[`STILL-OPEN.md`](STILL-OPEN.md).*

## 9. Failsafes, added 2026-11-19

Four defects of one family were found by measuring on the school network: **every
one of them made the route silently unavailable in the situation it exists for.**
Each is fixed with a guard that was shown failing against the old code.

### 9.1 The retry was refused before anything could start the engine

`should_retry_over_maintenance` was
`error.status().is_none() && maintenance_proxy().is_some()`. The second clause
asked whether an engine was warm *at that instant* — and on a cold launch it is
not, because the background warm is still racing a 60 MB sidecar load. So the one
transport a censored network allows was skipped, the request went direct, and it
failed with exactly the failure that triggered it.

The decision now depends on the **build** (`maintenance_tunnel_available()`), not
on the clock. Guard:
`a_retry_is_decided_by_the_build_not_by_whether_an_engine_is_warm`.

### 9.2 Nothing started the engine when it was needed

`hub_client_for` only ever read a warm engine. `hub_client_for_retry` starts one
on demand (`maintenance_proxy_or_start`), and it is used **only** by the two retry
call sites — a direct call must never pay a 60 MB load on a network that does not
need it. When it cannot start, it says which of the three reasons applies: no key
in this build, the start failed, or one is now warm.

### 9.3 One failure disabled the tunnel for the whole session

A single boolean meant the first failure blocked every later attempt. On this
network, a mistyped activation code fails the advisory `/api/code-lookup`, sets
the flag, and then **the corrected code is refused before it is attempted** — the
student sees the same error twice and must restart the app.

Now: up to `TUNNEL_MAX_ATTEMPTS` (3) failures are allowed, separated by
`TUNNEL_RETRY_BACKOFF`, and a success clears the count — so the cap means "three
in a row", which is what a broken network looks like, and cannot accumulate across
a working session. Guard:
`a_first_failure_does_not_disable_the_tunnel_for_the_session`.

### 9.4 The engine's own state was read through `try_lock`, so contention read as state

*(Added 2026-12-01, from the audit in [`../../DEFECTS.md`](../../DEFECTS.md) L-001,
L-003, L-011, L-012, L-013.)*

Several reads of the engine's state were `try_lock`-based accessors whose
**contention** was interpreted as an answer:

- `tunnel_already_failed()` returned `true` when the counter lock was contended,
  so a request arriving while another recorded a failure was refused with
  "already failed once in this session" for a session whose counter was zero.
  `remember_`/`forget_tunnel_failure` also **dropped their write** on contention,
  under-counting the cap and letting it climb past the reset.
- `refusal_to_start()` decided "already warm" from `maintenance_proxy()`, a
  `try_lock`. Under contention it read cold and authorised a ~60 MB engine load
  that was then discarded because the slot was in fact warm.
- The post-start decision, and the direct-path gate, read `is_draining()` and the
  slot in **two separate acquisitions**. `stop_maintenance_drained` sets the flag
  under the slot lock, so a drain starting between the two reads was invisible —
  and the path handed out a proxy for an engine the drain was about to kill.

All of them wait on the lock now, and each decision that needs two facts reads
them in **one** acquisition feeding a pure function (`decide_after_start`,
`admit`). The rule: *a contended lock is not evidence about the state behind
it.* Guards: `a_contended_failure_counter_is_not_a_failure`,
`a_warm_engine_is_warm_even_under_lock_contention`,
`the_post_start_decision_never_admits_a_draining_engine`,
`the_direct_gate_samples_the_slot_and_the_drain_flag_together`.

### 9.5 A dead engine was reported as a blocked network

*(Added 2026-12-01, from L-019 and L-022.)*

The maintenance engine is a child process the app does not supervise, so in a
background run it can die unseen. Two consequences, both of which produced the
user-facing sentence *"your network is blocking both"* for a request that never
left the machine:

- The slot kept returning the dead handle. `refusal_to_start` called it "already
  warm" and refused to start a live one, and `hub_client_for_retry` handed out a
  client bound to a **closed loopback port**.
- A refusal on that loopback dial then travelled the ordinary "no HTTP status"
  path. Measured: reqwest buries the `ConnectionRefused` under its SOCKS wrapper,
  so it classifies as `Transport` and was indistinguishable from a filter.

The maintenance client's **only** TCP dial is `127.0.0.1:<engine port>`, so a
refusal there is proof the engine exited. The decision is taken at the engine's
own socket: every slot read prunes a handle whose child has exited *or* whose
port is not listening, and the error arm calls `note_engine_gone()`, which drops
the handle, restarts the engine and returns
`engine_dead_message()` — a sentence that never mentions the network. A **live**
engine relaying a far-side refusal is correctly *not* an engine death.
Erring towards "dead" is deliberate: a redundant start costs 60 MB, the other
mistake costs the diagnosis. Guards:
`a_dead_engine_never_becomes_a_client`,
`a_dead_engine_is_dropped_rather_than_offered_as_a_route`,
`a_refused_loopback_dial_is_an_engine_death_not_a_network_failure`,
`a_live_engine_whose_far_side_refuses_is_not_an_engine_death`.

Dropping the handle runs `Tunnel::drop`, whose `child.wait()` is also what reaps
the exited process — so no zombie accumulates per engine death (L-023, measured:
`dropping_a_dead_handle_reaps_the_process`).

### 9.6 The key-bearing engine config was left in the user's profile

*(Added 2026-12-01, from L-014 and L-017.)*

`start_with` writes a generated document whose `password` is the compiled-in
free-tier key. Nothing removed it, so **every connect left a credential file in
the user's profile**. The file now:

- carries the per-start loopback **port** in its name, so two concurrent starts
  cannot share or delete each other's file;
- is held by a `StagedConfig` guard from the moment it is written, so the three
  early returns between the write and the spawn (`engine_path`, readiness,
  `spawn`) remove it too — the case where no `Tunnel` exists to own it;
- is removed by `Tunnel::drop`, after the child is gone.

Guards: `a_stopped_engine_leaves_no_config_with_the_key_on_disk`,
`an_unadopted_staged_config_is_removed`. §6's operating notes assume this holds —
a support bundle taken from a profile should contain **no** file carrying the key.

### 9.7 The candidate line is `info`, and names every candidate

*(Added 2026-12-01, from L-021.)* The line was `debug` and printed only the
first candidate, so a default-level (`info`) background log could not tell
"the engine had an address and a name" from "the engine only ever had one form".
That is the exact question a blocked-network report turns on, so it is now one
`info` line listing every candidate in dial order — names and addresses, never
the key — once per engine start. **PROVISIONAL**: no run in this checkout
produces a default-level background log; the artifact that would settle it is F4.

### 9.8 The startup line reported only the activation key

`build_stamp()` named the activation tunnel alone, so a build could ship with the
maintenance tunnel dead and the log would still say "available" — true about the
wrong tunnel. It now reports both. Guard:
`the_build_stamp_reports_the_maintenance_tunnel_too`.

`CHRYSALIS_FREE_TIER_KEY` also gained a `_PRESENT` build stamp
(`build.rs`), the same shape the activation key has had since three releases went
out keyless.

### 9.9 The screen said nothing during the slow part

`ChrysalisStatus.bootstrapping` required a warm engine, so during the on-demand start
— precisely the window where the student is waiting — the caption *"Using the
Chrysalis backup route to reach the server"* was absent. It now reports the session's
preference plus whether the build carries a key.

### 9.10 What is still not guaranteed

These remove the ways the route could **decline to try**. They do not make a
blocked network work: if the appliance ever starts classifying an opaque stream
on `:8443`, no client-side change helps. That was tested on 2026-11-19 and it
does not, today — A24 in [`../operate/CLAIMS.md`](../operate/CLAIMS.md) §5.

---

# Part II — the activation tunnel (`:8453`)

**The other half of the same problem.** Part I is what a device does once it has a
tunnel credential; Part II is how it gets one on a network where the hub cannot be
reached by name. Read §10 first if you are diagnosing "the student cannot enrol";
read §1 first if you are diagnosing "the student is enrolled and cannot connect".

## 10. The failure, as measured

A student on a school network could not activate. The client reported:

```text
Could not reach the Chrysalis hub at https://<hub>/api/activate:
  error sending request for url (https://<hub>/api/activate).
```

That message names no cause, and the reason is a defect recorded in §12.1.
The cause was established by running `curl` **on the school network**, not by
reading code. Two traces, both reproduced on 2026-10-29:

### 10.1 Port 443 — reset during the TLS handshake

```text
*   Trying <address>:443...
* ALPN: curl offers h2,http/1.1
* TLSv1.3 (OUT), TLS handshake, Client hello (1):
* Recv failure: Connection reset by peer
* OpenSSL SSL_connect: Connection reset by peer in connection to <hub>:443
curl: (35) Recv failure: Connection reset by peer
```

Read the order: DNS **resolved** (`Trying <address>`), TCP **connected**, the
ClientHello **was sent**, and the reset arrived **after** it. This is not DNS
blocking and not a closed port. It is an inline appliance reading the SNI —
visible in cleartext in the ClientHello — and resetting the flow before any
certificate is presented.

### 10.2 Port 8443 — the block is by name and category

```text
< HTTP/1.1 503 Service Unavailable
<title>Application Control Violation</title>
The website <hub>:8443/ has been deemed unsuitable by your school administrator
Reason: The category of high-risk has been blocked by your school administrator.
```

This is the filtering appliance **answering in place of the server**. It read
`Host: <hub>:8443` from a plaintext HTTP request and denied it by category.

### 10.3 What the two traces together mean

Both blocks are the same decision: **the destination is blocked when its name is
visible.** TLS exposes the name in SNI; plain HTTP exposes it in `Host`.

This is the whole reason a student's tunnel works while enrolment does not. A
Shadowsocks stream is AEAD ciphertext end to end — it presents **no hostname** to
anything on the path. So the block is not a property of a *port*: it is a
property of whether a name is exposed. That distinction matters, because an
earlier reading of this incident concluded the reverse and reasoned from it.

### 10.4 Two inferences that were wrong, and are recorded so they are not repeated

- **"Port 8453 is filtered by the network."** It was not. `curl` to 8453 timed
  out because `08-firewall.sh` never opened it — `ufw default deny incoming`
  with no rule. A timeout with no firewall rule behind it says nothing about the
  network. The port is now opened so the question can be asked meaningfully.
- **"8443 proves an SS port passes."** It proves plaintext HTTP on 8443 is
  categorised and blocked. The evasion is the absence of a readable name, not a
  blessed port number.

---

### 10.5 Why the client cannot fix this alone

Three mechanisms exist for "the hub's default name is unreachable", and none of
them can help a device that has never activated:

| Mechanism | Why it cannot rescue a new device |
|---|---|
| `contract::resolve_hub_url` — an operator-set override | The value is stored **on the device**. A device that has never run has no override, and nothing can deliver one to it. |
| The `hub_alias` offered over the heartbeat | Requires a successful heartbeat — which requires the hub to already be reachable. |
| `contract::LEGACY_HUB_URL` | Same class: every build before 3.3.2 has it compiled in, and the only channel that could carry a new name needs a working hub. |

The pattern is the same in all three: **the escape hatches are delivered over the
connection they exist to repair.** Activation is what *issues* the tunnel
credentials — `server`, `server_port`, `password`, `method`, `uot_port` all
arrive in the `/api/activate` response — so there is no tunnel to ride before
activating.

The only escape is a transport that exists **before** entitlement.

---

## 11. What the activation tunnel is

A Shadowsocks listener on the hub that carries a **closed set of enrolment
endpoints**, and nothing else.

```text
client ──SS (no readable name)──▶ :8453 ssserver
                                    │  decrypts, forwards to 127.0.0.1:18090
                                    ▼
                          path filter (allowlist + rate limit)
                                    │
                                    ▼
                          127.0.0.1:8090 PocketBase
```

| Piece | Where it lives |
|---|---|
| The listener and forwarder | `server/modules/09-activation-tunnel.sh` |
| The opened port | `server/modules/08-firewall.sh` (`ACTIVATION_TUNNEL_PORT`, default 8453) |
| Module ordering | `server/setup.sh` — after `02` (needs `ssserver`) and `06` (needs `:8090`), before `08` |
| The guards | `server/scripts/check-consistency.sh` §40 |
| The **client** half | `client/src-tauri/src/chrysalis/activation_tunnel.rs` — see §13 |
| Its proof | `client/src-tauri/tests/activation_tunnel_end_to_end.rs` |

### 11.1 The allowlist is the security boundary

The forwarder reaches PocketBase **directly, bypassing Caddy** — and Caddy is
where `/api/admin/*`, `/admin/` and `/updates/` are separated, and where the
activation rate limit lives. The bootstrap credential is compiled into the
client, so it must be assumed public. Everything that makes that acceptable is
the allowlist:

```
/api/activate
/api/code-lookup
/api/heartbeat
/api/release-entitlement
/api/session-probe
```

Deliberately excluded: `/api/admin/*` (privileged — the console's channel, never
a student's), `/api/release`, `/updates/*`, `/admin/`, `/_/`.

The last two were added after the original three, and each is argued in
`09-activation-tunnel.sh` beside its entry:

- **`/api/release-entitlement`** is what frees a code for a reinstalling student.
  A device that can only reach the hub through this tunnel could otherwise enrol
  but never sign out, so it could not move machines.
- **`/api/session-probe`** is the surface support *asks a student to reach*
  ("open Account, run the check, send me the code"). The network that made them
  call support is the same one that would block a direct probe, so leaving it out
  would make the diagnostic unavailable in the one condition that causes the
  report. It is strictly weaker than its neighbour: it writes nothing at all, not
  even `last_seen_at`, and reveals nothing to a caller who cannot present the
  machine's redacted fingerprint.

Refusals return `403` with an **empty body**. A bootstrap endpoint must not
describe what it protects.

### 11.2 The rate limit is reproduced, not assumed

Caddy limits `/api/activate` to 5 events per 10 minutes per source
(`05-caddy.sh`, the `zone activation` block). This path bypasses Caddy, so the
forwarder enforces the same limit itself. `check-consistency.sh` §40 reads
**both** numbers and fails when the tunnel's is laxer — a second, looser limit on
the endpoint that mints entitlements would be the weakest link.

**There are now three buckets, one per kind of call, and each exists so that one
kind cannot spend another's budget:** `activate_` (enrolment, 5 per 10 min),
`release_` (sign-out, 10 per 10 min) and `probe_` (the diagnostic, 10 per
10 min). Each matches the Caddy zone beside it, and §40 fails if any is laxer on
either side. The reason they are separate is argued in `device_release.pb.js` and
`session_probe.pb.js`: spending a student's activation budget on a support
diagnostic would lock them out of the screen that explains their code.

> **The bucket was shared by every tunnelled client (found and fixed 2026-11-09).**
> A limit per *source* needs a distinct source, and this path had none: the
> forwarder reaches PocketBase at `127.0.0.1:8090`, so both enrolment hooks keyed
> their budget on loopback. `/api/activate` does not require a device fingerprint
> (deployed clients omit it), so **every** tunnelled student shared one `activate_`
> bucket — the first five in a class would activate and the rest would be told
> "too many attempts", which a client reports as a failure to reach the hub.
>
> The forwarder now sets `X-Chrysalis-Bootstrap` to a digest it computes itself
> (`sha256(bootstrap key | peer address)`, truncated to 32 hex characters). It is
> per-source, reveals no address, and cannot be forged by the client because the
> forwarder overwrites any value the client sent. Both hooks read it after the
> fingerprint and before the address. `activation_attempts.ip` is left **empty**
> on that path rather than filled with loopback, which would look like data.
> `§40.8` asserts the header is set, that the identity derives from the observed
> peer, and that both hooks use it in their key.

### 11.3 The bootstrap key

The listener's password is a fixed value shipped in the client build. It does
**not** rotate, on purpose: rotating it would strand every deployed client, and
the channel that could deliver a new one is the very call this tunnel exists to
make possible.

Where it lives:

| | |
|---|---|
| Source of truth | `ACTIVATION_TUNNEL_KEY` in `server/secrets.env.age` (see [`../operate/SECRETS-MANAGEMENT.md`](../operate/SECRETS-MANAGEMENT.md)) |
| On the box | `/etc/chrysalis/activation-tunnel.key`, mode `0600`, directory `0700` |
| In the repo | **nowhere** — a tracked credential is a build failure (`check-consistency.sh` §29) |

If the key is absent from the secrets bundle the module **generates one and warns
loudly** that it will match no shipped client. That is deliberate: a deploy must
not stop because a key is missing, but a silent mismatch would waste a whole test
round.

**The bundle now contains it** (added 2026-11-04), so a deploy takes the
`"Using ACTIVATION_TUNNEL_KEY from the decrypted secrets"` path rather than
generate-and-warn. Remaining work:

1. ~~Put a 32-byte key in the plaintext env and re-encrypt.~~ **Done 2026-11-04**;
   `secrets-decrypt.sh --check` reports the bundle at 11 variables.
2. **Compile the same value into the client** before any build that is expected to
   use the tunnel. There is no client code for it yet (§13), so this lands with that
   work, not before — and until it does, the key is stable on the hub but matches
   no shipped client.
3. Re-run `setup.sh` and confirm the module logs *"Using ACTIVATION_TUNNEL_KEY from
   the decrypted secrets"* **and** *"Activation tunnel key verified"*.

> **Why step 3 now has a second line.** The generate path had a defect: it wrote
> the key to `/root/.tier_passwords` but never `export`ed it, so the config that
> ssserver actually ran could disagree with the value an operator reads. Nothing
> on the hub reports that — clients are simply refused. `setup_key` now exports on
> every path, and `verify_key_consistency` compares the stored key against the
> config's `password` by sha256 before any service restarts. See
> [`../operate/SECRETS-MANAGEMENT.md`](../operate/SECRETS-MANAGEMENT.md).

> **Not written down here, on purpose.** The value is a credential; this document
> says where it lives and what shape it is, which is everything a reader needs.
> Do not paste it into a document, an issue, or a chat — a credential that travels
> through a conversation has to be treated as public afterwards.

---

## 12. What is verified, and what is not

### Verified (by running things, on the tree)

- The allowlist predicate was executed against 13 paths and correctly **refused**
  `/api/admin/fetch-release`, `/api/activate/../../admin/x`,
  `/api/%2e%2e/%2e%2e/admin/fetch-release`, `/updates/...`, `/admin/`, `/_/`, and
  an upper-case variant.
- The rate limiter was executed: attempts 1–5 allowed, the 6th and 7th refused,
  and a different peer address unaffected.
- `check-consistency.sh` §40 passes, and each of its assertions was **observed
  failing** against the defect it catches: an admin path added to the allowlist, a
  rate limit of 50 instead of 5, the tunnel moved onto 8443, and the firewall rule
  removed.
- The hub answers on 443 from an uncensored network with a valid chain; the TLS
  interception above is a property of the school network, not of the hub.

### Not verified — and these are the ones that matter

**Updated 2026-12-01.** Two of the four below were measured on 2026-11-19 and are
**answered**; the list had not been updated to say so, which is the defect §2 of
this file spends a paragraph on. What is answered points at the measurement rather
than repeating it (§2, A24 in [`../operate/CLAIMS.md`](../operate/CLAIMS.md) §5).

- **That the appliance tolerates an opaque stream on this port — ANSWERED, YES.**
  Measured from inside that network: this module's exact generated config reached
  the hub, `/api/health` came back `403` from the path filter and
  `POST /api/activate` came back `400`, PocketBase's own answer. The appliance
  classifies what it can *read*. **The measurement is in §2** and is not repeated
  here.
- **That `:8453` is reachable from that network — ANSWERED for an opaque stream,
  and plaintext is *refused* rather than silent.** A plaintext `GET` gets the
  filter's `503` page, which is the appliance reading something it understands;
  the Shadowsocks stream on the same port completes. The `curl -v` recipe this
  entry used to prescribe would therefore report a *blocked* port that a tunnelled
  request goes straight through — do not run it as a reachability test.
- **That a real activation completes over it.** The client half exists (§13) and
  the mechanism is proven on loopback against a stand-in filter, but no device has
  activated over this path. §13.6 lists what remains.
- **That the deployed hub's forwarder answers a tunnelled request.** Two readings
  remain open (a different process on the port, or something upstream resetting
  non-standard ports); the 2026-11-09 observation below records both. This is an
  operator step, not a client one, and it is the item that blocks the one above.
- **That any of this reaches a deployed device**, until `setup.sh` re-runs on the
  hub. See [`../reference/STILL-OPEN.md`](../reference/STILL-OPEN.md).

---

## 12.1 Three client defects this incident exposed

Recorded here because they turned a locatable fault into a mystery, and each is a
bug in its own right.

1. **The error is truncated before it is shown.** chrysalis/activation.rs` formats
   `"{error}"`, where `reqwest::Error`'s `Display` is the generic outer message
   ("error sending request for url …"). The cause is in the `source()` chain and
   is discarded.

   **Corrected 2026-11-01.** This entry used to say `"{error:#}"` would have
   named the cause. **It does not.** `reqwest::Error`'s `Display` prints only the
   kind and the URL and never consults the alternate flag, so `{:#}` produces the
   identical string. Measured on a mid-handshake reset:

   ```text
   Display(default) = error sending request for url (…)
   Display({:#})   = error sending request for url (…)      ← no change
   Display(chain)   = error sending request for url (…): client error (Connect):
                      Connection reset by peer (os error 104)
   ```

   Fixed by walking `source()` in `activation.rs::describe_chain` and
   `heartbeat.rs::describe_beat_chain`.
2. **`chrysalis::hub::diagnose()` has no callers.** The one function written to
   distinguish a root-store failure from a reachability failure is `pub` and
   never invoked, so the diagnostic does not reach a support log.
3. **`Failure::Transport` is a catch-all.** A DNS failure, a refused connection
   and a reset during the handshake classify identically, and `remedy()` returns
   `None` for all of them — the student is told nothing, and the log records
   nothing that separates them.

   **Fixed 2026-11-01.** `Failure::ResetDuringHandshake` now separates the reset,
   classified from the `io::ErrorKind` (`ConnectionReset`/`BrokenPipe`) rather
   than from prose, and only when `is_connect()` has already narrowed the failure
   to the connection phase. It carries its own `remedy()` sentence.
   `Failure::retryable_over_tunnel()` is true for that variant and nothing else,
   which is the rule the fallback in §13 keys on: a DNS failure, a refusal and a
   certificate error are all explicitly excluded, because a different transport
   cannot fix them.

---

## 13. The client half — built 2026-11-01

**This section used to say "there is no client code that uses this tunnel." That
is no longer true.** The client half is `client/src-tauri/src/chrysalis/activation_tunnel.rs`,
and the fallback is wired at the two call sites that resolve the hub through
`contract::hub_url()`:

- chrysalis/activation.rs::post_json` — `/api/activate`, `/api/code-lookup`
- chrysalis/heartbeat.rs::beat` — `/api/heartbeat`

Scope stays **activation and heartbeat**. Tunnelling the update path is a separate
decision with its own signature surface and is still not part of this work — the
update path's own escape (following the host the request arrived on) is
`DEPLOY.md`'s alias section and `update.pb.js`, not this tunnel.

### 13.1 How it decides to fall back

A direct hub call that fails is classified (`hub::Failure::classify`). The tunnel
is attempted when the class is `ResetDuringHandshake` **or `Refused`**, and a
bootstrap key was compiled into the build (`activation_tunnel_available()`).
Everything else — DNS, certificate, protocol, an answered-but-unreadable response
— is reported as before. That rule is `Failure::retryable_over_tunnel()`.

> **Corrected 2026-11-06: `Refused` is in the set, and it was the defect.**
> The set used to be `ResetDuringHandshake` alone, on the reasoning that "a
> different transport to the same address will be refused too" — true only when
> the **same party** answers on both. On the network this exists for, the machine
> that answers is the filter: it proxies the ClientHello and tears the flow down,
> which reaches the process as a reset *or* a refusal depending on how far it got.
> With only the reset case in the set, the day the appliance answered with a
> refusal, the one transport built for that situation was never attempted. A hub
> that is genuinely down now costs one extra refused SOCKS dial, reported in the
> same sentence as the original failure.

### 13.1a The two other defects that made the tunnel inert regardless

Both were found on 2026-11-06 while checking why a school device never used it.
Neither is visible in a test that only covers the fallback decision.

- **The outbound dialled `127.0.0.1`.** The generated engine config named the SS
  server as `127.0.0.1` — the *student's own loopback* — under a comment claiming
  mihomo rewrote it to the server's host. It does not: the outbound connects to
  exactly the `server` it is given. The tunnel could therefore only ever have
  worked against a listener running on the client machine. It now dials
  `contract::ss_hub()`, the host of the resolved hub URL, so a device moved to an
  alias also moves its bootstrap dial. Pinned by
  `the_config_dials_the_hub_and_not_the_local_machine`, which was shown failing
  against the old value.
- **The key was not reliably compiled in, and nothing said so.** `build.rs` now
  re-emits `CHRYSALIS_ACTIVATION_TUNNEL_KEY` as a `rustc-env` with an explicit
  `cargo:rerun-if-env-changed` (cargo does not reliably rebuild a crate for an
  `option_env!` that was absent last time), and stamps whether one was present so
  the binary can report it. `activation_tunnel::build_stamp()` is logged at
  startup, warning when absent. CI now **fails a tagged build** without the key;
  before that line existed, three releases shipped keyless.

### 13.1b The engine is shared across the two enrolment calls

Enrolment is two requests — the advisory `/api/code-lookup`, then `/api/activate`
(`pages/activation.tsx`). With a fresh engine per call, two things went wrong on
exactly the network this exists for:

- each call paid a full start of a 60 MB sidecar on a school laptop; and
- the failure flag is session-scoped, so a transport failure on the *advisory*
  lookup made `post` refuse the *activation* without attempting it — a request
  whose answer nothing depends on disabled the one that enrols the student.

The engine now lives in a single slot, reused while it has been idle for less
than `TUNNEL_IDLE_TTL` (60 s) and killed on a transport failure, so a retry never
reuses the listener that just failed. Pinned by
`a_warm_engine_is_reused_so_two_requests_cost_one_start`, shown failing when the
slot is not reused.

### 13.2 How a request actually gets through

The engine is the vendored mihomo sidecar, started as a **separate instance**:
loopback only, one Shadowsocks outbound, one `MATCH` rule, no external
controller, torn down after `TUNNEL_IDLE_TTL` of disuse (§13.1b). Not the Core —
before activation the Core does not exist, which is the whole problem.

```text
post_json / beat
  └─ engine (SOCKS 127.0.0.1:<ephemeral>) ──SS──▶ <ss_hub>:8453
       └─ HTTP POST http://127.0.0.1:18090<path>
            └─ path filter (allowlist + rate limit) ──▶ PocketBase:8090
```

`<ss_hub>` is a NAME (`contract::ss_hub()`, derived from the resolved hub URL),
not an address. The stream presents no hostname to the filter; resolving it is
the one step the network still gets a say in, and the bootstrap port is precisely
where that say does not matter.

> **Corrected 2026-11-09.** That last sentence was true about the *filter* and
> false about the *fallback*: the engine must resolve `<ss_hub>` before it can
> dial anything, so a network that filters DNS left the tunnel unable to help with
> the very failure `Failure::Dns` names. The engine now carries an **ordered
> candidate list** — the name first, then
> `contract::ACTIVATION_TUNNEL_ADDR` (a compiled address literal, overridable at
> build time via `CHRYSALIS_ACTIVATION_TUNNEL_ADDR`) — and `Failure::Dns` is retryable
> over the tunnel because of it. The group is a `url-test` over both candidates;
> a `select` group would have stayed on its first member forever. `§48` guards the
> constant: it must be an IPv4 literal, it must be built into the candidate list,
> and it must not appear in any live document.

### 13.3 The correction that mattered: the destination is the FILTER

**Measured 2026-11-01, and it invalidated the deployed design.** `ssserver` has
**no inbound forwarding**. It decrypts the stream and then connects to whichever
destination the client named, logging
`tcp tunnel <peer> -> <requested destination>`. The `local_addr`/`local_port` keys
in its config are `sslocal`'s SOCKS listen options; `ssserver` ignores them.

So `09-activation-tunnel.sh`'s claim that "the decrypted stream is handed to a
local listener" was **false**, and the path filter — and with it the allowlist
that bounds a public bootstrap key — was never in the path. The keys have been
removed from the module and the guard now rejects them (§40.6).

The filter is reached because the **client** asks for it: a tunnelled request
addresses `127.0.0.1:${ACTIVATION_FORWARD_PORT}` (default 18090). The client's
`FILTER_PORT` and the module's `FORWARD_PORT` must agree, and §40.7 fails the
build when they do not, or when the destination equals the listener's own port.

This is honest about what the allowlist is: a bound on what a **client** can
reach, enforced by the filter process. It is not a boundary against a hostile
client, which could ask for any destination the hub can dial.

### 13.4 Verified by running

`client/src-tauri/tests/activation_tunnel_end_to_end.rs` stands up a real
`ssserver` on the bootstrap port and the real engine, then drives a hand-rolled
SOCKS5 request through them to a stand-in for the hub's filter. It asserts that an
allowlisted path returns 200 **from the far side**, and that `/api/admin/*` is
refused with an empty 403 after the tunnel carried it.

**The test was shown to fail.** Pointing the engine's outbound at a dead port
fails it; removing the allowlist from the filter (`|| true`) fails it with
`a privileged path must be refused over the tunnel too, got 200`.

An earlier version of this test *could not fail*: it addressed the filter's own
port, so the request arrived whether or not the tunnel worked, and removing the
server's forward keys still passed. That is recorded here because it is the trap
`AGENTS.md` §3 names — a check that cannot fail reads exactly like one that
passed.

### 13.5 The bootstrap key

Compiled in via `option_env!("CHRYSALIS_ACTIVATION_TUNNEL_KEY")`, absent by default,
never tracked. Absent ⇒ the tunnel is unavailable and the fallback is not
attempted; the build is still complete. CI's `verify` job reports presence on
every run and warns loudly on a tag, because a release shipped without it strands
exactly the students this exists for and nothing in the artifact shows it.

The value belongs in `server/secrets.env.age`; see §11.3 for the steps, which are
still an operator action nobody has taken.

### 13.6 What is still NOT verified

**Reconciled with §12 on 2026-12-01.** This list and §12's disagreed: both claimed
to be the register of what is unproven about the same path, and this one still said
`hub:8453` had never been dialled from that network three weeks after it was. The
measurements live in §2; what remains, with nothing repeated:

- **Whether a real device activates over it end to end.** The mechanism is proven
  on loopback against a stand-in filter; no device has activated over this path.
- **Whether the deployed hub's forwarder answers a tunnelled request at all.** The
  deployed filter has never answered one from an unmodified deployment — see the
  2026-11-09 observation below, which suggests it has not answered any. This blocks
  the previous item and is an operator step, not a client one.
- **Whether the address candidate reaches a listening bootstrap listener.** It is
  proven to be *dialled* (§13.2), not to *answer*.
- **Whether "one rate-limit bucket per class" is live on the hub.** The guards and
  the code are in the tree (§11.2) and `setup.sh` deploys from `/root/server/` — so
  the deployed forwarder is only as current as its last run of the *module*, not of
  the hooks (the hook bundle was deployed on 2026-11-29; the module is a separate
  step and this document does not know its date).

> **CORRECTED 2026-11-19: the reasoning below reads a plaintext `GET` as a verdict
> on the port, and that is not what it is.** Measured from INSIDE the school
> network: plaintext to `:8443`/`:8453` gets the filter's own `503` page, **but an
> opaque Shadowsocks stream on those same ports completes** — this module's exact
> generated config reached the hub and `POST /api/activate` answered `400`
> (PocketBase's invalid-code answer), while the plan port carried
> `https://example.com` to `http=200`. The appliance classifies what it can
> **read**; a stream it cannot read passes. So the reset described below is
> evidence about **plaintext** on `:8453`, not evidence that the tunnel cannot
> form. A24 in [`../operate/CLAIMS.md`](../operate/CLAIMS.md) §5 is the
> measurement, and §8 above carries the remaining open question
> (why the *app* still fails where a hand-built config succeeds).

> **Measured from an uncensored network on 2026-11-09, and it is a NEW warning.**
> The 2026-11-06 timeout is superseded, and by something worse than a timeout.
> From an ordinary residential connection, `curl -v http://<hub>:8453/api/activate`
> **connects, uploads the whole request, then gets `Recv failure: Connection reset
> by peer`** — after the request was sent, not at connect time. A path the
> forwarder allowlists returned nothing, and `/api/health` did the same. So a
> listener is accepting on 8453 and cutting the connection after reading the
> request, which is not the `ssserver` + path-filter shape this document
> describes: that shape answers an allowlisted path and refuses a non-allowlisted
> one with an empty 403.
>
> Two readings, and nothing here can separate them:
> (a) the deployed `chrysalis-activation-tunnel` service is not running `ssserver`
> with this module's config (a different process is on the port, or the module
> has not been deployed since 2026-11-07), or (b) something upstream of the hub
> resets non-standard ports. **(a) is the one an operator can settle from the
> box**: `systemctl status chrysalis-activation-tunnel chrysalis-activation-forwarder`
> and `ss -lntp | grep 8453` name the process in a single command, and a
> `journalctl -u chrysalis-activation-forwarder` line saying
> `listening on 127.0.0.1:18090` proves the filter is up.
>
> This matters more than the previous timeout did. The tunnel is now the *only*
> path a censored device has, its key ships in every release, and if the port
> answers a reset rather than a decrypted stream then the client's fallback fails
> with exactly the same `ResetDuringHandshake` that triggered it — a loop that
> reads to a student as "nothing happens". Note also that this reset is what
> `is_reset_kind` was widened for (§13.2): a reset *after* the request was written
> used to be classified `Transport` and never reached the tunnel at all.

> **Measured from an uncensored network on 2026-11-06, and it is a warning, not a
> verdict.** `curl http://<hub>:8453/` **timed out**, while 8443 and 8445 accepted
> a connection in single-digit milliseconds on the same address within the same
> second. So the port is not open to the internet *from here*. That is consistent
> with three different causes and this register cannot tell them apart:
> (a) the module never ran on the hub, (b) `ufw` still drops the port, or
> (c) this network filters non-standard ports. **Only (a) and (b) are fixable from
> this repository, and both are the same operator step: re-run `setup.sh` from
> `/root/server/` and confirm the module logs its listener line.** Establish which
> one it is before concluding anything about the school — an earlier timeout on
> this port was misread as censorship when the cause was `ufw default deny
> incoming` with no rule behind it (§10.4), and that mistake is one repetition away
> from being made again.

---

## 14. The durable answer, which is not code

The appliance blocked the hub by **category**, stated in its own response. That is
a policy decision held by a third party, and a hostname visible on any port will
be blocked on that decision. Recategorisation is the only fix that does not
depend on the filter's behaviour, and it cannot be performed from this repository.

> **Confirmed by the operator, 2026-11-06: `networkingguides.jadedns.uk` is
> unreachable and blocked on the censored network — not intermittent, not
> ambiguous.** This is a Class A claim in
> [`../operate/CLAIMS.md`](../operate/CLAIMS.md) §5 (A21) and it is the reason the
> work above is not optional: on that network there is no direct path to the hub
> for a device that has never enrolled, so anything that depends on the hub's name
> is dead and only a transport that presents no name can carry enrolment. It also
> **rules out one repair that used to look plausible:** moving the fleet to a
> second name under the same domain family buys nothing, because the block is not
> a property of one hostname's spelling. What the operator can still change is
> *which* name is offered; see `DEPLOY.md` → "a second hub hostname".

Until it is resolved, every device on that network depends on a bootstrap channel
that exists to work around a classification nobody here controls — which is
exactly the kind of thing [`../reference/STILL-OPEN.md`](../reference/STILL-OPEN.md)
exists to keep visible rather than let a green build imply has been solved.
