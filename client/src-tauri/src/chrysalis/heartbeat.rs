//! The heartbeat: the client's periodic check-in with the hub.
//!
//! Ports `legacy/wails-client/internal/heartbeat/heartbeat.go`, including its
//! constants — those were tuned against real school networks, not chosen by
//! feel.
//!
//! Three jobs, in order of importance:
//!
//! 1. **Suspension.** An operator can suspend a code at any time, and the next
//!    heartbeat is how the device finds out. Without this the client would keep
//!    working after a refund.
//! 2. **Config refresh.** The hub can push new connection parameters (a moved
//!    server, a rotated password, a tier change) so existing installs self-heal
//!    with no re-activation.
//! 3. **The update signal.** Updates are advertised through the heartbeat, not
//!    a separate poll, gated server-side by a per-device rollout percentage.

use crate::chrysalis::contract::{HeartbeatRequest, TierConfig};
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

/// How often to beat once things are healthy.
pub const MIN_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// Longest gap between beats, however many failures have accumulated.
pub const MAX_INTERVAL: Duration = Duration::from_secs(2 * 60 * 60);

/// How often a SUSPENDED device keeps asking whether it has been reinstated.
///
/// # Why a suspended device keeps beating at all
///
/// It used to stop for good: a refusal ended the loop (`Refused => break`), on the
/// reasoning that a device the hub will not serve has nothing to say. That is true
/// of the BEAT and false of the QUESTION the beat answers, and it produced the
/// worst property this feature has had — **a suspension could be set but never
/// lifted.** An operator unsuspends a code, the hub now says 200, and the one thing
/// that would discover it (a beat) had already been switched off. The student was
/// left on the kick-out screen until they restarted the app, and the screen tells
/// them to wait, so they waited.
///
/// A beat every two minutes is the smallest cadence that makes "ask them to lift
/// it, you will be back in without re-entering anything" true while a student is
/// looking at the screen. It is bounded on the hub side by that being the only
/// thing a suspended device sends — no tunnel, no config, no traffic — and it
/// costs the hub one cheap query per suspended device per two minutes.
///
/// Not zero: a suspended device in a classroom of suspended devices would
/// otherwise be a small thundering herd. Jitter is applied on top, as everywhere
/// else in the loop.
pub const SUSPENDED_INTERVAL: Duration = Duration::from_secs(2 * 60);

/// How long the tunnel keeps working without a successful heartbeat.
///
/// This is what makes a suspension eventually bite even if the device never
/// gets a clean heartbeat, and it is the window an operator has to react before
/// a paying student is cut off by an outage. Bounded by expiry being enforced
/// on every heartbeat.
pub const GRACE_PERIOD: Duration = Duration::from_secs(7 * 24 * 60 * 60);

// The per-attempt timeout lives in `chrysalis::hub::Timeout::Heartbeat` now, beside
// the other two hub timeouts, because a client built here would trust only the
// operating system's certificate store — see that module.

/// Proportions of jitter applied to each interval.
///
/// Without it, every client that was activated in the same class period beats
/// in lockstep — and a hub that is briefly behind sees a thundering herd the
/// moment it recovers.
const JITTER: f64 = 0.1;

/// A tolerant `Option<u64>`: anything that is not a non-negative integer becomes
/// `None` instead of failing the deserialization.
///
/// Used for the **advisory** free-tier fields. Their whole class is "a number
/// the hub sends to help the client meter itself"; none of them is load-bearing
/// for a connection, and none of them can be trusted to be well-formed by a
/// client that did not send them. A negative, a float or a string therefore
/// degrades to "no allowance", never to "this beat is malformed" — because
/// failing the beat would also discard the `server_config`, the `expires_at`
/// and the update signal, which have nothing to do with the free tier.
///
/// This is deliberately the opposite of the rule for `uot_port` and the other
/// frozen wire names, where a wrong value *should* be loud: those are needed to
/// connect, and a silent `None` there is the bug that killed UoT fleet-wide
/// (`FIXES.md` 29). Advisory data tolerates; contract data does not.
fn tolerant_u64<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match raw {
        Some(serde_json::Value::Number(n)) => n.as_u64(),
        _ => None,
    })
}

/// A tolerant `Option<u32>`, for [`tolerant_u64`]'s reason.
fn tolerant_u32<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match raw {
        Some(serde_json::Value::Number(n)) => n.as_u64().and_then(|v| u32::try_from(v).ok()),
        _ => None,
    })
}

/// Deserialises `expires_at` so that an explicit `null` is distinguishable from
/// an ABSENT key.
///
/// Serde's `Option<Option<T>>` does not do this on its own: the outer `Option`
/// consumes `null` and yields `None`, exactly as it does for a missing key. That
/// was measured, not assumed — the three-shape test below failed before this
/// helper existed. With `#[serde(default)]` the missing key never reaches here,
/// so any invocation means the key was present, and `null` is therefore an
/// ANSWER.
fn explicit_null_expiry<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

/// The subset of the heartbeat response the client acts on.
#[derive(Debug, Clone, Deserialize)]
pub struct HeartbeatResponse {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default)]
    pub server_config: Option<TierConfig>,
    #[serde(default)]
    pub udp_relay: bool,

    /// A hub base URL the operator suggests using instead of the built-in one.
    ///
    /// # Why the hub offers this at all
    ///
    /// A school network can refuse the compiled hostname outright (N4L classified
    /// it as uncategorised), which blocks activation, heartbeat **and** the update
    /// path at once — the failure prevents escaping the failure. The remedy is a
    /// second hostname plus a client that will use it, and the heartbeat is the
    /// only channel that reaches an already-installed device without a release.
    /// This is the same reasoning as [`crate::chrysalis::contract::ReleaseManifest`]:
    /// the update path must not require the thing that is broken.
    ///
    /// # Why it is a suggestion and not an instruction
    ///
    /// It is validated by [`crate::chrysalis::contract::resolve_hub_url`] before it is
    /// stored, and anything that is not an absolute `https` URL with no path falls
    /// back to the compiled default. A hub that sent a malformed or plaintext value
    /// therefore cannot strand the device it was trying to rescue — the worst case
    /// is that the offer is ignored.
    ///
    /// Absent for every deployment that has not configured an alias, which is the
    /// normal case and must stay silent.
    #[serde(default)]
    pub hub_alias: Option<String>,

    /// When this code lapses, exactly as the hub stores it.
    ///
    /// **Three shapes, and the difference between the first two is load-bearing:**
    ///
    ///   * the key is ABSENT  → `None`            → a hub that predates the field.
    ///     Leave whatever date the client already holds alone; we were told
    ///     nothing, and clearing a real date because an old hub stayed silent
    ///     would lose information the client legitimately has.
    ///   * the key is `null`  → `Some(None)`      → the hub says this code has NO
    ///     expiry. That is an answer, not a gap: the operator cleared it, or the
    ///     code was never given one. It must CLEAR the stored date, or the client
    ///     keeps counting down to an expiry the hub has withdrawn — the exact
    ///     "empty expiry means never, but the app still counts down" report.
    ///   * the key is a date  → `Some(Some(date))` → store it.
    ///
    /// This used to be `Option<String>`, which collapsed the first two into
    /// `None`. That is why a cleared expiry never reached the client: the only
    /// writer was gated on `is_some()`.
    ///
    /// Not reformatted here either: it is parsed with [`crate::chrysalis::expiry::parse`]
    /// at the point of display, so there is one parser and one dialect.
    #[serde(default, deserialize_with = "explicit_null_expiry")]
    pub expires_at: Option<Option<String>>,

    /// The free tier's monthly allowance, in **mebibytes**, sent by the hub.
    ///
    /// **Advisory, and absent for a paying tier.** The hub has no per-user
    /// accounting (one shared password per tier means free users are
    /// indistinguishable on the wire), so the client counts its own bytes —
    /// see [`crate::chrysalis::usage`]. It is a wire field rather than a constant
    /// precisely so the operator can change the allowance without shipping a
    /// release.
    ///
    /// **Absence means unlimited, not zero.** A paying tier omits this key, and
    /// so does an older hub that predates the free tier. Reading a missing
    /// allowance as "no bytes allowed" would silently throttle every user of a
    /// client built from this tree, so [`Self::allowance_bytes`] maps `None` to
    /// `None` and the callers treat that as "no quota to enforce".
    ///
    /// **A malformed value must not fail the whole beat.** `deserialize_with`
    /// drops a value that is not a non-negative integer (a negative count, a
    /// float, a string) to `None` rather than erroring, because this field is
    /// ADVISORY: a hub that sent a bad allowance must still be able to hand this
    /// device its config, its expiry and its update signal. Without this, one
    /// bad free-tier field would turn every beat into `Unreachable` — a paying
    /// student's tunnel quietly stops refreshing over a number that does not
    /// apply to them.
    #[serde(default, deserialize_with = "tolerant_u64")]
    pub free_allowance_mb: Option<u64>,

    /// The speed a free user drops to once the allowance is spent, in Mbps.
    ///
    /// The decided behaviour is *throttled further, not cut off*
    /// (`docs/business/04-tiers.md` §4.4.5): the app stays usable so the
    /// student does not uninstall it, while the paid tier becomes obviously
    /// worth it. Absent alongside a missing allowance.
    ///
    /// Tolerant of a malformed value for the same reason as
    /// [`Self::free_allowance_mb`] — see that field's note.
    #[serde(default, deserialize_with = "tolerant_u32")]
    pub free_throttle_mbps: Option<u32>,

    /// The advertised version, present only when this device is inside the
    /// rollout bucket. Absence is the normal case, not an error.
    #[serde(default)]
    pub update_available: Option<String>,

    /// Per-platform URL and checksum fields. Named `update_*` on the wire while
    /// the record stores `download_*`; the hub translates, and that rename is
    /// frozen. See `contract`.
    #[serde(default)]
    pub update_linux: Option<String>,
    #[serde(default)]
    pub update_windows: Option<String>,
    #[serde(default)]
    pub update_macos_intel: Option<String>,
    #[serde(default)]
    pub update_macos_arm: Option<String>,
    #[serde(default)]
    pub update_sha256_linux: Option<String>,
    #[serde(default)]
    pub update_sha256_windows: Option<String>,
    #[serde(default)]
    pub update_sha256_macos_intel: Option<String>,
    #[serde(default)]
    pub update_sha256_macos_arm: Option<String>,

    /// The legacy single-platform fields, kept for records that predate
    /// per-platform support. They describe the **Linux** binary only, which is
    /// why they are a fallback and never the first choice.
    #[serde(default)]
    pub update_url: Option<String>,
    #[serde(default)]
    pub update_sha256: Option<String>,

    /// Which version of the hub's enforcement logic answered this beat.
    ///
    /// # Why the client reads this at all
    ///
    /// The hooks that police suspension run on the deployed box, not in this
    /// checkout, and nothing here notices when they are stale. So "an operator
    /// suspended a device and it kept working" has two indistinguishable causes:
    /// the console never set the flag, or the box is running a hook old enough to
    /// ignore it. Reading the version turns that into one fact.
    ///
    /// **Absent means the hub predates the field** — which is itself proof of a
    /// deployment behind enforcement version 2, because that is the version that
    /// introduced the field. That is why this is `Option` and not `#[serde(default)]
    /// u32`: `0` would be a lie about a hub that simply never answered the
    /// question.
    ///
    /// Tolerant of a malformed value for the same reason as
    /// [`Self::free_allowance_mb`]: a hub sending `"3"` instead of `3` must not
    /// turn every beat into `Unreachable` over a field nothing acts on.
    #[serde(default, deserialize_with = "tolerant_u32")]
    pub enforcement_version: Option<u32>,
}

impl HeartbeatResponse {
    /// The download URL for a platform, falling back to the legacy field.
    ///
    /// The fallback is the historical bug in miniature: a record that only sets
    /// the legacy fields advertises the **Linux** binary to every platform, so
    /// Windows and macOS would download an ELF and fail the checksum. It is
    /// kept because a hub row may still be in that state, but the fork's own
    /// publishes always write per-platform values.
    #[must_use]
    pub fn download_url(&self, platform: &str) -> Option<&str> {
        let per_platform = match platform {
            crate::chrysalis::contract::PLATFORM_LINUX => self.update_linux.as_deref(),
            crate::chrysalis::contract::PLATFORM_WINDOWS => self.update_windows.as_deref(),
            crate::chrysalis::contract::PLATFORM_MACOS_INTEL => self.update_macos_intel.as_deref(),
            crate::chrysalis::contract::PLATFORM_MACOS_ARM => self.update_macos_arm.as_deref(),
            _ => None,
        };
        per_platform.or(self.update_url.as_deref())
    }

    /// The checksum for the artifact [`Self::download_url`] would fetch.
    #[must_use]
    pub fn download_sha256(&self, platform: &str) -> Option<&str> {
        let per_platform = match platform {
            crate::chrysalis::contract::PLATFORM_LINUX => self.update_sha256_linux.as_deref(),
            crate::chrysalis::contract::PLATFORM_WINDOWS => self.update_sha256_windows.as_deref(),
            crate::chrysalis::contract::PLATFORM_MACOS_INTEL => self.update_sha256_macos_intel.as_deref(),
            crate::chrysalis::contract::PLATFORM_MACOS_ARM => self.update_sha256_macos_arm.as_deref(),
            _ => None,
        };
        per_platform.or(self.update_sha256.as_deref())
    }

    /// Whether the hub reported a healthy account.
    ///
    /// A response with any other status is not a successful beat: treating it as
    /// one would reset the backoff and keep a suspended client looking healthy.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.status == "ok"
    }

    /// The free tier's monthly allowance as bytes, or `None` for "no quota".
    ///
    /// `None` means **unlimited**, which is the answer for every paying tier and
    /// for any hub that predates the free tier. It is deliberately not `Some(0)`:
    /// a zero allowance would throttle every client built from this tree, and an
    /// unknown key must never gate a paying user's traffic. An explicit
    /// `free_allowance_mb = 0` is treated the same way — the operator's way of
    /// turning the quota off without a release.
    ///
    /// The figure is **clamped** before conversion ([`crate::chrysalis::usage::sane_allowance_mb`]).
    /// An absurd value straight off the wire saturates the multiply below, and
    /// the saturated byte count then overflows `used * 10` in the classifier —
    /// which misreads every window as spent and throttles the student instantly
    /// and permanently. Clamping degrades toward "unlimited" instead.
    #[must_use]
    pub fn allowance_bytes(&self) -> Option<u64> {
        self.free_allowance_mb
            .filter(|mb| *mb > 0)
            .map(|mb| crate::chrysalis::usage::sane_allowance_mb(mb) * crate::chrysalis::usage::MIB)
    }
}

/// What a single beat did, so the caller can react.
#[derive(Debug, Clone)]
pub enum BeatOutcome {
    /// The account is in good standing; the payload may carry a config refresh
    /// and/or an update signal.
    Ok(Box<HeartbeatResponse>),
    /// The hub refused: suspended, expired, unknown, or a credential it would
    /// not accept. The device is no longer entitled, and the tunnel should come
    /// down.
    ///
    /// There used to be a separate [`StaleCredential`] arm for a 401 — the
    /// signal that a recognised device's session token had lapsed, which the
    /// supervisor answered by re-recognising. Tokens are gone with device
    /// recognition: a device always authenticates with its code, so a 401 can
    /// only mean the code itself is not accepted, which is a refusal.
    Refused { reason: String },
    /// A transport failure. The account is *not* known to be bad — the tunnel
    /// keeps working through the grace period.
    Unreachable { reason: String },
}

/// What a heartbeat authenticates with: the activation code.
///
/// This was a two-variant enum (a code, or a session token minted at device
/// recognition). Recognition is gone, and with it the token: a device always
/// holds a code now, and `crate::chrysalis::credential` is what keeps it from being
/// lost. The type is kept as a newtype rather than being replaced by a bare
/// `String` so the redaction and formatting rules below stay attached to the
/// value everywhere it is used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credential(String);

impl Credential {
    /// Wraps a stored activation code.
    #[must_use]
    pub fn code(code: impl Into<String>) -> Self {
        Self(code.into())
    }

    /// The credential's value, whichever kind it is.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// A redacted form for logs — never the whole value.
    ///
    /// A code is a bearer credential, so it is not logged in full. Twelve
    /// characters is enough to correlate two log lines and not enough to use.
    #[must_use]
    pub fn redacted(&self) -> String {
        self.as_str().chars().take(12).collect()
    }
}

/// How many consecutive failures have happened, and therefore how long to wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    consecutive_failures: u32,
}

impl Backoff {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            consecutive_failures: 0,
        }
    }

    pub const fn reset(&mut self) {
        self.consecutive_failures = 0;
    }

    pub const fn record_failure(&mut self) {
        // Saturating: past MAX_INTERVAL the delay is capped anyway, and
        // overflowing on a very long outage would be a buffer-overflow class
        // bug in a place nobody is looking.
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
    }

    #[must_use]
    pub const fn failures(self) -> u32 {
        self.consecutive_failures
    }

    /// The next delay: `MIN * 2^failures`, capped at `MAX`.
    ///
    /// The exponent is clamped before the shift so a long outage cannot
    /// overflow the multiplication.
    #[must_use]
    pub fn delay(self) -> Duration {
        if self.consecutive_failures == 0 {
            return MIN_INTERVAL;
        }
        let exponent = self.consecutive_failures.min(20);
        let scaled = MIN_INTERVAL.saturating_mul(1_u32 << exponent);
        scaled.min(MAX_INTERVAL)
    }

    /// The delay with ±10% jitter applied.
    #[must_use]
    pub fn jittered_delay(self) -> Duration {
        let base = self.delay().as_secs_f64();
        // A cheap deterministic-ish spread derived from the clock. Jitter does
        // not need to be cryptographic; it needs to differ between devices.
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let unit = f64::from(seed % 1000) / 1000.0; // 0.0..1.0
        let offset = base * JITTER * (2.0 * unit - 1.0); // -10%..+10%
        Duration::from_secs_f64((base + offset).max(1.0))
    }

    /// How much of the grace period is left, given the last success.
    ///
    /// `last_ok == 0` means the device has never had a successful heartbeat, so
    /// the full window applies from first launch. Returning zero there would cut
    /// off a device that has simply never been online.
    #[must_use]
    pub const fn remaining_grace(last_ok: i64, now: i64) -> Duration {
        if last_ok == 0 {
            return GRACE_PERIOD;
        }
        let elapsed = now.saturating_sub(last_ok);
        if elapsed < 0 {
            return GRACE_PERIOD;
        }
        GRACE_PERIOD.saturating_sub(Duration::from_secs(elapsed as u64))
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

/// Sends one heartbeat. Makes exactly one attempt.
///
/// `credential` is the activation code this device holds. `token` is sent empty:
/// it is a frozen wire field kept for deployed clients that still read it, and
/// nothing mints one any more.
pub async fn beat(credential: &Credential, fingerprint: &str) -> BeatOutcome {
    let body = HeartbeatRequest {
        code: credential.as_str(),
        fingerprint,
        token: "",
        // S1: this build runs the session probe, so it says so. A build that
        // predates the field sends nothing and the hub records nothing, which the
        // console renders as `unknown` — never `unsupported`.
        probe_capable: true,
    };

    // The hub base URL is resolved, not read from the constant: a device on a
    // network that refuses the default hostname honours a stored override. See
    // `contract::resolve_hub_url` — and note this is the ONE place a heartbeat
    // finds its hub, so the override cannot be honoured inconsistently.
    let hub = crate::chrysalis::contract::hub_url().await;

    // The shared client, so a machine whose OS certificate store cannot verify
    // the hub still heartbeats. See `chrysalis::hub` for why a hand-built client
    // fails on Windows.
    // The routing decision, including the maintenance tunnel — see
    // `activation_tunnel::hub_client_for`.
    let hub_client =
        crate::chrysalis::activation_tunnel::hub_client_for(&hub, crate::chrysalis::hub::Timeout::Heartbeat).await;
    if hub_client.diagnosis().is_some() {
        tracing::warn!(target: "chrysalis::hub", "{}", hub_client.describe());
    }

    let response = match hub_client
        .client()
        .post(format!("{hub}/api/heartbeat"))
        .json(&body)
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => {
            // No HTTP status at all: nothing answered. The retry replaces the
            // failed attempt exactly once, and its response is read through
            // `read_beat` — the same rules as the direct path below, so the two
            // routes cannot diverge in how they read the hub's answer.
            match retry_beat_over_maintenance(&error, hub.as_str(), &body).await {
                Ok(Some(response)) => return read_beat(response).await,
                Ok(None) => {}
                // The local engine had died. Restarted, not re-routed, and reported
                // in words that do not describe the network.
                Err(engine_dead) => return BeatOutcome::Unreachable { reason: engine_dead },
            }

            // A reset during the handshake — or a refusal — means the network is
            // blocking the hub by NAME. The tunnel presents none, so it is worth
            // one attempt; and only those failures, because a DNS failure, a
            // certificate error or a timeout is not fixed by a different transport.
            //
            // A heartbeat is the one call that runs on a loop, so this must not
            // become a per-beat engine spawn on a network where the tunnel is
            // also blocked: the spawned engine exits immediately when the hub
            // refuses, and `Backoff` already spaces attempts out. The spawn only
            // happens on the reset/refused path, which cannot happen on a network
            // that permits the hub at all.
            let failure = crate::chrysalis::hub::Failure::classify(&error);
            if failure.retryable_over_tunnel() && crate::chrysalis::activation_tunnel::activation_tunnel_available() {
                tracing::warn!(
                    target: "chrysalis::activation_tunnel",
                    "the direct heartbeat failed as {failure:?} (the signature of a name-based \
                     block); retrying through the activation tunnel"
                );
                match crate::chrysalis::activation_tunnel::post(
                    "/api/heartbeat",
                    &body,
                    crate::chrysalis::hub::Timeout::Heartbeat,
                )
                .await
                {
                    Ok(parsed) => return classify_tunnel_response(parsed),
                    Err(tunnel_error) => {
                        return BeatOutcome::Unreachable {
                            reason: format!(
                                "could not reach the hub directly ({}); {}",
                                describe_beat_chain(&error),
                                crate::chrysalis::activation_tunnel::did_not_carry(&format!("{tunnel_error:#}"))
                            ),
                        };
                    }
                }
            }

            // The remedy is appended, not replaced: `describe_beat_chain` is the
            // evidence and the remedy is the instruction, and the Account screen
            // shows this string to a student who is deciding whether their network
            // is the problem. A DNS failure used to arrive here with no remedy at
            // all, because `Failure::Transport` had none.
            let remedy = failure.remedy().map(|remedy| format!(" {remedy}")).unwrap_or_default();
            return BeatOutcome::Unreachable {
                reason: format!("could not reach the hub: {}.{remedy}", describe_beat_chain(&error)),
            };
        }
    };

    read_beat(response).await
}

/// One retry of the heartbeat through the maintenance route, when this failure
/// calls for it.
///
/// Returns `None` when the route should not be used (the hub ANSWERED, whatever
/// the status), when no route could be formed, or when one was used and also
/// failed — in every case the call site reports the original failure, which is the
/// one that describes the network. The log line names which of the three it was.
///
/// Extracted from `beat`'s error arm: that arm already consults the classifier and
/// may fall back to the activation tunnel, and the extra branch inline pushed the
/// function past this crate's cognitive-complexity limit.
async fn retry_beat_over_maintenance<B: serde::Serialize + Sync>(
    error: &reqwest::Error,
    hub: &str,
    body: &B,
) -> Result<Option<reqwest::Response>, String> {
    if !crate::chrysalis::activation_tunnel::note_failure_and_decide_retry(error) {
        return Ok(None);
    }
    // `_retry`, not `hub_client_for`: this call site may START a maintenance engine.
    // A heartbeat on a device that dropped its plan tunnel is exactly when an engine
    // may have been stopped at TUN-up and never restarted.
    let retry =
        match crate::chrysalis::activation_tunnel::hub_client_for_retry(hub, crate::chrysalis::hub::Timeout::Heartbeat)
            .await
        {
            Ok(client) => client,
            Err(reason) => {
                // Nothing was sent: no route could be formed. Do not report it as a
                // beat that went through the tunnel and failed.
                tracing::warn!(
                    target: "chrysalis::activation_tunnel",
                    "the direct heartbeat produced no response, and no maintenance route could be \
                     formed ({reason:?}); the beat was not retried through it"
                );
                return Ok(None);
            }
        };
    tracing::warn!(
        target: "chrysalis::activation_tunnel",
        "the direct heartbeat produced no response; retrying through the maintenance tunnel"
    );
    let sent = crate::chrysalis::activation_tunnel::while_in_flight(
        retry.client().post(format!("{hub}/api/heartbeat")).json(body).send(),
    )
    .await;
    if crate::chrysalis::activation_tunnel::log_retry_outcome(&sent) {
        return Ok(sent.ok());
    }
    if crate::chrysalis::activation_tunnel::note_engine_gone().await {
        return Err(crate::chrysalis::activation_tunnel::engine_dead_message().to_owned());
    }
    Ok(None)
}

/// Turns a heartbeat response into an outcome.
///
/// Extracted so the direct route and the maintenance route read the hub's answer
/// through exactly the same rules — a second parse path is how two routes start
/// disagreeing about what the hub said, which is the defect class this module
/// keeps paying for.
async fn read_beat(response: reqwest::Response) -> BeatOutcome {
    let status = response.status();
    let code = status.as_u16();
    let text = match response.text().await {
        Ok(text) => text,
        Err(error) => {
            return BeatOutcome::Unreachable {
                reason: format!("hub returned an unreadable body ({status}): {error}"),
            };
        }
    };

    classify_response(code, &text)
}

/// Renders a `reqwest::Error` and its source chain.
///
/// The same defect as `activation.rs::describe_chain`, and the same reason: a
/// heartbeat's failure reason reaches the UI and the support log, and `{error}`
/// prints only "error sending request for url (…)" — which names neither the
/// network's behaviour nor ours. See that function for the measurement.
fn describe_beat_chain(error: &reqwest::Error) -> String {
    use std::error::Error as _;

    let mut rendered = error.to_string();
    let mut cursor = error.source();
    while let Some(current) = cursor {
        rendered.push_str(": ");
        rendered.push_str(&current.to_string());
        cursor = current.source();
    }
    rendered
}

/// Classifies a heartbeat that arrived **through the tunnel**.
///
/// A tunnel response is a `HeartbeatResponse` that has already been parsed, so
/// there is no status code to re-read — but the meaning must be identical to the
/// direct path's, and that meaning lives in one place: the same status rule
/// [`classify_response`] applies. Rather than restate it, this fails a body whose
/// `status` is not a success exactly as the direct path does, so a hub that
/// refuses an expired code cannot be answered as though it had accepted it.
fn classify_tunnel_response(parsed: HeartbeatResponse) -> BeatOutcome {
    if parsed.is_ok() {
        BeatOutcome::Ok(Box::new(parsed))
    } else {
        BeatOutcome::Unreachable {
            reason: format!("the hub reported status {:?}", parsed.status),
        }
    }
}

/// Decides what a response means, from its status code and body. Pure, so the
/// whole mapping is testable without a network.
///
/// The rule that matters: a **definite** answer about the account is a refusal,
/// and a status the client does not recognise is a transport failure it may
/// retry. Getting a status into the wrong bucket is not cosmetic — a refusal
/// filed as `Unreachable` is retried forever and the tunnel stays up, which is
/// how an expired code kept working.
///
/// Refusals are 403 (suspended / bound elsewhere), 404 (unknown code) and **410
/// (expired)**. 410 was missing, so an expired code's refusal was retried as
/// though it were a flaky network — half of why nothing ever expired.
///
/// **401 is deliberately its own arm, not a refusal.** A 401 from this endpoint
/// means the credential is not one the hub will accept, which for a
/// code-authenticated device means the code itself — an unknown code answers
/// 404, so a 401 here is treated as a refusal and the device is torn down.
/// There is no token to renew any more: tokens went with device recognition.
// `pub(crate)` only so the eviction contract test in `runtime` can drive the
// REAL classifier with the REAL bytes the hook emits. A test that re-implemented
// this would be free to agree with the hub about the wrong thing.
#[must_use]
pub(crate) fn classify_response(code: u16, text: &str) -> BeatOutcome {
    let message = || {
        serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|value| value.get("message").and_then(|m| m.as_str()).map(str::to_owned))
            .unwrap_or_else(|| format!("the hub refused this device ({code})"))
    };

    // 401 is included with the other refusals. It used to be the token path's
    // signal to renew; with tokens gone it means the hub will not accept this
    // code, which is a refusal like any other.
    if matches!(code, 401 | 403 | 404 | 410) {
        return BeatOutcome::Refused { reason: message() };
    }

    if !(200..300).contains(&code) {
        return BeatOutcome::Unreachable {
            reason: format!("the hub returned {code}"),
        };
    }

    match serde_json::from_str::<HeartbeatResponse>(text) {
        Ok(parsed) if parsed.is_ok() => BeatOutcome::Ok(Box::new(parsed)),
        Ok(parsed) => BeatOutcome::Unreachable {
            reason: format!("the hub reported status {:?}", parsed.status),
        },
        Err(error) => BeatOutcome::Unreachable {
            reason: format!("the hub returned an unexpected shape: {error}"),
        },
    }
}

/// The heartbeat loop's control handle.
///
/// Owns the running task so the app can start it once after activation and stop
/// it cleanly on exit. A loop that outlived the app would keep a suspended code
/// looking alive, and a loop that started before activation would beat with no
/// code.
pub struct HeartbeatLoop {
    stop: Arc<Notify>,
    /// Wakes the loop out of its sleep so it beats immediately.
    ///
    /// Needed because the interval is a *floor* (5 minutes, and up to 2 hours
    /// after failures), so without this the only way to learn the account's
    /// current state is to wait for the timer. A student who has just renewed —
    /// or an operator who has just suspended a code — should not have to wait for
    /// a backoff that was computed for a network problem that has long since
    /// passed.
    beat_now: Arc<Notify>,
    /// Completions of a beat that was asked for by [`HeartbeatLoop::beat_now`].
    ///
    /// # Why a second primitive, rather than reusing `beat_now`
    ///
    /// `beat_now` only *wakes the loop*. Its `notify_one` returns as soon as the
    /// value is stored, so a caller that awaits nothing learns nothing — and the
    /// UI did exactly that: it cleared its "Checking…" flag the moment the IPC
    /// command returned, which is before the request was even sent. The button
    /// therefore animated a state it had not observed, in single-digit
    /// milliseconds, while the hub round trip that the student is actually waiting
    /// for had not begun. That is the "flicks from state to state so fast it seems
    /// off" report.
    ///
    /// So the request and the completion are separate signals. A caller that only
    /// wants to shorten the wait uses `beat_now` and returns immediately (the
    /// tray, the periodic nudge); a caller that must *report* the outcome awaits
    /// [`HeartbeatLoop::beat_now_and_wait`].
    ///
    /// This is not a queue: `Notify::notify_waiters` wakes whoever is waiting at
    /// that instant, so a beat completing with nobody listening is simply not
    /// observed. That is the intended semantic — the completion is an event for
    /// whoever asked, not a durable record. The durable record is the stored
    /// expiry, which `chrysalis_status` reads.
    beat_done: Arc<Notify>,
    task: tokio::task::JoinHandle<()>,
}

impl HeartbeatLoop {
    /// Runs `on_outcome` after every beat until stopped.
    ///
    /// The callback is the seam the UI and the tunnel use: it receives the
    /// refresh and the update signal, and decides what to apply. Keeping policy
    /// out of here is what stops this module from needing to know about the core
    /// manager.
    pub fn start<F>(credential: Credential, fingerprint: String, on_outcome: F) -> Self
    where
        F: Fn(BeatOutcome) + Send + 'static,
    {
        let stop = Arc::new(Notify::new());
        let stop_signal = Arc::clone(&stop);
        let beat_now = Arc::new(Notify::new());
        let beat_now_signal = Arc::clone(&beat_now);
        let beat_done = Arc::new(Notify::new());
        let beat_done_signal = Arc::clone(&beat_done);

        let task = tokio::spawn(async move {
            let mut backoff = Backoff::new();

            loop {
                let outcome = beat(&credential, &fingerprint).await;

                // A refusal does NOT end the loop, and that reversal is the fix
                // for "a suspension can be set but never lifted". It used to
                // `break` here, on the reasoning that a device the hub will not
                // serve has nothing to say — which is true of the beat and false
                // of the question it asks. Unsuspending a code changes the hub's
                // answer to 200, and the only thing that would discover it had
                // already been switched off, so the student sat on the kick-out
                // screen waiting for a reinstatement nothing was looking for.
                //
                // Instead the loop keeps asking, slowly, for as long as the device
                // is suspended (`SUSPENDED_INTERVAL`). The hub sees one cheap query
                // per suspended device per interval — no config, no traffic, no
                // tunnel — which is the cost of making "you will be back in as soon
                // as they lift it" true.
                let refused = matches!(outcome, BeatOutcome::Refused { .. });
                match &outcome {
                    BeatOutcome::Ok(_) => backoff.reset(),
                    BeatOutcome::Refused { .. } | BeatOutcome::Unreachable { .. } => {
                        backoff.record_failure();
                    }
                }

                on_outcome(outcome);
                // Raised AFTER `on_outcome`, so a caller awaiting this can rely on
                // everything a completed beat changes — the stored expiry, the
                // applied config — having already happened. Signalling first would
                // hand the UI a fresh flag over stale state, which is the same lie
                // in a new place. The `break` that used to sit above raised this
                // separately for the terminal case; there is no terminal case now,
                // so there is one wake site and no way for the two to drift.
                wake_waiting_beat(&beat_done_signal);

                // A suspended device is answered on a FIXED short interval, not on
                // the failure backoff: the backoff exists to stop a device with a
                // broken network from hammering the hub, while a suspended device
                // has a working network and a question worth re-asking.
                let delay = if refused {
                    SUSPENDED_INTERVAL
                } else {
                    backoff.jittered_delay()
                };
                tokio::select! {
                    () = stop_signal.notified() => break,
                    // A beat was asked for. Wake now and beat on the next
                    // iteration, resetting nothing: the backoff is left alone so
                    // a manual check does not silently paper over a genuine
                    // outage by pretending the schedule was met.
                    () = beat_now_signal.notified() => {}
                    () = tokio::time::sleep(delay) => {}
                }
            }
        });

        Self {
            stop,
            beat_now,
            beat_done,
            task,
        }
    }

    /// Asks the loop to beat as soon as it can, without waiting out its delay.
    ///
    /// A no-op if a beat is already in flight or imminent; the point is to stop a
    /// *long* wait, not to queue extra requests. Deliberately does not reset the
    /// backoff, so this cannot be used to keep a failing device hammering the hub.
    ///
    /// Returns immediately. Use [`Self::control`] and
    /// [`HeartbeatControl::beat_now_and_wait`] when the caller has something to
    /// *report* about the outcome.
    pub fn beat_now(&self) {
        self.beat_now.notify_one();
    }

    /// Stops the loop and waits for it to finish.
    pub async fn stop(self) {
        self.stop.notify_one();
        let _ = self.task.await;
    }

    /// A cloneable handle for asking the loop to beat and waiting for it.
    ///
    /// Separate from `self` because `HeartbeatLoop` owns the task's
    /// `JoinHandle` and therefore cannot be cloned — while the *waiting* caller
    /// sits in an async command that must not hold the loop's mutex across a
    /// network round trip. The handle carries only the two notifiers.
    #[must_use]
    pub fn control(&self) -> HeartbeatControl {
        HeartbeatControl {
            beat_now: Arc::clone(&self.beat_now),
            beat_done: Arc::clone(&self.beat_done),
        }
    }
}

/// The cloneable half of a running loop: request a beat, wait for it, hear about
/// it.
///
/// Holds neither the task nor the stop signal, so it cannot stop or restart the
/// loop — it can only ask it to do the thing it already does.
#[derive(Clone)]
pub struct HeartbeatControl {
    beat_now: Arc<Notify>,
    beat_done: Arc<Notify>,
}

impl HeartbeatControl {
    /// Asks the loop to beat as soon as it can. Returns immediately.
    pub fn beat_now(&self) {
        self.beat_now.notify_one();
    }

    /// Asks the loop to beat, and resolves once that beat has completed and its
    /// outcome has been applied.
    ///
    /// Registration happens **before** the request, or a fast completion could
    /// land in the window between the two and be missed — leaving the caller
    /// asleep until the *next* beat, minutes later.
    pub async fn beat_now_and_wait(&self) {
        let done = self.beat_done.notified();
        tokio::pin!(done);
        done.as_mut().enable();

        self.beat_now.notify_one();
        done.await;
    }
}

/// Wakes anything awaiting a beat completion, without storing a permit.
///
/// `notify_waiters` rather than `notify_one`: a completion is a broadcast to
/// whoever is currently waiting, and nobody is owed a completion that happened
/// while they were not listening. `notify_one` would leave a permit behind, so a
/// later `beat_now_and_wait` could resolve on a *previous* beat's completion and
/// report success for a request that had not been sent — the precise bug this
/// signal exists to remove.
fn wake_waiting_beat(signal: &Arc<Notify>) {
    signal.notify_waiters();
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, reason = "tests assert by panicking")]
mod tests {
    use super::*;

    /// A refusal status must be a refusal, whatever the account problem behind
    /// it. **410 (expired) is the one that matters most**, because it is what the
    /// hub sends for a lapsed code and it was the one missing — so an expired
    /// device's refusal was retried forever as `Unreachable` and the tunnel
    /// stayed up.
    ///
    /// This is the client half of "expiry does not work"; the hub half is the
    /// missing check in `heartbeat.pb.js`. Neither alone fixes it.
    #[test]
    fn terminal_statuses_are_refusals_not_retries() {
        for code in [403, 404, 410] {
            let outcome = classify_response(code, r#"{"message":"Code expired"}"#);
            assert!(
                matches!(outcome, BeatOutcome::Refused { .. }),
                "status {code} is a definite answer and must not be retried, got {outcome:?}"
            );
        }
    }

    /// The reason is carried through from the hub's body, so a student is told
    /// *why* — "Code expired" is actionable, "refused" is not.
    #[test]
    fn a_refusal_carries_the_hubs_own_reason() {
        let outcome = classify_response(410, r#"{"code":410,"message":"Code expired"}"#);
        match outcome {
            BeatOutcome::Refused { reason } => assert_eq!(reason, "Code expired"),
            other => panic!("expected Refused, got {other:?}"),
        }
    }

    /// A transport failure must NOT be a refusal: cutting off a paying student
    /// because the school network dropped a packet is the failure the grace
    /// period exists to prevent.
    #[test]
    fn server_errors_are_retried_not_refused() {
        for code in [500, 502, 503, 429] {
            let outcome = classify_response(code, "");
            assert!(
                matches!(outcome, BeatOutcome::Unreachable { .. }),
                "status {code} is a transient failure, not a refusal, got {outcome:?}"
            );
        }
    }

    /// The success path still parses, and a 200 whose body says otherwise is not
    /// a successful beat.
    #[test]
    fn a_200_with_a_non_ok_status_is_not_success() {
        let ok = classify_response(200, r#"{"status":"ok"}"#);
        assert!(matches!(ok, BeatOutcome::Ok(_)), "a well-formed ok beat must parse");

        let not_ok = classify_response(200, r#"{"status":"paused"}"#);
        assert!(
            matches!(not_ok, BeatOutcome::Unreachable { .. }),
            "a 200 that does not claim ok must not be treated as success"
        );
    }

    /// These constants are tuned against real school networks. Changing one by
    /// feel changes how quickly a suspended student loses access and how much
    /// load a recovering hub takes.
    #[test]
    fn intervals_match_the_deployed_contract() {
        assert_eq!(MIN_INTERVAL, Duration::from_secs(300), "5 minutes");
        assert_eq!(MAX_INTERVAL, Duration::from_secs(7200), "2 hours");
        assert_eq!(GRACE_PERIOD, Duration::from_secs(604_800), "7 days");
    }

    /// Backoff doubles from the minimum and never exceeds the maximum, however
    /// long the outage lasts.
    #[test]
    fn backoff_doubles_then_caps() {
        let mut backoff = Backoff::new();
        assert_eq!(backoff.delay(), MIN_INTERVAL);

        backoff.record_failure();
        assert_eq!(backoff.delay(), MIN_INTERVAL * 2);

        backoff.record_failure();
        assert_eq!(backoff.delay(), MIN_INTERVAL * 4);

        for _ in 0..50 {
            backoff.record_failure();
        }
        assert_eq!(backoff.delay(), MAX_INTERVAL, "a long outage must cap, not overflow");
    }

    /// A success must return the interval to the minimum, or a device that
    /// recovered would keep beating hours apart.
    #[test]
    fn success_resets_the_backoff() {
        let mut backoff = Backoff::new();
        for _ in 0..5 {
            backoff.record_failure();
        }
        assert!(backoff.delay() > MIN_INTERVAL);

        backoff.reset();
        assert_eq!(backoff.delay(), MIN_INTERVAL);
        assert_eq!(backoff.failures(), 0);
    }

    /// Jitter must stay near the base delay: large enough to spread a fleet,
    /// small enough that the interval is still what it claims to be.
    #[test]
    fn jitter_stays_within_ten_percent() {
        let mut backoff = Backoff::new();
        backoff.record_failure();
        let base = backoff.delay().as_secs_f64();

        for _ in 0..200 {
            let jittered = backoff.jittered_delay().as_secs_f64();
            assert!(
                jittered >= base * 0.89 && jittered <= base * 1.11,
                "jittered {jittered} drifted outside ±10% of {base}"
            );
        }
    }

    /// A device that has never beaten gets the full window, not zero — it has
    /// simply never been online.
    #[test]
    fn a_device_that_never_beats_gets_the_whole_grace_period() {
        assert_eq!(Backoff::remaining_grace(0, 1_000_000), GRACE_PERIOD);
    }

    #[test]
    fn grace_counts_down_from_the_last_success() {
        let now = 1_000_000;
        let day = 86_400;

        assert_eq!(Backoff::remaining_grace(now, now), GRACE_PERIOD);
        assert_eq!(
            Backoff::remaining_grace(now - day, now),
            GRACE_PERIOD - Duration::from_secs(day as u64)
        );
    }

    /// Once the window has elapsed the answer is zero, not an underflow — a
    /// wrapped grace period would grant unlimited access.
    #[test]
    fn an_expired_grace_period_is_zero_not_negative() {
        let now = 1_000_000;
        let long_ago = now - 10_000_000;
        assert_eq!(Backoff::remaining_grace(long_ago, now), Duration::ZERO);
    }

    /// A clock that jumps backwards (NTP correction, timezone change) must not
    /// read as "grace expired".
    #[test]
    fn a_backwards_clock_does_not_expire_the_grace_period() {
        let now = 1_000_000;
        let future = now + 5_000;
        assert_eq!(Backoff::remaining_grace(future, now), GRACE_PERIOD);
    }

    const PLATFORM: &str = "linux";

    /// The three shapes of `expires_at`, kept distinct.
    ///
    /// This is R5's wire half. `Option<String>` collapsed "the hub omitted the
    /// field" and "the hub said null", so a cleared expiry could never reach the
    /// client and it kept counting down to a date the hub had withdrawn. The
    /// outer `Option` is what separates "we were told nothing" from "we were told
    /// there is nothing" — and the difference is the difference between keeping a
    /// real date and clearing a withdrawn one.
    #[test]
    fn a_null_expiry_is_distinct_from_an_absent_key() {
        let null: HeartbeatResponse =
            serde_json::from_str(r#"{"status":"ok","expires_at":null}"#).expect("null must parse");
        assert_eq!(
            null.expires_at,
            Some(None),
            "an explicit null means 'no expiry' and must be actionable"
        );

        let missing: HeartbeatResponse = serde_json::from_str(r#"{"status":"ok"}"#).expect("a missing key must parse");
        assert_eq!(
            missing.expires_at, None,
            "a missing key means an older hub said nothing; it must not clear a date"
        );

        let dated: HeartbeatResponse =
            serde_json::from_str(r#"{"status":"ok","expires_at":"2030-01-01 00:00:00.000Z"}"#)
                .expect("a date must parse");
        assert_eq!(dated.expires_at, Some(Some("2030-01-01 00:00:00.000Z".to_owned())));
    }

    /// The per-platform field must win over the legacy one.
    #[test]
    fn per_platform_fields_take_precedence() {
        let response = HeartbeatResponse {
            status: "ok".into(),
            tier: None,
            server_config: None,
            udp_relay: false,
            hub_alias: None,
            expires_at: None,
            free_allowance_mb: None,
            free_throttle_mbps: None,
            update_available: Some("2.0.0".into()),
            update_linux: Some("https://hub/updates/2.0.0/locus-linux-amd64".into()),
            update_windows: Some("https://hub/updates/2.0.0/locus-windows-amd64.exe".into()),
            update_macos_intel: None,
            update_macos_arm: None,
            update_sha256_linux: Some("aaa".into()),
            update_sha256_windows: Some("bbb".into()),
            update_sha256_macos_intel: None,
            update_sha256_macos_arm: None,
            update_url: Some("https://hub/updates/2.0.0/locus-linux-amd64".into()),
            update_sha256: Some("legacy".into()),
            enforcement_version: None,
        };

        assert_eq!(
            response.download_url(PLATFORM),
            Some("https://hub/updates/2.0.0/locus-linux-amd64")
        );
        assert_eq!(
            response.download_sha256(PLATFORM),
            Some("aaa"),
            "the per-platform hash must win over the legacy single hash"
        );
    }

    /// A record carrying only the legacy fields is the documented hazard: it
    /// describes the Linux binary, so a Windows client would fetch an ELF. The
    /// fallback exists for compatibility, so it must be *observable*.
    #[test]
    fn the_legacy_fallback_is_used_only_when_the_platform_field_is_absent() {
        let response = HeartbeatResponse {
            status: "ok".into(),
            tier: None,
            server_config: None,
            udp_relay: false,
            hub_alias: None,
            expires_at: None,
            free_allowance_mb: None,
            free_throttle_mbps: None,
            update_available: Some("2.0.0".into()),
            update_linux: None,
            update_windows: None,
            update_macos_intel: None,
            update_macos_arm: None,
            update_sha256_linux: None,
            update_sha256_windows: None,
            update_sha256_macos_intel: None,
            update_sha256_macos_arm: None,
            update_url: Some("https://hub/updates/2.0.0/locus-linux-amd64".into()),
            update_sha256: Some("legacy".into()),
            enforcement_version: None,
        };

        assert_eq!(
            response.download_url(crate::chrysalis::contract::PLATFORM_WINDOWS),
            Some("https://hub/updates/2.0.0/locus-linux-amd64"),
            "the fallback returns the linux URL even for windows — which is why the \
             publish path must always write per-platform fields"
        );
    }

    /// A response the hub considers unhealthy is not a successful beat.
    #[test]
    fn a_non_ok_status_is_not_a_success() {
        let response = HeartbeatResponse {
            status: "degraded".into(),
            tier: None,
            server_config: None,
            udp_relay: false,
            hub_alias: None,
            expires_at: None,
            free_allowance_mb: None,
            free_throttle_mbps: None,
            update_available: None,
            update_linux: None,
            update_windows: None,
            update_macos_intel: None,
            update_macos_arm: None,
            update_sha256_linux: None,
            update_sha256_windows: None,
            update_sha256_macos_intel: None,
            update_sha256_macos_arm: None,
            update_url: None,
            update_sha256: None,
            enforcement_version: None,
        };
        assert!(!response.is_ok());
    }

    /// The live hub response shape, captured from the deployed server, must
    /// parse — including `uot_port` nested inside `server_config`.
    #[test]
    fn parses_a_live_hub_response() {
        let live = r#"{
          "status": "ok",
          "server_time": "2026-09-19T10:09:42.945Z",
          "tier": "strike",
          "server_config": {
            "server": "networkingguides.duckdns.org",
            "server_port": 8445,
            "password": "3467ce5ae756c185f45be91fed2dbeb6",
            "method": "2022-blake3-aes-256-gcm",
            "uot_port": 8446
          },
          "udp_relay": true
        }"#;

        let response: HeartbeatResponse = serde_json::from_str(live).expect("the live response shape must parse");

        assert!(response.is_ok());
        assert_eq!(response.tier.as_deref(), Some("strike"));

        let config = response.server_config.expect("server_config must parse");
        assert_eq!(config.server_port, 8445);
        assert_eq!(
            config.uot_port, 8446,
            "nested uot_port must survive deserialisation or the Strike tier loses UDP"
        );
        assert!(config.uot_enabled(response.udp_relay));
    }

    /// A malformed allowance must not fail the whole beat.
    ///
    /// The allowance is ADVISORY. If a bad free-tier number made the response
    /// unparseable, the beat would be discarded as `Unreachable` — and with it
    /// the `server_config`, the `expires_at` and any update signal. A paying
    /// student's tunnel would quietly stop refreshing over a field that does not
    /// even apply to them.
    #[test]
    fn a_malformed_allowance_does_not_fail_the_beat() {
        for bad in ["-1", "5.5", "\"5120\"", "null", "{}"] {
            let json =
                format!(r#"{{"status":"ok","tier":"free","free_allowance_mb":{bad},"free_throttle_mbps":{bad}}}"#);
            let response: HeartbeatResponse = serde_json::from_str(&json)
                .unwrap_or_else(|e| panic!("a bad allowance ({bad}) must not fail the beat: {e}"));
            assert!(response.is_ok(), "the beat itself is still good ({bad})");
            assert_eq!(
                response.free_allowance_mb, None,
                "a malformed allowance reads as absent, not as a number ({bad})"
            );
            assert_eq!(response.allowance_bytes(), None);
            assert_eq!(
                response.tier.as_deref(),
                Some("free"),
                "the rest of the payload survives ({bad})"
            );
        }
    }

    /// A well-formed allowance still parses, including zero.
    ///
    /// The tolerance must not swallow real values — the failure mode of an
    /// over-eager guard is that it silently disables the feature it protects.
    #[test]
    fn a_well_formed_allowance_still_parses() {
        let json = r#"{"status":"ok","tier":"free","free_allowance_mb":5120,"free_throttle_mbps":1}"#;
        let response: HeartbeatResponse = serde_json::from_str(json).expect("a good allowance must parse");
        assert_eq!(response.free_allowance_mb, Some(5120));
        assert_eq!(response.free_throttle_mbps, Some(1));
        assert_eq!(response.allowance_bytes(), Some(5120 * 1024 * 1024));

        // Zero is the operator switching the quota off, and must survive as a
        // real value — not be treated as malformed.
        let off = r#"{"status":"ok","tier":"free","free_allowance_mb":0}"#;
        let response: HeartbeatResponse = serde_json::from_str(off).expect("zero must parse");
        assert_eq!(response.free_allowance_mb, Some(0));
        assert_eq!(
            response.allowance_bytes(),
            None,
            "zero means no quota, not zero bytes allowed"
        );
    }

    /// An absurd allowance is clamped before it becomes bytes.
    ///
    /// Straight off the wire, `u64::MAX` saturates the multiply and the saturated
    /// value then overflows `used * 10` in the classifier, which misreads every
    /// window as spent — the student is throttled instantly and permanently.
    /// Clamping degrades toward "unlimited", the safe direction.
    #[test]
    fn an_absurd_allowance_is_clamped_to_a_usable_byte_count() {
        let json = format!(r#"{{"status":"ok","tier":"free","free_allowance_mb":{}}}"#, u64::MAX);
        let response: HeartbeatResponse = serde_json::from_str(&json).expect("an absurd allowance must still parse");
        let bytes = response.allowance_bytes().expect("a quota is still applied");
        assert_eq!(
            bytes,
            crate::chrysalis::usage::MAX_SANE_ALLOWANCE_MB * crate::chrysalis::usage::MIB,
            "the absurd value must be clamped, not saturated into nonsense"
        );
    }

    /// A beat requested through the control handle must **resolve**, not return
    /// immediately.
    ///
    /// This is the guard for the "Check status now" flicker. The old path used
    /// `Notify::notify_one` alone, which returns as soon as the value is stored —
    /// so the UI cleared its pending state in single-digit milliseconds while the
    /// hub round trip it was reporting on had not begun. The test asserts the
    /// command's own contract: it resolves only after a completion is signalled.
    ///
    /// Written against the raw signal rather than a live loop, because the point
    /// is the *waiting* behaviour, not the network. The loop's own completion
    /// signalling is covered by `a_completed_beat_wakes_a_waiter`.
    #[tokio::test]
    async fn beat_now_and_wait_does_not_resolve_before_completion() {
        let beat_now = Arc::new(Notify::new());
        let beat_done = Arc::new(Notify::new());
        let control = HeartbeatControl {
            beat_now: Arc::clone(&beat_now),
            beat_done: Arc::clone(&beat_done),
        };

        // Race the wait against a short timer. The wait must NOT win: nothing has
        // signalled completion yet.
        let waiter = tokio::spawn(async move { control.beat_now_and_wait().await });

        let early = tokio::time::timeout(std::time::Duration::from_millis(50), waiter)
            .await
            .is_ok();
        assert!(
            !early,
            "beat_now_and_wait resolved before any completion was signalled; \
             this is the flicker bug — the caller would report success for a beat \
             that had not happened"
        );

        // Now signal completion, as the loop does.
        beat_done.notify_waiters();

        // And confirm the request itself was actually made.
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), beat_now.notified())
                .await
                .is_ok(),
            "beat_now_and_wait must request a beat, not merely wait for one"
        );
    }

    /// The order matters: the request must be issued before the wait begins, and
    /// a completion signalled *after* registration must reach the waiter.
    #[tokio::test]
    async fn a_completed_beat_wakes_a_waiter() {
        let beat_now = Arc::new(Notify::new());
        let beat_done = Arc::new(Notify::new());
        let control = HeartbeatControl {
            beat_now: Arc::clone(&beat_now),
            beat_done: Arc::clone(&beat_done),
        };

        let signaller = tokio::spawn(async move {
            // Wait for the request, then report completion, as the loop does.
            beat_now.notified().await;
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            beat_done.notify_waiters();
        });

        let waited = tokio::time::timeout(std::time::Duration::from_millis(1000), control.beat_now_and_wait()).await;

        assert!(
            waited.is_ok(),
            "a signalled completion must reach the waiter; a missed wake means the \
             caller sleeps until the next beat, minutes later"
        );
        signaller.await.expect("signaller task must finish");
    }

    /// `notify_waiters` leaves no permit behind, so a completion that happens with
    /// nobody listening cannot be mistaken for a later request's completion.
    ///
    /// This is why the signal is `notify_waiters` and not `notify_one`: a stored
    /// permit would let a subsequent `beat_now_and_wait` resolve on a *previous*
    /// beat, reporting success for a request that had not been sent.
    #[tokio::test]
    async fn a_completion_with_no_waiter_is_not_replayed() {
        let beat_now = Arc::new(Notify::new());
        let beat_done = Arc::new(Notify::new());
        let control = HeartbeatControl {
            beat_now: Arc::clone(&beat_now),
            beat_done: Arc::clone(&beat_done),
        };

        // A completion happens while nothing is waiting.
        beat_done.notify_waiters();

        // A later wait must still block until a NEW completion is signalled.
        let waiter = tokio::spawn(async move { control.beat_now_and_wait().await });
        let early = tokio::time::timeout(std::time::Duration::from_millis(50), waiter)
            .await
            .is_ok();
        assert!(
            !early,
            "a stale completion was replayed to a later waiter; the control would \
             report a check that never ran"
        );

        beat_done.notify_waiters();
    }
}
