// Chrysalis Heartbeat Hook — PocketBase 0.22 compatible
// Changed from GET to POST to avoid leaking activation codes in server access logs.
// Code and fingerprint are sent in the JSON body, not URL query parameters.
routerAdd("POST", "/api/heartbeat", function(e) {
    // ── PocketBase date parsing ──────────────────────────────────────────────
    // CRITICAL: `new Date("2027-09-19 00:00:00.000Z")` returns NaN in goja.
    // The ECMAScript date-string format requires a "T" separator; PocketBase
    // stores a space. Copied verbatim from activation.pb.js (and defined inside
    // the callback because goja does not hoist function declarations across
    // scopes — a file-level helper would be invisible here).
    //
    // The heartbeat learned this the hard way: activation had the guard, and
    // heartbeat did not, so a device that was already bound kept beating
    // successfully forever after its code expired. Expiry only bit a NEW
    // activation, never a running client — which is precisely the machine it
    // most needed to bite. Fixed 2026-09-28.
    function parsePBDate(value) {
        if (value === null || value === undefined || value === "") return 0;
        if (typeof value === "number") return value;
        var s = String(value).trim();
        if (!s) return 0;
        var direct = new Date(s).getTime();
        if (!isNaN(direct)) return direct;
        var swapped = new Date(s.replace(" ", "T")).getTime();
        if (!isNaN(swapped)) return swapped;
        if (/^[0-9]+$/.test(s)) {
            var n = parseInt(s, 10);
            return s.length <= 10 ? n * 1000 : n;
        }
        return NaN;
    }

    // Same helper as admin_console.pb.js — read the note there for why BOTH field
    // APIs are probed. On PocketBase 0.22.21 the list is `collection.schema` with
    // `getFieldByName`; `fields` is the 0.23 name and is `undefined`, and asking
    // only for the wrong one makes every write here silently skip.
    function setIfPresent(record, name, value) {
        try {
            var coll = record.collection();
            var holder = coll && (coll.schema || coll.fields);
            if (!holder) return false;
            var field = typeof holder.getFieldByName === "function"
                ? holder.getFieldByName(name)
                : (typeof holder.getByName === "function" ? holder.getByName(name) : null);
            if (field) {
                record.set(name, value);
                return true;
            }
            return false;
        } catch (noCollection) {
            return false;
        }
    }

    try {
        var data = $apis.requestInfo(e).data;
        var code = (data.code || "").trim();
        var fingerprint = (data.fingerprint || "").trim();

        if (!code) return e.json(400, {code:400, message:"Missing code"});

        // Normalize the lookup code to the canonical hyphenated form
        // ("RQ-XXXX-XXXX-XXXX-C" — the form codes are seeded in). Clients
        // should send the canonical form, but tolerating any pasted variant
        // keeps heartbeat (suspension checks, update signals) alive for
        // legacy installs that stored an unformatted code.
        var s = code.replace(/-/g,"").toUpperCase();
        var canonical = (s.length === 15)
            ? s.substring(0,2)+"-"+s.substring(2,6)+"-"+s.substring(6,10)+"-"+s.substring(10,14)+"-"+s.substring(14,15)
            : code;

        // Use findFirstRecordByData (same approach as activation hook — confirmed working on PB 0.22.21)
        // NOTE: it THROWS "sql: no rows in result set" for an unknown code rather
        // than returning null, so the `if (!record)` check below is only reached
        // once the throw is caught. Without the try/catch an unknown code
        // surfaced as HTTP 500 instead of a clean 404 (found live 2026-09-19).
        var record = null;
        try {
            record = $app.dao().findFirstRecordByData("codes", "code", canonical);
        } catch (notFound) {
            record = null;
        }
        if (!record) return e.json(404, {code:404, message:"Code not found"});

        // ── Liveness: the ONE trace a heartbeat leaves on the hub ────────────
        //
        // Until this existed the heartbeat was a pure READ. It answered the
        // device and wrote nothing, so "this device beat 30 seconds ago" and
        // "this device was killed three weeks ago" produced IDENTICAL hub state.
        // The console then had to guess, and it guessed from `released_at` —
        // an unrelated fact — which is how a signed-in client came to be shown
        // as signed out. See docs/reference/AUTH-STATE.md.
        //
        // WHY IT RUNS HERE, BEFORE THE EXPIRY AND SUSPENSION RETURNS BELOW:
        // a device that is suspended, or whose code has lapsed, and is STILL
        // BEATING is alive — it is checking in every 2 minutes precisely because
        // the client keeps asking. That is a materially different situation for
        // the operator from "suspended and gone", and it is free data. Writing
        // only on the success path would erase it, and would make a refused
        // device look absent within one lease.
        //
        // WHY THE HUB'S CLOCK, NEVER THE CLIENT'S: `new Date()` here is the
        // instant the hub handled the request. A client-supplied timestamp would
        // have to be compared across two clocks, and this repo already has a
        // date-dialect trap (goja returns NaN for PocketBase's space-separated
        // dates — see parsePBDate above). Using the hub's own clock makes skew
        // structurally irrelevant to liveness rather than something to correct.
        //
        // WHY IT IS WRAPPED IN try/catch: this is telemetry. A telemetry write
        // must never be able to refuse a paying student's heartbeat, and a hub
        // mid-deploy may briefly lack the column. A failure here costs an
        // operator the age of a row; it must not cost a student their access.
        try {
            record.set("last_seen_at", new Date().toISOString());
            // ── S1: does this build support the session probe? ──
            //
            // A CAPABILITY FLAG with three states, stored as text so that "never
            // reported" survives: a bool column reads as `false` when it is NULL,
            // which would mark every client already in the field as unsupported.
            //
            //   probe_capable: false  -> "no"   (the build says it cannot probe)
            //   probe_capable: true   -> "yes"
            //   field ABSENT          -> no write; the column stays "" -> unknown
            //
            // The write is conditional on the KEY being present, not on its value
            // being truthy: absence is an answer here, and the wrong one to
            // overwrite.
            if (Object.prototype.hasOwnProperty.call(data, "probe_capable")
                    && typeof data.probe_capable === "boolean") {
                setIfPresent(record, "probe_support", data.probe_capable ? "yes" : "no");
            }
            $app.dao().saveRecord(record);
        } catch (seenErr) {
            // Deliberately swallowed. See above.
        }

        // ── Subscription expiry, ENFORCED ────────────────────────────────────
        //
        // This is the check that makes a lapsed code actually stop. It runs
        // BEFORE the suspension check and before anything is returned, on every
        // beat, so a device that was already connected finds out at its next
        // check-in and the client can take the tunnel down.
        //
        // 410, not 403: the client distinguishes a definite refusal (which it
        // must act on) from a transport blip by status code, and 410 is what
        // activation already uses for "Code expired". Using 403 here would tell
        // the client "suspended", which is a different account state.
        //
        // The guard is `!isNaN(expMs) && expMs > 0 && expMs < Date.now()`:
        //   - a code with NO expiry parses to 0 and never expires (a permanent
        //     code is a legitimate product, not an error);
        //   - an UNPARSEABLE value yields NaN and is treated as "no expiry"
        //     rather than "expired" — a hub that cannot read its own date must
        //     not lock every student out. This is the one place the safe default
        //     is "valid", because the alternative default silently ends
        //     subscriptions, and activation already made the same choice.
        var expMs = parsePBDate(record.get("expires_at"));
        if (!isNaN(expMs) && expMs > 0 && expMs < Date.now()) {
            return e.json(410, {code:410, message:"Code expired"});
        }

        // ── EVICTION: a release that must reach a device still using the code ──
        //
        // An operator can release a code (codes.release) while a device is using
        // it. Before this existed, that left two records disagreeing forever: the
        // hub cleared the claim, and the next heartbeat never read it, returned
        // 200, and the device kept serving a code the hub considered free.
        //
        // ── THE TWO THINGS THIS FILE MUST AND MUST NOT DO ──
        //
        // `evict_requested_at` is the WHOLE predicate. It is set only by a
        // release, cleared only by `codes.reactivate`, and read ONLY here.
        // `activation.pb.js` deliberately does NOT read it: a released code must
        // still be activatable by the NEXT holder, which is the entire point of
        // releasing. Expressing the eviction as `suspended` would have refused
        // that new holder and broken the resale.
        //
        // ── WHY THE BODY SAYS `suspended: true` AND THE COLUMN DOES NOT ──
        //
        // Deployed clients decide reversibility with a substring test
        // (`runtime.rs`: is_suspension → contains("suspended")). A new status word
        // would send every installed build down the non-suspension branch, which
        // DELETES the credential — a permanent lock-out for what may be an
        // operator's mistaken "I think this is free". So the response carries the
        // only refusal shape the fleet treats as reversible, with the true
        // sentence in `suspended_reason`, and `evicted: true` as an additive key
        // for builds that understand it. Old clients show "suspended" + the
        // sentence; new ones show the correct screen. This is a frozen-wire fact,
        // not a preference: do not "tidy" it.
        //
        // Checked BEFORE the suspension check so that an evicted-and-suspended
        // code reports the release — the more specific and more recoverable truth.
        if (String(record.get("evict_requested_at") || "")) {
            var evictNote = String(record.get("evict_reason") || "").trim();
            // ── THE MESSAGE MUST CONTAIN THE WORD "suspended". THIS IS NOT A STYLE CHOICE. ──
            //
            // The first version of this said "This code was released by your
            // provider — …", which reads better and is WRONG. The deployed client
            // does not read the JSON `suspended` flag: `handle_refusal` decides
            // reversibility from `is_suspension(reason)`, and `reason` comes from
            // the `message` field. So a message without "suspended" takes the
            // NOT-reversible branch, which calls `stop()` and `record_refusal` —
            // deleting the credential. A mistaken release would have permanently
            // locked the student out and made them find their card again.
            //
            // Verified by running the real predicate against both strings, not by
            // reading the comment that used to claim this worked.
            //
            // So the sentence keeps the frozen prefix the client keys on, and the
            // truth about what happened goes in `suspended_reason` (shown by newer
            // builds and by the console) and in the parenthetical.
            var evictMsg = "Account suspended — this code was released by your provider";
            if (evictNote) evictMsg = "Account suspended — this code was released: " + evictNote;
            return e.json(403, {
                code: 403,
                message: evictMsg,
                // Frozen contract: the reversible branch deployed clients take.
                suspended: true,
                suspended_reason: evictNote,
                // Additive. Ignored by older builds, which fall back to `message`.
                evicted: true,
                override_id: String(record.get("override_id") || "")
            });
        }

        // ── Suspension, with the operator's own sentence when there is one ──
        //
        // The MESSAGE is a frozen contract: the client classifies a 403 by looking
        // for the substring "suspended", and deployed builds that cannot be updated
        // depend on it. So the operator's reason is appended, never substituted —
        // "Account suspended — <their words>". Dropping the frozen prefix would
        // make every deployed client report a suspension as some other refusal.
        //
        // The client also reads `suspended` and `suspended_reason` below, which is
        // what its kick-out screen renders. Anything that predates those keys
        // ignores them and falls back to the message, which is why this is
        // additive rather than a replacement.
        if (record.getBool("suspended")) {
            var operatorNote = String(record.get("suspended_reason") || "").trim();
            var suspendMsg = "Account suspended — contact your middleman";
            if (operatorNote) suspendMsg = "Account suspended — " + operatorNote;
            return e.json(403, {
                code: 403,
                message: suspendMsg,
                // Explicit, for a client that would rather switch on a flag than
                // parse a sentence. `suspended_reason` is the raw operator text so
                // the screen can show it in its own layout.
                suspended: true,
                suspended_reason: operatorNote
            });
        }

        var response = {status:"ok", server_time:new Date().toISOString()};

        // ── Subscription expiry ──────────────────────────────────────────────
        //
        // Sent so the client can show the student when their code lapses. The
        // value already existed on the record and was already returned by
        // /api/code-lookup; the heartbeat simply never carried it, which meant a
        // client could learn the expiry at activation and then had no way to
        // refresh it. A subscription renews while the app is installed, so that
        // staleness was the normal case rather than an edge case.
        //
        // Emitted as the raw stored value, NOT reformatted. The client parses it
        // with the same tolerant parser used at activation, and reformatting
        // here would create a second dialect that has to stay in sync. An
        // absent/empty value is emitted as null rather than "" so the client can
        // distinguish "no expiry recorded" from "expiry is the empty string" —
        // and so a code without an expiry does not render as an expired one.
        //
        // ADDITIVE ONLY. Older clients ignore unknown keys, so this cannot break
        // a build already in the field, and no client requires it to connect.
        var expiryRaw = record.get("expires_at");
        var expiryStr = (expiryRaw === null || expiryRaw === undefined)
            ? ""
            : String(expiryRaw).trim();
        response.expires_at = expiryStr ? expiryStr : null;

        // Update signal — read from update_config.
        //
        // There is NO rollout percentage. An active release is advertised to
        // every client that heartbeats; `active` is the single off switch.
        //
        // The percentage was removed deliberately (2026-09): it existed to
        // limit how many devices saw a bad build, because the client has no
        // rollback beyond the installer's own atomicity. The cost was a fleet
        // where a low percentage means the operator's own test device is
        // probably outside the bucket — so a working updater looks broken, and
        // the usual outcome was a misdiagnosis rather than safety. With it gone,
        // "publish" and "offer" are the same act, and `active` stops offering.
        //
        // IMPORTANT: use findFirstRecordByFilter, NOT findRecordsByFilter.
        // In this PocketBase build (0.22.21) findRecordsByFilter silently
        // returns ZERO rows for every collection and filter, even `1=1` on a
        // populated table, with no error raised. That made the update gate a
        // permanent no-op: no client was ever offered an update. Both
        // findFirstRecordByFilter and findRecordsByExpr work reliably (verified
        // live 2026-09-19), including on bool fields.
        try {
            var u = null;
            try {
                u = $app.dao().findFirstRecordByFilter("update_config", "active = true");
            } catch (noRow) {
                u = null; // no active row — nothing to advertise
            }
            if (u && u.get("version")) {
                response.update_available = u.get("version");

                // Generic fallback fields. update_url/update_sha256 are the
                // legacy single-platform pair and describe the LINUX binary
                // only, so they are kept for older clients and must not be
                // treated as describing the device's own platform.
                if (u.get("update_url")) response.update_url = u.get("update_url");
                if (u.get("update_sha256")) response.update_sha256 = u.get("update_sha256");

                // Per-platform URL and checksum. The client verifies the bytes
                // it actually downloads, so a single update_sha256 is not enough
                // — it can only ever match one platform, and the updater refuses
                // to apply an update with an empty hash.
                //
                // The field NAMES are renamed on the way out: the record stores
                // download_<platform>, the response carries update_<platform>.
                // That rename is historical and load-bearing — deployed clients
                // read update_linux, so the hook must keep translating. Do not
                // "simplify" it to emit download_* directly.
                var platKeysH = ["linux", "windows", "macos_intel", "macos_arm"];
                for (var hi = 0; hi < platKeysH.length; hi++) {
                    var hk = platKeysH[hi];
                    if (u.get("download_" + hk)) response["update_" + hk] = u.get("download_" + hk);
                    if (u.get("sha256_" + hk)) response["update_sha256_" + hk] = u.get("sha256_" + hk);
                    // The minisign signature. The Tauri updater verifies one
                    // MANDATORILY, so a release advertised without this cannot be
                    // installed — the client would download and then fail. This
                    // hook is the path that carries it; /api/update serves the
                    // same data to the plugin directly.
                    if (u.get("signature_" + hk)) response["update_signature_" + hk] = u.get("signature_" + hk);
                }
            }
        } catch(ex) { /* update_config missing or unreadable — skip updates */ }

        // Server config for this tier.
        // Same findRecordsByFilter caveat as above — findFirstRecordByFilter is
        // the working call. The previous version relied on a lookup that could
        // return nothing, which would omit server_config from the heartbeat and
        // leave clients unable to refresh their tunnel settings.
        var tier = record.getString("tier");
        var tierVal = tier.replace(/[^a-zA-Z0-9_]/g, "_");
        var cfgRec = null;
        try {
            cfgRec = $app.dao().findFirstRecordByFilter("tier_configs", "tier = '" + tierVal + "'");
        } catch (noCfg) {
            cfgRec = null;
        }
        if (cfgRec) {
            // ─── FROZEN WIRE CONTRACT — DO NOT RENAME ───────────────────────
            // The tier's config JSON is passed through VERBATIM, so the UoT
            // endpoint reaches the client under its stored key, "uot_port".
            //
            // That key is load-bearing and cannot be changed: clients already
            // in the field read "uot_port", and an unknown-to-them key is a
            // SILENT no-op rather than an error — the exact failure that made
            // UDP-over-TCP dead fleet-wide until 2026-09-19 (the client struct
            // declared only "server_port_uot"). The client now tolerates both
            // spellings via internal/uotkey, but the hub must keep emitting
            // "uot_port" because older builds cannot be updated retroactively.
            //
            // See FIXES.md entry 29 and internal/uotkey for the full history.
            // ────────────────────────────────────────────────────────────────
            try { response.server_config = JSON.parse(cfgRec.get("config")); } catch(ex) { response.server_config = cfgRec.get("config"); }
            response.udp_relay = cfgRec.get("udp_relay");

            // ── A hub address the client should prefer ──────────────────────
            //
            // WHY THIS IS ON THE HEARTBEAT
            //
            // A school network can classify the hub's hostname as uncategorised
            // and block it outright, which takes activation, heartbeat AND the
            // update path down together — the device cannot fetch the build that
            // would relieve it. The escape is a second hostname (Caddy alias) plus
            // a client that will use it.
            //
            // The heartbeat is the only channel that can carry that to an ALREADY
            // INSTALLED device without a release, and it is the channel the device
            // is already using. Delivering it here means the fleet can be moved by
            // one tier edit rather than by shipping a build nobody can download.
            //
            // ADDITIVE AND OPTIONAL — same rule as every other key here. An older
            // client ignores an unknown key, so this changes nothing for builds
            // already deployed. It is emitted only when the tier config actually
            // carries one, so an ordinary deployment sends nothing extra.
            //
            // The client validates it (absolute https, no path) and falls back to
            // its compiled default on anything else — see
            // `chrysalis::contract::resolve_hub_url`. The hub is offering a suggestion,
            // not commanding a change it could not check.
            if (cfgRec && cfgRec.get("config")) {
                try {
                    var cfgForAlias = JSON.parse(cfgRec.get("config"));
                    if (cfgForAlias && cfgForAlias.hub_alias) {
                        response.hub_alias = String(cfgForAlias.hub_alias);
                    }
                } catch (aliasErr) { /* malformed config: omit, never fail the beat */ }
            }
        }
        response.tier = tier;

        // ── The free tier's monthly allowance, sent by the SERVER ────────────
        //
        // DELIBERATELY ADVISORY, and deliberately here rather than compiled into
        // the client. The 5 GB allowance is counted CLIENT-SIDE, because the hub
        // has no per-user accounting at all: each tier is one shadowsocks
        // instance holding a single shared password, so every free user is
        // indistinguishable on the wire. See docs/business/04-tiers.md §4.4.3.
        //
        // Sending it in the heartbeat is what lets the operator change the
        // allowance (or the throttle floor) without shipping a client release —
        // the client reads the current value on its next beat. That is the whole
        // reason it is a wire field and not a constant.
        //
        // The client honours it only for the free tier; a paying tier has no
        // allowance and the field is absent, which reads as "unlimited" rather
        // than "zero" — an unknown key must never gate a paying user's traffic.
        //
        // These keys are ADDITIVE. An older client ignores them (it has no
        // allowance logic), so this changes nothing for builds already deployed.
        // Gated on the FREE plan only. This used to also accept "eco", the
        // retired duplicate row that shared port 8443; that row is gone
        // (seed-pb.py) and no live code carries the string, so the second
        // branch was dead weight that made the free plan look like two plans.
        if (tierVal === "free") {
            // `free_allowance_mb` — the monthly allowance in MEBIBYTES.
            // 10240 MiB = 10 GiB, matching docs/business/04-tiers.md §4.4.1.
            response.free_allowance_mb = 10240;
            // `free_throttle_mbps` — speed after the allowance is spent, as the
            // decided design (04-tiers.md §4.4.5: "throttled further", not cut
            // off). SENT, NOT HONOURED: the client parses and stores this value
            // and nothing lowers a running Core's speed from it, because the
            // vendored engine accepts `rate-limit`/`max-rate` and enforces
            // neither (measured 2026-11-01; docs/reference/STILL-OPEN.md).
            // Do not describe this as an applied cap — the only cap that acts is
            // the server's 1mbit `tc` class, which is the ceiling either way.
            response.free_throttle_mbps = 1;
        }

        // ── Which version of this hook is actually running ───────────────────
        //
        // ADDITIVE, and deliberately so: an old client ignores an unknown key, so
        // this breaks nothing, and no client requires it.
        //
        // It exists because the fix above (the 410 on an expired code) reaches the
        // live hub only when `setup.sh` re-runs, which deploys from `/root/server/`
        // rather than from the repo. That made "is the expiry fix live?" a question
        // nobody could answer without shell access to the box — and a hook that
        // silently did nothing looked exactly like one that was never deployed.
        //
        // With this, the question is answered by any heartbeat: bump the number
        // when the enforcement logic changes, and a response that lacks the key is
        // proof of a stale deployment.
        //
        //   2 = expiry enforced (410) + suspension (403) + expires_at in the response
        //   3 = + the free tier's advisory allowance (free_allowance_mb /
        //       free_throttle_mbps). Purely additive: an older client ignores
        //       the keys, so the bump is for a human, not for a gate.
        //   4 = + the `budget` tier exists in tier_configs (2026-11-12). THIS HOOK
        //       NEEDED NO CHANGE for it, and the bump is the record of that:
        //       a tier is resolved by the `tier_configs` row its string names
        //       (line ~187), so a third row is served with no code edit here.
        //       Budget is UNMETERED on purpose, so it must NOT appear in the
        //       free-allowance branch above — a paying plan that was sent
        //       `free_allowance_mb` would render a data bar for a plan with no
        //       allowance. Bumped so a deploy that predates the row is
        //       distinguishable from one that has it.
        response.enforcement_version = 4;

        return e.json(200, response);
    } catch(err) {
        return e.json(500, {code:500, message:err.message || String(err)});
    }
});
