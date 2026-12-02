# Claims — what this documentation is allowed to assert

```
audience:    all
status:      live
authoritative-for: how to write and verify any claim about the world or about the tree
verified-against: docs/state.toml
```

> **Read this before writing a fact into any document.** This project's
> documentation has a specific, recurring failure: a sentence states a value that
> is true when written and false a month later, phrased in the present tense as
> though it were a property of the code. A later agent reads it, believes it, and
> acts on it. This file exists so that class of sentence is written differently.

---

## 1. The failure this prevents

The domain is stable; the address behind it is not. An earlier `docs/STATE.md`
carried a present-tense "Live hub host" IP as the authoritative fact, and by
2026-09-29 the address it named **did not exist** — still asserted there, in a
code test and in a diagnostic script.

Nothing in that story is a logic error. Every document was correct when written.
The world moved, and **nothing in this repository notices.** That is the defect
class this file governs; the dated record is `../reference/FIXES.md`.

---

## 2. Two classes of claim

Every statement of fact in this repo is one of two kinds, and they must be written
differently because they fail differently.

### Class A — world claims

A claim about the deployed system, the network, or reality outside the tree. It
**cannot be proven by checking out the repository**, no matter how carefully it is
written.

Examples: the hub is reachable; the domain resolves; the database holds codes in
active use; a release is published; CI has actually run; the rolling
`build-preview` installer is current.

**Rules for a Class A claim:**

1. **Never present tense without a date.** Write *"as last verified on
   `<date>`"*, never *"the hub is online"*. The present tense is reserved for
   things that cannot change.
2. **One canonical home.** There is exactly one place each Class A claim lives —
   this file, §5. Everywhere else links here. Two copies of a world claim are two
   things that can disagree, and neither is the truth.
3. **Carry a re-verify command.** A claim nobody can check is a rumour. Each
   entry in §5 names the command that establishes it.
4. **An unverified claim is written as unverified.** If the last check failed or
   has never run, the document says so, in those words. "Probably fine" is not a
   status.
5. **Never identify a customer, and never write a count of them.** The rule is
   §4; the one-line version is *never bulk-delete `codes` or `code_events`*.

### Class B — derived claims

A claim provable from the tree by running something: the client version (the
manifests agree), the console path (the deploy script installs it there), the
domain (it is a constant in `setup.sh`), the cipher (it is defined in one place).

**Rule for a Class B claim: do not write it in prose at all.** It belongs in
[`docs/state.toml`](../state.toml), where `server/scripts/check-consistency.sh` §9
recomputes it and fails the build when it stops agreeing with the code.

This is the same move that already fixed the version number, and it generalises:
**you cannot have drifted from a value you never wrote down.** A Class B fact
written into a sentence is not documentation; it is a future stale sentence.

---

## 3. The decision procedure

Before writing a sentence that contains a fact:

```
Is the value different if the hub has moved, a release has been published,
or a day has passed?
│
├─ yes ──> Class A. Date it, prove it or mark it unverified, and put it
│          in CLAIMS.md §5. Link to it from where you were about to write it.
│
└─ no ───> Can you recompute it from this checkout, with a command?
           │
           ├─ yes ──> Class B. It goes in docs/state.toml, not in a sentence.
           │          If a checker does not yet cover it, add one.
           │
           └─ no ───> Then it is not a fact about this project. Either it is
                      Class A after all, or it is opinion and should read
                      like opinion.
```

The two failure modes to watch for, because both have happened here:

- **A travelling value written as a property.** An IP address, a customer count,
  a byte size, a test count. These are measurements of a moment dressed as
  attributes of a system. The IP case is documented in §1; `514 tests passed` in a
  live reference is the same error.
- **A constraint of a dead thing read as a constraint of the live one.** An
  archived client's limitation, a retired host's config, a removed module's
  behaviour. Always ask *which* system the sentence is about before believing it.

---

## 4. Customer data never enters the repository

**Decision (2026-09-29): the hub's live customer data is described by rule, never
by value.**

Earlier revisions recorded *"11 real `strike` activation codes for middleman
'Wanzhen', one already bound"*. It was removed for two independent reasons, either
of which is sufficient:

1. **It is a Class A claim that decays in a day.** The count is wrong the next time
   a code is sold. It was already wrong when read.
2. **It is customer-identifying.** This product's core design decision is that the
   hub stores no identity (`docs/business/redesign/01-identity-without-pii.md`).
   A distributor's name in a versioned, pushed repository contradicts that decision
   in the one place it is cheapest to avoid.

What replaces it, and what must be preserved, is the **operative rule**, which does
not decay:

> The hub holds paid codes in active use. **Never bulk-delete `codes` or
> `code_events` rows.** Revoke access with **Suspend** (reversible). Move a student
> to a new device with **Unbind**. Re-verify the current state before any schema
> change.

That form carries every bit of the warning and none of the rot. If you need the
live figure for an operational decision, read it from the console — do not write
it here.

---

## 5. The register of Class A claims

Every one of these is an assertion **by a person, about the world**. The date is the
last time it was actually checked, and `verify-live.sh` is the only thing permitted
to advance it. **If the check cannot reach the network, the date does not move and
the claim is not verified.**

> ### ⚠️ Every A-claim below is currently **falsified**, not merely unverified.
>
> **Recorded 2026-10-18.** The hub was taken down and is being redeployed from
> scratch with B2-backed backups. That does not make the entries below *stale* —
> stale means "true when written, may have moved". It makes them **false about the
> world**: A1 named a reachable endpoint and there is no endpoint; A10–A13 named
> observations on a specific box that no longer exists.
>
> **The dates and values below are kept deliberately, and must not be deleted or
> "refreshed".** A claim's history is the evidence that it was once true and how;
> erasing it is how a register becomes a wish list. What changes is the reading:
> **treat every row as unverified until `verify-live.sh` re-establishes it on the
> new box.** Do not advance a date during the redeploy — the redeploy is the event
> that *invalidates* these, not the event that re-verifies them.
>
> **Two claims are invalidated by 3.3.0 regardless of the redeploy**, and must be
> re-argued rather than re-run:
>
> - **A5** (a published release is installable end to end) — 3.3.0 rotated the
>   update signing key. Any client still carrying the previous key series cannot
>   verify a 3.3.0 payload, so those devices need a manual reinstall; whether a
>   *reinstalled* client then updates is a new question with a new answer, not a
>   re-check of the old one. [`RELEASE-RECOVERY.md`](RELEASE-RECOVERY.md) §4.
> - **A3** (the rolling `build-preview` release is current) — that release and its
>   136 assets were **deleted on 2026-10-18** to cut storage. The claim's subject
>   no longer exists. Either the release is recreated as part of the redeploy and
>   the claim is rewritten against the new one, or the claim is retired. It must
>   not sit here as "unverified" implying a check would settle it.
>
> **A4, A6, A7, A8 are unaffected by the redeploy** — they are observations about
> CI and about artifacts on real hardware, not about the hub. Their dates stand at
> what they measured (`5ebfc89`, `v3.2.12`, `a8b0acf`); they are stale, not false.

| # | Claim | Last verified | How to re-verify |
|---|---|---|---|
| A1 | The hub endpoint `https://networkingguides.jadedns.uk` resolves and answers `/api/health` | **verified 2026-11-19** | `server/scripts/verify-live.sh` — `A1 PASS`, `/api/health` returned 200 (`{"message":"API is healthy.","code":200}`). **Canonical name only:** this row used to name the retired `*.duckdns.org` host, which is still *served* (A16/A17) but is no longer the hub's name — `docs/state.toml` `[hub.domain]` is the one home for that value. |
| A2 | The hub holds paid codes in active use (count deliberately not recorded — §4) | **unverified** | sign in to the console at `/admin/`, Codes & Clients |
| A3 | The rolling `build-preview` release is current for the pushed commit | **verified 2026-10-18** for `002d806` (released 2026-10-18T06:32:42Z) — note this claim was **falsified on 2026-10-18 morning**: the release had been deleted to cut storage, and it exists again because the pipeline recreated it | `gh release view build-preview --json tagName,assets,createdAt`; `verify-live.sh` reported PASS |
| A4 | The client CI workflow has run and gone green for a given commit | **verified 2026-10-29** for tag `v3.3.4` (`77b7204`, run `40785489912`: `Verify`, all four builds, `Report`, `Release` all success) | `gh run list --workflow=client.yml`; `verify-live.sh` reported PASS. The `v3.3.2` tag run **failed twice first** — on artifact storage quota, not code; see `../operate/CI-CD.md` |
| A5 | A published release is installable by an existing client end to end | **unverified** — and on Windows it is now **reported failing**, not merely unverified: a beta reported the download stalling below 50% and closing the program on several devices (2026-11-23, `../reference/FIXES.md`) | needs real Windows/macOS hardware — see `../reference/STILL-OPEN.md`. **Re-check by:** running a real update on one device and reading `chrysalis_update_install_stage` plus the `[chrysalis] update …` lines from the config and log; the stage value says whether the hand-off was reached (`launched`) or not, which is the one thing the report could not say. **Deliberately not dated:** instrumentation changed what is knowable, not what is true — this row stays unverified until a device update completes. |
| A6 | The **Windows** NSIS installer completes on a clean machine — the setup runs interactively and installs Chrysalis | **verified 2026-09-30** for the `v3.2.12` installer (`installer-Locus_3.2.12_x64-setup.exe`) | opened the NSIS setup on real Windows and completed the install; Chrysalis installed. Re-check by running the setup on a clean machine and confirming the install finishes |
| A7 | The **installed Windows client stays installed** — it launches from `C:\Program Files\Chrysalis\`, serves its own bundled assets, and is not relaunched out of its install directory by its own updater | **unverified** — and was **falsified in the field** on 2026-09-30 (see the note) | install on Windows, let it take an advertised update, then launch from the Start Menu and confirm the window renders the app. Nothing in CI launches either artifact, which is why three green releases shipped this broken — see `../reference/FIXES.md`, 2026-09-30 (second entry) |
| A8 | The **shipped client resolves its own bundled assets at run time** — a build carries no CI-runner path, so an installed app on a machine without the runner's drive renders the app rather than `ERR_FILE_NOT_FOUND` | **verified 2026-09-30** for `a8b0acf` (CI run `36686775049`) | the built `locus-windows-amd64.exe` (the artefact name at the time) was read back from the run's artifacts and the Tauri context string now carries the relative `../dist` where the broken `5ebfc89` build carried `d:/a/Locus/Locus/client/dist`, the CI workspace path of the day. **The `Locus` in that path is a historical string, not a live identifier** — re-checking requires the pre-rename artefact, so the command reads `strings locus-windows-amd64.exe \| grep -c 'a/Locus/Locus'` (expect `0`) |
| A9 | The **macOS** update slot serves an installable `.app.tar.gz` — a macOS client is offered a payload its updater can apply | **unverified** — and was **falsified in the field** on 2026-10-05 for `3.2.26` (see the note) | `curl -s "https://networkingguides.duckdns.org/api/update?version=<prev>&platform=macos_arm"` must return `"url": …/locus-darwin-arm64.app.tar.gz`; and `curl -s …/updates/<v>/locus-darwin-arm64.app.tar.gz \| head -c2 \| od -An -tx1` must print `1f 8b` (gzip), not the Mach-O magic `cf fa ed fe`. Recovery: `RECOVER-MACOS-UPDATE.md` |
| A10 | **No live code carries `tier: "stealth"`** — the retired tier's row can be deleted without stranding a paying student | **verified 2026-10-29** | console → Codes & Clients → filter by tier; or `GET /api/collections/codes/records?filter=(tier='stealth')&perPage=1` with an admin token and read `totalItems`. A non-zero count means the disposition is "re-point, do not delete" — see `../business/04-tiers.md` §4.6. **Never** bulk-delete the rows either way. |
| A11 | The **live hub took the Free/Full merge** — port 8445 is capped at 100 Mbit, port 8444 is no longer shaped, and the retired service is stopped | **verified 2026-10-05** | read-only: `tc class show dev "$(ip -4 route show default \| awk '{print $5}' \| head -1)"` must show a `1:30` class at 100Mbit and **no** `1:20` class; `systemctl is-active shadowsocks-eco shadowsocks-strike` must be `active` and `systemctl is-enabled shadowsocks-stealth` must not report `enabled`. The tree is green either way — this is the box, not the repo. |
| A13 | **Free clients carry UDP** — the free plan's UoT listener answers on 8447 and the free tier rows advertise `uot_port` | **verified 2026-10-05** | after a `setup.sh` re-run: `ssh <hub> "systemctl is-active sing-box-uot-eco sing-box-uot-strike"` must both be `active`, `ufw status \| grep 8447` must show tcp+udp allowed, and `tc class show dev <iface>` must show a `1:20` class at 1mbit. Then activate a throwaway `free` code and confirm its heartbeat returns `server_config.uot_port: 8447` with `udp_relay: true`. The mechanism is a second instance of the paid path (which works), but "the second instance works" is not implied by "the first does". |
| A12 | A **paid code connects on the merged tier** — activation resolves `strike` and the heartbeat returns a `server_config` on 8445 with `udp_relay` true | **verified 2026-10-05** | activate a throwaway `strike` code (never a live student's) and inspect the `/api/activate` and `/api/heartbeat` responses; `server_config.server_port` must be 8445 and `udp_relay` must be `true`. This is the merge's central claim and it is the one thing that cannot be proven from the checkout. |
| A14 | The **3.3.0 release is published and signed with the current key** — CI built every platform, each asset carries a `.sig`, and the release is complete enough for the hub to fetch | **verified 2026-10-16** | `gh release view v3.3.0 --json assets` lists four platforms each with a `.sig` and a `manifest.json`; `gh run view 38830217320 --json jobs` shows `Verify`, all four `Build` jobs, `Report` and `Release` succeeded. Re-check with `gh release view v<current> --json assets`. This is the release the rotation made possible, not a property that persists. |
| A15 | A **124 MB `locus-linux-amd64` from the published release verifies against the new public key and is rejected by the retired one** — the rotation is live, not merely configured | **verified 2026-10-16** | download `locus-linux-amd64` (124,232,456 bytes) and its `.sig` for the current version, then `minisign -V -p <pubkey> -m …` must verify, and the same command against the retired key must fail. Command in `../../client/docs/SIGNING.md` §6. **Not** covered: that a client *installs* it — that is A5/A7. |
| A16 | **Both hub names present a currently-valid certificate and answer `/api/health`** — the canonical `networkingguides.jadedns.uk` *and* the legacy `networkingguides.duckdns.org` on which every pre-3.3.2 build is stranded | **verified 2026-11-27** (re-checked after the canonical certificate was issued; previously 2026-11-19) | for each name: `curl -sf https://<name>/api/health` → 200, and `openssl s_client -connect <name>:443 -servername <name> </dev/null 2>/dev/null \| openssl x509 -noout -enddate` → a future date. **`verify-live.sh` runs exactly this and reported PASS on 2026-10-18**: canonical cert to `Jan 16 2027`, legacy cert to `Jan 15 2027`, both `/api/health` 200. **Two names, because they fail independently** — on 2026-10-18 the canonical name had no cert at all before the change (TLS alert 80) while the legacy one was valid throughout, and the reported "Expired" named the *legacy* one from a network path this register cannot see. A certificate that is valid is valid **on the date checked**; it expires, so this row decays faster than any other here. **Re-measured 2026-11-07 on a host rebuilt from a blank slate:** both names answered `/api/health` 200, and both certificates reported `notAfter=Feb 5 00:51:57 2027 GMT` (canonical) and `Feb 5 00:51:59 2027 GMT` (legacy) — issued fresh by the rebuild, so the two no longer share the 2027-01-16/15 dates recorded above. | **Re-verified 2026-11-27, after the canonical name was given a certificate.** `verify-live.sh` → `A16 PASS — both hub names present a certificate and answer /api/health`. Per name: `networkingguides.jadedns.uk` cert to **Feb 25 2027**, `networkingguides.duckdns.org` cert to **Feb 25 2027**, both `/api/health` **200**. **The thing worth recording:** each certificate carries a SINGLE SAN, so putting the canonical name on the shared site block did not replace the legacy name's own certificate — that replacement is what would have stranded every pre-3.3.2 build, and swapping which name is canonical is exactly how this row's 'two names, because they fail independently' property could have been lost. Two hours before this, the canonical name presented **no TLS at all** (A32). Made durable in `modules/05-caddy.sh` (`CANONICAL_DOMAIN`, defaulted from `contract::HUB_URL`) and pinned by a `check-consistency.sh` guard that is shown to fail when the name is dropped. |
| A17 | **The previous hub name is served, not redirected** — it answers the full API surface from the same Caddy site block, so a pre-3.3.2 device can still activate, heartbeat and reach `/updates/` | **verified 2026-11-19** (re-checked after the app-layer refresh on 2026-11-18) | `grep -nE '^networkingguides\.jadedns\.uk, networkingguides\.duckdns\.org \{' /etc/caddy/Caddyfile` → one site block naming **both**, and `curl -s -o /dev/null -w '%{http_code}' -X POST https://networkingguides.duckdns.org/api/activate -d '{}'` → 400 (a handler answered), **not** 308. **`verify-live.sh` reported PASS on 2026-10-18** (legacy name answered `400` directly). A 3xx here means the alias block swallowed the legacy name, which strands the fleet on the next certificate renewal. **Re-measured 2026-11-07:** the Caddyfile has one site block addressed `networkingguides.jadedns.uk, networkingguides.duckdns.org {`, and `POST https://networkingguides.duckdns.org/api/activate -d '{}'` answered **400** directly (a handler, not a redirect). |
| A25 | **The committed bundle still decrypts, and its signing-key entry still matches the pubkey compiled into the client** — the two secrets checks a fresh clone can actually run before signing anything | **verified 2026-11-23** (on the maintainer's workstation, after the Locus→Chrysalis rename) | `CHRYSALIS_SECRETS_PASSPHRASE_FILE=<passphrase> bash server/scripts/secrets-decrypt.sh --check` → `[ok] … (12 variables, contents not printed)`, and `… ./server/scripts/chrysalis-key-extract.sh --check` → `[ok] the bundle's key (4DA9B48F39251CEF) matches the pubkey compiled into the client`. **Not covered:** that any host can decrypt with its own copy of the passphrase — that is per-host. The key ID must match `plugins.updater.pubkey` in `tauri.conf.json`; a mismatch means updates ship that no installed client accepts. |
| A34 | ~~**The 3.5.2 hooks and console are live and the override path is deployed but unused, and 3.5.2 has never been offered**~~ **(superseded by A36 — the override path was deployed but INERT; the helper that writes it never ran)** — `admin_console.pb.js` and `session_probe.pb.js` were the only two files behind the repo; both now match it, PocketBase restarted clean, and the served console is the build that carries `codes.override` | **VERIFIED 2026-11-28 12:31Z** — `deploy.sh` dry run: hooks 2 pending (`admin_console`, `session_probe`), rest unchanged; schema preflight `OK — 58 names checked`; real deploy: both updated, restart active, no hook errors; host `sha256` `6544498b3be9`/`5a20918aa769` equal the repo's; live console `index.html` names `index-B1Z0Xm2J.js` (200); `attention.list` and `dashboard` answer with the token (403 without); probe route answers the uniform `404` for an unknown code (oracle closed); `code_overrides` 0, `force_state='released'` 0, evictions 0, and no `code_events` row since the deploy; heartbeat `enforcement_version = 4` | **The live chain is still unobserved, deliberately.** No code was released, kicked, suspended or overridden against a device: the operator held the stopped-page observation (Tier B) rather than act on a live student's code. **3.5.2 is not offered**: `/api/release` reports `published:false` and `release-artifacts/manifest.json` still holds 3.5.1, so a 3.5.2 client cannot yet reach the field through the hub. Re-verify: `server/scripts/deploy.sh --check` (expect `all 10 hooks in sync`), `curl -s <hub>/api/release`, `sqlite3 -readonly <pb_data>/data.db "SELECT count(*) FROM code_overrides"`. |
| A40 | **The hub rewipe preserved the live database** — it was not a repeat of the 2026-11-27 blank-box window where the hub reported healthy while serving zero codes | **MEASURED 2026-11-29 (post-rewipe, read-only)** — `sqlite3 -readonly /opt/pocketbase/pb_data/data.db`: **19 codes**, **316 `code_events`**, and **3 `tier_configs`** (`free`, `strike`, `budget`); codes are distributed `strike` 17 / `free` 1 / `budget` 1. The additive S1 column is present and populated — `SELECT COUNT(*) FROM codes WHERE probe_support IS NOT NULL` → **19**, i.e. the column exists and carries `''` rather than NULL, which is the state the three-way console reading depends on. | **Not covered:** that those codes still *activate and heartbeat* end to end (that is A33's activation proof, re-run on 2026-11-27, not repeated here), and that the host's other services survived — see A39's gap list. A row count proves the data arrived, not that the box is whole. **Re-verify** with the same query, plus a real `POST /api/activate` on a throwaway code. |
| A39 | **After the hub rewipe, the deployed hooks and console are byte-identical to this checkout** — repo parity was re-measured against the rebuilt host, not assumed from the pre-rewipe deploy | **MEASURED 2026-11-29 (post-rewipe)** — `bash server/scripts/hooks-sync.sh --check` → all 10 hooks `✓` and `Hooks are in sync and the hub is serving`; `GET /api/release` 200, `POST /api/release-entitlement` 400 and `POST /api/code-lookup` 400 (answered by a hook), `GET /api/update?version=0.0.0&platform=linux` 204; the served `/admin/` names `index-9fqy-Z8M.js`, which is exactly the bundle `vite build` produced from this tree. **The host's SSH key changed and `known_hosts` was stale, not compromised:** live `SHA256:kU33iMYxr8JIV8i4T7CIXpi8JbbyPZRHoTeuqtAkRMw` (ed25519) on **both** names, replacing the previously pinned `SHA256:prb61PSzohDQTTF7UmDs8AAq4p48LHUsUBD8jMt6T14`; the new key was already trusted under the `duckdns.org` alias before this session, so it was re-established rather than blindly accepted. | **Not covered:** that the rewipe preserved the *database* and every host service (shadowsocks units, tc shaping, the UoT listeners, Caddy site blocks, certificates). This claim is hooks + console only; A11/A12/A13/A16/A17 are the box claims and none were re-run after the rewipe. **Re-verify** with `hooks-sync.sh --check`, `curl -s https://<hub>/admin/ \| grep -oE 'index-[A-Za-z0-9_-]+\.js'` against a fresh `vite build`, and the A11/A13 shell checks before treating the box as whole. |
| A38 | **S1 is live: the hub stores a client's probe capability, and the deployed console distinguishes supported / unsupported / unknown** | **VERIFIED 2026-11-29** — `codes` gained the additive text column `probe_support` (schema preflight clean; 1 column added, nothing else changed); hooks and console deployed, `deploy.sh --check` → all 10 hooks in sync. Live heartbeat probes on a real code: no `probe_capable` key → stored `''` → console tile "unknown · predates the flag"; `probe_capable:true` → `yes` → "supported"; `probe_capable:false` → `no` → "not supported". **Two clients are distinguishable in the deployed console.** `/api/update` still answers **204** with params (no release armed), after a seed-pb run that had re-armed a bogus `1.0.0` row (removed; the script now refuses to touch `update_config` without `SEED_UPDATE_CONFIG=1`). | **The fleet is not yet reporting.** Every build in the field predates the flag, so every existing client reads `unknown` until a new client build ships and beats once — that is the designed behaviour and the console says so. **Re-verify** with a heartbeat carrying `probe_capable` and `sqlite3 -readonly <db> "SELECT code, probe_support FROM codes WHERE probe_support!=''";`. |
| A37 | **The 2026-11-25 name move has now reached the deployed system completely, including the bundle key entry** — the hub's hooks and release fetcher run the repo's copy, and the Actions signing secret carries the new name | **VERIFIED 2026-11-29** — `deploy.sh --hooks` then `deploy.sh --check` → `all 10 hooks in sync`; the dual bootstrap header is present in the DEPLOYED `activation.pb.js` and `code_lookup.pb.js` (3 occurrences each); `hooks-sync.sh --fetch-service` → `fetch-release.py matches the repo`, host copy compiles, `GET /health` 200; `gh secret list` shows `CHRYSALIS_UPDATE_KEY` (created 2026-11-29) alongside the retired-later alias `LOCUS_UPDATE_KEY`, and the uploaded key's ID `4DA9B48F39251CEF` was confirmed byte-identical to `plugins.updater.pubkey` in `tauri.conf.json` BEFORE upload | **Bundle key entry — completed 2026-11-29:** the bundle was decrypted, `LOCUS_UPDATE_KEY_B64` renamed to `CHRYSALIS_UPDATE_KEY_B64`, and re-encrypted; `chrysalis-key-extract.sh --check` then re-derived the public half and confirmed ID `4DA9B48F39251CEF` still matches the compiled `plugins.updater.pubkey`. Both scripts now REFUSE the old spelling. **Re-verify** with `bash server/scripts/deploy.sh --check`, `bash server/scripts/hooks-sync.sh --fetch-service --dry-run`, `gh secret list`, and `CHRYSALIS_SECRETS_PASSPHRASE_FILE=<f> bash server/scripts/chrysalis-key-extract.sh --check`. |
| A36 | **The hub was live-tested on 2026-11-29: three defects were found and fixed, the hooks and console are now deployed, and the deployed state matches the repo** | **VERIFIED 2026-11-29** — `deploy.sh --check` after the work: all **10 hooks in sync**, schema preflight `58 names checked`; served console `index-CEvSpZHZ.js` equals a local build of the same tree. The defects: (1) `setIfPresent` asked `collection.fields.getByName`, which is `undefined` on PocketBase 0.22.21 (the property is `schema.getFieldByName`), so it wrote **nothing** and `codes.release` left `force_state`/`evict_requested_at` empty; (2) `if (!rec.get("first_seen_at"))` was always false because an empty date is a TRUTHY object in goja, so `first_seen_at` was set on 0 of 12 codes and the probe 404'd every caller; (3) an evicting release returned TWO JSON bodies because `ok()`'s already-serialised response was mutated. All three fixed and re-verified live; guards §72 and faithful stubs added. **A full sweep of every admin action the same day (43 assertions) then found two more of the same falsy-zero family** — `codes.generate(count:0)` minted a code, and a negative `expiring_within_days` listed everything while the comment claimed it was refused — both fixed and guarded by §73. | **This row supersedes A34's standing claim** (which was true on 2026-11-28 and then drifted). **Re-verify** with `bash server/scripts/deploy.sh --check` (expect `all 10 hooks in sync`) and the console hash comparison in `OPS.md`. **Not covered — the one remaining Tier B gap:** a real device obeying a released code. The hub's half is proven (403 carrying the `Account suspended —` sentence the client's classifier keys on); the device landing on the stopped page is still unobserved. Detail: `docs/business/redesign/implementation/09-live-test-2026-11-29.md`. |
| A35 | **Two hook changes and two stages of console work sit in the repo, not on the hub** — deploy parity measured, not assumed | **MEASURED 2026-11-29** — `deploy.sh --check` reported 2 hooks pending (`admin_console`, `session_probe`) and 8 `(unchanged)`, schema preflight `OK — 58 names checked`; per-hook `sha256` agreed with the repo for the 8, and a `diff` of the two drifted files showed ONLY the stage-2/3 comment corrections plus the R14 probe-entitlement fix, nothing else; served console `index-B1Z0Xm2J.js` against a fresh build of `index-CEvSpZHZ.js` | **The drift is the point, not a fault:** A34's record that both hooks matched the repo was true on 2026-11-28 and the repo has moved since. Re-verify with `bash server/scripts/deploy.sh --check` (expect `! N hook change(s) pending` until deployed, then all `(unchanged)`) and the console hash comparison in `OPS.md` → "Proving what runs is what is committed". What this claim does NOT say is that the deployed hooks are broken: the 8 in-sync files include the enforcement half (`heartbeat.pb.js`), and the 2 drifted ones differ only by the changes above. |
| A27 | **The code-override feature is deployed, the schema drift is repaired, and `update_config` is EMPTY** | **VERIFIED 2026-11-28** — read back over SSH: `codes` has 23 columns including all 8 the override and liveness axes need (`last_seen_at`, `first_seen_at`, `first_seen_fingerprint`, `suspended_reason`, `force_state`, `evict_requested_at`, `evict_reason`, `override_id`); `code_overrides` exists and is append-only; `code_overrides` row count 0; codes with an active override 0; `codes` row count unchanged at 11; a live `/api/heartbeat` now WRITES `last_seen_at` (it was silently discarded before); a live `codes.release {dry_run:true}` on a beaten code returns `observed_state: live`, `will_evict: true` | **`update_config` was deliberately emptied on 2026-11-28 by operator decision**, so `/api/update` answers `204` and no client is offered an update until a release is published. The prior row (version 3.5.2, four platform URLs, checksums and signatures) is preserved at `/root/update_config.backup-20261128-085329.json` on the hub. Provenance for the schema half: `deploy.sh --hooks` preflight now reports "OK — every field the hooks write exists in the live schema (58 names checked)", and that preflight REFUSES a deploy when drift exists. Re-verify with `server/scripts/check-hook-schema-drift.py` and `server/scripts/seed-override-schema.py --check`. |
| A28 | **The two deleted modules really were unreachable from the app** — `src/services/api.ts` and `src/utils/open-external-url.ts`. "Nothing imports it" is the claim that made `PROSE.md` stop citing them | **verified 2026-11-23** — `grep` for `from '@/services/api'`, `from '@/utils/open-external-url'`, `openExternalUrl` and `getIpInfo` across `src/`, `scripts/` and `tests/` returned **no import of either path** and no use of either export. `PROSE.md` had been citing `api.ts:221/228/224` as where three strings render, which is the shape of the defect: a Code cell that names a file nothing reaches reads as "a student can see this". After deletion the manifest regenerates to **0 dash cells** (from 72). | **Re-verify** by running `pnpm prose --check` — a dash in a Code cell means a string nothing consumes, and the guard is now known to be able to report one (it did, until these files went). |
| A26 | **The Locus→Chrysalis rename left seven classes of `locus` name in the tree deliberately, and each one's retirement is a decision, not a tidy-up** — the migration is *open*, not finished | **UNVERIFIED — recorded 2026-11-23, no alias has been retired** | `docs/reference/NAME-MIGRATION.md` §3.0 is the rule and §3.1–§3.8 are the rows; `check-consistency.sh` §53 asserts the rows against the tree in both directions (a retained name vanishing, and a retired one reappearing). **This row is the world claim the tree cannot make:** whether every deployed host has been re-provisioned decides when the class-A aliases (`LOCUS_SECRETS_PASSPHRASE*`, the old bootstrap header) may be dropped, and **no host was inspected to write it**. Re-verify by re-running `server/setup.sh` on the hub and confirming from its output that it read `CHRYSALIS_SECRETS_PASSPHRASE` (not the fallback) — that is the evidence the fallback has stopped being load-bearing. Until then the migration's own table records no retirement, and §53 fails if that table is removed. |
| A29 | ~~**The landing page is served at `locusvpn.jadedns.uk` and nowhere else, and it names only hosts that resolve**~~ **SUPERSEDED on 2026-11-25 by A30** — the DNS condition it recorded as unmet has since been met — so its canonical link, `og:image` and four download buttons all point at addresses that answer | **verified 2026-11-25** against the live hub | `curl -s https://locusvpn.jadedns.uk/` → 200; the page names exactly four hosts (`locusvpn.jadedns.uk`, the hub `networkingguides.duckdns.org`, `github.com`, and the JSON-LD `@schema.org` namespace) and **no other**; all four `data-download` URLs → 200; `/updates/` on the landing host → 404, confirming the block still cannot serve the hub's surfaces. **`chrysalisvpn.jadedns.uk` does NOT resolve** — `getent hosts` returns nothing — so the intended landing name is not yet the serving name, and the page is rendered for `locusvpn` accordingly. **This is why the served page's canonical is `locusvpn`:** rendering it for a host with no DNS produced a canonical link, an `og:image` and a `twitter:image` that all pointed somewhere dead, which no request on the page would ever have revealed. Re-verify with `verify-live.sh` or the commands above; when DNS for `chrysalisvpn` is cut over, re-render with `LANDING_DOMAIN=chrysalisvpn.jadedns.uk` and retire `[site.domain_legacy]`. |
| A30 | ~~**`chrysalisvpn.jadedns.uk` now resolves, so the landing page can be rendered for its intended host**~~ **CLOSED 2026-11-26 by A31** — the PAGE was still rendered for `locusvpn` at the time this was written | **partially verified 2026-11-25** (DNS only), from the maintainer's workstation | `getent hosts chrysalisvpn.jadedns.uk` returns an address (it returned nothing when A29 was recorded). **What this does NOT establish, and must not be read as:** that the hub serves the page on that name, that the canonical link / `og:image` / `twitter:image` / four download buttons on it point at addresses that answer, or that `LANDING_DOMAIN=chrysalisvpn.jadedns.uk` has been used to re-render and redeploy. Those need the A29 commands run against `https://chrysalisvpn.jadedns.uk/` — `curl -s -o /dev/null -w '%{http_code}'`, then a check that the four `data-download` URLs return 200 and that `/updates/` on that host still returns 404. Until then the SERVED page is still the `locusvpn` render, which is why `docs/state.toml` `[site.domain_legacy]` still has a non-empty value. |
| A31 | **The landing page is served at `chrysalisvpn.jadedns.uk`, the `locusvpn` alias is retired, and every download button points at a file that answers** — the cutover A29/A30 recorded as pending | **verified 2026-11-26 against the live hub**, measured ON the box (`--resolve <name>:443:127.0.0.1`), not from the maintainer's workstation | `curl -sk -o /dev/null -w '%{http_code}' https://chrysalisvpn.jadedns.uk/` → **200**, after `caddy` logged `certificate obtained successfully` for that identifier. The served page names exactly four hosts — `chrysalisvpn.jadedns.uk` (canonical, `og:url`, `og:image`, `twitter:image`, link targets — 5 refs), `networkingguides.jadedns.uk` (the four download buttons, 4 refs), `github.com`, `schema.org` — and no other. All four `data-download` URLs → **200** (`installer-Chrysalis_3.5.1_x64-setup.exe`, `chrysalis-linux-amd64`, `chrysalis-darwin-arm64.app.tar.gz`, `chrysalis-darwin-amd64.app.tar.gz`). `/updates/` on the landing host → **404**, so the block still cannot serve the hub's surfaces. `locusvpn.jadedns.uk` → **no service** (retired). **The measurement location is the claim's limit:** this workstation resolves these names to a `198.18.0.0/15` fake-IP range, so `curl` from here returns `000` for hosts that are serving — every statement above was therefore taken on the hub itself. **Not covered:** that a client on a school network can reach the name (that is A19's question), and that the ACME certificate renews — it expires 2027-02-05. |
| A18 | **Every support email is answered within 12 hours, not counting nighttime** — the promise the client's support block makes on the activation gate, the Connection screen and the Account page | **UNVERIFIED — recorded 2026-11-04, never checked** | This is a promise about the operator's behaviour, not a property of the tree, and **nothing in the code enforces or measures it**. There is no queue, no alert and no SLA tooling: these are emails to a mailbox. Re-verifying means auditing a period's inbound mail and confirming nothing exceeded the window, and stating which period. **The app asserts this sentence to every stuck student**, so if the promise lapses the sentence becomes false advertising rather than stale documentation — retire or amend the copy (`home.json` → `supportBlock.replyPromise`) in the same change that accepts the new reality. `check-consistency.sh` §41 only asserts the sentence still names a window; it cannot tell whether the window is honoured. |

| A19 | **The school network's resolver is what stops a fresh connection** — the hub's name does not resolve there, while an already-established tunnel keeps working because nothing new is looked up | **UNVERIFIED — reported 2026-11-06, never measured** | This is a claim about a **third party's DNS**, not about this repository, and it can differ per school and change without notice. The evidence that would settle it is one command from that network: `getent hosts <hub name>` (or `nslookup`) returning nothing, plus `curl -sf https://<hub name>/api/health` failing with a naming error rather than a reset. What was reported — works before arriving, works on a hotspot, works when the tunnel is carried across the switch — is *consistent* with DNS and equally consistent with a name-based block that only applies to new flows; the two are told apart only by the resolution attempt. **The client fix (a `Failure::Dns` classification with its own sentence, see `../reference/FIXES.md`) makes the cause visible; it does not make the hub reachable, and must not be recorded as having fixed this.** Re-verify with `server/scripts/verify-live.sh` from that network, which reports A1 — a PASS there would falsify this row. |
| A20 | **The Windows service installer needs a system runtime that this app does not ship** — the elevated helper is a prebuilt MSVC binary whose loader requires the Visual C++ runtime | **UNVERIFIED — reported 2026-11-06, the binary never inspected** | Reported from an unofficial Windows install: installing the Service showed `VCRUNTIME140.dll was not found`, and installing the Microsoft Visual C++ Redistributable fixed it. That the **passive** spawn in the Service-IPC crate discards the OS error is visible in the tree; whether *that* DLL is the missing import is not. Close it on a Windows host: `dumpbin /dependents clash-verge-service-install.exe` (from the pinned `clash-verge-service-ipc` v2.7.4 release) must list `VCRUNTIME140.dll`, and a VM without the redistributable must reproduce the dialog. **The v2.7.4 archive could not be downloaded from this checkout** (refused by policy), so no import table was read. Until closed, treat bundling or documenting the redistributable as an open decision, not a settled prerequisite. |
| A21 | **The hub's canonical name `networkingguides.jadedns.uk` is unreachable on the censored school network — blocked outright, not intermittently** | **reported by the operator 2026-11-06; hub-side `:8453` blocker cleared 2026-11-07; still never measured from that network** | Two observations, one per side of the claim. From an uncensored network: `curl -sf https://<hub>/api/health` → 200, `/api/activate` answers `400 Invalid code format` (a hook, not a filter), and 8443/8445 accept a connection in single-digit milliseconds — so the host and its ports are alive. From the school network the operator reports it blocked. **This rows in the consequence:** a device that has never enrolled has no path to the hub on that network, because `/api/activate` is the first call it makes and a Shadowsocks stream is the only transport that presents no name (`../reference/MAINTENANCE-TUNNEL.md` §11.1). **What this does NOT settle, and must not be read into it:** whether `hub:8453` (the bootstrap listener) is reachable there, and whether the appliance tolerates an opaque stream on it. Measured from an uncensored network on 2026-11-06, `:8453` **timed out while :8443 connected** — which was a fact about the hub's firewall or module deployment, NOT about the school, and was to be resolved by re-running `setup.sh` before the school question was asked again. **That re-run has now happened (2026-11-07) and `:8453` accepts a connection from an uncensored network**, so the 11-06 timeout is superseded: its cause was that `modules/09-activation-tunnel.sh` had never run at all (it `source`d a script ending in `exit 0`, so the module exited before installing anything — `../reference/FIXES.md`). `:18090` remains loopback-only, as designed. **This removes the hub-side blocker; it does NOT settle the school question below**, which still needs one measurement from that network. Re-verify A21 with one command from that network: `curl -sv --max-time 10 https://<hub>/api/health` — a reset after the ClientHello or a filter HTML body is the expected shape. **`verify-live.sh` running from that network would report `A1 FAIL`, which falsifies this row.** |

| A23 | **The hub's bootstrap listener on `:8453` accepts TCP from an ordinary connection and then RESETS the request, so it is not (or not only) the module's `ssserver` + path filter** | **measured 2026-11-09 from a residential connection** | `curl -v http://<hub>:8453/api/activate` → `Established connection`, the full request uploaded, then `Recv failure: Connection reset by peer`; `/api/health` on the same port behaved identically, and `/api/health` on 443 returned 200 in the same minute. An allowlisted path must be answered by the path filter, and a non-allowlisted one must be refused with an empty 403 — a reset is neither. **This does NOT contradict A21's 11-07 finding** that "`:8453` accepts a connection"; it refines it, because accepting is not serving. **Two causes it cannot separate:** (a) the process on 8453 is not this module's `ssserver` (the module has not been deployed since, or another listener holds the port), or (b) something upstream resets non-standard ports. **Settle it on the box:** `systemctl status chrysalis-activation-tunnel chrysalis-activation-forwarder` and `ss -lntp \| grep 8453`, plus a forwarder journal line reading `listening on 127.0.0.1:18090`. **Consequence if (a):** the client's fallback resets exactly as the direct path does, so a censored device has no route and the failure is indistinguishable from "nothing happened". Re-verify with the same `curl` after any `setup.sh` re-run. Detail: `../reference/MAINTENANCE-TUNNEL.md` §13.6. |

| A24 | **On the school network the appliance inspects plaintext and TLS and blocks by what it can READ, but it PASSES an opaque Shadowsocks stream on the same port. Both the maintenance tunnel (`:8443`) and the plan tunnel (`:8445`) therefore WORK from that network when the client dials the hub's bare address** | **measured from inside that network 2026-11-19** (client in `10.47.0.0/19`, resolver `macleans.school.nz`) | **The A/B that settles it, same host, same minute.** A plaintext `GET` to `:8443` and `:8445` returns `HTTP/1.1 503` whose body is the appliance's *"deemed unsuitable … category of high-risk"* page — and a `GET` to `:9443`, which nothing on the hub serves, returns no HTTP status at all. So the appliance **answers in place on the ports it has classified** and passes everything else through. **But an opaque SS stream on `:8443` is not classified as anything:** driving the app's own generated maintenance config (`ss` / `2022-blake3-aes-256-gcm` / `ECO_PASS` / the hub address on `:8443`) through the vendored `verge-mihomo` from that network, `GET http://127.0.0.1:18090/api/health` returned the filter's `403` (decrypted, path refused — correct) and `POST /api/activate` returned **`400`**, i.e. PocketBase's own invalid-code-format answer. **The same shape on the plan port:** the generated plan config on `:8445` with `STRIKE_PASS` carried `https://example.com` end to end, **`http=200`, 577 bytes**. **What this CORRECTS, and the correction is the point:** an earlier revision of this row asserted the appliance owned every served port and that no client-side transport could work there. **That was wrong, and it was wrong because it tested plaintext `GET`s and inferred the destination was blocked.** Plaintext is exactly what the appliance reads. The Shadowsocks stream carries no readable name or plaintext, so it passes on the very port whose plaintext is refused. **So the tunnels are not the problem on this network — the direct HTTPS path is**, which is precisely what "a raw-IP config in Clash Verge Rev connects" reports. **The remaining question is therefore a client defect, not a network one:** why the app fails to form the connection when an equivalent hand-built raw-address config succeeds. **Re-verify with:** the two engine runs above. Passing is `:8443` reaching the filter and `:8445` returning `200` for a real HTTPS URL; the plaintext-`GET` 503s are expected and are NOT evidence of a block. |

| A22 | **CI can build all four platforms, so a release is publishable** — the `Client` workflow's macOS jobs are picked up by a runner and produce `locus-darwin-amd64` and `locus-darwin-arm64`, and both launch on an OS the bundle promises to support | **verified 2026-11-08** (run 42435042635, v3.3.7) | **What was false, and why:** from 2026-11-07 both macOS jobs were cancelled with zero steps; recorded at the time as an account entitlement, it was the **macOS 14 retirement on 2026-11-02** (`actions/runner-images` #13518, #15226). **What was measured, on the run that published v3.3.7:** `Verify` green; all four `Build` jobs green on `ubuntu-24.04` / `windows-2022` / `macos-15-intel` / `macos-15`; `Release` green with **21 assets**, including both darwin binaries, both `.app.tar.gz` payloads and all four `.sig` files. `manifest.json` reads `3.3.7` with all four platforms carrying a signature. **And the thing the label change risked:** `LC_BUILD_VERSION` on the published artifacts is **minOS 11.0.0, SDK 15.5.0** on BOTH `locus-darwin-arm64` and `locus-darwin-amd64` — the macOS 15 image did not raise the floor above the `minimumSystemVersion: "11.0"` the bundle declares, so a Mac older than 15 is not locked out by the newer runner. Both darwin binaries verify against `chrysalis_update.pub`. **Re-verify with:** `gh run view <tag run> --json jobs` (all four `Build` jobs non-zero steps and `success`), then `gh release view v<version> --json assets` (21), then decode each darwin binary's `LC_BUILD_VERSION` sdk/minos. **Still not covered:** that a client *installs* the update (A5/A7), and that the `.dmg` opens on a real Mac (A9's note). **A defect this run exposed, now fixed:** the Intel slice could not execute the arm64-only `minisign` release zip — see `FIXES.md` 2026-11-08 and `check-consistency.sh` §46. **Re-verified 2026-12-02 (v3.6.3, run `46915909146`):** both macOS `Build` jobs ran with non-zero steps and succeeded on `macos-15-intel` / `macos-15`, `Release` published 30 assets, and `manifest.json` reads `3.6.3` with all four platforms signed. The Intel *slice* of this re-verification also exercised the fix for the separate "Intel binary carried no compiled-in key" defect (`FIXES.md`, 3.6.3) — the published `chrysalis-darwin-amd64` now contains both tunnel keys. **Not re-measured here:** `LC_BUILD_VERSION` minOS on the 3.6.3 darwin artifacts (no `otool` on the linux host that cut this release); the 2026-11-08 minOS 11.0.0 measurement above stands until re-run with `otool` on a Mac. |
| A33 | **The hub's live customer data was restored from B2 after the 2026-11-27 rebuild and existing codes still activate** — 11 codes, 228 `code_events`, 3 tier configs, all bound/unbound state as of the last pre-wipe hour | **verified 2026-11-27 against the live hub**, restored from `backups/data-20261127-070346.db.gz` | the row's tier passwords match the running `ssserver` configs byte for byte (`free`/8443, `strike`/8445, `budget`/8448); `POST /api/activate` on an **unbound** customer code → 200 with that tier's password, and on a **bound** one → 409 `already_in_use` (correct — the device binding survived); `smoke-test.sh` 29/29; release `3.5.2` fetched, signature-verified and published (`/api/release` → 200, `published:true`). **The window this closes:** the box was blank and `setup.sh` seeded a *new* empty DB, so for ~2 hours the hub reported healthy while serving zero codes (see `FIXES.md` 2026-11-27). **Not covered:** that any device installs 3.5.2 (A5), and that the hourly backup captures a *consistent* snapshot mid-write — it did here, but that is one observation. |
| A32 | **The hub was rebuilt from a blank VPS on 2026-11-27 and answers the whole surface again on the legacy name while the canonical name is down** — `networkingguides.jadedns.uk` and `chrysalisvpn.jadedns.uk` both resolve to the rebuilt host, but the canonical hub name presents **no certificate at all** (curl exit 35, no TLS), so the fleet is being served through `networkingguides.duckdns.org` alone | **verified 2026-11-27 from the maintainer's workstation** — `setup.sh` exit 0, `smoke-test.sh` **29 passed / 0 failed**, `/api/health` **200**, `/api/release` → `3.5.1` with four signed platforms, `/updates/3.5.1/chrysalis-linux-amd64` → **200 (125,155,112 bytes)**, `/admin/` → **200**, `POST /api/activate` for a free code → **200** with `server_port` 8443 and `uot_port` 8447, and the landing page on `chrysalisvpn.jadedns.uk` → **200** with `/updates/` there → **404**. **This SUPERSEDES the *measurement* in A16/A17/A31, not their intent:** A16 is **FALSE** for the canonical name as of this run (`verify-live.sh` → `A16 FAIL — canonical: no certificate presented`), A17 still PASSES, and A31's page/button properties were re-measured true on the new host. **Cause and open work:** the canonical name has no certificate because it is a `*.jadedns.uk` name and this box has no TLS for it yet; `DOMAIN` in `secrets.env.age` is still the duckdns name, which is what `setup.sh` deployed caddy for. **Not covered:** that any client *installs* 3.5.1 (that is A5), and that the canonical name is restored — it is not, and every device is on the legacy name until it is. **Re-check by:** `verify-live.sh` (A16 must read PASS for both names) after `DOMAIN` is moved and a canonical certificate is issued. |

> **A10–A13 were verified on 2026-10-05 by the deploy that shipped them, and the
> redeploy of 2026-10-18 makes them false again** — the box they measured is gone.
> Kept as history, per the note above. What each one measured, in one line each:
>
> - **A10** — `codes` held a single tier value, `strike`. **No `stealth` code was
>   ever minted**, so the retired tier stranded nobody.
> - **A11** — tc showed `1:10 @ 1Mbit`, `1:20 @ 1Mbit`, `1:30 @ 100Mbit`, three
>   matching filters, **no 8444 filter**; the stealth unit and config were deleted.
> - **A13** — both UoT listeners (`8446` strike, `8447` eco) were `active`,
>   `enabled`, listening on TCP+UDP, and each tier row advertised its own
>   `uot_port`.
> - **A12** — one throwaway code per plan activated through the *public*
>   `POST /api/activate`, response read back:
>
>   | Plan | tier | TCP | `udp_relay` | `uot_port` |
>   |---|---|---|---|---|
>   | Free | `free` | 8443 | `true` | **8447** |
>   | Full | `strike` | 8445 | `true` | **8446** |
>
>   Both codes were minted for the test and deleted afterwards (never a live code,
>   never a bulk delete — §4). This exercised code → checksum → lookup → activate
>   → tier-config resolution → per-plan `uot_port`. **It still does not prove** that
>   a client tunnels real game traffic at the shaped rate: the response is the hub's
>   promise, and no machine has played through it.
>
> **Two defects that deploy found, both invisible in the tree** — worth keeping
> because each is a guard that read as passing:
>
> 1. **The UoT units were created but never started.** `systemctl enable` acts at
>    the next boot, and rewriting a unit does not restart it, so both plans had no
>    UDP while every check said "created". `02-shadowsocks.sh` now starts and
>    asserts them.
> 2. **`04-tc.sh`'s verification was a false negative.** It grepped `tc filter
>    show` for `sport <port>`, but a u32 filter prints as a hex match
>    (`match 20fb0000/ffff0000`) — so it warned "filter not found" for all three
>    ports on a correctly shaped interface. It now decodes and asserts the class,
>    with the retired 8444 checked as a negative.

> **The per-claim detail that used to sit below the table, compressed.** Each one
> records *why* a claim was carried as unverified, because the reason is the
> testable part:
>
> - **A7 (Windows client cannot update).** Falsified in the field 2026-09-30: a
>   `3.2.13` client accepted `3.2.14`'s download and refused it — *"not an
>   installer (51741696 bytes)"*, exactly `locus-windows-amd64.exe`. The client's
>   guard was **correct**; the hub's `fetch-release.py` was resolving the raw PE
>   while CI correctly advertised the NSIS name. **No Windows client could update
>   at all.** Three checks passed throughout: CI's manifest guard (it greps the
>   workflow, not the hub), the fetch service's all-or-nothing check (all four
>   *wrong* files were present), and the hash cross-check — which hashed whichever
>   file the manifest named, so it agreed with itself by construction. Fixed on
>   the hub with a `check-consistency.sh` §1a guard and a `smoke-publish.sh` case
>   shown failing against the pre-fix code. **A7 itself remains unverified:** no
>   Windows machine has taken an update and relaunched from the Start Menu.
>   *An earlier revision blamed a stale `start_page` in `verge.yaml`; withdrawn
>   2026-09-30 — that user's config carried `start_page: /`, so the path could not
>   fire. The property is real; only the cause was wrong.*
> - **A8 (the installed app resolves its own assets).** Verified on the
>   **artifact**, not the run colour, because four consecutive green runs preceded
>   the bug: the binary from run `36686775049` was downloaded and its Tauri
>   context string read directly — broken builds carry
>   `d:/a/Locus/Locus/client/dist`, fixed ones carry `../dist`
>   (`grep -c 'a/Locus/Locus'` returns `0`). *An earlier revision also attributed
>   this symptom to the `start_page` misdiagnosis and to the updater re-executing
>   the client; both are ruled out by the report itself — the installer was run
>   fresh from the release page.*
> - **A6 (the NSIS installer completes).** Verified 2026-09-30 by running
>   `installer-Locus_3.2.12_x64-setup.exe` interactively on real Windows. It does
>   **not** settle A7 or A8's interactive end — completing an install and
>   surviving an update are different properties.
> - **Green still proves nothing on its own.** A8 was advanced by reading an
>   artifact; A4's green run was not. Do not generalise one artifact check into
>   "the pipeline is trustworthy" — the next platform-specific leak would need its
>   own read-back.

---

| A27 | **The code-override feature is deployed to the hub and dormant** — the schema columns and `code_overrides` exist, the four hooks are live, and **no code has been released, evicted or overridden** | **VERIFIED 2026-11-28** — read back over SSH: `codes` has `force_state`/`evict_requested_at`/`evict_reason`/`override_id`; `code_overrides` exists with `updateRule`/`deleteRule` empty (append-only); `code_overrides` row count 0; codes with `force_state='released'` or a non-empty `evict_requested_at` 0; `update_config` still version 3.5.2, `active=0` | The provenance is the deploy itself: `deploy.sh --hooks` reported all four hooks updated and PocketBase restarted clean, and a live `codes.release {dry_run:true}` returned the full consequence list. **The per-code liveness axis is still dark**: `last_seen_at`, `suspended_reason`, `first_seen_at` and `first_seen_fingerprint` are absent from the live `codes` schema, so `observed_state` reads `unknown` for every code and an eviction will never trigger until those columns exist. Re-verify by running `server/scripts/seed-override-schema.py --check` (expect "already present") and `sqlite3 data.db "SELECT count(*) FROM code_overrides"`. |

## 6. Where the stable identifiers live

The **only** stable identifier for the deployed system is the **domain** — a DNS
name the operator controls, which survives the box moving. The console is a path
under it (`/admin/`); the API is its root. The domain's value is a derived fact
and lives in [`../state.toml`](../state.toml), not in this sentence.

**An IP address is never one of them.** It is a Class A claim about a moment, and
it belongs in this file's register or nowhere. Writing one into a document, a test
fixture or a script is the exact defect §1 describes.

---

*Added 2026-09-29. When you change a rule here, that is a Class B change to this
file: it is enforced by `server/scripts/check-consistency.sh` §9 and §10.*
