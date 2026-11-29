#!/usr/bin/env python3
"""
PocketBase bootstrap: creates admin, collections, seeds data.
Runs on a fresh PocketBase install. Idempotent — safe to re-run.
Called by 06-pocketbase.sh after PocketBase starts.
"""
import json, secrets, subprocess, os, sys, time

API = "http://127.0.0.1:8090"
DOMAIN = os.environ.get("DOMAIN", "")
# The cipher is defined once, in server/modules/00-env.sh, which exports it.
# The fallback matches that default so a standalone run does not silently
# advertise the wrong method to clients.
SS_METHOD = os.environ.get("SS_METHOD", "2022-blake3-aes-256-gcm")
if not DOMAIN:
    sys.exit("DOMAIN environment variable required")
ADMIN_CREDS = "/root/.pb_admin_creds"
ADMIN_EMAIL = f"admin@{DOMAIN}"
PB_BINARY = os.environ.get("PB_BINARY", "/opt/pocketbase/pocketbase")
PB_DATA_DIR = os.environ.get("PB_DATA_DIR", "/opt/pocketbase/pb_data")

# Code alphabet, matching scripts/generate_codes.sh and the client's
# internal/activation package. No I/O/0/1 — they are misread when a
# student types a code from a card.
CHARSET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"
N = len(CHARSET)

# ── PocketBase 0.22.x quirk: admin auth lives at /api/admins, NOT
# /api/collections/_superusers. The `_superusers` collection (and its
# auth-with-password endpoint) only exists in PB >= 0.23. Worse, in 0.22.x
# there is NO public API to create the FIRST admin at all — POST
# /api/collections/_superusers/records returns 404. The only supported
# bootstrap is the CLI: `pocketbase admin create <email> <pass>`.
# This was the cause of every fresh deploy failing to seed any collection
# (observed 2026-09-19: bootstrap aborted, tier_configs/codes/update_config
# never created, but setup.sh still reported success).
ADMIN_LOGIN_PATH = "/api/admins/auth-with-password"
SUPERUSERS_LOGIN_PATH = "/api/collections/_superusers/auth-with-password"

def create_admin_via_cli(email, password):
    """Create the first PB admin using the binary CLI (0.22.x has no API for it).
    Returns True on success. Idempotent-safe: an existing admin makes the CLI
    exit non-zero and we treat that as 'already present'."""
    if not os.path.exists(PB_BINARY):
        log(f"  PB binary not found at {PB_BINARY}; cannot create admin")
        return False
    r = subprocess.run(
        [PB_BINARY, "admin", "create", email, password, "--dir", PB_DATA_DIR],
        capture_output=True, text=True)
    out = (r.stdout or "") + (r.stderr or "")
    if r.returncode == 0:
        log(f"  ✓ Admin created via CLI: {email}")
        return True
    log(f"  CLI admin create: {out.strip()[:200]}")
    return False

def admin_login(email, password):
    """Authenticate as admin, trying the 0.22 (/api/admins) endpoint first and
    falling back to the 0.23+ (_superusers) one. Returns a token or ''."""
    for path in (ADMIN_LOGIN_PATH, SUPERUSERS_LOGIN_PATH):
        resp = api("POST", path, {"identity": email, "password": password})
        tok = resp.get("token") or resp.get("adminToken") or ""
        if tok:
            return tok
    return ""

def api(method, path, data=None):
    """Make PocketBase API request using temp file to avoid shell issues."""
    cmd = ["curl", "-s", "-X", method, f"{API}{path}",
           "-H", "Content-Type: application/json"]
    if TOKEN:
        cmd += ["-H", f"Authorization: {TOKEN}"]
    if data is not None:
        tf = f"/tmp/pbapi_{os.getpid()}.json"
        with open(tf, "w") as f:
            json.dump(data, f)
        cmd += ["-d", f"@{tf}"]
    r = subprocess.run(cmd, capture_output=True, text=True)
    try:
        return json.loads(r.stdout)
    except json.JSONDecodeError:
        return {"error": r.stdout[:200], "raw": r.stdout[:200]}

def log(msg):
    print(msg)

# Counts collections that FAILED to create. A silent schema failure used to
# leave the hub looking "successful" while having no tables at all, so clients
# got 500s from the hooks. We now exit non-zero and setup.sh surfaces it.
SCHEMA_ERRORS = 0

TOKEN = ""

# ── Step 1: Create or authenticate admin ──
# NOTE: read the saved token into a LOCAL variable. This block used to copy
# every key from /root/.pb_admin_creds straight into os.environ, which silently
# CLOBBERED PB_ADMIN_PASS (sourced from secrets.env.age by setup.sh) with the
# possibly-stale value recorded in the file. That made the "is the env password
# authoritative?" check below always see the file's value, so a wrong recorded
# password could never be repaired — the script would keep "resetting" the
# admin to the same wrong value. (Diagnosed live 2026-09-19.)
saved_token = ""
if os.path.exists(ADMIN_CREDS):
    try:
        with open(ADMIN_CREDS) as f:
            for line in f:
                if line.startswith("PB_TOKEN="):
                    saved_token = line.strip().split("=", 1)[1]
    except OSError:
        saved_token = ""
    TOKEN = saved_token
    test = api("GET", "/api/collections")
    if test.get("items") is not None:
        log("✓ Existing admin credentials valid")
        token_valid = True
    else:
        log("Existing token expired — will re-create admin")
        token_valid = False
else:
    token_valid = False

if not token_valid:
    # Resolve the admin password. Precedence:
    #   1. PB_ADMIN_PASS from the environment (sourced from secrets.env.age) —
    #      this is authoritative, since it is what the operator has recorded.
    #   2. The value already recorded in /root/.pb_admin_creds.
    #   3. A freshly generated random password (last resort).
    #
    # We track whether the value came from the environment, because only then
    # may we OVERWRITE the server-side password. Reading a stale value out of
    # creds and pushing it back is what made a mismatch permanent — the earlier
    # code reset the live admin to whatever the (wrong) creds file held, then
    # re-wrote that same wrong value, so re-running never converged.
    env_pass = os.environ.get("PB_ADMIN_PASS", "")
    admin_pass = env_pass
    if not admin_pass and os.path.exists(ADMIN_CREDS):
        try:
            with open(ADMIN_CREDS) as f:
                for line in f:
                    if line.startswith("PB_ADMIN_PASS="):
                        admin_pass = line.strip().split("=", 1)[1]
        except OSError:
            pass
    if not admin_pass:
        # No PB_ADMIN_PASS from the environment AND none recorded locally.
        # This used to generate a random password and carry on with a WARN.
        # That is the same fleet-forking defect as the tier passwords: the
        # admin password also lives INSIDE the PocketBase database, which
        # restore.sh restores from B2. A host that invents its own admin
        # password cannot be restored onto a DB whose admin record holds a
        # different one, and the operator is locked out of their own hub with
        # no clue why. Refuse instead. (See docs/operate/SECRETS-MANAGEMENT.md.)
        sys.exit(
            "FATAL: PB_ADMIN_PASS is not set and no /root/.pb_admin_creds exists.\n"
            "  The PocketBase admin password is fleet-wide and must come from\n"
            "  secrets.env.age. It is deliberately NOT generated here: it is\n"
            "  stored inside the database that restore.sh restores, so a\n"
            "  generated value makes disaster recovery impossible.\n"
            "  Fix: deploy via server/setup.sh (which decrypts the secrets),\n"
            "  or pass PB_ADMIN_PASS=... explicitly."
        )

    # 1. Can we log in with the resolved password?
    token = admin_login(ADMIN_EMAIL, admin_pass)

    # 2. No admin yet -> create it with the resolved password.
    if not token:
        if create_admin_via_cli(ADMIN_EMAIL, admin_pass):
            token = admin_login(ADMIN_EMAIL, admin_pass)
        if not token:
            resp = api("POST", "/api/collections/_superusers/records", {
                "email": ADMIN_EMAIL,
                "password": admin_pass,
                "passwordConfirm": admin_pass,
            })
            token = resp.get("token", resp.get("adminToken", "")) or \
                admin_login(ADMIN_EMAIL, admin_pass)

    # 3. Admin exists but our password does not match. Only force-reset when the
    #    password came from the environment (the operator's intended value) —
    #    overwriting a live password with a possibly-stale creds value is worse
    #    than reporting the mismatch.
    if not token and env_pass:
        log("  Admin password does not match PB_ADMIN_PASS — resetting to the intended value")
        subprocess.run(
            [PB_BINARY, "admin", "update", ADMIN_EMAIL, env_pass,
             "--dir", PB_DATA_DIR],
            capture_output=True, text=True)
        admin_pass = env_pass
        token = admin_login(ADMIN_EMAIL, admin_pass)

    if not token:
        log(f"Could not authenticate admin {ADMIN_EMAIL}. "
            "Set PB_ADMIN_PASS to the correct value, or reset it with: "
            f"{PB_BINARY} admin update {ADMIN_EMAIL} <newpass> --dir {PB_DATA_DIR}")
        sys.exit(1)
    log(f"✓ Admin ready: {ADMIN_EMAIL}")
    # Write with restrictive permissions atomically (0o600 = owner read/write only)
    fd = os.open(ADMIN_CREDS, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(f"# Chrysalis PocketBase Admin Credentials\n"
                f"PB_ADMIN_EMAIL={ADMIN_EMAIL}\n"
                f"PB_ADMIN_PASS={admin_pass}\n"
                f"PB_TOKEN={token}\n")
    TOKEN = token

# ── Step 2: Create collections ──
collections = [
    ("codes", [
        {"name":"code","type":"text","required":True,"unique":True},
        {"name":"tier","type":"text","required":True},
        # `used` is VESTIGIAL. Nothing reads it.
        #
        # The single-use rule is `activated_at` (set on first redemption, cleared
        # by an admin release) — see `alreadyRedeemed()` in activation.pb.js and
        # the `wasRedeemed` check in admin_unbind.pb.js. `used` is still written
        # as `false` at generation, and was written as `true` by the pre-V5 flow,
        # but no reader anywhere consults it.
        #
        # Kept in the schema only because the column exists on the live hub and
        # removing it would mean deleting data on a production box for a cosmetic
        # gain. NOT kept to be used: an operator who sets it expecting an effect
        # gets none, and would reasonably conclude the console is broken.
        {"name":"used","type":"bool"},
        {"name":"suspended","type":"bool"},
        # NOTE: `bound_fingerprint` was removed. Codes are single-use and not
        # tied to a device (see server/pb_hooks/activation.pb.js); the whole
        # record of "this code is in use" is `activated_at` below. An existing
        # hub keeps its column harmlessly — it is simply never read or written —
        # but a fresh one is not given it.
        {"name":"expires_at","type":"date"},
        # When the code was first redeemed. This is the single-use rule: set on
        # the first activation, cleared by an operator releasing the code. A
        # later activation of a redeemed code still succeeds (it restores the
        # student's access) — see `alreadyRedeemed` in activation.pb.js.
        {"name":"activated_at","type":"date"},
        {"name":"middleman","type":"text"},
        # Administrative metadata. `unbound_at`/`unbind_reason` were already
        # being written by admin_unbind.pb.js but did NOT exist in the schema,
        # so PocketBase silently discarded them — the audit trail looked
        # implemented but recorded nothing. `notes`/`label` back the admin
        # console (who the code belongs to, free-form remarks).
        {"name":"unbound_at","type":"date"},
        {"name":"unbind_reason","type":"text"},
        {"name":"label","type":"text"},
        {"name":"notes","type":"text"},
        # ── The term model ──
        #
        # `term_days` is how long ONE purchase lasts, measured from activation.
        # The expiry is computed from it and MATERIALISED into `expires_at` at
        # bind time and on renewal — `expires_at` stays the single enforcement
        # field, an instant, exactly as every reader already expects. The term
        # is only how that instant is derived.
        #
        # Why this exists: the previous model set `expires_at` at MINT time, so
        # a card printed in February and sold in May granted whatever remained
        # of a fixed window rather than the term the student paid for, and
        # unsold stock silently decayed on the shelf.
        #
        # `term_days` of 0 (or absent) means "never expires" — a legitimate
        # product, and the state every un-migrated row is in, so an old code
        # keeps behaving exactly as it does today.
        #
        # `term_kind` is a DISPLAY LABEL ONLY ("month"/"term"/"year"). It is
        # deliberately never used in arithmetic: a rule like "month = 30 days"
        # living in two places is a rule that will disagree with itself in one
        # of them. `term_days` is the number.
        {"name":"term_days","type":"number"},
        {"name":"term_kind","type":"text"},
        # ── The student-initiated sign-out record ──
        #
        # Set by `POST /api/release-entitlement` when a student signs out of a
        # code on a device. It is an AUDIT timestamp, not an entitlement change:
        # `expires_at` and `activated_at` are deliberately untouched, so signing
        # out can neither shorten a student's term nor restart it, and cannot be
        # used by one student against another's code. See `device_release.pb.js`.
        #
        # It exists because the operator could not otherwise tell "this student
        # moved to a new computer" apart from "this key is being shared" — the
        # two reports look identical from the console and need different
        # answers. `code_events` carries the full history; this is the latest.
        {"name":"released_at","type":"date"},
        {"name":"release_count","type":"number"},
        # ── The only trace a heartbeat leaves: the last time this code checked in ──
        #
        # Written by `heartbeat.pb.js` on EVERY answered beat — including the
        # 403 suspended and 410 expired refusals, because a refused device that
        # is still checking in is ALIVE and that is the operator's business.
        # Uses the HUB's clock, never a client-supplied timestamp, so clock skew
        # cannot corrupt it.
        #
        # WHY IT HAD TO EXIST. Until this column, the heartbeat wrote nothing at
        # all, so the hub could not distinguish "beating 30 seconds ago" from
        # "killed three weeks ago" — both looked like the same row. The console
        # filled that hole by inferring device state from `released_at`, which
        # answers a different question ("did the student press Sign out since the
        # last activation?"), and a signed-in client was therefore displayed as
        # signed out. See docs/reference/AUTH-STATE.md and §58 of
        # check-consistency.sh, which fails when this write is removed.
        #
        # NULLABLE ON PURPOSE, and null MEANS UNKNOWN, NOT ABSENT. A code that has
        # never beaten since this column existed has no age, and rendering that as
        # "absent" would accuse a device of being gone on no evidence. The console
        # must render null as "—" (never as a liveness state); §58 fails if it
        # does not.
        #
        # Additive: no backfill, no migration of existing rows. A row that has
        # not beaten yet simply shows unknown until it does.
        {"name":"last_seen_at","type":"date"},
        # ── S1: can this build run the session probe? ──
        #
        # THREE STATES IN ONE COLUMN, and it is TEXT rather than bool for a
        # specific reason: PocketBase's bool field returns `false` for a NULL
        # column, so a nullable bool holds only TWO states and "never reported"
        # would be indistinguishable from "reported false". That would mark every
        # client already in the field as unsupported.
        #
        #   ""      never reported (a build that predates S1)  -> console: unknown
        #   "yes"   the build can probe                        -> supported
        #   "no"    the build says it cannot                   -> unsupported
        {"name":"probe_support","type":"text"},
        # ── When this code was FIRST redeemed, and which machine did it ──
        #
        # `activated_at` is not enough to answer "is this code already in
        # someone's hands?". An operator RELEASE clears it (putting the code back
        # into the pool), after which the console shows an indistinguishable
        # "available". `first_seen_at` is written once, on the first redemption,
        # and is only cleared by a deliberate operator action — never as a side
        # effect of releasing the code.
        #
        # `first_seen_fingerprint` is the corroborating hash of the machine that
        # made that first activation. It is NOT a binding: nothing compares it,
        # and nothing refuses an activation because of it (see activation.pb.js
        # for why a device binding is the wrong answer — it stranded every
        # reinstalling student). It exists so that an operator holding two
        # conflicting reports about one code has a fact instead of a guess.
        #
        # Deliberately a TRUNCATED fingerprint, stored the way the `code_events`
        # rows store it: a full fingerprint is a device correlator, and these
        # columns exist to answer an operator's question, not to build an
        # identity index.
        {"name":"first_seen_at","type":"date"},
        {"name":"first_seen_fingerprint","type":"text"},
        # ── Why an operator suspended this code, in their own words ──
        #
        # Shown VERBATIM to the student on the kick-out screen. An operator's
        # sentence is an instruction ("contact your middleman", "chargeback"), not
        # a description, and paraphrasing it would drop the only actionable part.
        #
        # Cleared by `codes.unsuspend`, in the same write as the flag — a
        # reinstated student must not stay on a page explaining a withdrawal that
        # has been undone.
        {"name":"suspended_reason","type":"text"},
        # ── Override: an operator's decision, stored separately from status ──
        #
        # THESE FOUR COLUMNS BELONG TO THE OVERRIDE FEATURE, and they are NOT a
        # second status field. `status` stays DERIVED (see `codes.list`); an
        # override is an INPUT the derivation reads at highest precedence.
        # Removing an override row therefore restores the prior derived state
        # exactly, which is what makes undo a delete rather than a re-derivation.
        #
        # `force_state` — optional explicit main state. Today the only value used
        # is "released" (a release that must not be re-derived into "available"
        # while the record still carries a `first_seen_at`). NULL means "no
        # override", i.e. ordinary derivation.
        #
        # `evict_requested_at` / `evict_reason` — a release that must reach a
        # LIVE client. `evict_requested_at` is the WHOLE predicate: heartbeat.pb.js
        # refuses while it is set, and activation.pb.js does NOT read it (a
        # released code must still be activatable by the next holder — see the
        # C1 note in docs/reference/OVERRIDES.md). `evict_reason` is the operator's
        # sentence, shown verbatim to the student, cap 200 chars like `codes.kick`.
        #
        # `override_id` — the idempotency key. A retried console action reuses it
        # and is a no-op; nothing counts on this column being unique in the DB
        # (PocketBase 0.22 only indexes single fields), the handler dedupes.
        #
        # DELIBERATELY NOT a `suspended` write: `suspended` is read by
        # activation.pb.js, so "evict" expressed as `suspended` would refuse the
        # NEXT holder too and break the resale that releasing is for.
        {"name":"force_state","type":"text"},
        {"name":"evict_requested_at","type":"date"},
        {"name":"evict_reason","type":"text"},
        {"name":"override_id","type":"text"},
    ]),
    # ── Overrides: append-only, hard-fail audit ──
    #
    # `code_events` is best-effort (logEvent swallows its exception), so it can
    # record an action that did not happen. An override needs the opposite
    # guarantee: if the row cannot be written, the action must NOT apply. Hence a
    # separate collection whose insert is in the critical path.
    #
    # No updateRule/deleteRule: append-only at the PocketBase rule level, the
    # cheapest immutability available.
    ("code_overrides", [
        {"name":"code","type":"text","required":True},
        {"name":"override_id","type":"text","required":True},
        {"name":"aspect","type":"text","required":True},
        {"name":"from_value","type":"text"},
        {"name":"to_value","type":"text"},
        {"name":"reason","type":"text","required":True},
        {"name":"actor","type":"text","required":True},
        {"name":"observed_state","type":"text"},
        {"name":"observed_at_override","type":"date"},
        {"name":"outcome","type":"text","required":True},
    ]),
    # ── device_bindings / device_identities — REMOVED ──
    #
    # These two collections implemented device recognition: a durable device
    # identity the hub could match on to skip the code prompt, and a binding
    # index enforcing "one code per device".
    #
    # Both are gone. Codes are single-use and not tied to a device — the record
    # of use is `codes.activated_at` — and the client persists its activation
    # code itself so a reinstall does not lose it (see
    # client/src-tauri/src/chrysalis/credential.rs). See activation.pb.js for the
    # hub side of the change.
    #
    # An EXISTING hub keeps these collections and any rows in them; nothing
    # reads or writes them any more, and deleting the data is an operator
    # decision, not something a schema script should do. A fresh hub is simply
    # not given them.
    # Append-only history of administrative and lifecycle actions, so the
    # console can show "what happened to this code" without guessing.
    ("code_events", [
        {"name":"code","type":"text","required":True},
        {"name":"event","type":"text","required":True},
        {"name":"detail","type":"text"},
        {"name":"actor","type":"text"},
        {"name":"fingerprint","type":"text"},
    ]),
    ("tier_configs", [
        {"name":"tier","type":"text","required":True,"unique":True},
        {"name":"config","type":"text","required":True},
        {"name":"active","type":"bool"},
        {"name":"udp_relay","type":"bool"},
    ]),
    ("activation_attempts", [
        {"name":"ip","type":"text"},
        {"name":"rate_key","type":"text"},
        {"name":"fingerprint","type":"text"},
        {"name":"code_attempted","type":"text"},
    ]),
    ("update_config", [
        {"name":"version","type":"text","required":True},
        {"name":"rollout_percent","type":"number"},
        {"name":"active","type":"bool"},
        {"name":"update_url","type":"text"},
        {"name":"update_sha256","type":"text"},
        {"name":"download_linux","type":"text"},
        {"name":"download_windows","type":"text"},
        # macOS columns: heartbeat.pb.js reads these. They were missing from the
        # schema, so every macOS client silently received no update signal at
        # all — the hook's get() returned undefined and the field was omitted.
        {"name":"download_macos_intel","type":"text"},
        {"name":"download_macos_arm","type":"text"},
        # Per-platform checksums. A single update_sha256 cannot describe four
        # different binaries, and the updater refuses to apply an update whose
        # SHA256 is empty — so without these, every non-matching platform would
        # download and then fail verification.
        {"name":"sha256_linux","type":"text"},
        {"name":"sha256_windows","type":"text"},
        {"name":"sha256_macos_intel","type":"text"},
        {"name":"sha256_macos_arm","type":"text"},
        # Minisign signatures, one per platform. The Tauri updater verifies a
        # signature MANDATORILY and offers no bypass, so a release published
        # without these is not installable by any client — /api/update refuses
        # to advertise it rather than letting clients download and then fail.
        {"name":"signature_linux","type":"text"},
        {"name":"signature_windows","type":"text"},
        {"name":"signature_macos_intel","type":"text"},
        {"name":"signature_macos_arm","type":"text"},
    ]),
]

rules = {
    "listRule": "@request.auth.admin = true",
    "viewRule": "@request.auth.admin = true",
    "createRule": "@request.auth.admin = true",
    "updateRule": "@request.auth.admin = true",
    "deleteRule": "@request.auth.admin = true",
}

# Per-collection rule overrides. Only `code_overrides` differs: it is an audit
# log, so append-only is enforced by the rules themselves rather than by a
# convention nobody can see. A null rule denies everyone, including the admin.
rules_by_collection = {
    "code_overrides": {
        "listRule": "@request.auth.admin = true",
        "viewRule": "@request.auth.admin = true",
        "createRule": "@request.auth.admin = true",
        "updateRule": None,
        "deleteRule": None,
    },
}

for name, schema in collections:
    coll_rules = rules_by_collection.get(name, rules)
    # Check if collection already exists
    existing = api("GET", "/api/collections")
    found = any(c.get("name") == name for c in existing.get("items", []))
    if found:
        log(f"  {name}: already exists")
        # Reconcile columns. A collection created by an older deploy can be
        # missing fields added later — e.g. update_config gained the macOS
        # download columns, without which macOS clients silently received no
        # update signal. Only ever ADD missing fields; never remove or retype,
        # so this cannot destroy existing data.
        cur = api("GET", f"/api/collections/{name}")
        cur_schema = cur.get("schema") or []
        have = {f.get("name") for f in cur_schema}
        missing = [f for f in schema if f["name"] not in have]
        if missing:
            merged = cur_schema + missing
            resp = api("PATCH", f"/api/collections/{name}", {"schema": merged})
            if resp.get("id"):
                log(f"    + added column(s): {', '.join(f['name'] for f in missing)}")
            else:
                log(f"    ✗ could not add {', '.join(f['name'] for f in missing)}: {resp.get('message', resp)}")
                SCHEMA_ERRORS += 1
        # Rules are reconciled too, and only for collections that override them.
        # Without this, a `code_overrides` created by an earlier build kept the
        # permissive default (update/delete allowed), so the append-only
        # guarantee would be a comment rather than a rule.
        if name in rules_by_collection:
            drift = {k: v for k, v in coll_rules.items() if cur.get(k) != v}
            if drift:
                resp = api("PATCH", f"/api/collections/{name}", drift)
                if resp.get("id"):
                    log(f"    ~ rules reconciled: {', '.join(drift)}")
                else:
                    log(f"    ✗ could not reconcile rules {', '.join(drift)}: {resp.get('message', resp)}")
                    SCHEMA_ERRORS += 1
        continue
    # Create it
    body = {"name": name, "type": "base", "schema": schema}
    body.update(coll_rules)
    resp = api("POST", "/api/collections", body)
    if resp.get("id"):
        log(f"  ✓ {name} created")
    else:
        log(f"  ✗ {name}: {resp.get('message', 'unknown')}")
        SCHEMA_ERRORS += 1

# ── Step 3: Seed update_config (idempotent upsert) ──
# This used to POST unconditionally, so every re-deploy appended another row
# (observed 2026-09-19: a second full setup.sh run left 2 rows). The client
# reads the FIRST match, so duplicates are mostly harmless today — but they
# make rollout state ambiguous and grow unbounded across deploys. Mirror the
# tier_configs approach: update the newest record if one exists, else create.
uc_existing = api("GET", "/api/collections/update_config/records?perPage=100")
uc_items = uc_existing.get("items", []) if isinstance(uc_existing, dict) else []
uc_body = {
    "version": "1.0.0",
    "rollout_percent": 0,
    "active": True,
}

# ── DO NOT TOUCH update_config UNLESS ASKED ──
#
# Observed on the live hub 2026-11-29: adding a column to `codes` meant re-running
# this script, and Step 3 then did two destructive things neither of which was
# wanted:
#
#   * on an EMPTY table it created `version 1.0.0, active: true` — a release no
#     artifact exists for, offered to every client on its next check;
#   * on a POPULATED table it PATCHed it back to the same 1.0.0, i.e. it would
#     silently WITHDRAW a real published release.
#
# The operator had deliberately emptied this table (CLAIMS A27) so `/api/update`
# answers 204 until a release is published. Seeding is now opt-in: the release
# pipeline writes this row (`releases.set`, the fetch service), and a schema run
# must never be able to re-arm or overwrite a rollout as a side effect.
if os.environ.get("SEED_UPDATE_CONFIG") != "1":
    log(
        "  update_config: LEFT ALONE (set SEED_UPDATE_CONFIG=1 to seed a fresh box). "
        "A schema run must not create or overwrite a release."
    )
else:
    # Only with an explicit opt-in does this touch the release row at all.
    if len(uc_items) > 1:
        uc_items.sort(key=lambda r: r.get("created", ""))
        for dup in uc_items[:-1]:
            api("DELETE", f"/api/collections/update_config/records/{dup['id']}")
            log(f"  update_config: removed duplicate {dup['id'][:12]}")
    if uc_items:
        uc_id = uc_items[-1]["id"]
        resp = api("PATCH", f"/api/collections/update_config/records/{uc_id}", uc_body)
        log(f"  update_config: {'updated ' + uc_id[:12] if resp.get('id') else 'UPDATE FAILED: ' + str(resp.get('message', resp))}")
    else:
        resp = api("POST", "/api/collections/update_config/records", uc_body)
        log(f"  update_config: {'seeded' if resp.get('id') else 'CREATE FAILED: ' + str(resp.get('message', resp))}")

    # ── Step 4: Seed tier configs ──
    # udp_relay + uot_port advertise the sing-box UoT endpoint to clients.
    # Those endpoints are part of the DEFAULT deployment now
    # (02-shadowsocks.sh: ENABLE_UOT defaults to 1), so the default here
    # matches. Set ENABLE_UOT=0 in BOTH places to turn it off — advertising
    # uot_port without the service running sends game UDP to a dead
    # port until the client times out and falls back to raw UDP.
    #
    # BOTH PLANS ADVERTISE THEIR OWN ENDPOINT. The free plan is not a
    # second-class citizen on UDP: Roblox/Minecraft-shaped traffic is exactly
    # what the free plan is for, and UDP is a given rather than a paid feature.
    # The paid plan is differentiated by RATE (see 04-tc.sh), not by having a
    # UDP path at all.
    #
    # The two endpoints are separate PORTS with separate CREDENTIALS, because a
    # sing-box shadowsocks inbound is bound to one password: pointing the free
    # row at the paid listener would send ECO_PASS at a listener expecting
    # STRIKE_PASS, and the handshake would fail. Each plan therefore names its
    # own uot_port, and each of those ports is shaped independently (the free
    # one at 1 Mbps).
    # Without UoT, UDP flows via standard ss UDP — the plain
    # shadowsocks-rust server does not implement sing-box's proprietary
    # UDP-over-TCP and RSTs it (observed 2026-08-01).
    # Priority: 1) Already in os.environ (from decrypted secrets via setup.sh)
    #           2) /root/.tier_passwords file (from 02-shadowsocks.sh)
pw_file = "/root/.tier_passwords"
tiers_seeded = 0
pw_from_file = False

# Check if any tier passwords are already set in environment
# Any one of these being present means the passwords are available. STEALTH_PASS
# is still listed because an upgraded box's /root/.tier_passwords carries it; it
# gates nothing, since no `stealth` row is seeded.
for t_name in ["ECO_PASS", "STEALTH_PASS", "STRIKE_PASS", "BUDGET_PASS"]:
    if os.environ.get(t_name, ""):
        pw_from_file = True  # actually from env, but indicates they're available
if not pw_from_file and os.path.exists(pw_file):
    with open(pw_file) as f:
        for line in f:
            if "=" in line and not line.startswith("#"):
                k, v = line.strip().split("=", 1)
                os.environ[k] = v
    pw_from_file = True

if pw_from_file:
    uot_enabled = os.environ.get("ENABLE_UOT", "1") != "0"
    uot_port = int(os.environ.get("UOT_PORT", "8446"))
    uot_port_free = int(os.environ.get("UOT_PORT_FREE", "8447"))
    uot_port_budget = int(os.environ.get("UOT_PORT_BUDGET", "8449"))
    # ONE ROW PER PLAN. There is no `eco` row any more.
    #
    # `eco` was seeded alongside `free` as the same endpoint (port 8443, same
    # ECO_PASS, same 1mbit class), because codes minted in the Eco era carried
    # that string. That guard is now retired on evidence: the live hub holds NO
    # code with `tier = "eco"` (checked 2026-10-06 — the only tier in use is
    # `strike`), so the row existed solely to appear as a duplicate of `free` in
    # the console's tier list, where it read as a second plan sharing one port.
    #
    # `ECO_PASS` is NOT renamed: it is the free plan's credential, and its name
    # is on the box, in secrets.env.age and in the running services. The ROW is
    # what went, not the password. On-box unit names (`shadowsocks-eco`,
    # `tc-eco-cap`) likewise stay — they are the free plan's infrastructure and
    # renaming them would mean new ports and units for no product change.
    #
    # `stealth` is RETIRED and deliberately NOT seeded (docs/business/04-tiers.md
    # §4.2.4): it was merged into `strike`, which keeps its name, its password
    # and its UoT endpoint because a code in the field already carries
    # `tier: "strike"` and resolves against this row by that string. The paid
    # tier's cap is now 100mbit (was 200 in `04-tc.sh`).
    #
    # NOTE: this loop does not DELETE a `stealth` row that a previous run seeded.
    # If live codes carry that string they must keep resolving
    # (docs/business/04-tiers.md §4.6), so removing the row is an operator
    # decision made with the console in front of them — not a side effect of
    # re-running a seed script. The probe that decides it is in
    # docs/operate/CLAIMS.md §5.
    #
    # `budget` is the THIRD plan (added 2026-11-12, §4.2.5) — a paid rung on its
    # OWN port and credential, not a re-seeded stealth. It is seeded like the
    # others: one row, its own `uot_port`, advertised UDP. The row string is
    # `budget` and that is the frozen name a code carries, because activation and
    # heartbeat resolve a tier by looking that string up in this collection.
    #
    # EACH PLAN'S UoT PORT COMES FROM ITS OWN VARIABLE, in a dict keyed by row
    # rather than by an `if` — the previous two-way conditional was correct only
    # while there were exactly two plans, and a third would have silently been
    # given the free plan's listener. The failure that produces is not a crash:
    # it is Budget clients handshaking against a listener holding ECO_PASS, so
    # TCP works and every game silently fails.
    uot_port_for = {
        "free":   uot_port_free,
        "strike": uot_port,
        "budget": uot_port_budget,
    }
    for t, pw_key, port in [("free", "ECO_PASS", 8443),
                            ("budget", "BUDGET_PASS", 8448),
                            ("strike", "STRIKE_PASS", 8445)]:
        pw = os.environ.get(pw_key, "")
        if not pw:
            log(f"  {t}: no password found — skipping")
            continue
        # Every plan gets UDP. The port differs per plan because the listener's
        # credentials differ — see the note above.
        udp = uot_enabled
        cfg_dict = {
            "server": DOMAIN, "server_port": port,
            "password": pw, "method": SS_METHOD,
        }
        if udp:
            cfg_dict["uot_port"] = uot_port_for[t]
        config_str = json.dumps(cfg_dict)
        body = {"tier": t, "config": config_str, "active": True, "udp_relay": udp}

        # ── Idempotent upsert ──
        # IMPORTANT: always POSTing new records created duplicates on re-runs,
        # and activation/heartbeat read the FIRST match — stale passwords were
        # served to clients after re-deploys (see FIXES.md).
        existing = api("GET", f"/api/collections/tier_configs/records?filter=(tier='{t}')&perPage=100")
        items = existing.get("items", []) if isinstance(existing, dict) else []
        # Delete older duplicates, keeping only the newest record for the tier.
        if len(items) > 1:
            items.sort(key=lambda r: r.get("created", ""))
            for dup in items[:-1]:
                resp = api("DELETE", f"/api/collections/tier_configs/records/{dup['id']}")
                log(f"  {t}: removed duplicate record {dup['id'][:12]} ({resp.get('code', 'ok')})")
        if items:
            rid = items[-1]["id"]
            resp = api("PATCH", f"/api/collections/tier_configs/records/{rid}", body)
            log(f"  {t}: {'updated ' + rid[:12] if resp.get('id') else 'UPDATE FAILED: ' + str(resp.get('message', resp))}")
        else:
            resp = api("POST", "/api/collections/tier_configs/records", body)
            log(f"  {t}: {'seeded' if resp.get('id') else 'CREATE FAILED: ' + str(resp.get('message', resp))}")
        tiers_seeded += 1
else:
    log("  No tier passwords found in environment or /root/.tier_passwords — skipping tier config seeding")
    log("  This is expected on a fresh deploy without secrets.env.age.")
    log("  Run 02-shadowsocks.sh first or provide secrets.env.age with tier passwords.")

if tiers_seeded == 0:
    log("  ✗ No tier configs were seeded.")
    SCHEMA_ERRORS += 1

def verify_end_to_end():
    """Throwaway end-to-end activation check against the public API.

    Ported from the now-retired seed-live.py, whose only unique value was this
    routine. It creates a temporary eco code, activates it through the real
    /api/activate endpoint with a synthetic fingerprint, prints what came back,
    and deletes the code. A hub that seeds "successfully" but cannot complete an
    activation is not a working hub, and nothing else in the deploy path
    exercises that path end to end.

    Safe to run repeatedly: the code is created and deleted within the call, and
    the synthetic fingerprint is random so it never collides with a real device.
    """
    log("── End-to-end verification ──")
    test_code = make_test_code()
    r = api("POST", "/api/collections/codes/records",
            # The FREE row, not `eco`: this exercises a tier a real student can
            # be on. It also means the end-to-end check fails loudly if the free
            # row is ever missing, which is the row the whole funnel depends on.
            {"code": test_code, "tier": "free", "used": False, "suspended": False})
    if not r.get("id"):
        log(f"  ✗ could not create test code: {json.dumps(r)[:200]}")
        return False
    test_id = r["id"]
    try:
        act = api("POST", "/api/activate",
                  {"code": test_code,
                   "fingerprint": "verifyfp-" + secrets.token_hex(16)})
        if act.get("code") == 200 and act.get("server_config"):
            sc = act["server_config"]
            log(f"  ✓ activation OK -> {sc['server']}:{sc['server_port']} "
                f"{sc['method']} udp_relay={act.get('udp_relay')} "
                f"uot_port={sc.get('uot_port', 0)}")
            return True
        log(f"  ✗ activation FAILED -> {json.dumps(act)[:300]}")
        return False
    finally:
        # Always clean up, even if the assertion above raised — a leftover test
        # code would inflate the live code count and pollute the middleman's
        # inventory.
        api("DELETE", f"/api/collections/codes/records/{test_id}")
        log("  test code deleted")


def make_test_code():
    """A valid Luhn-mod-N code in the RQ-XXXX-XXXX-XXXX-C form.

    Must pass the same checksum the hooks enforce, or the activation test would
    fail on 'Invalid code format' and look like a hub fault.
    """
    def segment():
        return "".join(secrets.choice(CHARSET) for _ in range(4))
    body = "RQ" + segment() + segment() + segment()
    digits = [CHARSET.index(ch) for ch in body]
    total, alt = 0, False
    for d in reversed(digits):
        v = d * 2 if alt else d
        if v >= N:
            v = v - N + 1
        total += v
        alt = not alt
    check = CHARSET[(N - (total % N)) % N]
    return f"{body[:2]}-{body[2:6]}-{body[6:10]}-{body[10:14]}-{check}"


log("✓ Bootstrap complete")

# End-to-end verification. Opt-in via VERIFY=1 because it writes a temporary
# code; the default deploy path should not mutate the codes collection.
if SCHEMA_ERRORS == 0 and os.environ.get("VERIFY", "0") == "1":
    if verify_end_to_end():
        log("✓ End-to-end activation verified")
    else:
        log("✗ End-to-end activation FAILED — the hub seeds but does not serve.")
        SCHEMA_ERRORS += 1
elif SCHEMA_ERRORS == 0:
    log("  (skipping end-to-end verification; set VERIFY=1 to run it)")

if SCHEMA_ERRORS:
    log(f"✗ Bootstrap finished with {SCHEMA_ERRORS} error(s) — the hub is NOT usable.")
    log("  Collections missing or unseeded; hooks will fail with 500s.")
    sys.exit(1)
