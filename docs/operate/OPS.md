# Chrysalis Operations Manual

```
audience:    human-operator
status:      live
authoritative-for: day-to-day operation of the hub (health, backups, restore)
verified-against: server/scripts/, server/setup.sh
```

> Day-to-day management of the Chrysalis server.

---

## Quick Reference

```bash
export VPS="root@networkingguides.jadedns.uk"
export PB_API="https://networkingguides.jadedns.uk"
export PB_TOKEN="your-pocketbase-admin-token"
export ADMIN_TOKEN="your-admin-api-token"
```

> **Live hub (from 2026-09-19):** see [`../state.toml`](../state.toml) for the
> domain (the only stable identifier) and [`CLAIMS.md`](CLAIMS.md) §5 for whether
> it is up right now. **No address is written down, on purpose** — previous hosts
> were retired three times over, each while still recorded as fact, and the last
> address to be written down outlived the server. Resolve the domain instead
> ([`CLAIMS.md`](CLAIMS.md) §1 and §6). On a small box, watch memory: `free -m`
> and `systemctl status <svc> | grep Memory`.
>
> **Two names serve this hub.** `networkingguides.jadedns.uk` is canonical (since
> 2026-10-18, `[hub.domain]`); `networkingguides.duckdns.org` is the legacy name
> ([`hub.domain_legacy`](../state.toml)) and is **served, not redirected**, because
> every pre-3.3.2 client has it compiled in. `05-caddy.sh` puts both on one site
> block. **Do not remove the legacy block while an older build is in the field** —
> that device would be stranded at the activation gate with no path to an update.
> Both must hold a valid certificate; check them in pairs (A16/A17).

---

## Server Health

### All Services

```bash
ssh $VPS "systemctl is-active caddy pocketbase shadowsocks-eco shadowsocks-strike"
# On an upgraded box, confirm the retired tier is gone:
ssh $VPS "systemctl is-enabled shadowsocks-stealth 2>&1"   # expect: not-found / disabled
```

Expected output:
```
active
active
active
active
active
```

### Congestion Control

Both plans use **BBR** (Linux kernel built-in) — no kernel modules to maintain.

```bash
# Confirm BBR is the system default
ssh $VPS "sysctl net.ipv4.tcp_congestion_control"
```

### Traffic Shaping

```bash
# Check tc classes exist
ssh $VPS "tc -s class show dev \$(ip route show default | awk '\$5{print\$5;exit}')"

# Free/Eco class (1:10) should show traffic — 1 Mbps
# Full/Strike class (1:30) should show traffic — 100 Mbps
# Class 1:20 (retired Stealth) should NOT exist. If it does, the old
# tc-stealth-cap.service survived the merge — remove it (business/14-risks.md §14.8).
```

### Logs

```bash
# Shadowsocks per-tier
ssh $VPS "journalctl -u shadowsocks-eco -n 20 --no-pager"    # the free plan
ssh $VPS "journalctl -u shadowsocks-strike -n 20 --no-pager" # the paid plan

# PocketBase
ssh $VPS "journalctl -u pocketbase -n 20 --no-pager"

# Caddy access
ssh $VPS "tail -20 /var/log/caddy/access.log"

# Backup logs
ssh $VPS "tail -10 /var/log/myvpn-backup.log"
```

---

## User Management

Most day-to-day work happens in the **admin console** — see
[Admin Console](#admin-console-web-ui) below. Use that unless it is unavailable.

The commands here are the fallback path, kept because they still work when the
console is broken, and because they are what the console actually calls.

### Check activation codes

```bash
# Everything the console shows is available raw:
curl -s "$PB_API/api/collections/codes/records?skipTotal=1" \
  -H "Authorization: Bearer $PB_TOKEN" \
  | jq '.items[] | {code, tier, suspended, activated_at}'
```

### Suspend / reactivate a user

```bash
# In the console: find the code -> Suspend.
# By hand:
RECORD_ID=$(curl -s "$PB_API/api/collections/codes/records?filter=(code='RQ-ABCD-EFGH-JKMN-T')" \
  -H "Authorization: Bearer $PB_TOKEN" | jq -r '.items[0].id')

curl -X PATCH "$PB_API/api/collections/codes/records/$RECORD_ID" \
  -H "Authorization: Bearer $PB_TOKEN" -H "Content-Type: application/json" \
  -d '{"suspended": true}'
```

### Release a code (allow re-activation by a different student)

A code is **single-use** and not tied to a device: `codes.activated_at` is the
whole record of redemption. Releasing clears that stamp, so the code can be
handed to someone else.

> **You almost never need this to "move a student to a new laptop".** A code is
> not tied to a device, so a student who changes machine simply enters their code
> again and it restores their access. Releasing is for handing a code to a
> *different* student.
>
> Releasing does **not** touch the tier or the expiry, because it must not change
> what a code entitles its holder to.

```bash
# In the console: find the code -> Release.
# By hand (note: the token goes in the JSON BODY as `admin_token`, not a header):
curl -X POST "$PB_API/api/admin/unbind-code" \
  -H "Content-Type: application/json" \
  -d '{
    "admin_token": "'$ADMIN_TOKEN'",
    "code": "RQ-ABCD-EFGH-JKMN-T",
    "reason": "Re-issued to a different student"
  }'
```

### Generate new codes

```bash
# In the console: Codes & Clients -> Create codes.
#
# By hand, via the same API the console uses (recommended over the older
# generate_codes.sh, which needs a PocketBase JWT):
#
# PREFER `term_days` OVER `expires_at`. A term starts its clock at ACTIVATION,
# so a card does not decay while it waits to be sold; an absolute `expires_at`
# starts at MINT. 70 days ~= a 10-week school term, 30 ~= a month.
curl -s -X POST "$PB_API/api/admin/console" \
  -H "Content-Type: application/json" \
  -H "X-Admin-Token: $ADMIN_TOKEN" \
  -d '{"action":"codes.generate","tier":"strike","count":10,
       "term_days":70,"middleman":"Sarah","label":"Macleans Year 13"}' | jq .
```

### Renew a code after a payment

```bash
# The recurring job. Extends from the LATER of now and the current expiry, so
# paying early never loses days. Does NOT clear a suspension, move the device,
# or change the tier.
curl -s -X POST "$PB_API/api/admin/console" \
  -H "Content-Type: application/json" \
  -H "X-Admin-Token: $ADMIN_TOKEN" \
  -d '{"action":"codes.renew","code":"RQ-XXXX-XXXX-XXXX-C",
       "term_days":70,"price":"10","middleman":"Sarah"}' | jq .
# The response carries previous_expires_at and expires_at, so you can quote the
# exact before -> after to the middleman.
```

### The renewal worklist (who is due)

```bash
# Nothing prompts a renewal — the hub stores no identity, so it cannot know a
# payment is due. This IS the mechanism.
curl -s -X POST "$PB_API/api/admin/console" \
  -H "Content-Type: application/json" -H "X-Admin-Token: $ADMIN_TOKEN" \
  -d '{"action":"codes.list","expiring_within_days":7}' | jq \
  '.codes[] | {code, label, days_remaining, expires_at}'
# Sorted most-urgent first. Three kinds of code are excluded, each for a reason:
#   suspended  — cut off deliberately; renewing would ask you to undo your call
#   lapsed     — already lost access; needs a catch-up, not a reminder
#   unused     — nobody holds it, so there is nothing to renew and nothing to
#                collect. It carries a mint-time expiry and cannot lapse.
```

### A student moved to a new device — do nothing

Codes are not tied to a device. The student enters their code again on the new
machine and it restores their access; the hub reports "Already activated" and
returns the tier config. There is no action for you to take.

### Is this code in use?

```bash
# Which codes are redeemed, and when do they expire?
curl -s -X POST "$PB_API/api/admin/console" -H "Content-Type: application/json" \
  -H "X-Admin-Token: $ADMIN_TOKEN" \
  -d '{"action":"codes.list","status":"redeemed"}' | jq \
  '.codes[] | {code, label, activated_at, expires_at, days_remaining}'
```

### Admin API actions (reference)

Every console page is a POST to `/api/admin/console` with an `action`:

| Action | Purpose |
|---|---|
| `dashboard` | Counts, per-tier totals, recent activity, codes expiring within 30 days, and check-in attempts over their live window split by kind |
| **`attention.list`** | The Overview's four checks: `unservable_tier` (tier has no ACTIVE config row), `lapsed` (past expiry, not stopped), `shared` (signed out and not claimed again, with term left — see the note below), `no_label` (in use, no name). Returns counts plus up to 8 example rows each |

> **`shared` changed meaning on 2026-11-27 and the old reading is now wrong.**
> It used to be `release_count >= 2` while in term, read as "moving machines, or
> sharing this key?" — two readings it could not separate, because a second
> device was admitted silently and recorded nothing. A second device is now
> **refused** (`/api/activate` answers `409`), so a code in term cannot be in use
> anywhere else, and a careless holder leaves no trace at all. What the check can
> answer is "somebody signed out and has not come back": the code is free, still
> has term left, and is claimable by anyone holding the card. A move in progress
> claims it within minutes, so a code sitting here for days is the signal.
| `codes.list` | Search/filter codes (`query`, `tier`, `status`, `middleman`, **`expiring_within_days`**) |
| `codes.generate` | Create codes (`tier`, `count`, **`term_days`**, `expires_at`, `middleman`, `label`, `notes`) |
| **`codes.renew`** | **Extend a code's term after a payment** (`code`, `term_days` override, `price`, `middleman`) |
| **`codes.set-term`** | Set how long one purchase lasts, **without moving the expiry** (`code`, `term_days`) |
| **`codes.rebind`** | **Retired.** Codes are not tied to a device; returns `410`. Since 2026-11-27 a student moves machines by **signing out** on the old one — that is what admits the next activation (`/api/release-entitlement`, §API 5c) — and a code held elsewhere is refused with `409` |
| `codes.kick` | **Kick a student out**, with a reason they are shown (`code`, `reason` — required) |
| `codes.suspend` / `codes.unsuspend` | Toggle suspension without a student-facing reason |
| `codes.unbind` | Release a used code back to unused, so a different student can activate it (`code`, `reason`). **This is the operator's tool for a machine the student no longer has** (lost, stolen, dead disk): they cannot sign out on it, so nothing frees the code for them. It is not for moving a student to a new laptop they still have — that student signs out |
| `codes.expire` | Set or clear an **absolute** expiry (`code`, `expires_at`) |
| `codes.update` | Edit `middleman` / `label` / `notes` |
| `codes.history` | Per-code event trail |
| `codes.delete` / `codes.deleteBatch` | Remove one / many codes (**prefer suspend or unbind**) |
| `device.get` / `devices.list` | **Retired.** Codes are not tied to a device; both return `410` pointing at `codes.list` |
| `middlemen.list` | Distinct middleman labels and their code counts |
| **`middlemen.summary`** | Per middleman: stock by state, renewals and money collected in a window (`window_days`, default 30). Parses `price=`/`middleman=` out of `code_events.detail`; `collected_complete` is false when any renewal in the window had no price, in which case the console shows the figure as a floor (`≥`) rather than a total |
| `tiers.list` / `tiers.update` | Read / edit tier connection settings |
| `releases.get` / `releases.set` | Read the current release / turn it on or off |
| `releases.fetchLink` / `releases.publish` | Mint a one-shot fetch link / publish a fetched release |

> **`codes.kick` vs `codes.suspend`.** Both stop a device; they differ in what the
> student is told. `codes.kick` requires a `reason` and is the one to reach for —
> the sentence is displayed verbatim on the student's kick-out screen, so write it
> for them ("chargeback", "this key is on three devices"). `codes.suspend` is the
> quieter toggle for a bounce that needs no explanation, and leaves no reason on
> screen.
>
> Four things are worth knowing before using either:
>
> - **The cut-off is at the device's next heartbeat** — within about five minutes
>   while it is connected, and immediately if it is mid-beat. It is not
>   instantaneous, so do not press the button twice.
> - **The code is kept on their machine**, on purpose. `codes.unsuspend` restores
>   access with no re-entry and no restart. A kick-out is reversible; a **Release**
>   is not.
> - **Do not use `codes.kick` to move a student to a new laptop.** They re-enter
>   their own code and that restores their access; suspending them is a different
>   act with a different meaning.
> - **A suspended device still holds its credential on disk.** It cannot be used
>   (tunnel down, loop stopped), and a student sign-out still removes it — see
>   [`../reference/API.md`](../reference/API.md) §"Suspension is REVERSIBLE".

> **The term model.** A code carries a term (`term_days`) measured from
> **activation**, materialised into `expires_at` when a device activates, and
> extended by `codes.renew`. `expires_at` is still the single enforcement field
> and still an instant, so nothing downstream changed. Full detail:
> `docs/business/redesign/implementation/`.

> **Renewing does not clear a suspension, move the device, or change the tier.**
> Those are separate, separately-audited actions. And a renewal extends from the
> **later of now and the current expiry**, so paying early never loses days.

Auth: `X-Admin-Token` header **or** `admin_token` in the body.

---

## Deployment

### Deploy a New VPS

Deploying to a **blank** box is a tested path (validated 2026-09-19 on a fresh
Ubuntu 22.04, 1 vCPU / 512MB droplet). Work through these steps in order.

```bash
# 1. Copy server code (secrets.env.age is required — setup.sh auto-decrypts
#    it from a passphrase; without the passphrase it hard-fails).
scp -r server root@new-vps:/root/

# 2. Run setup. DNS must already point at this host or Caddy cannot get a
#    certificate; SKIP_DNS_CHECK=1 only skips the pre-flight, it does NOT
#    make TLS work. Setup is idempotent — safe to re-run.
ssh root@new-vps "apt-get install -y age"   # required for secret decryption
ssh root@new-vps "DOMAIN=networkingguides.jadedns.uk /root/server/setup.sh"

# 3. Only needed if step 2 ran before DNS resolved: re-issue the certificate.
ssh root@new-vps "systemctl restart caddy && journalctl -u caddy -n 30 --no-pager | grep -i 'certificate obtained'"

# 4. Verify (expect: 23 passed / 0 failed / 0 warnings)
ssh root@new-vps "DOMAIN=networkingguides.jadedns.uk bash /root/server/scripts/smoke-test.sh"

# 5. Seed activation codes — a fresh DB has an EMPTY codes collection, so
#    every activation fails until this is done. codes.json holds the RQ- set.
```

#### Blank-VPS gotchas (all previously caused failed deploys)

- **A hook newer than the schema breaks the DECISION, not just the column.**
  Measured 2026-11-27: the live `codes` collection had no `first_seen_at`, no
  `first_seen_fingerprint` and no `suspended_reason`, but the hooks wrote all
  three — so activation and Suspend/Unsuspend/Kick answered 500 while every test
  in the tree passed. `seed-pb.py` only adds missing columns when it runs, and a
  hub updated hook-by-hook can go months without it.

  The hooks are now written so this cannot cost a decision (`setIfPresent` —
  see [`../reference/FIXES.md`](../reference/FIXES.md), "the third report of the
  same defect"), but the schema should still be brought up to date, because the
  console reads those columns:
  ```bash
  ssh $VPS "cd /root/server && python3 scripts/seed-pb.py"
  ```
  It is **safe and non-destructive**: it only ever ADDs missing fields — never
  removes, retypes, or touches rows. It ends by printing
  `+ added column(s): ...`, and exits non-zero if it could not.
- **`/root/server/` is a stale staging copy.** `setup.sh` deploys hooks from
  `/root/server/pb_hooks/` (not from the repo), so after changing a hook you
  must update **both** the staging dir and the live dir, then restart
  PocketBase:
  ```bash
  scp server/pb_hooks/code_lookup.pb.js root@$VPS:/root/server/pb_hooks/
  ssh $VPS "cp /root/server/pb_hooks/code_lookup.pb.js /opt/pocketbase/pb_hooks/ \
            && chown pocketbase:pocketbase /opt/pocketbase/pb_hooks/code_lookup.pb.js \
            && systemctl restart pocketbase"
  ```
  Re-running `setup.sh` copies staging → live, so a stale staging dir silently
  **reverts** live hook fixes (this happened on 2026-09-19).
- **512MB droplets**: the memory guard allows them, but add swap. No module
  creates it; `00-env.sh` warns if it is missing.
- **PocketBase admin**: `06-pocketbase.sh` now creates the first admin via the
  CLI (`pocketbase admin create`) because PB 0.22 has **no API** for it. If you
  ever bootstrap by hand, use the CLI — `/api/collections/_superusers/records`
  returns 404 on 0.22.x.
- **Secrets**: `setup.sh` needs `age` installed *and* the passphrase in
  `CHRYSALIS_SECRETS_PASSPHRASE` (or `CHRYSALIS_SECRETS_PASSPHRASE_FILE`). Missing it
  aborts immediately (by design). There is no prompt — see
  [`SECRETS-MANAGEMENT.md`](SECRETS-MANAGEMENT.md).
- **SSH**: UFW allows 22/tcp plainly; brute-force protection is fail2ban
  (see below). **Do not** re-add `ufw limit 22/tcp` — 6 conns/30s breaks
  scripted deployment — and do not hand-inject limiter chains into
  `/etc/ufw/before.rules` (this locks SSH out entirely and needs console
  recovery). See FIXES.md 2026-09-19.
- **DNS/TLS**: confirm `dig +short networkingguides.jadedns.uk` returns this
  host's IP before expecting HTTPS.

### Verify SSH Protection (fail2ban)

```bash
ssh $VPS "fail2ban-client status sshd"
# Expect: log lines and a non-empty 'Journal matches'.
# Ban policy lives in /etc/fail2ban/jail.d/chrysalis-sshd.local
# (6 failures / 10m -> 1h ban, banaction=ufw).

# Unban an IP you locked out of by testing:
ssh $VPS "fail2ban-client set sshd unbanip 203.0.113.10"
```

### Disaster Recovery (Restore from B2 Backup)

```bash
B2_APPLICATION_KEY_ID=xxx \
B2_APPLICATION_KEY=xxx \
B2_BUCKET=my-vpn-backup-bucket \
DOMAIN=networkingguides.jadedns.uk \
ssh root@new-vps 'bash -s' < server/restore.sh
```

### Reload After Config Change

```bash
# Shadowsocks
ssh $VPS "systemctl restart shadowsocks-eco"
ssh $VPS "systemctl restart shadowsocks-strike"
ssh $VPS "systemctl restart shadowsocks-strike"

# Caddy
ssh $VPS "caddy fmt --overwrite /etc/caddy/Caddyfile && systemctl reload caddy"

# PocketBase (hook changes)
ssh $VPS "systemctl restart pocketbase"

# tc rules after reboot
ssh $VPS "systemctl restart tc-eco-cap tc-strike-cap"
```

### One-command deploy (`server/scripts/deploy.sh`)

`setup.sh` is the *blank-box* path. For routine changes to a running hub, use
**`server/scripts/deploy.sh`** — it does hooks + console + site + staging + verify
in one command, and it is **idempotent and diff-based** (unchanged hooks are not
uploaded, nothing is restarted unless something changed). It never writes a
record, so deploying code cannot withdraw a release or reset a rollout.

```bash
server/scripts/deploy.sh              # hooks + console + site + staging + verify
server/scripts/deploy.sh --check      # dry run, changes nothing
server/scripts/deploy.sh --hooks      # hooks only
server/scripts/deploy.sh --console    # console only
server/scripts/deploy.sh --site       # landing page only
```

What each step covers, and why:

| Step | Destination | Why |
|---|---|---|
| hooks | `/opt/pocketbase/pb_hooks/` | uploaded to `.new`, hash-verified, then `install -o pocketbase`. A NEW hook needs a restart to register, so it restarts. |
| console | `/var/www/admin/` | built, tarred, uploaded, extracted, and **served-verified** (`/admin/` must 200). |
| site | `/var/www/site/` | the public landing page. Rendered from the release manifest's `platforms` map (so its four download URLs name the version the hub actually serves), tarred, uploaded, and **served-verified** — including that `/updates/` is NOT reachable on the landing host. |
| staging | `/root/server/` | `setup.sh` deploys FROM here, not from the repo. Leaving it stale is how a re-run reverts hooks. |
| chrysalis-fetch | restart | it runs FROM the staging copy, so a changed script has no effect until the process is recycled. **On a box provisioned before the rename the unit is still `locus-fetch`** — `05-caddy.sh` writes the new name but a routine deploy does not re-run it. Check `systemctl list-units | grep fetch` before assuming which one exists; starting a unit that is not there reports `not-found` and looks like a broken service when nothing is wrong. |
| verify | — | health, `/api/update`, `/api/release`, heartbeat, hook-drift, and the landing page's four download links. |

**SSH access.** Key auth is installed; nothing prompts. `~/.ssh/config` defines a
`Host chrysalis-hub` alias (HostName = the hub domain, User root, IdentityFile the
deploy key in `.deploy/chrysalis_deploy` — passphrase-free, gitignored, in
`/root/.ssh/authorized_keys`):

```bash
ssh chrysalis-hub 'uptime'
```

`deploy.sh` probes for the `chrysalis-hub` alias and falls back to
`root@<domain>` if it is absent. A password fallback exists
(`scripts/vps-test/sshp.py`, reading `VPS_HOST`/`VPS_USER`/`VPS_PW` from
the environment, never the command line) for when the key is unavailable.
It has **no default host**: `VPS_HOST` is required (it falls back to `DOMAIN`,
then to the decrypted secrets bundle), because a hardcoded literal here once sent
the script at a stale address. With a bundle present, both are taken from it:

### Working on the live hub — techniques that work

The single VPS **is** production (no sandbox). Validate on the live host, staged
and reversible: read before write, and verify after every change. These
techniques were hard-won here.

### Proving what runs is what is committed (deploy parity)

A green suite against the tree plus a stale file on the hub is the failure this
project has had twice (a committed `release.pb.js` that was never copied, and a
corrected fetcher the hub never took). So parity is a command, not an assumption.

**Hooks and schema (read-only, changes nothing):**

```bash
bash server/scripts/deploy.sh --check
```

It prints `✓ <hook> (unchanged)` or `! <hook> would be updated` per file, plus
`OK — every field the hooks write exists in the live schema`. A non-empty
`! N hook change(s) pending` means the hub is running something else; the hooks
half of a deploy (`deploy.sh --hooks`) is what closes it, and that path restarts
PocketBase and verifies — "did it reload?" is not something an operator should
reason about.

**The same comparison by hand**, when you want one file's hash rather than the
script's summary:

```bash
for f in server/pb_hooks/*.pb.js; do
  b=$(basename "$f")
  r=$(sha256sum "$f" | cut -c1-16)
  d=$(ssh chrysalis-hub "sha256sum /opt/pocketbase/pb_hooks/$b 2>/dev/null | cut -c1-16")
  [ "$r" = "$d" ] && echo "in-sync $b" || echo "DRIFT   $b repo=$r hub=$d"
done
```

**The console** is not covered by `--check` (the build is slow), so it is two
commands — the served bundle's name against a fresh build's:

```bash
(cd server/console && ./node_modules/.bin/vite build)          # prints index-<hash>.js
curl -s https://<hub>/admin/ | grep -oE 'index-[A-Za-z0-9_-]+\.js'   # what is served
```

Equal names mean the served console was built from this tree. **Measured
2026-11-29:** 2 hooks pending (`admin_console`, `session_probe` — the stage-3
citation and probe fixes, not yet deployed) and 8 in sync; served
`index-B1Z0Xm2J.js` against a build of `index-CEvSpZHZ.js`, so the console is
stale by two stages of console work. Both are expected until a deploy runs, and
both are what the parity check is for.

**Arm a deadman switch before risky remote work.** Before any change that can
lock you out (firewall, SSH):
```bash
ssh "$VPS" "nohup bash -c 'sleep 120; ufw allow 22/tcp; ufw reload' >/dev/null 2>&1 &"
```
This cost a provider-console recovery to learn. **Do not** re-add `ufw limit
22/tcp` (see the blank-VPS gotchas above).

**SSH without `sshpass`** (`sshpass` is not installed): use an askpass helper.
Write it with a heredoc, not `printf` on one line — a password containing `%`
gets mangled otherwise.
```sh
cat > /tmp/askpass.sh <<'EOF'
#!/bin/sh
printf '%s\n' "$VPS_PW"
EOF
chmod 700 /tmp/askpass.sh
SSH_ASKPASS=/tmp/askpass.sh SSH_ASKPASS_REQUIRE=force setsid -w ssh \
  -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
  -o PreferredAuthentications=password -o PubkeyAuthentication=no \
  -o NumberOfPasswordPrompts=1 -o ConnectTimeout=10 -o LogLevel=ERROR \
  root@"$VPS" '<command>'
```

**Transferring files: base64 over SSH.** Reliable for scripts and small trees;
prefer it over a long inline `ssh "…"` with nested quoting, which failed
repeatedly here.
```sh
b64=$(base64 -w0 local_file)
ssh "$VPS" "base64 -d > /remote/path <<'B64'
$b64
B64"
```

**Prefer a script file over a long inline command.** Write the script locally,
base64 it, decode remotely, then `bash /tmp/script.sh`. For tarballs,
`cat f | ssh … 'cat > /tmp/x'`.

**VPS tooling gaps (all bit us):**
- **No `node`** — syntax-check `.pb.js` hooks locally with `node --check`.
- **No `yaml` module** in python3 — validate workflow YAML another way.
- `mkswap -q` is unsupported on this util-linux.
- `b2` CLI is **v5**: use `b2 file download b2://…` / `b2 file info b2://…`
  (`download-file-by-name` was removed and fails silently).

**Always confirm staging vs live hook equality before finishing** — a re-run of
`setup.sh` copies staging → live, so a stale staging dir silently reverts fixes:

```bash
for f in activation admin_console admin_unbind code_lookup heartbeat release update; do
  a=$(ssh "$VPS" "md5sum /opt/pocketbase/pb_hooks/$f.pb.js 2>/dev/null | cut -d' ' -f1")
  b=$(ssh "$VPS" "md5sum /root/server/pb_hooks/$f.pb.js 2>/dev/null | cut -d' ' -f1")
  [ "$a" = "$b" ] && echo "$f in sync" || echo "$f DRIFT"
done
```

---

## Admin Console (web UI)

**`https://networkingguides.jadedns.uk/admin/`** — the everyday way to run the
hub. Everything below that used to need SSH + Python + sqlite is a form now.

Sign in with the admin token (`ADMIN_API_TOKEN` from `/etc/environment`; on the
VPS it is also at `/root/.admin_api_token`). The token is held in browser
session storage only, is never baked into the served bundle, and is cleared
when you sign out or the session ends.

> Tip: bookmark `https://…/admin/?token=<token>` to sign in with one click. The
> token is stripped from the address bar immediately, but it *is* in a bookmark
> file — skip this if the machine is shared.

### What each page does

Four destinations, grouped by the job rather than by the collection.

| Page | What it is for |
|---|---|
| **Overview** | Whether anything needs attention, and the way in to each thing. Every count is a button that opens the Codes page already filtered to it. Below the counts, four checks over real data: codes on a tier the hub cannot serve, codes lapsed and NOT stopped, codes signed out and not claimed again with term left, and codes in use with no name recorded. |
| **Codes** | Find a code and act on it. Search matches the code, the student's **name** (`label`), notes and the middleman. Filters apply as you change them — there is no Apply button. One row shows the code, its state, who holds it, and days remaining; **Renew** is the row's primary action, and everything else (open, stop/reactivate, manual expiry, delete) is behind `⋯`. Detail opens as a panel beside the list, with separate **Detail / Actions / History / Danger** tabs. **Create codes** is a drawer. |
| **Distribution** | One row per middleman: how much stock they hold, how much is in term, how much is due within 7 days, and how many renewals and how much money was recorded through them in the chosen window (30 / 90 / 365 days). Free stock is a segment, not a separate page. |
| **Settings › Tiers** | Server hostname, port, method, active/UDP-relay flags and the hub address offered to that tier. One table; edit a row to change it. |
| **Settings › Releases** | Pull a build straight from its GitHub Release, verify it, and offer it (or stop offering it). |
| **Settings › Maintenance** | Add codes the hub is missing (`codes.import`), and mint a one-shot fetch link. |

There is also a **command palette** on `⌘K` / `Ctrl-K` (or `/`): type a code, a
student's name or a middleman and jump straight to it, or type a page name to go
there. It is the fastest route to "a student called, their name is X".

> **The "Used codes" page and the "Devices" page are gone.** A code is
> single-use and is not tied to a machine, so both listed the same rows
> `codes.list` already returns. Device lookups return HTTP 410 with an
> explanation, kept so an old runbook gets a sentence rather than a silent no-op.
> To see which codes are in use: **Codes → State → In term**.

### Common jobs

**Issue 20 codes to a middleman**
Codes → **Create codes** → Tier, How many = `20`, Term (days) = `70`,
Middleman = `Sarah`, Label = anything you find useful (ideally the student's
name) → **Create codes** → **Copy all** or **Download CSV**. The list is shown
once; it is the only time the console shows the batch as a set.

**Renew a code after a payment**
Find the code (or press `⌘K` and type the student's name) → **Renew** → pick the
purchased term → **read the before → after dates in the panel** → fill in Price
and Middleman if you know them → **Renew**. Write the new date down: the panel
shows the hub's own answer, not a prediction.

> **Record the price.** It is optional and it is the only thing that makes
> "how much did Sarah collect this month" answerable later — it cannot be
> reconstructed from memory. A renewal without it counts in Distribution's
> **Renewals** column but leaves **Collected** showing a dash.

**A student changed laptops**
Nothing to do — codes are not tied to a device. The student enters the same code
on the new machine and it restores their access. If you want to hand their code
to a *different* student instead, find it and **Release** it; the code returns to
*available*, and the release (with your reason) is recorded in its history.

**A student stopped paying**
**Suspend**. Their next heartbeat returns *Account suspended* and the app stops
working. **Reactivate** reverses it. Nothing is deleted.

**Publish an update**
See "Client Update System" below — fetching from GitHub and offering both happen
on the Releases page. Nothing is uploaded from your browser.

**Change a tier's port**
Tiers → edit → Save. Clients pick it up on their next heartbeat (≤5 min).

### Publishing an update from the console

1. Tag the release and let CI finish, so a GitHub Release exists for `v<version>`
   with all four raw binaries attached. The console **fetches from GitHub**; it
   never asks you to pick a file.
2. Releases → enter the version (e.g. `2.2.1`) → **Fetch & publish**.
   The hub downloads `chrysalis-linux-amd64`, the Windows installer
   `installer-Chrysalis_<version>_x64-setup.exe`,
   `chrysalis-darwin-amd64.app.tar.gz`, `chrysalis-darwin-arm64.app.tar.gz` and
   `manifest.json` **from the GitHub Release tagged `v2.2.1` itself** (for a
   release published before 2026-11-25 it fetches the `locus-*` equivalents,
   which it still resolves), verifies each file's format against
   the platform slot it belongs in (a Windows `.exe` in the Linux slot is
   refused; a raw PE in the Windows slot is refused too — the slot needs an
   installer) and records the hashes it computed. It also checks each filename
   against `manifest.json`, so the hub and CI cannot disagree about what is being
   served. The page then shows exactly what
   was verified — filename, size, detected format, SHA-256, and its signature.
   Do **not** use the `.zip` bundles: the updater replaces the app binary
   directly and cannot unpack a zip.
   A release missing any platform, or missing a signature for any platform, is
   refused — no partial publish is possible.
3. The release is now live — publishing **is** offering. There is no rollout
   step. Use **Stop offering** if you need to withdraw it.

**Fetching and offering are separate steps.** The fetch writes `update_config`
with the URLs, hashes and signatures, but activation is its own action. This is
not fussiness — the hub sends whatever URLs are in the row regardless of whether
the artifacts exist or are signed, so activating an un-fetched or unsigned
version sends the whole fleet to a 404 or to a download the updater will refuse.
Both the console and the hook check for it.

**Triggering a fetch without the console.** Releases → **New link** mints a
one-shot trigger URL. It is bound to one version, expires (15 minutes by
default), and can be used **exactly once** — a replay is refused, and so is a
tampered or expired link. That is what makes it safe to paste into a chat or a
CI job. Mint a fresh link for every run.

```bash
# The same thing by hand, with the admin token:
curl -X POST https://<domain>/api/admin/fetch-release \
  -H "X-Admin-Token: $TOKEN" -H 'Content-Type: application/json' \
  -d '{"version":"2.2.1"}'
```

The password of a tier is deliberately *not* editable in the console — changing
it instantly breaks every client already using that tier, so it stays a
deliberate, documented operation.

### If the console will not load

```bash
# Is the bundle present and being served?
ssh $VPS "ls /var/www/admin/index.html && curl -s -o /dev/null -w '%{http_code}\n' https://networkingguides.jadedns.uk/admin/"

# Redeploy it (builds locally, uploads, verifies)
server/scripts/deploy-console.sh

# Is the fetch service up? (only needed for releases)
ssh $VPS "systemctl status chrysalis-fetch --no-pager && curl -s http://127.0.0.1:8091/health"
# Older boxes: the unit is `locus-fetch` (renamed in the tree, not yet re-run).
# ssh $VPS "systemctl status locus-fetch --no-pager && curl -s http://127.0.0.1:8091/health"

# Admin API errors
ssh $VPS "journalctl -u pocketbase -n 50 --no-pager | grep -i admin_console"
```

Sign-in failing ("token not accepted") almost always means the token does not
match `ADMIN_API_TOKEN` on the server:
`ssh $VPS "cat /root/.admin_api_token"`.

---

## Client Update System

> **Full design:** [`UPDATE-SYSTEM.md`](UPDATE-SYSTEM.md). This section is the
> operator's summary — what to do, and what not to do.

Releasing an update is: **tag → wait for CI → Releases → Fetch & publish.**

### How it works

1. **CI** — ✅ **EXISTS.** `.github/workflows/client.yml` at the **repository
   root** builds, **signs** and releases the shipping fork for four platforms
   (see `CI-CD.md`).

   For the auto-updater it must produce:
   - **raw** `locus-linux-amd64`, `locus-darwin-amd64`, `locus-darwin-arm64`
     (and `locus-windows-amd64.exe` for the retired portable client).
   - a **`.sig` minisign signature for each** of those four.
   - the **Windows** NSIS installer, `installer-Chrysalis_<version>_x64-setup.exe`,
     **with its own `.sig`**.
   - `manifest.json` — version, per-platform filename + SHA256 (+ signature).

   It additionally produces the other **installers** (`installer-*`: `.dmg`,
   `.deb`, `.rpm`) — the download a person runs, and the ones that register the
   Windows service.

   > **The Windows entry is the INSTALLER, not the raw binary.** A Windows client
   > does not run the payload it downloads; `tauri_plugin_updater` ShellExecutes
   > it, and it accepts any PE. Serving `locus-windows-amd64.exe` made an
   > installed client relaunch a copy of itself outside its install directory —
   > see `FIXES.md`, "THE APP RE-EXECUTED ITSELF". So `fetch-release.py` and
   > `publish-release.sh` resolve the setup executable for the `windows` slot,
   > and it carries its own signature because minisign signs exact bytes.
   >
   > This drifted: CI corrected `manifest.json` at v3.2.12 and the hub's fetcher
   > did not follow, so the raw binary was served to every Windows client, which
   > correctly refused it. **No Windows client could update at all** until the
   > hub was corrected. `check-consistency.sh` §1a now pins the filename.

2. **Publishing** puts those bytes on the hub and points `update_config` at them.
   - **Console / GitHub fetch (normal)** — `scripts/fetch-release.py` downloads the
     artifacts for a version **straight from its GitHub Release**, verifies each
     one's format, SHA-256 **and signature**, and the `releases.publish` hook
     action writes `update_config`. The hub is the client of GitHub; nothing is
     uploaded from an operator's machine.
   - **CLI** — `server/scripts/publish-release.sh <version> --from-github` does
     the same from a machine with repo access, and remains the only way to
     publish a **hand-built or hotfixed binary** not on a GitHub Release.

3. **`heartbeat.pb.js`** advertises an active release on the next heartbeat, and
   **`update.pb.js`** serves the same data to the updater directly at
   `GET /api/update`. Both carry `update_<platform>` URLs and
   `update_sha256_<platform>` / `update_signature_<platform>` values.

4. **The client** refuses anything not **strictly newer**, verifies SHA-256 (fail
   closed) and the minisign signature, then hands the artifact to the platform
   installer.

### `update_config` is wiped deliberately, and has a restore path

The `update_config` **rows** are not durable state. They are a pointer at the
currently-offered release, and they can be deleted at any time: with no `active`
row, `/api/update` answers **`204`**, which every client reads as "no update" —
not as an error, and not as a downgrade. Nothing breaks; offering simply stops
until a release is published again.

This is why `update_config` has **no backup or restore process of its own**,
unlike `codes`: the codes are the business (a deleted code is a lost sale and a
locked-out student), while the release row is regenerated by publishing.

**To restore offering after a wipe**, in order of preference:

1. **Re-publish the version that was live** — the normal path, and the only one
   that re-verifies anything:

   ```sh
   server/scripts/fetch-release.py <version>     # from its GitHub Release
   # or, for a hand-built artifact:
   server/scripts/publish-release.sh <version> --from-github
   ```

   This re-downloads, re-checks the SHA-256 **and** the minisign signature, and
   writes a fresh `update_config` row. It is the correct answer because it cannot
   reintroduce a row that was wrong.

2. **Restore the captured row directly**, if GitHub no longer serves the release
   and the artifact is still on the hub under `/updates/<version>/`. Wipe done on
   2026-11-28 left `/root/update_config.backup-20261128-085329.json`. Re-import
   it through the admin API rather than `sqlite3`, so PocketBase validates the
   record:

   ```sh
   # On the hub. Reads the saved row and re-creates it.
   python3 - <<'PY'
   import json, subprocess
   API="http://127.0.0.1:8090"
   em=pw=""
   for line in open("/root/.pb_admin_creds"):
       if line.startswith("PB_ADMIN_EMAIL="): em=line.split("=",1)[1].strip()
       if line.startswith("PB_ADMIN_PASS="): pw=line.split("=",1)[1].strip()
   def c(args,d=None):
       cmd=["curl","-s"]+args
       if d is not None:
           open("/tmp/.r.json","w").write(json.dumps(d))
           cmd+=["-H","Content-Type: application/json","-d","@/tmp/.r.json"]
       out=subprocess.run(cmd,capture_output=True,text=True).stdout
       try: return json.loads(out)
       except Exception: return {"_raw":out[:200]}
   tok=""
   for path in ("/api/admins/auth-with-password","/api/collections/_superusers/auth-with-password"):
       tok=c(["-X","POST",API+path],{"identity":em,"password":pw}).get("token","") or ""
       if tok: break
   row=json.load(open("/root/update_config.backup-20261128-085329.json"))[0]
   for k in ("id","created","updated"):
       row.pop(k,None)
   print(c(["-X","POST",API+"/api/collections/update_config/records",
            "-H","Authorization: "+tok],row).get("id","FAILED"))
   PY
   ```

   Then set `active = true` for the platforms you mean to offer. **A restored row
   is not re-verified** — it asserts that those bytes are what it says they are.
   Prefer option 1 whenever the release still exists upstream.

3. **Do nothing.** An empty `update_config` is a supported state: it means "we are
   not pushing an update right now".

> **What must not be done:** running `server/scripts/seed-pb.py` to "fix" this. It
> sets `update_config` to `{version: 1.0.0, active: true, rollout: 0}`, which
> offers every client a **downgrade**. That is why the additive migrations on the
> hub (`add-signature-columns.py`, `seed-override-schema.py`) exist separately and
> never write records.

Serving is done by Caddy: `handle_path /updates/*` → `file_server` on
`/var/www/updates`, listings disabled. Update URLs are therefore
`https://<domain>/updates/<version>/<file>` — clients never depend on GitHub
being reachable from inside a school network.

### ⚠️ There is no rollout percentage

Publishing a release **is** offering it. The percentage was removed (2026-09);
its only remaining lever is `active`, a single on/off switch.

**Stopping only stops *offering* the update.** Clients that already installed it
stay on it, and there is still no server-driven downgrade — so a bad build can
only be fixed by publishing a higher version. **Test on a real machine before
turning it on.**

### Publishing a release

**Normal path — from the console:** Releases → enter the version → **Fetch &
publish**. See "Publishing an update from the console" above for what is
verified and in what order.

**CLI path** — for a hand-built binary, or to publish without a browser:

```bash
# 1. Tag — CI builds and signs, creating the GitHub Release with the four raw
#    binaries, their .sig files, and manifest.json
git tag v1.1.0 && git push origin v1.1.0

# 2. Check it before you ship it: fetch from GitHub and validate, touching nothing
DRY_RUN=1 server/scripts/publish-release.sh 1.1.0 --from-github

# 3. Publish. This also activates it — there is no rollout step.
PB_ADMIN_EMAIL=admin@networkingguides.jadedns.uk PB_ADMIN_PASS=... \
  server/scripts/publish-release.sh 1.1.0 --from-github
```

Omitting `--from-github` uses files from `RELEASE_DIR` (default
`./release-artifacts`) instead, which is the path for a hand-built binary.
`publish-release.sh` and the console write the **same** `update_config` fields,
so the two routes are interchangeable.

Useful env: `VPS`, `PB_API`, `PB_TOKEN` (skips login), `DRY_RUN=1`.

**The script refuses to publish** when an artifact is under 1MB (truncated
download / Git LFS pointer), or when a file's hash disagrees with
`manifest.json` — so a mismatched or partial release cannot reach clients.

### Offering, and stopping

There is no rollout progression. A published release is offered to every client
on its next check.

```bash
# Stop offering (clients that already updated stay updated):
sqlite3 /opt/pocketbase/pb_data/data.db "update update_config set active=0;"
# Or, in the console: Releases → Stop offering.
```

**There is no server-driven downgrade.** The installer is atomic and protects the
machine it runs on, but a build that installs and then misbehaves cannot be
withdrawn — `active=0` stops *offering* it, nothing more. The only fix is
publishing a higher version, so **test on a real machine before turning it on.**

`active` is deliberately kept rather than removed with the percentage: without
it a bad build would have no off switch at all.

### Verify it is actually working

```bash
# What the hub would tell a given client. 204 = nothing to offer; 200 = an
# offer, which must contain url AND signature or the client cannot install it.
curl -s -o /dev/null -w '%{http_code}\n' \
  "https://$DOMAIN/api/update?version=2.2.0&platform=windows"
curl -s "https://$DOMAIN/api/update?version=2.2.0&platform=windows" | python3 -m json.tool

# The heartbeat carries the same signal for activated clients.
ssh $VPS 'curl -s -X POST http://127.0.0.1:8090/api/heartbeat \
  -H "Content-Type: application/json" \
  -d "{\"code\":\"<valid-code>\",\"fingerprint\":\"<16+ chars>\"}"' | python3 -m json.tool

# Confirm a published artifact is served with the expected hash
curl -s https://$DOMAIN/updates/1.1.0/locus-linux-amd64 | sha256sum

# And that its signature is well-formed (four lines, base64 payloads)
curl -s https://$DOMAIN/updates/1.1.0/locus-linux-amd64.sig
```

`server/scripts/verify-release.sh <version>` does all of this, including hashing
the served bytes, and exits non-zero if anything disagrees.

### Notes & limitations

- **sing-box is not updated** by this pipeline — it is bundled in the installer.
  Updating it means shipping a new installer and re-publishing.
- **macOS builds are ad-hoc signed, not Developer-ID signed**, so Gatekeeper
  still warns on first launch. Tracked as gap #3; notarization remains out of
  scope. What the ad-hoc signature buys is the *kind* of warning:

  | Build | What macOS says | Can the student get past it? |
  |---|---|---|
  | Unsigned (before 2026-10) | *"Chrysalis" is damaged and can't be opened. You should move it to the Trash.* | **No** — no "Open Anyway"; Terminal only |
  | Ad-hoc signed (now) | *"…cannot be opened because Apple cannot check it for malicious software."* | **Yes** — System Settings → Privacy & Security → **Open Anyway** |

  Gatekeeper treats a signature that exists but is not from a Developer ID as an
  identity/notarization problem rather than corruption, which is what moves the
  app from the unbypassable class to the bypassable one. The step lives in
  `.github/workflows/client.yml` ("Ad-hoc sign the macOS bundle"): it mounts the
  `.dmg` Tauri produced, signs the bundle inside the image with
  `codesign --force --deep --sign -`, **verifies the result**
  (`codesign --verify --deep --strict`) and prints the signature, rebuilds the
  image, then re-mounts and re-verifies the bundle that actually shipped.
  `check-consistency.sh` §20 fails the tree if the signing step, its
  verification half, or its macOS gating go missing.

  **The `.dmg` no longer carries a `READ ME FIRST.txt`, and that is deliberate.**
  It used to, telling the student to run `xattr -cr` in Terminal. That advice was
  accurate and it was a dead end: the remedy required a command line, which is
  not a remedy for someone who cannot evaluate one. Ad-hoc signing is the
  replacement, and two remedies that disagree about which is primary is worse
  than one — so §20 now asserts the file is **gone** rather than present. If a
  future change needs it back, say so here and update that section; do not ship
  both.

  **Unverified:** that a student on a given macOS version meets the bypassable
  dialog rather than the Trash prompt. The step is guarded in the tree and the
  artifact is re-verified on the runner, but nothing here launches the app on
  real hardware — see `../reference/STILL-OPEN.md`.
- **Where a client installs decides whether it can update itself.** An installed
  copy (Program Files / Applications / `~/.local/bin`) self-updates reliably; a
  portable copy stages privately inside its own directory. The client reports
  which it is on the Diagnostics screen — ask for that report before debugging an
  update failure, because the two fail in completely different ways.
- `update_config.version` must match the git tag (CI derives the in-binary
  version from the tag; `publish-release.sh` sets the column from its argument).
- **Every artifact must be signed.** The Tauri updater verifies a minisign
  signature mandatorily and has no bypass, so a release published without one is
  uninstallable by every client while looking perfectly healthy on the hub.
  `fetch-release.py` and `publish-release.sh` both refuse to publish unsigned
  artifacts, as does `releases.set` when activating. See `client/docs/SIGNING.md`.
- **Losing the update signing key is recoverable only by rotating it, and
  rotation strands the installed fleet.** A client trusts only the key it was
  built with and nothing server-side can change that, so a new key means a manual
  reinstall per device. Keep the private key in CI secrets *and* offline *and* in
  the passphrase bundle — the 2026-10-16 loss had only the first of the three,
  which is why it could not be recovered. Runbook:
  [`RELEASE-RECOVERY.md`](RELEASE-RECOVERY.md).
- `/update.json` is still a static placeholder written by `05-caddy.sh`. The
  updater reads `update_config`, **not** this file — it is informational only.
- `update_sha256` (the legacy single field) is populated with the **Linux**
  hash so any client predating the per-platform fields still verifies
  something sane.

---

## #7 Gaming UDP (Strike) — enable & verify

> The product is Chrysalis; deployed server artifacts keep the legacy `myvpn` names
> until redeploy. This runbook covers the **sing-box UDP-over-TCP (UoT)**
> endpoint so Strike's raw-UDP-blocked school networks can carry game/voice UDP
> inside an allowed TCP flow.

**A fresh deployment already has this.** Since the zero-touch change,
`setup.sh` builds the endpoint (unless `ENABLE_UOT=0`), `08-firewall.sh` opens
8446 TCP+UDP, and `seed-pb.py` advertises `uot_port` on the strike tier. The
steps below are for **enabling it on an older box** (such as the current live
host, deployed before that change) or for verifying it.

**There is no sandbox — the live VPS is production.** Sequence below is
reversible and stepwise, so validate each gate before the next.

### 0. Baseline first (do this BEFORE enabling)

```bash
# From a device on the same school/restricted network, WITHOUT Chrysalis connected,
# see if raw UDP to the VPS is actually blocked (this is the whole point):
timeout 3 bash -c 'echo -n > /dev/udp/<DOMAIN>/8445' ; echo "exit=$?"
# Expected: blocked/fails on restricted nets (exit nonzero or hang).
```

Also note the VPS raw-UDP egress forwards fine over the open internet; the block
is the *ingress school LAN*, so raw UDP must be tunneled.

### 1. Install + start the UoT endpoint (idempotent)

Skip this if the box was deployed after the zero-touch change — it is already
running. Check first:

```bash
systemctl is-active sing-box-uot        # -> active on a fresh deploy
```

On an older box (or after `ENABLE_UOT=0`), enable it:

```bash
# On the VPS, from the repo copy:
UOT_PORT="${UOT_PORT:-8446}" bash server/scripts/enable-uot.sh
systemctl is-active sing-box-uot   # -> active

# The enable script does NOT open the firewall. Confirm 8446 is allowed:
ufw status | grep 8446 || { ufw allow 8446/tcp; ufw allow 8446/udp; }
```

### 2. Advertise UoT to Strike clients

Skip this on a fresh deploy — `seed-pb.py` already advertises `uot_port`. Only
needed when enabling an older box.

```bash
# On the VPS, from the repo copy (reads passwords, patches tier_configs).
# No ENABLE_UOT flag needed — advertising is on by default now; pass
# ENABLE_UOT=0 only to STOP advertising it.
cd server && python3 scripts/seed-live.py
# Tactically: PocketBase admin -> tier_configs -> Strike ->
#   config JSON add "uot_port": 8446    and    udp_relay=true
```

### 3. Compare (client probe builds AFTER the endpoint is up)

Point a Chrysalis client at Strike on the restricted net, connect, then:

- **TCP**: `curl -sf https://<DOMAIN>/api/health` still works (unchanged TCP path).
- **UDP through tunnel**: run a UDP query that must traverse the UoT outbound,
  e.g. `ping` a game/voice flow or a DNS-over-UoT check to a public resolver
  (`8.8.8.8:53` / `1.1.1.1:53`) while connected. Expect an answer.
- A 5-minute real game/voice check is the acceptance gate (this was never run —
  see GAMING-UDP.md). Record latency vs. the Section 0 baseline.

### 4. Healthy? Keep it; else roll back

Rollback (seconds):

```bash
systemctl disable --now sing-box-uot
rm -f /etc/sing-box/config.json
# Stop advertising the port, or clients keep trying a dead endpoint:
cd server && ENABLE_UOT=0 python3 scripts/seed-live.py
```

TCP tiers (8443/44/45) are never touched by the enable script.

---

## Backups

### Check Backup Status

```bash
ssh $VPS "systemctl status pocketbase-backup.timer --no-pager | head -10"
ssh $VPS "systemctl status pocketbase-backup.service --no-pager | head -15"
```

### Manual Backup

```bash
ssh $VPS "/usr/local/bin/myvpn-backup.sh"
```

### List Backups in B2

```bash
# Current b2 CLI needs b2:// URIs (plain bucket names fail)
b2 ls --recursive "b2://my-vpn-backup-bucket/backups/" | grep '\.db\.gz$'
```

### Restore from Specific Backup

> **Prefer the one-command restore** (`server/restore.sh`) — it provisions a
> blank VPS, downloads the latest backup, verifies the SHA256, restores the DB,
> aligns the admin password with the secrets file, re-enables the backup timer
> and smoke-tests everything. The manual steps below are the equivalent for a
> running VPS.

```bash
# Download (current CLI syntax)
b2 file download "b2://my-vpn-backup-bucket/backups/data-20260724-143000.db.gz" /tmp/restore.db.gz
b2 file download "b2://my-vpn-backup-bucket/backups/data-20260724-143000.db.gz.sha256" /tmp/restore.db.gz.sha256

# Verify
cat /tmp/restore.db.gz.sha256
sha256sum /tmp/restore.db.gz
gzip -d /tmp/restore.db.gz
head -c 16 /tmp/restore.db | xxd  # Should show "SQLite format 3\000"

# Restore
ssh $VPS "systemctl stop pocketbase"
scp /tmp/restore.db root@networkingguides.jadedns.uk:/opt/pocketbase/pb_data/data.db
ssh $VPS "
  rm -f /opt/pocketbase/pb_data/data.db-wal /opt/pocketbase/pb_data/data.db-shm  # stale WAL must go
  chown pocketbase:pocketbase /opt/pocketbase/pb_data/data.db
  systemctl start pocketbase
  # IMPORTANT: pocketbase-backup.timer has Requires=pocketbase.service — stopping
  # PocketBase above also stopped the timer (Requires propagates stops, not
  # starts). Restart it explicitly:
  systemctl restart pocketbase-backup.timer
"

# If the restored admin password doesn't match the secrets file (old DB era),
# align it so documented credentials work:
ssh $VPS "cd /opt/pocketbase && ./pocketbase admin update admin@networkingguides.jadedns.uk '<PB_ADMIN_PASS>'"

# Verify
curl -s "$PB_API/api/health"
# Hooks loaded? Expect 400 {"message":"Missing code"} — a generic 400 means hook load error
curl -s -X POST "$PB_API/api/activate" -H 'Content-Type: application/json' -d '{}'
curl -s -X POST "$PB_API/api/activate" -H 'Content-Type: application/json' -d '{}'
# Backup timer back?
ssh $VPS "systemctl is-active pocketbase-backup.timer"
```

---

## Deploying the Code-Lookup Hook (`/api/code-lookup`)

The client's activation screen calls a READ-ONLY endpoint to tell a student
whether their code is actually recognised *before* they commit to activating.
Clients that ship before this hook is deployed degrade gracefully (they fall
back to "we'll confirm when you activate"), so the client can ship first.

The endpoint **never binds a device** and reuses the existing `activation_attempts`
table for rate limiting (10 lookups / 10 min per fingerprint), so it cannot be
used as an unlimited code-enumeration oracle.

```bash
VPS=root@networkingguides.jadedns.uk
PB_API=https://networkingguides.jadedns.uk   # adjust to the hub base URL

# 1. Back up the hooks directory (reversible).
ssh $VPS "cp -a /opt/pocketbase/pb_hooks /root/pb_hooks.bak.$(date +%s)"

# 2. Deploy just the new hook file (does not touch the existing hooks).
scp server/pb_hooks/code_lookup.pb.js $VPS:/opt/pocketbase/pb_hooks/
ssh $VPS "chown pocketbase:pocketbase /opt/pocketbase/pb_hooks/code_lookup.pb.js"

# 3. A NEW hook file only registers on restart (edits to existing files hot-reload).
ssh $VPS "systemctl restart pocketbase"

# 4. Verify. A malformed code returns 200 with status "not_found" (format was
#    rejected locally by the hook) — a generic 400/500 means a hook load error.
curl -s -X POST "$PB_API/api/code-lookup" -H 'Content-Type: application/json' \
  -d '{"code":"RQ-AAAA-AAAA-AAAA-A","fingerprint":"0123456789abcdef0123456789abcdef"}'
# Expect: {"status":"not_found","message":"Invalid code format"}

# 5. Confirm a real code is reported correctly (substitute a real seeded code).
curl -s -X POST "$PB_API/api/code-lookup" -H 'Content-Type: application/json' \
  -d '{"code":"<REAL-CODE>","fingerprint":"0123456789abcdef0123456789abcdef"}'
# Expect one of: ok | unbound | bound_this_device | bound_other | suspended | expired

# Rollback (seconds): remove the file and restart.
ssh $VPS "rm -f /opt/pocketbase/pb_hooks/code_lookup.pb.js && systemctl restart pocketbase"
```

**Rollback safety:** the hook only *reads* `codes`; the sole writes are to
`activation_attempts`. Removing the file fully reverts the behaviour, and
pre-existing clients are unaffected either way.

---

## Updating the Server

### Kernel Update (re-apply tc caps)

The tc cap services are oneshot — after a kernel/reboot change, re-apply them:

```bash
ssh $VPS "systemctl restart tc-eco-cap tc-strike-cap"
ssh $VPS "tc -s class show dev \$(ip route show default | awk '\$5{print\$5;exit}')"
```

### Updating PocketBase

```bash
ssh $VPS
PB_VER="0.22.22"  # Check latest release
wget -q "https://github.com/pocketbase/pocketbase/releases/download/v${PB_VER}/pocketbase_${PB_VER}_linux_amd64.zip"
unzip -qo "pocketbase_${PB_VER}_linux_amd64.zip"
systemctl stop pocketbase
cp pocketbase /opt/pocketbase/
chmod +x /opt/pocketbase/pocketbase
systemctl start pocketbase
rm -f pocketbase pocketbase_${PB_VER}_linux_amd64.zip
```

### Updating Caddy

```bash
# Caddy with ratelimit plugin must be custom-downloaded
ssh $VPS
curl -sL 'https://caddyserver.com/api/download?os=linux&arch=amd64&p=github.com/mholt/caddy-ratelimit' \
  -o /tmp/caddy-new
chmod +x /tmp/caddy-new
/tmp/caddy-new list-modules | grep rate_limit || echo "Plugin missing!"
systemctl stop caddy
cp /tmp/caddy-new /usr/bin/caddy
systemctl start caddy
```
