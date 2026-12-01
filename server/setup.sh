#!/usr/bin/env bash
# Chrysalis Modular VPS Setup — Orchestrator
# Usage:
#   1. scp -r server root@your-vps:/root/server/          (no key file — see below)
#   2. ssh root@your-vps "CHRYSALIS_SECRETS_PASSPHRASE_FILE=/root/pw /root/server/setup.sh"
#
# Secrets are auto-decrypted from secrets.env.age using a PASSPHRASE.
# See docs/operate/SECRETS-MANAGEMENT.md for setup instructions.
#
# Each module is idempotent and can be re-run independently.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MODULES_DIR="${SCRIPT_DIR}/modules"
LOGFILE="/var/log/myvpn-setup.log"

# ── Colors ──
RED='\033[0;31m'; GREEN='\033[0;32m'; YELLOW='\033[1;33m'; NC='\033[0m'

log()  { echo -e "${GREEN}[$(date +%H:%M:%S)]${NC} $*" | tee -a "$LOGFILE"; }
warn() { echo -e "${YELLOW}[WARN]${NC} $*" | tee -a "$LOGFILE"; }
fail() { echo -e "${RED}[FAIL]${NC} $*" | tee -a "$LOGFILE"; exit 1; }

# ── Passphrase-encrypted secrets auto-decrypt ──
# Decrypts secrets.env.age at startup so all modules see the credentials.
#
# HISTORY: this used an age KEYPAIR (`age -d -i age-key.txt`, or $AGE_KEY). The
# private half lived in the gitignored `age-key.txt`, was lost with the rest of
# the gitignored working tree, and was only recovered because a copy happened to
# still be on the deployed host. A secret recoverable only from a box you might
# delete is not a backup, so the file is now encrypted to a PASSPHRASE and the
# ciphertext is committed. Nothing in this script reads a key file any more.
#
# Passphrase sources (in order of precedence):
#   1. CHRYSALIS_SECRETS_PASSPHRASE       — the passphrase itself
#   2. CHRYSALIS_SECRETS_PASSPHRASE_FILE  — a file containing it
# If neither is set, the deploy FAILS. There is no prompt: this script runs
# non-interactively over ssh and in CI, where a prompt would hang forever.
#
# ⚠️  age has NO non-interactive passphrase input. It opens /dev/tty directly and
# ignores stdin, so the passphrase is delivered through a pty allocated by
# `script(1)`. Verified against age 1.3.2 — see server/scripts/secrets-encrypt.sh
# for the evidence. `script` comes from util-linux and is present on Ubuntu
# 22.04 (verified: `script --version` → util-linux 2.42.4).
#
# FIX: Uses temp file instead of process substitution (source <(cmd)).
# Process substitution is unreliable in non-interactive SSH sessions —
# variables may appear sourced (exit 0) without actually loading.
# See docs/reference/FIXES.md entry S9 for details.
SECRETS_FILE="${SCRIPT_DIR}/secrets.env.age"

# Ensure age is installed before attempting decryption
if [ -f "$SECRETS_FILE" ]; then
    if ! command -v age &>/dev/null; then
        log "Installing age (required for secrets decryption)..."
        apt-get update -qq && apt-get install -y -qq age 2>/dev/null || \
            fail "Failed to install age. Install manually: apt-get install age"
    fi

    log "Decrypting ${SECRETS_FILE}..."
    SECRETS_TMP="/tmp/.secrets-$$.env"

    # Resolve the passphrase SOURCE without ever echoing the value.
    if [ -n "${CHRYSALIS_SECRETS_PASSPHRASE:-}" ]; then
        PASSPHRASE_FEED="${CHRYSALIS_SECRETS_PASSPHRASE}"
        PASSPHRASE_SRC="CHRYSALIS_SECRETS_PASSPHRASE"
    elif [ -n "${CHRYSALIS_SECRETS_PASSPHRASE_FILE:-}" ]; then
        [ -f "${CHRYSALIS_SECRETS_PASSPHRASE_FILE}" ] || \
            fail "CHRYSALIS_SECRETS_PASSPHRASE_FILE is not a file: ${CHRYSALIS_SECRETS_PASSPHRASE_FILE}"
        PASSPHRASE_FEED="$(cat "${CHRYSALIS_SECRETS_PASSPHRASE_FILE}")"
        PASSPHRASE_SRC="CHRYSALIS_SECRETS_PASSPHRASE_FILE"

    # DEPRECATED ALIAS: the pre-rename names are still accepted, because a host
    # that has not been re-provisioned passes them and a mid-upgrade deploy must
    # not fail on a variable name. See docs/reference/NAME-MIGRATION.md.
    elif [ -n "${LOCUS_SECRETS_PASSPHRASE:-}" ]; then
        PASSPHRASE_FEED="${LOCUS_SECRETS_PASSPHRASE}"
        PASSPHRASE_SRC="LOCUS_SECRETS_PASSPHRASE (deprecated alias)"
    elif [ -n "${LOCUS_SECRETS_PASSPHRASE_FILE:-}" ]; then
        [ -f "${LOCUS_SECRETS_PASSPHRASE_FILE}" ] || \
            fail "LOCUS_SECRETS_PASSPHRASE_FILE is not a file: ${LOCUS_SECRETS_PASSPHRASE_FILE}"
        PASSPHRASE_FEED="$(cat "${LOCUS_SECRETS_PASSPHRASE_FILE}")"
        PASSPHRASE_SRC="LOCUS_SECRETS_PASSPHRASE_FILE (deprecated alias)"
    else
        cat >&2 << 'KEYERR'

╔══════════════════════════════════════════════════════════════╗
║  FATAL: secrets.env.age found but no passphrase available.  ║
║                                                            ║
║  Provide it in one of these ways:                          ║
║    1. Set CHRYSALIS_SECRETS_PASSPHRASE=<passphrase>            ║
║    2. Set CHRYSALIS_SECRETS_PASSPHRASE_FILE=<path>             ║
║                                                            ║
║  There is deliberately NO prompt: this script runs          ║
║  non-interactively, where a prompt would hang.              ║
║                                                            ║
║  See SECRETS-MANAGEMENT.md in docs/operate/ for setup.     ║
╚══════════════════════════════════════════════════════════════╝
KEYERR
        fail "No passphrase available for secrets.env.age"
    fi

    [ -n "$PASSPHRASE_FEED" ] || fail "Passphrase source ${PASSPHRASE_SRC} is EMPTY."
    command -v script &>/dev/null || \
        fail "'script' (util-linux) is required to decrypt secrets. Install: apt-get install bsdutils"

    # age reads the passphrase from a terminal, so give it one. The pty transcript
    # goes to /dev/null so the passphrase never lands in a file, and stdout is
    # discarded because a pty echoes what it reads.
    if ! printf '%s\n' "$PASSPHRASE_FEED" | \
         script -qec "age -d -o '$SECRETS_TMP' '$SECRETS_FILE'" /dev/null >/dev/null 2>&1; then
        rm -f "$SECRETS_TMP"
        fail "Failed to decrypt secrets from ${PASSPHRASE_SRC}. Wrong passphrase, or corrupt ${SECRETS_FILE##*/}."
    fi
    unset PASSPHRASE_FEED

    # Source from temp file (reliable in all shell environments)
    #
    # DOMAIN PRECEDENCE — the explicit one wins.
    #
    # `set -a` + `source` makes every line in the bundle an ASSIGNMENT, and a
    # plain assignment OVERWRITES whatever the caller passed. Measured
    # 2026-11-07: `DOMAIN=x /root/server/setup.sh` with a bundle containing
    # `DOMAIN=y` deployed `y` silently — no warning, no prompt, and the only
    # symptom is a hub on a hostname the client does not dial. That bit during
    # the school-network deploy: the committed bundle said
    # `networkingguides.duckdns.org` (the LEGACY name, which pre-3.3.2 builds
    # dial) while `contract::HUB_URL` — what every current client dials — is
    # `networkingguides.jadedns.uk`. Deploying the bundle verbatim would have
    # built a correct hub at a name nobody dials.
    #
    # So DOMAIN is captured first and restored after sourcing: an inline
    # `DOMAIN=...` overrides the bundle, and the bundle supplies the default
    # when the caller says nothing. The other variables keep last-writer-wins,
    # which is what a secrets file is for.
    DOMAIN_EXPLICIT="${DOMAIN:-}"
    # READ THE BUNDLE LITERALLY, NOT WITH `source`.
    #
    # `source` PARSES each line as shell, so a value containing `$` is expanded.
    # VPS_PW contains a literal `$`, and under `set -u` the deploy died with
    # "/tmp/.secrets-3709.env: line 49: Zy6N: unbound variable" — measured on a
    # real deploy 2026-11-07. A generated password is allowed to contain any
    # printable character; the secrets file format does not get to forbid it.
    #
    # This reads KEY=value honestly: split on the FIRST `=`, take the rest
    # verbatim (no quoting, no expansion, no comment interpretation inside a
    # value), skip blanks and `#` lines, and export each pair. Verified to
    # reproduce a 16-byte VPS_PW byte-for-byte where `source` fails outright.
    #
    # Anything that is neither a comment nor KEY=value is REPORTED rather than
    # silently ignored, so a malformed bundle fails loudly here instead of
    # producing a half-populated environment that installs and then breaks.
    if [ ! -r "$SECRETS_TMP" ]; then
        fail "decrypted secrets file is unreadable: ${SECRETS_TMP}"
    fi
    while IFS= read -r _line || [ -n "$_line" ]; do
        case "$_line" in
            ''|'#'*) continue ;;
        esac
        case "$_line" in
            [A-Za-z_][A-Za-z0-9_]*=*)
                _k="${_line%%=*}"
                _v="${_line#*=}"
                export "$_k=$_v"
                ;;
            *)
                rm -f "$SECRETS_TMP"
                fail "malformed line in secrets (expected KEY=value): ${_line%%=*}"
                ;;
        esac
    done < "$SECRETS_TMP"
    unset _line _k _v
    rm -f "$SECRETS_TMP"

    if [ -n "$DOMAIN_EXPLICIT" ]; then
        if [ -n "${DOMAIN:-}" ] && [ "$DOMAIN_EXPLICIT" != "$DOMAIN" ]; then
            log "  DOMAIN: using the explicit '${DOMAIN_EXPLICIT}' (secrets.env.age says '${DOMAIN}')"
        fi
        DOMAIN="$DOMAIN_EXPLICIT"
        export DOMAIN
    fi
    unset DOMAIN_EXPLICIT

    # ── VPS_PW is root SSH and must NOT ride along in every child process ──
    # It lives in the bundle deliberately (an agent deploying needs it to reach
    # the box). But `set -a` above exported it, so without this it would appear in
    # /proc/<pid>/environ of every module, hook, and engine this deploy starts,
    # for the duration of the deploy — a far wider audience than "whoever ran
    # setup.sh". Take it back out of the environment and hand it to the few
    # callers that need it explicitly. See docs/operate/SECRETS-MANAGEMENT.md.
    if [ -n "${VPS_PW:-}" ]; then
        VPS_PW_LOCAL="$VPS_PW"
        unset VPS_PW
        log "  VPS_PW sourced but not exported (root SSH stays out of child envs)"
    fi
    log "✓ Secrets decrypted from ${SECRETS_FILE}"
fi

# ── Required variables (may be set by decrypted secrets or environment) ──
: "${DOMAIN:?DOMAIN is required (e.g. networkingguides.jadedns.uk)}"
: "${FORCE:=}"  # Set to 1 to continue on module failure

# ── Deployment toggles (resolved once, exported to every module) ──
# These MUST be exported: run_module runs each module as a child process and
# only forwards DOMAIN/FORCE inline. Without exporting these, setup.sh would
# honour ENABLE_UOT=0 in its own summary while the modules that actually act on
# it (02-shadowsocks, 08-firewall, 06-pocketbase/seed-pb) still saw the default
# and enabled the feature — a silently half-applied opt-out.
: "${ENABLE_UOT:=1}"          # 1 = install the per-plan UDP-over-TCP listeners
: "${UOT_PORT:=8446}"           # the PAID plan's UDP-over-TCP listener (Full)
: "${UOT_PORT_FREE:=8447}"      # the FREE plan's UDP-over-TCP listener (capped 1 Mbps)
: "${UOT_PORT_BUDGET:=8449}"    # the BUDGET plan's UDP-over-TCP listener (capped 25 Mbps)
: "${SKIP_CONSOLE:=0}"        # 1 = skip deploying the admin console
export ENABLE_UOT UOT_PORT UOT_PORT_FREE UOT_PORT_BUDGET SKIP_CONSOLE

# ── Shadowsocks cipher (must be forwarded, not just exported up-chain) ──
# Module 00 defines SS_METHOD/SS_KEY_BYTES and exports them, but run_module runs
# each module as a SEPARATE child process, so an export in 00 never reaches 02.
# Module 02 builds the tier JSON and the UoT sing-box JSON from SS_METHOD, so
# without this it dies on set -u with "SS_METHOD: unbound variable" (found on a
# live fresh deploy). The default mirrors module 00 exactly; keeping the same
# expression in one place is what stops the two from drifting.
#
# Set SS_METHOD in the environment to override, e.g.
#   SS_METHOD=2022-blake3-chacha20-poly1305 bash setup.sh
: "${SS_METHOD:=2022-blake3-aes-256-gcm}"
case "$SS_METHOD" in
    2022-blake3-aes-256-gcm|2022-blake3-chacha20-poly1305) : "${SS_KEY_BYTES:=32}" ;;
    2022-blake3-aes-128-gcm)                               : "${SS_KEY_BYTES:=16}" ;;
esac
export SS_METHOD SS_KEY_BYTES

# ── Detect if running interactively ──
if [ -t 0 ]; then
    LOCAL_MODE=1
else
    LOCAL_MODE=0
fi

# ── Run a single module ──
# Returns the module exit code. Orchestrator handles failure logic.
run_module() {
    local module="$1"
    local name
    name="$(basename "$module" .sh)"

    log "──────────────────────────────────────────"
    log "▶ Module: ${name}"
    log "──────────────────────────────────────────"

    if [ ! -f "$module" ]; then
        warn "Module not found: ${module}. Skipping."
        return 0
    fi

    local exitcode=0
    # Use a temp file to capture exit code (more portable than PIPESTATUS in all shells)
    local rc_file
    rc_file=$(mktemp /tmp/myvpn-rc-XXXXXX)

    # Run module, tee output, capture exit code.
    # Deployment toggles are passed explicitly as well as being exported, so a
    # module can never silently act on the default when setup.sh was told
    # otherwise (see the toggle block near the top).
    DOMAIN="$DOMAIN" FORCE="$FORCE" \
    ENABLE_UOT="$ENABLE_UOT" UOT_PORT="$UOT_PORT" UOT_PORT_FREE="$UOT_PORT_FREE" SKIP_CONSOLE="$SKIP_CONSOLE" \
    SS_METHOD="$SS_METHOD" SS_KEY_BYTES="$SS_KEY_BYTES" \
    CANONICAL_DOMAIN="${CANONICAL_DOMAIN:-}" LEGACY_DOMAIN="${LEGACY_DOMAIN:-}" \
    LANDING_DOMAIN="${LANDING_DOMAIN:-}" HUB_ALIAS_DOMAIN="${HUB_ALIAS_DOMAIN:-}" \
    bash "$module" 2>&1 | tee -a "$LOGFILE"
    # shellcheck disable=SC2320
    exitcode=${PIPESTATUS[0]:-$?}

    rm -f "$rc_file"

    if [ "$exitcode" -ne 0 ]; then
        if [ "$FORCE" = "1" ]; then
            warn "Module ${name} failed (exit ${exitcode}) but --force is set. Continuing."
        else
            fail "Module ${name} failed (exit ${exitcode}). Aborting. Run with FORCE=1 to ignore."
        fi
    fi
    log "✓ Module ${name} completed successfully."
    return "$exitcode"
}

# ── Show header ──
cat << EOF
╔═══════════════════════════════════════════╗
║     Chrysalis VPS — Modular Setup             ║
║     Domain: ${DOMAIN}                      ║
╚═══════════════════════════════════════════╝
EOF

log "Starting modular VPS setup..."
log "OS: $(uname -a)"
log "Mode: $([ "$LOCAL_MODE" = 1 ] && echo 'interactive' || echo 'non-interactive/SSH pipe')"

# ── Verify modules directory ──
if [ ! -d "$MODULES_DIR" ]; then
    fail "Modules directory not found: ${MODULES_DIR}"
fi

# ── Cross-language consistency check (pre-flight) ──
#
# Runs BEFORE any module, because it checks the SOURCE, not the host: the
# platform-key list, the frozen wire names, hook-written fields vs the schema,
# the single cipher definition, and Windows-illegal tracked paths.
#
# Every one of this project's worst bugs was a value that had to agree across
# Rust / goja JS / Python / shell with nothing enforcing it — `uot_port` vs
# `server_port_uot`, `download_<platform>` vs `update_<platform>`, the
# `unbound_at` columns that were written for months into nothing. Catching drift
# here is the difference between a failed deploy and a fleet-wide silent no-op.
#
# Non-fatal by design: a stale CHECK SCRIPT should not block a legitimate
# deploy, so a failure warns loudly and the deploy continues. To make it a hard
# gate, set STRICT_CONSISTENCY=1.
CONSISTENCY_CHECK="${SCRIPT_DIR}/scripts/check-consistency.sh"
#
# The check compares files against EACH OTHER across the whole tree — `docs/`
# against `client/`, `server/` against `docs/state.toml` — so it can only tell
# you anything when run from a full checkout. The hub holds `/root/server/`,
# which has no `docs/`, and running it there reports
#   "state.toml : <missing>" → "landing hostname could not be read"
# on a tree that is entirely correct. That false BAD was observed on
# 2026-10-05 and is worse than no check at all: it makes the one warning that
# must never be ignored into routine noise (docs/reference/DEBUGGING-METHOD.md
# §7's lesson). So the pre-flight is SKIPPED where it cannot be conclusive, and
# the run says which of the two it did.
if [ -f "$CONSISTENCY_CHECK" ] && [ -d "${SCRIPT_DIR}/../docs" ]; then
    log "Running pre-flight consistency check..."
    if bash "$CONSISTENCY_CHECK" 2>&1 | tee -a "$LOGFILE"; then
        log "✓ Consistency check passed"
    else
        if [ "${STRICT_CONSISTENCY:-0}" = "1" ]; then
            fail "Consistency check FAILED and STRICT_CONSISTENCY=1. Aborting.
     Fix the drift above, or unset STRICT_CONSISTENCY to deploy anyway."
        fi
        warn "Consistency check FAILED — deploying anyway (set STRICT_CONSISTENCY=1"
        warn "to make this fatal). The BAD lines above are real drift; a value that"
        warn "must agree across languages does not."
    fi
elif [ -f "$CONSISTENCY_CHECK" ]; then
    log "Pre-flight consistency check SKIPPED: no docs/ beside ${SCRIPT_DIR}."
    log "  The check compares the whole tree, so it is only meaningful in a full"
    log "  checkout. Run it there (bash server/scripts/check-consistency.sh)"
    log "  before deploying — it is a BUILD gate, not a hub-side one."
else
    warn "Consistency check not found at ${CONSISTENCY_CHECK} — skipping"
fi

# ── Resolve ADMIN_API_TOKEN BEFORE the modules run ──
#
# This MUST happen before the module loop, not after it. `chrysalis-fetch.service`
# (installed and started by module 05) reads ADMIN_API_TOKEN from
# /etc/environment via EnvironmentFile= and REFUSES TO START without it. The
# token used to be written after the loop, so on a FIRST deploy the file did
# not exist yet, the service crash-looped with "ADMIN_API_TOKEN is not set",
# and module 05 failed its is-active check and aborted the deploy. A re-run
# against an already-provisioned host masked it, which is why it survived.
#
# Upstream (the SSH environment) wins if set; otherwise the decrypted secrets
# have already populated it; otherwise it is a hard failure unless
# ALLOW_GENERATED_ADMIN_TOKEN=1.
ADMIN_API_TOKEN_FILE="/root/.admin_api_token"
if [ -n "${ADMIN_API_TOKEN:-}" ]; then
    # Use pre-configured value (from decrypted secrets, env, or fallback)
    echo "$ADMIN_API_TOKEN" > "$ADMIN_API_TOKEN_FILE"
    chmod 600 "$ADMIN_API_TOKEN_FILE"
    if ! grep -q "ADMIN_API_TOKEN" /etc/environment 2>/dev/null; then
        echo "ADMIN_API_TOKEN=${ADMIN_API_TOKEN}" >> /etc/environment
    fi
    log "✓ ADMIN_API_TOKEN configured from secrets"
elif [ -f "$ADMIN_API_TOKEN_FILE" ]; then
    # Already resolved on an earlier run — reuse it and make sure
    # /etc/environment carries it (a host that lost the line would otherwise
    # start a fetch service with no token).
    ADMIN_API_TOKEN=$(cat "$ADMIN_API_TOKEN_FILE")
    if ! grep -q "ADMIN_API_TOKEN" /etc/environment 2>/dev/null; then
        echo "ADMIN_API_TOKEN=${ADMIN_API_TOKEN}" >> /etc/environment
    fi
    log "ADMIN_API_TOKEN loaded from ${ADMIN_API_TOKEN_FILE}"
else
    # Fallback: generate a random token if no secrets file was used.
    #
    # Like the tier passwords and PB_ADMIN_PASS, this is a FLEET-WIDE secret:
    # it authenticates the /api/admin/* hub endpoints (unbind, code generation)
    # and it is written into /etc/environment, where the hooks read it. A host
    # that invents its own token answers 401 to admin calls made with the
    # operator's recorded token -- an "admin console is broken" symptom whose
    # real cause is a diverged secret. So: opt-in only, never silent.
    if [ "${ALLOW_GENERATED_ADMIN_TOKEN:-0}" != "1" ]; then
        fail "ADMIN_API_TOKEN is not set and ${ADMIN_API_TOKEN_FILE} does not exist.
     Refusing to invent a fleet-wide secret.
     Fix: deploy via setup.sh so secrets.env.age is decrypted, or pass
     ADMIN_API_TOKEN=... explicitly, or set ALLOW_GENERATED_ADMIN_TOKEN=1 to
     generate one deliberately (you must then record it -- see
     docs/operate/SECRETS-MANAGEMENT.md -> \"Generated credentials write-back\")."
    fi
    ADMIN_API_TOKEN=$(openssl rand -base64 24 | tr '/+' '_-')
    echo "$ADMIN_API_TOKEN" > "$ADMIN_API_TOKEN_FILE"
    chmod 600 "$ADMIN_API_TOKEN_FILE"
    echo "ADMIN_API_TOKEN=${ADMIN_API_TOKEN}" >> /etc/environment
    log "✓ ADMIN_API_TOKEN GENERATED (random) and saved to ${ADMIN_API_TOKEN_FILE}"
    log "  ⚠  ALLOW_GENERATED_ADMIN_TOKEN=1 was set. This host DIVERGES from the"
    log "  ⚠  fleet until you complete the write-back in docs/operate/SECRETS-MANAGEMENT.md"
    ADMIN_TOKEN_GENERATED=1
fi

# ── Ordered module list ──
#
# NUMBERING HAS A GAP AT 03, AND ITS REASON IS UNKNOWN. The search is done and
# it is empty: `03-*.sh` has never existed in this repository's history (it is
# absent from the initial commit's file list, and
# `git log --all --oneline -- '*03-*.sh'` returns nothing), so there was no
# module removed and nothing to restore. The numbers after it were NOT shifted
# down, and that is the one thing worth preserving: moving 04..08 to close the
# hole would silently change what every old deploy log refers to.
#
# This file records the blank rather than a guess. If the absence is ever
# explained, the clause belongs here and in docs/CONTEXT.md, not in a commit
# message. Tracked as F-22 / U-06 in the 2026-11-22 documentation audit
# (gitignored scratch, so it is not a path a reader can follow; the reason this
# clause exists is here, which is where it was always meant to live).
MODULES=(
    "${MODULES_DIR}/00-env.sh"
    "${MODULES_DIR}/01-bbr.sh"
    "${MODULES_DIR}/02-shadowsocks.sh"
    "${MODULES_DIR}/04-tc.sh"
    "${MODULES_DIR}/05-caddy.sh"
    "${MODULES_DIR}/06-pocketbase.sh"
    "${MODULES_DIR}/07-backups.sh"
    # 09 before 08: the firewall module opens a port for the activation tunnel,
    # and it reads the port number from the same env the module itself uses. Run
    # after 02 because it needs `ssserver` installed, and after 06 so the
    # forwarder's upstream (:8090) exists before its unit is enabled.
    "${MODULES_DIR}/09-activation-tunnel.sh"
    "${MODULES_DIR}/08-firewall.sh"
)

# Verify all modules exist before starting
for mod in "${MODULES[@]}"; do
    if [ ! -f "$mod" ]; then
        fail "Required module not found: ${mod}. Aborting."
    fi
done
log "✓ All ${#MODULES[@]} modules found"

# ── Run modules sequentially ──
for mod in "${MODULES[@]}"; do
    run_module "$mod"
done

# ── Start Shadowsocks services (all modules done) ──
log "Starting Shadowsocks services..."
systemctl daemon-reload
for svc in shadowsocks-eco shadowsocks-strike; do
    if systemctl enable "$svc" 2>/dev/null; then
        log "  Enabled ${svc}"
    fi
done

# Start services and verify.
#
# ONE UoT UNIT PER PLAN (2026-10): `sing-box-uot-strike` (:8446, paid),
# `sing-box-uot-eco` (:8447, free) and `sing-box-uot-budget` (:8449, added
# 2026-11-12). This list still named the single retired
# `sing-box-uot` unit after the per-plan split, so a full deploy logged
#   "sing-box-uot failed to start"
# on a hub where UDP was in fact working, and then failed the smoke test on a
# service that no longer exists. A stale service name here is invisible from the
# repo — it only shows up as noise in deploy output and as a false critical
# failure, which is how a real failure gets missed later.
#
# `tc-eco-udp-cap` is listed with `tc-eco-cap` because the free plan's UDP
# carries the same 1 Mbps ceiling (04-tc.sh), and both must be applied after a
# reboot.
# `tc-budget-cap` / `tc-budget-udp-cap` follow the same rule for Budget's
# 25 Mbps (04-tc.sh): the UDP one is listed because Budget's UDP is SHAPED, so a
# reboot that lost it would leave an unshaped route around the plan's rate.
SERVICES="shadowsocks-eco shadowsocks-strike shadowsocks-budget tc-eco-cap tc-eco-udp-cap tc-strike-cap tc-budget-cap tc-budget-udp-cap"
if [ "${ENABLE_UOT:-1}" = "1" ]; then
    SERVICES="${SERVICES} sing-box-uot-strike sing-box-uot-eco sing-box-uot-budget"
fi
for svc in $SERVICES; do
    if systemctl start "$svc" 2>/dev/null; then
        log "  Started ${svc}"
    else
        warn "${svc} failed to start — check: journalctl -u ${svc} -n 20 --no-pager"
    fi
done

# ── Verify services ──
sleep 2
ALL_OK=true
for svc in $SERVICES; do
    if systemctl is-active --quiet "$svc"; then
        log "✓ ${svc} running"
    else
        warn "${svc} not running — check: journalctl -u ${svc} -n 20 --no-pager"
        ALL_OK=false
    fi
done

# Verify Caddy + PocketBase
for svc in caddy pocketbase; do
    if systemctl is-active --quiet "$svc"; then
        log "✓ ${svc} running"
    else
        warn "${svc} not running — check: journalctl -u ${svc} -n 20 --no-pager"
        ALL_OK=false
    fi
done

# ── Run post-deploy smoke test ──
# SCRIPT_DIR is ALREADY the scripts directory (line 13), and it is not redeclared
# here: this line used to set it to "$SCRIPT_DIR/scripts", one level too deep, so
# SMOKE_TEST and every path built from it afterwards resolved to
# server/scripts/scripts/… and did not exist. On a fresh box (2026-11-27) that
# silently skipped the smoke test AND the credential summary below.
SMOKE_TEST="${SCRIPT_DIR}/smoke-test.sh"
if [ -f "$SMOKE_TEST" ]; then
    log "Running post-deploy smoke test..."
    DOMAIN="$DOMAIN" ENABLE_UOT="$ENABLE_UOT" UOT_PORT="$UOT_PORT" UOT_PORT_FREE="$UOT_PORT_FREE" \
        bash "$SMOKE_TEST" 2>&1 | tee -a "$LOGFILE" || true
else
    warn "Smoke test script not found at ${SMOKE_TEST}"
fi

# ── Generate a first batch of activation codes (optional) ──
# A fresh hub with zero codes is not usable out of the box — the operator has
# to go and generate some before anything can be sold. Set FIRST_BATCH to mint
# them during deploy.
#
#   FIRST_BATCH=20                  free and strike each get 20 codes (Budget is console-minted)
#   FIRST_BATCH_FREE=50             per-tier overrides
#   FIRST_BATCH_STRIKE=10           (the paid tier's row name is `strike`)
#   FIRST_BATCH_MIDDLEMAN=Sarah     recorded against every code in the batch
#   FIRST_BATCH_EXPIRES=2027-09-19  optional expiry (YYYY-MM-DD)
#
# Idempotent by design: codes are minted ONCE and recorded in
# /root/.first_batch_done. Re-running setup.sh does not mint a second batch
# (which would silently create unsold inventory). Delete that file to re-arm.
generate_first_batch() {
    local marker="/root/.first_batch_done"
    local free_n="${FIRST_BATCH_FREE:-${FIRST_BATCH:-0}}"
    local strike_n="${FIRST_BATCH_STRIKE:-${FIRST_BATCH:-0}}"

    if [ "$free_n" = "0" ] && [ "$strike_n" = "0" ]; then
        return 0   # nothing requested
    fi

    if [ -f "$marker" ]; then
        log "First-batch codes already generated ($(cat "$marker")) — skipping."
        log "  To generate another batch, use the admin console, or remove ${marker}"
        return 0
    fi

    # The generator needs a PocketBase ADMIN JWT (not ADMIN_API_TOKEN — PB 0.22
    # rejects the latter for record access).
    local pb_token="" pb_email="" pb_pass=""
    if [ -f /root/.pb_admin_creds ]; then
        pb_token=$(grep '^PB_TOKEN=' /root/.pb_admin_creds | cut -d= -f2)
        pb_email=$(grep '^PB_ADMIN_EMAIL=' /root/.pb_admin_creds | cut -d= -f2)
        pb_pass=$(grep '^PB_ADMIN_PASS=' /root/.pb_admin_creds | cut -d= -f2)
    fi
    if [ -z "$pb_token" ] && [ -n "$pb_email" ] && [ -n "$pb_pass" ]; then
        pb_token=$(curl -sf -X POST "http://127.0.0.1:8090/api/admins/auth-with-password" \
            -H "Content-Type: application/json" \
            -d "{\"identity\":\"${pb_email}\",\"password\":\"${pb_pass}\"}" 2>/dev/null \
            | python3 -c "import sys,json; print(json.load(sys.stdin).get('token',''))" 2>/dev/null || echo "")
    fi
    if [ -z "$pb_token" ]; then
        warn "First-batch codes requested but no PocketBase admin token is available."
        warn "  Check /root/.pb_admin_creds, then generate codes from the admin console."
        return 0
    fi

    local gen="${SCRIPT_DIR}/../scripts/generate_codes.sh"
    if [ ! -f "$gen" ]; then
        warn "generate_codes.sh not found at ${gen} — generate codes from the admin console."
        return 0
    fi

    log "Generating first batch of activation codes..."
    local made=0
    for pair in "free:${free_n}" "strike:${strike_n}"; do
        local tier="${pair%%:*}" n="${pair##*:}"
        [ "$n" = "0" ] && continue
        log "  ${tier}: ${n} codes"
        if ( cd "${SCRIPT_DIR}/.." && ADMIN_TOKEN="$pb_token" \
             bash "$gen" "https://${DOMAIN}" "$pb_token" "$tier" "$n" ) >>"$LOGFILE" 2>&1; then
            made=$((made + n))
        else
            warn "  ${tier}: generation failed — see ${LOGFILE}. Use the admin console."
        fi
    done

    if [ "$made" -gt 0 ]; then
        # Stamp middleman/expiry on the batch, if asked for. Done through the
        # admin console API so it takes the same path the operator would (and
        # records code_events for each change).
        if [ -n "${FIRST_BATCH_MIDDLEMAN:-}" ] || [ -n "${FIRST_BATCH_EXPIRES:-}" ]; then
            python3 "${SCRIPT_DIR}/stamp-batch.py" "$ADMIN_API_TOKEN" \
                "${FIRST_BATCH_MIDDLEMAN:-}" "${FIRST_BATCH_EXPIRES:-}" >>"$LOGFILE" 2>&1 || \
                warn "  Could not stamp middleman/expiry — set them in the console."
        fi

        echo "generated ${made} codes ($(date -Is))" > "$marker"
        chmod 600 "$marker"
        log "✓ First batch generated: ${made} codes (recorded in ${marker})"
        log "  View, export and label them in the admin console → Codes & Clients"
    fi
}

generate_first_batch

# ── Write the single admin credentials file ──
# Runs LAST, after every secret exists (tier passwords from module 02,
# PB admin creds from module 06, /etc/environment from the block above,
# the fetch link secret from chrysalis-fetch's first run). Doing it here rather
# than inside a module guarantees nothing is missing yet.
#
# Written unconditionally -- including on a re-run -- so the file can never
# go stale, which is the failure mode /root/.pb_admin_creds hit.
CREDS_SCRIPT="${SCRIPT_DIR}/write-admin-credentials.sh"
if [ -f "$CREDS_SCRIPT" ]; then
    # Both flags are exported by the code that actually generated a secret,
    # and are the ONLY evidence of fleet divergence. Pass them through
    # explicitly so the file can say so rather than guess.
    TIER_PASSWORDS_GENERATED="${TIER_PASSWORDS_GENERATED:-0}" \
    ADMIN_TOKEN_GENERATED="${ADMIN_TOKEN_GENERATED:-0}" \
    DOMAIN="$DOMAIN" \
        bash "$CREDS_SCRIPT" 2>&1 | tee -a "$LOGFILE" || \
        warn "Could not write the admin credentials file — run it by hand: ${CREDS_SCRIPT}"
else
    warn "write-admin-credentials.sh not found at ${CREDS_SCRIPT} — skipping the"
    warn "credential summary. Credentials are still in their individual files."
fi

# ── Summary ──
log "══════════════════════════════════════════"
if [ "$ALL_OK" = true ]; then
    log "✅ Setup complete! All services running."
else
    log "⚠️  Setup finished with some issues. Review warnings above."
fi
log ""
log "═══════════════════════════════════════════"
log " WHAT WAS DEPLOYED (no manual steps needed)"
log "═══════════════════════════════════════════"
log ""
log "   Admin console:  https://${DOMAIN}/admin/"
log "     Sign in with the admin token: $(cat ${ADMIN_API_TOKEN_FILE} 2>/dev/null || echo '(see the file)')"
log "     Or bookmark:  https://${DOMAIN}/admin/?token=<token>"
log ""
log "   ALL credentials: /root/chrysalis-credentials.txt  (chmod 600)"
log "     Tier passwords, PB admin, admin token, B2, fetch secret — all in one"
log "     file, with where each value came from. Paste the tier passwords"
log "     straight into a Clash Verge Rev config."
log ""
log "   PocketBase UI:  https://${DOMAIN}/_/"
log "                   admin: $(grep '^PB_ADMIN_EMAIL=' /root/.pb_admin_creds 2>/dev/null | cut -d= -f2 || echo 'see /root/.pb_admin_creds')"
log ""
log "   Tier configs:   seeded automatically (free/budget/strike)"
log "   Backups:        pocketbase-backup.timer (hourly -> B2)"
log "   SSH access:     fail2ban protected (no ufw rate-limit on port 22)"
log ""
log "═══════════════════════════════════════════"
log " Service Summary"
log "═══════════════════════════════════════════"
log "   Domain:        ${DOMAIN}"
log "   Free port:     8443 (BBR, 1 Mbps tc)      [row: eco/free]"
log "   Budget port:   8448 (BBR+UDP, 25 Mbps tc) [row: budget]"
log "   Full port:     8445 (BBR+UDP, 100 Mbps tc) [row: strike]"
log "   Retired:       8444 (Stealth) — on an upgraded box, remove the old unit:"
log "                  systemctl disable --now shadowsocks-stealth"
if [ "${ENABLE_UOT:-1}" = "1" ]; then
log "   UoT (paid):    ${UOT_PORT:-8446} (TCP+UDP, UDP-over-TCP) — uncapped"
log "   UoT (free):    ${UOT_PORT_FREE:-8447} (TCP+UDP, UDP-over-TCP) — 1 Mbps cap"
log "   UoT (budget):  ${UOT_PORT_BUDGET:-8449} (TCP+UDP, UDP-over-TCP) — 25 Mbps cap"
else
log "   All UoT:       disabled (ENABLE_UOT=0)"
fi
log "   PocketBase:    https://${DOMAIN}/_/"
log "   Admin console: https://${DOMAIN}/admin/"
log "   Admin API:     ${ADMIN_API_TOKEN_FILE}"
log "   Log file:      ${LOGFILE}"
log ""
log "   Tier passwords:   /root/.tier_passwords"
log "   B2 credentials:   /root/.b2-creds"
log "   Admin creds:      /root/.pb_admin_creds"
log ""
log "   Smoke test:       /var/log/myvpn-smoke-test.log"
log ""
log "═══════════════════════════════════════════"
log " OPTIONAL (only if you want them)"
log "═══════════════════════════════════════════"
log ""
if [ -f /root/.first_batch_done ]; then
log "   First-batch codes were generated ($(cat /root/.first_batch_done))."
log "   Print them:    ./scripts/print_codes.sh <tier>-codes.txt out.pdf"
log "   Manage them:   admin console -> Codes & Clients"
else
log "   Issue codes when you are ready:"
log "     * Console:    Codes & Clients -> Generate (recommended)"
log "     * Or deploy with a batch next time:"
log "         FIRST_BATCH=50 FIRST_BATCH_MIDDLEMAN=Sarah setup.sh"
log "     * Or from your workstation:"
log "         ./scripts/generate_codes.sh https://${DOMAIN} <PB_ADMIN_JWT> free 50"
log "         ./scripts/generate_codes.sh https://${DOMAIN} <PB_ADMIN_JWT> strike 20   # paid"
log "       (PB_ADMIN_JWT is the PB_TOKEN line in /root/.pb_admin_creds —"
log "        the ADMIN_API_TOKEN is rejected for record access by PB 0.22)"
fi
log ""
log "   Publish a client release: tag v* -> CI -> server/scripts/publish-release.sh"
log ""
log "═══════════════════════════════════════════"
log "══════════════════════════════════════════"
