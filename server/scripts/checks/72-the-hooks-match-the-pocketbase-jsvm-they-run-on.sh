#!/usr/bin/env bash
# Section 72 -- the hook code matches the PocketBase JSVM it actually runs on
#
# Three live defects shipped together on 2026-11-29 and every one was invisible
# to a suite driving a hand-written stub, because the stub was kinder than the
# runtime:
#
#   1. `setIfPresent` asked `record.collection().fields.getByName(name)`. On the
#      pinned PocketBase 0.22.21 the field list is `collection.schema` with
#      `getFieldByName`; `fields` is the 0.23 name and is `undefined` here, so the
#      call THREW, the catch returned false, and the helper wrote NOTHING for
#      every field. Live: `codes.release` recorded its audit row and cleared
#      `activated_at` while `force_state`/`evict_requested_at`/`override_id`
#      stayed empty -- no device was ever evicted, the probe never saw an override.
#   2. `if (!rec.get("first_seen_at"))` -- an EMPTY date is a zero-value OBJECT
#      that is TRUTHY in goja while serialising to "". The guard was false for a
#      new code, so `first_seen_at`/`first_seen_fingerprint` were never written and
#      the probe's machine gate 404'd every caller.
#   3. `var reply = ok({...}); reply.note = "..."` -- `ok()` is `e.json(...)`, the
#      response is already serialised, so the mutation made PocketBase append a
#      second body (`{"message":"Cannot convert undefined…"}`) to a 200.
#
# This runs `pb-vm-consistency.js`, which reads the PINNED version from
# `modules/06-pocketbase.sh` and checks the source against it. It does not drive
# anything -- it is a source check, and says so.
#
# OBSERVED FAILING, each assertion, before being kept:
#   - `collection().fields.getByName` in admin_unbind  -> assertion 1
#   - `if (!rec.get("first_seen_at"))` in activation   -> assertion 2
#   - `var payloadS = ok({...})` then `payloadS.x =`   -> assertion 3
# Restored each time; the hooks' md5 returned to their committed values.
section_72() {
    echo "72. The hooks match the PocketBase JSVM they run on"

    local VM_CHECK="$REPO/server/scripts/pb-vm-consistency.js"
    if [ ! -f "$VM_CHECK" ]; then
        bad "pb-vm-consistency.js is missing -- a field write could silently no-op again, or a response could carry a second body"
    elif ! command -v node >/dev/null 2>&1; then
        warn "node is unavailable -- cannot check the hooks against the pinned PocketBase"
    else
        local vm_out
        if vm_out=$(node "$VM_CHECK" 2>&1); then
            ok "the hooks match PocketBase $(grep -m1 -oE 'PB_VERSION="[^"]+"' "$REPO/server/modules/06-pocketbase.sh" | cut -d'"' -f2) ($(printf '%s' "$vm_out" | grep -c '^  OK') assertions)"
        else
            while IFS= read -r line; do
                [ -z "$line" ] && continue
                bad "$(printf '%s' "$line" | sed 's/^ *BAD *//')"
            done <<< "$(printf '%s' "$vm_out" | grep 'BAD')"
        fi
    fi
}
