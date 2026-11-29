#!/usr/bin/env bash
# Section 73 -- 0, -1 and "absent" are three different things
#
# The live sweep on 2026-11-29 called every admin action and found two:
#
#   * `codes.generate` with `count: 0` MINTED A CODE. `parseInt(body.count || "1")`
#     turns a request for zero into one, because `0 || "1"` is `"1"`, so the
#     `count < 1` guard never saw the 0. The result was an unlabelled, sellable
#     code (RQ-DWHT-FCS8-99TM-E) from a request that asked for none.
#   * `codes.list` with a NEGATIVE `expiring_within_days` listed everything, while
#     its own comment said a negative value "is refused" -- a comment asserting
#     behaviour the code did not have, the same class as a lying label.
#   * `codes.expire` stored any non-empty string verbatim (LE-407). No operator
#     path reached it, but an unparseable date is read as "no expiry" by the
#     heartbeat, null by codes.list and Unknown by the client -- a date shown in
#     the console that silently does not exist. Now validated and canonicalised.
#
# Both are the falsy-zero family that also produced the live `setIfPresent` and
# `first_seen_at` bugs: a value that is legitimate-but-falsy read as "absent". A
# suite that never sends 0 cannot see it, so this runs `request-params.js`, which
# drives the REAL handlers with 0 / -1 / absent / out-of-range and asserts the
# documented outcome for each.
#
# OBSERVED FAILING before it was kept: reverting both fixes produced
#   BAD generate(count: 0) ... a request for zero codes minted one
#   BAD codes.list(window: -1) ... it listed everything instead of refusing
# Restored; the hook's md5 returned to its committed value.
section_73() {
    echo "73. Request parameters treat 0, -1 and absent as different things"

    local RP_CHECK="$REPO/server/scripts/request-params.js"
    if [ ! -f "$RP_CHECK" ]; then
        bad "request-params.js is missing -- a request for zero codes could mint one again"
    elif ! command -v node >/dev/null 2>&1; then
        warn "node is unavailable -- cannot drive the request-parameter edge cases"
    else
        local rp_out
        if rp_out=$(node "$RP_CHECK" 2>&1); then
            ok "request-parameter edge cases behave ($(printf '%s' "$rp_out" | grep -c '^  OK') assertions)"
        else
            while IFS= read -r line; do
                [ -z "$line" ] && continue
                bad "$(printf '%s' "$line" | sed 's/^ *BAD *//')"
            done <<< "$(printf '%s' "$rp_out" | grep 'BAD')"
        fi
    fi
}
