#!/usr/bin/env bash
# Section 71 -- "days left" and "expired" mean one thing in the hub, console and client
#
# R14/R16. Expiry is computed in three languages from the same instant and none
# imports another: the hub's `days_remaining`, the console's `remainingText`, and
# the client's `expiry::parse`. A `<` vs `<=`, or a floor where the others ceil,
# makes the console say "1d" while the client says "expires today" -- and the
# student and the reseller disagree about the same code. That is a lying label
# spread across a language boundary, which is the incident class §58 guards for
# liveness and nothing guarded for expiry.
#
# This runs `expiry-consistency.js`, which lifts the hub's `days_remaining` IIFE
# and the console's `remainingText` and drives the same boundary instants through
# both, and reads the client's rounding rule (`ceil(hours/24)`, `expires <= now`)
# out of expiry.rs rather than restating it.
#
# OBSERVED FAILING before it was kept: changing the hub's `Math.ceil` to
# `Math.floor` produced five BAD lines, including
#   BAD hub and client DISAGREE about 1 ms in the future: hub 0d, client 1d
# Restored; the hook's md5 returned to its committed value.
section_71() {
    echo "71. Days-left and expiry agree across the hub, the console and the client"

    local EX_CHECK="$REPO/server/scripts/expiry-consistency.js"
    if [ ! -f "$EX_CHECK" ]; then
        bad "expiry-consistency.js is missing -- the three layers could disagree about when a code expires"
    elif ! command -v node >/dev/null 2>&1; then
        warn "node is unavailable -- cannot compare the three expiry computations"
    else
        local ex_out
        if ex_out=$(node "$EX_CHECK" 2>&1); then
            ok "expiry semantics agree across all three layers ($(printf '%s' "$ex_out" | grep -c '^  OK') assertions)"
        else
            while IFS= read -r line; do
                [ -z "$line" ] && continue
                bad "$(printf '%s' "$line" | sed 's/^ *BAD *//')"
            done <<< "$(printf '%s' "$ex_out" | grep 'BAD')"
        fi
    fi
}
