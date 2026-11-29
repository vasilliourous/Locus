#!/usr/bin/env bash
# Section 70 -- the override flag has a setter, a reader and a clearer, in both directions
#
# R13. The release eviction fails in TWO directions and neither is visible to a
# label test: the probe can alert FOREVER after the situation resolved (an
# operator learns to ignore it), or LOSE the alert while the override is still in
# force (a pinned code reported healthy). `state-matrix.js` (§67) proves the
# resulting LABEL, which can be right while the flag is wrong -- the C5 lesson.
#
# This runs `flag-lifecycle.js`, which drives the REAL `codes.release`,
# `codes.reactivate` and `codes.override` handlers against a stub record and then
# evaluates the probe's OWN `hasOverride` expression (lifted from
# session_probe.pb.js, not restated) against the fields those handlers leave.
#
# OBSERVED FAILING before it was kept: deleting the `force_state` clear from
# codes.reactivate produced
#   BAD reactivate clears force_state, evict_requested_at AND evict_reason — got {"f":"released",...}
#   BAD the probe STOPS alerting after reactivate (no forever-alert) — got true
# Restored; the hook's md5 returned to its committed value. A guard that cannot
# fail reads exactly like one that passed.
section_70() {
    echo "70. The override flag is set, read, and cleared — in both directions"

    local FL_CHECK="$REPO/server/scripts/flag-lifecycle.js"
    if [ ! -f "$FL_CHECK" ]; then
        bad "flag-lifecycle.js is missing -- the probe could alert forever, or lose an alert, with nothing to notice"
    elif ! command -v node >/dev/null 2>&1; then
        warn "node is unavailable -- cannot drive the override flag lifecycle"
    else
        local fl_out
        if fl_out=$(node "$FL_CHECK" 2>&1); then
            ok "the override flag lifecycle holds ($(printf '%s' "$fl_out" | grep -c '^  OK') assertions)"
        else
            while IFS= read -r line; do
                [ -z "$line" ] && continue
                bad "$(printf '%s' "$line" | sed 's/^ *BAD *//')"
            done <<< "$(printf '%s' "$fl_out" | grep 'BAD')"
        fi
    fi
}
