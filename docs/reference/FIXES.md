# Fixes

```
audience:    builder
status:      live
authoritative-for: the dated defect log — what broke, what fixed it, and the rule it produced
verified-against: docs/state.toml (version/release facts)
```

Every defect below is a dated entry, newest first, naming the release it went out
in. **Treat entries as historical** — later entries sometimes correct earlier ones.
For what is *still* broken, read [`STILL-OPEN.md`](STILL-OPEN.md); for the
commercial gaps, [`../business/17-not-built.md`](../business/17-not-built.md).

> **The server-side halves do not reach the live host until `setup.sh` re-runs.**
> `setup.sh` deploys from `/root/server/` on the VPS, not from this repo, so every
> hook and script change here is inert until that re-run. A heartbeat that lacks
> `enforcement_version` in its response is proof the hook is still stale.

> **This log is a summary index, not the transcript.** Each entry keeps what broke,
> what fixed it, and the rule it produced. The full investigation behind any entry
> is in git: `git log -S'<heading phrase>' -- docs/reference/FIXES.md` finds the
> commit that introduced it.

---

## EVERY TAGGED RELEASE SINCE 3.4.0 SHIPPED WITH NO MAINTENANCE TUNNEL, AND THE GUARD COULD NOT SEE IT (3.6.2)

**The report.** A student on a school network could not use the free route. The
field report concluded that the 3.6.1 and 3.6.2 Windows binaries were built
without the free-tier key, and that the CI guard passed anyway. Enrolment over
`:8453` still worked (its key was set), which is why nothing surfaced: the free
route — heartbeat after enrolment, the session probe, the plan's `server=`
substitution — was dead and nothing on screen or in a log said so.

> **⚠️ A SECOND, DISTINCT DEFECT SURFACED WHILE CUTTING 3.6.3 (2026-12-02) —
> macOS INTEL BINARIES CARRY NEITHER KEY, and it is NOT the env gap above.**
> Putting `CHRYSALIS_FREE_TIER_KEY` in the `Build` step fixed arm/linux/windows
> (their binaries now contain the value, verified by the new artifact check AND by
> downloading them), but **`Build (macos-intel)` still fails** — three tagged
> retries in a row (runs `46873916043`, `46881902924`, `46892791073`), the last
> after `cargo clean -p chrysalis` forced a from-scratch recompile with the env in
> the step. Measured on the **published** `v3.6.2` Mach-Os, which is the cleanest
> evidence: `chrysalis-darwin-arm64` **contains the activation key**;
> `chrysalis-darwin-amd64` contains **neither** the activation key **nor** the
> free-tier key. Both were built with the activation key in the `Build` step, so
> this is not "the env gap" — on native `x86_64-apple-darwin` (confirmed
> `host: x86_64-apple-darwin`, rustc 1.98.1, not Rosetta) `build.rs`'s
> `cargo:rustc-env` values **do not reach the binary at all**. That means **every
> macOS Intel build ever shipped had no activation tunnel either** — a pre-existing
> defect the report did not name, which the new free-tier check is the first thing
> to catch (it fails on exactly this).
>
> **Status: ROOT CAUSE FOUND AND FIXED, fix pending verification on a tagged
> x86_64-darwin run.** The `DIAGNOSTIC` step in `client.yml` answered it on the
> fourth tagged try (run `46903407574`): **`build.rs` emitted both keys correctly**
> — its saved `output` declared `CHRYSALIS_ACTIVATION_TUNNEL_KEY_PRESENT=1` and
> `CHRYSALIS_FREE_TIER_KEY_PRESENT=1` with the values inline — **but the linked
> `target/x86_64-apple-darwin/release/chrysalis` contained neither value**
> (`free-tier-matches=0`, `activation-matches=0`). So it is **not** the env, **not**
> the cache, and **not** `tauri build`: **rustc/thin-LTO drops the `option_env!`
> string on x86_64 Mach-O.** The value's only uses were `.filter(|k| !k.is_empty())`
> and a `to_owned()` on a path LTO can elide, while the `_PRESENT` constants
> (`env!`, rendered by `build_stamp`) stayed — so the build self-reported "available"
> with the bytes gone. This is why every Intel build lacked *both* tunnels.
>
> **The fix (`activation_tunnel.rs`).** A `#[used] static COMPILED_IN_KEYS: [&str; 2]`
> holding both `option_env!` values pins the data past the optimizer (verified
> locally: the symbol `…activation_tunnel16COMPILED_IN_KEYS` is present in the
> release binary, `nm` data section), **and** `build_stamp()` now reads
> `.len()` of each into its log line — a genuine runtime use, so a second, independent
> reason the string survives, and a length of `0` in the startup line names the
> defect outright should it ever recur. Values are still never rendered (length
> only).
>
> **VERIFIED IN A SHIPPED ARTIFACT (2026-12-02).** Tag run `46915909146` passed
> `Build (macos-intel)` — its `DIAGNOSTIC` line read `free-tier-matches=1
> activation-matches=1 'NOT COMPILED IN'=0` — and the **published**
> `chrysalis-darwin-amd64` downloaded from the v3.6.3 GitHub Release contains
> **both** key values (v3.6.2's Intel binary contained neither). The fix is real
> on the target, not just locally. The temporary diagnostic step was then removed
> from `client.yml`; the artifact check stays, and is now also the only guard
> against a future arch-specific codegen regression that strips a compiled-in
> secret.

**Scope, measured from the tag objects (2026-12-02).** The free-tier key entered
`build.rs` in `771ea51`, first shipped in the `v3.4.0` tag. For **every** tag from
`v3.4.0` through `v3.6.2` — ten releases — the workflow's `Build` step contains
**zero** occurrences of `CHRYSALIS_FREE_TIER_KEY`, while `verify` contains one.
(`git show <tag>:.github/workflows/client.yml`, sliced to the Build step; the local
tag list and `git ls-remote --tags origin` agree on all ten.) So the defect is not
"since 3.6.1"; it is every release that ever had the feature. Earlier tags are
unaffected only because the feature did not exist in them.

**A related gap in the same step, recorded but not this entry's fix.** The key
under which a build input is *read* changed mid-range, and that is the part of
this that is easy to state wrongly. At `v3.4.0`–`v3.4.4` the Build step named
`LOCUS_ACTIVATION_TUNNEL_KEY` and `LOCUS_ACTIVATION_TUNNEL_ADDR` — the spellings
`build.rs` of that era actually read (`env::var("LOCUS_ACTIVATION_TUNNEL_KEY")`),
so the **activation tunnel worked** on those four releases. What was missing from
`v3.4.0` onward was `LOCUS_FREE_TIER_KEY`: `build.rs` read it, the Build step never
set it, and the free route was therefore dead from the first tag that had the
feature. (An earlier draft of this entry said v3.4.0–v3.4.4 "had neither tunnel";
that was measured with the post-rename `CHRYSALIS_*` spelling and was wrong — the
pre-rename `LOCUS_*` activation key is present in all four.) From `v3.5.0` the
file was renamed and the free-tier key's spelling became
`CHRYSALIS_FREE_TIER_KEY`; it was still absent from the Build step. So enrolment
over `:8453` worked at every tag (its key was set under whichever spelling that
release read) while the free route was silently dead — and that contrast is what
kept the defect invisible. Both are consequences of a build step whose `env:` is
not tied to what `build.rs` consumes; §74 now ties them together, by reading each
name from `build.rs`'s own `rerun-if-env-changed` list.

**The correction that matters most, and it is about evidence.** The report's
*conclusion* — unkeyed builds cannot form the maintenance tunnel — is correct:
`maintenance_tunnel_available()` is `option_env!("CHRYSALIS_FREE_TIER_KEY")`, which
`rustc` resolves at compile time, so the capability genuinely is absent without
it (verified on a minimal `option_env!` binary: `false` unkeyed, `true` keyed).
But the report's *detection method* — scanning the artifact for `NOT COMPILED IN`
— **does not discriminate** (explained under "The function is fine" below). So the
artifact evidence in the report was not the proof it was presented as. The defect
is real; that evidence did not establish it. (This entry originally repeated the
same false claim; corrected in the same session it was written.)

**What actually broke.** `client/src-tauri/build.rs` has read
`CHRYSALIS_FREE_TIER_KEY` correctly since 2026-11-19 and stamps both the value and
its `_PRESENT` companion. The defect was upstream of it: the workflow's **Build**
step — the only step whose `env:` reaches the compiler — named
`CHRYSALIS_ACTIVATION_TUNNEL_KEY` and `CHRYSALIS_ACTIVATION_TUNNEL_ADDR` and not
`CHRYSALIS_FREE_TIER_KEY`. The **verify** job *did* set it, in its own `env:`
block, and its guard answered "present" and passed.

**The rule.** *A guard watching a value that is not the value being consumed cannot
fail.* `verify` and `build` are separate jobs; a check in one proves the secret
exists, never that it reached the compiler. Two independent outputs now assert the
artifact instead:

- **CI**, post-build: `Verify the compiled artifact carries the free-tier key`
  greps the produced binary for **the secret value itself**, which `build.rs`
  compiles in via `rustc-env`. That is the only sound signal: the secret bytes are
  present in a keyed artifact and absent in an unkeyed one (measured both ways,
  including the typo case where the two steps reference different values). The
  value is never echoed — only the verdict is printed, via `grep -q -F`.
  Three details were got wrong on the first attempt and are worth keeping:
  it reads the **triple-qualified** path (`target/<triple>/<profile>/chrysalis…`),
  not `find target`, because `Swatinem/rust-cache` restores `target/` and a stale
  binary from another profile would fail a tag over an artifact this build did not
  produce; it keys `.exe` off the **triple**, not `matrix.os`, whose value is
  `windows-2022` and would never match a `windows-latest` comparison (that version
  would have failed every Windows tag); and it searches the profile the build
  actually used **first**, so a stale `release/` cannot answer for a branch build
  that wrote `fast-release/`. All eight cases (tag/branch × linux/windows ×
  present/wrong/absent) were exercised against staged layouts.
- **`check-consistency.sh` §74**: every env var `build.rs` declares via
  `cargo:rerun-if-env-changed` must appear in the Build step's `env:` block. The
  list is derived from `build.rs`, not maintained by hand. Shown failing against
  the pre-fix workflow before being kept.

**The function is fine; what cannot work is reading it from the artifact.**
**The function is fine; what cannot work is reading it from the artifact.**
`build_stamp()` does its job at the startup log — it reports what this run sees,
and its `INCONSISTENT BUILD` arm catches a stale cache that a plain
available/absent check could not. But because it is a runtime `if`, grepping a
shipped binary for its strings tells you nothing about that binary's capability.
That is the trap the report fell into and that a future reader might repeat.

**A third defect this exposed, left open — and it is user-visible.** Owned as
**`LE-209`** in `docs/operate/LOOSE-ENDS.md`; the full reproduction is there.
`ChrysalisStatus.bootstrapping` is `prefer_maintenance() && maintenance_tunnel_available()`.
`prefer_maintenance()` is set by `note_transport_failure(true)`, reached from
`note_failure_and_decide_retry` on **any** `reqwest::Error` with no HTTP status — a
timeout, a DNS failure, a reset, not only a filtered network — and it is never
cleared outside tests. Because `phaseFromStatus` checks `bootstrapping` before the
connected/ready split, and `pages/connection.tsx` derives its label, status text
and accent from `phase === 'connected'`, the screen reads **"Not connected"** with
a grey dot for the rest of the session even after the plan tunnel comes up. Not
fixed here: it needs a decision about when the preference should expire — the
flag's process-lifetime is deliberate for the *routing* rule, which is a different
question from what the screen should *draw*. Pinned by
`a stuck bootstrap flag hides a ready plan tunnel from the phase` in
`phase.test.ts`, so it cannot change unnoticed. Callers that want "is the tunnel
carrying packets" must read `status.ready`, not the phase.

**Also corrected.** `MAINTENANCE-TUNNEL.md` §6 named the Actions secret
`CHRYSALIS_FREE_TIER_KEY` (it is `LOCUS_FREE_TIER_KEY`) and asserted "a tagged
build fails without it" — true of the secret check, false of the artifact, and the
second half is what the report was written about. The `bootstrapping` field's
description in both `cmd/chrysalis.rs` and `phase.ts` claimed a *warm engine*;
the code is preference-and-capability, deliberately, and the docs now say so.

**Not verified.** The rebuilt Windows binaries were not produced here (no signing
key, no host). The fix is structural — the key is now in the step the compiler
reads, and the CI grep is observed to fail on an unkeyed artifact and pass on a
keyed one — but the next tagged binary should be re-checked by grepping it for the
secret value, not for a literal.

---

## THE FREE TUNNEL WAS REPORTED AS FAILED WHEN IT WAS NEVER TRIED (2026-12-01)

**The report.** A device on a filtered network said the direct route was reset
during the TLS handshake *and* that "the free tunnel failed too" — on a network
where the free tunnel had carried traffic from the same machine.

**What was found.** `hub_client_for_retry` could not express "no route". When
`maintenance_proxy_or_start` returned `None` — no free-tier key in the build, an
engine that failed to start, or a momentary `try_lock` contention — the function
fell back to `client_with_proxy(hub, timeout, None)`, which is a **direct**
client, and every caller sent its retry direct and reported the result as the
tunnel's failure. The probe's sentence was *"the free tunnel failed too … your
network is blocking both"*, which named a route that had never been formed. The
probe also tested `activation_tunnel_available()` (the `:8453` key) rather than
`maintenance_tunnel_available()` (the `:8443` key), so a build carrying one and
not the other produced a sentence that was simply false about the build.

**Why the flag was not the cause.** The brief that opened this investigation
proposed that `prefer_maintenance` makes `tier.rs::dial_server` swap the plan
tunnel's hostname for the hub's address, and that this breaks a network filtering
by TLS SNI. Measured, it cannot: the plan outbound is `ss`, whose stream presents
no name, so a name-dialled stream and an address-dialled one are byte-identical on
the wire whenever DNS resolves — the only thing the substitution removes is the
lookup. The measurement is in the entry below and in
[`MAINTENANCE-TUNNEL.md`](MAINTENANCE-TUNNEL.md) §5. The substitution was left
alone: it is the one remedy a DNS-filtered network has.

**The fix.** `hub_client_for_retry` returns `Result<HubClient, NoRoute>`, where
`Err` means no route was formed and nothing was sent, and `NoRoute`
(`NoKey | Draining | StartFailed | ProxyUnusable`) owns the user-facing sentence as
a method — so a path that formed no route cannot emit "it failed". All four
call sites (activation, heartbeat, update download, probe) branch on it; the probe's
separate key pre-check disappeared into the `NoRoute::NoKey` arm. The free tunnel's
generated document also gained the hub's **name** as a second candidate — address
first, name second. The mechanism is DNS address diversity, not a name on the wire:
a Shadowsocks stream presents none, so the name helps only when it resolves to an
address different from the compiled constant. Pinned by
`the_maintenance_tunnel_carries_the_hub_name_after_the_address` (observed failing
against the one-candidate document) and
`the_two_candidate_maintenance_document_is_accepted_by_the_engine`. The retry path
also gained the drain gate it previously bypassed: `route_decision` answers
`NoRoute::Draining` instead of handing a request to a listener a handover is about
to stop.

**The rule.** "No route could be formed" is not "the route failed". A log line and
a user-facing sentence must distinguish an attempt that was made from one that was
not, or the operator chases the network for a defect in the client.

**Then, on the same day, an audit of the whole path.** The defects above were the
ones a report pointed at; the 2026-12-01 audit
([`../../DEFECTS.md`](../../DEFECTS.md)) then read the module by class and found
**seventeen more in the same story**, none visible from a green test run. All are
fixed with guards observed failing and are told together in
[`MAINTENANCE-TUNNEL.md`](MAINTENANCE-TUNNEL.md) §9.4–§9.7 and
[`TUNNEL-SUPERVISOR.md`](TUNNEL-SUPERVISOR.md) §4b. The three rules they produced,
which generalise past this module:

- **A contended lock is not evidence about the state behind it.** Four reads
  answered from `try_lock` contention what should only have been answered from
  the state — one refused a request for a session whose counter was zero, and two
  made a drain invisible by reading the flag separately from the slot.
- **A local socket refusing is not a network refusing.** The maintenance client's
  only TCP dial is its own loopback, so a refusal there proves the engine exited.
  reqwest hid that `ConnectionRefused` under its SOCKS wrapper, so it classified
  as a network failure; the decision is now taken at the engine's own port.
- **A file carrying a key needs an owner from the moment it is written.** The
  generated engine config was left in the user's profile on every connect, and
  the fix for the success path left the three early returns unowned.

**Measured, with the vendored engine — loopback only.** Three plan documents
differing only in the `server` field — the hub's name, the same IP, and a name that
does not resolve — carried to a **local** SS2022 listener: name `200`, address
`200`, unresolvable name `502`. Two maintenance documents differing only in
candidate list: the address-only document returned `502` when the address was
refused, the address-then-name document returned `200` on the second candidate.
This says the engine treats the forms identically when the name resolves; it is
**not** evidence about a filtering appliance, because none was present. The
in-process shape harness added this round (`hub/client.rs::hostile`) covers the
transport failures a network produces; it is likewise a simulation.

## THE FOURTH TIME: deploy.sh COULD NOT TELL THAT A HOOK WAS AHEAD OF ITS SCHEMA (2026-11-28)

**What was found.** The three-column drift recorded below already had an entry —
"THE THIRD REPORT OF THE SAME DEFECT" (2026-11-27) — which ended by saying the
durable fix was **not** "add the column", because that "is right for this host and
returns the moment the next hub drifts". That reasoning was correct and had not
been acted on. On 2026-11-28 the live `codes` collection still lacked
`last_seen_at`, `first_seen_at`, `first_seen_fingerprint` and `suspended_reason`,
so:

- every heartbeat's liveness write was silently discarded, so the console's
  liveness column read `unknown` for every code, in production, always;
- `suspended_reason` was dropped, so a kicked student saw the generic sentence
  instead of the operator's words;
- an eviction could never fire, because `observed_state` was permanently `unknown`.

**Why it kept happening.** `deploy.sh` ships hooks and has never shipped schema. A
hook can therefore land ahead of its columns, and PocketBase **accepts and then
discards** a write to an undefined field, so nothing fails. The hub had been
"updated piecemeal for months", exactly as the third report put it.

**The structural fix — this is the part that stops the recurrence.** `deploy.sh`
now runs a **schema preflight** before uploading any hook, and **refuses to
deploy** if a hook writes a field the live collection does not declare. It runs in
`--check` too, so a dry run tells the truth. `ALLOW_SCHEMA_DRIFT=1` overrides it
for a known reason, deliberately loudly.

The checker is `server/scripts/check-hook-schema-drift.py`: it reads the hooks on
the host, extracts every field they write (`.set("x"` and `setIfPresent(r, "x"`,
stripping comment lines so a guard cannot read its own prose), and diffs that
against the live `codes` schema over the admin API. Observed failing before it was
kept: run against the live hub before the migration it named all four missing
columns; after it, `OK — every field the hooks write exists in the live schema
(58 names checked)`.

`server/scripts/seed-override-schema.py` is the matching **additive** migration —
it adds columns and writes no records, precisely because `seed-pb.py` would also
reset `update_config` (see the note in `add-signature-columns.py`, which exists
for the same reason). Applied to the live hub on 2026-11-28: all four columns
added, `codes` row count unchanged at 11, and a live heartbeat then wrote
`last_seen_at` for the first time.

**Rule kept.** A deploy that can make a schema claim must verify the schema, or
the claim is unverified. Silence is the failure mode here, not an error: nothing
throws, nothing logs, the write simply does not happen.

## RELEASING A CODE THAT WAS STILL IN USE LEFT THE HUB AND THE CLIENT DISAGREEING FOREVER (2026-11-28)

**What broke.** `codes.unbind` cleared `activated_at` with no liveness check, and
`heartbeat.pb.js` never read `activated_at`. So an operator who released a code a
device was still using produced two records that disagreed **indefinitely**: the
console showed the code free, the live client's next beat returned `200`, and it
kept serving a code that could be sold to someone else. Nothing evicted it and
nothing said so. The console offered no way to see that it had happened.

**The second half, found while fixing the first.** The live hub's `codes`
collection has 15 columns and **four of the ones the hooks write are absent from
it**: `last_seen_at`, `suspended_reason`, `first_seen_at`,
`first_seen_fingerprint`. PocketBase silently discards a write to an undefined
field, so the heartbeat has been stamping liveness into nothing since it was
added, and the console's liveness column renders `unknown` for every code in
production. The deployed `heartbeat.pb.js` contains no reference to
`last_seen_at` at all — so it is both absent from the schema and not written by
the deployed hook.

**What fixed it.** `codes.release` (with `codes.unbind` kept as an alias) now
records an override row, pins the derived status with `force_state`, and — when
the observation is `live` or `stale` — sets `evict_requested_at`. The heartbeat
refuses on that predicate before the suspension check. The console gained a
ReleaseDrawer whose confirmation is computed from `dry_run`, a conflict marker
for observed-vs-main disagreement, and `codes.reactivate` to undo.

**The rule it produced, and it is the expensive part.** An eviction must NOT be
expressed as `codes.suspended = true`. That column is read by
`activation.pb.js` (:351, :381), so a suspension-shaped eviction **refuses the
next holder** and breaks the resale that releasing exists for. The eviction
response still carries `suspended: true` **in the body**, because deployed
clients decide reversibility with a substring test and a new status word sends
them down the credential-deleting branch — but the stored predicate is
`evict_requested_at` alone. Both halves are load-bearing and neither should be
"tidied". Guarded by §66 (`override-consistency.js`), which was observed failing
against both the `suspended`-write and the wrong-ordering variants before it was
kept. See `docs/reference/OVERRIDES.md`.

**Still inert on the live host** until `seed-pb.py` runs there: it adds the four
new columns, the four missing ones, and `code_overrides`. Deploying the hooks
without the schema is exactly the `unbound_at` failure this log already records.
**And the first implementation of this feature was wrong in four ways**, recorded
because the mistakes are the reusable part:

1. It made the override a FIFTH status value. `status` is a four-value partition
   (`console-card-consistency.js` asserts the buckets sum to the total), so
   `?status=available` stopped listing released stock, released codes vanished
   from every facet count, and `dashboard` disagreed with the list. The override
   is now orthogonal — a separate field rendered beside the badge.
2. Two guards written for (1) were **blind**: one matched the column name
   `force_state` against code that uses the local `forceState`; the other checked
   a literal init map that a dynamic ternary grows at runtime. Both were shown to
   pass against the real bug, which is the one thing a guard may not do.
3. A re-sold code **evicted its new holder**. Activation's first-redemption arm
   never cleared `evict_requested_at`, so the buyer activated and was refused at
   their next heartbeat — worse than the bug being fixed.
4. `codes.delete` told the operator to "Release it first" and then stopped
   protecting the row, so the guidance led to destroying the record that a code
   was ever sold. It now refuses on "was ever issued".
5. **The eviction permanently locked the student out.** The refusal message said
   "This code was released by your provider — …", which does not contain
   "suspended". The deployed client takes its refusal reason from the JSON
   `message` field and `is_suspension` is a substring test, so it took the
   branch that `stop()`s the tunnel and calls `record_refusal()` — **deleting the
   credential**. The JSON `suspended: true` flag I was relying on is invisible to
   `classify_response`. Verified by running the real predicate, not by reading the
   comment that claimed it worked. The message now leads with the frozen
   `Account suspended —` prefix. Guard 9 asserts it, and also asserts the client
   still classifies by `message`.
6. A double release returned `"That code has not been used yet"` — false, for a
   code that had been sold, and it read like a bug to a second operator. Now a
   truthful no-op. Releases also carry a `claim_token` so a decision made about a
   stale row is refused (409) rather than applied.

---

## A FRESH DEPLOY ON A WIPED HOST SILENTLY DESTROYED EVERY LIVE ACTIVATION CODE (2026-11-27)

**What broke.** The hub was rebuilt onto a blank VPS and `setup.sh` ran `seed-pb.py`
against a **new, empty** database. `seed-pb.py` reconciles collections and seeds
tier configs — it cannot know that "empty" means "the old data has not been
restored yet" — so the hub came up healthy, with 29/29 passing checks, and with
zero customer rows. The operator's codes, `code_events` history and device
bindings were gone. The deploy looked finished because **every check a fresh
deploy runs is a check that a fresh deploy *should* pass**.

**The recovery, and why it worked.** Backups are the thing that saved this, and
they are on B2, not the box: `b2 ls --long b2://<bucket>/backups/` held 131 hourly
snapshots, and the largest timestamped before the wipe
(`data-20261127-070346.db.gz`) is the last true state. Three traps sat in the
recovery path:

1. **Backup size is the tell.** Snapshots were ~26 KB until the wipe and 8–15 KB
   after. A restore script that picks "the latest backup" rather than "the last
   one before the incident" restores the empty state and reports success.
2. **The restored DB's collections are named `<other-ts>_created_*.js`, not the
   ones `pb_migrations/` now holds.** PocketBase compares migration *filenames*,
   so the five collection migrations from the new deploy looked unapplied against
   the restored DB and it **refused to start** with
   `UNIQUE constraint failed: _collections.name`. The DB's `_migrations` rows are
   authoritative; renaming the local migration files to match the DB (or removing
   the local copies) is what lets it boot.
3. **Reads that return `0` are not proof of empty.** Two separate causes were
   mistaken for data loss before either was found: the cached PB JWT predated the
   restore, so `totalItems: 0` was an *anonymous* read against a collection whose
   public rule is empty; and the restored DB's superuser was
   `admin@<canonical domain>` while the secrets bundle supplies a password for
   `admin@<deploy domain>` — the admin login failed and nothing said so. Verify
   with `sqlite3` against the file *and* re-authenticate before believing a count.

**The rule this produces.** A hub restoring onto a blank host is a **restore**
operation, not a **setup** operation, and `server/restore.sh` is the entry point
that knows the difference. Running `setup.sh` first and restoring afterwards
means a window in which live codes are presented as absent — and `seed-pb.py`
will have already rewritten `tier_configs` and `update_config`. On any host that
has ever served customers, **restore before you seed**, and pick the backup by
"last snapshot before the incident", never by "latest".

**Verified 2026-11-27:** the restored hub serves 11 codes, 228 `code_events` and
3 tier configs; tier passwords in `tier_configs` match the running
`ssserver` configs byte for byte, so existing codes still activate (an unbound
code → `200`, a bound one → `409 already_in_use`, which is the correct answer);
`smoke-test.sh` 29/29; release `3.5.2` fetched, verified and published.
**Not verified:** that any device *installs* an update (A5).

---

## UPDATING ACROSS THE IDENTITY MOVE INSTALLED A SECOND APPLICATION AND STRANDED THE ACTIVATION CODE (3.5.1, withdrawn from the hub)

**What broke.** A device on `Locus` that took `3.5.1` ended up with **both**
applications installed and its activation code in neither one it could use. A code
is what a student paid for and cannot re-derive, so the damage is not
"re-activate" — it is a support conversation and, for some, a lost purchase. The
release was pulled from the hub rather than left to repeat, so **no client is
currently offered an update at all**.

**Why no client-side change could have prevented it, stated precisely,** because
the intuitive fix — "handle it in the updater" — is wrong for two independent
reasons:

1. **The erasing instructions are not ours.** Setup and uninstall are generated by
   `tauri-bundler` from the vendored CLI. The uninstaller `RmDir /r`s
   `%APPDATA%\<identifier>` when its "delete app data" checkbox is left checked,
   and the checkbox is created checked. The client cannot change a script it is
   not compiled from, and on Windows the plugin calls `process::exit(0)`
   immediately after `ShellExecuteW`, so no line of ours after the hand-off runs.
2. **A released client's code cannot be changed** — the update path is the path
   that has to work *before* an update can fix anything.

**What the ground truth actually says**, taken by extracting the NSIS template the
vendored CLI embeds (2.11.4) rather than from its documentation:

- The uninstaller's data deletion is guarded by `$UpdateMode <> 1` **and** the
  checkbox state; `/P` also sets `$PassiveMode`, which skips the page, leaving the
  state **unset**, which the `= 1` guard does not match. **A self-update's own
  uninstaller preserves data structurally** — so the erasure in this defect came
  from the *other* path: a different product's installer, or a user-run uninstall
  of the old app.
- `%PROGRAMFILES%\<productName>` and the uninstall key are both keyed on
  `productName`, and `productName` moved. That is why a second application appeared
  instead of an upgrade: the identity move changed the *install location*, which
  nobody had recorded as a fleet contract. It is now
  [`NAME-MIGRATION.md`](NAME-MIGRATION.md) §3.2's subject.

**What was built.** The fix is split across two languages because it has to be, and
each half is useless alone — see
[`client/docs/UPDATE-INSTALL-MIGRATION.md`](../../client/docs/UPDATE-INSTALL-MIGRATION.md).

- **Client** (`chrysalis/update/predecessor.rs`): detects a previous identity,
  writes a stage before the hand-over, and **refuses to hand over while it is
  running** — the installer's own `CheckIfAppIsRunning` is keyed on the *new*
  executable name, so a live predecessor is invisible to it.
- **Installer** (`packages/windows/migrate-predecessor.nsh`): at
  `NSIS_HOOK_PREINSTALL`, moves the predecessor's data root **aside (never
  deletes)**, removes the old application, and runs only **forward** (the
  installer's own version newer than the predecessor's).
- **Data adoption** (`utils/dirs.rs`): the old `if current.exists() { return
  Ok(None) }` meant an update that started the new build once created an empty
  root, after which **every** launch declared "already adopted" and never looked
  again. A populated legacy root is now moved aside and reported
  (`DataRootAdoption::AdoptedAside`).
- **The repair that reaches devices already broken, and the cause nobody had
  named** (`utils/dirs.rs`, `config/verge.rs`, 2026-11-30): two halves, and either
  alone leaves the student on the activation screen. First, the scan now finds a
  root under the names each side had already written —
  `<legacy>.migrated-from-…` from the installer and `<APP_ID>.adopted-from-…` from
  the client — because the two suffixes disagreed and *neither* read the other's.
  Second, **the identity move renamed every persisted `locus_*` field to
  `chrysalis_*` with no alias**, so an adopted `verge.yaml` yielded a code and a
  fingerprint and **no tier**; `store::is_usable` refuses that, and the app asked
  the student to activate again with their code sitting in the file. Both are
  covered by `serde(alias)` on `IVerge` and by a scan that prefers the root
  holding the code, displacing (never merging, never deleting) a root that holds
  none. Reaching an already-broken device is why this half is client-side: it runs
  on every launch and does not depend on an installer having succeeded.

**Verified / structural / unverified — the three are different:**

- **Verified** in this checkout: 750 lib tests and the four Rust gates
  (`test`, `clippy -D warnings --all-targets --features clippy`, `fmt --check`,
  `check-rust-deps.sh`); `check-consistency.sh` §56, demonstrated red in three
  modes (a row removed from one side, a single wrong value with the count intact,
  and an empty table producing no rows) before being shown green; the
  `AdoptedAside` path demonstrated failing against the restored early-return.
- **Structural:** the NSIS macro's placement and the commands available to it, from
  the bundler's own template. No `makensis` ran — it exists only on the Windows
  runner — and no Windows setup was executed (`CLAIMS.md` A6 already records that
  this workflow builds and signs installers it never runs).
- **UNVERIFIED at the time of writing, and NOT unverifiable in principle:** which
  path erased the codes on the affected devices. No VM was available, so there was
  no reproduction. The design is safe against **both** candidate paths (archive
  rather than delete, migrate before install, refuse while running) *because* the
  cause was unknown — do not read this entry as having named it.
  - **It is closed by a supervised run, not by an argument.** This fleet is beta
    testers, and each device is being cross-graded with the operator present; the
    checklist is [`UPDATE-INSTALL-MIGRATION.md`](../../client/docs/UPDATE-INSTALL-MIGRATION.md)
    §4.3. **What closes this bullet:** one run where the tester's code is present
    after the upgrade, with the before/after state recorded as a dated world claim
    in `CLAIMS.md` §5. A run that loses a code re-opens it as a live defect with an
    observed witness — which is exactly the evidence this entry could not get.

**The rule.** An identity change moves the install location, and **an install
location is a fleet contract** — the same way an artifact filename and a wire field
are. Any future rename updates the predecessor table on both sides (client and
installer) in the same change; §56 fails the tree if it does not.

---

## THE ICON COMMIT SHIPPED WITH TWO OF THE FOUR RUST GATES RED, AND THE DOC SAID THE OPPOSITE OF THE CODE (2026-11-23, unreleased)

A documentation-and-gates pass over the three commits before it: the Locus →
Chrysalis rename (`e887583`), the free-tier counter fix (`3729673`), the update
stall record (`1621578`) and the icon migration (`708313e`). What it found is
recorded here because none of it was visible from a green test run.

**`core/tray/mod.rs` broke `cargo clippy -D warnings` and `cargo fmt --check`.**
The icon commit rewrote the tray into a state × platform ladder and added
`tray_png()` plus a `return` per `#[cfg]` block. `cargo test` passed (778) and the
consistency gate passed, so the tree looked finished; two of the three gates the
repo's own `AGENTS.md` names as load-bearing were red:

- `clippy::missing_const_for_fn` on `tray_png` — every arm is an `include_bytes!`,
  which is already const. Made `const fn`.
- `clippy::needless_return` on the Linux block's `return`, which is *not* needless:
  the four `#[cfg]` blocks are a chain and only one of them is the tail expression
  per target, so on a Linux build the lint fires at a `return` that macOS and
  Windows need. Keeping the four blocks identical is what makes the function
  correct on every target, so this is an `#[allow]` with that reason written beside
  it rather than a deletion that would only be right where we compile.
- one `rustfmt` re-wrap, which is the gate that catches "wrote it quickly".

This is the third gate in `AGENTS.md`'s list earning its keep: a commit whose own
message reported "183 frontend tests, 769 Rust tests ... green" did not run
`cargo clippy` or `cargo fmt`.

**`COLOURS.md` §8 described the macOS template ink as white when the code draws it
black.** The paragraph read *"drawn in pure white, `#FFFFFF` ... white is the
format's convention"* — while `generate-icons.mjs` declares
`templateInk: '#000000'`, and says in the adjacent comment that black is chosen to
match upstream's own assets. Two further errors sat in the same clause: the files
are `.png`, not `.ico`. Everything else in the paragraph (a template discards its
RGB; the value must live in exactly one place) was correct, which is what made it
convincing.

It survived because **§49 checks where a colour literal lives, never whether a
sentence about it is true**, and `generate-icons.mjs --check` compares bytes and
cannot read prose. So the whole gate was green over a document that inverted its
subject — the `04-tc.sh` header case this file already records, one level out.

**The icon README was outside every documentation walk.** The icon migration
created `client/src-tauri/icons/README.md`, a live authoritative document (which
file is generated, from what, the tray matrix, the `Assets.car` removal). §28's
scope was `docs/**`, `client/docs/**`, top-level `client/*.md` and root `*.md` —
nested `src-tauri` documents were in none of them, so the new doc could be
orphaned or left contradicting the generator with nothing failing. Same shape as
audit F-02 at the root, one level in.

**Guards, each observed failing first.**

- §54 now compares the ink value **stated in `COLOURS.md` §8** against the
  generator's `templateInk`, normalised hex. Seen failing in all three directions:
  restoring the wrong sentence (`#FFFFFF`), changing `templateInk` alone, and
  removing the hex so the paragraph names no value at all.
- §28's index scope now walks `client/src-tauri/**/*.md`. Seen failing by deleting
  the `icons/README.md` row from `docs/README.md`: *"live document not reachable
  from docs/README.md"*. Adding the row without widening the scope would have made
  the index claim unverified, which is the defect F-02 named.
- `docs/STATE.md`'s ownership map gained a row for marks and one for colour. The
  colour topic was not listed at all, which is how a second-hand description of a
  colour ended up with no owner to disagree with it.

**Gates after this change:** `cargo test` 778 passed, `cargo clippy
--all-targets --features clippy -- -D warnings` clean, `cargo fmt --check` clean,
`scripts/check-rust-deps.sh` 0 dead, `check-consistency.sh` green to the last
section, 183 frontend tests, `tsc --noEmit` clean, `generate-icons.mjs --check` on
the whole generated set. (No section count and no test count is stated on purpose —
both are recomputable, and a number in a sentence drifts; see `docs/STATE.md`.)

**Not verified, and not claimed.** That a Mac draws the new tray ink (the ladder
step is a template the OS tints; only a Mac shows the result), and that a Windows
device's taskbar bitmap changes on update — both remain in
[`STILL-OPEN.md`](STILL-OPEN.md), unchanged by this pass.

---

## AN UPDATE THAT REPLACED NOTHING LOOKED EXACTLY LIKE ONE THAT WORKED, AND THE ICONS SAID SO (2026-11-23, unreleased)

**Reported:** "updates don't successfully manage to change the taskbar icon, the icon
on the window itself, and the system tray icon."

**The icon was the symptom; nothing compared the binary.** Three separate things
produced that sentence, and only one of them was about icons at all:

1. **Nothing in the product had ever compared the executable before an install with
   the executable after one.** On Windows the plugin `ShellExecuteW`s the NSIS
   setup `perMachine` and then calls `std::process::exit(0)`
   (`tauri-plugin-updater` 2.11.0, `updater.rs:876`) **regardless of whether the
   setup succeeded**. A declined elevation, a locked image, or a `/UPDATE` that
   decided not to overwrite leaves the old binary with the old icon, exits the
   process exactly as cleanly as a real install, and the next launch reports "up to
   date" — because the version string it compares against is the one the *hub*
   advertises, not the one on disk. One silent failed install strands a device
   permanently: the offer is spent, so the prompt never returns.
2. **macOS and Linux installed and then did not relaunch.** `install()` returns
   there, `chrysalis_install_update` cleared the offer and returned, and the prompt
   closed — over a process still running the previous binary. The file on disk was
   new; the thing drawing the window was not.
3. **The marks themselves were another program's.** Every raster in
   `src-tauri/icons/` and the favicon were the Clash Verge Rev cat, in every release
   up to 3.4.4, through a re-identification that changed the product name, the app
   id and the wordmark. So even a *correct* update never changed the logo.

**What changed, and the order it runs in.** `chrysalis::update::relabel` records
`<version>|<sha256 of the running executable>` immediately before the hand-off —
next to the `Launched` stage, for the same reason that stage exists: it is the last
moment the process is guaranteed alive — and compares it on the **next** launch,
which is the first moment the answer exists. `Replaced` is silent; `NotReplaced`
renders on the Account page with a sentence that names the version still running,
the version expected, and why the icon did not change either. The attempt cannot
report its own outcome, so it writes its record before the branch instead of after
it — the rule the entry below already established.

On macOS and Linux the command now relaunches through `feat::restart_app` once the
installer returns, so the new binary is what the student is looking at.

**The icons are now generated from the FlClash glyph.** `client/scripts/generate-icons.mjs`
renders every size from `src/assets/image/glyph.svg` at its own resolution — not
downscaled from one master, which erodes the margin and softens the glyph into a
smudge at 16 px — on the palette's `background`, read out of `_theme.tsx`. The
glyph's own gradients are the artwork and are not recoloured. The tray is FlClash's
four `status_*` assets, copied verbatim, replacing the status discs that had been
recoloured into the palette. `pnpm icons:check` compares bytes, so a hand-edited
icon and a source change that nobody re-rendered are both failures, and §54 of
`check-consistency.sh` now runs that comparison — it previously checked only that
the named files existed, which is how the landing favicon stayed the green cat.
`icon.icns` needs macOS tooling and is produced — already regenerated from the
glyph — by `.github/workflows/generate-macos-icons.yml`. `Assets.car` was removed
from `bundle.icon` entirely, because a compiled catalog outranks `icon.icns` in a
bundle and only `actool` can author one.

**Guards, each observed failing.** `an_unchanged_executable_is_not_replaced` — the
central claim — was watched going red against an injected `if true`, which is the
shipped behaviour: an attempt recorded, so a success reported, whatever the bytes
said. `only_real_faults_need_attention` pins both directions, because a wrong
*silence* is invisible in testing. `the_not_replaced_sentence_explains_the_icon`
fails against routing `NotReplaced` through the "stopped before it finished"
wording, which is the opposite of what happened.
`check-consistency.sh` §54 was shown failing by pointing `nsis.installerIcon` at a
name nothing produces, and `pnpm icons:check` by overwriting `32x32.png` by hand.

**The theme layer is now fully gone.** `theme_setting` — the per-field palette
override inherited from Clash Verge Rev — was parsed, patched, saved and **read by
nothing** (`services/theme.ts` builds the one theme with no argument). It survived
the registry's deletion by four days because three documents described it as the
only runtime input to the palette. All three are corrected, the field is removed
from `IVerge` and from the ambient type, and a new assertion fails if either
declares it again.

**Unverified, and it is the part this does not claim.** No Windows machine is
available here, so whether a real device's taskbar bitmap changes is **structural**.
What is proven is that the next report can distinguish the two cases: a device that
comes back with `not-replaced` did not install, and one that comes back with
`replaced` did — in which case a stale icon is the OS's cache and not ours. macOS
`icon.icns` is regenerated from the glyph and `Assets.car` is no longer bundled, so
there is no stale macOS mark to explain; see `client/src-tauri/icons/README.md`.

**Rule kept.** "It updated but nothing changed" is not a rendering bug to be
believed or disbelieved — it is a comparison nobody was making. Write the *before*
state somewhere durable, compare it at the first moment the *after* exists, and the
sentence becomes a fact with a version number in it.

---

## A WINDOWS UPDATE STALLED BELOW 50% AND TOOK THE PROCESS WITH IT (2026-11-23, unreleased)

**Reported:** "when updating on Windows, during the first downloading it stalls on a
percentage below 50%, then crashes forcing a close of the program. This is recurring,
I have seen it on a few test devices."

**What the report could not say, and why that was our fault.** Every check the update
path performs sits *before* the installer — SHA-256 in `apply::download`, the payload
shape in `install`, the minisign signature inside the plugin's `install()` — and each
is a `Result`. The last thing persisted was `"[chrysalis] downloading update …"`.
After that the only signal was the process disappearing, which is the *same*
observation for "a check refused it", "the process was killed" and "the installer
launched" — because on Windows the plugin's `install_inner` ends in
`std::process::exit(0)` (`tauri-plugin-updater` 2.11.0, `updater.rs:876`) whether the
setup started or not.

So "stalls below 50%" and "below 50% is where signing happens" were indistinguishable
in the product. Three reports, one sentence each, and no way to separate them.

**What the change does, in the order it runs.** `ReadyInstall::install` is now four
persisted stages written to the config *before* the next step
(`chrysalis_update_install_stage`, `InstallStage` in `chrysalis/update/install.rs`):

| last recorded stage | what it means |
|---|---|
| `downloaded` | died reading the staged bytes back — the alloc or the file |
| `payload-checked` | the bytes are not an installer; refused, not a crash |
| `signature-verified` | all our checks passed; died before the plugin was involved |
| `launched` | **the plugin was called.** A crash from here is the installer's |

That is one new value and it turns the next report into a located one. It is
deliberately not a log line: the plugin exits the process, and a buffered logger's
last line can go with it, whereas a store write is on disk before the next step.

**And it is read, because a record nobody reads is the same defect.** The first draft
of this change wrote the stage and surfaced nothing — a value that is persisted and
never consumed, which is the shape `FIXES.md` already names twice (the free-tier
counter with no writer above; `throttle_mbps`, §23(f)). `chrysalis_update_status` now
returns `interruptedUpdate` when the stored stage is anything but `launched`, and the
Account page renders it, so the student sees it on the next launch. A round-trip test
(`every_stage_reads_back_as_itself`) was **observed failing** when `key()` and
`stored()` were made to disagree — without it, that drift reads as "no attempt", which
is exactly the silence being removed.

**The pre-exit hook was empty, which also cost verification.** `UpdaterBuilder`
exposes `on_before_exit` — the plugin's only call between "the bytes were accepted"
and `process::exit(0)` — and it was not registered. It is now, so the log says the
app is exiting *before* the process is taken down.

**Signature verification moved out of the plugin's exit path.** It ran inside
`install()`. A refusal there and a successful launch were both "the process exited,
nothing logged" — the exact ambiguity above. `chrysalis/update/verify.rs` runs the
plugin's own decode chain (base64 → UTF-8 text → `PublicKey::decode` →
`verify_stream`), streamed from the staged file, *before* the hand-off. So a
signature problem is now a returned error the student is shown, at a stage recorded
in the table above, instead of a window that vanishes.

Two properties of that module are worth naming, because both are this repository's
own traps. **It streams:** the plugin verifies a `Vec<u8>` of the whole artifact, and
a 60 MB allocation on top of a running VPN core is what killed the previous download
path; `verify_stream` costs one 256 KiB buffer. **It is the same code the test calls:**
`tests/update_signature_contract.rs` used to carry its own copy of the decode
(`base64_to_string`), which is a check that can agree with itself while disagreeing
with both the plugin and the product. It now calls the product's function, and the
existing bare-key test was **observed failing** against an injected
`from_utf8_lossy` (no UTF-8 requirement) — the guard is shown to fail against the
defect it exists to catch.

**A second fact this established:** a real signature from the shipped key verifies
through the product's check (`a_real_signature_verifies_through_the_products_check`,
running against `.chrysalis-keys/`, with a tamper case that must be rejected). It
does not need a 60 MB installer — the chain does not care about the payload — so this
is verification evidence that exists on a machine with no Windows hardware.

**Unverified, and it is the part the fix does not claim.** No Windows machine is
available here, so this change is **structural**: it does not prove *why* the process
died, and it does not prove the crash is gone. What it proves is that the next device
that does it will leave a stage name and a flushed log behind instead of a percentage.
The two candidates it does **not** rule out: the plugin's `write_to_temp` copying the
artifact into a second temp dir whose `Result` is discarded (a `CopyFileEx` failure
there is silent, and every failure looks identical from outside), and the installer
itself failing after a successful hand-off. `launched` versus `signature-verified` is
precisely the line that separates those two.

**Rule kept.** A path whose every branch ends in the process dying cannot report
itself; the record has to be written *before* the branch, not after it.

---

## THE FREE TIER'S COUNTER HAD NO WRITER, AND EVERY TEST PASSED (2026-11-23, unreleased)

**Reported:** "the limiter does not seem to kick in, or even if it does, the
counter for 15GB does not count up or update in any way."

**It never counted.** `chrysalis::usage` held the window, the rollover, the 80%
line and the throttle classification, pure and fake-clock tested, documented as
BUILT. `Usage::record` and `store::store_usage` had **no caller in the tree**.
The stored window was never written, so `used_bytes` was permanently `0`,
`percent_used()` was permanently `0`, and `classify()` could never reach
`throttled`. The usage bar rendered a bar that could not move.

**The class of defect is the one tests cannot see.** Every test called `record`
directly, so every test proved the arithmetic and none proved the wiring. This
is the same shape as the UoT silent no-op (§29) and the `throttle_mbps` reader
check in §23(f): a value that arrives, is persisted, and is never consumed —
except here the value was never even produced. A pure module with a green suite
is not a working feature; it is a working *function*.

**The fix has three parts, and the third is the one that matters.**

1. `chrysalis/meter.rs` is the producer: it folds the Core's lifetime
   `upTotal`/`downTotal` from the `/traffic` stream into the stored window. It is
   deliberately not `traffic_probe`'s sink — that module ignores totals on purpose
   (`upTotal > 0` is a latch, not evidence) and its tests pin that.
2. Counting is gated on a free-tier allowance **and** a tunnel carrying the
   student's traffic, so a paying tier or a probe-only sample is rebaselined
   rather than billed.
3. `check-consistency.sh` §23(h) asserts the producer, the flush, the allowance
   mirror and the throttle gate each have a caller. **Observed failing first**:
   with the `meter::observe` call, the `set_allowance_mb` call and the
   `allows_new_connection` gate removed, it emits three BAD lines — one of which
   restates the student's report.

**A second defect inside the fix.** The first draft of the meter had its own
"did the total go backwards" check, and a test that dropped both totals to zero.
Against a `wrapping_sub` implementation the test **passed**, because
`unwrap_or(0)` masked the wrap and the extra check hid it: a guard that could not
fail, in the change whose whole point was a guard that could not fail. The rule
now lives only in `usage::billable_delta`, and the test uses a *partial* drop
(1000 → 500) where a wrap bills 1.8 × 10¹⁹ bytes. That version fails.

**The throttle, closed where it is safe.** The free plan's 1 Mbps ceiling is the
hub's per-port `tc` class and applies regardless; a client-side speed cap is a
measured no-op at the config level and would need privileged per-OS shaping to go
lower, which risks the paying tiers that share the build. So the client enforces
the decision — a spent allowance refuses a *new* free tunnel — and `Unlimited`
never refuses, which is what keeps a paid plan unreachable by this code.

**Two more defects found in review, both silent data loss in the flush.**

The first draft of `flush` cleared the accumulator with `swap(0)` **before**
awaiting the store, so a failed write lost those bytes permanently — the
allowance would silently under-count, the mirror image of the reported bug. The
obvious repair, `store(0)` after a successful write, was worse: it erases a
sample that landed while the write was in flight, because `observe` had already
added it. The debit is now `fetch_sub(written)` behind `debit_written`, which
removes exactly what was written and nothing else. Concurrency was the second
half: two flushes could each read the accumulator and then read-modify-write the
same stored window, the second overwriting the first's addition — so the whole
flush is serialised on a **tokio** mutex (a `parking_lot` guard held across
`.await` is unsound; clippy rejects it, and it was the first thing written here).

*A test in this change was itself a guard that could not fail.* The first version
of `a_sample_landing_during_a_flush_is_not_erased` re-implemented the subtraction
beside the code, so it passed against `store(0)`. It now drives
`debit_written` — the function the real flush calls — and was observed failing
(`left: 0, right: 500`) against the zeroing version. That is the third
cannot-fail guard in a change whose subject is cannot-fail guards.

**Unverified:** that a real device crossing the allowance is refused on its next
connect. That needs a live hub and a spent code.

---

## A GUARD THAT COULD NOT FAIL, AND THE DEAD SURFACE IT WAS HIDING (2026-11-23, unreleased)

Found by a read-only assessment of the tree. Four defects, and the same shape in
three of them: **a check that reported success because it could not see the thing
it was checking.** Each is now demonstrated failing against the defect it names.

**1. The i18n "unused keys" report was structurally always zero.**

`client/scripts/cleanup-unused-i18n.mjs` answered "which strings does nothing
render". It scanned `src/` for usages — including `src/types/generated/`, which
mirrors **every** key so TypeScript can reject a typo. Every key therefore
matched itself and the report said `unused=0` for the whole tree, forever. It was
reported as clean while 12 live-but-orphaned strings and (after the deletions
below) two strings whose only consumer was gone sat in the bundles.

`prose-locate.mjs` already excluded that directory for exactly this reason, and
the comment there says so; this script did not. It is now excluded from the usage
scan, and the report can fail.

**2. …and then it immediately named two strings the app renders.**

Closing the blind spot surfaced `settings.modals.clashPort.messages.portTooLow`
and `…portTooHigh`, thrown at a student from `hooks/use-clash.ts` in i18next's
selector form `i18n.t(($) => $.a.b.c)`. The collector had no branch for an arrow
body, resolved the call to `null`, and offered both for deletion. `prose-locate.mjs`
grew the identical branch after it made four live strings read as unreachable;
the two scans now agree about what a usage is, which is the property that was
missing.

*The first attempt at that branch changed nothing*, and the reason is worth
keeping: the recovered path begins with the selector's `$` root
(`$.settings.…`), which fails the key pattern and is silently discarded. A branch
that returns the wrong shape looks exactly like a branch that was never reached.

**3. Sixteen runtime dependencies that nothing imports, one of them a shipped XSS surface.**

`knip` has been a devDependency with a curated `knip.json` since the fork and
**nothing ran it** — it appeared in no workflow and no document. On first run it
reported 16 unreferenced runtime packages and 3 devDependencies. Removed:
`lodash-es`, `nanoid`, `qrcode.react`, `react-hook-form`, `react-markdown`,
`rehype-raw`, `rehype-sanitize`, `remark-gfm`, `compare-versions`, `@dnd-kit/dom`,
`@dnd-kit/collision`, `@types/lodash-es`, `axios`, `husky`.

The markdown chain (`react-markdown` + `rehype-raw` + `rehype-sanitize` +
`remark-gfm`) is the one that matters beyond install weight: it is a
renderer-side HTML pipeline, bundled into the app, with no code path that calls
it. Attack surface carried for a feature that was never built.

**Four packages knip named are NOT dead and were kept**, which is the reason this
was done by hand rather than by `--fix`:
`foxts` (imported by `services/api.ts`), `@tauri-apps/plugin-http` and
`@tauri-apps/plugin-opener` (imported by the two files below), and `@emotion/*`
+ the remaining `@dnd-kit` packages (reached by the same route). All four are in
`ignoreDependencies` with that reason recorded. **Do not trust `knip` output to
be a delete list.**

**4. The dead files were `PROSE.md`'s last unresolved rows.**

`src/services/api.ts` and `src/utils/open-external-url.ts` were reachable from
nothing (verified: no `from '@/services/api'` or `from '@/utils/open-external-url'`
anywhere, and neither export used). A file nothing imports cannot render, so its
strings are not reachable by a student. Both are deleted rather than left for the
prose manifest to cite as a call site.

The result on `PROSE.md`: **72 rows whose Code cell read `—` ("a student cannot
reach this") became 0**, and no new dash was introduced. That is the honest
measure of how much of the report was unfounded.

The two `ipInfo` strings went with the file, and
`tests/prose-locate.test.ts` was narrowed from four keys to the two that are
genuinely reachable — asserting the removed pair would have re-added a dependency
on dead code in order to pass.

**The rule this produces.** Each of the three checks reported success, and each
was asked "can you fail?" only after it was made to answer honestly. This
repository's own fourth rule — *a guard must be shown to fail against the code it
catches* — is what turned all three up, and applying it is how the new
`knip` gate below was accepted.

**The gate added, and its scope.** `verify` now runs
`knip --include dependencies,unlisted,unresolved` and fails on any of those four
sections. It is deliberately **not** the default report: the inherited Clash Verge
Rev surface is still red on ~36 unreferenced files and ~114 exports, and a gate
that cannot be passed is a gate nobody reads — which is exactly why the script sat
unwired. The dependency class is a check that is green today and fails the moment
someone adds a package nothing imports.

---

## KICK-OUT, AND AN UPDATE PROMPT THAT COULD NOT END (2026-11-18, unreleased)

Reported as: *"the app needs to be more active — a pop-up to kick a user out; updates
only kick in after a restart, so check once in a while; on all platforms the app does
not recognise it has updated, the prompt re-asks and pressing Update says 'no update
available'; on macOS the version in the menu does not update."* Four requests, two of
which turned out to be one root cause and one genuine latent bug.

- **The update prompt loop — two defects, both real.**
  1. `chrysalis_install_update` (then `locus_install_update`) cleared the recorded offer **only after `install()`
     succeeded**. On Windows the installer exits the process before that line is
     reached, so the offer survived every successful update — which is why the
     symptom is worst on Windows. `PendingInstall::check` then returned `Ok(None)`
     (nothing strictly newer than the running build) and the student got "No update
     is available to install" while the prompt stayed queued. Now every terminal
     outcome clears the offer, and `Ok(None)` says so **and** clears it: "you are
     already up to date, the prompt has been cleared" is the true sentence, and it
     is the last one they see about that version.
  2. `chrysalis_update_status` (then `locus_update_status`) reported whatever offer was stored, without comparing it
     to the running version. It now applies the same `rejection_reason` gate the
     install path uses, so an offer for the running build can never render a prompt.
- **Updates now check while the app is open.** Chrysalis is a background VPN; "check on
  launch" is "check approximately never". `chrysalis::update::poll` (then `locus::update::poll`) adds an hourly check
  (`CHECK_INTERVAL`) that reuses `PendingInstall::check` — no new protocol, one
  unauthenticated GET — records the offer, and emits `chrysalis://update-offered` (then `locus://update-offered`) so the
  prompt appears mid-session instead of at the next relaunch. It never installs.
- **Version surfaces read the running app, not the compile-time constant.** The tray
  and `chrysalis_update_status` (then `locus_update_status`) now use `app.package_info().version`. The menu rebuild
  logs the version it used, so "the tray still shows the old number" becomes a log
  line to read rather than a repro to request. *(The macOS-specific staleness is the
  one part I could not confirm — see STILL-OPEN.)*
- **Kick-out, with a reversible suspension.** `codes.kick` (admin) sets `suspended`
  plus a `suspended_reason` the student is shown; `codes.unsuspend` clears both. The
  client no longer destroys the credential on a suspension: `handle_refusal` splits
  on the frozen "suspended" wording, so a suspension goes through
  `store::record_suspension` (code, tier and expiry kept) while every other refusal
  still clears. The gate branches to a kick-out screen, and the backend emits
  `chrysalis://entitlement-changed` (then `locus://entitlement-changed`) so it reaches the window immediately instead of at
  the 5-minute poll. Un-suspending restores the session from `handle_success` — no
  re-entry, no restart.
- **A latent bug found on the way, and fixed.** `credential::read_code()` did not
  consult the signed-out marker, and `is_signed_out()` was **dead code called from
  nowhere** — so a device that had signed out could re-adopt its code from the
  machine-scoped mirror on the next launch. The existing test asserted on a local
  `marker_blocks` helper, so it stayed green while the real read path was unguarded.
  The check now lives in `read_code_with`, and
  `the_signed_out_marker_also_blocks_a_read_of_the_mirror` drives it.
- **Guards, each observed failing.** `only_a_suspension_keeps_the_credential`
  (deleted the early `return` and watched it go red),
  `the_signed_out_marker_also_blocks_a_read_of_the_mirror` (removed the check and
  watched it go red), plus the classification tests and `update::poll`'s cadence and
  stop-latency tests.
- **Rule kept.** "The app does not recognise that it has updated" was not a
  detection problem: the client knew its version perfectly well and was still being
  asked about an offer it had already satisfied. The bug was that **nothing owned
  the end of an offer's life.** An offer needs a terminal state for installed,
  dismissed, superseded AND unavailable — three of the four were missing.

---

## THE THIRD REPORT OF THE SAME DEFECT, AND WHY THE FIRST TWO FIXES WERE INERT (2026-11-27, after the host was found down)

**What was reported, a third time.** "The code isn't being registered and used
properly, and sign-out isn't registered on the hub — this keeps coming back even
though previous fixes promised to solve it."

That last clause is the important one, and it was treated as the finding rather
than as frustration. Two earlier entries in this file claim to have fixed exactly
this. Both were correct in the tree. Neither could take effect on the hub. This
entry records why, because "the fix was right" and "the fix ran" are different
claims and only the second one helps a student.

**The host was down when this was investigated**, so the live system could not be
asked directly. The live `codes` schema and every row could still be read from the
newest B2 backup, taken **at 06:01Z on the outage day, 126 backups deep and
hourly** — so the following is measured, not inferred.

### Cause 1 — the hooks were newer than the schema, and the drift was silent

The backup's `codes` table has **no `first_seen_at`**, **no `first_seen_fingerprint`**
and **no `suspended_reason`**. `seed-pb.py` declares all three, and its reconciler
would add them — but that script only runs on a deploy, and this hub had been
updated piecemeal for months.

**This entry first claimed the drift broke activation, and that claim was wrong.**
It was checked against PocketBase 0.22.21 source rather than left standing, and
the correction is recorded because a wrong diagnosis in this file is a trap for
the next agent:

- `Record.Set` stores an undefined key in the record's custom data and returns no
  error (`models/record.go`).
- `Dao.update` writes `ColumnValueMap()`, which iterates the **collection schema
  only** (`daos/base.go` → `models/record.go`).

So a write to a column the hub lacks is **accepted and silently discarded**. The
save succeeds; the entitlement is untouched. Nothing answers 500. The comment in
the hooks that said otherwise has been corrected in all four files.

What the drift actually cost is quieter and, for an operator, worse: the write
*looks* like it worked. `first_seen_*` never exists, so the console cannot say
"issued before" about a re-issued code. `suspended_reason` never exists, so a
kicked student gets the generic sentence instead of the one the operator typed —
and the operator has no way to know their words were dropped. That is the same
"press the button and nothing happens" shape as the rest of this entry, arriving
by a different route.

**The fix is not "add the column"** — that is right for this host and returns the
moment the next hub drifts. Optional, operator-facing columns now go through
`setIfPresent(record, name, value)`, which **returns whether the write landed**, so
a hook can distinguish "recorded" from "silently dropped" instead of both looking
like success. Bringing the schema up to date (`scripts/seed-pb.py`, which only
ever adds) then restores the behaviour with no hook change. Columns that DECIDE
anything — `activated_at`, `expires_at`, `suspended`, `tier`, `released_at` —
deliberately do NOT use it: they exist on every deployed hub, and one going
missing should be loud, not skipped.

**Guard:** `check-consistency.sh` §(e2c). It lists the optional columns and fails
if any hook writes one bare. Run against the shipped code it names all seven
offending writes; against the fixed tree it passes. It also caught this change's
own first draft, which used an inline check instead of the helper.

**What this does NOT explain**, and is left open rather than papered over: the
reported *"code isn't registered properly"* is not accounted for by Cause 1 now
that Cause 1 is understood. The strongest remaining explanation is the one the
data supports directly — see Cause 2 and the evidence section below.

Two rows read like a second defect and are **not** one, recorded so the next
reader does not re-open it: `RQ-A33S-Z9NU-UQK4-B` and `RQ-V76K-SE2C-MVKJ-V` are
activated, have `term_days = 70`, and carry **no `expires_at`**. The audit trail
explains it exactly — both have a `code_events` row
`expiry-changed / (cleared)` at `2026-11-26 09:03Z`, which is `codes.expire` with
an empty body. An operator cleared them, deliberately and on the record. The term
arithmetic worked; someone removed the dates afterwards.

### Cause 2 — the sign-out could not reach the hub on the network that needed it

`09-activation-tunnel.sh` carries `/api/activate`, `/api/code-lookup` and
`/api/heartbeat`, and explicitly excluded `/api/release-entitlement` as "an
optional audit row".

That reasoning was sound when it was written. It stopped being sound when
activation began refusing a redeemed code on a second device unless
`released_at > activated_at`: the sign-out is now **the claim that frees the
code**, not an audit row. And the client in this situation is by definition one
that cannot reach the hub by name — that is what the tunnel is for — so its
sign-out got a 403 and nothing anywhere recorded why. The client had done
everything right.

**The fix:** the path is in the allowlist, with its own rate-limit bucket
(`RELEASE_LIMIT_PATH`, 10 per 10 minutes, matching Caddy's `release` zone and the
hook's own `release_` bucket) so it can never consume activation's 5. It grants no
entitlement and is strictly weaker than `/api/activate`, which is already there
and mints them.

**Guard:** §40. Its privileged-path pattern is `*release*`, which cannot tell
`/api/release` (the operator's update manifest) from `/api/release-entitlement`
(the student sign-out), so the sign-out is stripped before the pattern is applied
and both are then asserted by name. Adding the real `/api/release` back was
observed failing the guard.

### What the evidence shows about the reported symptoms

- **7 `signed_out` events** exist, so `device_release.pb.js` *was* being reached
  and *was* writing. A sign-out that "doesn't register" was a sign-out whose
  record nothing then read — which was true until the previous entry, and remains
  true for a student who came through the tunnel.
- `RQ-S6ZC-64SF-5E8S-F` carries **`release_count = 6`** and
  `released_at (2026-11-16) > activated_at (2026-11-14)`. Six sign-outs, and
  before this change none of them freed the code. One code, one student's name,
  six machines' worth of sign-outs, no consequence.

### Not verified

Nothing here has run against a hub — the host went down mid-investigation and
every TCP port has refused since. The hooks are reviewed, not executed. The one
inference is that PocketBase refuses a save because of an unknown field rather
than dropping it silently; the guard is written so that **either** behaviour is
safe, which is why it was not left resting on that.

---

## ONE CODE SIGNED IN ON EVERY MACHINE, AND A SIGN-OUT THE HUB NEVER READ (2026-11-27, unreleased)

**What was reported.** "I can still reuse codes: a code signed in on a client's
device and registered in term on the console goes into a clean instance and signs
in just fine. And signing out doesn't seem to update the status on the hub at all
in regards to the code."

Both halves were true, and they are one defect seen from two ends.

**What the code did.** `activation.pb.js` had a single-use stamp (`activated_at`)
and used it only to choose a MESSAGE. The re-issue arm returned a full tier config
to anyone presenting a redeemed code, deliberately: re-entering your own code is
the reinstall path, and there is no device identity left to tell a reinstalling
student from a stranger. The cost of that reasoning had never been priced. A
second machine inherited the entitlement for the full remaining term and the hub
recorded nothing — not `release_count`, not a `code_events` row, nothing the
console could show. One purchase served any number of machines.

Meanwhile `device_release.pb.js` wrote `released_at`, `release_count` and a
history row on sign-out, and **no hook ever read any of it**. The audit trail was
complete and inert. The 2026-11-18 entry above called that deliberate and fixed
the console instead; the report that follows says the intent does not survive
being read from the student's side — the code really did stay signed in.

**The rule now, and why it is a timestamp rather than a cleared field.** A
redeemed code activates again only when `released_at > activated_at`: the device
holding it signed out AFTER the redemption now in force. Consuming that sign-out
re-stamps `activated_at`, which spends it. Three properties follow, and each of
them was the reason a simpler rule was rejected:

- **A sign-out cannot be stolen.** The sign-out endpoint is authenticated by
  possession of the code, and codes are printed on cards. Clearing `activated_at`
  there would let the holder of a photo free a paying student's code. Writing a
  claim that only the next activation consumes, and that activation spends, means
  the only party who benefits is the one who signed out — the honest reading of
  "I am moving to another machine".
- **One sign-out is one activation.** A monotonic `release_count > 0` would have
  left the code permanently claimable by any card-holder for as long as the second
  machine stayed signed in.
- **A term cannot be reset.** Consuming a claim moves `activated_at` and leaves
  `expires_at` alone, so signing out and back in gives a student exactly the clock
  they already had.

**The lookup had to move with it.** `/api/code-lookup` answered a redeemed code
`bound_this_device` ("ready"), which was honest while activation admitted every
presenter and became a promise the hub no longer keeps. There are now two frozen
names for two states: `bound_this_device` when a sign-out is waiting (still
`ready: true`, still the name every deployed build accepts as ready), and
`bound_other` when a machine holds it (`ready: false`, with the sentence that says
how to move). `bound_other` is the third entry in the SAME deployed enum — chosen
because "bound to another device" is now literally the situation — so no deployed
client sees an unknown status. This matters: an unknown status is `Unknown`, and
`Unknown` on a deployed build is a dead end, which is what the 2026-10-03
`already_used` incident cost a fleet.

**What the operator sees.** `codes.list` returns `released_pending` (same
comparison, same parser), the code inspector (`views/codes/Inspector.vue`, which
replaced `CodeDetail.vue` in the URL redesign) states whether the next activation
will succeed or be refused, and the badge reads "sign-out recorded" instead of "in
term". The Today `shared` check changed meaning with the rule and was rewritten
rather than left to reassure: since a second device is now refused, "in use in two
places at once" is not a state a code can be in, and the honest version of the
question is "signed out and not claimed, with term left".

**Guards, each observed failing** — the hook defect reinserted, watched red,
restored:

- `check-consistency.sh` §(e2b): the claim must be compared and consumed, the
  refusal must be 409, and the lookup must ask the same question. Reverting the
  comparison, removing the re-stamp, and re-sending `bound_this_device` for a held
  code each turned it red with a message naming that half.
- `a_redeemed_code_is_refused_on_a_second_device` and
  `the_lookup_and_activation_agree_about_a_held_code` in
  `client/src-tauri/tests/activation_contract.rs`: both red against the shipped
  behaviour, green after.
- `console-card-consistency.js`: a released row and a reclaimed row in the fixture,
  asserted in both directions. Inverting the comparison turned both red — one for
  each direction, so the guard cannot pass by returning a constant.
- `a_repeat_activation_restores_rather_than_refuses` was rewritten mid-change: it
  asserted the old message, and the guard caught its own reader twice (a comment
  stripper hiding the slice's end marker, and a slice starting inside a doc
  comment). A guard that fails for the wrong reason is still a guard that was not
  checked.

**Not verified.** Nothing here has run against a hub. No PocketBase in this
environment, so the hooks are reviewed, not executed; the JS-level behaviour of
`releasedSinceActivation` rests on `parsePBDate` returning `NaN` for a missing
value, which is the same helper the expiry and re-activation paths already depend
on. And per the standing rule: a hook in this repo is inert on the live hub until
`setup.sh` re-runs, so this fix changes nothing until the deploy. A heartbeat
response lacking `enforcement_version` is still the proof of a stale deployment.

---

## THREE REPORTS ABOUT CODES, WITH THREE DIFFERENT CAUSES (2026-11-18, unreleased)

> **SUPERSEDED IN PART, and the part that was wrong is the part that mattered.**
> The second and third sections below decided that "a redeemed code activates"
> was by design and that only the screen needed fixing. That reading is what let
> one code sign in on any number of machines for a whole term, which was reported
> again and is fixed in the entry above this one. Read this entry for the SIGN-OUT
> history (still accurate) and treat "A redeemed code activates — by design" as
> overturned: it activates again after a sign-out, and not otherwise.

Reported as one symptom cluster: *"suspending a code on the admin hub does nothing
to the client; when a client signs out the code is not released on the admin hub;
a client app can authorise and use an already redeemed code during sign-up."*
They are not one bug, and two of the three were not bugs at all — which is the
finding that mattered, because the first instinct (make the hub release the code
on sign-out) would have created a worse defect than the one reported.

- **Suspend → nothing (hub-side, still needs confirming on the box).** The chain
  is correct in the tree: `admin_console.pb.js` sets `suspended`,
  `heartbeat.pb.js` answers `403`, `runtime::handle_refusal` tears the tunnel
  down. So a *live* suspension would land within one beat. That leaves the
  deployment, and this repo has paid for "the hook is inert until the box takes
  it" repeatedly. **I could not reach the host** (SSH refused, no credentials in
  this environment), so this is diagnosed, not fixed. The cheap discriminator is
  `enforcement_version` in a heartbeat response — its absence is proof of a stale
  hook, and no number of code changes here helps until that is answered.
  `hooks-sync.sh --check` compares repo against host.
- **Sign-out does not release the code — deliberate, and the report was right
  about the CONSEQUENCE.** `device_release.pb.js` writes `released_at`,
  `release_count` and a `code_events` row, and deliberately leaves
  `activated_at` alone: clearing it would let a student reset their own paid term
  (sign out, sign in, fresh term) and would let anyone holding a card — a photo of
  a friend's, an unsold batch in a middleman's drawer — free a paying student's
  code. But the operator could not see any of that, so "signed out" and "never
  issued" were the same row in the console. **Fixed on the console side**: a
  `signed out ×N` badge, an `issued before` badge for a code that has been
  released after being used, and a release dialog that states the history instead
  of offering to undo it. The semantics are unchanged on purpose.
- **A redeemed code activates — by design; the LOOKUP lied about it.** Re-issuing
  to whoever presents the code is the reinstall path and must keep working (the
  2026-10-03 `already_used` incident is what happens when it does not). What was
  wrong is that `/api/code-lookup` answered `bound_this_device` with
  *"entering it again will restore your access"* and nothing else, and the
  activation screen printed it under the same **"Ready — this code gives you the
  X tier"** heading a fresh code gets. A used code was indistinguishable from an
  unclaimed one, to the student and to an operator testing the hub. The message
  now leads with "already in use". Two hardening changes came with it: the
  suspension check is **duplicated onto the re-issue arm** (that arm returns a
  full tier config, so a single check at the top left `Suspend` a no-op for every
  already-redeemed code — the same shape as the heartbeat's missing expiry guard),
  and `first_seen_at`/`first_seen_fingerprint` are written once on first
  redemption and **survive an operator release**, so "issued once, then released"
  stops looking like "never issued".
- **Guards, each observed failing.** `a_redeemed_code_says_it_is_already_in_use`
  and `suspension_is_refused_on_the_re_issue_arm_too` in
  `client/src-tauri/tests/activation_contract.rs` — reverted each hook defect in
  turn and confirmed both went red, then restored.
- **Rule kept.** The report was three complaints and only one of them was a
  defect in the code. Two were a *missing fact on a screen*, and the fix for
  "sign-out should release the code" was to make the console legible, not to grant
  the request — a bearer credential plus a self-service release is a way to reset
  someone else's subscription.

---

## A FRESH CLONE COULD NOT RUN `cargo test`, AND NOTHING SAID WHICH STEP WAS MISSING (2026-11-18, unreleased)

- **What broke.** The goal was that deleting the directory and re-cloning loses
  nothing but the passphrase. A clone was made and the workflow followed, and
  `cargo test` failed twice in a row with errors that name neither the cause nor
  the fix:

  ```
  Error: resource path `sidecar/clash-verge-service-x86_64-unknown-linux-gnu` doesn't exist
  message: The `frontendDist` configuration is set to `"../dist"` but this path doesn't exist
  ```

- **Cause.** Two build steps are prerequisites that `cargo` does not run.
  `pnpm run prebuild` stages `src-tauri/sidecar/` from the vendored inputs, and
  `pnpm web:build` produces `../dist`, which the tauri macro validates even when
  only tests are being built. Both were documented in `client/CONTRIBUTING.md` and
  neither was in the place a new session looks.

- **Fix.** `client/CONTRIBUTING.md` now says to run `prebuild` before `cargo test`,
  not just before `pnpm build`, and no longer claims the geo databases are
  downloaded (they have been vendored since 2026-11-03 — the same stale sentence
  §39 now guards against). The ordering lives in
  [`docs/operate/SESSION.md`](../operate/SESSION.md) §2 with both error strings
  quoted, so the next person can search for the message they actually saw.

- **Guards, each shown to fail.** `check-consistency.sh` §5, assertion (d), asserts `SESSION.md`
  names both commands, that it introduces `prebuild` *before* the `cargo` gate it
  unblocks (a reader follows the page in order), and that the `frontendDist` path
  the page describes is the one `tauri.conf.json` declares — re-read from the
  config, not restated, so the pair cannot drift. Verified by deleting both
  command names from the page and watching all three go red.

- **The rule.** *A prerequisite that lives only in a document is run in the order
  the reader discovers it, which is the order it fails in.* The page and the gate
  list are checked against each other for ordering, because "it is written down
  somewhere" and "it is run first" are different claims.

---

## THE ONLY COPY OF THE UPDATE-SIGNING KEY WAS IN A GITIGNORED DIRECTORY, TWICE OVER (2026-11-18, unreleased)

- **What broke.** `.chrysalis-keys/` (then `.locus-keys/`) held the minisign private key that signs every
  client update, and the directory is gitignored. Losing the working tree on
  2026-10-16 took the key with it; it survived only because an unencrypted copy
  happened to still sit on the deployed host, and the fleet still paid a manual
  reinstall. The same shape then recurred from a filesystem incident.

  `secrets-encrypt.sh` had already made this exact argument for the operator
  bundle — its header records that the old age *keypair* was lost with the
  gitignored tree and recovered only from a box that might have been deleted — and
  moved to a passphrase for it. The signing key had not followed.

- **Cause.** A gitignored directory was treated as the key's *home* rather than as
  a cache of it. Nothing in the repository said otherwise, and nothing checked.

- **Fix.** The rule now: **a secret that is not in git is not backed up.**
  `LOCUS_UPDATE_KEY_B64` in the committed `server/secrets.env.age` is the durable
  copy; `.chrysalis-keys/` (then `.locus-keys/`) is emptied after every signing session and is *empty after a
  clone by design*, so the recovery path is the path used daily rather than one
  discovered broken. `server/scripts/chrysalis-key-extract.sh` (then `locus-key-extract.sh`) is the only route to
  the key, and it verifies what it extracted before writing it.

- **A guard defect found while writing it.** The script first derived the public
  half with `minisign -G`. That flag *generates a new keypair* and overwrites the
  file passed to `-s` — so the check would have verified a freshly-minted key that
  no client trusts, and passed. It is `-R` that recreates a public key from a
  secret key. The same `-G` sits in `release-gate.sh` step 5 for the same purpose;
  it rarely reaches that branch because it reads the `.pub` sibling first, which is
  the only reason it has not misfired.

- **Guards, each shown to fail.** §5c asserts the README names both the bundle and
  the script by exact path, that the script exists and is executable, and that the
  plaintext `.secrets.env` is never tracked. §5e asserts the extraction script
  names no machine-local path (`~/`, `$HOME`, an absolute home), resolves the repo
  from `BASH_SOURCE`, and never echoes key material. The README check's first
  version searched for the substring `secrets.env.age`, so mutating the prose while
  leaving a markdown link's href intact **passed** — it now requires both whole
  tokens. The `$HOME` form was likewise missed by the first path check.

- **The rule.** *A guard that cannot see the most common form of the thing it looks
  for is worse than none, because it reports OK.* Both half-blind guards here were
  found by deliberately breaking the input, not by reading them.

---



- **What broke.** `Build (linux)` failed in `Install sing-box` with
  `sed: can't read server/modules/02-shadowsocks.sh: No such file or directory`,
  exit 2, under `bash -e -o pipefail`. It was first reported as "a CI command
  tried to read a file that is not present in the checked-out repo", and the
  suggested remedy was to fix a repository or path problem.
- **That diagnosis was wrong, and the file was never missing.** The module is
  tracked at that exact path, is not gitignored, and
  `sed -n 's/^SING_BOX_VERSION=…' server/modules/02-shadowsocks.sh` yields
  `v1.12.1` from the repo root. What was wrong is the **directory**. The `build`
  job sets `defaults.run.working-directory: client`, so the step ran from
  `client/` and `server/modules/…` resolved to `client/server/modules/…`. Reproduced
  locally from `client/` with byte-identical output and the same exit code.
- **Why nothing caught it.** The step is the only one in `build` that reaches
  outside `client/`; every other step there wants `client/`. §47 of
  `check-consistency.sh` already guarded this step closely — it lifts the `sed`
  expression from the workflow and executes it, so a drift between the two cannot
  hide — but it ran the expression from `$REPO`, and it never asked **where the
  step runs**. Both checks pass on a step that cannot resolve its own input.
- **The fix.** `working-directory: .` on that one step, with a comment saying why
  it is the exception, so the next reader does not "tidy" it back into the job
  default.
- **The guards, each observed failing.** §47 gains a positive assertion that the
  step carries `working-directory: .` (matched as a key line, not a bare string,
  because the explaining comment contains the same text — the false pass §47(a)
  already paid for), and the extraction in §47(c) now runs from the **step's own
  directory**, not from `$REPO`. With the override removed from the workflow,
  both report `BAD`; with it restored, both pass. `(c)` deliberately falls back to
  the job default `client` and not `.`, so a missing override reads as "yields
  nothing" rather than silently resolving from a directory CI never uses.
- **The rule.** A guard that checks a step's *text* says nothing about *where the
  text runs*. When a job sets a default working directory, every path a step
  reads is relative to that default — and a `No such file` in that setting is a
  claim about the working directory until proven otherwise, not about the file.

---

## SIGN-OUT CLEARED A DRAFT AND SAVED THE OLD VALUE, LEAVING THE APP UNABLE TO REACH ITS OWN ACTIVATION SCREEN (2026-11-10, unreleased)

- **What the operator saw.** "Sign out doesn't actually sign you out — it kicks
  you to an unusable state where the code has been deregistered, but doesn't send
  you back to the registration page, leaving you trapped in a broken app that
  doesn't let you re-enter the code."
- **Root cause, in the config plumbing rather than in `signout.rs`.** All 18
  writers in `chrysalis/store.rs` had the shape
  `verge.edit_draft(|d| …)` followed by `verge.data_arc().save_file()`. The two
  reads target different slots: `edit_draft` mutates the **draft**, and
  `data_arc()` returns the **committed** snapshot (`crates/clash-verge-draft`).
  So `save_file` wrote the state from *before* the edit, and the edit survived
  only in the draft — invisible to `data_arc()`, and destroyed by the next
  `discard()`, which `feat::listener`'s proxy-port recovery calls on the verge
  layer. Verified against the real draft type before writing any fix: after the
  clear and a `discard()`, `latest_arc().activation_code` was `Some("CODE")`
  again and the file on disk had never changed.
- **Why that produced *this* symptom, and not just "sign-out does nothing".**
  `chrysalis_status` (then `locus_status`) reads `latest_arc()`, which prefers the draft. So the gate did
  flip to the activation screen for as long as the draft lived — and then the
  code came back, the gate re-read "activated", and the student was returned to a
  connection screen for a device whose key the hub had already released. The
  sign-out control is gated on `status.activated`, so it was not even offered as
  a way out. Nothing on disk could be fixed by hand, because the disk copy was
  correct-looking and the draft was the thing lying.
- **The fix.** One helper, `store::save_verge`, which is `edit_draft` →
  `apply()` → `data_arc().save_file()`. Every writer now goes through it. The
  commit is a rule about the config plumbing, so it lives in one function rather
  than in 18 call sites and 18 comments.
- **The guards, each observed failing.** `the_write_helper_commits_before_it_saves`
  reads `save_verge`'s body and fails when `verge.apply();` is deleted (shown), and
  separately fails when any writer reintroduces the bare
  `edit_draft`/`data_arc().save_file()` pair (shown by restoring
  `clear_entitlement` to its old shape). `a_clearing_write_reaches_the_committed_snapshot`
  pins the mechanism on the draft type itself, with no config, file or async
  runtime, and asserts both that an uncommitted edit is invisible to `data_arc()`
  and that a committed one survives a later `discard()`.
- **The rule.** `save_file` writes `data_arc()`. An edit that is not committed is
  not saved, and "it looked right until something else reloaded" is the signature
  of a draft that was never applied — not a caching problem, and not a race.

---

## THE ACTIVATION TUNNEL COULD NOT FIRE ON THE FAILURE IT EXISTS FOR (2026-11-09, unreleased)

Three defects, found together when the operator reported that enrolment still
fails on the school network while an established tunnel keeps working — the exact
signature the tunnel was built for. Each was independently sufficient to keep the
one transport built for a censored network from ever running there.

**1. A reset after the request was sent was classified `Transport`.** The reset
check was gated on `error.is_connect()`, which is true only of a connection that
never came up. An appliance that lets the request out and *then* cuts the flow
produces `UnexpectedEof` (the TLS record layer seeing a clean EOF) or
`InvalidData`, and `ConnectionReset`/`BrokenPipe` alone did not cover it — so it
classified as `Transport`, which is deliberately not retryable over the tunnel.
Measured on the deployed box: `curl -v` to the bootstrap port connected, uploaded
the request, then reported `Recv failure: Connection reset by peer`.

*Fixed:* the kinds are named once in `is_reset_kind` (`ConnectionReset`,
`BrokenPipe`, `UnexpectedEof`, `InvalidData`) and the `is_connect()` gate is
gone — a reset means a flow was cut, not that a connection failed to open.
*Guarded by* `a_reset_after_the_request_was_sent_still_reaches_the_tunnel`,
observed failing against the gated two-kind version.

**2. `Failure::Dns` was excluded from the tunnel because the tunnel needed DNS.**
The exclusion's reasoning was correct about the document being generated: the
bootstrap outbound's `server` was the hub hostname, so a resolver that answered
nothing answered nothing for the fallback either. It stayed correct for as long as
nothing changed the document — which meant the one failure a DNS-filtering network
produces had no route at all.

*Fixed:* the outbound is built from an ordered candidate list
(`bootstrap_targets`) — the resolved name first, then
`contract::ACTIVATION_TUNNEL_ADDR`, a compiled IPv4 literal overridable at build
time via `LOCUS_ACTIVATION_TUNNEL_ADDR` (now `CHRYSALIS_ACTIVATION_TUNNEL_ADDR`). `Dns` is now retryable and its remedy
sentence names the retry. *Guarded by* two unit tests and
`check-consistency.sh` §48, which also refuses a **hostname** in that constant
(tried: substituting the hub's name fails the guard) and refuses the address being
restated in any live document.

**3. Every tunnelled student shared one rate-limit bucket.** The forwarder reaches
PocketBase at loopback, so `remoteAddr` downstream is always `127.0.0.1`; both
enrolment hooks key on `fp || ip`, and `/api/activate` does not require a
fingerprint. The first five students in a class would activate and the rest would
be told "too many attempts" — which the client reports as a network failure.
Nothing on the hub reported it, and the per-source limit looked enforced.

*Fixed:* the forwarder sets `X-Locus-Bootstrap` (now `X-Chrysalis-Bootstrap`) to
`sha256(bootstrap key | peer)`, a per-source unforgeable digest that reveals no
address (it overwrites anything the client sent), and both hooks key on
`fp || bootstrapId || ip`. The audit column is left empty on that path rather than
filled with loopback. *Guarded by* `§40.8`, two assertions of which were observed
failing against the pre-fix module and hook.

*The rule:* **a fallback's coverage is a property of its classifier and of the
document it generates, and neither is exercised by the failure it exists for
unless something runs it there.** Three of these three were invisible to a green
tree; all three were found by reading the trigger condition and the generated
YAML against the measured failure, not by running anything.

> **Not closed by this.** Whether `hub:8453` answers a *decrypted stream* at all
> is now open and is the next question — the 2026-11-09 measurement shows a
> listener accepting and then resetting on an **uncensored** connection, which is
> not what `ssserver` + a path filter does. See
> [`MAINTENANCE-TUNNEL.md`](MAINTENANCE-TUNNEL.md) §13.6.

---

## THE INTEL macOS SLICE COULD NOT RUN ITS OWN SIGNING TOOL (2026-11-08, unreleased)

Found by the first release ever to run on a real Intel macOS machine (v3.3.7,
run `42432058733`). `Build (macos-arm)` passed; `Build (macos-intel)` died:

```
Install minisign   .../minisign: Bad CPU type in executable
```

**What was wrong.** The step downloaded `minisign-0.12-macos.zip` from the
upstream release. That archive contains exactly one executable and it is
**arm64** — read from the asset (`Mach-O 64-bit arm64 executable`, cputype
`0x0100000c`), not inferred from the failure. On an Intel runner the CPU cannot
execute it, so `install -m 755` succeeds and the tool dies on first use.

**Why it had never been seen.** Both macOS slices were on the *same* image, and
since 2026-11-07 that image was arm64. The tool was always the right
architecture for a machine it never needed to be right for. Splitting the matrix
onto per-architecture images exposed it — and the arm slice passing on the *same
run* is why "both macOS jobs are green" is two claims, not one.

**What fixed it.** The macOS branch builds minisign **0.12 from the release's own
source tarball**, with the image's `cmake`/`clang` and its libsodium, so it
targets whatever CPU the job was scheduled on. Same version, same key format,
one fewer prebuilt artifact to trust. Rosetta was rejected: its presence on the
hosted Intel image is another unverified assumption, and the slice exists to run
natively. The step then **runs** the tool and checks `minisign 0.12`, so a build
that produced nothing fails there rather than at signing — after the compile.

*The rule:* a downloaded prebuilt binary is an architecture claim. `install`
proving it exists is not proving this CPU can run it. **Execute what you
install, in the step that installs it.** `check-consistency.sh` §46 now fails if
the macOS path returns to the prebuilt zip, drops the source build, or stops
running the tool.

*Not verified:* that the macOS 15 image carries `cmake`, `pkg-config` and
`libsodium`. The step fails loudly and immediately if any is missing, which is
why it sits at the start of the job — but a green run is the first evidence, and
none has happened yet.

---

## THE E2E TUNNEL HARNESS WAITED FOR THE WRONG PORT, AND FOR TOO LITTLE (2026-11-09, unreleased)

Found by chasing the one red job on `main` (run `42437559393`): `Build (linux)`
failed on `tcp_crosses_a_real_shadowsocks_2022_listener` with `502` where `204`
was expected. It looked like a product defect in the tunnel. It was the harness.

**Defect 1 — it waited for a port no assertion reads.** `start()` waited for
mihomo's **controller** to accept, then connected to the **mixed** port
immediately. mihomo binds the two ~76 ms apart (its own debug log:
`RESTful API listening at …` then `Mixed(http+socks) proxy listening at …`), so
the controller answering says nothing about the inbound. Symptom:
`connect to the mixed port: Connection refused`.

**Defect 2 — listening is not serving.** Even waiting on the right port was not
enough. `TcpStream::connect(..).is_ok()` is satisfied when the kernel accepts into
the backlog, before the proxy is ready, and under `cargo test`'s default
parallelism six processes (three mihomo, three sing-box) start at once. The
request that followed was refused or reset — and in the worst case mihomo's log
showed the listener bound with **no SOCKS connection ever accepted at all**.

**The fix** is one function: wait until the mixed port answers a real SOCKS5
`[0x05, 0x00]` greeting. **Measured back to back on one machine** — bare-connect
wait: **4 failures in 25**; greeting wait: **0 in 25**. At ordinary load the old
rate was 1–3 in 40.

*The rule:* this is the third time this file has paid for it — the port
reservation reserved a port, the scratch directory had to be per-test, and a
listening socket is not a serving proxy. **Assert the thing you actually need, not
a proxy for it.**

*Not verified:* the `502` was **not reproduced again** in ~200 runs after the fix,
but a `502` is mihomo failing to dial upstream — *after* the handshake the new wait
covers — so it is not obviously the same defect and this entry does not claim to
have cured it. A separate `UDP-over-TCP` datagram timeout (1–2 in 50 under load)
reproduces on the pre-fix harness too and stays open. Both are in `STILL-OPEN.md`.

---

## THE CI TUNNEL TEST VALIDATED THE CLIENT AGAINST A STRANGER (2026-11-08, unreleased)

Found by reading the macOS job's log while confirming A22; it had cost no run yet
and was on its way to costing one for the wrong reason.

`tunnel_end_to_end.rs` runs a **real** `sing-box` as the student's tunnel peer, on
the stated argument that sing-box is what the hub runs, "so it is the only peer
whose acceptance means anything". The workflow installed `1.14.4`.
`server/modules/02-shadowsocks.sh` pins `SING_BOX_VERSION="${SING_BOX_VERSION:-v1.12.1}"`
and the box runs that.

**So the assertion was true of a binary the product does not deploy.** Two minor
versions is exactly the gap the `shadowsocks-rust` step beside it already had a
comment about — *"a test peer on a different version can accept a config the
deployed one rejects (or the reverse), which is precisely the divergence this
suite exists to catch"* — with its own pin likewise unchecked.

**What fixed it.** The workflow now reads the version **out of the hub's module**
rather than naming one, and asserts the installed binary reports it. The literal
cannot drift because it no longer exists. `check-consistency.sh` §47 extracts the
`sed` expression **from the workflow itself** and runs it against the module, so
the two cannot agree with each other while disagreeing with the pin.

*The rule:* a test dependency asserting something about the deployed system must
be pinned to the deployed version, from the file that deploys it. A pin restated
in two places is a pin that is already wrong in one of them.

*Not verified:* that the **deployed** box runs `v1.12.1`. `install_singbox`
returns early when `/usr/local/bin/sing-box` exists — `"sing-box already
installed"` — so a box that once had another version keeps it, and the pin is
what a *fresh* install gets. Nothing on the box records which version is running.
That is `STILL-OPEN.md`'s business and is recorded there.

*And the §47 guard earned its own correction:* its first version asked
`grep -q 'server/modules/02-shadowsocks.sh'` over the step body, which passed on a
pre-fix workflow whose only mention of the path was in a **comment** — the second
time in two days that a guard's own false pass was the interesting finding (see
§46's empty-branch note). It is a positive assertion now, and all four failure
modes were observed failing: the hardcoded version with the path in a comment, the
module's line shape drifting, the extraction removed, and the run-and-check
dropped.

---

## THREE THINGS THAT MADE CI SLOW, FLAKY, OR SILENT (2026-11-07, unreleased)

Found while getting the pipeline green before a release. None of these is a
product defect; all three made CI lie about the code, which is the same thing
from the seat of whoever reads a red run.

**1. The Rust cache was keyed on the GitHub job id, so it was never reused.**
`Swatinem/rust-cache`'s `add-job-id-key` defaults to **true**. A job id is unique
per run, so the key a run *saved* under could never be the key the next run
*looked up*. The action still reported `Cache restored successfully … full match:
true` by falling back to an older entry, and Rust then ignored the restored
`target/` because the fingerprints did not match. **Restored-but-unused is worse
than no cache**: it spends the download and buys nothing. Every run compiled the
dependency tree from scratch. Fixed with `add-job-id-key: false` and an explicit
`shared-key` per triple; the Linux cache went from 174 MB to 3,108 MB.

*The rule:* a cache's own success line does not mean the artifacts were used.
Count `Compiling` lines. See [`../operate/CI-CD.md`](../operate/CI-CD.md).

**2. The tests compiled in a different profile from the build.**
The comment above the test step claimed they "reuse the target directory `tauri
build` just populated, so the compile is largely already done." False, and
always had been: `Build` writes `target/<triple>/fast-release`, bare
`cargo test` writes `target/debug`, and those share nothing. ~660 crates were
compiled a second time on every run. The tests now pass the same `--profile` the
build used. **Combined with (1), the whole run went from 39 minutes to 21**, and
the Linux `Build` step from 29 m 07 s to 16 m 28 s.

*The rule:* a comment that explains why something is cheap is a claim about
timing, and timing is measurable. Measure it before repeating it.

**3. `a_warm_engine_is_reused_…` was flaky, and had been.**
It arranged the process-wide `tunnel_slot()` and asserted on it, while
`a_stale_engine_is_not_reused` called `drop_warm_engine()` on the same static.
Cargo runs tests in parallel by default, so one test could clear the slot between
another's setup and its assertion — `a warm engine must be handed back`. Measured
at **9 failures in 15 runs** without a guard. Both tests now take an async mutex
(`tokio::sync::Mutex`, because the guard is held across `.await`; a blocking
guard is rejected by `await_holding_lock`). **0 failures in 15 runs** with it.

*The rule:* a test that mutates a process-wide static and a test that clears it
must be serialised, or the suite is a coin toss. Found only because an unrelated
profile change made it fail more often — a flake is not evidence the *change*
broke something until it is reproduced on the old code.

**Also closed here — a port reservation that reserved nothing.** `free_port()` in
`tunnel_end_to_end.rs` bound port 0, read the number, and dropped the listener,
leaving the port free but *unreserved*. Three consecutive calls returned the same
port twice in about 1 of 1000 triples (measured), and another starting test could
take the port in the gap. It surfaced as `connect to the mixed port: Connection
refused`, which reads as a broken tunnel. Each port is now held until the process
that binds it starts.

---

## FOUR DEFECTS THAT MADE THE DEPLOY EITHER LIE OR DIE (2026-11-07, unreleased)

A hub was rebuilt from a blank slate to deploy the school-network fix. All four
defects below are in **deployment scripts**, and every one of them passed a green
tree — `cargo test` 665, `clippy`, `check-consistency.sh` — because none of them
is reachable from a test. This is the repository's oldest lesson, stated at the
top of `URGENT-FIX-NOW.md` and now with four more instances: *a repo fix is inert
until the piece that runs it is redeployed*, and a deploy script can be broken
while every check that reads the tree is green.

**1. `setup.sh` let the secrets bundle overrule an explicit `DOMAIN`.**
`set -a; source "$SECRETS_TMP"` makes every bundle line an assignment, and an
assignment overwrites what the caller passed. `DOMAIN=<canonical> setup.sh` with a
bundle containing `DOMAIN=<legacy>` deployed the **legacy** name, silently. The
committed bundle still names `networkingguides.duckdns.org` — the name only
pre-3.3.2 builds dial — while `contract::HUB_URL`, which every current client
dials, is `networkingguides.jadedns.uk`. The result would have been a correct hub
at a hostname no client asks for: green deploy, zero users. Fixed by capturing
`DOMAIN` before sourcing and restoring it after.

**2. The same `source` expanded `$` inside `VPS_PW`.** The password contains a
literal `$`; `source` parses it as a variable and, under `set -u`, the deploy died
with `line 49: Zy6N: unbound variable` — after installing `age` and decrypting,
before installing anything. A generated password may contain any printable
character; the secrets format does not get to forbid it. Fixed by reading the
bundle literally (`KEY=value`, split on the first `=`, no expansion) in **both**
`setup.sh` and `restore.sh`, and reporting a malformed line instead of skipping
it. Recorded in `state.toml`-style prose nowhere: the rule is *the secrets file is
data, not shell*.

**3. `modules/09-activation-tunnel.sh` sourced a script that calls `exit 0`.**
`00-env.sh` is written to be **run** as `setup.sh`'s first module and ends with
`exit 0`. Module 09 did `. 00-env.sh 2>/dev/null || true`. Sourcing a file that
calls `exit` terminates the **calling** shell, and `|| true` cannot catch it —
`exit` is not a failed command, it is the end of the process. So the module
printed `00-env`'s validation and exited **0**, having installed nothing: no unit,
no config, no key, no listener. `setup.sh` printed
`✓ Module 09-activation-tunnel completed successfully`. That is a fourth
independent reason the activation tunnel could never have worked, on top of the
three recorded on 2026-11-06, and it is the only one that made the deploy lie
rather than fail. Fixed by running `00-env.sh` as a **child process** and
inspecting its status.

**4. The hourly backup timer was life-coupled to PocketBase.**
`pocketbase-backup.timer` carried `Requires=pocketbase.service`. systemd's
`Requires=` propagates **stop** as well as start, so the first planned
`systemctl stop pocketbase` — which `restore.sh` does on *every* restore, and any
upgrade or DB swap does — deactivated the timer permanently. `systemctl
is-enabled` still reported `enabled`, because that only re-arms it at boot. The
only symptom is that the newest backup in B2 quietly ages, and you discover it
when you need the backup. Found immediately after a data restore, which is exactly
the operation that triggers it. Fixed with `After=` (the ordering that was
actually wanted) and, separately, by rewriting an already-deployed timer that
still carries the bad directive — the "file exists, leave it" early return would
otherwise have made the fix unreachable on any host that had ever run the module.

**The rule the set produces — a deploy script's failure mode is *silence*, so
check the artefact, not the exit code.** Every one of these reported success or
died somewhere unrelated to its cause. What caught them was reading the deployed
system rather than the deploy log: `systemctl is-active` on every unit,
`ss -lntp` for the listeners that should exist, the sha256 of the key the box
actually runs, and one request against a real code through the live API.

**Guards, each shown failing first:** `check-consistency.sh` §43 (DOMAIN
precedence and a literal `$` round-trip, both by lifting the real block out of
`setup.sh` and running it) and §44 (no `Requires=` on the timer unit, and an
existing bad timer is rewritten). §43 was itself fixed after it misreported
correct code: its harness ran via `bash - <<HEREDOC`, which collides with the
heredoc being the script.

---

## THE ALIAS SERVED THE API AND COULD NOT DELIVER THE UPDATE (2026-11-07, unreleased)

The hub alias (`HUB_ALIAS_DOMAIN`) exists for one network: N4L, which blocks the
canonical name outright (`CLAIMS.md` §5 A21). Its block was a single
`redir https://<canonical>{uri} 308`, and that was reasoned about correctly for
the *API* — one implementation, one rate-limit zone, one admin check.

It was wrong for **downloads**, and downloads are the only thing keeping the
device there alive. The redirect sends the client to the canonical name, which on
that network is the name the filter blocks. So a device could activate, heart
beat, and then be permanently unable to fetch the release that would relieve it.
The client now refuses to follow the redirect and reports it, but that is a
diagnostic — it turns a silent stall into a named failure, not into an update.

**Fix:** the alias block serves `handle_path /updates/*` from the same document
root (`/var/www/updates`) and keeps a catch-all `handle { redir … 308 }` after it
for everything else. Caddy evaluates mutually exclusive `handle` blocks in order,
so the downloads handle wins and the API still exists in exactly one place.

**The rule it produced — a redirect is only neutral when the target is reachable
from the network doing the redirecting.** That is the question to ask before
reusing one, and it is network-dependent, which is why this survived a review
that was looking at the API. Deliberately narrowed, not dropped: `FIXES.md`'s
neighbour entry above is about a check that could not fail, and the alias guard
had the same shape — `awk … | grep -q 'handle'` returned "no handle" both when
the block held none and when the awk matched nothing at all.

**Guards, each shown failing first:**
`check-consistency.sh` §32 now extracts the alias block once and asserts (a) it
serves `/updates/*`, (b) it serves *no* handle other than `/updates/*`, (c) its
redirect is a catch-all `handle {`, and (d) it proxies nothing. Proven against
four mutations of the real block: the pre-fix bare-`redir` block fails (a) and
(c); adding a duplicate `/api/*` handle fails (b); deleting the block fails on the
empty extraction; and replacing the catch-all `redir` with `reverse_proxy` —
which passed all three original checks — fails (d), and is why (d) exists.
On the box the assertion is an artifact fetch that must be **`200`, not `308`**;
`modules/05-caddy.sh` also probes it after reload and warns on a 3xx.

**Not verified:** no Caddy instance has parsed the new block. `caddy validate`
was not run — Caddy is not installed on the workstation this was written on, and
the block has only been rendered and read. The first `setup.sh` run on the hub is
where it is either accepted or refused.

---

## A HOOK FILE WAS ON THE HUB AND ITS ROUTE WAS NOT, AND EVERY CHECK PASSED (2026-11-06, unreleased)

`POST /api/release-entitlement` — the student sign-out record — answered
`404 {"code":404,"message":"Not Found.","data":{}}` on the live hub. That is
**PocketBase's own router**, not the hook: `device_release.pb.js` answers its own
404 with `{"code":404,"message":"Nothing to release","released":false}`. A route
that is not registered looks exactly like a code that does not exist, so the
symptom was "sign-out silently fails to be recorded" with no error anywhere.

`hooks-sync.sh` was **green** throughout. Its checks were: is the service running,
do the files on disk match the repo, and does `GET /api/release` answer. The
sign-out hook is not `/api/release`, and no check ever asked a route that this
hook owns. A corroborating measurement: eleven consecutive POSTs to the route
returned `404` and never `429`, while the same hammer against `/api/activate`
produced `429` on the fifth — so Caddy's `release` rate-limit zone is not loaded
either, which a redeploy of `05-caddy.sh` provides.

**Guard:** `hooks-sync.sh` now probes every route a hook owns and reports
"answered by PocketBase (not a hook)" when the router — not the hook — replied. It
was **shown firing against the live hub for exactly this route** while passing the
three that work.

**A guard that could not fail, caught the same hour.** The first version keyed on
"the body carries no `message`" — and PocketBase's not-found *does* carry one, so
it passed the broken hub. It now keys on `"data": {}`, which the router's 404
always has and no hook in this directory produces. Measured, not assumed.

---

## THE UPDATE PATH NAMED A HOST THE CLIENT COULD NOT FETCH, ON THE ONE NETWORK THAT NEEDS IT (2026-11-06, unreleased)

Found while tracing why a school device could not recover. The update path is the
**only** way out of a network that blocks the hub's name — a device that cannot
reach the hub cannot fetch the build that would fix it — and it was broken in
three independent ways, all measured against the live hub with `curl`.

1. **The offer named a different host from the one the client dials.**
   `/api/update` and `/api/release` both returned
   `https://networkingguides.duckdns.org/updates/3.3.5/…` (the *legacy* name)
   while the client dialled `networkingguides.jadedns.uk`. The client's own origin
   check would have refused the artifact — **on an uncensored network too**.
   Fixed on both sides: the hub rewrites the offer's origin to the host the
   request actually arrived on (`update.pb.js`), so a device moved to an alias is
   offered a URL on that alias; and `signal::OfferHosts` accepts the dialled hub
   *plus* the compiled-in and legacy names, so the published record still works.

2. **But an absolute URL built from ANY hub hostname is unfetchable on that
   network**, because both names are blocked. So the alias had to become usable
   for downloads, which it was not: `apply::download` ignored `hub_url()` and
   fetched the offer verbatim. Now the hub-side rewrite and the client-side
   allowlist meet, and a redirect is **refused rather than followed** — the alias
   block `308`s to the canonical name, and following it would move the request to
   a host the allowlist never checked, turning an explainable refusal into an
   unexplained timeout.

3. **The update CHECK bypassed every hub-client rule.** `updater_builder()` gave
   the plugin a plain `reqwest` client: OS certificate store only, the
   environment's proxy, redirects followed. That is the exact client `chrysalis::hub`
   exists to replace (an unpatched Windows store cannot verify the hub's chain and
   reports it as `Expired`), and the update path is where that trap bites hardest.
   `install::check` now overrides it with `configure_client` — no proxy, no
   redirects, and the same ceiling as an activation call. The artifact fetch also
   goes through `chrysalis::hub::client_refusing_redirects`, and the consistency
   checker's "no hub-facing module builds its own client" rule refused the
   hand-built one I first reached for, which is the guard doing its job.

**Guards.** `an_artefact_may_come_from_the_dialled_hub_or_the_compiled_one` and
`refuses_everything_else` (observed failing when the allowlist was reduced to one
name, and when it was relaxed to accept any `https` host — including a
`contains`-style look-alike `vpn.example.org.evil.example`), plus three executed
assertions in `check-consistency.sh` §42.

**A guard that could not fail, caught and fixed the same day.** The first version
of §42(a) grepped the hook for `offerHost` and `url.substring(cutoff)` — tokens
that survive a `if (false) {` in front of the block, so it reported OK against a
hook that rewrote nothing. It now lifts the block out and **evaluates it** with
`node` against four shapes. §42(c) had the same flaw in a different form: it
grepped for `LEGACY_HUB_URL` anywhere in the file and was satisfied by a doc
comment. Both were observed failing only after the rewrite.

> The hub half is inert until `hooks-sync.sh` runs against the hub — the deployed
> copy is what serves `/api/update`. Measured 2026-11-06: the live hook served the
> legacy origin, so that deploy had not happened.

---

## THE ACTIVATION TUNNEL COULD NOT HAVE WORKED, AND A GREEN TREE SAID "BUILT" (2026-11-06, unreleased)

Reported: *"on the school network a tunnel cannot form at all — fine if you
connect on a hotspot and switch, fine if you bring it from home, but it cannot
connect at school, and you cannot get past the sign-in page."* The operator also
confirmed the hub's canonical name is blocked there outright.

Everything needed for this existed and was documented as built, tested and
guarded. Three defects, each independently sufficient, made it inert. Each was
found by **running against the live hub**, not by reading the source.

### 1. THE FALLBACK NEVER FIRED ON A `Refused`

`Failure::retryable_over_tunnel()` returned true for `ResetDuringHandshake` only.
A filtering appliance that proxies the ClientHello and tears the flow down reaches
the client as a reset *or* as a refusal, depending on how far it got — so on the
day it answered with a refusal, the one transport built for that network was never
attempted. The exclusion's reasoning ("a different transport to the same address
will be refused too") holds only when the same party answers on both, and on this
network the party that answers is the filter. `Refused` is now in the set; the
cost of being wrong is one refused SOCKS dial, reported in the same sentence as
the original failure.

**Guard:** `a_refusal_must_reach_the_activation_tunnel` — observed failing when
the set was reverted to `ResetDuringHandshake` alone.

### 2. THE OUTBOUND DIALLED THE STUDENT'S OWN LOOPBACK

`render_config` wrote `server: 127.0.0.1` into the Shadowsocks outbound, under a
comment claiming mihomo rewrote it to the SS server's host. It does not: the
outbound connects to exactly the value it is given. So the bootstrap engine tried
to reach a listener on the student's own machine, on every platform, and could
only ever have worked against a local one. Now `contract::ss_hub()` — the host of
the resolved hub URL, so a device moved to an alias moves its bootstrap dial too.

**Guard:** `the_config_dials_the_hub_and_not_the_local_machine` — observed failing
against the old `127.0.0.1` value.

### 3. THE KEY WAS ABSENT FROM EVERY SHIPPED BUILD, SILENTLY

`option_env!("LOCUS_ACTIVATION_TUNNEL_KEY")` (now `CHRYSALIS_ACTIVATION_TUNNEL_KEY`) was read directly in
`activation_tunnel.rs`, and `build.rs` did not re-emit it. Cargo does not reliably
rebuild a crate for an `option_env!` that was absent last time, so a key that
appeared after a cached build could leave the constant stale; and CI reported a
missing secret as a **warning**, so a tagged release shipped keyless. Three did.
Nothing in the artifact said so, and the student's only evidence was "the tunnel
never helps".

`build.rs` now re-emits the value as a `rustc-env` with an explicit
`cargo:rerun-if-env-changed`, and stamps presence so the binary can report it.
`activation_tunnel::build_stamp()` is logged at startup (a warning when absent),
and CI **fails a tagged build** without the key.

**Guard:** the CI step itself, plus `build_stamp`'s consistency check. The
consistency checker cannot test a release's environment; the startup line can, and
that is the one a support log carries.

### 4. THE ENGINE WAS SPAWNED PER CALL, SO THE ADVISORY LOOKUP DISABLED ACTIVATION

Enrolment is two requests — the advisory `/api/code-lookup`, then `/api/activate`.
The failure flag is session-scoped, so a transport failure on the lookup refused
the activation *before* attempting it; and each call paid a full start of a 60 MB
sidecar. The engine now lives in one slot, reused while warm and killed on a
transport failure.

**Guard:** `a_warm_engine_is_reused_so_two_requests_cost_one_start` — observed
failing when the slot is not reused.

### What this says about the tree, kept because it recurs

Every one of these read as "built" from the repository: the module exists, its
tests pass, `check-consistency.sh` §40 is green, and the docs describe the
mechanism accurately. What none of them covered was whether the assembled artifact
could reach the hub. **A guard on each half does not guard the join**, and the join
is where all four defects were.

---

## FIVE FIELD REPORTED DEFECTS, ONE OF WHICH HAD NO SENTENCE AT ALL (2026-11-06, unreleased)

Five reports arrived together from an operator running the client on a school
network and on an unofficial Windows install. Four of them turned out to be
defects this repository could see; the fifth is a world claim about a third
party's DNS and does not live here. Recorded together because they share a
cause: **a failure the backend could not name was reported as one the student
could not act on.**

### 1. A MISSING PRIVILEGED HELPER WAS REPORTED AS "FAILED TO INSTALL THE SERVICE"

Field report: *"it was an unofficial Windows installation, and when trying to
install the service a pop-up message with the exact same phrase was there, and
did not go away until I tried installing after installing the Microsoft VC
package."*

- **What broke.** The elevated installer is **not linked into the app** — it is a
  file inside the bundle (`clash-verge-service-install.exe`, from the pinned
  `clash-verge-service-ipc` v2.7.4 release) spawned by
  `clash_verge_service_ipc::management::install`. When it cannot be loaded, the
  Windows loader shows `VCRUNTIME140.dll was not found` **before any of our code
  runs**, so the dialog is unattributable by our own instruments: the spawn
  returns an `io::Error`, `install_service`'s `?` discarded it, and the student
  saw `settings.feedback.errors.clashService.installFailed` — *"Failed to
  install the service"* — which names a service fault that does not exist and
  tells them nothing they can do.
  **Fix.** Two halves, in order of what a student needs first:
  `require_packaged_tool` checks the helper exists **before** spawning it and
  raises a typed `MissingServiceTool` naming the file and its path; and a spawn
  that fails with `ERROR_MOD_NOT_FOUND` (126 — the missing-DLL code) is
  re-wrapped with `MISSING_RUNTIME_CONTEXT` and logged at `Type::Service` with
  the path that failed. `cmd::service::classify_privileged_failure` downcasts the
  type first and matches the constant second, so the student gets
  `SERVICE_HELPER_MISSING` with a sentence naming the file, the reinstall, and
  the C++ runtime as the second possibility. It is deliberately **not** reported
  as an elevation failure: "approve the prompt" is the wrong instruction when
  there is nothing to launch.
  **Guards, each observed failing** against the pre-fix classifier: three of five
  `cmd::service` tests (missing-helper naming, ordering against an elevation
  sentence in the same chain, the runtime sentence) fail when
  `missing_helper_failure` is removed from the chain.
- **Still unverified.** That `VCRUNTIME140.dll` is what the reported machine
  lacked is the operator's report plus the loader-behaviour argument — **not** a
  measurement of the binary. The service release archive could not be inspected
  from this checkout (the download was refused by policy), so the PE import table
  was never read. See [`STILL-OPEN.md`](STILL-OPEN.md).

### 2. A HUB HOSTNAME THAT DID NOT RESOLVE HAD NO REMEDY

- **What broke.** `hub::Failure::classify` folded DNS failures into `Transport`,
  and `Transport::remedy()` returns **`None`**. A student on a school network
  therefore got `could not reach the Locus hub at …: error sending request for
  url (…)` and nothing else — "Locus" because that is what the product was
  called when the message shipped — a sentence that reads as "the hub is down" when the
  true state is "your network did not translate the name, so nothing was
  dialled". The remedy needed to exist and could not be written for a bucket that
  also contained timeouts and drops.
  **Fix.** `Failure::Dns` and `Failure::Refused`, classified from
  `io::ErrorKind` in the error chain (`NotFound`/`HostUnreachable` for naming;
  `ConnectionRefused` separately) — the same walk `reset_in_chain` already does,
  and ordered **after** the reset and certificate checks so neither becomes
  unreachable. `retryable_over_tunnel()` stays `ResetDuringHandshake` only: the
  tunnel is dialled by name, so a resolver that answers nothing answers nothing
  for it. Both are now appended to the activation error (`post_json`) and to the
  heartbeat's `Unreachable { reason }`, so the two reported modes — "cannot reach
  the hub" and "forcibly closed (os error 10054)" — are two different sentences
  instead of one.
  **Guards.** `io_kinds_in_the_chain_decide_between_dns_and_refusal` was observed
  failing when `is_name_resolution` was pointed at `ConnectionRefused`; the
  remedy tests assert the DNS sentence names the network, does **not** promise
  the tunnel, and differs from the refusal sentence. Removing the `Dns` arm from
  `remedy()` does not compile (non-exhaustive match), which is a stronger guard
  than a test.
- **Still a world claim.** Whether the school's DNS is the cause is about a third
  party and lives in [`../operate/CLAIMS.md`](../operate/CLAIMS.md) §5. No client
  change can settle it.

### 3. A DAMAGED STORED CODE WAS NEVER VALIDATED, AND BLOCKED ITS OWN REMOVAL

Field report, macOS arm: *an invalid code stored on the client did not sign out
the client; the client then connected with it and failed silently; the only
recovery was uninstalling and wiping app data.*

- **What broke, in two places.** `validate_code` ran **only on a code the
  student typed** — nothing checked the value read back from `verge.yaml` or the
  machine mirror, so a damaged one was sent to the hub and its refusal surfaced
  as a connection problem. And `store::read_code_rehydrating` **adopted the
  mirror value back into the config** with no check at all. Worst of all,
  `signout::sign_out` calls `activation::release` first (the documented order),
  and `release` validates locally — so with a damaged code the whole sign-out
  errored before a single byte was deleted. That is why uninstall was the only
  exit: the recovery path required the very credential that was broken.
  **Fix, three parts.** `store::read_valid_code` and
  `store::stored_code_is_damaged` apply the local checksum to what is stored;
  `read_code_rehydrating` no longer adopts a value that is not a code. `sign_out`
  now validates the code itself and, on failure, skips the hub request and
  completes the **local half** — the destructive statements were already outside
  the hub arm, and a guard now pins that. `locus_connect` refuses with its own
  `LOCUS_STORED_CODE_DAMAGED` rather than `LOCUS_NOT_ACTIVATED` — the connect
  command and both codes are `CHRYSALIS_*` now — because the
  student *did* activate; `chrysalis_status` (then `locus_status`) carries `storedCodeDamaged` and the
  Account page says the sign-in is damaged instead of showing a fresh-device
  screen.
  **Guards, each observed failing.** Removing the `validate_code` call from
  `read_valid_code` fails
  `a_damaged_stored_code_is_not_offered_as_a_credential`; the companions
  (`a_valid_stored_code_is_still_offered`,
  `a_device_with_nothing_stored_is_not_reported_as_damaged`) stop that guard
  passing for a function that refuses everything, and
  `a_damaged_stored_code_does_not_block_the_local_half_of_a_sign_out` pins the
  ordering property.
- **Verified vs unverified.** The behaviour is proven at the unit level on Linux.
  **Nobody has run it on a Mac**, which is where it was reported.

### 4. A DEFERRED START WAS REPORTED AS A BROKEN CORE

Field report: *the configuration failed to apply with `core did not become ready
after restart`; disconnecting and reconnecting fixed it, but only an admin knew
to try.*

- **What broke.** `restart_core_during_config_update` tested
  `mode == NotRunning || no readiness generation` and `bail!`ed one sentence for
  both. But the two facts mean different things: `start_core_inner` legitimately
  returns `Ok(())` having started nothing when the start was **deferred**
  (`StartupDecision::Wait` — the Service is absent and the install could not be
  raised) or the app was quitting. A deferred start left `NotRunning`, so it
  produced *"core did not become ready"* — false, since nothing was wrong with
  the Core — and named no cause. "Disconnect and reconnect" worked because a full
  stop/start cycle clears the deferred state, which is precisely why an admin
  found the workaround and a student could not.
  **Fix.** `restart_readiness_failure` splits the two: still `NotRunning` after a
  start is reported as a start that did not happen, naming the Service and the
  permission prompt or the Repair control; running without a readiness generation
  gets its own sentence. The mode is read into a local so the two tests cannot
  race. A `warn` at `Type::Core` records the mode the start actually settled in,
  which is the line a support log will need.
  **Guards, observed failing** against the single `bail!`: the deferred-start
  test and the own-sentence test both fail, and the healthy-restart test stops
  the two arms being unconditional.

- **The rule all four produced.** A failure state the backend can name is
  worth more than a message added at the top: `NotRunning`-after-a-start, a
  damaged credential, a name that did not resolve, and a helper that never
  launched are four different facts, and collapsing any two of them into one
  sentence hands the student a remedy for a fault they do not have.

## A CONNECT THAT COULD NOT START WAS INDISTINGUISHABLE FROM ONE THAT FAILED SILENTLY (2026-11-05, unreleased)

Field report: *"it tries to connect, then just fails and cancels with no error
message"*, on macOS arm. Three separate defects shared that one sentence, and the
sentence is why it stayed unfixed — none of them produced an `error` to log.

- **What broke, 1 of 3 — a refusal travelled as text.** `apply_tier_waiting_for_the_guard`
  decided whether the engine's start had been *deferred* (another caller holds the
  config-update guard) or *refused* with
  `message.contains("already running")`. That is a string match across a module
  boundary against a sentence raised two modules away. Any rewording moved a
  scheduler collision into a hard `LOCUS_CONNECT_FAILED` (now `CHRYSALIS_CONNECT_FAILED`), or a genuine refusal
  into a 30 s wait. Neither direction fails a test.
  **Fix:** `CoreStartRefusal::{Held, Refused}`, raised by `start_core` and
  classified by the caller. The text is still what a log shows; nothing *decides*
  on it. `the_guard_refusal_is_held_not_a_refusal` was observed failing against the
  old substring mechanism before it was kept.

- **What broke, 2 of 3 — a cancellation leaked into the next attempt.** The
  `ApplyWait::Cancelled` branch returned with the comment *"consume the flag the
  way the readiness loop does"* — but that branch returns **before** the readiness
  loop, so nothing consumed it. `CANCEL_CONNECT` stayed set, the command ended, and
  the student's **next** connect cancelled itself on its first pass and reported
  `"Cancelled"` for a press they had not made on that attempt. On screen: a connect
  that starts and immediately aborts, with no error.
  **Fix:** `cancelled_outcome()` consumes the flag, and the real branch calls it.
  The first version of the guard test open-coded the consume and therefore **passed
  while the shipped code leaked** — a check that cannot fail. Extracting the body
  is what made the test able to fail, and it was then observed failing with the
  consume removed.

- **What broke, 3 of 3 — a start that started nothing looked successful.** On macOS
  `prepare_startup` returns `StartupDecision::Wait` when the Service is absent and
  `require_install_for_session()` errors — a denied elevation, or a macOS "remember"
  rule auto-cancelling the prompt. `start_core_inner` turns `Wait` into `Ok(())`,
  so every layer above treated it as a start in progress. The student waited out
  the whole 30 s readiness budget and was told the tunnel was "taking longer than
  usual", which is not what happened. Nothing was logged and nothing was on screen.
  **Fix:** the `Wait` path now logs a warning naming the cause, and `chrysalis_status` (then `locus_status`)
  carries `connect_blocker` — computed from **the same run-state snapshot the
  connect gate reads**, so the screen and the gate cannot disagree. The Connection
  screen renders it with the OS prompt as the next step, because "try again in the
  app" is the wrong instruction when the app already asked.
  **Still unverified:** that this is *the* macOS-arm path. The link from a denied
  prompt to `require_install_for_session()` returning `Err` is inferred from the
  code, not observed on a machine. One log line from an arm host closes it.

- **The rule.** A failure that never happened — because the thing it would have
  failed at was never started — has no error to report. That is not a missing
  message to be added at the top; it is a state the backend must name, or every
  layer above reports the absence of a fault as progress.

## THE EGRESS UNIT GUARD COULD NOT FAIL, AND ITS RED MESSAGE NAMED THE WRONG CAUSE (2026-11-05, unreleased)

- **What broke.** `egress_probe_engine::the_delay_timeout_field_is_milliseconds`
  returned `404 {"message":"Resource not found"}` instead of the `400` it asserts,
  and its failure message claimed *"the field's parsing has changed and every unit
  assumption in probe.rs needs re-deriving"*. **That was false.** The parsing had
  not changed; the test had asked too early.
- **The mechanism, from the engine's own log.** `RESTful API listening at …` is
  logged **29 ms before** `Start initial compatible provider "Locus Auto"` — the group is `Chrysalis Auto` now.
  `wait_for_controller` polls `/version`, which is served at the first line, so a
  test that runs before the proxy table exists gets a `404` for
  `/proxies/<name>/delay` — the route is real, the outbound is not registered yet.
  It reproduces under load and not in isolation, which is why the same file passed
  on a quiet machine and in a single-test run.
- **Why the guard did not catch its own uselessness.** The first assertion was
  `assert_ne!(at_max, 400)`. A `404` is not a `400`, so it **passed** — the
  assertion written to prove "the engine parses `i16::MAX`" proved nothing. Only
  then did the second assertion fire, and its message borrowed the authority of the
  one that never ran.
- **Fix.** Wait for `/proxies` to answer before asking, and assert the route
  actually responded (`200`/`503`/`504`) before making any claim about the field.
- **The rule, restated because this is its third appearance.** A red check must
  name the mechanism it observed, not the one it expected. And a "not equal" guard
  is satisfied by every wrong answer except one — assert the *shape of a real
  answer* first, then the property you care about.

---

## THE SUPPORT ROUTE EXISTED ON ONE SCREEN, AND THE SCREEN THAT NEEDED IT HAD NONE (2026-11-04, unreleased)

- **What broke.** The support address lived in exactly one place: a one-line
  caption under the Connect button, with no instruction attached. The **activation
  gate** — the screen a student is stuck on by definition, and the only screen a
  person who has not activated will ever see — rendered nothing at all, and did so
  **on purpose**: a comment there argued that the card is the support route
  ("the code is printed on it, beside whatever contact details the reseller puts
  there"), so a placeholder address would only move the problem.
- **Why the argument was wrong.** Its premise is that the student still has the
  card, and the student who reaches that screen is exactly the one who may not: a
  code that was refused, a card lost, a device handed over without it, or a
  middleman they no longer have a number for. The comment also silently mixed two
  claims — that the *hub hostname* must not be shown (correct, and still enforced)
  and that *nothing* should be shown (which left the funnel's last step as a dead
  end). Nobody could act on it, and the resulting support conversations start with
  a student who had no stated way to reach anyone.
- **The fix.** One component (`components/shared/support-block.tsx`) rendered by
  three screens: the gate (always), Connection (only when something is wrong —
  refused, lapsed, an error, or `!canConnect`), and Account (always, beside the
  Device ID a report needs). It names the middleman first, gives the address as a
  `mailto:` action, says what to include, and states the reply promise.
- **Guards, each observed failing.** `check-consistency.sh` §41 — the address is
  duplicated in source (reported), a screen stops rendering the block (reported
  for each of the three), the promise loses its stated window (reported), and a
  `supportBlock` key is emptied (reported). Its first version was
  `grep -q SupportBlock`, which the **import line** satisfied: it passed with the
  component deleted from the page body, and was rewritten to match the JSX tag
  after being observed failing only on a hunk that kept the import.
  `connectionNeedsSupport` is a pure rule with tests in
  `pages/connect-notice.test.ts`, proven to fail when forced to `true` (a working
  session must not show the block) and to `false` (a stuck one must).
- **The rule.** A support route is part of the product, not a footnote on the
  screen where the operator happened to think of it. If a surface can leave
  someone unable to proceed, the way out of it belongs on that surface — and the
  sentence promising a response time is a **world claim** about the operator, so
  it is registered in `operate/CLAIMS.md` (A18) rather than asserted as a
  property of the tree.

---

## A SIGN-OUT WOULD HAVE UNDONE ITSELF, AND THE OBVIOUS FIX WOULD HAVE LET STUDENTS RESET THEIR OWN TERM (2026-11-04, unreleased)

- **What broke.** There was no sign-out at all. A student moving to a new computer
  had no way to say so, and the operator's only lever was a reinstall — which did
  not even work: `credential.rs` deliberately mirrors the code to a
  machine-scoped path that **survives an uninstall**, so a reinstall kept the
  old code and the "few key issues" reports had no self-service answer.
- **The two bugs hidden in the obvious implementation.**
  1. **Clearing `verge.yaml` alone is undone by the mirror.** The next launch
     re-adopts the code from the machine-scoped copy. `sign_out` therefore calls
     `store::clear_entitlement` — the one function that also removes the mirror —
     and `store.rs` keeps a **counter-example test**
     (`clearing_only_the_config_would_be_undone_by_the_mirror`) proving the partial
     clear really is undone, so the claim is falsifiable rather than prose.
  2. **A deletion is not enough while a beat is in flight.** `runtime::stop()` asks
     the loop to stop; it does not prove the task has. A beat already inside
     `read_code_rehydrating` could re-read the mirror and rewrite it a moment
     after the sign-out reported success. A `signed-out` marker is now written
     **before** the deletion and makes `credential::write_code` refuse, and the
     next successful activation clears it.
- **What the hub half must not do.** The obvious server-side "release the key" is
  `admin_unbind.pb.js`, which clears `codes.activated_at`. Doing that from the
  client would (a) reset the base a re-activation derives the term from, letting a
  student restart their own clock, and (b) be reachable by anyone holding a code —
  which is printed on every card and sits in middleman stock — so one student
  could release another's. `POST /api/release-entitlement` therefore records an
  audit fact (`released_at`, `release_count`, a `code_events` row) and touches no
  entitlement field. **Re-activation of a redeemed code was already allowed**, so
  the student's next device does not depend on the call succeeding — which is why
  a hub failure reports `notConfirmed` instead of failing the sign-out.
- **The order is asserted, not just documented.** `signout.rs` keeps the sequence
  as data (`ORDER`) **and** reads its own source to compare the call sites' byte
  offsets, because a test over the enum alone passed with `clear_entitlement`
  moved above the release. Observed failing against exactly that reordering.
  A hub notification sent after the code is forgotten can never be made, and the
  local sign-out still looks like it succeeded.
- **The generator was lower-casing enum variants.** `gen-ts-contract.py` emitted
  `v["rust"].lower()` under `rename_all = "camelCase"`, so `NotConfirmed` became
  `'notconfirmed'` while serde sent `notConfirmed`. Every unit variant until
  `HubOutcome` happened to be one word, which is why it survived: `Active` →
  `active` is right by accident. Fixed to camel-case, with a Rust test pinning the
  serde side and `--check` proven to fail on a hand-edited generated file.
- **The rule.** A "forget this" feature is only as complete as its most durable
  copy of the secret, and an operation authenticated by a bearer credential must
  never be able to destroy someone else's entitlement. Both halves are stated as
  tests, not as comments.

---

- **What broke.** The readiness probe's through-tunnel check called mihomo's delay
  route with `EGRESS_ATTEMPT_TIMEOUT.as_secs()` — the integer `5`. mihomo parses
  that field with `strconv.ParseInt(q.Get("timeout"), 10, 16)` and applies it as
  `time.Millisecond * timeout` (`hub/route/proxies.go`), so every delay test ran on
  a **5-millisecond** budget, which no round trip can meet. It answered
  `504 {"message":"Timeout"}` in about **7 ms**; the plugin maps a non-2xx to
  `Ok(ProxyDelay { delay: 0 })`; `delay_is_a_measurement` correctly rejects `0`.
  **Every member failed on every platform from 2026-10-02 until this fix.** Since
  `decide` reaches `Ready` only on `egress == Ok` or `traffic == Flowing`, the app's
  readiness had been resting entirely on the traffic websocket: the egress probe
  was not a second source of evidence, it was dead weight.
- **Why it survived a month.** Three reasons, none of them "nobody looked":
  `Timeout` is the exact string a dead tunnel produces, so every diagnosis was a
  guess and a wrong guess explained the symptom as well as the right one; the
  integration test passed a literal `5` with a parameter named `timeout_secs`, so
  the test and the code were wrong in the same direction and only the engine
  disagreed; and the single assertion that could have failed needed egress, so its
  redness was read as an environment problem and excluded.
- **The tell that was in hand the whole time.** A `504` in 7 milliseconds did not
  time out — its budget was too small to lose. The failure had been printed with
  its elapsed time for two days.
- **Reproduced before fixing.** Against `verge-mihomo v1.19.32`, through a real
  Shadowsocks-2022 outbound: `timeout=5` → `504 Timeout` in 0.007 s; `timeout=5000`
  → `200 {"delay":27}` in 0.029 s. The field is a **signed 16-bit** integer in
  milliseconds, so `32767` parses and `32768` is `400 {"message":"Body invalid"}`.
- **The fix.** `delay_timeout_millis` converts the budget with `as_millis` and
  clamps to `1..=i16::MAX`; the call site reads a single `DELAY_BUDGET_MILLIS`
  constant, which two compile-time `assert!`s bound. The test files stopped
  duplicating the wrong number.
- **Guards, each observed failing.** `the_delay_budget_is_sent_in_milliseconds_and_fits_mihomo`
  (asserts the value the **call site** reads — the first version asserted only on
  the helper and still passed with the defect restored, which is exactly the class
  of guard this log exists to warn about); the compile-time range assertions; and
  `the_delay_timeout_field_is_milliseconds`, an **egress-free** engine test that
  pins `32767`/`32768` against the real binary so a no-network runner cannot skip
  it into silence.
- **Three second-order defects found by fixing it, two of them in the new guard.**
  `tunnel_end_to_end.rs` also sent `timeout=5` and passed only because loopback
  round trips are ~2 ms — a test that was green for the wrong reason. And the new
  unit test failed **twice** for reasons that were not the unit: first it pointed
  the delay test at the engine's own controller, which is `503` while
  `Start initial compatible provider` is still running (`start_engine` returns on
  `/version`, before that); then — the real mistake — it asserted that a loopback
  target **yields a measurement**, through the `direct` outbound this file's config
  builds. A `direct` member reports `delay: 0` for loopback because loopback
  bypasses the proxy path, `0` is correctly not a measurement, and the guard went
  red in CI while the shipped behaviour was already fixed. The file had documented
  that exact fact at line 549 for two releases. The guard now asserts only the
  `32767`/`32768` parse boundary, which needs no round trip and cannot be defeated
  by a target.
- **The rule.** A wire field's unit is a contract, and both sides of an integration
  boundary can be wrong in the same direction while agreeing perfectly with each
  other. When a clock is involved, **measure what came back** — a timeout that
  returns faster than any network could is not a timeout — and pin the *engine's*
  acceptance behaviour, not the caller's intent.

---

## THE EGRESS TEST WAS BLAMED ON THE RUNNER FOR TWO DAYS, AND THE RUNNER WAS FINE (2026-11-04, unreleased)

- **What broke.** `a_reachable_member_yields_a_usable_delay` failed every
  `Build (linux)` run from 2026-11-02 onward. The recorded cause — a "torn
  runner" — was a guess nobody had measured, and the guidance it produced was
  "re-run the job".
- **Why the guess survived.** The test asserts on mihomo's
  `/proxies/<name>/delay`, which answers `504 Timeout` **both** when a dial fails
  and when it merely exceeds `timeout`. A runner with no network and a broken
  probe therefore return the same string, so every diagnosis was unfalsifiable
  from the failure message. `client/docs/UPSTREAM-CHANGES.md` had already written
  this trap down for the sibling tunnel test and it was not applied here.
- **The measurement, taken on the runner.** `curl` to both probe hosts returned
  `204` in 10 ms and 30 ms; `getent` resolved both; a plain GET proxied through
  the engine's mixed port returned `204`; the delay route returned `504 Timeout`.
  The runner has egress and the engine can dial from it. **The delay path is at
  fault.**
- **Two fixes attempted before the measurement, both wrong, both reverted or
  superseded.** Removing `ipv6: false` from the test config changed nothing; adding
  `dns.nameserver: [system]` changed nothing. Both were reasoned from the symptom
  rather than measured, which is the rule this entry exists to restate.
- **A third wrong turn worth naming.** A local reproduction appeared to implicate
  the engine's built-in resolver, because this workstation's own resolver answers
  those hosts with fake-IP addresses (`198.18.0.x`) that nothing can dial. Every
  local observation inherited that artefact, so local evidence was worthless for
  this fault and said so only after the runner's log showed a real address
  (`142.251.34.67`).
- **What the test now does about it.** The failure carries its own control — the
  HTTP code of a proxied GET through the engine's mixed port — and the last 40
  lines of the engine's debug log. `client.yml` gained a *Diagnose the runner's own
  egress* step. The next red run names the failing side instead of prompting a
  second investigation.
- **The rule.** A check that cannot distinguish "wrong" from "unreachable" will be
  resolved in favour of whichever explanation is cheaper and it will be wrong. Attach
  the control to the assertion, in the assertion's own failure message, where the
  person reading the red build will see it.

---

## THE §21 GUARD COULD NOT REPORT A TRUE RESULT, AND COULD NOT FAIL (2026-11-03, unreleased)

- **What broke.** CI run `41446549157` failed `Verify` on
  `BAD prepare_startup no longer calls require_install_for_session()` — against a
  tree where the call is present at `lifecycle.rs:508`. The same script on an
  identical clean checkout of the same commit passed locally, which is the detail
  that made it a defect rather than a flake.
- **The mechanism, reproduced before the fix.** The sub-check matched with
  `printf '%s' "$x" | grep -q PATTERN`. `grep -q` exits on its first match, which
  closes the pipe while `printf` is still writing; `printf` dies on SIGPIPE and,
  because `check-consistency.sh` runs under `set -uo pipefail`, the **pipeline**
  takes `printf`'s status (141) rather than grep's 0. A match therefore read as
  "not found". The log carries the footprint on the BAD line itself:
  `printf: write error: Broken pipe`. It is input-size dependent — 37 KB of
  stripped `lifecycle.rs` fits a pipe buffer on a desktop and does not on the
  runner — so the verdict depended on how much text preceded the match.
- **The second defect, found only by falsifying the first fix.** The check
  searched the whole file, and `prepare_startup` calls that function **twice**: the
  pre-existing `service_required`/TUN branch, and the macOS call the section
  exists to protect. Deleting the macOS call left the guard printing `OK`,
  satisfied by the TUN call 40 lines above it. **A guard that cannot fail**, which
  is the exact shape AGENTS.md rule 3 was written for; the previous proof suite
  missed it because its defect (`if false && …`) tripped the other sub-check.
- **Fix.** Matching is `case` (a builtin: no process, no pipe, no signal), and the
  search is **scoped** to the macOS call site, sliced from the
  `#[cfg(target_os = "macos")]` attribute by line, with a `WARN` — never a `BAD`
  — when the slice cannot be made. `test-contract-guard.sh` gained the case that
  keeps it scoped.
- **The rule.** A guard that matches by piping into `grep -q` under `pipefail` can
  report a match as a miss. And a search for "the code calls X" must be scoped to
  the call site that matters, or a second call elsewhere in the same function
  silently stands in for the one that was deleted.

---

## THE GEO DATABASES ARE NOW VENDORED (2026-11-03, unreleased)

- **What was still broken.** The four files were pinned by `meta-rules-dat`
  release-asset ID and fetched at build time. That is the dependency that failed
  five times in nine days (see the entries below). The sixth repin was made on
  2026-11-02 and CI failed again the same day — `Build (macos-arm)` could not
  fetch `geosite.dat` at all, and `Build (linux)` only got past it because the
  runner's own cache happened to hold the bytes. That is not a build; it is a
  cache that was warm.
- **What changed.** `ASN.mmdb`, `Country.mmdb`, `geoip.dat` and `geosite.dat` are
  committed under `vendor/build-inputs/resources/`. The `vendored.resources`
  entry in `sidecar.lock.json` already named that directory and had no bytes in
  it; it now does. `prebuild.mjs` needed no change — its vendored branch already
  wins over the URL — so the effect is that the network is no longer consulted at
  all for these four.
- **Verified.** Bytes match the existing pins exactly, so the lock is unchanged
  and no repin happened. `prebuild.mjs` with `HTTPS_PROXY` pointed at a dead port
  reported all four as *"is vendored in the repository and matches its pin"* with
  no `download finished` line naming them — the distinction that only a dead proxy
  makes visible. The real vendored engine then loaded them: `GeoSite cn records:
  110177`, `GeoIP cn records: 10012`.
- **What it costs.** 35.8 MiB of committed data, on top of the 464.7 MiB the
  vendored engines already spend. This is the trade `STILL-OPEN.md` recorded and
  the 2026-11-02 entry said should be made instead of a sixth repin.
- **What it does not fix.** The alpha engine and the stable engine are still
  fetched from upstream *when a checkout lacks the vendored copy*, and the
  `clash-verge-service` IPC bundle is still downloaded. Those upstreams are stable
  by comparison; the present defect was these four.

---

## THE GEO DATABASES WERE DELETED UPSTREAM A FOURTH TIME, AND THIS TIME IT WAS THE CONTENT THAT MOVED (2026-11-02, unreleased)

- **What broke.** Every `Build (platform)` job failed in *Fetch sidecars and geo
  data* with `Failed to download …/meta-rules-dat/releases/assets/683454259:
  status 404` (403 on macos-intel). All four `resources` pins — `ASN.mmdb`,
  `Country.mmdb`, `geoip.dat`, `geosite.dat` — returned 404: the whole release
  had been deleted, not just one asset.
- **Why it was not caught by a guard.** The pins were correct when written. This
  is a **world** fact — an upstream release is a thing that can be deleted — and
  no check in this repository can read it. `check-consistency.sh` §39 verifies the
  bytes *against the lock*; both agreed, and both were about a URL that had
  stopped existing. The first evidence is CI, which is why the `Verify` job is
  green while `Build` is red.
- **What is different this time.** The three earlier repins (see the 2026-10-28
  entries) replaced IDs for the *same* bytes. `meta-rules-dat` rebuilt the release
  on **2026-11-01**, so the new assets carry new content: `Country.mmdb` grew
  1290 bytes, `ASN.mmdb` 18994, `geosite.dat` 997, and `geoip.dat` *shrank* 20810.
  A repin is therefore not a safe no-op here — the size and hash changes are the
  review artifact.
- **How the new bytes were verified, rather than assumed.** All four were
  downloaded and checked with `file`, then loaded by the **real vendored engine**
  (`verge-mihomo v1.19.32`): `geosite.dat` was accepted as `Load GeoSite rule: cn
  … records: 110177`, and `Country.mmdb`/`ASN.mmdb` each logged `Load MMDB file`
  and `Load ASN file` while resolving real traffic through a `GEOIP,CN` rule.
  A stub or truncated download would fail to parse; these parse and match.
- **Resolved by a second repin the same day, which then also 404'd within the
  hour.** MetaCubeX republished again at 2026-11-02 01:42 and deleted the
  2026-11-01 IDs before CI finished. That makes five repins in nine days and
  settles the question this entry opened: repinning is not the fix. See
  `STILL-OPEN.md` — the next occurrence should be met with mirroring, not a sixth
  repin. The 2026-11-02 upload was byte-identical for three of four files
  (verified by sha256), with only `geosite.dat` moving.
- **The rule.** A pin buys reproducibility, not availability. When a build input
  is pinned by upstream asset ID, that ID is still an upstream fact that can be
  withdrawn, and the newest content is not necessarily the old content — verify
  the *behaviour* (the engine loads it) before repinning, not only the hash the
  lock will then record. `docs/reference/DEBUGGING-METHOD.md`'s "the artifact
  exists" is not the same claim as "the artifact works".

---

## THE VENDORING GUARD ACCUSED A CORRECT TREE, BECAUSE IT LOOKED IN THE WRONG PLACE (2026-11-01, unreleased)

- **What was being done.** The activation tunnel's client half, its guards, and a
  theme fix. Running the release gate — `pnpm check:release`, which is
  `check-consistency.sh` invoked from `client/` — reported
  `BAD the lock declares vendored inputs but vendor/build-inputs does not exist`.
- **Why.** §39b set `VENDOR_ROOT="vendor/build-inputs"` and read
  `server/data/sidecar.lock.json` **relative to the caller's working directory**,
  while the script's own usage line says it is runnable *from anywhere*. From
  `client/`, the `[ ! -d ]` test failed on a directory that exists, and the guard
  went on to accuse the code. Inside that block `Path.cwd()` and a relative
  `git ls-files` made the rest of it cwd-dependent too.
- **How it was caught.** By the failure disagreeing with itself: the same commit
  passed from the repo root and failed from `client/`, so the guard was reporting
  a property of the shell rather than of the tree. Reproduced deterministically
  by running both.
- **The fix.** Anchor the root to `$REPO`, derive the repository root from
  `git rev-parse` rather than assuming the cwd, and normalise every path to
  repo-relative before comparing — `git ls-files` prints repo-relative names, so
  comparing them with absolute paths would have marked *every* vendored file
  untracked. An untracked canary file dropped into `vendor/build-inputs/` still
  produces `BAD`, from either directory.
- **The rule.** A guard that reads a path relative to the caller inherits the
  caller's mistakes. `$REPO` is computed at the top of this script for exactly
  this reason; use it. And a guard's verdict must not depend on where it was
  invoked from — that is a property of the guard, never of the code it judges.

---

## THE VENDORED COPY WAS NEVER READ, AND ONLY A DEAD PROXY COULD TELL (2026-10-29, unreleased)

- **What was being done.** Vendoring the build inputs — the eight binaries the
  client build needs, which three upstream deletions in one week had proved
  cannot be left to a URL. The bytes were committed to
  `vendor/build-inputs/`, the lock grew a `vendored` table, and `prebuild.mjs`
  was given a branch that copies the committed file into place and skips the
  download.
- **What the first proof reported.** Every file was present, every hash matched,
  and `prebuild` printed *"verge-mihomo is vendored in the repository and matches
  its pin"*. A green line, the right bytes, and **the wrong provenance** — the
  same run's log also contained `download finished:
  …/mihomo-linux-amd64-v2-v1.19.32.gz`. It had gone to the network.
- **Why.** `lockedSidecarVendored()` gated the vendored branch on a **per-entry**
  `vendored: true` flag that only the alpha carried. The new `vendored` table —
  which is what says *why, when and where* — was read by the helper that builds
  the path and by nothing that decides whether to take the branch. Adding
  `verge-mihomo` to the table therefore changed a path nobody consulted.
- **How it was caught, and why nothing cheaper would have.** Checking the files
  proved nothing: the downloaded bytes and the committed bytes are *identical by
  construction*, so every hash in every check agreed. The only observation that
  separates the two is the one that makes the download impossible — `HTTPS_PROXY`
  pointed at a dead port — and the `download finished` line that then appeared
  for a file that could not have been fetched.
- **Second defect, same change, found the same way.** `sidecar-lock.py --check`
  only looked in the gitignored `client/src-tauri/sidecar/`, so a fresh clone —
  the exact state the vendoring exists to serve — reported all four already
  committed alphas as `MISSING`. A check that fails on a correct tree teaches its
  reader to ignore it.
- **Third, and the narrowest.** The alpha had been committed in
  `client/src-tauri/sidecar/` **and** was now committed in `vendor/`. Two
  committed copies of the same large binary can disagree, and the build bundles
  whichever the copy step wrote last. The first was untracked.
- **The fix.** One function answers "is this vendored" for sidecars and for
  resources; `--check` verifies whichever copy exists, committed first; and both
  claims are now asserted by `test-contract-guard.sh`, each observed failing
  before being kept.
- **Rule kept.** *A vendored file must be proven to have been read, not merely to
  have the right hash.* Two identical copies cannot be told apart by content, so
  a test that only compares hashes will report green while the build does
  something else entirely — and "matches its pin" printed by a build that
  downloaded it is the most convincing possible way to be wrong.
- **The CI version of that proof was wrong twice, in the two ways a proof can be
  wrong.** Both were caught by running it against a tree known to be correct and
  refusing to accept red as "the tree is wrong":
  1. **It ran from the repository root.** `prebuild.mjs` resolves every path from
     `process.cwd()`, so from the root it read `../server/data/sidecar.lock.json`
     as the lock, found nothing, and fell back to `releases/latest` — announcing
     `v1.19.33`, a version the lock does not pin, and downloading both engines.
     The step now pins `working-directory: client`.
  2. **It searched for the wrong string.** `prebuild` logs
     `"verge-mihomo" is vendored …` — the SIDECAR name — while the check searched
     for the TARGET FILE (`verge-mihomo-x86_64-unknown-linux-gnu`) inside the
     quotes. It could never match, so it reported both engines as unvendored on a
     tree where both demonstrably were. Three attempts at "fixing the pattern"
     chased quoting and regex quirks before the actual mistake surfaced: **the
     assertion described what the log would say if the program had been written by
     whoever wrote the assertion.**
- **Verified failing, then passing.** With the vendored branch removed
  (`if (vendoredInputFor(targetFile)) return true` deleted — the real bug, put
  back deliberately), the step exits 1 naming the engine; restored, it exits 0.
  A check that cannot fail would have printed the same thing for both.

- **Fourth, found while committing: nine of eleven.** The root `.gitignore`
  excludes `*.exe` to keep build output out, and that rule silently excluded the
  two Windows engines — so `git add -A` staged 9 of the 11 vendored binaries and
  the tree still looked vendored. Nothing local catches it: the bytes are on disk,
  every pin passes, and every build on the committing machine succeeds. A fresh
  clone is the only state that differs, and it would have downloaded its Windows
  engine again. `check-consistency.sh` §39b now asserts that every vendored file is
  **tracked**, which is the check the eye cannot do.
- **And the guard for it crashed silently on first writing**, which is the same
  defect one layer down: a literal NUL byte written into the script raised
  `ValueError: empty separator`, the caller read empty output as "no problems", and
  the section printed `OK`. Fixed to split on `chr(0)` explicitly and to report a
  non-zero inner exit as `BAD`. **A guard whose crash is indistinguishable from its
  pass is worse than no guard, because it also launders trust.**

## THE ALPHA ENGINE'S TAG WAS RE-ROLLED, AND ONLY ONE PLATFORM SURVIVED (2026-10-29, release 3.3.4)

- **What broke.** With the engine pin fixed, `Build (linux)` passed and the other
  three failed fetching the alpha core:

  ```
  mihomo-darwin-arm64-go122-alpha-6780eee.gz: status 404
  ```

  MetaCubeX re-rolled the `Prerelease-Alpha` release to `alpha-ca8d7c4` and
  deleted every `alpha-6780eee` asset. This is the same failure
  `STILL-OPEN.md` recorded on 2026-10-26, and the fix from then had a gap: only
  **linux-x86_64** was vendored into the repository.
- **Why that gap cost three platforms.** `tauri.conf.json` lists
  `sidecar/verge-mihomo-alpha` in `externalBin`, so every platform needs the
  file. Linux had a committed copy and built from it. macOS and Windows had
  nothing but the dead URL, so the one platform that was vendored was the one
  platform that survived — vendoring a single platform converts a fleet outage
  into a single-platform success and hides the rest.
- **The fix.** `engine_versions.mihomo_alpha` is now `alpha-ca8d7c4`, and the
  lock records the alpha's sha256 for all four shipped triples. The vendored
  linux binary was replaced so it, too, reports `alpha-ca8d7c4` — a vendored
  sidecar is never re-downloaded, so a stale one fails the pin forever.
- **Hashes are of the extracted binary, not the archive.** `assertPinned`
  compares the file that lands in `sidecar/`, so the pins were computed from the
  decompressed `.gz` and the unzipped `.exe`. Pinning the transport would have
  passed locally and failed in CI for a reason that reads like a corrupt
  download.
- **What was still not solved at the time.** macOS and Windows remained
  network-dependent: they were pinned, which makes the fetch *checkable*, not
  *reproducible*. Vendoring all four was the only fix that does not depend on a
  third party not re-rolling a tag.
  **Closed the same day** — all four triples are committed under
  `vendor/build-inputs/`, and the CI step below proves the build reads them. See
  the entry at the top of this file, and
  [`../operate/VENDORED-BUILD-INPUTS.md`](../operate/VENDORED-BUILD-INPUTS.md).

## THE ENGINE PIN WAS HALF-WIRED, SO THE ENGINE DRIFTED AND EVERY BUILD STOPPED (2026-10-29, release 3.3.4)

**This is the real reason `v3.3.4` first produced nothing.** The geo-database
404 above was the first failure; once repinned, the builds still failed, at a
different file, for an unrelated reason.

- **What broke.** Every `build` job died with:

  ```
  "verge-mihomo" does not match its pin:
    got 07e79c1eb24cab62, lock pins 90529d00b84df144
  ```

  The pin was **right** and the download was **right**: they described different
  engines. `sidecar.lock.json` recorded `"engine_versions": {"mihomo": null}`, and
  `getLatestReleaseVersion()` reads a null pin as "no pin — ask the network":

  ```js
  const pinned = lockedEngineVersion('mihomo')
  if (pinned) { META_VERSION = pinned; return }   // taken for alpha…
  // …falls through to releases/latest for the stable engine
  ```

  So the *hash* was pinned to the bytes of **v1.19.32** while the *version* was
  re-resolved from `latest` on every run. When upstream published v1.19.33 the
  two disagreed and the build refused to proceed. The alpha core was pinned
  (`alpha-6780eee`) the whole time; only the stable one was left null.
- **Established by direct download, not by inference.** Fetching
  `mihomo-linux-amd64-v2-v1.19.32.gz` hashes to `90529d00b84df144…` — exactly the
  recorded pin — while `v1.19.33.gz` hashes to `07e79c1e…`. The pinned binary
  reports `v1.19.32` from its own `-v`. Three independent facts agree.
- **Why it looked fine for months.** Any machine with a warm
  `node_modules/.verge/` cache short-circuits before the pin is consulted, so
  local builds passed while every cold CI runner failed. That is the same
  "a local green run is evidence about your working tree" trap `RELEASING.md`
  §3.3.1 already records.
- **The fix.** `engine_versions.mihomo` is now `"v1.19.32"`, so the lock decides
  which engine to fetch and the network only decides where to get it — the
  behaviour the code's own comment already claimed.
- **Observed failing, then passing.** With the lock temporarily pinned to
  `v1.19.33` and the sidecar deleted (the CI condition), prebuild reproduced the
  CI error exactly and left the previous binary in place; with the correct pin it
  downloads and verifies cleanly. A guard that cannot fail would have shown the
  same output for both.
- **Rule kept.** *A pin has to pin the thing that is chosen, not just the bytes
  that arrive.* The repository already knew this for one engine and not the
  other, which is why the defect survived: half a pin reads like a pin.

## THE PINNED GEO DATABASES 404'D, AND THE BUILD STOPPED RATHER THAN SHIP NEW DATA (2026-10-29, release 3.3.4)

- **What broke.** Both `Build (linux)` and `Build (windows)` failed at "Fetch
  sidecars and geo data". Not a code defect: all four assets pinned in
  `server/data/sidecar.lock.json` returned **404**. MetaCubeX republished the
  rolling `latest` release on 2026-10-28 (release name `Release 2026-10-28 09:30`),
  and a republish mints new asset IDs and deletes the old ones.
- **The pin worked, in the sense that matters.** It refused to build instead of
  silently downloading whatever `latest` pointed at. That is the property the
  lock was built for, and this is the first time it earned it.
- **What the pin could not tell us.** Whether the republish was cosmetic or a
  real data change. Answering it required fetching the new bytes and hashing
  them: three of four were re-uploaded **byte-identical** (sha256 still equal to
  the old pins), and only `geosite.dat` had changed — 4,307,247 → 4,353,539 bytes,
  a genuine upstream routing-data update.
- **The fix.** All four asset IDs repinned and `resources_release` advanced to
  `Release 2026-10-28 09:30`. Three sha256 values are unchanged, so the diff
  isolates the one file whose content moved. Re-downloaded through
  `prebuild.mjs`, which reported "on disk does not match its pin — re-downloading"
  and then verified the new bytes; `sidecar-lock.py --check` is green.
- **Rule kept.** `STILL-OPEN.md` had already named the residual risk two days
  earlier — "an asset ID is only as durable as the repository that hosts it" —
  and it was realised immediately. A predicted risk that is written down is
  cheaper than one that is discovered, but only if it also says what to do. It
  now says: expect to repin whenever `resources_release` moves, and mirroring
  these four files into this project's own release assets is a defect to fix,
  not an optional hardening.

## CI COULD NEVER PASS, BECAUSE THE GUARD PROOF NEEDED A FILE CI NEVER FETCHED (2026-10-29, release 3.3.4)

**Found by cutting the release, not by reading the workflow.** `verify-live.sh`
claim **A4** ("a release is published") was red, and the reason is the whole
entry: the run for `v3.3.3` failed, so no release was ever created for that tag
and the hub went on serving 3.3.2.

- **What broke.** `test-contract-guard.sh` proves the §39 build-input pin can
  FAIL by substituting a mihomo core that is still a valid gzip and asserting
  `sidecar-lock.py --check` rejects it. The test needs that sidecar on disk. The
  `Verify` job never fetched one — the sidecars are a gitignored download that
  only the four `build` jobs performed — so every run printed

  ```
  MISSED a substituted engine (§39) — the sidecar is not present, cannot test
  ```

  and the script exits 1 on any `MISSED`. **The release path could not produce a
  green run at all**, on any commit, and nothing said so: the last *successful*
  run predates this test.
- **Reproduced before fixing.** Hiding the sidecar locally reproduced the exact
  `MISSED` line and exit 1; restoring it (lock check green) made the full proof
  pass, 10 assertions caught. The fix is therefore aimed at the observed failure,
  not at a guess about it.
- **The fix.** `Verify` now caches and fetches the build inputs before the proof,
  and the two steps are ordered **after `pnpm install`** — `prebuild.mjs` imports
  `adm-zip`, `glob`, `https-proxy-agent` and `tar` at module scope, so placed
  earlier it fails with `Cannot find module`, which `continue-on-error` would
  then have rendered identical to the missing-sidecar case this step exists to
  repair.
- **Rule kept.** *A guard that cannot run is not a green guard — and a test that
  skips when its input is absent is a check that cannot fail.* The §39 branch
  already reported `MISSED` rather than skipping, which is why the defect was
  visible at all; the missing half was giving it the input.

**A second CI gap, found the same way: the suite CI ran was not the suite.**

- **What broke.** `sysopt.rs` quoted a log line a student actually saw, indented
  four spaces:

  ```
  ///     Failed to compensate proxy apply failure (… lock preferences) with direct mode.
  ```

  Rustdoc reads a four-space-indented block as Rust, tried to compile it as an
  expression, and failed on the `…` character. The crate's doc-tests therefore
  did not compile **at all**.
- **Why nothing caught it.** CI runs `cargo test --all-targets`, which excludes
  doc-tests. That is cargo's documented behaviour, not a mistake in the line —
  but it meant a broken doc-test could sit in a green tree indefinitely, and this
  one did. The 2026-10-26 entry above claimed the suite "Verified"; what was
  actually run was `--lib` and `--all-targets`, and neither reaches a doc-test.
  The claim was true about what it ran and misleading about what it covered.
- **The fix.** The quote is now a fenced `text` block, so rustdoc renders it and
  does not compile it. `cargo test --doc` is green.
- **The guard.** `Doc-tests` is a new linux-only step in `build (linux)`, next to
  clippy and `cargo fmt --check`. Without it the fix is a one-off: the next
  indented quote in any doc comment reintroduces the same failure silently.
- **Rule kept.** *A suite is only as complete as the command that runs it.*
  `--all-targets` reads like "everything"; it excludes doc-tests, and the gap
  between a flag's name and its behaviour is where this defect lived.

## 3.3.3 — THE WINDOWS TLS FIX SHIPS, AND THE BUILD BECOMES REPRODUCIBLE (2026-10-26, release)

- **What went out.** The `chrysalis::hub` TLS fix from 2026-10-18, which sat in the
  tree labelled *unreleased* for eight days and three commits. The student it was
  written for was still affected; the fix was correct and never shipped. That gap
  is the one this entry exists to name: work is not done when it is in `main`.
- **Proven before tagging, not after.** Both live-hub tests pass on 2026-10-26 —
  the bundled-roots fallback verifies `networkingguides.jadedns.uk/api/health`,
  and the platform-store path does too, so the probe is not proving a tautology.
  A **Windows** machine was still not available: that this fixes *the reporter's*
  specific machine remains structural reasoning, not an observation.
- **Build inputs are now data.** The mihomo engine, the service bundle and the
  four geo databases are pinned by sha256 in `server/data/sidecar.lock.json`;
  `prebuild.mjs` takes the version *from the lock* rather than from
  `releases/latest`. The four databases are pinned by immutable release-asset ID,
  because `meta-rules-dat` publishes only a moving `latest` tag — observed live
  when `Country.mmdb` changed between two runs minutes apart.
- **The alpha engine is vendored.** `tauri.conf.json` requires
  `sidecar/verge-mihomo-alpha` in `externalBin`, and upstream deletes old alphas,
  so its URL is not stable. It is committed and hash-verified. Before this the
  client would not compile at all with a cold cache.
- **Rule kept.** A build that cannot be reproduced from a cold cache is a build
  that has never been reproduced. Two of the three inputs here were only
  discoverable by clearing the cache and trying, which is why the failure was
  invisible for as long as it was.

## THE GUARDS THEMSELVES HAD FOUR DEFECTS, AND ONE OF THEM WAS BLIND (2026-10-26, unreleased)

A run of the full check suite from a cold tree found no defect in the product and
four in the things that check the product. Recorded together because they share a
shape: **a check that reads correct and does not do what its comment says.**

- **`cargo clippy -- -D warnings` failed on two lints, so the gate could not
  pass.** `logging_error!` expanded to a bare `if let` statement with a trailing
  semicolon, which is rejected in expression position
  (`semicolon_in_expressions_from_non_local_macros`) — the macro's only use there
  was a `match` arm. And `AtomicU64::fetch_update` is deprecated in favour of
  `try_update`. The macro now expands to a block, which is correct in both
  positions; the atomic uses a CAS loop, because `try_update` is newer than the
  crate's `rust-version = "1.95"` floor and the loop compiles on both.
  *Rule:* a macro used as an expression must expand to a block. A `-D warnings`
  gate is only a gate if it has been run against the toolchain CI actually uses.
- **`test-contract-guard.sh` judged its own patch step by the wrong status.**
  Both helpers ran `python3 … <<PY` and then tested `[ $? -ne 0 ]` — but `$?` at
  that point was the heredoc **assignment**, not the patch, so a patch that
  silently failed to apply was reported as caught. It now captures the status
  immediately.
- **The same script's restore check could pass on files it never checked.** The
  fingerprint was `grep "  $f\$"`, which treated the path as a regex (dots
  match anything) and reported OK for an unmatched file; there was also a dead
  `want=` line whose value was computed and never used. It now snapshots the
  files to a temp directory *before* touching them and compares with `cmp`, so a
  file that was not snapshotted fails loudly instead of passing. **Observed
  failing**: skipping one restore produced three `BAD` lines, where the old code
  produced one.
- **`check-consistency.sh` §7 declared `TRIAGED_BASIS` — the documented,
  per-path list of files whose older version is correct as written — and never
  applied it.** The filter was `grep -vE "$TRIAGED_BASIS"`, which is an Extended
  regex, so `\.` matched any character and the anchors behaved as alternations of
  substrings. It did not crash; it silently did not exclude what the comment above
  it says it excludes. Replaced with an exact-path list and `grep -vF`, plus the
  container-directory prefixes as a regex. The report is unchanged on this tree,
  which is the point: the list is the mechanism, and it was inert.
- **Nothing checked `cargo fmt`.** `client/rustfmt.toml` has been the style since
  the fork and no workflow ran it, so 82 files were unformatted. All were
  formatted here and a `cargo fmt --check` step was added next to clippy.
  *Rule:* formatting is a function of the toolchain and must be bound to the same
  toolchain, or it drifts into a commit nobody can review.
- **`prebuild` did not restore the executable bit on a sidecar that already
  matched its pin.** The chmod lived at the bottom of the download path only, so
  every early return — "matches its pin, skipping download", "already exists
  (UNPINNED)", and the vendored path, which chmods *after* its return — left the
  file as it was. `verge-mihomo` was found with the pinned sha256 to the byte and
  mode 0644. The bytes were right, so the lock check passed; the file could not
  execute, so all five engine integration tests panicked with
  `PermissionDenied` and the two engine suites read as failures in a tree whose
  content was correct. Mode is not content, so the hash pin cannot cover it; it
  is now asserted on every path, by `ensureExecutable()`.
- **The engine tests' skip check tested `is_file()` and then `spawn`ed.** A
  present-but-0644 sidecar passed the check and panicked inside `start_engine`,
  blaming the test. Both suites now treat "not executable" as "not fetched",
  which prints the `SKIP` naming `prebuild.mjs` — observed skipping after
  `chmod 644`, and observed passing (5/5, 10.2s) after the bit was restored.
  *Rule:* a precondition a test relies on must be checked in the form the failure
  takes. `spawn` needs an executable, not a file.
- **No guard existed for the goja builtin trap.** `admin_console.pb.js` refused
  every release because it called `atob`, which PocketBase's goja does not
  define; the crash was caught and turned into `false` for every input. The fix
  was already committed but nothing prevented it recurring. §6(f) now fails on
  `atob`/`btoa`/`TextDecoder`/`TextEncoder`/`Buffer.*` in any hook, ignoring
  comments (the file explains the trap in prose at the call site). Observed
  failing against a reintroduced `atob(`. `STILL-OPEN.md` was corrected in the
  same change — it still described the fix as uncommitted.



- **What broke.** A 3.3.1 client failed activation with `invalid peer certificate:
  Expired`; the certificate had not expired. The response to the N4L block had never
  been finished — `hub_alias` was opt-in and empty, so every client was still
  pinned to the blocked hostname.
- **The fix.** The canonical hub moved; the legacy name is served, not redirected;
  the console, the heartbeat and the seeder agree on the new host. §32 turns the
  two-hostname rule into a guard.
- **Rule kept.** A defect whose mechanism cannot be observed from either end is
  recorded as *not established*, not as a theory that was convenient.

## ACTIVATION FAILED ON WINDOWS WITH "INVALID PEER CERTIFICATE: EXPIRED", ON EVERY ATTEMPT (2026-10-18, release 3.3.3)

- **What broke.** A Windows student could not activate, on either plan, on every
  attempt: `client error (Connect): invalid peer certificate: Expired` against a
  hub certificate issued that morning and valid until 2027-01-16. The log said
  `failed to verify TLS certificate: invalid peer certificate: Expired` four
  times — once per verification attempt.
- **What it was not.** The hub. Measured: `/api/health` returns 200, the leaf is
  valid, the served chain is complete (leaf → `YE1` → `Root YE` → `ISRG Root X2`
  → cross-signed by `ISRG Root X1`), and both TLS 1.2 and 1.3 verify against
  OpenSSL and Python on a machine with a current trust store.
- **The mechanism.** `chrysalis/activation.rs` built its own `reqwest::Client`, and a
  bare builder uses `rustls-platform-verifier`, which on Windows reads **only the
  Windows certificate store**. The chain's top anchor is `ISRG Root X2`, an ECDSA
  root that reaches Windows machines solely through root-certificate update
  servicing. `rustls` does not chase the certificate's AIA extension, so a machine
  without that root has no path to an anchor — and `webpki` reports that as
  `InvalidCertificate(Expired)`. The message accuses the hub's certificate of
  something that is false, which is why it read as a hub outage.
- **The fix.** One shared client in `chrysalis::hub`, used by activation, heartbeat
  and the update download: try the platform store, and on a **certificate** error
  only, retry with the compiled-in `webpki-roots` store, which ships with the
  binary and needs no OS update. The failure is logged with the store that
  refused, so the next support log names the cause instead of borrowing rustls's
  word for "no path to an anchor". §36 keeps a hand-built client out of the
  hub-facing modules.
- **The fix's own near-miss.** The bundled-roots client first used
  `rustls::ClientConfig::builder()`, which **panics** unless exactly one crypto
  provider feature is enabled — this crate enables only `ring`. A live test
  caught it; without network, `both_clients_build_without_panicking` now catches
  it. The path that exists to rescue a broken machine would have crashed the
  screen it was meant to fix.
- **Proven, not assumed.** `the_bundled_roots_verify_the_live_hub` fetches the
  real hub through the fallback and passes; the platform path does too on a
  machine with a current store. **Unverified:** that this is the specific
  reporter's mechanism — no Windows machine was available, so the chain of
  inference is structural. The observation that would settle it is the absence of
  `ISRG Root X2` in that machine's root store.
- **Rule kept.** A policy copied into several places drifts, and the copy that
  drifts is the one nobody re-read. Three hub clients had diverged on the only
  setting that matters; `utils::network` had the fallback and none of the others
  did.

## 3.3.1 SHIPPED, AND THE THREE THINGS THAT STOPPED IT (2026-10-17, release)

- **What broke.** No defect in the shipped build; three defects in the road to it
  (a cache that blocked the release job among them).
- **Rule kept.** CI must be *able* to fail loudly before a release means anything.

## A REPO-WIDE SCAN: A RETRY THAT NEVER RETRIED, AND THREE CROSS-LANGUAGE GAPS (2026-10)

- **What broke.** One real defect (a retry wrapper that could never retry) plus
  three checks that could not fail.
- **Rule kept.** Capability must be called, not awaited; an await on a non-promise
  discards the return value.

## THE FREE PLAN'S VERIFIER COULD NOT SEE THE FREE PLAN (2026-10, hub scripts)

- **What broke.** `verify-ss2022.sh` checked one retired UoT listener against a
  config the per-plan split had deleted, and had no concept of the free plan's
  listener — a dead free tier passed every check.
- **The fix.** The verifier now names each per-plan unit and pairs `eco.json` with
  `sing-box-uot-eco`; §31 asserts that pairing.
- **Rule kept.** A check that cannot fail, guarding the one pairing a student
  would notice.

## THE HUB HOSTNAME WAS UNREACHABLE ON A SCHOOL NETWORK, AND NOTHING COULD REPOINT IT (2026-10, hub + client)

- **What broke.** `HUB_URL` was compiled in, and the same hostname serves
  activation, heartbeat **and** `/updates/*` — so a network that refuses that name
  removes the ability to activate *and* the ability to download the fix.
- **The fix.** A hub alias (`HUB_ALIAS_DOMAIN`, 308 to the canonical domain) plus
  a client override (`contract::resolve_hub_url`) delivered through the heartbeat,
  the only channel that reaches an installed device without a release.
- **Rule kept.** A failure that prevents escaping the failure is the worst
  topology; a second delivery path is not redundancy, it is escape.

## A CONCURRENCY GUARD WAS REPORTED AS A REFUSAL ON A FINE MACHINE (2026-10, client)

- **What broke.** "Configuration validation is already running" was surfaced as a
  refusal, abandoning the connect it was in the middle of.
- **The fix.** `apply_tier` distinguishes "no verdict" from "rejected".
- **Rule kept.** A lock held is not a verdict on the thing it locks.

## THE macOS BUNDLE CARRIED AN ENTITLEMENT IT COULD NOT HONOUR (2026-10, client packaging)

- **What broke.** `com.apple.security.inherit` was true on a bundle without
  `app-sandbox`, and `application-groups` named a team the bundle does not belong to.
- **The fix.** The plist claims only entitlements the bundle owns; §30 guards it.
- **Rule kept.** An entitlement is a claim the OS enforces; a false one is a
  signing-time lie that surfaces at runtime.

## THE CREDENTIAL RECOVERY LEFT FIVE CLAIMS FALSE, AND ONE GUARD COULD NOT FAIL (2026-10-05, docs + a guard)

- **What broke.** A recovery pass left five world claims asserting state that no
  longer held, and a guard that reported OK while checking nothing.
- **Rule kept.** A guard that crashes or short-circuits reads exactly like a guard
  that passed. Prove it fails before keeping it.

## THE DOC SET WAS GREEN AND FRAGMENTED: TWO INDEXES, LYING TITLES, RETIRED MATERIAL (2026-10-05, docs)

- **What broke.** Two competing indexes, a `status: live` document announcing its
  own retirement, and retired material living in live folders — all green.
- **The fix.** One index ([`../README.md`](../README.md)), status as structure, and
  §28 to hold both.
- **Rule kept.** Status belongs to structure, not to a banner a document writes
  about itself.

## §8 WAS SILENTLY BROKEN, AND THE STALE-PATH SCAN NEVER LOOKED AT CODE (2026-10-05, guards)

- **What broke.** §8 scanned only `.md` files, so two code comments pointed at a
  moved document for a year. Widening it broke it silently: joining two generators
  with `+` raised `TypeError` and §8 reported OK while checking nothing.
- **Rule kept.** When you widen a guard's scope, re-prove that it can fail. See
  [`../reference/DOC-AUDIT.md`](../reference/DOC-AUDIT.md).

## THE DOCS DESCRIBED REMOVED MECHANISMS AS LIVE, AND TWO PROSE COPIES OF A CAP WERE WRONG (2026-10-05, docs + guards)

- **What broke.** Documents described removed mechanisms as current, and a guard
  *required* `README.md` to restate the tier caps — enforcing the duplicate it
  existed to prevent.
- **The fix.** The guard now asserts the negative: no cap string in `README.md`;
  the cap has one home backed by `state.toml`.

## A MACOS STUDENT WAS OFFERED NOTHING, AND NOTHING SAID WHY (2026-10-04, v3.2.27)

- **What broke.** The update path had no macOS payload, and the failure was silent.
- **Rule kept.** A missing remedy must say it is missing — see
  [`../operate/RECOVER-MACOS-UPDATE.md`](../operate/RECOVER-MACOS-UPDATE.md).

## THE FREE TIER'S ADVICE FIELDS COULD BREAK THE WHOLE HEARTBEAT, AND FOUR OTHER PRE-EMPTIVE FIXES (2026-10-04, v3.2.26)

- **What broke.** A malformed advice field could fail the entire heartbeat rather
  than the field, taking the paid path down with the free one.
- **Rule kept.** A degradation path must not be able to fail the path that pays.

## THE FREE TIER HAD NO ENFORCEMENT, AND THE BUSINESS PLAN READ AS IF IT DID (2026-10-04)

- **What broke.** The plan described enforcement that did not exist in the code.
- **Rule kept.** [`../business/17-not-built.md`](../business/17-not-built.md) is the
  anti-drift guard: anything not built is listed there.

## macOS SHIPPED A TERMINAL-ONLY REMEDY: A README THE STUDENT COULD NOT ACT ON (2026-10-04)

- **What broke.** The remedy for a macOS failure was a text file telling the
  student to run commands.
- **Rule kept.** A remedy a customer cannot act on is not a remedy.

## A NEW LOOKUP STATUS NAME LEFT REINSTALLING STUDENTS UNABLE TO RE-ENTER THEIR CODE (2026-10-03)

- **What broke.** A hub-side status name the client did not know left reinstalled
  students unable to re-enter their code.
- **Rule kept.** Every new status name is a wire contract: both sides must learn it
  in the same change, and the client's unknown-status default must be permissive.

## A CODE WAS BOUND TO A RE-DERIVED HARDWARE HASH, SO AN UPDATE COULD TELL A STUDENT THEIR OWN CODE BELONGED TO SOMEONE ELSE (2026-10-02)

- **What broke.** The `boundFp !== incomingFp` guard fired correctly — the device
  presented a different value, because a reinstall could not re-derive it.
- **The fix.** Device binding was **removed**, not repaired; the durable identity
  work that followed became [`client/docs/IDENTITY-MIGRATION.md`](../../client/docs/IDENTITY-MIGRATION.md).
- **Rule kept.** Never make a student's entitlement depend on a value you can only
  compute once.

## THE "CONNECTING" BUG — THE PROBE ASKED THE GROUP, WHICH ANSWERS FOR A MEMBER (2026-10-02)

- **What broke.** The readiness probe asked the *proxy group* for a delay; a group
  reports the delay of whichever member it selected, so a working tunnel could
  read as not ready, and vice versa.
- **Rule kept.** Probe the thing you are claiming about, not a handle that
  describes it.

## THE "CONNECTING" BUG CAME BACK A THIRD TIME, AND THE TEST PINNING IT WAS STALE (2026-10-02)

- **What broke.** The regression test still encoded the old probe's shape, so it
  passed against the defect it was written for.
- **Rule kept.** A test pinning a fix must be re-proved when the code it describes
  is rewritten.

## THE CODE WAS "ALREADY IN USE ON ANOTHER DEVICE" AFTER A REINSTALL, AND AUTO-SIGN-IN NEVER FIRED (2026-10-02)

- **What broke.** Reinstall produced the stale-binding refusal above, and the
  automatic sign-in path never ran.
- **Rule kept.** The recovery path for a refusal needs its own test; "the happy
  path is green" says nothing about the path a student actually takes.

## "THE UPDATE TO 3.2.18 IS NOT AN INSTALLER" — THE CLIENT REFUSED A GENUINE INSTALLER (2026-10-02)

- **What broke.** The client rejected a valid signed installer.
- **Rule kept.** An installer check must be loosened by evidence, and re-proved
  against a real signed artifact — not against a fixture.

## RECOVERY FROM A LOST SERVICE OWNER RESET THE WRONG PLATFORM'S PROXY (2026-10-01)

- **What broke.** A recovery routine keyed on the wrong platform and rescinded the
  wrong thing.
- **Rule kept.** A recovery is platform-specific; make the platform explicit at
  the call, never inferred.

## DEVICE RECOGNITION WORKED, AND THE STUDENT WAS LEFT ON THE CODE PROMPT FOR FIVE MINUTES (2026-10-01)

- **What broke.** Recognition succeeded but nothing advanced the UI.
- **Rule kept.** A successful background result must have a path to the surface.

## DEVICE IDENTITY WAS NOT DURABLE — CODES "STOPPED BEING RECOGNISED", AND A REINSTALL LOST THEM (2026-10-01)

- **What broke.** The identity lived in the app config — the file an uninstall
  deletes — so a reinstall made the device a stranger to its own code.
- **The fix.** A machine-scoped stored identity, reused verbatim, with an
  app-config fallback that **reports that it does not survive** a reinstall.
- **Rule kept.** Never let the UI over-promise persistence a storage tier cannot
  deliver. Detail: [`DEVICE-IDENTITY.md`](DEVICE-IDENTITY.md).

## A GUARD THAT WAS CITED IN SIX DOCUMENTS DID NOT EXIST (2026-10-01)

- **What broke.** `activation_contract_test` was named in six live documents and
  two code comments as pinning the 403/409 refusal contract. It did not exist.
- **The fix.** `client/src-tauri/tests/activation_contract.rs` now reads the hook
  source and asserts the literal codes and messages the client classifies on, and
  a meta-guard makes the claim self-checking.
- **Rule kept.** A guard described in prose but absent is worse than no guard: it
  stops anyone from checking.

## THE WINDOWS INSTALLER WAS NEVER SIGNED: TWO DEFECTS IN ONE STEP (2026-10-01)

- **What broke.** The signing step silently did nothing; the installer shipped
  unsigned.
- **Rule kept.** A signing step must be shown to change its input, or it is a
  comment.

## NO WINDOWS CLIENT COULD UPDATE: THE HUB SERVED THE RAW BINARY, NOT THE INSTALLER (2026-10-01)

- **What broke.** The Tauri updater executes **any** PE as an installer, so the hub
  must publish the NSIS installer for Windows — it published the raw `.exe`.
- **Rule kept.** Two-sided contracts are asserted as *agreement*, not per side. The
  ordered recovery is [`../operate/RECOVER-WINDOWS-UPDATE.md`](../operate/RECOVER-WINDOWS-UPDATE.md).

## THE BUTTON SAT ON "CONNECTING" WHILE THE TUNNEL WAS CARRYING TRAFFIC (2026-10-01)

- **What broke.** The egress check judged the tunnel on **one** 3 s round trip and
  classified `delays.values().any(|&d| d > 0)` — accepting mihomo's failure and
  timeout sentinels as measurements, and flipping a working tunnel back to
  "connecting" on a single transient miss.
- **The fix.** A bounded retry (two attempts, 5 s each, 12 s shared deadline), one
  classifier (`delay_is_a_measurement`) mirroring the frontend's `classifyDelay`,
  a 1.5 s coalesced cache keyed to `core_started`/`core_stopped`, and a re-entrancy
  guard on the status poll.
- **Rule kept.** Two implementations of one rule are free to drift; the sentinel
  case must be one function, and every sentinel gets a test **shown to fail**.
- Detail: [`EGRESS-READINESS.md`](EGRESS-READINESS.md).

## THE APP RE-EXECUTED ITSELF INSTEAD OF UPDATING, AND SHOWED AN EDGE "FILE NOT FOUND" (2026-09-30)

- **What broke.** The app installed a copy of the *running* executable outside its
  install directory and relaunched that.
- **Rule kept.** An updater must install into the location the OS will launch from,
  and the check for that is `strings … | grep -c 'a/Locus/Locus'` returning `0`.

## THE WINDOWS INSTALLER ABORTED WITH AN EDGE "FILE NOT FOUND" DIALOG (2026-09-30)

- **What broke.** A raw Windows path was interpolated into build JSON, so the
  installer referenced a file that was never produced.
- **Rule kept.** Never interpolate a Windows path into a JSON build input (§13).

## THE UPDATE DOWNLOADED INTO RAM AND KILLED THE APP (2026-09-30)

- **What broke.** The updater buffered the whole payload in memory; on a large build
  it exhausted the process.
- **Rule kept.** The update path uses the streaming downloader (§12), and an update
  payload is never read into a buffer.

## THE GUARD THAT REFUSED EVERY RELEASE: goja HAS NO `atob` (2026-09-30)

- **What broke.** A guard written against a browser-style primitive did not exist in
  the PocketBase hook runtime and refused every release.
- **Rule kept.** Confirm the runtime's real capability before building on it.

## VOLATILE FACTS WERE ASSERTED AS PROPERTIES, AND NOTHING NOTICED (2026-09-29)

- **What broke.** A present-tense IP address and similar facts had gone stale
  silently.
- **The fix.** The claim classes and the dated register —
  [`../operate/CLAIMS.md`](../operate/CLAIMS.md); §10 fails a build that inlines one.

## UPDATES UNINSTALLABLE, AND "CONNECTED" WITH NO INTERNET (2026-09-29)

- **What broke.** A false `ready` was reported on a machine with no usable egress
  (the mirror image of the 2026-10-01 entry above).
- **Rule kept.** Both directions of the readiness judgement need a test: a false
  ready and a false not-ready fail the student differently.

## TERM-BASED ACCESS, RENEWAL, AND ONE CODE PER DEVICE (unreleased)

- **What broke.** Subscriptions had no term model; the code carried no
  materialised expiry.
- **The fix.** `term_days` on the code, materialised into `expires_at`, with
  renewal and an audit trail.
- **Not shipped as designed:** the one-code-per-device half was later removed. The
  design is [`../business/redesign/`](../business/redesign/00-README.md); the live
  model is [`DEVICE-IDENTITY.md`](DEVICE-IDENTITY.md).

## THE UPDATE COULD NOT BE INSTALLED: THE SIGNATURE WAS UNDECODABLE (2026-09-29)

- **What broke.** The signature was not the base64 of the whole `.sig` file.
- **Rule kept.** The wire format of a signature is a contract; §1b asserts it.

## EXPIRY INVISIBLE TO THE UI, AND THE UPDATE TOGGLE WIRED TO THE WRONG SETTING (2026-09-28)

- **What broke.** An expired code looked identical to a working one, and the update
  toggle wrote a setting nothing read.
- **Rule kept.** A setting with no reader is dead code wearing a switch.

## MIGRATED THE CIPHER STACK TO SHADOWSOCKS 2022 (2026-09-28)

- **What changed.** SS2022 replaced the legacy cipher stack.
- **Rule kept.** The cipher is defined once (§4); ten copies with nothing binding
  them is how the previous one drifted.

## A SUSPENSION THAT COULD NOT BE LIFTED, AND A SIGN-OUT THAT LOOKED LIKE ONE (2026-11-22, unreleased)

Reported as: *"the suspension feature does not work right and neither does the
kick-out. Suspending a device did not kick in until I tried signing out, where it
locked me onto the suspension page with no rescue other than wiping appdata and
going back to the activation page."* One symptom cluster, **four** independent
defects — and the last one is the rule that matters.

- **Sign-out inherited the suspension, and the kick-out page has no controls.**
  `store::clear_entitlement` removed the code, tier and expiry and left
  `chrysalis_suspended` (then `locus_suspended`) set. Signing out of a suspended device therefore produced
  `activated: false, suspended: true` — a pair that describes nothing, because a
  suspension is a statement about a *code* — and the gate rendered `SuspendedScreen`,
  which deliberately offers no sign-out, no retry and no alternative code (its remedy
  is a conversation with the middleman). The only exit was wiping the app's data.
  Fixed at the writer (`clear_entitlement` and `clear_device_state` both clear the
  flag), at the reader (`store::is_suspended` refuses the pair, so a config already
  written by an affected build cannot trap anyone), and at the gate (`gateScreen`
  checks `!activated` **before** `suspended`, pinned by `use-entitlement.test.ts`).
  *Sign-out and suspension are separate events and now separate code paths.*

- **A suspension could be set but never lifted.** Two stops in series:
  `handle_refusal` began with an unconditional `runtime::stop()`, and the heartbeat
  loop itself ended on any refusal (`Refused => break`). Together they switched off
  the one channel that could discover the operator undoing the suspension — so the
  student sat on a screen saying "you can connect again without restarting the app",
  and restarting was the only thing that worked. The loop now keeps beating after a
  refusal on `SUSPENDED_INTERVAL` (2 min, fixed rather than backoff, because the
  device's network is fine and its question is worth re-asking), and only the
  *destructive* refusal — the one that deletes the credential — stops it any more.
  `runtime::resume()` makes the re-arm idempotent for the device that was suspended
  when the app quit.

- **"Suspending did nothing" was unanswerable, by design.** The enforcement lives in
  hooks deployed to the box from `/root/server/`, not in this tree, and the hub has
  sent `enforcement_version` on every beat since the fix for exactly this reason —
  and nothing read it. A stale deployment and a console that never set the flag were
  the same non-event: the student was told nothing, and the operator was left
  comparing a file tree against a live server. The client now records the version and
  reports `HubEnforcement` in `chrysalis_status` (then `locus_status`); the Account page says, in the student's
  words, that the server is behind and which number to quote. It reports and never
  gates — refusing service over a slow deploy would be a worse defect than the one it
  reports.

- **A five-minute poll was the whole app's notion of "now".** The gate re-read on a
  timer and on two Tauri events. It now also re-reads on window focus, `pageshow`,
  `online`, and `visibilitychange`, through one hook (`use-entitlement.ts`) that the
  kick-out screen and the activation screen read instead of each issuing their own
  `chrysalisStatus()` (then `locusStatus()`). A failed read no longer clears a suspension — keeping what we have
  is the safe direction, since the other one silently re-admits a device an operator
  just kicked out.

- **Guards, each observed failing.** `a_suspension_without_a_code_is_not_a_suspension`
  and `clearing_the_entitlement_clears_the_suspension` (`store.rs`),
  `a_suspension_keeps_the_heartbeat_beating` (`runtime.rs`),
  `a_hub_that_never_answered_is_not_a_hub_that_is_behind` (`cmd/chrysalis.rs`), and
  `gateScreen`'s five cases (`use-entitlement.test.ts`). Each was reverted to the
  defective behaviour and confirmed red before the fix was restored.

- **Rule.** *A reversible state must be reachable from its own opposite.* The
  suspension screen's entire promise is "this is temporary and you do nothing"; every
  mechanism that could have made it permanent — a stopped heartbeat, a flag with no
  credential behind it, a five-minute window — had to be closed, or the promise was a
  lie told in the most convincing possible place.

- **Not verified.** No device was suspended against a live hub from this environment,
  so the end-to-end claim (suspend → tunnel down → unsuspend → restored in ≤2 min) is
  **structural**, not observed. `hooks-sync.sh --check` against the box is still the
  step that decides whether the live hub enforces any of it.

---

## A SUSPENDED CODE SAID NOTHING, AND THE UPDATER WAS DEAD CODE (2026-09-28, third round)

- **What broke.** Suspension was indistinguishable from a network failure, and the
  updater path was never reached.
- **Rule kept.** Every refusal state needs a distinct, actionable message.

## THE BUTTON STILL LIED, THE EXPIRY STILL DID NOTHING, AND THE CHECK CAME OUT (2026-09-28, second round)

- **What broke.** The connect state was rendered from a value that did not reflect
  the tunnel.
- **Rule kept.** Render connection state from one backend field, never from a
  frontend guess.

## SUBSCRIPTIONS NEVER EXPIRED, AND NOTHING TOLD THE STUDENT THEY WERE ABOUT TO (2026-09-28)

- **What broke.** Expiry existed in the schema and nowhere in the flow.
- **Rule kept.** A lifecycle state the UI cannot show does not exist for the user.

## FOUR HONESTY BUGS, AND THE SIDECAR THAT CAUSED TWO OF THEM (2026-09-27)

- **What broke.** Four surfaces reported something other than what was true; a
  sidecar process caused two.
- **Rule kept.** The app reports what the engine *said*, not what it hoped.

## WINDOWS CI COULD NOT CHECK OUT THE REPO — 62 FILES WITH A COLON IN THE NAME (2026-09-27)

- **What broke.** Tracked filenames contained Windows-illegal characters, so a
  Windows runner could not check out the repo.
- **The fix.** §5 fails the build on a Windows-illegal tracked path.

## THE TRAFFIC DISPLAY WAS TOO THIN, AND "CONNECTED" COULD NOT BE TRUSTED (2026-09-27, 3.2.0)

- **What broke.** Both directions of the connection surface — traffic and status —
  were guesses.
- **Rule kept.** A status indicator is a claim; it must be traceable to a
  measurement.

## CONNECT DID NOTHING, AND THE APP NEVER ASKED FOR ELEVATION (2026-09-27)

- **What broke.** The connect path needed elevation and never requested it.
- **Rule kept.** Request elevation before the operation, not after it fails.

## THE APP NOW LOOKS LIKE LOCUS, NOT LIKE CLASH VERGE REV (2026-09-26; the product is `Chrysalis` from 2026-11-23)

- **What changed.** The rebrand: the shipping two-tab UI —
  [`../../client/docs/FRONTEND.md`](../../client/docs/FRONTEND.md).

## THE STUDENT'S REPORT: "THE APP IS NOT WORKING AND THE REBRANDING IS INCOMPLETE" (2026-09-26)

- **What broke.** A customer-visible list of failures, several of them rebranding
  leftovers.
- **Rule kept.** A customer report is a specification; work from it, not from the
  changelog.

## THE BLANK WINDOW, PART 2: THE LOADING OVERLAY COVERED THE ACTIVATION SCREEN (2026-09-26)

- **What broke.** A second, independent blank-window path: the overlay never
  dismissed.

## THE CLIENT RENDERED A BLANK WINDOW — ASSET URLS RESOLVED AGAINST THE PROTOCOL ROOT (2026-09-26)

- **What broke.** Relative asset URLs resolved against the protocol root, so the
  bundle loaded nothing.
- **Rule kept.** §16: no absolute `frontendDist` is compiled into the client.

## "LOCUS HAS NO LINUX ELEVATION PATH" WAS A CLAIM ABOUT THE RETIRED CLIENT, NOT THE FORK (2026-09-26; the product is `Chrysalis` from 2026-11-23)

- **What broke.** A limitation of the retired client was read as a constraint of
  the live one.
- **Rule kept.** Always ask *which* system a sentence is about before believing it
  ([`../operate/CLAIMS.md`](../operate/CLAIMS.md) §3).

## `/api/hiddify` HAD NEVER WORKED, AND ITS `all=1` LEAK WAS NEVER EXPLOITABLE (2026-09-25)

- **What broke.** An endpoint that never worked, with a suspected data leak that
  was not reachable.
- **Rule kept.** Distinguish "broken" from "exploitable" before spending an
  afternoon on either.

## RELEASE MACHINERY REMOVED, NOT REPAIRED (2026-09, current)

- **What changed.** Root `VERSION`, `bump.sh`, the syso scripts and
  `.github/workflows/build.yml` versioned the **retired** Wails client. They were
  deleted rather than fixed.
- **Rule kept.** The client has its own version sites and its own CI —
  [`../operate/RELEASING.md`](../operate/RELEASING.md),
  [`../operate/CI-CD.md`](../operate/CI-CD.md). Never re-add a root version file.

## RELEASE TAGGING — THE .syso WENT STALE AGAIN, AND THE GATE THAT KNEW (2026-09-20)

- **What broke.** A regenerated build resource was not re-committed before tagging.
- **Rule kept.** Generated artifacts that ship must be regenerated in the same
  change that invalidates them.

## CLIENT UPDATE — THE PORTABLE BINARY COULD NOT REPLACE ITSELF (2026-09-20)

- **What broke.** A running portable binary cannot overwrite itself on Windows.
- **Rule kept.** Self-update on Windows goes through an installer, not a file copy.

## CLIENT TUNNEL/RECOVERY — NORTON KILLS THE SOCKET; THREE STATE BUGS IT EXPOSED (2026-09-20)

- **What broke.** An antivirus killed the tunnel socket, and the state machine had
  no path back from it.
- **Rule kept.** Recovery must be reachable from every state the app can enter —
  including the ones only a third party can put it in.

## RELEASE TOOLING — VERSION DRIFT AND A PUBLISH THAT WROTE AN UNUSABLE ROW (2026-09-19, later pass)

- **What broke.** The tag and the version files disagreed, and a publish wrote a
  row no client could use.
- **Rule kept.** `pnpm release-version`, then commit, then tag — in that order;
  the tag must name the version being built.

## ELEVATION — "ELEVATED COPY DID NOT HAVE PERMISSION" ON EVERY CONNECT (2026-09-19)

- **What broke.** The elevated copy lost the setup it needed on the way up.
- **Rule kept.** An elevated child must be handed its state, not rediscover it.

## TIERS PAGE — STALE WARNING CONTRADICTED THE STRIKE DESIGN (2026-09-19)

- **What broke.** A warning in the console contradicted the shipped tier design.
- **Rule kept.** Console copy is documentation; it rots the same way.

## UDP-OVER-TCP WAS NEVER CONNECTED, AND THE .syso SHIPPED STALE (2026-09-19, later pass)

- **What broke.** `uot_port` on the hub and `server_port_uot` on the client — one
  value, two names, a silent no-op. UoT was dead fleet-wide while both sides were
  individually "correct".
- **Rule kept.** Frozen wire names (§2). Two sides agreeing on a value is asserted
  as agreement, never per side.

## TWO PUBLISHERS DESCRIBED update_config DIFFERENTLY (2026-09-19, later pass)

- **What broke.** Two publish scripts wrote `update_config` inconsistently, and one
  handed a Windows client a Linux binary.
- **Rule kept.** `download_*` → `update_*` is a frozen name (§1, §35); both writers
  are asserted to agree.

## CONSOLE RELEASES — AUTOMATIC ARTIFACT VERIFICATION (2026-09-19)

- **What broke.** The console trusted that a published artifact matched its row.
- **The fix.** The console verifies the artifact automatically before showing it as
  live.

## RELEASE PIPELINE — `manifest.json` WAS NEVER PRODUCED (2026-09-19)

- **What broke.** The release pipeline named a manifest it never wrote, so the
  updater had nothing to read.

## CLIENT UPDATE SYSTEM — BUILT END-TO-END + PB HIDDEN BREAKAGE (2026-09-19)

- **What broke.** The end-to-end update path exposed PocketBase breaking on fields
  it silently discarded.
- **Rule kept.** A hook writing a column that does not exist looks implemented and
  records nothing — the `unbound_at` / `unbind_reason` defect (§3).

## SECRETS WIRING & BACKUP VERIFICATION — TWO MORE BUGS (2026-09-19, later pass)

- **What broke.** Two defects in the secrets wiring and the backup verification that
  only a restore could reveal.
- **Rule kept.** A backup is verified by restoring it, not by writing it.

## BLANK-VPS DEPLOY — SEVEN BUGS FIXED (2026-09-19)

- **What broke.** A deploy to a blank box surfaced seven defects that a re-run over
  an existing box had hidden.
- **Rule kept.** A deploy procedure is proved on a blank box; skip-if-exists steps
  hide exactly the defects a fresh install has.

## THE LOG WAS TRIMMED: THE RETIRED CLIENT'S HISTORY IS ONE SECTION NOW (2026-10-05, docs)

- **What broke.** ~1,090 lines described a client that no longer ships, in a log a
  reader takes as the record of *this* product.
- **What was done.** The eleven pre-2026-08-17 entries were replaced by the durable
  rules they produced, which are stated where they are enforced. Nothing was
  deleted from git.
- **Rule kept.** A date is not enough of a label for "retired"; the folder is — the
  same rule [`../README.md`](../README.md) rule 1 applies to documents.

---

## The rules this log produced, in one place

Each is enforced somewhere in the tree rather than remembered:

| Rule | Enforced by |
|---|---|
| Agreement between two sides, not each side | §1, §24, §31, §32, §33, §34, §35 |
| A guard must be shown to fail | [`DEBUGGING-METHOD.md`](DEBUGGING-METHOD.md) |
| No volatile fact in a sentence | §10, [`../operate/CLAIMS.md`](../operate/CLAIMS.md) |
| No statement of a fact twice | §9, [`../STATE.md`](../STATE.md) |
| The code wins over the document | §8, [`../README.md`](../README.md) rule 2 |
| A remedy the customer can act on | [`../operate/RECOVER-WINDOWS-UPDATE.md`](../operate/RECOVER-WINDOWS-UPDATE.md), [`../operate/RECOVER-MACOS-UPDATE.md`](../operate/RECOVER-MACOS-UPDATE.md) |
| A committed fix is inert until redeployed | [`DEBUGGING-METHOD.md`](DEBUGGING-METHOD.md), [`../../AGENTS.md`](../../AGENTS.md) |
