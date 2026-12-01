# The maintenance tunnel

```
audience:    builder + human-operator
status:      live
authoritative-for: the free-tier tunnel used for hub calls and plan establishment on a network that
                   blocks the hub by name, and what is not yet proven about it
verified-against: client/src-tauri/src/chrysalis/activation_tunnel.rs, client/src-tauri/src/chrysalis/tier.rs,
                  client/src-tauri/src/chrysalis/hub/client.rs, client/src-tauri/src/chrysalis/probe.rs,
                  client/src-tauri/build.rs
```

```
evidence tiers used in this file
  RESOLVED      reproduced or measured from this checkout, with the test or command named
  DE-RISKED     covered by a simulation; explicitly NOT evidence about a real appliance
  PROVISIONAL   reasoned from the code; no test
  UNPROVABLE    cannot be tested from a checkout; see §8.3 for the measurement that would settle it
```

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
gh secret set CHRYSALIS_FREE_TIER_KEY --repo <owner>/<repo>
```

A tagged build **fails** without it (`.github/workflows/client.yml`); a branch
build simply has no maintenance tunnel.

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
