//! Tauri commands for the Chrysalis product surface.
//!
//! Every command is thin: it gathers inputs, calls into [`crate::chrysalis`], and
//! returns a **typed** result. The typing is deliberate — the retired client
//! returned strings, so the UI could not tell "code already used on another
//! device" from "we could not reach the hub", and every distinct situation
//! collapsed into one unhelpful message. A student whose code is bound to their
//! old laptop needs the former, not "activation failed".
//!
//! The commands are also the seam where persistence and the core meet. Nothing
//! in `chrysalis/` writes config or starts the core; this module owns that wiring so
//! the pure logic stays testable without an app handle.

use super::CmdResult;
use crate::chrysalis::{activation, apply, contract, store};
use crate::config::Config;
use crate::core::CoreManager;
use crate::core::manager::CoreStartRefusal;
use crate::core::manager::traffic_probe;
use crate::utils::dirs;
use clash_verge_logging::{Type, logging};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::Emitter as _;

/// How long a connect may spend waiting for the Core to become ready.
///
/// Bounds the wait so a Core that starts and then wedges cannot leave the button
/// spinning forever — the retired client's failure, where the only recovery was
/// to kill the app. The value is generous because the honest cost is dominated by
/// the engine dialling the server over a school network, and a premature timeout
/// would report failure for a tunnel that was about to work.
const CONNECT_READY_BUDGET: Duration = Duration::from_secs(30);

/// How often the readiness loop re-checks while a connect is in flight.
const CONNECT_READY_INTERVAL: Duration = Duration::from_millis(250);

/// Set by [`chrysalis_cancel_connect`] to abandon an in-flight connect.
///
/// A plain flag rather than a channel: there is exactly one connect at a time
/// (the UI cannot double-fire it, and the loop below clears it), so the only
/// thing this needs to express is "stop", not "stop which one".
static CANCEL_CONNECT: AtomicBool = AtomicBool::new(false);

/// Reads and clears the cancellation request.
///
/// Clearing is part of reading, deliberately: the flag describes one in-flight
/// connect, and a value left behind would cancel the next one the student asked
/// for. Keeping it in one function means no caller can forget.
fn take_cancellation() -> bool {
    CANCEL_CONNECT.swap(false, Ordering::AcqRel)
}

/// The result of a connect the student abandoned while the config guard was held,
/// and the one place that flag is consumed on this path.
///
/// # Why this is a function and not three lines inline
///
/// A test could not reach the inline version, so the guard written for it
/// asserted on a *copy* of the logic and passed while the real branch leaked. That
/// is the "a check that cannot fail reads exactly like one that passed" trap, one
/// layer down: the copy was right and the code was wrong. Extracting it means the
/// test drives this function — the same one the command calls — so deleting the
/// `take_cancellation()` here turns the test red.
///
/// # Why consuming here is load-bearing
///
/// This branch returns **before** the readiness loop, and the loop is the only
/// other place that consumes the flag. The old code relied on text that said the
/// loop would do it; the loop was never reached, so the flag outlived the command
/// and the student's *next* connect cancelled itself on its first pass — reporting
/// "Cancelled" for a press they had not made on that attempt.
fn cancelled_outcome() -> ConnectionResult {
    let _ = take_cancellation();
    ConnectionResult {
        connected: false,
        message: "Cancelled".to_owned(),
    }
}

/// Whether the app has an activation to work with, and what it is.
///
/// The single call the UI polls. Deliberately small and cheap: the activation
/// gate renders on every launch, and a slow first paint is the first thing a
/// student notices.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChrysalisStatus {
    /// Whether this device has a code bound and accepted.
    pub activated: bool,

    /// Whether an operator has SUSPENDED this code, with the credential kept.
    ///
    /// # Why this is not implied by `activated`
    ///
    /// A suspension deliberately KEEPS the code, so `activated` stays `true` — and
    /// the gate branches on `activated`. Without this field a suspended device
    /// renders the normal connection screen and the student is told nothing; the
    /// only surface that would say otherwise is the subscription badge, which is a
    /// warning strip inside the app they should not be in at all.
    ///
    /// So this is the field that puts a kicked-out student on the kick-out screen,
    /// and — with `refusal_reason` — the field that lets it explain why and offer
    /// the one thing that helps: waiting, or contacting their middleman.
    ///
    /// # It is always accompanied by `activated`
    ///
    /// A suspension is a statement about a code, so it can only be true while one
    /// is held — `suspended && !activated` describes nothing. That pair was
    /// nevertheless serialised once, because removal of the code did not clear the
    /// flag, and the gate rendered a screen with no controls for a device that was
    /// signed out. `store::is_suspended` now refuses the pair on read and
    /// `store::clear_entitlement` clears the flag on write, so this field means
    /// what it says. Do not branch on `suspended` alone: test `!activated` first.
    pub suspended: bool,
    /// A code is stored but could not be a Chrysalis code, so it was not used.
    ///
    /// Reported so the Account screen can say *why* it is offering activation
    /// again. Without it, a damaged sign-in is indistinguishable from a fresh
    /// device, and a student who re-enters their code cannot tell whether the
    /// first attempt ever registered.
    pub stored_code_damaged: bool,
    /// The tier name as the hub sent it (`free`/`eco`, `budget`, or `strike`),
    /// when known.
    /// This is the WIRE name, not the label the student reads — the frontend
    /// maps it in `tier-badge.tsx`, which is the single place that mapping
    /// lives, so the two can never disagree.
    pub tier: Option<String>,
    /// The device fingerprint, **truncated** — enough for support to correlate,
    /// not enough to be a useful identifier if someone screenshots it.
    pub device_id: String,
    /// Which platform build this is, so a support report says so without asking.
    pub platform: Option<String>,
    /// The running app version.
    pub version: String,
    /// Whether the tunnel's core is actually running right now.
    ///
    /// This is the authoritative answer to "is the VPN up?", read from the same
    /// run state the core manager publishes — **not** inferred by the UI from the
    /// fact that a connect command once returned `Ok`.
    ///
    /// It exists because the UI could not answer that question and guessed
    /// instead. `chrysalis_status` carried only entitlement (`activated`), so after a
    /// successful connect the connection screen's periodic status re-read found
    /// `activated == true` and concluded "not connected" — the traffic panel the
    /// student had just earned flashed on for one frame and vanished, and every
    /// poll reset it again. A field the backend owns is the fix: the screen can
    /// now render what is true rather than what it last remembers deciding.
    ///
    /// `NotRunning` is the only "down" answer.
    pub connected: bool,

    /// Whether the core is up *and* ready to carry traffic.
    ///
    /// Deliberately separate from [`Self::connected`]. `connected` means the
    /// engine process exists; this means it has bound its ports and can route a
    /// packet. The gap between them is seconds long on a real connection, and
    /// reporting "connected" across it is what made the button lie: a student who
    /// pressed Connect and immediately re-checked their address was told they
    /// were not connected by a tunnel that was merely still dialling.
    ///
    /// The screen renders its state from THIS field. `connected` remains what it
    /// always was — an honest statement that a process is running — and the two
    /// disagreeing is meaningful rather than a bug.
    ///
    /// Since the egress fix, `ready` means the core is up **and a real request
    /// completed through the tunnel**. A core that is running on a machine with
    /// no usable uplink — or pointed at an unreachable server, or behind a
    /// captive portal — reports `ready: false` while `connected: true`. That is
    /// the honest answer, and the one the screen must not round up to
    /// "connected".
    pub ready: bool,

    /// Whether the core is up, regardless of whether traffic is flowing.
    ///
    /// This is the middle state between "nothing running" and "connected":
    /// `connected && coreUp && !ready` is precisely *the tunnel exists but the
    /// internet is not reachable through it*. It is what lets the screen say
    /// "connected, but no traffic" instead of either claiming success or
    /// claiming the app is off. `false` whenever the core is not serving.
    pub core_up: bool,

    /// Whether the maintenance tunnel is carrying this device's hub traffic.
    ///
    /// True when the session has decided to prefer the free-tier relay AND this
    /// build can form one (the key is compiled in). This is a statement about
    /// what the session has DECIDED and what the binary is CAPABLE of — **not**
    /// about whether an engine is running right now. The "warm engine" half was
    /// removed deliberately (see the note on the assignment below): on a cold
    /// launch the engine starts on demand, and a flag that waited for it hid the
    /// explanation during precisely the seconds a student needed it.
    ///
    /// The consequence, stated so no reader has to rediscover it: once set, this
    /// stays true for the rest of the session — including after the plan tunnel
    /// is proven and the relay is stopped. `phaseFromStatus` therefore checks it
    /// before the connected/ready split, and a connected device still reads as
    /// `bootstrapping`. The field is a route-and-capability fact, not a liveness
    /// fact — but the SCREEN renders it as status, and the cost of that is a known
    /// open defect, `LE-209` in `docs/operate/LOOSE-ENDS.md`: a device that
    /// switched to the relay shows "Not connected" for the rest of the session
    /// even when its plan tunnel is ready. Reported rather than papered over here
    /// because the fix belongs in the UI, not in this projection.
    pub bootstrapping: bool,

    /// The subscription state, already parsed — see [`SubscriptionStatus`].
    ///
    /// Pre-parsed rather than handed to the UI as a raw date string, because the
    /// "never invent a date" rule needs exactly one decision point. If the
    /// frontend received the raw string it would have to decide what an empty
    /// value means, and each screen could decide differently.
    pub subscription: SubscriptionStatus,

    /// Unix seconds of the last heartbeat the hub accepted, when there has been.
    ///
    /// Exposed so the Account screen can answer "how current is this?" — a
    /// student who has just renewed needs to know whether the app has actually
    /// confirmed it, and "expires in 30 days" reads identically whether it was
    /// confirmed a minute ago or a week ago. Without this the only honest answer
    /// to "did my renewal land?" is a guess.
    ///
    /// `None` means no beat has ever succeeded — which is a different statement
    /// from "confirmed zero seconds ago", and rendering one as the other would
    /// tell a fresh install its status was just verified.
    pub last_confirmed_at: Option<i64>,

    /// Whether the Core is observed to be moving bytes right now.
    ///
    /// The second route to `ready`, reported alongside it rather than folded into
    /// it, for the same reason `ready` is separate from `connected`: the two
    /// routes fail for different reasons and a support report has to say which
    /// one answered. `ready: true, traffic: false` is a tunnel proven by a delay
    /// test on an idle machine; `ready: true, traffic: true` is the student's own
    /// bytes moving. Both are connected, and only one of them can be wrong in the
    /// direction that produced the recurring report — so this field is what lets
    /// the next investigation tell them apart without a debug build.
    ///
    /// It is a *rate*, not the Core's lifetime total: see
    /// `core::manager::traffic_probe`.
    pub traffic_flowing: bool,

    /// The free tier's allowance state — what the usage bar, the warning and the
    /// throttle banner all read.
    ///
    /// A closed set rather than loose numbers, for the same reason
    /// [`SubscriptionStatus`] is: "no allowance applies" (a paying tier, or a hub
    /// that predates the field) and "zero bytes used of 5 GiB" must not be
    /// confusable. The first must never show a bar or throttle anything; the
    /// second must show a bar at 0%.
    ///
    /// The UI renders from this and never recomputes: the classification is the
    /// behaviour, and a second implementation in TypeScript is how the warning
    /// line and the throttle line drift apart.
    pub allowance: AllowanceStatus,

    /// How this tier's UDP-over-TCP endpoint is configured, or why there is not
    /// one.
    ///
    /// # Why this is reported rather than left to be inferred
    ///
    /// The free plan now advertises a UoT endpoint of its own (8447, its own
    /// sing-box listener, its own 1 Mbps class). When any of the three parts —
    /// the `udp_relay` flag, the `uot_port`, or the listener behind it — is
    /// missing or stale, the symptom a student reports is **not** "UDP is not
    /// tunnelled". It is "the free plan does not connect", or a crash, because the
    /// generated profile then carries a profile whose first rule points at an
    /// outbound that cannot carry anything. The proxy group's default member is
    /// the TCP proxy, so TCP keeps working while the very first rule in the
    /// document sends every datagram at a dead endpoint.
    ///
    /// Nothing in the client could say which of those was true: the tier payload
    /// is stored as one opaque blob, and the connect path reduces it to a single
    /// boolean. This field is the missing sentence, so the next report of "free
    /// does not work" starts from a fact instead of from a rebuild.
    pub udp: UdpStatus,

    /// Why a connect cannot bring the core up on this machine, when that is known.
    ///
    /// # The report this exists for
    ///
    /// "It tries to connect, then just fails and cancels with no error message."
    /// That sentence has no diagnosis in it, and the reason is structural: a
    /// connect whose core is *never started* has no error to report. On macOS a
    /// start can be deferred deliberately (`StartupDecision::Wait`) because the
    /// Service is absent and the install request could not be raised — a denied or
    /// auto-cancelled elevation prompt. Nothing upstream of that treats it as a
    /// failure, so the student waits out the 30 s readiness budget and is told the
    /// tunnel is "taking longer than usual", which is not what happened.
    ///
    /// This field is that missing sentence. It is computed from the same run-state
    /// snapshot the connect gate reads, so the screen and the gate cannot disagree
    /// about whether a connect is possible.
    ///
    /// `None` means no blocker is known — which is *not* the same as "connecting
    /// will work".
    pub connect_blocker: Option<ConnectBlocker>,

    /// Whether the hub this device talks to is new enough to enforce a suspension.
    ///
    /// # The report this exists for
    ///
    /// "I suspended a device on the console and nothing happened." The chain in
    /// this repository is correct — the console sets the flag, the heartbeat hook
    /// answers 403, the client tears the tunnel down — so when it does nothing the
    /// likely answer is that the hooks on the box predate the change. That is a
    /// deployment fact, and nothing in the product could state it: the operator was
    /// left comparing a file tree against a live server, and the student was told
    /// nothing at all because, as far as their client knew, they were not suspended.
    ///
    /// The hub already answers the question on every beat (`enforcement_version`,
    /// added for exactly this reason). This field is that answer, classified, so
    /// the Account screen can say "this server is behind" instead of leaving both
    /// parties guessing. It reports; it never gates — see
    /// [`crate::chrysalis::contract::ENFORCEMENT_VERSION`].
    pub hub_enforcement: HubEnforcement,
}

/// Whether the hub can enforce what the console shows.
///
/// A closed set for the same reason as [`ConnectBlocker`]: the UI decides where to
/// say it and how loudly, and a free-form string would make that a string
/// comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum HubEnforcement {
    /// No successful beat has reported a version yet. Unknown, not broken.
    ///
    /// Distinct from [`Self::Stale`] on purpose: a device that has never been
    /// online has not been told anything, and telling its owner the server is out
    /// of date would be a false claim about the world.
    Unreported,
    /// The hub enforces at least what this build needs.
    Current,
    /// The hub answered, and its enforcement logic predates this build's.
    ///
    /// The consequence in plain words: a suspension set in the console will not
    /// reach this device until the hub's hooks are redeployed. `hub` carries the
    /// number it reported so support has the fact, not the inference.
    Stale { hub: u32 },
}

/// Classifies the recorded hub enforcement version against what this build needs.
///
/// Split out so the rule is testable without an app handle, and so there is exactly
/// one comparison rather than one per caller.
#[must_use]
const fn classify_hub_enforcement(recorded: Option<u32>) -> HubEnforcement {
    match recorded {
        None => HubEnforcement::Unreported,
        Some(hub) if hub >= crate::chrysalis::contract::ENFORCEMENT_VERSION => HubEnforcement::Current,
        Some(hub) => HubEnforcement::Stale { hub },
    }
}

/// A known reason a connect cannot start the core, in the student's terms.
///
/// Deliberately a closed set rather than a string: the UI decides *where* to say
/// this (under the button, or in the support block) and a free-form message would
/// make that decision a string comparison. The copy for each lives in the locale
/// files, keyed by `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ConnectBlocker {
    /// The service is installed but not usable, with the reason the run state
    /// carries. `reason` is the backend's own words and is shown verbatim.
    Unavailable { reason: String },
    /// The Service is absent and its installation has been requested but not
    /// answered — the elevation prompt was dismissed, denied, or never appeared
    /// because the OS remembered an earlier answer for the old signature.
    ///
    /// This is the macOS case that produced "cancels with no error message": the
    /// app asked for elevation, the OS said no without telling the student, and
    /// every layer above treated the deferred start as a start in progress.
    InstallRequired,
    /// A privileged operation is in flight, so the answer is genuinely unknown
    /// right now. Not an error; the screen waits rather than accusing anything.
    OperationInFlight,
}

/// Whether this tier's UDP path is configured, and what it is configured to do.
///
/// Deliberately a closed set: the three failure modes are distinct, and collapsing
/// them (as a single `bool` does) is what made them indistinguishable in the field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum UdpStatus {
    /// The hub advertises no UDP for this tier. UDP travels raw inside the TCP
    /// proxy's `udp: true`, which is correct for a TCP-only tier and is what a
    /// paying tier looked like before UoT existed.
    None,
    /// Configured and handed to the core: `udp_relay` is on and the port is
    /// non-zero, so the profile carries `Chrysalis-UoT` and pins UDP to it.
    ///
    /// **Configured is not the same as working.** It says the document is
    /// coherent, not that the listener is up or that the credentials match. The
    /// only observation that settles that is traffic through it, which is what
    /// `traffic_flowing` and `ready` report.
    Configured { port: u16 },
    /// Advertised but unusable, with the reason. This is the state that used to
    /// be invisible and present as "the plan is broken".
    Unusable { reason: String },
}

/// What the Connection screen should show about the free tier's allowance.
///
/// Mirrors [`crate::chrysalis::usage::AllowanceState`], plus the presentation fields
/// the bar needs, so the frontend does no arithmetic at all.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AllowanceStatus {
    /// No allowance applies. A paying tier, or an older hub. Render nothing and
    /// never throttle.
    Unlimited,
    /// An allowance applies. Carries everything the UI needs.
    Metered {
        /// Bytes counted in the current window.
        used_bytes: u64,
        /// The window's allowance.
        allowance_bytes: u64,
        /// Percentage used, clamped to `0..=100`.
        percent: u8,
        /// Past the 80% line but not yet spent.
        warning: bool,
        /// The allowance is spent; the connection carries the throttle.
        throttled: bool,
    },
}

/// Builds the [`AllowanceStatus`] from a stored window and the hub's allowance.
///
/// Split out so it can be tested without an app handle. Note the hub sends the
/// allowance on every beat, so a change to it takes effect on the next one — the
/// client never caches the number itself, only its own usage.
#[must_use]
fn classify_allowance(
    usage: &crate::chrysalis::usage::Usage,
    allowance_bytes: Option<u64>,
    now_ms: u64,
) -> AllowanceStatus {
    use crate::chrysalis::usage::AllowanceState;
    match usage.classify(allowance_bytes, now_ms) {
        AllowanceState::Unlimited => AllowanceStatus::Unlimited,
        AllowanceState::Within {
            used_bytes,
            allowance_bytes,
        } => AllowanceStatus::Metered {
            used_bytes,
            allowance_bytes,
            percent: usage.percent_used(allowance_bytes, now_ms),
            warning: false,
            throttled: false,
        },
        AllowanceState::Warning {
            used_bytes,
            allowance_bytes,
        } => AllowanceStatus::Metered {
            used_bytes,
            allowance_bytes,
            percent: usage.percent_used(allowance_bytes, now_ms),
            warning: true,
            throttled: false,
        },
        AllowanceState::Throttled {
            used_bytes,
            allowance_bytes,
        } => AllowanceStatus::Metered {
            used_bytes,
            allowance_bytes,
            percent: usage.percent_used(allowance_bytes, now_ms),
            warning: false,
            throttled: true,
        },
    }
}

/// What the Account screen should say about the subscription.
///
/// A closed set of cases rather than an optional date, because "we do not know"
/// and "it has lapsed" are different answers with different copy, and collapsing
/// them into one nullable field is how a blank or wrong date reaches a paying
/// student.
///
/// `rename_all` on an enum renames the *variants*, not the fields inside them, so
/// the struct-variant fields need `rename_all_fields` to reach the frontend as
/// `daysRemaining`/`expiresAt`. Without it serde emits `days_remaining` and
/// `expires_at`, the TypeScript type reads `undefined` for both, and the UI
/// renders "{{count}} days" with an empty count — or nothing at all. A test
/// below pins the wire shape and fails if this attribute is dropped.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SubscriptionStatus {
    /// The hub has not told us. Render nothing about expiry.
    Unknown,
    /// The date has passed.
    Lapsed,
    /// Valid, with whole days remaining and the date for a tooltip.
    Active {
        /// Whole days remaining, rounded up. `0` is possible only mid-day.
        days_remaining: i64,
        /// Whether this is inside the renewal-warning window.
        urgent: bool,
        /// The hub's own string, so the UI can show the exact date on hover
        /// without re-deriving it.
        expires_at: String,
    },
    /// The hub confirmed this code has NO expiry.
    ///
    /// An operator cleared the date (or the code was never given one), which the
    /// console labels "Never". This is a different answer from [`Unknown`](Self::Unknown):
    /// "we have no answer" versus "the answer is: it does not expire". Rendering
    /// it as Unknown showed "your end date is not available yet — it will appear
    /// after this device next contacts Chrysalis", which is false forever once the
    /// hub has confirmed there is no date. That was the class of lie R5 removes.
    Never,
    /// The hub refused this device and the entitlement was withdrawn.
    ///
    /// Its own state, ahead of [`Unknown`](Self::Unknown), because after a
    /// refusal the client legitimately knows *nothing* about a subscription — the
    /// code is gone — and reporting that as `Unknown` would be technically true
    /// and completely useless. "We have nothing to show you" and "your access was
    /// ended, and here is why" call for different things on screen, and the
    /// second is the one a student can act on.
    ///
    /// Carries the hub's own sentence, so a suspension and an expiry are not
    /// flattened into one message when the student's next step differs.
    Refused {
        /// The hub's reason, verbatim. Never paraphrased: an operator's wording
        /// ("contact your middleman") is an instruction, not a description.
        reason: String,
    },
}

/// The `enforcement_version` at which the hub began sending `expires_at`.
///
/// See `heartbeat.pb.js` (`response.expires_at`) and `contract::ENFORCEMENT_VERSION`.
/// Below this, a missing date is "the hub cannot tell you", not "there is none".
const EXPIRY_FIELD_ENFORCEMENT_VERSION: u32 = 2;

/// Maps stored state to what the Account screen should say about the subscription.
///
/// Split out of the command so the rules can be tested without an app handle —
/// `chrysalis_status` reads global config, and a test that needed that would be
/// testing the config layer instead of these decisions.
///
/// The two rules that matter, and why each is a deliberate choice:
///
///  * **Unactivated implies Unknown, never Lapsed.** A fresh install has no
///    expiry recorded. Reporting that as "expired" would greet a new student
///    whose code is perfectly valid with a message telling them it had run out.
///  * **An unparseable or absent date implies Unknown.** Same reason, one step
///    further on: a hub that predates the field, or a code with no expiry set,
///    must show nothing rather than a guess.
#[must_use]
fn classify_subscription(
    activated: bool,
    raw_expiry: Option<&str>,
    refusal_reason: Option<&str>,
    hub_reports_expiry: bool,
) -> SubscriptionStatus {
    if !activated {
        // A device with no entitlement, that the hub has refused, is not a blank
        // slate: the refusal is the whole answer to "why can I not connect".
        // Checked BEFORE the unactivated fallback, because a refusal always
        // leaves the device unactivated — testing `activated` first would make
        // this state unreachable and the reason invisible.
        if let Some(reason) = refusal_reason.filter(|r| !r.trim().is_empty()) {
            return SubscriptionStatus::Refused {
                reason: reason.trim().to_owned(),
            };
        }
        return SubscriptionStatus::Unknown;
    }

    // ── "No date" is an answer only when the hub is able to give one ──
    //
    // `hub_reports_expiry` is true once the hub has told us it speaks the
    // `expires_at` field (enforcement_version >= 2). Below that, a missing date
    // means "this hub cannot tell you", and saying "never expires" would invent
    // a fact about someone's account. An UNPARSEABLE non-empty value is also
    // Unknown: a garbled date is not the same statement as "no date".
    let has_no_date = raw_expiry.is_none_or(|v| v.trim().is_empty());
    if activated && has_no_date && hub_reports_expiry {
        return SubscriptionStatus::Never;
    }

    match crate::chrysalis::expiry::parse(raw_expiry) {
        crate::chrysalis::expiry::Expiry::Unknown => SubscriptionStatus::Unknown,
        crate::chrysalis::expiry::Expiry::Lapsed => SubscriptionStatus::Lapsed,
        crate::chrysalis::expiry::Expiry::InDays { days, .. } => SubscriptionStatus::Active {
            days_remaining: days,
            urgent: days <= crate::chrysalis::expiry::EXPIRY_WARNING_DAYS,
            // The hub's own string, so the tooltip can show the exact date
            // without the client re-deriving and possibly shifting it.
            expires_at: raw_expiry.unwrap_or_default().to_owned(),
        },
    }
}

/// Reads the current product state.
///
/// Never fails: a status query that can error forces the UI to invent a state,
/// and the honest answer when we cannot read storage is "not activated".
#[tauri::command]
pub async fn chrysalis_status() -> ChrysalisStatus {
    let verge = Config::verge().await;
    let verge_data = verge.latest_arc();

    // The identifier reported for support is the hardware fingerprint — a
    // one-shot "what does this machine report" probe, shown truncated.
    //
    // It used to be the durable device identity's id, because support correlated
    // it against the code's binding column on the hub. There is no binding any
    // more, so there is nothing to correlate: this is now purely descriptive,
    // and the hardware fingerprint is the honest value for that. It changes when
    // the hardware changes, which is fine for a support screenshot.
    let fingerprint = crate::chrysalis::device::fingerprint();
    let activation = store::read(&verge_data);
    // A code that is stored but is not a code. Teaches apart "this device was
    // never activated" from "this device's sign-in is damaged", which are the
    // same screen without this flag — and the second one used to be silent.
    let stored_code_damaged = store::stored_code_is_damaged(&verge_data);

    let subscription = classify_subscription(
        activation.is_some(),
        verge_data.chrysalis_expires_at.as_deref(),
        verge_data.chrysalis_refusal_reason.as_deref(),
        // The hub began sending `expires_at` at enforcement_version 2. A hub
        // below that has not answered "is there an expiry?", so its silence is
        // not a "never".
        verge_data
            .chrysalis_hub_enforcement
            .is_some_and(|v| v >= EXPIRY_FIELD_ENFORCEMENT_VERSION),
    );

    // Observed, not assumed. The readiness latch answers "was a start
    // recorded", which stays true for a Core that has since died or that never
    // got a usable
    // network — the source of the client reporting "connected" with no wifi and
    // through a window of zero traffic. This asks the Core, and revokes the latch
    // if it does not answer, so "connected" means a packet can move.
    //
    // Bounded internally (`probe::PROBE_TIMEOUT`), so it cannot hang the status
    // command the UI polls at 750 ms while a connect settles.
    let readiness = CoreManager::global().observe_readiness().await;

    // ── The maintenance tunnel's lifecycle ──
    //
    // This is the only hook that observes BOTH transitions. The connect loop sees
    // readiness once and returns; `stop_core` sees a deliberate disconnect but not
    // a tunnel that died on its own. This command is polled continuously, so it is
    // where a transition can actually be noticed.
    //
    // A state machine, not a two-branch `if` (2026-11-19). The old shape was
    // `if ready { stop } else { warm }`, and it cycled on the school network for a
    // reason worth keeping: `Readiness::Ready` is a GOOD signal — it means a payload
    // moved, not merely that the Core is up — but it is recomputed per poll from the
    // current sample, so it returns to `Connecting` the moment a sample shows no
    // bytes. One unlucky sample stopped the only route to the hub; the next poll
    // restarted it.
    //
    // `supervise` requires `Ready` to be SUSTAINED for `TUNNEL_HOLD` before the
    // engine is stopped, and gives the stop its own state so that traffic resuming
    // mid-handover cancels it with the engine never touched. The states, the
    // constants and the reasoning are in `docs/reference/TUNNEL-SUPERVISOR.md`.
    //
    // TUN-down is still OPPORTUNISTIC, not prompt: the idle poll is 15 s
    // (`use-connection.ts:84`), and nothing auto-reconnects, so the engine is
    // re-warmed within one poll of a drop rather than at the instant it happens.
    crate::chrysalis::activation_tunnel::supervise(readiness.is_ready()).await;

    // Read for the report, after readiness has been decided: `observe_readiness`
    // is what starts and feeds the stream, so reading it here means the field
    // describes the same observation the verdict above was reached from.
    let traffic_flowing = traffic_probe::is_active();

    // The free tier's allowance. Read from the cached hub value and the stored
    // usage window, then classified by the one implementation of the rule
    // (`chrysalis::usage`). `now` comes from the system clock, which is the only
    // place it enters the calculation — `usage` itself is pure and fake-clock
    // tested, so the rollover boundary is pinned without touching a real clock.
    let usage = store::usage().await;
    let allowance = classify_allowance(
        &usage,
        verge_data
            .chrysalis_allowance_mb
            .filter(|mb| *mb > 0)
            .map(|mb| crate::chrysalis::usage::sane_allowance_mb(mb) * crate::chrysalis::usage::MIB),
        now_ms(),
    );

    // The UDP path, classified from the same stored payload the connect path
    // reads. Reported so that "the free plan does not connect" can be answered
    // from a status dump instead of from a rebuild.
    let udp = classify_udp(
        store::tier_config(activation.as_ref().map_or("", |a| a.tier.as_str()))
            .await
            .as_ref(),
        verge_data.chrysalis_udp_relay.unwrap_or(false),
    );

    ChrysalisStatus {
        activated: activation.is_some(),
        // Read from the persisted flag, not derived from `activation`: a
        // suspension keeps the code, so `activated` is true in exactly the case
        // this field exists for.
        //
        // `is_suspended` still checks the code itself, so a config written by a
        // build that did not clear the flag on sign-out reports `false` here
        // rather than selecting a screen the student cannot leave.
        suspended: store::is_suspended(&verge_data),
        hub_enforcement: classify_hub_enforcement(verge_data.chrysalis_hub_enforcement),
        stored_code_damaged,
        tier: activation.as_ref().map(|a| a.tier.clone()),
        device_id: store::redact(&fingerprint),
        platform: contract::current_platform().map(str::to_owned),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        connected: core_is_running(&crate::core::runstate::RUN_STATE.state()),
        ready: readiness.is_ready(),
        core_up: readiness.is_core_up(),
        // The session PREFERS the route: a direct hub call produced no HTTP
        // response, and the free-tier key is compiled in.
        //
        // This used to also require `maintenance_proxy().is_some()` — a warm
        // engine — on the reasoning that reading only the preference "would claim
        // a route exists when the plan tunnel is up and the relay has been
        // stopped". That is still true of a stopped relay, but it made the screen
        // lie in the window this feature exists for: on a cold launch the engine is
        // starting on demand (2026-11-19, `maintenance_proxy_or_start`), and for
        // those seconds the student saw NO explanation while the app was in fact
        // using the backup route. A caption that appears only after the slow part
        // is a caption that appears when it is no longer needed.
        //
        // `maintenance_tunnel_available()` keeps the half that matters: a build
        // without the key must never claim a route it cannot form.
        bootstrapping: crate::chrysalis::activation_tunnel::prefer_maintenance()
            && crate::chrysalis::activation_tunnel::maintenance_tunnel_available(),
        subscription,
        last_confirmed_at: verge_data.last_heartbeat_ok,
        traffic_flowing,
        allowance,
        udp,
        connect_blocker: classify_connect_blocker(&crate::core::runstate::RUN_STATE.state()),
    }
}

/// Why a connect cannot start the core right now, in the student's terms.
///
/// Read from the **same** `RunState` snapshot the connect gate consumes, so a
/// blocker reported here is a blocker the connect will actually hit. Deriving it
/// from anything else would be a second implementation of `tun_capable()`, and a
/// second implementation is the thing that eventually disagrees with the gate.
///
/// Order matters, and mirrors the gate's: an operation in flight is checked first
/// because the rest of the snapshot may be stale underneath it, and a stale
/// "not installed" during an install would tell a student their fix had failed
/// while it was still running.
fn classify_connect_blocker(run: &crate::core::runstate::RunState) -> Option<ConnectBlocker> {
    use crate::core::runstate::ServiceHealth;

    if run.op_in_flight {
        return Some(ConnectBlocker::OperationInFlight);
    }

    match &run.health {
        ServiceHealth::Ready => None,
        ServiceHealth::NotInstalled => Some(ConnectBlocker::InstallRequired),
        ServiceHealth::Unavailable(reason) => Some(ConnectBlocker::Unavailable { reason: reason.clone() }),
        // `VersionMismatch` is actionable and the migration dialog owns it, so it
        // is reported as unavailable rather than as a missing service.
        ServiceHealth::VersionMismatch => Some(ConnectBlocker::Unavailable {
            reason: "the installed Chrysalis service is a different version from this app".to_owned(),
        }),
        // `Unknown` is "no read has settled". Reporting a blocker from an
        // unsettled read is the `unknown`-means-two-things defect this codebase
        // has already paid for: it would accuse the machine before anything had
        // been checked.
        ServiceHealth::Unknown => None,
    }
}

/// The current wall-clock time as Unix milliseconds, saturating at the epoch for
/// a clock set before 1970.
///
/// One helper rather than a `SystemTime::now()` inline, so the elapsed-time cast
/// (which can panic or truncate on an absurd clock) is handled in exactly one
/// place. A clock before the epoch yields `0`, which [`crate::chrysalis::usage`]
/// reads as "start a window now" — the safe answer, since it grants a fresh
/// allowance rather than expiring a student's on a broken clock.
#[must_use]
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}
/// Whether the tunnel's core is running, from the run state's running mode.
///
/// Split out for the same reason as [`connect_allowed`]: the mapping is the
/// behaviour, and a test can pin it without an app handle. `NotRunning` is the
/// single "down" answer; anything else means the core is up.
#[must_use]
const fn core_is_running(state: &crate::core::runstate::RunState) -> bool {
    !matches!(state.mode, crate::core::manager::RunningMode::NotRunning)
}

/// Validates an activation code **offline**.
///
/// Called as the student types, so a typo is caught without a request. This is
/// also what protects them from the hub's rate limit: `/api/activate` allows 5
/// attempts per 10 minutes per address, and a student who mistypes four times
/// would otherwise lock themselves out of the one screen that could explain the
/// mistake.
#[tauri::command]
pub async fn chrysalis_validate_code(code: String) -> ValidateCodeResult {
    match activation::validate_code(&code) {
        Ok(canonical) => ValidateCodeResult {
            valid: true,
            canonical: Some(canonical),
            message: None,
        },
        Err(error) => ValidateCodeResult {
            valid: false,
            canonical: None,
            message: Some(error.to_string()),
        },
    }
}

/// The result of the offline code check.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidateCodeResult {
    pub valid: bool,
    /// The canonical hyphenated form, so the UI can show what will be sent.
    pub canonical: Option<String>,
    pub message: Option<String>,
}

/// Asks the hub whether a code is usable, without binding anything.
///
/// Lets the student learn their code is real *before* committing to an
/// activation that binds their device. A transport failure is returned as an
/// error rather than as "your code is bad", because those are different
/// situations and only one of them is the student's fault.
#[tauri::command]
pub async fn chrysalis_check_code(code: String) -> CmdResult<activation::CodeCheck> {
    // The lookup is advisory. It carries a fingerprint only as a rate-limit and
    // logging key — the hub no longer compares it against anything, because a
    // code is not tied to a device.
    let fingerprint = crate::chrysalis::device::fingerprint();
    activation::lookup_code(&code, &fingerprint)
        .await
        .map_err(|error| super::coded_error("CHRYSALIS_LOOKUP_FAILED", format!("{error:#}")))
}

// `chrysalis_recognise`, `resolve_identity`, `RecognitionResult` — REMOVED.
//
// These asked the hub whether it remembered this device so the code prompt
// could be skipped. Device recognition is gone from both sides: the hub no
// longer stores a device identity, and the client no longer presents one. A
// reinstall keeps its access because the activation code itself is persisted to
// a machine-scoped store — see `crate::chrysalis::credential`.
/// Activates this device, persists the result, and configures the tunnel.
///
/// The order matters and is the whole point of this function:
///
///   1. validate locally (free, and catches typos)
///   2. ask the hub
///   3. **persist only on success** — a half-written activation is worse than
///      none, because the UI would show "activated" on a device the hub has
///      never heard of
///   4. write the tier config and apply it
///
/// A failure at any step leaves the previous state untouched.
#[tauri::command]
pub async fn chrysalis_activate(code: String) -> CmdResult<ActivationResult> {
    // The hardware fingerprint is sent only as a rate-limit and support key. The
    // hub no longer binds a code to it — a code is single-use and not tied to a
    // device — so the value does not need to be stable, and a hardware hash is
    // exactly the wrong thing to require stability from.
    //
    // This used to resolve the durable device identity here and send both an
    // `identity_wire` (verifier + id + store) and a binding fingerprint. All of
    // that is gone with device recognition; the code itself is the whole
    // credential, and `crate::chrysalis::credential` is what keeps it across
    // restarts and reinstalls.
    let fingerprint = crate::chrysalis::device::fingerprint();

    let outcome = activation::activate(&code, &fingerprint)
        .await
        .map_err(|error| super::coded_error("CHRYSALIS_ACTIVATE_FAILED", format!("{error:#}")))?;

    match outcome {
        activation::ActivationOutcome::Activated {
            code,
            tier,
            config,
            udp_relay,
            expires_at,
            fingerprint: _,
        } => {
            // Persist BEFORE reporting success. A UI that shows "activated" on a
            // device the hub has never heard of is worse than a failure: the
            // student stops trying to fix it.
            store::store(&store::Activation {
                code: code.clone(),
                tier: tier.clone(),
                fingerprint: fingerprint.clone(),
            })
            .await
            .map_err(|error| super::coded_error("CHRYSALIS_STORE_FAILED", format!("{error:#}")))?;

            // A previous refusal is now history: this device is entitled again.
            // Left in place it would keep telling a renewed student why their old
            // code was refused, which is a correct sentence about the wrong
            // situation. Best-effort — a failure here must not fail an
            // activation that has already succeeded.
            if let Err(error) = store::clear_refusal().await {
                logging!(
                    warn,
                    Type::Cmd,
                    "[chrysalis] could not clear a previous refusal: {error:#}"
                );
            }

            // This computer is signed in again, so the mirror may hold a code
            // once more. The marker outlives the sign-out on purpose (it is what
            // stops an in-flight beat from re-adopting the old code); clearing it
            // here is the one event that means "signed in", and it must happen
            // BEFORE the code is stored below or the store would refuse to mirror
            // it and a reinstall would lose a freshly activated code.
            crate::chrysalis::credential::clear_signed_out();

            // Record the expiry the hub just gave us, so the date is correct the
            // moment activation completes.
            //
            // Without this the only writer was the heartbeat, so a freshly
            // activated device showed no expiry until the first beat landed — the
            // "days to expiry never appears" report. Only written when the hub
            // actually sent a date: the activation response cannot distinguish an
            // omitted key from `null`, so writing `None` here would wipe a value
            // we legitimately hold. (The heartbeat CAN distinguish them — see its
            // `expires_at: Option<Option<String>>` — and clears the date only on
            // an explicit `null`.) The heartbeat still refreshes it, so a renewal
            // keeps working without a restart.
            if expires_at.is_some()
                && let Err(error) = store::record_expiry(expires_at).await
            {
                logging!(
                    warn,
                    Type::Cmd,
                    "[chrysalis] could not store the subscription expiry: {error:#}"
                );
            }

            // The tier's connection details, so Connect has something to dial.
            // Stored separately from the entitlement because a hub response can
            // refresh one without the other — but persisted here, in the same
            // operation, because a code with no config is a device that believes
            // it is activated and cannot connect.
            let config_applied = match &config {
                Some(tier_config) => {
                    store::store_tier_config(tier_config, udp_relay)
                        .await
                        .map_err(|error| super::coded_error("CHRYSALIS_STORE_FAILED", format!("{error:#}")))?;

                    // Apply it now so the tunnel is ready to start. A failure
                    // here is reported in the result rather than failing the
                    // whole activation: the student IS activated, and telling
                    // them otherwise would send them to re-enter a code that
                    // already worked.
                    match apply::apply_tier(tier_config, udp_relay).await {
                        Ok(apply::ApplyOutcome::Applied) => true,
                        Ok(apply::ApplyOutcome::StagedOnly) => true,
                        // No verdict: the manager's guard was held by somebody else
                        // at the moment of activation. Treating this as a failure
                        // would put "the tunnel configuration was refused" in front
                        // of a student who has just successfully activated — the
                        // activation DID succeed, and the config is stored either
                        // way, so the next connect applies it.
                        Ok(apply::ApplyOutcome::Deferred { reason }) => {
                            logging!(
                                info,
                                Type::Cmd,
                                "[chrysalis] tier config stored; apply deferred ({reason}) — connect will apply it"
                            );
                            true
                        }
                        Ok(apply::ApplyOutcome::Rejected { reason }) => {
                            logging!(warn, Type::Cmd, "[chrysalis] tier config rejected: {reason}");
                            false
                        }
                        Err(error) => {
                            logging!(warn, Type::Cmd, "[chrysalis] could not apply tier: {error:#}");
                            false
                        }
                    }
                }
                // The hub returned a success without a server config. That is a
                // hub-side fault (it would leave a "connected" device that cannot
                // reach anything), and it is worth saying so rather than
                // pretending activation fully succeeded.
                None => false,
            };

            // Start beating now rather than waiting for the next launch. A
            // freshly activated device is the one most likely to be used
            // immediately, and without this its entitlement would only start
            // refreshing on the next restart.
            crate::chrysalis::runtime::start(store::Activation {
                code: code.clone(),
                tier: tier.clone(),
                fingerprint: fingerprint.clone(),
            });

            Ok(ActivationResult {
                code,
                tier,
                udp_relay,
                config_applied,
                message: if config_applied {
                    "Activated".to_owned()
                } else {
                    "Activated, but the connection details could not be set up. \
                     Contact support before trying to connect."
                        .to_owned()
                },
            })
        }
        // Every other outcome is a definitive answer about the code, not an
        // error in our code. Returning them as failures would make the UI show
        // "something went wrong" when the truth is "your code is expired".
        other => Err(super::coded_error(
            "CHRYSALIS_ACTIVATION_REFUSED",
            describe_outcome(&other),
        )),
    }
}

/// What a successful activation produced.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivationResult {
    pub code: String,
    pub tier: String,
    pub udp_relay: bool,
    /// Whether the tunnel configuration was written and applied. False while the
    /// store and apply path are still being wired, so the UI can say so rather
    /// than implying the VPN is ready.
    pub config_applied: bool,
    pub message: String,
}

/// Classifies this tier's UDP-over-TCP configuration from the stored payload.
///
/// Split out from [`chrysalis_status`] so every branch is testable without an app
/// handle, an engine or a network — which matters because the interesting cases
/// are the ones a healthy machine never produces.
///
/// # The three states, and why they must not collapse
///
/// The reason this is not a `bool` is that a single boolean is precisely what
/// made the free-plan report unusable: `udp_relay = true` with `uot_port = 0`,
/// `udp_relay = false` with a port, and a coherent pair whose listener is dead all
/// rendered as "not connected", and none of them is the same fault.
///
/// * `udp_relay` off and no port — a TCP-only tier. UDP rides inside the proxy
///   (`udp: true`), which is correct and needs nothing.
/// * `udp_relay` on and a port — the profile carries `Chrysalis-UoT` and pins UDP to
///   it. Coherent. Whether it *works* is an observation (`ready`,
///   `traffic_flowing`), never this.
/// * Anything else — a half-configured tier, which is a hub-side data fault. The
///   half-configurations are named individually because the operator fix differs:
///   one is "you did not turn UoT on", the other is "you turned it on and
///   advertised no endpoint".
fn classify_udp(config: Option<&contract::TierConfig>, udp_relay: bool) -> UdpStatus {
    let Some(config) = config else {
        return UdpStatus::Unusable {
            reason: "no connection details are stored for this tier — the tunnel cannot \
                     be configured until activation completes"
                .to_owned(),
        };
    };

    // Matched on the three facts separately so the match is total without a guard:
    // a guard would leave `(true, 1..=MAX)` formally uncovered, and the compiler
    // is right — the pattern set should say what happens for every pair.
    let port = config.uot_port;
    match (udp_relay, port == 0) {
        (false, true) => UdpStatus::None,
        (true, false) => UdpStatus::Configured { port },
        (true, true) => UdpStatus::Unusable {
            reason: "the hub enabled UDP-over-TCP for this tier but advertised no \
                     endpoint (uot_port is 0), so UDP has nowhere to go"
                .to_owned(),
        },
        (false, false) => UdpStatus::Unusable {
            reason: format!(
                "the hub advertised UDP-over-TCP on port {port} but did not enable it for \
                 this tier (udp_relay is false), so the endpoint is never used"
            ),
        },
    }
}

/// Turns a refusal into something worth showing a student.
///
/// Each arm is a distinct, actionable situation. "Activation failed" is what the
/// retired client said for all of them, and it is why support conversations
/// started from nothing.
fn describe_outcome(outcome: &activation::ActivationOutcome) -> String {
    use activation::ActivationOutcome as O;
    match outcome {
        O::Activated { .. } => "Activated".to_owned(),
        O::BoundToAnotherDevice => "This code is already activated on a different device. \
             Contact the person who sold it to you — they can move it to this one."
            .to_owned(),
        O::Suspended => "This code has been suspended. Contact the person who sold it to you.".to_owned(),
        O::Expired => "This code has expired. You will need a new one.".to_owned(),
        O::NotFound => "That code was not recognised. Check it against the card — it is easy \
             to mix up 0 and O, or 1 and I, which is why Chrysalis codes leave them out."
            .to_owned(),
        // Written for a student, and it names the ACTION rather than the rule:
        // "one code per device" is a policy, but "ask whoever sold it to you and
        // they can move it" is something they can do. Distinct from
        // BoundToAnotherDevice, which points at the code rather than the machine.
        O::DeviceAlreadyActivated => "This device is already activated with a different code. \
             One code works on one device — contact the person who sold you this code and \
             they can move it onto this device for you."
            .to_owned(),
        O::RateLimited { .. } => "Too many attempts. Wait ten minutes and try again — the limit protects \
             everyone's codes from being guessed."
            .to_owned(),
        O::ServerError { message, .. } => {
            if message.is_empty() {
                "The Chrysalis hub could not complete the activation. Try again in a moment.".to_owned()
            } else {
                message.clone()
            }
        }
    }
}

/// Connects the tunnel.
///
/// The four steps, in order, with the reason for each:
///
///   1. **Require an entitlement.** Connecting without one produces a tunnel the
///      hub will refuse at the next heartbeat, and a student staring at
///      "connected" while nothing works.
///   2. **Check TUN is actually possible before demanding it.** See below.
///   3. **Write and apply the tier config.** Idempotent: re-applying refreshes a
///      rotated password or a moved server.
///   4. **Turn TUN on, then start the core and confirm it is running.** A success
///      return from `start_core` is not proof; the run state is what the UI will
///      show, so that is what gets checked.
///
/// ## Why TUN capability is checked before anything is written
///
/// TUN is still always-on, by product decision — the retired client was TUN-only,
/// and a system-proxy mode would silently pass traffic the school network can
/// see. Nothing here makes Chrysalis connect without it.
///
/// What changed is *when* we find out it is impossible. TUN needs privileges:
/// mihomo running as an ordinary user fails with `configure tun interface:
/// operation not permitted`. Verge models this as `tun_capable()` — elevated, or
/// a usable service. Forcing `enable_tun_mode = true` on a machine where neither
/// holds is what produced the dead end students hit: the preference was written,
/// `prepare_startup` then computed `service_required = true`, the service was
/// `NotInstalled`, so it returned `StartupDecision::Wait` and the core never
/// started at all. The UI showed "Core temporarily unavailable" — a message about
/// the core, for a problem that was never the core's.
///
/// The failure was made worse by ordering. `reconcile_startup_tun_availability`
/// runs at startup and deliberately turns TUN off so the core *can* start on the
/// a mode the core could not actually start in. Connect then set it straight back
/// on, re-arming the exact condition startup had just cleared, so the app started
/// cleanly and then walked into the wall on the first press of Connect.
///
/// So: refuse early, name the real obstacle, and leave the stored preference
/// alone when we refuse. A student who is told "TUN needs administrator rights"
/// can act on that; a student shown a spinning overlay cannot.
/// The refusal returned when TUN cannot start on this device.
///
/// Kept as a named constant so a test can assert its wording without running the
/// command, and so the one place a student is told about privileges is greppable.
/// It names **both** routes (install the service, or run elevated) because on
/// Linux either one is sufficient, and it says "administrator rights" rather than
/// "TUN" — the student does not know what TUN is, and naming our mechanism would
/// describe the implementation instead of the obstacle.
///
/// It used to say "Install the service from Settings", then "start Chrysalis as an
/// administrator". Both named a route that only exists on some platforms: the
/// Settings control is not rendered on macOS, and there is no "run as
/// administrator" there at all. An absent Service is requested by startup on
/// every platform, so the install prompt appears on its own and the student's
/// job is to APPROVE it — that is the one route that exists everywhere, so it is
/// the only one the sentence names.
const TUN_UNAVAILABLE_MESSAGE: &str = "Chrysalis needs permission to create the VPN tunnel, \
     and its helper service is not available on this device. Approve the permission prompt when \
     Chrysalis asks to install it, then try again.";

/// Whether a connect attempt may proceed on the given run state.
///
/// Split out from the command so the gate is testable without an app handle:
/// `tun_capable` is `is_admin || service_usable`, and the point of the gate is
/// that a machine with neither must be refused *before* anything is written.
#[must_use]
const fn connect_allowed(state: &crate::core::runstate::RunState) -> bool {
    state.tun_capable()
}

/// What the connection screen says when the subscription has lapsed.
///
/// Names the next action (contact the seller) and does not blame the student.
/// A date is appended by the caller when one is known — this is the part that is
/// always true.
const SUBSCRIPTION_LAPSED_MESSAGE: &str = "This Chrysalis code has expired, so the VPN will not connect. Contact the person \
     who sold you the code to renew it, then activate again.";

/// What the connection screen says when the free tier's allowance is spent.
///
/// Says three things and nothing more: what happened (the month's data is used),
/// what that means (no new connection until it resets), and the action (renew or
/// contact the seller). It deliberately does **not** claim a slower speed — the
/// free plan's 1 Mbps cap is the hub's and applies either way, and promising a
/// slowdown the app does not perform was the defect `STILL-OPEN.md` records.
const ALLOWANCE_SPENT_MESSAGE: &str = "You have used this month's free data allowance, so the VPN will not \
     connect again until it resets. Contact the person who sold you the code to move to a plan without an allowance.";

/// Whether a stored expiry permits a new connection.
///
/// Split out so the rule is testable without an app handle, like
/// [`connect_allowed`]. The rule is deliberately narrow: **only a known past
/// date refuses.** `Unknown` allows, because a hub that has not reported a date
/// (or a code with none recorded) must never be read as expired — refusing on a
/// guess would cut off a valid subscription, which is worse than the odd lapsed
/// device slipping through.
///
/// This is the *new-connect* gate and it honours no grace period: a lapsed code
/// cannot start a tunnel. The grace period governs a tunnel that is already up
/// (see [`crate::chrysalis::runtime`]), because dropping a student mid-session is a
/// different decision from letting them start one.
#[must_use]
fn subscription_allows_connect(raw_expiry: Option<&str>) -> bool {
    !crate::chrysalis::expiry::parse(raw_expiry).is_lapsed()
}

#[tauri::command]
pub async fn chrysalis_connect() -> CmdResult<ConnectionResult> {
    let verge = Config::verge().await;
    let stored = store::read(&verge.latest_arc());

    // A code that is stored but unusable is its OWN refusal, and it is reported
    // before anything else runs.
    //
    // This device used to take that code, fail the hub's check, and surface the
    // result as a connect that silently did nothing — with no sign-out reachable,
    // because sign-out also needs a code the local validator accepts. Reporting
    // it as `CHRYSALIS_NOT_ACTIVATED` would be worse in a different way: the student
    // is told they never activated, which is false and sends them looking for a
    // code they do not remember buying. The sentence names what happened and the
    // one action that repairs it.
    if store::stored_code_is_damaged(&verge.latest_arc()) {
        logging!(
            warn,
            Type::Cmd,
            "[chrysalis] refusing to connect: the stored activation code is not a valid Chrysalis code"
        );
        return Err(super::coded_error(
            "CHRYSALIS_STORED_CODE_DAMAGED",
            "The sign-in saved on this computer is damaged, so it cannot be used. Sign in again \
             with your Chrysalis code — your existing plan is not affected and you will not be charged \
             twice.",
        ));
    }

    let activation =
        stored.ok_or_else(|| super::coded_error("CHRYSALIS_NOT_ACTIVATED", "This device is not activated yet."))?;

    // The free tier's allowance, checked LAST of the refusals because it is the
    // only one that is a product boundary rather than a fault — and the only one
    // that must never fire for a paying student.
    //
    // Placed AFTER the activation check on purpose: an unactivated device has no
    // stored window, so `classify` would read `used_bytes: 0` against an allowance
    // that is only present if a code once existed — and a student who had never
    // activated would be told their free data was spent. The refusals are ordered
    // most-specific-first for that reason.
    //
    // This is where the throttle actually acts. A spent allowance refuses a NEW
    // tunnel; it never tears down a live one, because dropping a connection the
    // student is in the middle of using is a different (and much worse) decision
    // than declining to start one, and the live tunnel is how they reach the hub
    // to see their own state.
    //
    // `allows_new_connection` is `Allow` when no allowance applies, which is what
    // keeps this structurally incapable of gating a paying tier: a paying student
    // is not sent `free_allowance_mb`, so `classify` returns `Unlimited`, and
    // `Unlimited` never refuses. See `usage::ThrottleDecision` for why this is a
    // refusal rather than the speed cap the design originally described.
    {
        let usage = store::usage().await;
        let allowance_bytes = verge
            .latest_arc()
            .chrysalis_allowance_mb
            .filter(|mb| *mb > 0)
            .map(|mb| crate::chrysalis::usage::sane_allowance_mb(mb) * crate::chrysalis::usage::MIB);
        if !crate::chrysalis::usage::allows_new_connection(&usage, allowance_bytes, now_ms()) {
            logging!(
                warn,
                Type::Cmd,
                "[chrysalis] refusing to connect: the free tier's allowance is spent for this window"
            );
            return Err(super::coded_error("CHRYSALIS_ALLOWANCE_SPENT", ALLOWANCE_SPENT_MESSAGE));
        }
    }

    // Refuse a lapsed subscription BEFORE anything else, and before writing
    // anything.
    //
    // Checked here rather than left to the hub because this is the one gate the
    // client can apply with no network, and a lapsed code that is still sitting
    // in local storage would otherwise start a tunnel that works until the next
    // heartbeat happens to be refused. The hub also refuses (410), so this is
    // belt-and-braces — but a student who is offline should still be told
    // clearly, immediately, and in words, rather than watching a tunnel come up
    // and then die.
    //
    // The stored date is the one the hub last sent (refreshed every heartbeat),
    // so it is the hub's own value and not a local guess. A code whose expiry
    // the hub never reported parses to `Unknown` and is allowed through.
    {
        let expiry_raw = verge.latest_arc().chrysalis_expires_at.clone();
        if !subscription_allows_connect(expiry_raw.as_deref()) {
            logging!(
                warn,
                Type::Cmd,
                "[chrysalis] refusing to connect: the stored subscription expiry has lapsed"
            );
            return Err(super::coded_error(
                "CHRYSALIS_SUBSCRIPTION_LAPSED",
                SUBSCRIPTION_LAPSED_MESSAGE,
            ));
        }
    }

    // Ask the run state whether TUN can work here, before writing anything.
    //
    // This is the same predicate the manager uses, not a second opinion: if it
    // says TUN is impossible, `start_core` would have refused for the same
    // reason, and we prefer to explain that now rather than after a failed
    // start. Nothing is persisted on this path — a refusal must not leave
    // `enable_tun_mode` flipped on for the next launch to trip over.
    if !connect_allowed(&crate::core::runstate::RUN_STATE.state()) {
        // Log the EVIDENCE, not just the verdict.
        //
        // The refusal is the one place a student is told about privileges, and it
        // is indistinguishable across three quite different causes: the app is
        // genuinely not elevated, the service is not usable, or the elevation
        // *probe* is wrong. A previous bug was the third case, and because the
        // refusal carried only a sentence there was nothing in the log to
        // separate them — the investigation had to start from "run it as admin
        // and see", which cannot distinguish a wrong probe from a real absence of
        // privilege.
        //
        // `is_process_elevated()` is read fresh at the moment of refusal so the
        // logged value is the one the decision actually used.
        let admin = crate::utils::help::is_process_elevated();
        let health = &crate::core::runstate::RUN_STATE.state().health;
        logging!(
            warn,
            Type::Cmd,
            "[chrysalis] refusing to connect: tun not available (elevated={admin}, service={health:?}). \
             If the app was started with administrator rights, this line is evidence the probe is wrong, not the privilege."
        );
        return Err(super::coded_error(
            "CHRYSALIS_TUN_NOT_AVAILABLE",
            TUN_UNAVAILABLE_MESSAGE,
        ));
    }

    // Turn TUN on BEFORE applying, so the generated config is built for TUN
    // rather than being rebuilt immediately afterwards. We only reach this once
    // the capability check above has established that TUN can actually start.
    {
        let verge = Config::verge().await;
        verge.edit_draft(|draft| {
            draft.enable_tun_mode = Some(true);
        });
        verge
            .data_arc()
            .save_file()
            .await
            .map_err(|error| super::coded_error("CHRYSALIS_STORE_FAILED", format!("{error:#}")))?;
    }

    // Step 2 requires the tier config, which activation stored. Until the tier
    // payload is persisted alongside the entitlement, this reports honestly that
    // it cannot proceed rather than connecting with no proxy configured.
    let config = match store::tier_config(&activation.tier).await {
        Some(config) => config,
        None => {
            return Err(super::coded_error(
                "CHRYSALIS_NO_TIER_CONFIG",
                format!(
                    "No connection details are stored for the {} tier yet. Re-open the app so activation can complete.",
                    activation.tier
                ),
            ));
        }
    };

    // The UDP-over-TCP decision is the hub's, stored at activation. Reading it
    // back rather than passing a literal is what makes the Strike tier's UDP
    // path real: with `false` hardcoded here, every tier's game and voice
    // traffic was sent as raw UDP onto a school network that drops it, and the
    // symptom was "games are broken on the tier I bought for games".
    let udp_relay = store::udp_relay().await;

    // ── Apply ONCE, then wait on readiness ──────────────────────────────────────
    //
    // This used to be one loop that re-entered `start_core()` — and therefore the
    // whole config-apply path — every `CONNECT_READY_INTERVAL`. Two things went
    // wrong with that, and the second is a bug a student sees:
    //
    //   1. It re-applied a config that had already been applied, once per 250 ms,
    //      for the whole of a slow start. On macOS that means repeated service
    //      staging; on any host it means hundreds of redundant kernel validations.
    //   2. Every iteration after the first met the manager's global
    //      `try_start_config_update` guard and came back `Busy`, which reached the
    //      student as "The tunnel configuration was refused: Configuration
    //      validation is already running". A connect that is merely still running
    //      was reported as a refusal — and once that error resolved the command,
    //      the readiness wait it was in the middle of was abandoned entirely.
    //
    // So the two responsibilities are separated: apply (bounded, retried a few
    // times while the guard is held by somebody else) and wait (readiness only,
    // no config writes). `apply_tier` now distinguishes "deferred" from
    // "rejected", which is what makes the retry below possible.
    match apply_tier_waiting_for_the_guard(&config, udp_relay, tokio::time::Instant::now()).await? {
        ApplyWait::Done => {}
        ApplyWait::Cancelled => return Ok(cancelled_outcome()),
    }

    // Wait for the tunnel to actually be ready, rather than returning the moment
    // the process was spawned.
    //
    // `start_core` resolves once the engine has been launched; the engine then
    // needs seconds more to bind, dial the server and install routes. Reporting
    // "connected" at the first moment produced a button that said Connected while
    // traffic still left by the school's connection — and a student who checked
    // immediately got "not connected" from a tunnel that was merely not finished.
    //
    // The wait is on the OBSERVED readiness, not the latch. A latched start
    // returns the instant the launch call does, which is what let this command
    // resolve `connected: true` for a Core that had not bound anything — the
    // "connected with no wifi" report. `observe_readiness` asks the Core's
    // control API and only answers Ready when it replies, so the loop below waits
    // for evidence rather than for an intention.
    //
    // Since 2026-10-02 that evidence can also be the Core reporting bytes moving
    // on the student's own traffic (see `core::manager::traffic_probe`). That
    // matters most here, in the one place a student is watching a spinner: a
    // tunnel that is already carrying their traffic is ready by definition, and
    // this loop no longer waits for a delay test to agree before saying so.
    //
    // The engine is started ONCE, before this loop, and not inside it: starting is
    // the apply path's job, and re-entering it per poll is what produced the
    // refusal above. `start_core_with_port_fallback` is still the entry point — it
    // is called by `apply_tier_waiting_for_the_guard` on the first pass only.
    //
    // Bounded, deliberately: an unbounded wait is the retired client's forever
    // spinner. On timeout this is a RESULT, not an error, so the screen can say
    // "still starting" and keep the cancel affordance alive.
    let started = tokio::time::Instant::now();
    loop {
        if CoreManager::global().observe_readiness().await.is_ready() {
            // A cancel that arrived while the last poll was in flight is stale by
            // the time we get here: the tunnel is demonstrably ready, and leaving
            // the flag set would abort the NEXT connect for no reason. Only the
            // not-ready path may honour it.
            let _ = take_cancellation();
            return Ok(ConnectionResult {
                connected: true,
                message: "Connected".to_owned(),
            });
        }

        // A cancelled attempt must not leave a half-started engine behind: the
        // stop is unconditional for the same reason `chrysalis_disconnect` is.
        if take_cancellation() {
            let _ = CoreManager::global().stop_core().await;
            return Ok(ConnectionResult {
                connected: false,
                message: "Cancelled".to_owned(),
            });
        }

        if started.elapsed() >= CONNECT_READY_BUDGET {
            return Ok(ConnectionResult {
                connected: false,
                message: format!(
                    "The tunnel is taking longer than usual to start. It may still come up — \
                     check again in a moment ({}s elapsed).",
                    started.elapsed().as_secs()
                ),
            });
        }

        tokio::time::sleep(CONNECT_READY_INTERVAL).await;
    }
}

/// How the wait for the config-update guard ended.
///
/// Its own type because `Ok(())` cannot distinguish "the config is applied" from
/// "the student cancelled while we were waiting" — and the caller must, because
/// the next thing it does is start the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApplyWait {
    /// The config is written and the guard is free.
    Done,
    /// The student asked to abandon the connect while the guard was held.
    Cancelled,
}

/// Applies the tier config, waiting out a guard that somebody else holds.
///
/// # Why this is a loop at all
///
/// Applying and *starting the engine* are the same call in this codebase
/// (`start_core` takes the config-update guard), so a second caller that arrives
/// while the first is applying cannot make progress by refusing — it can only
/// arrive late. `ApplyOutcome::Deferred` is exactly that state, and the honest
/// response is to wait and ask again rather than to report a refusal.
///
/// # Why it is bounded
///
/// A guard that is never released is a genuine fault, and a connect command that
/// waits on it forever is the retired client's forever-spinner. When the budget
/// runs out the caller is told the tunnel is still starting — the same sentence
/// the readiness timeout uses — because that is what is actually true.
///
/// # Why it starts the engine here
///
/// The engine start used to live in the readiness loop, once per poll, which is
/// what produced the concurrency storm this function exists to remove. It is
/// here because this is the only place that legitimately knows the config is in
/// place and it is time to run it. Later polls of the loop only observe.
async fn apply_tier_waiting_for_the_guard(
    config: &contract::TierConfig,
    udp_relay: bool,
    started: tokio::time::Instant,
) -> CmdResult<ApplyWait> {
    let mut waiting_logged = false;

    loop {
        match apply::apply_tier(config, udp_relay).await {
            Ok(apply::ApplyOutcome::Rejected { reason }) => {
                return Err(super::coded_error(
                    "CHRYSALIS_CONFIG_REJECTED",
                    format!("The tunnel configuration was refused: {reason}"),
                ));
            }
            Ok(apply::ApplyOutcome::Applied) | Ok(apply::ApplyOutcome::StagedOnly) => break,
            Ok(apply::ApplyOutcome::Deferred { reason }) => {
                // Somebody else holds the config-update guard. Wait and ask
                // again — refusing here is the defect this whole function exists
                // to remove.
                //
                // This branch used to be folded into `Ok(_) => break`, so the
                // loop could never iterate: the retry was documented and did not
                // exist. `clippy::never_loop` caught it (`-D correctness`), which
                // is exactly the "a comment is not a mechanism" lesson — the prose
                // described waiting, the code did not wait.
                if started.elapsed() >= CONNECT_READY_BUDGET {
                    logging!(
                        warn,
                        Type::Cmd,
                        "[chrysalis] the config-update guard stayed held for {:?}; giving up: {reason}",
                        started.elapsed()
                    );
                    return Err(super::coded_error(
                        "CHRYSALIS_CONFIG_BUSY",
                        "Another configuration update is still running, so this connect could not \
                         apply yours. Try again in a moment.",
                    ));
                }
                if !waiting_logged {
                    logging!(
                        info,
                        Type::Cmd,
                        "[chrysalis] another config update holds the guard; waiting for it ({reason})"
                    );
                    waiting_logged = true;
                }
                // A cancel during the wait must not be swallowed: the readiness
                // loop below checks the same flag, and consuming it here would
                // make the Cancel button work only when it happened to be read
                // first. Report it as its own outcome so the caller does not go
                // on to start an engine the student just abandoned.
                if CANCEL_CONNECT.load(Ordering::Acquire) {
                    return Ok(ApplyWait::Cancelled);
                }
                tokio::time::sleep(CONNECT_READY_INTERVAL).await;
            }
            Err(error) => {
                return Err(super::coded_error(
                    "CHRYSALIS_CONFIG_FAILED",
                    format!("Could not write the tunnel configuration: {error:#}"),
                ));
            }
        }
    }

    // The config is written and the guard has been released. Now — and only
    // now — start the engine, once.
    //
    // The port-fallback variant, not the bare `start_core`: the mixed-port retry
    // used to live in the launch-time `CoreManager::init`, which this app no
    // longer calls because a launch-time start is an auto-connect. A student whose
    // mixed port is taken would otherwise get a hard `CHRYSALIS_CONNECT_FAILED` where
    // they used to get a silent fallback.
    loop {
        match CoreManager::global().start_core_with_port_fallback().await {
            Ok(_) => return Ok(ApplyWait::Done),
            Err(error) => {
                // A start that fails because *another* start is in flight lands
                // here too, and it carries the same "already running" text. It is
                // not a verdict on this device, so it is waited out rather than
                // surfaced — but only for as long as the readiness budget, so a
                // guard that never clears still ends in a sentence and a Cancel
                // button rather than a hang.
                let message = format!("{error:#}");
                // Typed, not textual. This decided `held` with
                // `message.contains("already running")` — a string match across a
                // module boundary, where any rewording of the manager's own bail
                // silently turned "wait for the caller that holds the guard" into
                // a hard refusal (or the reverse). Neither direction fails a test.
                let held = matches!(CoreStartRefusal::classify(&error), CoreStartRefusal::Held);

                if held && started.elapsed() < CONNECT_READY_BUDGET {
                    if !waiting_logged {
                        logging!(
                            info,
                            Type::Cmd,
                            "[chrysalis] another start holds the guard; waiting for it rather than reporting a refusal"
                        );
                        waiting_logged = true;
                    }
                    tokio::time::sleep(CONNECT_READY_INTERVAL).await;
                    // Re-enter the apply path: the other start may have applied a
                    // different config, and this device's tier must win.
                    continue;
                }

                logging!(
                    warn,
                    Type::Cmd,
                    "[chrysalis] the engine could not be started: {message}"
                );
                return Err(super::coded_error("CHRYSALIS_CONNECT_FAILED", message));
            }
        }
    }
}

/// Asks an in-flight connect to stop and unwind.
///
/// The button is pressable while connecting *because* of this: a connect that
/// cannot be abandoned is the retired client's forever-loading failure, where
/// the only recovery was to kill the app.
#[tauri::command]
pub async fn chrysalis_cancel_connect() -> CmdResult<()> {
    CANCEL_CONNECT.store(true, Ordering::Release);
    Ok(())
}

/// Disconnects the tunnel.
///
/// Stops the core **unconditionally**, even when we believe we are already
/// disconnected.
///
/// This is the direct fix for the retired client's worst state bug: it
/// early-returned when its own `connected` flag was false, so a disconnect that
/// raced the watchdog left the engine running untracked, and the next Connect
/// failed with "already running" — recoverable only by restarting the app.
/// `stop_core` is a safe no-op when nothing is running, so there is nothing to
/// save by checking first, and everything to lose.
#[tauri::command]
pub async fn chrysalis_disconnect() -> CmdResult<ConnectionResult> {
    CoreManager::global()
        .stop_core()
        .await
        .map_err(|error| super::coded_error("CHRYSALIS_DISCONNECT_FAILED", format!("{error:#}")))?;

    Ok(ConnectionResult {
        connected: false,
        message: "Disconnected".to_owned(),
    })
}

/// The result of a connect or disconnect.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionResult {
    pub connected: bool,
    pub message: String,
}

/// What the UI should show about updates right now.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    /// The running version.
    pub current_version: String,
    /// A version the hub has offered and that is worth prompting about, if any.
    ///
    /// Read from storage rather than fetched, so the prompt can appear on launch
    /// without waiting for a heartbeat — the offer is recorded when a beat
    /// delivers it, and this is what the popup reads.
    pub offered_version: Option<String>,

    /// Why no update is being offered, when the last heartbeat did not offer one.
    ///
    /// The answer to "why is this device not updating?" — a question that had no
    /// answer before, because every reason was logged at `debug` and the default
    /// level is `Info`. A student on macOS 3.2.24 reported exactly that ("the
    /// update wasn't offered") and nothing on the machine said why.
    ///
    /// `None` means nothing to report: either an offer exists, or no beat has run.
    /// Deliberately **not** set in the ordinary "up to date" case, so a healthy
    /// install shows no notice.
    pub no_offer_reason: Option<String>,

    /// Whether automatic update checking is enabled.
    ///
    /// Surfaced alongside the reason because it is the one cause a student can
    /// fix themselves, and the one most likely to be stuck: `auto_check_update`
    /// is inherited from upstream Clash Verge Rev, so it can be `false` from an
    /// era when the Account-page row was mis-wired to auto-launch. The UI uses
    /// this to point at the exact control rather than leaving them to hunt.
    pub automatic_checks_enabled: bool,

    /// The last stage a previous update attempt reached, when it ended without a
    /// conclusion this session.
    ///
    /// # Why this is READ, not only written
    ///
    /// The stage is recorded through the store before each install step
    /// ([`crate::chrysalis::update::install::InstallStage`]) precisely so it
    /// survives a crash — and a crash is the reported symptom. A value that is
    /// written and never surfaced is the defect this project's own log names: a
    /// value that arrives, is persisted, and is never consumed. So the record is
    /// read on launch and reported here when it says an attempt did not finish.
    ///
    /// `None` is the ordinary case: a completed install, a refusal the student
    /// already saw, or an attempt still running.
    pub interrupted_update: Option<String>,
}

/// Reports the update state the prompt should render from.
///
/// Never fails and never touches the network: this is read during window
/// start-up, and a check that could block would delay the first paint.
#[tauri::command]
pub async fn chrysalis_update_status() -> UpdateStatus {
    let verge = Config::verge().await;
    let data = verge.latest_arc();
    let no_offer_reason = data.chrysalis_update_check_reason.clone();
    let current = env!("CARGO_PKG_VERSION");

    // ── An offer for the version we are already running is not an offer ──
    //
    // After an in-place update the stored offer survives: the install cleared it
    // only on the success path, and on Windows the installer exits the process
    // before that line is reached at all — so the very next launch re-opens the
    // dialog for the build the student is now running, and pressing Update answers
    // "no update is available". That is the reported symptom, exactly.
    //
    // Compared here rather than trusted from the hub, because this is the one
    // place the running version is known: the hub cannot know whether the update
    // it advertised has already been applied.
    let offered = match data.chrysalis_update_offered.as_deref() {
        Some(offered) if !offered.is_empty() => {
            match crate::chrysalis::update::rejection_reason(offered, current) {
                // Anything not strictly newer than what is running is spent. The
                // same gate the install path applies, so the prompt cannot offer
                // something the installer would refuse.
                Some(reason) => {
                    logging!(
                        debug,
                        Type::System,
                        "[chrysalis] a recorded update offer is no longer applicable: {reason}"
                    );
                    // Best-effort: the status command is read during start-up and
                    // must not fail over bookkeeping. Clearing it stops the prompt
                    // reappearing; if it fails, the offer is inert anyway because
                    // this same check runs next time.
                    let _ = store::clear_update_offer().await;
                    None
                }
                None => Some(offered.to_owned()),
            }
        }
        _ => None,
    };

    // ── Did a previous attempt die mid-install, or finish and do nothing? ──
    //
    // `Launched` is NOT interrupted: the plugin was called, so the process going
    // away is the expected outcome there and saying otherwise would report every
    // successful update as a crash.
    //
    // `Replaced` and `NotReplaced` are written by the NEXT launch
    // (`update::relabel`), not by the attempt. `Replaced` is the clean outcome and
    // renders nothing. `NotReplaced` is the reported symptom made visible: the
    // installer completed, the binary did not change, and this device is still on
    // the old build — which is also why its icon never changed. It is the one
    // stage whose sentence is built separately (`not_replaced_report`), because it
    // did not "stop before finishing": it finished and replaced nothing.
    //
    // Grouping it with `interrupted_update` rather than adding a field keeps the
    // Account page's existing block as the single place a broken update is
    // reported, so a future reader has one thing to look at rather than two.
    let stage = crate::chrysalis::update::InstallStage::stored(data.chrysalis_update_install_stage.as_deref());
    let interrupted_update = stage.filter(|stage| stage.needs_attention()).map(|stage| match stage {
        crate::chrysalis::update::InstallStage::NotReplaced => {
            let expected = data.chrysalis_update_offered.as_deref().unwrap_or_default();
            crate::chrysalis::update::InstallStage::not_replaced_report(current, expected)
        }
        other => other.interrupted_report(),
    });
    UpdateStatus {
        current_version: current.to_owned(),
        offered_version: offered,
        no_offer_reason: no_offer_reason.map(Into::into),
        // Same default as the gate itself (`unwrap_or(true)`), so the status
        // never disagrees with the behaviour it describes.
        automatic_checks_enabled: data.auto_check_update.unwrap_or(true),
        interrupted_update,
    }
}

/// Forgets an offered update the student has dismissed or already installed.
#[tauri::command]
pub async fn chrysalis_dismiss_update() -> CmdResult<()> {
    store::clear_update_offer()
        .await
        .map_err(|error| super::coded_error("CHRYSALIS_STORE_FAILED", format!("{error:#}")))
}

/// Downloads and installs the offered update, reporting progress as it goes.
///
/// The download and the mandatory signature verification are the plugin's job —
/// `chrysalis::update::install` drives it, and deliberately does not re-implement the
/// swap. The retired client hand-rolled one and destroyed an installation
/// (FIXES #22).
///
/// # Completion means "expect a restart" on Windows
///
/// The plugin launches the NSIS installer and then exits the app, so a successful
/// return may never happen. Callers must not treat a missing response as failure.
#[tauri::command]
pub async fn chrysalis_install_update(app: tauri::AppHandle) -> CmdResult<()> {
    // Resolved, not the constant: the updater must reach the same hub the rest of
    // the app does. This matters most on a filtered network, where the compiled
    // default is unreachable AND the update that would fix it is served from it.
    let hub = contract::hub_url().await;
    let current = env!("CARGO_PKG_VERSION");

    // START-OF-INSTALL. This line is the one whose absence made the reported
    // crash undiagnosable: the install path logged only on failure-to-check and
    // on success, so a process that died mid-download left nothing behind at
    // all. Every branch below now says so before it can block.
    logging!(
        info,
        Type::System,
        "[chrysalis] update install requested (running {current})"
    );

    let pending = crate::chrysalis::update::install::PendingInstall::check(&app, &hub, current)
        .await
        .map_err(|error| {
            // The plugin has to be registered for `updater_builder()` to resolve.
            // When it is not, this is where it shows up — with an opaque
            // "plugin not found" that reads like a network fault. Naming it means
            // a build that lost the registration says so, rather than presenting
            // as "updates are broken" again.
            let detail = format!("{error:#}");
            logging!(error, Type::System, "[chrysalis] update check failed: {detail}");
            if detail.contains("updater") && detail.contains("not") {
                super::coded_error(
                    "CHRYSALIS_UPDATE_UNAVAILABLE",
                    "The updater is not available in this build. Reinstall Chrysalis from the \
                     installer, or report this to support.",
                )
            } else {
                super::coded_error("CHRYSALIS_UPDATE_CHECK_FAILED", detail)
            }
        })?;

    // ── "Nothing to install" is an ANSWER, not an error to be retried ──
    //
    // This is the reported loop: the dialog asks to install, the student presses
    // Update, and it answers "no update is available" — then asks again on the
    // next launch. `None` here means the hub has nothing STRICTLY NEWER than
    // `current`, which is the normal state after the app was updated while the
    // offer was still recorded (and on Windows the installer exits the process
    // before the install path can clear anything, so it is the COMMON state
    // there).
    //
    // The offer used to be cleared only after `install()` returned successfully,
    // so every path that did not reach that line — this one, a dismissal, a crash
    // mid-download — left it in place to be asked about again. Clearing it here,
    // at the one place that knows the offer is spent, is what ends the loop.
    //
    // Best-effort: the honest sentence below is the point, and failing to write
    // bookkeeping must not replace it with a storage error.
    let Some(pending) = pending else {
        logging!(
            warn,
            Type::System,
            "[chrysalis] update install requested but nothing is newer than the running {current}; \
             clearing the stale offer"
        );
        if let Err(error) = store::clear_update_offer().await {
            logging!(
                warn,
                Type::System,
                "[chrysalis] could not clear the stale update offer: {error:#}"
            );
        }
        return Err(super::coded_error(
            "CHRYSALIS_UPDATE_NONE",
            "This device is already up to date. The update prompt has been cleared.",
        ));
    };

    let installed_version = pending.version().to_owned();

    // The hub publishes the artifact's SHA-256 alongside the URL and signature,
    // and the plugin preserves it in `raw_json`. Without it we would have to
    // install bytes we cannot hash-check, so a missing one is refused here —
    // before a single byte is fetched — rather than discovered after.
    let Some(sha256) = pending.sha256().map(str::to_owned) else {
        logging!(
            error,
            Type::System,
            "[chrysalis] the hub offered {installed_version} with no sha256; refusing to install"
        );
        return Err(super::coded_error(
            "CHRYSALIS_UPDATE_NO_CHECKSUM",
            "The update the hub offered carries no checksum, so it cannot be verified. \
             Report this to support.",
        ));
    };

    let staging_dir = dirs::app_home_dir()
        .map(|root| root.join("update-staging"))
        .map_err(|error| super::coded_error("CHRYSALIS_PATHS_FAILED", format!("{error:#}")))?;

    // A partial file from a previous attempt is dead weight and, on Windows,
    // something antivirus may still hold a handle on. Clear it before starting.
    crate::chrysalis::update::apply::prune_staging_dir(&staging_dir);

    logging!(
        info,
        Type::System,
        "[chrysalis] downloading update {installed_version} to {}",
        staging_dir.display()
    );

    // Progress is emitted rather than returned, because the download outlives the
    // command's usefulness to the UI: the popup needs a percentage while it runs,
    // not one number at the end.
    //
    // Throttled: the plugin's callback fires per network chunk, and emitting a
    // Tauri event for each one floods the webview on a fast connection. One event
    // per whole percent (plus the first and last) is what a progress bar needs.
    let progress_app = app.clone();
    let mut last_percent = u64::MAX;
    let on_progress = move |received: u64, total: Option<u64>| {
        let percent = total
            .filter(|total| *total > 0)
            .map(|total| received.saturating_mul(100) / total);
        if percent == Some(last_percent) {
            return;
        }
        if let Some(percent) = percent {
            last_percent = percent;
        } else {
            last_percent = u64::MAX;
        }
        let _ = progress_app.emit(
            "chrysalis://update-progress",
            UpdateProgress {
                chunk_length: usize::try_from(received).unwrap_or(usize::MAX),
                content_length: total,
            },
        );
    };

    let ready = pending
        .download_to_file(&app, &staging_dir, &sha256, on_progress)
        .await
        .map_err(|error| {
            let detail = format!("{error:#}");
            logging!(error, Type::System, "[chrysalis] update download failed: {detail}");
            // Nothing reached the installer, so an older stage record would
            // describe a previous attempt rather than this one.
            super::coded_error("CHRYSALIS_UPDATE_DOWNLOAD_FAILED", detail)
        })?;

    logging!(
        info,
        Type::System,
        "[chrysalis] update {installed_version} downloaded and verified; running the installer"
    );

    // Hand the verified bytes to the platform installer. On Windows this exits
    // the process, so the line below may never be reached — which is why the
    // success log is emitted *before* the call, not after.
    //
    // A failure here is a REFUSAL we returned, not a crash: the stage record is
    // what distinguishes them on the next launch. `install()` writes each stage
    // to the store before the next step, and on Windows the plugin takes the
    // process down at the last one — so a device that comes back with
    // `signature-verified` as its last stage stopped between our check and the
    // hand-off, and one that comes back with nothing recorded never got there.
    if let Err(error) = ready.install().await {
        let detail = format!("{error:#}");
        logging!(
            error,
            Type::System,
            "[chrysalis] the installer refused the update: {detail}"
        );
        // The student has been told what went wrong in the dialog, so the
        // leftover stage has served its purpose. Keeping it would make the next
        // report read as a crash that never happened.
        if let Err(clear) = store::clear_update_install_stage().await {
            logging!(
                warn,
                Type::System,
                "[chrysalis] could not clear the update stage record: {clear:#}"
            );
        }
        // The pre-exit fingerprint is cleared for a different reason: it exists to
        // be compared on the NEXT launch, and this attempt returned a refusal, so
        // there is no next-launch question to answer. Leaving it would make the
        // following launch record `not-replaced` — reporting an install that never
        // ran as one that completed and changed nothing, which is a false alarm on
        // a device that has already been told the truth on screen.
        if let Err(clear) = store::take_update_pre_exit().await {
            logging!(
                warn,
                Type::System,
                "[chrysalis] could not clear the pending-update record: {clear:#}"
            );
        }
        return Err(super::coded_error("CHRYSALIS_UPDATE_INSTALL_FAILED", detail));
    }

    logging!(
        info,
        Type::System,
        "[chrysalis] update to {installed_version} installed; a restart may be required"
    );

    // The offer is spent. Clearing it stops the prompt reappearing for a version
    // the student now has, including after the restart the install may trigger.
    let _ = store::clear_update_offer().await;

    // ── Relaunch, so the install actually takes effect ──
    //
    // Reaching this line at all means the platform installer **returned**, which
    // only happens on macOS and Linux: on Windows the plugin exits the process at
    // the hand-off (`updater.rs:876`), so control never gets here and the NSIS
    // setup is responsible for restarting the app.
    //
    // Everywhere else the old image keeps running with the code it started with —
    // which is why a student could watch an install "succeed" and still see the
    // old window, the old taskbar entry and the old tray icon. Nothing is wrong
    // with the file on disk; the process reading it is the previous build. Asking
    // the plugin to install and then not relaunching was the missing half.
    //
    // Relaunch rather than prompt: the install already dropped the connection (the
    // installer replaced a running binary), so there is no session left to protect,
    // and leaving the app on a stale binary is the state this whole change exists
    // to remove. `feat::restart_app` is the same path the "Restart" menu item uses:
    // it stops the core, shuts the embedded server, and re-executes.
    //
    // Spawned, not awaited, because this command's own IPC response is delivered
    // by the process that is about to be replaced. Waiting for the restart inside
    // the command would mean the dialog never hears back on the one platform where
    // it could have shown a progress state.
    #[cfg(not(target_os = "windows"))]
    {
        logging!(
            info,
            Type::System,
            "[chrysalis] the installer returned; relaunching to run {installed_version}"
        );
        crate::process::AsyncHandler::spawn(|| async { crate::feat::restart_app().await });
    }

    Ok(())
}

/// Progress of an in-flight update download, emitted as `chrysalis://update-progress`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    /// Bytes downloaded so far, **cumulative** — not the size of one chunk.
    ///
    /// Cumulative rather than per-chunk on purpose: the UI computes a percentage
    /// from it directly, and a per-chunk value would need the frontend to keep a
    /// running total that could disagree with the backend's.
    pub chunk_length: usize,
    /// Total bytes, when the server advertised a length.
    ///
    /// `None` means the hub used a chunked response, and the UI should show an
    /// indeterminate bar rather than a stalled 0%.
    pub content_length: Option<u64>,
}

/// Where the update staging directory lives.
///
/// Exposed so the diagnostics screen can report it without duplicating the path
/// logic, and so a support conversation can ask for exactly one location.
#[tauri::command]
pub async fn chrysalis_update_staging_dir() -> CmdResult<String> {
    let dir = dirs::app_home_dir()
        .map(|root| root.join("update-staging"))
        .map_err(|error| super::coded_error("CHRYSALIS_PATHS_FAILED", format!("{error:#}")))?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Reports the hub URL the client will talk to.
///
/// The UI shows this in diagnostics, and it is the first thing to check when
/// activation fails on a school network.
#[tauri::command]
pub async fn chrysalis_hub_url() -> String {
    // The URL actually in use, override included. The UI shows this for support,
    // so reporting the compiled default while dialling an override would send a
    // student to check an address the app is not using.
    contract::hub_url().await
}

/// Asks the client to confirm its subscription with the hub right now.
///
/// The answer to "when does my subscription end?" is only ever the hub's, and the
/// client learns it on a heartbeat whose interval is a floor of five minutes (and
/// up to two hours after a run of failures). So a student who has just renewed,
/// or who wants to know whether a suspension has been lifted, had no way to ask
/// without waiting for a timer they cannot see.
///
/// This triggers one beat now, and **waits for it to finish**. It returns whether
/// a beat was started, not what it found: the result arrives through the ordinary
/// heartbeat path (which stops the tunnel on a refusal and refreshes the stored
/// date on success), so there is exactly one place that interprets the hub's
/// answer. Reporting a verdict here would be a second interpretation that could
/// disagree with the first.
///
/// # Why it waits rather than returning immediately (2026-09-30)
///
/// It used to return the moment the beat was *requested*, so the caller's pending
/// state lasted one IPC round trip — single-digit milliseconds — while the hub
/// round trip the student was waiting for had not begun. The button therefore
/// animated a state it had not observed: "Check status now" flicked to
/// "Checking…" and straight back, and the confirmation landed afterwards, from a
/// poll. Waiting makes the control's pending state bracket the work, which is the
/// only honest thing a progress indicator can do.
///
/// The wait is bounded by the beat's own request timeout, so an unreachable hub
/// delays the reply rather than hanging it.
#[tauri::command]
pub async fn chrysalis_check_subscription() -> bool {
    crate::chrysalis::runtime::beat_now_and_wait().await
}

/// What the hub did with a sign-out notification.
///
/// These are the three things a student can be told, and they are kept distinct
/// because only one of them is silence. The seam is deliberate: `Released` says
/// the key is free for the next device, `NothingToRelease` says there was nothing
/// for the hub to release (which is still success), and `NotConfirmed` says the
/// device is signed out but Chrysalis was not told — so the key will still work
/// elsewhere, because nothing was taken away.
///
/// Defined here rather than in `chrysalis::signout` because this is where the type
/// crosses the IPC boundary, and `server/scripts/gen-ts-contract.py` reads the
/// types in THIS file to generate the TypeScript mirror. A type defined elsewhere
/// would serialise fine and be undocumented in TypeScript — the `uot_port` defect
/// one layer in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HubOutcome {
    /// The hub recorded the release. The key can be used on another machine.
    Released,
    /// The hub answered and had nothing to release (never redeemed, or already
    /// released). Not a failure: the end state is what the student asked for.
    NothingToRelease,
    /// The hub could not be reached, or answered unintelligibly. The device is
    /// signed out regardless.
    NotConfirmed,
}

/// The result of signing out.
///
/// Deliberately not a `bool`. "Signed out" and "signed out and the hub knows" are
/// different facts and the UI says a different sentence for each; collapsing them
/// would tell a student on a dead network that their key had been released, which
/// is the reassurance that costs them a second email.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignOutResult {
    /// Whether this device forgot the key. Always `true` when this is returned at
    /// all — present so the frontend has an explicit field rather than inferring
    /// success from the absence of an error.
    pub signed_out: bool,
    /// What the hub was told, and what it said.
    pub hub: HubOutcome,
}

/// Signs this device out of its activation code.
///
/// Forgets the key on this computer, and tells the hub so the operator can tell a
/// device move apart from a shared key. The full sequence, and the reason for its
/// order, is in [`crate::chrysalis::signout`].
///
/// # Why a failure here is an error, but a hub failure is not
///
/// The student asked for "this computer should not be signed in". If the LOCAL
/// half could not be done, that request was not honoured, and reporting success
/// would leave them holding a machine they believe is signed out. If only the hub
/// notification failed, the request WAS honoured — so it comes back in the result
/// (`hub: "notConfirmed"`) and the UI says the true thing: signed out here, and
/// the key will still work on your next device. The frontend renders a different
/// sentence for each of the three outcomes; they are documented on
/// [`crate::chrysalis::signout::HubOutcome`].
#[tauri::command]
pub async fn chrysalis_sign_out() -> CmdResult<SignOutResult> {
    crate::chrysalis::signout::sign_out()
        .await
        .map(|result| SignOutResult {
            signed_out: result.signed_out,
            // Re-mapped rather than shared, because the IPC type is the contract
            // and `chrysalis::signout`'s enum is an implementation detail. A single
            // mismatch here would show every student the wrong sentence, so the
            // mapping is exhaustive and total.
            hub: match result.hub {
                crate::chrysalis::signout::HubOutcome::Released => HubOutcome::Released,
                crate::chrysalis::signout::HubOutcome::NothingToRelease => HubOutcome::NothingToRelease,
                crate::chrysalis::signout::HubOutcome::NotConfirmed => HubOutcome::NotConfirmed,
            },
        })
        .map_err(|error| super::coded_error("CHRYSALIS_SIGN_OUT_FAILED", format!("{error:#}")))
}

/// Asks the hub what it believes about this device, and reports both halves.
///
/// # Why this is a command and not a background task
///
/// It is never scheduled. The probe is what a person runs while diagnosing a
/// disagreement (see `docs/operate/RUNBOOK-DESYNC.md`), and running it on a timer
/// would be the polling storm the heartbeat's backoff exists to prevent —
/// against a 10-per-10-minute rate limit. Its whole value is that it is
/// deliberate: the operator sees the *failed* attempt, not a retried success.
///
/// # Why it is fallible, unlike `chrysalis_status`
///
/// `chrysalis_status` never fails because the UI must render something. This is
/// the opposite case: an operator asked a question and is owed the hub's answer
/// or an honest reason there is none. Returning a fabricated `"unknown"` report
/// on a network failure would read as the hub's verdict, which is the exact
/// confusion the probe exists to end.
///
/// # Redaction
///
/// The response carries the hub's view of this code — never the code itself, and
/// never the full fingerprint. The error path is formatted with `{error:#}` the
/// same way `chrysalis_sign_out` is, because `probe` builds its messages without
/// the code in them.
#[tauri::command]
pub async fn chrysalis_probe() -> CmdResult<crate::chrysalis::probe::ProbeResponse> {
    let verge = Config::verge().await;
    let report = crate::chrysalis::probe::client_report(&verge.latest_arc());
    crate::chrysalis::probe::probe(report)
        .await
        .map_err(|error| super::coded_error("CHRYSALIS_PROBE_FAILED", format!("{error:#}")))
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, reason = "tests assert by panicking")]
mod tests {
    use super::*;
    use crate::core::manager::RunningMode;
    use crate::core::runstate::ServiceHealth;
    use activation::ActivationOutcome as O;

    /// Three states, three sentences, and the middle one must not be guessed.
    ///
    /// # Why this is worth a rule of its own
    ///
    /// "An operator suspended a device and nothing happened" is, most often, a
    /// deployment fact: the hooks on the box predate the suspension logic. Nobody
    /// could tell that apart from "the console never set the flag" — the client
    /// knew nothing and said nothing, and the operator was left comparing a file
    /// tree against a live server.
    ///
    /// `Unreported` is deliberately NOT `Stale`. A device that has never reached the
    /// hub has been told nothing; calling that "the server is out of date" would be
    /// a false claim about the world, and the whole point of reporting it is to be
    /// believable when it matters.
    #[test]
    fn a_hub_that_never_answered_is_not_a_hub_that_is_behind() {
        assert_eq!(classify_hub_enforcement(None), HubEnforcement::Unreported);

        let current = crate::chrysalis::contract::ENFORCEMENT_VERSION;
        assert_eq!(
            classify_hub_enforcement(Some(current)),
            HubEnforcement::Current,
            "a hub that reports exactly what this build needs is current"
        );
        assert_eq!(
            classify_hub_enforcement(Some(current + 1)),
            HubEnforcement::Current,
            "a newer hub is not stale; it is ahead"
        );
        assert_eq!(
            classify_hub_enforcement(Some(current - 1)),
            HubEnforcement::Stale { hub: current - 1 },
            "a hub below the version that introduced suspension enforcement cannot apply a \
             kick-out, and that fact has to survive the comparison"
        );
    }

    /// The four shapes a tier's UDP configuration can arrive in, kept distinct.
    ///
    /// This is the free-plan report reduced to a rule. A student said the free
    /// plan "does not connect at all, and occasionally crashes"; the client had no
    /// way to say which of these four states it was in, because the whole payload
    /// was reduced to one boolean on the way in. The distinction is the fix: three
    /// of these are operator-fixable and one is fine.
    #[test]
    fn the_four_udp_shapes_are_not_collapsed_into_one() {
        let tcp_only = contract::TierConfig {
            server: "hub.example.org".into(),
            server_port: 8443,
            password: "x".into(),
            method: "2022-blake3-aes-256-gcm".into(),
            uot_port: 0,
        };
        // The free plan as the hub is supposed to seed it: its own listener.
        let free = contract::TierConfig {
            uot_port: 8447,
            ..tcp_only.clone()
        };
        // Enabled, no endpoint — the hub row says UDP is on and names nowhere.
        let enabled_without_endpoint = contract::TierConfig {
            uot_port: 0,
            ..tcp_only.clone()
        };

        assert_eq!(classify_udp(Some(&tcp_only), false), UdpStatus::None);
        assert_eq!(classify_udp(Some(&free), true), UdpStatus::Configured { port: 8447 });

        // A half-configured tier is `Unusable` **with a reason naming which half**,
        // because the two halves have different operator fixes.
        match classify_udp(Some(&enabled_without_endpoint), true) {
            UdpStatus::Unusable { reason } => {
                assert!(reason.contains("uot_port"), "must name the missing half: {reason}")
            }
            other => panic!("enabled with no endpoint must be unusable, got {other:?}"),
        }
        match classify_udp(Some(&free), false) {
            UdpStatus::Unusable { reason } => {
                assert!(reason.contains("udp_relay"), "must name the missing half: {reason}")
            }
            other => panic!("an advertised but disabled endpoint must be unusable, got {other:?}"),
        }

        // No stored payload at all: activation has not completed, which is a
        // different statement again and must not read as "this tier has no UDP".
        match classify_udp(None, false) {
            UdpStatus::Unusable { reason } => {
                assert!(reason.contains("activation"), "must point at the cause: {reason}")
            }
            other => panic!("a missing payload is not `None`, got {other:?}"),
        }
    }

    /// The classifier must agree with the profile builder, or the status field
    /// describes a document the core is not running.
    ///
    /// `TierConfig::uot_enabled` is the one decision `tier::build_profile` uses to
    /// emit `Chrysalis-UoT` and the UDP rule. `Configured` therefore has to mean
    /// exactly "the builder emitted UoT", for both tier shapes.
    #[test]
    fn the_reported_udp_state_matches_the_document_that_is_built() {
        for (port, relay) in [(0u16, false), (8447, true), (0, true), (8447, false)] {
            let config = contract::TierConfig {
                server: "hub.example.org".into(),
                server_port: 8443,
                password: "x".into(),
                method: "2022-blake3-aes-256-gcm".into(),
                uot_port: port,
            };
            let built = crate::chrysalis::tier::build_profile(&config, relay);
            let has_uot = built.yaml.contains(crate::chrysalis::tier::UOT_PROXY_NAME);
            let reported = matches!(classify_udp(Some(&config), relay), UdpStatus::Configured { .. });

            assert_eq!(
                has_uot, reported,
                "udp_port={port} relay={relay}: the profile says {has_uot} but status reports {reported}"
            );
            assert_eq!(has_uot, config.uot_enabled(relay));
        }
    }

    /// Every refusal must produce a sentence a student can act on.
    ///
    /// This is the direct counter to the retired client's behaviour, where all
    /// of these collapsed into one message. A test rather than a comment because
    /// "add a new outcome and forget to describe it" is exactly the kind of
    /// omission that reaches a student.
    #[test]
    fn every_refusal_is_described_actionably() {
        let outcomes = [
            O::BoundToAnotherDevice,
            O::Suspended,
            O::Expired,
            O::NotFound,
            O::RateLimited { retry_after_secs: None },
            O::ServerError {
                code: 500,
                message: String::new(),
            },
        ];

        for outcome in outcomes {
            let text = describe_outcome(&outcome);
            assert!(!text.is_empty(), "{outcome:?} produced no message");
            assert!(
                text.len() > 20,
                "{outcome:?} produced something too terse to act on: {text:?}"
            );
            // "failed" alone is the phrasing this exists to eliminate.
            assert!(
                !text.eq_ignore_ascii_case("activation failed"),
                "{outcome:?} fell back to the useless generic message"
            );
        }
    }

    /// Bound-to-another-device must name the fix, because the student cannot
    /// solve it themselves — an operator has to unbind the code.
    #[test]
    fn the_bound_message_points_at_the_person_who_can_help() {
        let text = describe_outcome(&O::BoundToAnotherDevice);
        assert!(
            text.to_lowercase().contains("sold") || text.to_lowercase().contains("contact"),
            "the message must say who can resolve it, got {text:?}"
        );
    }

    /// A hub-supplied message is shown verbatim: it is what a support
    /// conversation will quote, and rewording it would make the two disagree.
    #[test]
    fn a_hub_message_is_preferred_when_present() {
        let text = describe_outcome(&O::ServerError {
            code: 500,
            message: "Hub is in maintenance until 14:00".to_owned(),
        });
        assert_eq!(text, "Hub is in maintenance until 14:00");
    }

    /// Rate limiting must say to wait, not just to try again — retrying
    /// immediately makes it worse and the limit is 10 minutes.
    #[test]
    fn the_rate_limit_message_says_to_wait() {
        let text = describe_outcome(&O::RateLimited { retry_after_secs: None });
        assert!(
            text.to_lowercase().contains("wait") || text.to_lowercase().contains("minute"),
            "the message must tell the student to wait, got {text:?}"
        );
    }

    /// The device id shown in the UI must be truncated.
    ///
    /// The value reported is the hardware fingerprint — a one-shot "what does
    /// this machine report" probe, not a credential — but it is still truncated,
    /// because a full one in a screenshot is a shareable one.
    #[test]
    fn status_reports_a_redacted_device_id() {
        let full = crate::chrysalis::device::fingerprint();
        let redacted = store::redact(&full);
        assert_ne!(redacted, full, "the device id must not be the full fingerprint");
        assert_eq!(redacted.len(), 12);
        assert!(full.starts_with(&redacted));
    }

    /// Build a run state for the connect gate.
    fn run_state(health: ServiceHealth, is_admin: bool, op_in_flight: bool) -> crate::core::runstate::RunState {
        crate::core::runstate::RunState {
            health,
            pending: None,
            mode: RunningMode::NotRunning,
            is_admin,
            op_in_flight,
        }
    }

    /// The blocker must name the state the gate is about to refuse on.
    ///
    /// This is the "it fails and cancels with no error message" sentence, turned
    /// into something a status dump can answer. The test can fail in both
    /// directions, which is what makes it worth having: a `None` here for a
    /// machine that cannot connect restores the silent failure, and a blocker for
    /// a healthy machine accuses a working service.
    #[test]
    fn the_connect_blocker_names_the_gate_it_will_hit() {
        use crate::core::runstate::ServiceHealth;

        let ready = run_state(ServiceHealth::Ready, false, false);
        assert!(
            classify_connect_blocker(&ready).is_none(),
            "a ready service is not a blocker"
        );

        let absent = run_state(ServiceHealth::NotInstalled, false, false);
        assert_eq!(
            classify_connect_blocker(&absent),
            Some(ConnectBlocker::InstallRequired),
            "an absent service is why the macOS connect never starts"
        );

        let broken = run_state(ServiceHealth::Unavailable("launchd refused".into()), false, false);
        assert_eq!(
            classify_connect_blocker(&broken),
            Some(ConnectBlocker::Unavailable {
                reason: "launchd refused".into()
            }),
            "the run state's own words are passed through, not paraphrased"
        );

        // An unsettled read must not produce an accusation.
        let unknown = run_state(ServiceHealth::Unknown, false, false);
        assert!(
            classify_connect_blocker(&unknown).is_none(),
            "an unsettled read is not evidence about the machine"
        );

        // In-flight outranks the rest: the snapshot underneath may be stale.
        let installing = run_state(ServiceHealth::NotInstalled, false, true);
        assert_eq!(
            classify_connect_blocker(&installing),
            Some(ConnectBlocker::OperationInFlight),
            "during an install the honest answer is neither 'fine' nor 'broken'"
        );
    }

    /// Every blocker the classifier can produce must be one the gate also refuses.
    ///
    /// Deliberately checks the pairing rather than the values: the point is that
    /// the sentence shown and the refusal returned describe one fact.
    #[test]
    fn a_reported_blocker_implies_the_gate_refuses() {
        use crate::core::runstate::ServiceHealth;

        for (label, health) in [
            ("absent", ServiceHealth::NotInstalled),
            ("unavailable", ServiceHealth::Unavailable("x".into())),
            ("version mismatch", ServiceHealth::VersionMismatch),
        ] {
            let state = run_state(health, false, false);
            assert!(
                classify_connect_blocker(&state).is_some(),
                "a {label} service is a blocker, so the screen may say why"
            );
            assert!(
                !state.tun_capable(),
                "a {label} service must also fail the gate, or the screen would explain \
                 a refusal that never happens"
            );
        }
    }

    /// A machine with neither privileges nor a usable service must be refused.
    ///
    /// This is the exact configuration that produced the dead end: an ordinary
    /// user, service never installed, because TUN cannot start without one of
    /// them (`configure tun interface: operation not permitted`). Before this
    /// gate, connect wrote `enable_tun_mode = true` anyway, `start_core` then
    /// waited forever on a service that was never coming, and the student saw a
    /// message about the core rather than about privileges.
    #[test]
    fn connect_is_refused_when_tun_cannot_start() {
        let state = run_state(ServiceHealth::NotInstalled, false, false);
        assert!(
            !connect_allowed(&state),
            "an unprivileged machine with no service must not attempt TUN"
        );
    }

    /// Either route is sufficient: elevation alone, or a usable service alone.
    ///
    /// Pinned because `tun_capable` is `is_admin || service_usable`, and a future
    /// edit that tightened it to require *both* would lock out every student who
    /// was only ever going to use one of them.
    #[test]
    fn connect_is_allowed_with_either_privilege_or_service() {
        assert!(
            connect_allowed(&run_state(ServiceHealth::NotInstalled, true, false)),
            "running elevated must be enough on its own"
        );
        assert!(
            connect_allowed(&run_state(ServiceHealth::Ready, false, false)),
            "a ready service must be enough on its own"
        );
    }

    /// Any running mode means the core is up; only `NotRunning` means down.
    ///
    /// This is the mapping the connection screen relies on to decide whether to
    /// show the traffic panel. It was previously absent, and the screen guessed
    /// "disconnected" after every poll — which is why a successful connect
    /// flashed the panel for a single frame.
    ///
    /// Note what this does *not* claim: a started engine is not yet a tunnel
    /// carrying traffic, which is why the screen asks
    /// [`CoreManager::observe_readiness`] before it says "Connected".
    #[test]
    fn a_running_service_reads_as_connected() {
        let running = crate::core::runstate::RunState {
            mode: RunningMode::Service,
            ..run_state(ServiceHealth::NotInstalled, true, false)
        };
        assert!(core_is_running(&running), "a running service must read as connected");

        let stopped = run_state(ServiceHealth::NotInstalled, true, false);
        assert!(!core_is_running(&stopped), "NotRunning is the only down answer");
    }

    /// A cancelled connect is remembered until the loop that reads it consumes it.
    ///
    /// The flag is a plain atomic with one writer (the UI) and one reader (the
    /// in-flight connect), so the risk is not tearing but *stickiness*: a flag
    /// left set would make the NEXT connect cancel itself immediately. The
    /// consume step is therefore part of the contract, and this pins it.
    #[test]
    fn a_cancelled_connect_is_consumed_exactly_once() {
        CANCEL_CONNECT.store(true, Ordering::Release);

        assert!(take_cancellation(), "the in-flight connect must see the request");
        assert!(
            !take_cancellation(),
            "a cancellation must not leak into the next connect"
        );

        // And an unflagged connect is never cancelled.
        assert!(!take_cancellation());
    }

    /// Every exit from a connect must leave the flag clear.
    ///
    /// The test above proves the flag *can* be consumed. It does not prove that
    /// each exit path consumes it, and one did not: the `ApplyWait::Cancelled`
    /// branch returned while comment-documented as "the readiness loop below
    /// consumes it" — but that branch returns **before** the loop, so it never
    /// reached it. The next connect then cancelled itself on its first pass and
    /// reported "Cancelled" for a press the student had made on a *different*
    /// attempt.
    ///
    /// This drives the exit that leaked rather than asserting on an empty flag:
    /// raise the cancellation, run the same consume-and-return the branch
    /// performs, and check that a *second* connect would not start cancelled. It
    /// fails against the old shape, where the branch returned without consuming.
    #[test]
    fn the_apply_cancel_exit_does_not_leak_into_the_next_connect() {
        CANCEL_CONNECT.store(true, Ordering::Release);

        // The REAL branch body, not a copy of it: `chrysalis_connect` calls exactly
        // this on `ApplyWait::Cancelled`. An earlier version of this test open-coded
        // the consume and therefore passed while the shipped branch leaked.
        let outcome = cancelled_outcome();
        assert!(!outcome.connected);
        assert_eq!(outcome.message, "Cancelled");

        // The next attempt's first observation inside the readiness loop.
        assert!(
            !take_cancellation(),
            "a cancellation consumed by one attempt must not cancel the next \
             attempt before it dials anything"
        );
    }

    /// A service operation in flight is not a usable service.
    ///
    /// This is the install-in-progress case: the service is `Ready` but an
    /// operation is mid-flight, so `service_usable` is false. Connecting then
    /// would race the operation, so the gate must hold.
    #[test]
    fn connect_is_refused_while_a_service_operation_is_in_flight() {
        let state = run_state(ServiceHealth::Ready, false, true);
        assert!(
            !connect_allowed(&state),
            "a service mid-operation must not be treated as usable"
        );
    }

    /// The refusal must name a route the student can actually take.
    ///
    /// Two independent things could make this useless: a message so terse it does
    /// not say what to do, or one that says "TUN" — our mechanism, not their
    /// problem. It must name the step that grants the privilege, and where to
    /// get the fix.
    ///
    /// It names the *permission prompt*, not an OS role. It used to say
    /// "administrator rights", which is a Windows and Linux concept: on macOS
    /// there is no way to "run Chrysalis as an administrator", so an instruction to
    /// do so is a dead end for a macOS student, and the wording varied by reader
    /// on a message that is identical everywhere.
    #[test]
    fn the_tun_refusal_is_actionable() {
        let text = TUN_UNAVAILABLE_MESSAGE;
        let lowered = text.to_lowercase();
        assert!(
            lowered.contains("permission") || lowered.contains("prompt"),
            "must name the step that grants the privilege, got {text:?}"
        );
        assert!(
            lowered.contains("settings") || lowered.contains("install"),
            "must say where the fix is, got {text:?}"
        );
        // The acronym specifically, as a word — not the substring, or "tunnel"
        // (which is the student-facing concept and belongs here) would match.
        assert!(
            !lowered.split(|c: char| !c.is_alphanumeric()).any(|word| word == "tun"),
            "must not name the TUN mechanism itself, got {text:?}"
        );
        // And it must still say what the thing they are getting *is*.
        assert!(
            lowered.contains("tunnel") || lowered.contains("vpn"),
            "must say what access they are getting, got {text:?}"
        );
    }

    /// The refusal must not send the student to a control that does not exist.
    ///
    /// It used to say "Install the service from Settings". On macOS there is no
    /// such control, and a student who followed that instruction found nothing to
    /// press — then had nowhere left to go, because the app never raised the
    /// install itself either. The message now points at the permission prompt
    /// that the app actually shows, which is the route that exists on every
    /// platform.
    ///
    /// Pinning the *approval* wording rather than a screen name is the point: a
    /// screen name is a claim about the UI that this file cannot check, which is
    /// exactly how the old sentence went stale without anyone noticing.
    #[test]
    fn the_tun_refusal_points_at_a_prompt_that_exists() {
        let lowered = TUN_UNAVAILABLE_MESSAGE.to_lowercase();
        assert!(
            lowered.contains("prompt") || lowered.contains("permission"),
            "must name the permission step the app raises, got {TUN_UNAVAILABLE_MESSAGE:?}"
        );
        assert!(
            !lowered.contains("from settings"),
            "must not direct the student to a Settings control that is not rendered, \
             got {TUN_UNAVAILABLE_MESSAGE:?}"
        );
        // And it must not name an OS role or an OS action: the same sentence is
        // shown on every platform, and "run as administrator" does not exist on
        // macOS. See the test above for why this is a rule and not a preference.
        assert!(
            !lowered.contains("administrator") && !lowered.contains("mac"),
            "must not name an OS role or platform, got {TUN_UNAVAILABLE_MESSAGE:?}"
        );
    }

    /// User-facing messages must not carry collapsed or doubled whitespace.
    ///
    /// A literal run of spaces inside a `format!` string is invisible in review
    /// and reaches the student verbatim. This happened: the no-tier-config
    /// message shipped with 22 spaces mid-sentence — a manual re-wrap whose
    /// newline was replaced rather than removed — and nothing caught it, because
    /// no test looked at a message's *whitespace*, only at whether it mentioned
    /// the right words.
    ///
    /// Checked over the whole file rather than one constant, so a new message
    /// cannot reintroduce the class. Two spaces are allowed where they are
    /// conventional (after a sentence-ending period), which is why the rule is
    /// "no run of 3+", not "no double space".
    #[test]
    fn user_facing_messages_have_no_collapsed_whitespace() {
        let source = include_str!("chrysalis.rs");
        let mut offenders = Vec::new();
        for (index, line) in source.lines().enumerate() {
            // Only string literals that are messages, not code or docs.
            let trimmed = line.trim_start();
            if trimmed.starts_with("///") || trimmed.starts_with("//") {
                continue;
            }
            let Some(start) = line.find('"') else { continue };
            let rest = &line[start + 1..];
            let Some(end) = rest.find('"') else { continue };
            let literal = &rest[..end];
            // The needle is built at runtime so this test's own source cannot
            // match it. A literal `"   "` here would make the test fail on
            // itself — which is exactly what happened on the first run, and is
            // a reminder that a self-scanning check must not contain its own
            // pattern.
            let needle = " ".repeat(3);
            if literal.contains(needle.as_str()) {
                offenders.push(format!("line {}: {:?}", index + 1, literal));
            }
        }
        assert!(
            offenders.is_empty(),
            "these message literals contain a run of 3 or more spaces \
             (a collapsed quote or a lost newline):\n{}",
            offenders.join("\n")
        );
    }

    /// An unactivated device has an UNKNOWN subscription, never a lapsed one.
    ///
    /// This is the fresh-install case. `chrysalis_expires_at` is empty because no
    /// hub has ever spoken to this device; if that were classified as lapsed,
    /// the Account screen would tell a brand-new student their subscription had
    /// expired before they had activated anything.
    #[test]
    fn an_unactivated_device_has_an_unknown_subscription() {
        assert!(matches!(
            classify_subscription(false, None, None, false),
            SubscriptionStatus::Unknown
        ));
        // Even with a date present — a damaged record — activation wins, because
        // an expiry without an entitlement describes nothing.
        assert!(matches!(
            classify_subscription(false, Some("2030-01-01 00:00:00.000Z"), None, false),
            SubscriptionStatus::Unknown
        ));
    }

    /// A refusal is reported ahead of Unknown, and carries the hub's reason.
    ///
    /// This is the state a student lands in after a background heartbeat is
    /// refused: the entitlement is gone, so there is no subscription left to
    /// describe, and reporting that as UNKNOWN would be true and useless — it
    /// looks identical to a fresh install and explains nothing. The reason is the
    /// actionable part, and it must survive verbatim because the hub's wording is
    /// an instruction ("contact your middleman"), not a description.
    #[test]
    fn a_refused_device_is_told_why_it_was_refused() {
        match classify_subscription(false, None, Some("Account suspended — contact your middleman"), false) {
            SubscriptionStatus::Refused { reason } => {
                assert_eq!(reason, "Account suspended — contact your middleman");
            }
            other => panic!("a recorded refusal must be reported as Refused, got {other:?}"),
        }
    }

    /// The refusal must win over an unactivated device's UNKNOWN, or it can
    /// never be seen: a refusal always clears the code, so the unactivated branch
    /// is the one a refused device lands in.
    #[test]
    fn a_refusal_is_reachable_which_is_why_it_is_checked_first() {
        assert!(matches!(
            classify_subscription(false, None, Some("Code expired"), false),
            SubscriptionStatus::Refused { .. }
        ));
    }

    /// A blank or whitespace reason is not a reason. Treating one as truthy would
    /// render an empty explanation, which is worse than the honest UNKNOWN.
    #[test]
    fn a_blank_refusal_reason_falls_back_to_unknown() {
        for blank in ["", "   ", "\n"] {
            assert!(
                matches!(
                    classify_subscription(false, None, Some(blank), false),
                    SubscriptionStatus::Unknown
                ),
                "a blank reason ({blank:?}) must not produce a Refused state"
            );
        }
    }

    /// An entitled device is not refused, whatever an old reason says.
    ///
    /// The refusal is cleared on activation, but this pins the invariant at the
    /// classifier too: a student who renewed must never be told their code was
    /// refused.
    #[test]
    fn an_activated_device_is_never_refused() {
        assert!(matches!(
            classify_subscription(true, Some("2030-01-01 00:00:00.000Z"), Some("Code expired"), false),
            SubscriptionStatus::Active { .. }
        ));
    }

    /// An activated device with no recorded date also reports UNKNOWN.
    ///    /// Happens with a hub that predates the heartbeat field, and with codes that
    /// have no expiry set at all. Neither is the student's fault and neither
    /// should render as an expiry.
    #[test]
    fn a_missing_date_on_an_activated_device_is_unknown() {
        assert!(matches!(
            classify_subscription(true, None, None, false),
            SubscriptionStatus::Unknown
        ));
        assert!(matches!(
            classify_subscription(true, Some(""), None, false),
            SubscriptionStatus::Unknown
        ));
        assert!(matches!(
            classify_subscription(true, Some("garbage"), None, false),
            SubscriptionStatus::Unknown
        ));
    }

    /// A hub that HAS answered — and says there is no date — means NEVER.
    ///
    /// R5's client half. The console calls an empty expiry "Never"; the client
    /// must say the same rather than "your end date is not available yet", which
    /// a confirmed absence makes false forever. The cases that must NOT become
    /// Never are asserted alongside: an unactivated device (no entitlement to
    /// describe) and a garbled non-empty date (not the same statement as none).
    #[test]
    fn a_hub_confirmed_absence_of_a_date_is_never_expiring() {
        assert!(
            matches!(classify_subscription(true, None, None, true), SubscriptionStatus::Never),
            "an activated code whose hub reports no expiry does not expire"
        );
        assert!(
            matches!(
                classify_subscription(true, Some("\t"), None, true),
                SubscriptionStatus::Never
            ),
            "a blank date from a capable hub is an absence, not an unreadable value"
        );
        assert!(
            matches!(
                classify_subscription(true, Some("garbage"), None, true),
                SubscriptionStatus::Unknown
            ),
            "an unparseable date must not be reported as 'never expires'"
        );
        assert!(
            matches!(
                classify_subscription(false, None, None, true),
                SubscriptionStatus::Unknown
            ),
            "an unactivated device has no subscription to call never-expiring"
        );
    }

    /// A past date on an activated device is LAPSED, and says so.
    #[test]
    fn a_past_date_is_reported_as_lapsed() {
        assert!(matches!(
            classify_subscription(true, Some("2020-01-01 00:00:00.000Z"), None, false),
            SubscriptionStatus::Lapsed
        ));
    }

    /// A future date is ACTIVE, and its urgency follows the warning window.
    ///
    /// The `urgent` flag is what the UI colours on, so it must agree with the
    /// one threshold constant rather than a second copy of the number.
    #[test]
    fn a_future_date_is_active_with_the_right_urgency() {
        let far = chrono::Utc::now() + chrono::Duration::days(60);
        let far_text = far.format("%Y-%m-%d %H:%M:%S%.fZ").to_string();
        match classify_subscription(true, Some(&far_text), None, false) {
            SubscriptionStatus::Active {
                days_remaining,
                urgent,
                expires_at,
            } => {
                assert!(days_remaining > crate::chrysalis::expiry::EXPIRY_WARNING_DAYS);
                assert!(!urgent, "60 days out must not be urgent");
                // The exact string the hub sent, so the tooltip can show it.
                assert_eq!(expires_at, far_text);
            }
            other => panic!("expected Active, got {other:?}"),
        }
    }

    /// Inside the warning window, `urgent` is set.
    #[test]
    fn a_soon_expiry_is_marked_urgent() {
        let soon = chrono::Utc::now() + chrono::Duration::days(2);
        let text = soon.format("%Y-%m-%d %H:%M:%S%.fZ").to_string();
        match classify_subscription(true, Some(&text), None, false) {
            SubscriptionStatus::Active { urgent, .. } => assert!(urgent, "two days from expiry must be urgent"),
            other => panic!("expected Active, got {other:?}"),
        }
    }

    /// A lapsed subscription must REFUSE a connect. This is the gate that stops
    /// the reported bug at its source: an expired code sat in local storage and
    /// the client happily started a tunnel with it.
    #[test]
    fn a_lapsed_subscription_refuses_a_connect() {
        assert!(
            !subscription_allows_connect(Some("2020-01-01 00:00:00.000Z")),
            "an expired code must not be allowed to connect"
        );
    }

    /// But a subscription we know nothing about must NOT refuse one.
    ///
    /// Every "no date" case is a valid reason to connect: a fresh install, a hub
    /// that predates the field, a code with no expiry set. Refusing on a guess
    /// would end subscriptions that are perfectly fine — the failure is silent
    /// and the student did nothing wrong.
    #[test]
    fn an_unknown_or_future_expiry_allows_a_connect() {
        assert!(
            subscription_allows_connect(None),
            "no stored date must not block a connect"
        );
        assert!(
            subscription_allows_connect(Some("")),
            "a blank date must not block a connect"
        );
        assert!(
            subscription_allows_connect(Some("not a date")),
            "an unparseable date must not block a connect"
        );

        let future = (chrono::Utc::now() + chrono::Duration::days(30))
            .format("%Y-%m-%d %H:%M:%S%.fZ")
            .to_string();
        assert!(
            subscription_allows_connect(Some(&future)),
            "a future expiry must allow a connect"
        );
    }

    /// The gate and the display must agree about what "lapsed" means, or the
    /// screen could show "expires in 3 days" while the button silently refuses.
    #[test]
    fn the_gate_and_the_display_agree_on_lapsed() {
        let past = "2020-01-01 00:00:00.000Z";
        assert!(matches!(
            classify_subscription(true, Some(past), None, false),
            SubscriptionStatus::Lapsed
        ));
        assert!(!subscription_allows_connect(Some(past)));
    }

    /// The serialized shape is what the frontend actually reads, so it is part
    /// of the contract — not an implementation detail.
    ///
    /// This pins the failure mode directly: serde's `rename_all` on an enum
    /// renames variants, NOT the fields inside struct variants, so without
    /// `rename_all_fields` the payload carried `days_remaining`/`expires_at`
    /// while `src/services/chrysalis.ts` reads `daysRemaining`/`expiresAt`. The row
    /// then rendered "{{count}} days" with an empty count (or nothing), and the
    /// expiry was reported as simply not working — with the Rust tests all green,
    /// because none of them looked at the bytes.
    /// The UDP status reaches the frontend with the same shape as its siblings.
    ///
    /// `rename_all = "camelCase"` renames VARIANTS, not their fields — so without
    /// `rename_all_fields` the `Configured { port }` arm would emit `kind` +
    /// `port` while every sibling emits camelCase inner keys. That is not
    /// cosmetic: the TypeScript interface is written against the siblings'
    /// convention, and a field that silently does not appear there is a value the
    /// UI reads as `undefined` — the same class as the `uot_port` mismatch that
    /// killed UoT fleet-wide.
    #[test]
    fn the_udp_wire_shape_matches_its_siblings() {
        let configured = serde_json::to_value(UdpStatus::Configured { port: 8447 }).expect("UdpStatus must serialize");
        assert_eq!(
            configured.get("kind").and_then(serde_json::Value::as_str),
            Some("configured")
        );
        assert_eq!(configured.get("port").and_then(serde_json::Value::as_u64), Some(8447));

        let none = serde_json::to_value(UdpStatus::None).expect("UdpStatus must serialize");
        assert_eq!(none.get("kind").and_then(serde_json::Value::as_str), Some("none"));

        let unusable = serde_json::to_value(UdpStatus::Unusable {
            reason: "no endpoint".to_owned(),
        })
        .expect("UdpStatus must serialize");
        assert!(
            unusable.get("reason").is_some(),
            "the frontend reads `reason`; got {unusable}"
        );
    }

    #[test]
    fn the_active_wire_shape_is_camel_case() {
        let value = serde_json::to_value(SubscriptionStatus::Active {
            days_remaining: 12,
            urgent: true,
            expires_at: "2030-09-19 00:00:00.000Z".to_owned(),
        })
        .expect("SubscriptionStatus must serialize");

        assert_eq!(value.get("state").and_then(serde_json::Value::as_str), Some("active"));
        assert!(
            value.get("daysRemaining").is_some(),
            "the frontend reads `daysRemaining`; got {value}"
        );
        assert!(
            value.get("expiresAt").is_some(),
            "the frontend reads `expiresAt`; got {value}"
        );
        assert!(
            value.get("days_remaining").is_none() && value.get("expires_at").is_none(),
            "snake_case field names must not reach the wire; got {value}"
        );
    }

    /// The refused variant carries its `reason` under the same rule.
    #[test]
    fn the_refused_wire_shape_is_camel_case() {
        let value = serde_json::to_value(SubscriptionStatus::Refused {
            reason: "Code suspended".to_owned(),
        })
        .expect("SubscriptionStatus must serialize");

        assert_eq!(value.get("state").and_then(serde_json::Value::as_str), Some("refused"));
        assert!(
            value.get("reason").is_some(),
            "`reason` is a single word and must survive; got {value}"
        );
    }

    /// A paying tier reports `Unlimited`, and that must never look like a
    /// metered zero.
    ///
    /// The whole point of the two variants is that "no allowance applies" cannot
    /// be confused with "an allowance you have used none of" — the first must
    /// render no bar and throttle nothing, the second must render a bar at 0%.
    /// Collapsing them is how a paying student gets a free-tier banner.
    #[test]
    fn no_allowance_classifies_as_unlimited_not_metered() {
        let usage = crate::chrysalis::usage::Usage::default();
        let value = serde_json::to_value(classify_allowance(&usage, None, 0)).expect("AllowanceStatus must serialize");
        assert_eq!(
            value.get("state").and_then(serde_json::Value::as_str),
            Some("unlimited"),
            "a missing allowance must serialize as unlimited; got {value}"
        );
    }

    /// A metered tier carries the four fields the bar needs, in camelCase.
    #[test]
    fn a_metered_allowance_carries_the_bar_fields() {
        let mb: u64 = 1024 * 1024;
        let usage = crate::chrysalis::usage::Usage {
            used_bytes: 0,
            window_start_ms: 1,
            warned: false,
        };
        let value = serde_json::to_value(classify_allowance(&usage, Some(5 * mb), 1_000))
            .expect("AllowanceStatus must serialize");

        assert_eq!(value.get("state").and_then(serde_json::Value::as_str), Some("metered"));
        // The frontend reads these by name; a snake_case slip reads `undefined`.
        for key in ["usedBytes", "allowanceBytes", "percent", "warning", "throttled"] {
            assert!(
                value.get(key).is_some(),
                "the metered payload must carry `{key}`; got {value}"
            );
        }
    }

    /// The three classification boundaries reach the frontend intact: a full
    /// allowance under the line, the warning at it, and the throttle past it.
    #[test]
    fn the_allowance_boundaries_reach_the_wire() {
        let mb: u64 = 1024 * 1024;
        let allowance = 100 * mb;
        let at = |bytes: u64| {
            let usage = crate::chrysalis::usage::Usage {
                used_bytes: bytes,
                window_start_ms: 1,
                warned: false,
            };
            match classify_allowance(&usage, Some(allowance), 1_000) {
                AllowanceStatus::Metered { warning, throttled, .. } => (warning, throttled),
                AllowanceStatus::Unlimited => panic!("a metered tier must not be unlimited"),
            }
        };

        assert_eq!(at(0), (false, false), "a fresh window is not a warning");
        assert_eq!(at(79 * mb), (false, false), "under the line");
        assert_eq!(at(80 * mb), (true, false), "the warning line itself warns");
        assert_eq!(at(99 * mb), (true, false), "under the allowance still warns");
        assert_eq!(at(100 * mb), (false, true), "the allowance itself throttles");
        assert_eq!(at(200 * mb), (false, true), "over the allowance throttles");
    }

    /// The three sign-out outcomes reach the frontend under the names
    /// `services/chrysalis.generated.ts` declares.
    ///
    /// This is the `uot_port` class of defect, caught one layer in: the generated
    /// TypeScript used to LOWER-CASE each variant while serde camel-cased it, so
    /// `HubOutcome` would have serialised as `notConfirmed` and been compared
    /// against `'notconfirmed'` in the UI. Every branch would have fallen through
    /// and every student would have been shown the same (wrong) sentence. This
    /// test pins the Rust side; `gen-ts-contract.py` was fixed to match it, and
    /// `--check` fails if the generated file drifts.
    #[test]
    fn each_hub_outcome_reaches_the_wire_as_camel_case() {
        for (outcome, expected) in [
            (HubOutcome::Released, "released"),
            (HubOutcome::NothingToRelease, "nothingToRelease"),
            (HubOutcome::NotConfirmed, "notConfirmed"),
        ] {
            let value = serde_json::to_value(outcome).expect("HubOutcome must serialize");
            assert_eq!(
                value.get("kind").and_then(serde_json::Value::as_str),
                Some(expected),
                "the frontend switches on this exact string; got {value}"
            );
        }
    }

    /// The sign-out result carries both facts the UI renders separately.
    ///
    /// `signedOut` and `hub` are not redundant: the first says this device forgot
    /// the key, the second says whether the hub was told. A result that dropped
    /// either would force the UI to infer one from the other, which is how a
    /// student on a dead network gets told their key was released.
    #[test]
    fn the_sign_out_result_carries_both_facts() {
        let value = serde_json::to_value(SignOutResult {
            signed_out: true,
            hub: HubOutcome::NotConfirmed,
        })
        .expect("SignOutResult must serialize");

        assert_eq!(
            value.get("signedOut").and_then(serde_json::Value::as_bool),
            Some(true),
            "the frontend reads `signedOut`; got {value}"
        );
        assert!(value.get("hub").is_some(), "the frontend reads `hub`; got {value}");
        assert!(
            value.get("signed_out").is_none(),
            "snake_case must not reach the wire; got {value}"
        );
    }
}
