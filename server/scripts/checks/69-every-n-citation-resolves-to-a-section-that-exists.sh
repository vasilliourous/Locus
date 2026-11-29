#!/usr/bin/env bash
# Section 69 -- every §N naming the checker resolves to a section that exists
#
# `§N` is this repo's API for "a guard proves this": prose cites it by number so a
# reader can run the checker and find the line. §51 already guards the weaker half
# -- that a numbered `# NN.` header has a matching `echo` banner, so a section
# cannot execute invisibly.
#
# The half nothing guarded is the CITATION. A `§N` naming no section at all is not
# a weaker guard, it is a FALSE CLAIM that a guard exists -- the same class as a
# lying label, because the reader stops checking when a number tells them not to.
# Live when this section was written (2026-11-29):
#
#   docs/operate/UPDATE-SYSTEM.md §1e, NAME-MIGRATION.md §1e x2, state.toml §1e,
#   fetch-release.py §1e x2                      -> there is no §1e (it is §1)
#   FIXES.md §5d, .chrysalis-keys/README.md §5b   -> sub-parts; §5 is the section
#   model.ts §43, seed-pb.py §41/§42               -> resolvable but the WRONG
#                                                    section (the liveness guard
#                                                    is §58)
#
# This runs `citation-consistency.js`, which enumerates the real section ids from
# `checks/NN-*.sh`, scans docs and code for `§N` next to `check-consistency`, and
# fails any id that names nothing. `--verbose` prints `§id = title` for each
# citation, which is what makes a right-number-wrong-clause citation visible: the
# three code ones above were found that way and corrected to §58.
#
# OBSERVED FAILING before it was kept: on its first run against the tree it
# reported all eleven unresolved citations listed above, and exit 1. Restored to
# green by correcting the documents and the three code comments -- not by
# loosening the check. (§3.7: never weaken a guard to make a change pass.)
section_69() {
    echo "69. Every §N naming the checker resolves to a section that exists"

    local CIT_CHECK="$REPO/server/scripts/citation-consistency.js"
    if [ ! -f "$CIT_CHECK" ]; then
        bad "citation-consistency.js is missing -- a doc could cite a guard that does not exist and nothing would notice"
    elif ! command -v node >/dev/null 2>&1; then
        warn "node is unavailable -- cannot resolve §N citations"
    else
        local cit_out
        if cit_out=$(node "$CIT_CHECK" 2>&1); then
            ok "every §N citation resolves ($(printf '%s' "$cit_out" | grep -c '^  OK') assertion)"
        else
            while IFS= read -r line; do
                [ -z "$line" ] && continue
                bad "$(printf '%s' "$line" | sed 's/^ *BAD *//')"
            done <<< "$(printf '%s' "$cit_out" | grep 'BAD')"
        fi
    fi
}
