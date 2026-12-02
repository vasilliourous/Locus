#!/usr/bin/env bash
# Section 74 -- extracted from check-consistency.sh by
# server/scripts/lib/extract-sections.py. Do not add a shebang-only
# preamble: this file is SOURCED into the orchestrator's shell and
# shares its globals (`FAIL`, `ok`, `bad`, `REPO`, ...).
# A syntax error here does NOT stop the run -- see the orchestrator's
# syntax pre-check, and the note at the top of check-consistency.sh.

section_74() {
    echo "74. Every build-time key the workflow names reaches the compiler"

    # ── WHY THIS GUARD EXISTS ──
    #
    # `build.rs` can only learn a key from the environment of the step that runs
    # `tauri build`. Every other mention of that key in the workflow is inert with
    # respect to the artifact. The 3.6.1 and 3.6.2 releases are the proof: the
    # `verify` job set `CHRYSALIS_FREE_TIER_KEY` in its own `env:` block and its
    # guard step passed, while the `Build` job's `env:` block never named the key,
    # so every tagged binary compiled with `CHRYSALIS_FREE_TIER_KEY_PRESENT=0`.
    # Both published installers contain the literal `NOT COMPILED IN` and cannot
    # form the maintenance tunnel. Enrolment worked, so nothing surfaced.
    #
    # The class of defect is "a guard watching a value that is not the value being
    # consumed". It is not specific to one key: any build-time secret in this
    # workflow has the same shape, and the next one added will make the same
    # mistake unless something checks it.
    #
    # ── WHAT THIS ASSERTS ──
    #
    # For each build-time env var that `build.rs` reads, the workflow's Build step
    # must set it. The set is derived from `build.rs` itself (every
    # `cargo:rerun-if-env-changed=NAME`), not from a list maintained here — a
    # hand-written list is a second copy of the fact, and a second copy is the
    # thing that drifts.
    #
    # Observed failing before the fix: with `CHRYSALIS_FREE_TIER_KEY` absent from
    # the Build step's `env:`, this printed BAD naming that key. It is green only
    # once the key is back in the block that the compiler actually sees.
    #
    # ── WHAT THIS DOES NOT CHECK, AND WHY THAT IS FINE ──
    #
    # It checks that the NAME is present in the Build step, not that it is wired
    # to the RIGHT secret. `CHRYSALIS_FREE_TIER_KEY: ${{ secrets.TYPO }}` passes
    # here. That is deliberate: this file cannot know which secret is correct, and
    # a second copy of the secret's name would be the very drift it exists to
    # catch. The wrong-secret case is caught downstream instead — the CI step
    # "Verify the compiled artifact carries the free-tier key" greps the binary for
    # the value the verify step was given, so a Build step reading a different
    # secret produces an artifact that check cannot find. The two divide the work:
    # this one proves the key is WIRED, that one proves the value LANDED.
    # ─────────────────────────────────────────────────────────────
    BUILD_RS="$REPO/client/src-tauri/build.rs"
    WORKFLOW="$REPO/.github/workflows/client.yml"

    if [ ! -f "$BUILD_RS" ] || [ ! -f "$WORKFLOW" ]; then
        bad "could not find client/src-tauri/build.rs or .github/workflows/client.yml"
        echo
        echo "════════════════════════════════════════════════════════════"
        return
    fi

    # The env vars build.rs declares it consumes. `rerun-if-env-changed` is cargo's
    # declaration of exactly "this is a build input", which is the property being
    # checked — so it is the honest source for the list.
    BUILD_INPUTS=$(sed -n 's/.*cargo:rerun-if-env-changed=\([A-Za-z0-9_]*\).*/\1/p' "$BUILD_RS" \
        | sort -u)

    if [ -z "$BUILD_INPUTS" ]; then
        bad "build.rs declares no cargo:rerun-if-env-changed inputs — the guard cannot check anything"
        echo
        echo "════════════════════════════════════════════════════════════"
        return
    fi

    # The Build step's env: block, as a slice of the workflow. Located by the step
    # name so a step reordering does not silently move the slice onto another
    # step; it ends at the step's `run:` line, because that is where the env block
    # stops by construction (YAML `env:` is a mapping under the step).
    BUILD_ENV=$(awk '
        /^      - name: Build$/ { in_step = 1; next }
        in_step && /^      - / { exit }          # next step begins
        in_step && /^        run: / { exit }     # run body begins; env block ends
        in_step { print }
    ' "$WORKFLOW")

    if [ -z "$BUILD_ENV" ]; then
        bad "could not locate the workflow's 'Build' step — the guard cannot check anything"
        echo
        echo "════════════════════════════════════════════════════════════"
        return
    fi

    MISSING=""
    for name in $BUILD_INPUTS; do
        if printf '%s\n' "$BUILD_ENV" | grep -qE "^[[:space:]]*${name}:"; then
            ok "Build sets ${name}"
        else
            bad "Build does NOT set ${name}, but build.rs reads it"
            MISSING="${MISSING} ${name}"
        fi
    done

    if [ -n "$MISSING" ]; then
        bad "the key(s) below are declared build inputs and are absent from the step that compiles:"
        bad "  one of them is exactly how 3.6.1 and 3.6.2 shipped with no maintenance tunnel:"
        bad "  the guard in 'verify' passed because it read its OWN env:, and the Build step"
        bad "  never saw the value. Set each one in the Build step's env: block."
        for name in $MISSING; do
            bad "    ${name}  ->  check that the Actions secret it references exists"
        done
    fi

    echo
    echo "════════════════════════════════════════════════════════════"
}
