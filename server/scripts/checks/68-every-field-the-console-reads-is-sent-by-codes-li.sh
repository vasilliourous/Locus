#!/usr/bin/env bash
# Section 68 -- every field the console reads is sent by codes.list
#
# The `codes.bound` class: the console's Overview read a field the hook had
# stopped returning, the card rendered blank, and a blank number reads as "no
# data" rather than as a bug. It survived weeks. The console's `CodeRow` and the
# hook's `codes.list` row literal are the same contract written twice, in two
# languages, with nothing enforcing agreement -- the incident class sections
# 33/37/58/66/67 exist for.
#
# The neighbours cover the RULE (state labels, liveness, counts), not the FIELDS.
# This runs `console-row-consistency.js`, which parses both sides and compares.
#
# OBSERVED FAILING before it was kept: renaming `override_id` in the row literal
# to `overridden_id` produced
#   BAD CodeRow declares field(s) that codes.list does NOT send: override_id
# and exit 1. Restored; md5 identical. A guard that cannot fail reads exactly
# like one that passed.
section_68() {
    echo "68. Every field the console reads is sent by codes.list"

    local ROW_CHECK="$REPO/server/scripts/console-row-consistency.js"
    if [ ! -f "$ROW_CHECK" ]; then
        bad "console-row-consistency.js is missing -- a field the console reads could stop being sent and render blank"
    elif ! command -v node >/dev/null 2>&1; then
        warn "node is unavailable -- cannot compare CodeRow with codes.list"
    else
        local row_out
        if row_out=$(node "$ROW_CHECK" 2>&1); then
            ok "the console's row contract holds ($(printf '%s' "$row_out" | grep -c '^  OK') assertions)"
        else
            while IFS= read -r line; do
                [ -z "$line" ] && continue
                bad "$(printf '%s' "$line" | sed 's/^ *BAD *//')"
            done <<< "$(printf '%s' "$row_out" | grep 'BAD')"
        fi
    fi
}
