# Defects

```
audience:    builder
status:      live
authoritative-for: the disposition of every defect found in the 2026-12-01 audit, and nothing else
verified-against: the tree at the end of the 2026-12-01 audit, plus the runs recorded per row (commit hashes are in each FIXED row)
```

One row per defect. A row is a defect only if it is a divergence between what the code
does and what it claims (names, comments, docs, messages), what its callers require, or
what its tests assert — or one of: resource leak, error swallowed on a decision path,
unsynchronised read that changes a decision, reachable-looking dead code, a flaky test, a
test that cannot fail, a gate that does not gate.

This file is the ledger **for the 2026-12-01 audit**. It replaces no repo document:
`docs/reference/FIXES.md` and `docs/reference/STILL-OPEN.md` are original-commit history
documents referenced by ~20 source files and are not prior-round status files (see L-010).
It is a *closed* record, not a second open-items ledger: the standing one is
[`docs/operate/LOOSE-ENDS.md`](docs/operate/LOOSE-ENDS.md), and this audit leaves no open
row to add to it.

## Rows

| ID | Severity | Where | Divergence | Disposition | Evidence | Test | Falsification |
|---|---|---|---|---|---|---|---|
| L-001 | S2 | `activation_tunnel.rs::start_and_hold` | Read `is_draining()` and the slot in two separate acquisitions after a start; a drain starting between them was invisible and a proxy was handed out for an engine about to be killed. | FIXED (3f69089) | Observed failing: with the drain arm removed from `decide_after_start`, `the_post_start_decision_never_admits_a_draining_engine` fails — `assertion left == right failed: a drain refuses even a warm engine`. Now passing: same test green; the sampling is one `maintenance_slot().lock().await`. | `the_post_start_decision_never_admits_a_draining_engine` | — |
| L-002 | S2 | `hub/client.rs::client_with_proxy` (655–674) | Falls back to a **direct** client when the proxied one cannot be built. Listed as "the same bug class, unfixed". | NOT-A-DEFECT | Its only remaining caller is `hub_client_for` (`activation_tunnel.rs:1956`), whose *primary* route IS direct — the doc at 1885–1900 states "not preferring maintenance → direct". A fallback to direct there is the documented behaviour, and it is logged at `error!` (line 671). The path where `Ok` must mean "a proxy exists" now uses `try_client_with_proxy` (`activation_tunnel.rs:2056`), guarded by `the_retry_constructor_cannot_build_a_direct_client`. | `the_retry_constructor_cannot_build_a_direct_client` | — |
| L-003 | S2 | `activation_tunnel.rs::gated_proxy` | Paired `maintenance_proxy()` (a `try_lock`) with a separate `is_draining()`; the drain flag is set under the slot lock, so the pair could be inconsistent by one acquisition. | FIXED (bf61265) | Observed failing: reintroducing `admit(prefer, warm, is_draining())` fails `the_direct_gate_samples_the_slot_and_the_drain_flag_together` — `the drain flag must be read inside admitting_snapshot, not beside it`. Now passing: green, one `admitting_snapshot()` acquisition. **Atomicity is not arrangeable in a test**; the pin is structural. | `the_direct_gate_samples_the_slot_and_the_drain_flag_together` (structural) | — |
| L-004 | S2 | `activation_tunnel.rs::InFlight` + four retry sites | Only the per-request activation tunnel incremented the in-flight count; `stop_maintenance_drained`'s wait therefore did not cover a request made through the free tunnel, and could kill the engine under it. | FIXED (ca5c047) | Observed failing (both halves): (a) removing `InFlight::enter()` from `while_in_flight` fails `a_counted_request_is_visible_to_the_drain` — `a request wrapped for the drain must be counted while it runs`; (b) unwrapping the probe's send fails `every_retry_site_counts_its_request_in_flight` — `probe.rs: 1 retry request(s) but 0 wrapped in while_in_flight`. Now passing: both green. | `a_counted_request_is_visible_to_the_drain`, `every_retry_site_counts_its_request_in_flight` | — |
| L-005 | S3 | `hub/client.rs:517` `is_reset_kind` | `UnexpectedEof` / `InvalidData` arms are unreachable for rustls-wrapped errors (measured round 2), i.e. reachable-looking dead code. | NOT-A-DEFECT | Measured 2026-12-01: a torn record arrives as `io::Error(Other)` wrapping `UnexpectedEof`; `io::Error::source()` returns the inner error's source, so the walk at `hub/client.rs:519`+ sees only `Other`. The arms are retained deliberately — they fire when the kind lands on the outer error, which `ConnectionReset` does — and the doc comment above them now says so. `a_torn_record_reaches_the_client_as_transport` pins the reachable behaviour. | `a_torn_record_reaches_the_client_as_transport` | — |
| L-006 | S3 | prior round's report (test-count arithmetic) | Claimed 785→799 with "+12/−2", which does not reconcile. This round's own Phase 0 also printed "841" for `cargo test --all-targets`, which was a **truncated** count (`head -20` cut the workspace crates) — the same error class, caught in Phase 6. | FIXED | Recomputed from `/tmp/final-test.log`'s full per-target list: lib 799→807 (+8), other chrysalis targets 42 unchanged, other workspace crates 13 unchanged, so all-targets 854→862. The 8 added tests are L-011, L-013, L-001, L-003, L-004 (×2), L-014, L-017; L-008 renamed one and changed no count. The prior "+12/−2" and this round's "841" are both superseded and neither is used below. | none — a record correction | — |
| L-007 | S3 | prior round's report ("no capability removed") | Claimed no capability was removed while adding `NoRoute::Draining`, which refuses a retry that previously received a route. | FIXED | The removal is real and deliberate: a retry arriving mid-handover now returns `NoRoute::Draining` instead of a proxy for an engine the drain is about to stop. Recorded in code (`NoRoute::Draining` doc, `route_decision` comment, `decide_after_start`) and here. The capability removed is "use the engine during its own handover", whose use was the defect. | `the_post_start_decision_never_admits_a_draining_engine`, `the_routing_decision_table_is_what_the_code_implements` | — |
| L-008 | S3 | `activation_tunnel.rs` test | `the_maintenance_config_dials_the_free_tier_port` also asserts the destination-port branch after round 2; the name described a subset. | FIXED (1beabed) | Renamed to `the_maintenance_branch_builds_a_document_on_the_free_tier_port`; the renamed test passes; no other reference to the old name exists (`grep` over the repo, non-target). | `the_maintenance_branch_builds_a_document_on_the_free_tier_port` | — |
| L-009 | S3 | `activation_tunnel.rs::maintenance_targets` doc comment | 34-line comment restated the measurement narrative that `MAINTENANCE-TUNNEL.md §8.1` owns — two homes for one fact. | FIXED (1beabed) | Trimmed to 13 lines stating the ordering and the one fact the code relies on, with a pointer to §8.1. Comment-only; suite green. | none — a comment | — |
| L-010 | S3 | `docs/reference/{FIXES,STILL-OPEN}.md` | Listed as "2–3 partially-overlapping status documents" created by prior rounds, to be folded into this ledger and deleted. | NOT-A-DEFECT | Both were created in `e699f2f` ("Locus: initial commit") and carry 70 and 66 commits of history; they are referenced by ≥20 source and doc files (e.g. `client/AGENTS.md`, `chrysalis/hub/roots.rs`, `tests/version_consistency.rs`). Prior rounds *appended sections* to them; they are not prior-round status files, and deleting them would break those references. This ledger is the audit record; those remain the repo's own history. | none | — |
| L-011 | S2 | `activation_tunnel.rs::tunnel_already_failed` | Answered `true` whenever `try_lock` was contended, so a request arriving while another recorded a failure was refused with "already failed once in this session" for a counter of zero. | FIXED (27d326d) | Observed failing: reinstating the `try_lock`-returns-true body fails `a_contended_failure_counter_is_not_a_failure` — `contention is not evidence that the session has spent its attempts; a zero counter must read as zero`. Now passing: green; the read waits on the lock (`post` is the only caller and is async). | `a_contended_failure_counter_is_not_a_failure` | — |
| L-012 | S2 | `activation_tunnel.rs::{remember,forget}_tunnel_failure` | Silently skipped the write when `try_lock` was contended: an increment lost under-counts the cap; a reset lost lets the counter climb past it and disable a working route. | FIXED (27d326d, same commit as L-011) | Both now `lock().await`. Evidence is the same run as L-011: the counter is exercised end-to-end by `a_first_failure_does_not_disable_the_tunnel_for_the_session` (3 increments then a reset, asserting the cap and its clearing), which passes. **No test distinguishes the dropped-write shape** — it needs contention at the exact write, which is not arrangeable. Recorded as such rather than claimed. | `a_first_failure_does_not_disable_the_tunnel_for_the_session` (behaviour), none for the contention shape | — |
| L-013 | S2 | `activation_tunnel.rs::refusal_to_start` | Decided "already warm" from `maintenance_proxy()`'s `try_lock`; under contention it read cold and authorised a ~60 MB engine load that was then discarded. | FIXED (ac5706a) | Observed failing: restoring `let warm = maintenance_proxy().is_some();` fails `a_warm_engine_is_warm_even_under_lock_contention` — `a contended read of a warm slot must still say 'already warm', got: no free-tier key in this build; direct only`. Now passing: green; both decision reads are one locked snapshot. | `a_warm_engine_is_warm_even_under_lock_contention` | — |
| L-014 | S3 | `activation_tunnel.rs::Tunnel` | `start_with` wrote `bootstrap-<port>.yaml` containing the key in `password`; nothing removed it, so every connect left a credential file in the user's profile. | FIXED (1304c4a) | Observed failing: removing the `remove_file` from `Drop` fails `a_stopped_engine_leaves_no_config_with_the_key_on_disk` — `the generated config (which carries the key) must be removed when the engine handle is dropped; found it still at /tmp/.../bootstrap-8443-19999.yaml`. Now passing: green. The file name now includes the per-start loopback port so concurrent starts cannot share or delete each other's file. | `a_stopped_engine_leaves_no_config_with_the_key_on_disk` | — |
| L-015 | S3 | `probe.rs:459`, `probe.rs:486` `response.text().await.unwrap_or_default()` | A body-read error is replaced by an empty string. | NOT-A-DEFECT | Does not change a decision. The status is what the caller acts on, and an empty body reaches the parser whose failure is reported (`serde_json::from_str` → "the hub returned an unexpected probe shape"). The equivalent read on the activation-tunnel path (`activation_tunnel.rs`) uses `with_context` and propagates, so the two paths do not disagree about a parseable answer. | none | — |
| L-016 | S3 | `update/poll.rs:236` `let _ = clear_update_offer().await` | A failed clear of a spent offer is swallowed. | NOT-A-DEFECT | The clear runs on every poll in which nothing is installable (`Ok(None)` arm), so a failure is retried on the next poll; the only cost is one extra prompt cycle, and the preceding `logging!` line records the decision. No state is corrupted. | none | — |

| L-017 | S2 | `activation_tunnel.rs::start_with` | The config (which carries the key) was written before `engine_path` and `spawn`, so any `?` between the write and the `Tunnel` construction left the file with no owner to remove it — L-014 fixed only the success path. | FIXED (4a740a6) | Observed failing: emptying `StagedConfig::drop` fails `an_unadopted_staged_config_is_removed` — `an engine that never started must not leave its config (and key) on disk`. Now passing: green, and the adopted half still asserts the file is kept for its `Tunnel` to own. Found in Phase 5 while auditing L-014. | `an_unadopted_staged_config_is_removed` | — |
## Rows by disposition
| L-018 | S3 | `activation_tunnel.rs::InFlight` doc | Said it marks a request "using the maintenance engine", but its other caller (`post`) uses `tunnel_slot`, a different engine — so `stop_maintenance_drained` also waits for a request that does not use the engine it stops. | FIXED (comment only) | The comment now states that both engines share the counter and why that is the safe direction. Behaviour is unchanged and conservative. **No run can observe a comment**, so this row's evidence is the two slot sites read this round: `post` → `endpoint()` → `tunnel_slot` (`activation_tunnel.rs`), drain → `maintenance_slot` (`stop_maintenance_drained`). | none — prose; reason stated | `grep -n "tunnel_slot()" activation_tunnel.rs` and `grep -n "maintenance_slot()" activation_tunnel.rs`; a reader confirms the two engines in seconds. |

| Disposition | Count | IDs |
|---|---|---|
| FIXED | 13 | L-001, L-003, L-004, L-006, L-007, L-008, L-009, L-011, L-012, L-013, L-014, L-017, L-018 |
| NOT-A-DEFECT | 5 | L-002, L-005, L-010, L-015, L-016 |
| WONTFIX | 0 | — |
| UNPROVABLE | 0 | — |
| **Total** | **18** | |

(Counts recomputed from the table at the end of this round; see the report for the
reconciliation. L-012 shares its commit with L-011 — one mechanism, one revert unit —
which is a stated deviation from the one-commit-per-ID rule.)

## Survey coverage

- **Chrysalis Rust module** (`client/src-tauri/src/chrysalis/**`, ~7k lines): read by class.
  Honesty-of-reporting, concurrency (`is_draining`, `try_lock`, lock/await ordering),
  resource leaks, swallowed errors (`let _ =`, `.ok()`, `unwrap`/`expect` outside tests),
  dead/contradictory code. Every grep hit was read.
- **Frontend** (`client/src/**/*.ts{,x}`): grepped for empty catches, `.skip`/`.only`,
  swallowed async errors. Zero hits.
- **Server** (`server/modules`, `server/pb_hooks`): grepped for silenced failures. Hits are
  `|| true` on idempotent `systemctl enable` / `tc qdisc del` idioms, which are
  delete-or-add best effort by design, not decision-changing.
- **Not surveyed in depth this round:** the legacy client, the server's Go/Python helpers,
  and a test-by-test audit of the ~800 pre-existing Rust tests for vacuity. Stated as a
  coverage limit, not as a clean result.
