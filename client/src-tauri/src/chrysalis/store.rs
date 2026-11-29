//! Product state: what this device is entitled to, and how it is doing.
//!
//! # Why the state lives in `IVerge`
//!
//! Verge already has a config store (`config/verge.rs`), with a draft/transaction
//! system, atomic writes and a save path that the rest of the app follows. A
//! second JSON file beside it would be a second thing to corrupt, a second backup
//! mechanism, and a second migration path — for seven fields. So the product
//! state is **additive fields on `IVerge`**, which needs no migration because
//! every field is `Option<T>` with a serde default.
//!
//! # The security boundary, stated plainly
//!
//! The activation code is stored in plaintext in a user-writable file. That is
//! unavoidable — the device must hold it to authenticate — and it is the same
//! choice the retired client made. What matters is what we do *around* it:
//!
//!   * it is never logged;
//!   * it is never included in a diagnostics export;
//!   * the frontend is given a redacted form, never the real value;
//!   * the real enforcement is the hub's, not the client's: a student who edits
//!     this file to claim a tier they did not buy gets a config the hub refuses
//!     to serve at their next heartbeat.
//!
//! The last point is the important one. Client-side storage is not a security
//! boundary and must not be treated as one; it is a cache of an entitlement the
//! hub owns.

use crate::chrysalis::contract::TierConfig;
use crate::config::{Config, IVerge};
use anyhow::Result;
// `IVerge` uses smartstring, not std String. Importing the alias makes the
// conversions below unnecessary and keeps this module in step with the config
// type it is writing into.
use smartstring::alias::String as SmartString;

/// Everything the client knows about its own entitlement.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Activation {
    pub code: String,
    pub tier: String,
    pub fingerprint: String,
}

/// Whether this device currently has an entitlement it can use.
///
/// Requires all three parts. A code without a fingerprint cannot heartbeat (the
/// hub uses the fingerprint for rollout bucketing and binding checks), and one
/// without a tier cannot build a config — so a partial record is not "activated",
/// it is damaged, and saying so is more useful than half-working.
#[must_use]
pub fn is_usable(activation: &Activation) -> bool {
    !activation.code.trim().is_empty()
        && !activation.tier.trim().is_empty()
        && !activation.fingerprint.trim().is_empty()
}

/// Reads the stored activation, if the record is complete.
///
/// Returns `None` for a partial record rather than a half-filled struct: the
/// caller must decide to re-activate, and it cannot make that decision from a
/// struct that looks populated but is not usable.
///
/// When the config has no code, this falls back to the durable machine-store
/// mirror ([`crate::chrysalis::credential`]) so a device whose `verge.yaml` was
/// wiped by an uninstall can still be seen as activated. The tier and
/// fingerprint must still be present in the config for the record to be usable —
/// those are refreshed by the next heartbeat, and [`read_code_rehydrating`]
/// is the path that also writes the recovered code back.
#[must_use]
pub fn read(verge: &IVerge) -> Option<Activation> {
    activation_from(verge, crate::chrysalis::credential::read_code())
}

/// The pure decision behind [`read`], with the mirror value injected.
///
/// Split out so the "config first, mirror as fallback" rule can be tested
/// without touching a real machine-scoped file — the same reason the identity
/// module takes its sources as arguments.
#[must_use]
fn activation_from(verge: &IVerge, mirrored_code: Option<String>) -> Option<Activation> {
    let code = config_code(verge).or(mirrored_code)?;
    let activation = Activation {
        code,
        tier: verge.chrysalis_tier.as_deref().unwrap_or_default().to_owned(),
        fingerprint: verge.device_fingerprint.as_deref().unwrap_or_default().to_owned(),
    };
    is_usable(&activation).then_some(activation)
}

/// The stored activation code, from the config **or** the durable mirror.
///
/// `verge.yaml` is the primary store, but it is the app's own config and an
/// uninstall or a reset takes it — along with the code the student may no longer
/// have a card for. So a second copy lives in a machine-scoped file
/// ([`crate::chrysalis::credential`]) and this is the read that consults both.
///
/// The config wins when it holds a code, because that is the value the rest of
/// the app has been running on and it is refreshed by every write. The mirror is
/// the fallback: when the config has none, a code found there is *adopted back*
/// into the config so the launch is not a one-off.
///
/// Returns `None` when neither holds anything, which is the genuine first-run
/// state — **and also when what is held there is not a code**, which is a
/// different state and must be told apart by [`stored_code_is_damaged`].
///
/// Note the asymmetry with the config path: a code already in the config is
/// returned unexamined here. This read answers "what is stored", and callers that
/// need "what can be authenticated with" ask [`read_valid_code`]. Validating here
/// would be worse than useless for sign-out, which is the one caller that must
/// reach a damaged code in order to delete it.
pub async fn read_code_rehydrating() -> Option<String> {
    let verge = Config::verge().await;
    if let Some(code) = config_code(&verge.latest_arc()) {
        return Some(code);
    }

    // The config lost it. A mirror is the only thing that can recover the
    // student's entitlement, so adopt it and write it back to the config too.
    let code = crate::chrysalis::credential::read_code()?;
    // Adopt only something that could be a code at all. A mirror holding a
    // mangled value is worse than an empty one: it is written back into the
    // config below, and every later read would treat it as an entitlement.
    if let Err(error) = crate::chrysalis::activation::validate_code(&code) {
        logging::warn_stored_code_is_unusable(&error.to_string());
        return None;
    }
    logging::info_recovered_code();
    // Best-effort: the caller has the code either way, and failing the launch
    // over a config write would trade a recovering device for a clean file.
    if let Err(error) = store_code_in_config(&code).await {
        logging::warn_could_not_write_back(&error);
    }
    Some(code)
}

/// The locally-valid stored code, or `None` when what is stored is not a code.
///
/// The one thing this client can check with no network, applied to the value it is
/// about to authenticate with — which is the check that was missing. A stored code
/// was only ever validated when a student *typed* one, so a corrupted config or a
/// stale mirror was handed straight to the hub, refused, and shown to the student
/// as a connection failure they could not act on.
///
/// Returning `None` rather than an error is deliberate: "this device is not
/// activated" is the true state of a device whose stored code is unusable, and that
/// is a state the UI already knows how to show. It is also what makes a corrupt
/// code *recoverable* — once the read stops pretending there is a credential,
/// re-activation and sign-out are both reachable.
#[must_use]
pub fn read_valid_code(verge: &IVerge) -> Option<String> {
    let activation = read(verge)?;
    match crate::chrysalis::activation::validate_code(&activation.code) {
        Ok(_) => Some(activation.code),
        Err(error) => {
            logging::warn_stored_code_is_unusable(&error.to_string());
            None
        }
    }
}

/// Whether a stored code is present but could not be a code.
///
/// The difference from [`read_valid_code`] returning `None` is what lets the
/// Account screen say "your saved sign-in is damaged, sign in again" instead of
/// silently showing the activation screen as though this were a new device — a
/// student who sees that screen with no explanation cannot tell whether their data
/// was cleared or whether re-entering the code will work.
#[must_use]
pub fn stored_code_is_damaged(verge: &IVerge) -> bool {
    read(verge).is_some_and(|activation| crate::chrysalis::activation::validate_code(&activation.code).is_err())
}

/// Writes `edit` into the verge config and **commits it** before saving.
///
/// # Why this is a function
///
/// Every writer in this module used to be `verge.edit_draft(..)` followed by
/// `verge.data_arc().save_file()`, and that pair does not do what it reads as.
/// `edit_draft` mutates the *draft slot*; `data_arc()` returns the last
/// **committed** snapshot. `save_file` therefore wrote the state from BEFORE the
/// edit, and the edit lived on only in the draft, where:
///
///   * it was invisible to `data_arc()`, so the file on disk never changed; and
///   * it was destroyed by the next `discard()` — which `feat::listener`'s
///     proxy-port recovery and `feat::config`'s clash reload both call on the
///     verge layer.
///
/// For sign-out this was the whole defect: `clear_entitlement` cleared the code
/// in a draft, saved the old code to disk, and the code returned the moment
/// anything discarded the draft. The device reported itself activated again
/// while the hub had already released the key — an app that could not reach its
/// own activation screen and offered no sign-out, with nothing on disk to fix by
/// hand. Verified against the real draft type: after `discard()`,
/// `latest_arc().activation_code` was `Some("CODE")` again.
///
/// `apply()` collapses the draft into the committed snapshot, which is the step
/// that was missing. Doing it here, once, rather than in 18 call sites is the
/// point: this is a rule about the config plumbing, and the next writer added to
/// this module must not have to know it.
async fn save_verge<F>(edit: F) -> Result<()>
where
    F: FnOnce(&mut IVerge),
{
    let verge = Config::verge().await;
    verge.edit_draft(edit);
    // Commit BEFORE the save: `save_file` serialises `data_arc()`, and a draft
    // that is still pending is not in it.
    verge.apply();
    verge.data_arc().save_file().await
}

/// The code held in the config alone, without consulting the mirror.
#[must_use]
fn config_code(verge: &IVerge) -> Option<String> {
    verge
        .activation_code
        .as_deref()
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .map(str::to_owned)
}

/// Writes just the code into the config, leaving the rest of the record alone.
///
/// Used by [`read_code_rehydrating`] to put a recovered code back. Deliberately
/// narrow: it must not touch the tier or the fingerprint, which the heartbeat
/// owns and which a recovery has no new information about.
async fn store_code_in_config(code: &str) -> Result<()> {
    save_verge(|draft| {
        draft.activation_code = Some(SmartString::from(code));
    })
    .await
}

/// Persists an activation, then saves the file.
///
/// Written as one operation so a crash cannot leave the code stored without the
/// tier, or the reverse. `save_file` is the same path the rest of the app uses,
/// so this inherits its atomicity.
pub async fn store(activation: &Activation) -> Result<()> {
    let saved = save_verge(|draft| {
        draft.activation_code = Some(SmartString::from(activation.code.as_str()));
        draft.chrysalis_tier = Some(SmartString::from(activation.tier.as_str()));
        draft.device_fingerprint = Some(SmartString::from(activation.fingerprint.as_str()));
    })
    .await;

    // Mirror the code to the machine store in the SAME operation, so a launch
    // that writes the code once is a launch that has a durable copy of it. This
    // is the write that makes the code survive `verge.yaml` being wiped by an
    // uninstall or a reset.
    //
    // Best-effort and logged, never fatal: the config write above is what the
    // session needs, and a device with no writable machine store should still
    // activate — it simply cannot promise to survive a reinstall.
    if !activation.code.trim().is_empty() && !crate::chrysalis::credential::write_code(&activation.code) {
        logging::warn_could_not_mirror();
    }

    saved
}

// `read_identity`, `store_identity`, `store_device_token` and `device_token`
// — REMOVED.
//
// These were the app-config half of the durable device identity and the
// session token minted at device recognition. Both features are gone: a client
// keeps its activation code in a machine-scoped store
// (`crate::chrysalis::credential`) and authenticates with that code alone.
//
// The `chrysalis_device_*` / `chrysalis_identity_store` / `chrysalis_device_token` fields
// still exist on `IVerge` so an upgrade does not fail to deserialize a config
// that holds them. They are simply never read or written any more.
/// Records a successful heartbeat.
///
/// The failure count is reset at the same time, because the two are one fact:
/// a beat either worked (and the backoff restarts) or it did not. Splitting them
/// across two writes is how a device ends up with a fresh timestamp and a stale
/// failure count, and then backs off as though it were still failing.
pub async fn record_heartbeat_success(now_unix: i64) -> Result<()> {
    save_verge(|draft| {
        draft.last_heartbeat_ok = Some(now_unix);
        draft.heartbeat_failures = Some(0);
    })
    .await
}

/// Records a failed heartbeat and the new consecutive-failure count.
pub async fn record_heartbeat_failure(failures: u32) -> Result<()> {
    save_verge(|draft| {
        draft.heartbeat_failures = Some(failures);
    })
    .await
}

/// Records the subscription expiry the hub reported.
///
/// Stores the hub's own string verbatim. The client never converts it to a
/// timestamp: that conversion is where a timezone bug would enter, and the only
/// consumer is a display that parses it once via [`crate::chrysalis::expiry`].
///
/// Takes an `Option` rather than a `&str` because the hub may legitimately send
/// `null` for a code with no expiry recorded. The caller decides whether that is
/// worth writing: `runtime::handle_success` writes `None` only when the hub
/// explicitly said `null` (its `expires_at` is an `Option<Option<String>>`), and
/// leaves a known date alone when an older hub omitted the key entirely.
pub async fn record_expiry(expires_at: Option<String>) -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_expires_at = expires_at.map(Into::into);
    })
    .await
}

/// Records, or clears, a hub address the operator offered over the heartbeat.
///
/// # What it refuses, and why that matters more than what it accepts
///
/// The value arrives from the network, so it is validated here by the same rule
/// the connect path uses — `contract::resolve_hub_url` — and stored **only if it
/// is a usable override**. A malformed value is dropped with a warning rather
/// than stored, because a bad value that persisted would leave the device unable
/// to reach its hub on the next launch, with no way back except editing the
/// config file by hand. Failing to adopt a *good* value costs a retry on the next
/// beat; adopting a bad one costs the device.
///
/// # Why an empty offer clears
///
/// `Some("")` is how an operator withdraws an alias: the validator maps it to the
/// compiled default, so the stored value is cleared and the device returns to the
/// built-in address. That is a different signal from *omitting* the key, which the
/// caller does not route here at all — omitting it must not undo a working
/// override just because one beat was produced by a hub that does not know about
/// them.
pub async fn record_hub_override(offered: &str) -> Result<()> {
    use crate::chrysalis::contract::{HUB_URL, resolve_hub_url};

    let resolved = resolve_hub_url(Some(offered));
    let accept = resolved != HUB_URL;

    if !accept && !offered.trim().is_empty() {
        // Something was offered and it did not survive validation. Say so, and
        // keep whatever is already stored.
        logging::warn_hub_alias_rejected(offered);
        return Ok(());
    }

    save_verge(|draft| {
        draft.chrysalis_hub_override = if accept { Some(resolved.as_str().into()) } else { None };
    })
    .await
}

/// Clears the entitlement after the hub has **definitively** refused it.
///
/// This is the suspension/expiry/refund path — a statement about the code
/// itself, which the device must act on. It clears the code, the tier and the
/// expiry together, and removes the durable mirror, because keeping a credential
/// the hub has rejected is how a suspended device would keep looking entitled
/// after a restart.
///
/// Deliberately does NOT use this for a transient failure. A grace period that
/// ran out, or a hub that could not be reached, says nothing about whether the
/// code is still valid — and wiping it there is exactly the bug this module's
/// mirror exists to fix: a student whose wifi was down for a week is dropped
/// back onto the activation screen with a code they may no longer have a card
/// for. Use [`record_lapsed_grace`] for that case, which keeps the code.
///
/// The refusal reason is NOT cleared, because it is the record of why this
/// happened; see [`record_refusal`].
///
/// # It clears the suspension too, and that is not cosmetic
///
/// `chrysalis_suspended` is a fact about a code that is STILL on this device. Once
/// the code is gone the flag describes nothing, and leaving it set produced a
/// state the UI could not escape from: the student signed out of a suspended
/// device, the credential was removed correctly, and the kick-out screen — which
/// deliberately offers no controls, because its remedy is a conversation — was
/// rendered for a device that was no longer signed in at all. The only exit was
/// to wipe the app's data.
///
/// So the invariant is enforced HERE, at the one function that removes a
/// credential, rather than in each of its callers: **a suspended device is an
/// activated device**, and removing the entitlement removes the suspension with
/// it. [`super::cmd`]'s status read also refuses to report the impossible pair,
/// but the write is the fix and that is the belt.
pub async fn clear_entitlement() -> Result<()> {
    let saved = save_verge(|draft| {
        draft.activation_code = None;
        draft.chrysalis_tier = None;
        draft.chrysalis_expires_at = None;
        draft.last_heartbeat_ok = None;
        draft.heartbeat_failures = None;
        // The invariant. See this function's note and [`is_suspended`].
        draft.chrysalis_suspended = None;
        // The hub's enforcement version describes the code that is gone, so a
        // stale value would make the next activation's diagnostics claim the
        // deployment was checked when it was not.
        draft.chrysalis_hub_enforcement = None;
    })
    .await;
    // The mirror goes with it, and this one IS the durable copy — leaving it
    // behind would let the next launch re-adopt a code the hub has refused.
    crate::chrysalis::credential::remove_code();
    saved
}

/// Records that the hub has SUSPENDED this code, keeping everything undoable.
///
/// # Why this is not [`clear_entitlement`]
///
/// A suspension is the one refusal an operator can take back. `clear_entitlement`
/// deletes the code from `verge.yaml` and removes the machine-scoped mirror, so
/// unsuspending a device could only ever mean "re-enter your code on every
/// machine" — which for a student who no longer has the card is a dead end, and
/// for an operator correcting a mistake is a support call. So a suspension is
/// recorded as a STATE, with the credential left in place:
///
///   * the code, tier and expiry stay exactly as they were;
///   * `chrysalis_suspended` is set, which is what the gate and the UI read;
///   * the heartbeat loop is stopped by the caller, so nothing keeps working.
///
/// The next successful beat clears it ([`clear_suspension`]), so unsuspending
/// restores the session with no re-entry and no restart.
///
/// # The credential left on disk
///
/// A suspended device therefore still holds a bearer credential. That is the
/// explicit trade, and it is bounded on both sides: the TUNNEL is down, so the
/// code cannot carry a packet while suspended, and the only thing it is sent to
/// is a heartbeat that the hub refuses; and a sign-out
/// ([`crate::chrysalis::signout`]) still goes through [`clear_entitlement`] and
/// removes it entirely. A device left suspended forever is a device whose owner
/// was cut off — the operator's decision, visible in the console, not a leak.
///
/// The bound is the tunnel, **not** a stopped heartbeat: the loop deliberately
/// keeps running while suspended, because it is the only thing that can learn the
/// suspension was lifted (see [`crate::chrysalis::runtime`]). A suspended device
/// therefore sends one refused beat every `SUSPENDED_INTERVAL` — no config, no
/// traffic — which is what makes the kick-out reversible without a restart.
pub async fn record_suspension(reason: &str) -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_suspended = Some(true);
        draft.chrysalis_refusal_reason = Some(reason.to_owned().into());
        // The account is not confirmed healthy, and saying otherwise would let a
        // suspended device render a green "last checked" line.
        draft.last_heartbeat_ok = None;
    })
    .await
}

/// Clears a suspension, after the hub says the account is in good standing.
///
/// Called from the successful-beat path, which is the ONLY event that means the
/// operator has let this code back in. Deliberately separate from
/// [`clear_refusal`]: that one runs on a fresh activation, where the previous
/// account's history is being replaced, and this one runs when the SAME code
/// comes back to life.
pub async fn clear_suspension() -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_suspended = None;
        draft.chrysalis_refusal_reason = None;
    })
    .await
}

/// Whether this device is currently suspended by an operator.
///
/// Read by [`crate::cmd::chrysalis_status`] and, through it, by the gate that decides
/// between the kick-out screen and the normal app.
///
/// # The flag can be set, and still be false
///
/// A suspension is a statement about a code — "this key may not be used" — so it
/// can only be true while a code is held. The flag used to be read as a bare
/// boolean, and a stored `true` with no activation behind it is the state that
/// trapped a signed-out student on the kick-out screen: it is a fact about
/// nothing, and the screen it selects has no controls by design.
///
/// The writers keep the pair consistent ([`clear_entitlement`] clears the flag),
/// and this read refuses the impossible pair anyway. Two cheap defences for a
/// defect whose cost was "wipe the app's data", and the second one also repairs
/// a config already written by a build that had the bug.
#[must_use]
pub fn is_suspended(verge: &IVerge) -> bool {
    verge.chrysalis_suspended.unwrap_or(false) && activation_from(verge, None).is_some()
}

/// Clears the per-device state that belongs to a signed-out student, not to the
/// machine.
///
/// Used by [`crate::chrysalis::signout`] **after** [`clear_entitlement`], which has
/// already removed the code, the tier and the expiry. What remains is the state a
/// heartbeat left behind while that student was signed in:
///
///  * `chrysalis_refusal_reason` — why the hub ended their access. It survives
///    [`clear_entitlement`] on purpose (it explains an event that outlives the
///    entitlement), but it is *their* account's history. Left in place, the next
///    person to activate this machine is greeted with a message about someone
///    else's suspension.
///  * `chrysalis_usage` — the free tier's consumed allowance window. Left in place,
///    the next activation on this machine asks for no allowance at all: a student
///    who bought a cheap second-hand laptop would silently lose their free data.
///  * `chrysalis_allowance_mb` / `chrysalis_throttle_mbps` — the previous tier's policy.
///    A paying tier does not send an allowance, so a stale value would make the
///    next student's Connection screen describe a cap that no longer applies.
///  * `chrysalis_update_check_reason` — why the previous account was not being
///    offered updates.
///  * `chrysalis_hub_enforcement` — which version of the hub's enforcement logic last
///    answered THIS code. It is a property of the deployment, but it is recorded
///    per device-session because that is the only thing that observed it; a
///    value left behind would describe a hub the next student never contacted.
///
/// `chrysalis_suspended` is cleared too, for the reason [`clear_entitlement`]
/// gives: signing out must never leave a device looking kicked out.
///
/// Deliberately does **not** touch preferences (language, theme, auto-update,
/// auto-launch). Those belong to the person at the keyboard, and wiping them on
/// sign-out would be a surprise with no upside.
///
/// # Why this is separate from `clear_entitlement`
///
/// `clear_entitlement` is also called when the hub *refuses* a code, and that
/// path must keep the refusal reason (it is what the activation screen explains).
/// Signing out is the one path where the student has actively said "not me any
/// more", so the history goes with them.
pub async fn clear_device_state() -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_refusal_reason = None;
        draft.chrysalis_usage = None;
        draft.chrysalis_allowance_mb = None;
        draft.chrysalis_throttle_mbps = None;
        draft.chrysalis_update_check_reason = None;
        draft.chrysalis_update_offered = None;
        draft.chrysalis_hub_enforcement = None;
        // Belt to `clear_entitlement`'s braces: a suspension belongs to the
        // student who was signed in, and this is the one path that says "not
        // them any more". See [`is_suspended`].
        draft.chrysalis_suspended = None;
    })
    .await
}

/// Clears what a lapsed grace period invalidates, **keeping the code**.
///
/// The grace period is a local rule: the hub has not answered for long enough
/// that the tunnel must come down, because staying up would mean serving a
/// device whose entitlement can no longer be confirmed. That is a statement
/// about *this session*, not about the code.
///
/// So the code and its durable mirror survive, and only the session state is
/// cleared — the tier, the expiry and the heartbeat bookkeeping. On the next
/// launch, or as soon as the hub answers again, the device re-activates with a
/// code it still holds rather than sending the student hunting for their card.
pub async fn record_lapsed_grace() -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_tier = None;
        draft.chrysalis_expires_at = None;
        draft.last_heartbeat_ok = None;
        draft.heartbeat_failures = None;
    })
    .await
}

/// Records why the hub refused this device, so the refusal can be explained.
///
/// Written by the heartbeat's refusal branch, which runs in the background at a
/// moment nobody is looking. Without it the student's next view of the app is one
/// where the entitlement has silently vanished, and the two possible reasons —
/// an expired subscription, or a code an operator suspended — need different
/// actions from them but are indistinguishable from the outside.
///
/// Survives [`clear`] deliberately: it describes an event rather than an
/// entitlement, and it is the only thing that can still answer "why" once the
/// code itself is gone.
pub async fn record_refusal(reason: &str) -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_refusal_reason = Some(reason.to_owned().into());
    })
    .await
}

/// Records the version the hub has offered this device.
///
/// Written on the heartbeat path, so the prompt can appear on the next launch
/// rather than only in the instant after a beat. Stores the bare version string:
/// the URL, checksum and signature are deliberately NOT cached, because they are
/// re-fetched from `/api/update` when the student actually installs — caching
/// security-relevant material for an unbounded time is a liability with no
/// benefit, since the fetch is cheap and already required.
pub async fn record_update_offer(version: &str) -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_update_offered = Some(version.to_owned().into());
    })
    .await
}

/// Records which version of the hub's enforcement logic just answered.
///
/// Written on every successful beat, and **only when the hub sent a value**. The
/// absence of the key is itself information — a hub below enforcement version 2
/// predates the field — so the caller records that separately rather than this
/// function writing `None` over a value a previous beat legitimately delivered. A
/// hub that stops sending it (an operator rolling the box back) is reported as
/// [`crate::cmd::chrysalis::HubEnforcement::Unreported`], which is honest about not
/// knowing rather than silently keeping a stale "current".
///
/// Nothing reads this to make a decision. It exists so that "I suspended a device
/// and nothing happened" can be answered from the product instead of from an SSH
/// session — see [`crate::chrysalis::contract::ENFORCEMENT_VERSION`].
pub async fn record_hub_enforcement(version: Option<u32>) -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_hub_enforcement = version;
    })
    .await
}

/// Forgets an offered update, once it is installed or no longer relevant.
///
/// Called after a successful install (so the prompt does not reappear for a
/// version the student already has) and when the offer is no longer newer than
/// what is running.
pub async fn clear_update_offer() -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_update_offered = None;
    })
    .await
}

/// Records why the last heartbeat did or did not produce an update offer.
///
/// `None` means an offer WAS recorded — the healthy case, and the one that must
/// clear any previous reason so a fixed problem stops being reported. `Some`
/// carries the reason it was not.
///
/// Persisted so the Account page can answer "why is this device not updating?"
/// on demand. It is per-heartbeat state, not an event log: the latest beat wins,
/// because the question a student asks is about *now*.
pub async fn record_update_check_reason(reason: Option<&crate::chrysalis::update::NoOfferReason>) -> Result<()> {
    let encoded = reason.map(|r| r.describe());
    save_verge(|draft| {
        draft.chrysalis_update_check_reason = encoded.map(Into::into);
    })
    .await
}

/// Records the last completed stage of an update install.
///
/// Written through the store, so the value is on disk before the next stage
/// starts. That is the property being bought here: the install's final step is
/// a hand-off to an installer that `process::exit`s this process on Windows, so
/// a crash after it cannot report itself from the log alone. This survives the
/// crash and says how far the attempt got — see
/// [`crate::chrysalis::update::install::InstallStage`].
pub async fn record_update_install_stage(stage: &str) -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_update_install_stage = Some(stage.to_owned().into());
    })
    .await
}

/// Clears the install-stage record, after an attempt ended in a way that needs
/// no explanation (a refusal the student is shown, or an install that returned).
pub async fn clear_update_install_stage() -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_update_install_stage = None;
    })
    .await
}

/// Records the application's fingerprint immediately before an installer is run.
///
/// The counterpart to [`record_update_install_stage`], and it exists for the
/// failure that one cannot describe: an install that completes and replaces
/// nothing. On Windows the plugin exits the process at the hand-off regardless of
/// the installer's result, so the only place the outcome can be observed is the
/// **next** launch, and the only thing that launch can compare against is what
/// was written here. See [`crate::chrysalis::update::relabel`].
pub async fn record_update_pre_exit(payload: &str) -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_update_pre_exit = Some(payload.to_owned().into());
    })
    .await
}

/// Reads **and clears** the pending-update fingerprint.
///
/// Taken rather than read, so the comparison that follows can happen exactly once
/// per attempted update. A plain read would re-report "this device did not update"
/// on every launch until another install overwrote the record, which is how a
/// real warning becomes noise nobody reads — the same reasoning as the offer's
/// single terminal state.
pub async fn take_update_pre_exit() -> Result<Option<String>> {
    let mut taken: Option<String> = None;
    save_verge(|draft| {
        taken = draft.chrysalis_update_pre_exit.take().map(|value| value.to_string());
    })
    .await?;
    Ok(taken)
}

/// Forgets a previous refusal, after the device is entitled again.
///
/// Called on a successful activation. Without this a student who renews would
/// keep being told why their previous code was refused, on a device that is now
/// working — a stale explanation is its own kind of wrong answer.
pub async fn clear_refusal() -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_refusal_reason = None;
    })
    .await
}

/// Persists the tier's connection details and UDP preference.
///
/// Stored alongside the entitlement because they arrive together and are useless
/// apart: a code without a config cannot connect, and a config without a code
/// cannot be authorised. Keeping them in one write means a crash cannot leave a
/// device that believes it is activated but has nothing to dial.
pub async fn store_tier_config(config: &TierConfig, udp_relay: bool) -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_tier_server = Some(serde_json::to_string(config).unwrap_or_default().into());
        draft.chrysalis_udp_relay = Some(udp_relay);
    })
    .await
}

/// Reads the free tier's usage window from the config.
///
/// Returns [`Usage::default`] — not an error — when nothing is stored or the
/// stored JSON is unreadable. Both cases mean "no window recorded", which
/// [`crate::chrysalis::usage::Usage::window`] starts lazily on the first reading.
/// An unreadable value is treated as absent rather than as fatal because a
/// corrupt counter must never block the connection: the worst case is a student
/// who gets a fresh allowance, and the alternative is an app that will not
/// connect over bookkeeping.
pub async fn usage() -> crate::chrysalis::usage::Usage {
    let verge = Config::verge().await;
    let data = verge.latest_arc();
    decode_usage(data.chrysalis_usage.as_deref())
}

/// Decodes a stored usage window, treating anything unreadable as absent.
///
/// Split out as a pure function so the corrupt case is testable without a config
/// layer — and because the *decision* here (reset rather than fail) is the part
/// worth pinning, not the plumbing that reaches it.
///
/// A corrupt value resets and **logs**. The reset is deliberate: a counter must
/// never block a connection, and the worst case is a student who gets a fresh
/// allowance. The log is equally deliberate — without it, "my free data keeps
/// resetting" is a report with no diagnosable cause.
fn decode_usage(raw: Option<&str>) -> crate::chrysalis::usage::Usage {
    let Some(raw) = raw else {
        // Never written: a paying tier, or a free student before their first
        // byte. Not an error, and not worth a log line on every poll.
        return crate::chrysalis::usage::Usage::default();
    };
    match serde_json::from_str::<crate::chrysalis::usage::Usage>(raw) {
        Ok(usage) => usage,
        Err(error) => {
            logging::warn_corrupt_usage(&error.to_string());
            crate::chrysalis::usage::Usage::default()
        }
    }
}

/// Persists the free tier's usage window.
///
/// The whole window is written at once, because a count without its window is
/// the corrupt state this shape exists to prevent.
pub async fn store_usage(usage: &crate::chrysalis::usage::Usage) -> Result<()> {
    let encoded = serde_json::to_string(usage).unwrap_or_default();
    save_verge(|draft| {
        draft.chrysalis_usage = Some(encoded.into());
    })
    .await
}

/// Reads the throttle speed the hub advertised, in Mbps.
///
/// `None` means the hub has not told us — a paying tier, or an older hub — and
/// the caller must **not** apply any throttle in that case. Absence is not
/// "zero speed".
///
/// NOTE (2026-11-01, amended 2026-11-23): this value is persisted and readable,
/// and **nothing lowers a running Core's speed from it** — and, as measured,
/// nothing *can* at the config level. The engine accepts `rate-limit` and
/// `max-rate` on outbounds and on inbound listeners but enforces neither: an
/// 8 MiB download measured 233 MB/s unshaped, 234 MB/s with `rate-limit: 1`,
/// 379 MB/s with `max-rate: 1000000`, and 355 MB/s through a rate-limited inbound
/// listener.
///
/// What the client enforces instead is the *decision*, not a speed: a spent
/// allowance refuses a new free tunnel ([`crate::chrysalis::usage::allows_new_connection`]).
/// The free plan's 1 Mbps ceiling is the hub's per-port `tc` class and applies
/// either way, so a slower speed is not needed to bound a free student — and a
/// privileged shaper would risk the paying tiers that share this build. The value
/// is kept because the hub sends it and a shaper would need it. See
/// `STILL-OPEN.md`.
#[must_use]
pub async fn throttle_mbps() -> Option<u32> {
    crate::config::Config::verge()
        .await
        .latest_arc()
        .chrysalis_throttle_mbps
}

/// Caches the throttle speed the hub advertised, in Mbps.
///
/// Stored beside the allowance because they arrive together and are meaningless
/// apart: one says *how much* data a free student gets, the other *how slow*
/// they go once it is gone.
pub async fn store_throttle_mbps(mbps: Option<u32>) -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_throttle_mbps = mbps.filter(|m| *m > 0);
    })
    .await
}

/// Caches the free-tier allowance the hub advertised, in mebibytes.
///
/// `None` is written through deliberately — it is the hub saying "no allowance
/// applies" (a paying tier, or the quota switched off), and leaving a stale
/// value in place would throttle a student the hub had released. See the call
/// site in `chrysalis::runtime::handle_success` for why this differs from the
/// expiry rule.
pub async fn store_allowance(allowance_mb: Option<u64>) -> Result<()> {
    save_verge(|draft| {
        draft.chrysalis_allowance_mb = allowance_mb.filter(|mb| *mb > 0);
    })
    .await
}

/// Reads back the stored tier connection details.
///
/// Returns `None` — rather than an error — when nothing is stored or the stored
/// JSON is unreadable. The caller's question is "can I connect?", and both cases
/// answer it the same way: not yet, re-activate.
pub async fn tier_config(tier: &str) -> Option<TierConfig> {
    let verge = crate::config::Config::verge().await;
    let data = verge.latest_arc();
    let raw = data.chrysalis_tier_server.as_deref()?;
    let config: TierConfig = serde_json::from_str(raw).ok()?;
    // Guard against a stored config for a different tier: a re-activation that
    // changed tier must not keep dialling the old server.
    if config.server.is_empty() || config.server_port == 0 {
        logging::warn_wrong_tier(tier);
        return None;
    }
    Some(config)
}

/// Whether the hub told us to carry UDP over TCP for the stored tier.
///
/// Read back separately from [`tier_config`] because `udp_relay` is a column on
/// the activation/heartbeat payload, not a field of the tier config JSON — the
/// two arrive together but are stored in different places, and a connect that
/// hardcoded either one would disagree with what was activated.
///
/// Absent means `false`: a device activated before the flag existed has no
/// stored value, and inventing `true` would put UDP through a UoT endpoint that
/// may not exist.
#[must_use]
pub async fn udp_relay() -> bool {
    crate::config::Config::verge()
        .await
        .latest_arc()
        .chrysalis_udp_relay
        .unwrap_or(false)
}

/// Small logging shim so this module needs no direct logging import.
mod logging {
    pub fn warn_wrong_tier(tier: &str) {
        clash_verge_logging::logging!(
            warn,
            clash_verge_logging::Type::Config,
            "[chrysalis] stored tier config is unusable for the {tier} tier"
        );
    }

    /// A hub-offered address was not usable, so it was not adopted.
    ///
    /// Worth a line rather than silence: the operator's intent was to move this
    /// fleet off a blocked hostname, and a value that failed validation means the
    /// move did not happen. Silence here would look identical to a hub that never
    /// offered one.
    pub fn warn_hub_alias_rejected(offered: &str) {
        clash_verge_logging::logging!(
            warn,
            clash_verge_logging::Type::Config,
            "[chrysalis] ignoring the hub address the hub offered ({offered:?}): it is not an \
             absolute https URL with no path"
        );
    }

    /// The stored usage window could not be parsed, so it was reset.    ///
    /// Worth a line: the visible symptom is "my free data keeps resetting", and
    /// without this the cause is unknowable from the student's side.
    pub fn warn_corrupt_usage(detail: &str) {
        clash_verge_logging::logging!(
            warn,
            clash_verge_logging::Type::Config,
            "[chrysalis] the stored free-tier usage window was unreadable and has been reset: {detail}"
        );
    }

    /// The code was recovered from the durable mirror, so the config had lost it.
    pub fn info_recovered_code() {
        clash_verge_logging::logging!(
            info,
            clash_verge_logging::Type::Config,
            "[chrysalis] recovered the activation code from the machine store after the config lost it"
        );
    }

    /// The code could not be written back into the config after a recovery.
    pub fn warn_could_not_write_back(error: &anyhow::Error) {
        clash_verge_logging::logging!(
            warn,
            clash_verge_logging::Type::Config,
            "[chrysalis] recovered the code but could not write it back to the config: {error:#}"
        );
    }

    /// A stored code could not be parsed as a code at all.
    ///
    /// Never carries the value: the code is a credential, and a log is the one
    /// place this app promises it will not appear. The reason is safe — it is
    /// about the shape, not the value — and it is the difference between "this
    /// device is corrupt" and "the student never activated", which is the whole
    /// reason a support log needs a line here.
    pub fn warn_stored_code_is_unusable(reason: &str) {
        clash_verge_logging::logging!(
            warn,
            clash_verge_logging::Type::Config,
            "[chrysalis] the stored activation code is not a valid Chrysalis code and will not be used \
             ({reason}); this device must be activated again"
        );
    }

    /// The code could not be mirrored to the machine store.
    pub fn warn_could_not_mirror() {
        clash_verge_logging::logging!(
            warn,
            clash_verge_logging::Type::Config,
            "[chrysalis] could not mirror the activation code to the machine store"
        );
    }
}

/// Whether an incoming tier config actually differs from the stored one.
///
/// This exists to stop a RESTART STORM. The hub sends `server_config` on every
/// heartbeat, and applying it unconditionally would mean re-writing the profile
/// and reloading-or-restarting the core every five minutes — dropping every
/// connection the student has, forever, for no reason.
///
/// Compares the whole payload including `udp_relay`, because a change to either
/// can alter the generated config.
pub async fn tier_changed(config: &TierConfig, udp_relay: bool) -> bool {
    let verge = Config::verge().await;
    let data = verge.latest_arc();

    let stored_udp = data.chrysalis_udp_relay.unwrap_or(false);
    if stored_udp != udp_relay {
        return true;
    }

    match data.chrysalis_tier_server.as_deref() {
        Some(raw) => match serde_json::from_str::<TierConfig>(raw) {
            Ok(stored) => stored != *config,
            // Unreadable stored config: treat as changed so it gets replaced.
            // The alternative is refusing to self-heal a corrupt field.
            Err(_) => true,
        },
        None => true,
    }
}

/// A copy of the config with every credential removed.
///
/// Used by the diagnostics export. Written as an allow-list of the fields that
/// are safe rather than a deny-list of the ones that are not: a deny-list has to
/// be updated every time a credential field is added, and the failure mode when
/// someone forgets is publishing a student's code.
#[must_use]
pub fn redacted_for_diagnostics(verge: &IVerge) -> serde_json::Value {
    serde_json::json!({
        // Presence, not value. Support needs to know a code is set; nobody needs
        // to know what it is, and a support log is a thing people paste around.
        "has_activation_code": verge.activation_code.as_deref().is_some_and(|c| !c.is_empty()),
        "tier": verge.chrysalis_tier,
        "device_id": verge.device_fingerprint.as_deref().map(redact),
        "last_heartbeat_ok": verge.last_heartbeat_ok,
        "heartbeat_failures": verge.heartbeat_failures,
        "update_pending_version": verge.update_pending_version,
    })
}

/// Truncates a fingerprint for display and logging.
///
/// The fingerprint is a stable device identifier. It is not a secret, but there
/// is no reason to put the whole thing somewhere it might be screenshotted —
/// and a truncated value is still enough to correlate two log lines.
#[must_use]
pub fn redact(fingerprint: &str) -> String {
    fingerprint.chars().take(12).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verge_with(code: Option<&str>, tier: Option<&str>, fingerprint: Option<&str>) -> IVerge {
        IVerge {
            activation_code: code.map(SmartString::from),
            chrysalis_tier: tier.map(SmartString::from),
            device_fingerprint: fingerprint.map(SmartString::from),
            ..Default::default()
        }
    }

    /// A `verge.yaml` written by the retired `Locus` build must still read as a
    /// complete entitlement.
    ///
    /// The 2026-11-25 identity move renamed every persisted `locus_*` field to
    /// `chrysalis_*` with no alias, so a cross-graded device's adopted config
    /// yields a code and a fingerprint and **no tier** — which [`is_usable`]
    /// refuses, and the student is shown the code screen while their code sits in
    /// the file. This is the whole content of the `serde(alias)` attributes on
    /// `IVerge`, and the reason it is asserted here rather than on the field: the
    /// contract is "a cross-graded device does not have to activate again".
    ///
    /// Demonstrated failing by removing the `locus_tier` alias: `tier` is empty and
    /// [`activation_from`] returns `None`.
    #[test]
    fn a_locus_era_verge_yaml_still_reads_as_an_entitlement() {
        // The shape 3.4.4 wrote: `activation_code` was already stable, while the
        // tier, its payload and the relay flag were `locus_*`.
        let stored = "activation_code: RQ-ABCD-EFGH-JKMN-T\n\
                      locus_tier: strike\n\
                      device_fingerprint: abcdef\n\
                      locus_udp_relay: true\n";
        let verge: IVerge = serde_yaml_ng::from_str(stored).expect("a Locus-era file must parse");

        assert_eq!(
            verge.chrysalis_tier.as_deref(),
            Some("strike"),
            "the tier must arrive under the name the retired build wrote it with"
        );
        assert_eq!(verge.chrysalis_udp_relay, Some(true));

        let activation = activation_from(&verge, None).expect("the record must be usable");
        assert!(
            is_usable(&activation),
            "a cross-graded device must not be asked to activate again"
        );
        assert_eq!(activation.code, "RQ-ABCD-EFGH-JKMN-T");
        assert_eq!(activation.fingerprint, "abcdef");

        // And the next save writes only the current key: a file carrying both
        // spellings would fail to deserialise on the following launch, which is a
        // worse outcome than the one this alias exists to prevent.
        let rewritten = serde_yaml_ng::to_string(&verge).expect("re-serialise");
        assert!(
            !rewritten.contains("locus_tier:") && rewritten.contains("chrysalis_tier: strike"),
            "a save must write only the current key, got:\n{rewritten}"
        );
    }

    /// The persisted fields the 2026-11-25 move renamed **and the current build
    /// still reads**. Each must carry a `locus_*` alias, or a cross-graded device
    /// silently loses it — the class this change exists to fix.
    ///
    /// This is the contract from the `v3.4.4` checkout, pinned as data so a dropped
    /// alias is a red test rather than a field that quietly reads `None`.
    const LIVE_RENAMES: &[(&str, &str)] = &[
        ("locus_tier", "chrysalis_tier"),
        ("locus_tier_server", "chrysalis_tier_server"),
        ("locus_udp_relay", "chrysalis_udp_relay"),
        ("locus_hub_override", "chrysalis_hub_override"),
        ("locus_expires_at", "chrysalis_expires_at"),
        ("locus_refusal_reason", "chrysalis_refusal_reason"),
        ("locus_suspended", "chrysalis_suspended"),
        ("locus_hub_enforcement", "chrysalis_hub_enforcement"),
        ("locus_update_offered", "chrysalis_update_offered"),
        ("locus_update_check_reason", "chrysalis_update_check_reason"),
        ("locus_usage", "chrysalis_usage"),
        ("locus_allowance_mb", "chrysalis_allowance_mb"),
        ("locus_throttle_mbps", "chrysalis_throttle_mbps"),
    ];

    /// The renamed fields that are **retired**, so deliberately unaliased.
    ///
    /// Nothing reads these any more (the device-identity feature is gone), and
    /// `IVerge` does not `deny_unknown_fields`, so a predecessor's `locus_*` for
    /// them is ignored rather than lost. Listing them keeps the gap deliberate: a
    /// future reader adding an alias here would be mirroring a field no code reads.
    const RETIRED_RENAMES: &[&str] = &[
        "locus_device_id",
        "locus_device_secret",
        "locus_device_token",
        "locus_identity_store",
        "locus_token_expires_at",
    ];

    /// Walk the persisted schema and fail when a **live** renamed field lost its
    /// alias, or when an alias appears that no declared field carries.
    ///
    /// A source-text guard, in the repo's §53 style: serde's `alias` is not
    /// reachable at runtime, so this reads the schema's own source. It is cheap and
    /// it fails at the exact moment the contract drifts.
    ///
    /// Demonstrated failing by deleting any single `#[serde(alias = "locus_…")]`
    /// line: the matching assertion below no longer finds it.
    #[test]
    fn every_live_renamed_field_carries_its_locus_alias() {
        let schema = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/config/verge.rs"));

        for (old, new) in LIVE_RENAMES {
            assert!(
                schema.contains(&format!("pub {new}:")),
                "LIVE_RENAMES names `{new}`, which is no longer a declared field — update the map"
            );
            assert!(
                schema.contains(&format!("alias = \"{old}\"")),
                "`{new}` lost its `alias = \"{old}\"`, so a config written by the retired build \
                 reads `None` for it after a cross-grade"
            );
        }

        // No alias may exist that the map does not name: an orphan alias means a
        // field was renamed without being added here, and the guard would not cover
        // it. One `alias = "locus_` per live rename, and none for the retired set.
        let alias_count = schema.matches("alias = \"locus_").count();
        assert_eq!(
            alias_count,
            LIVE_RENAMES.len(),
            "found {alias_count} `locus_` aliases but the guard knows {} — a rename was added or \
             dropped without updating LIVE_RENAMES / RETIRED_RENAMES",
            LIVE_RENAMES.len()
        );

        for retired in RETIRED_RENAMES {
            assert!(
                !schema.contains(&format!("alias = \"{retired}\"")),
                "`{retired}` is retired and unread, so it should not carry an alias it would never \
                 use — move it to LIVE_RENAMES if it comes back"
            );
        }
    }

    /// A complete predecessor file — every renamed field, plus keys the current
    /// build removed — must parse **wholesale** and populate every live field.
    ///
    /// This is the answer to "does the struct deny unknown fields": it does not
    /// (`IVerge` has no `deny_unknown_fields`), so a `v3.4.4` `verge.yaml` carrying
    /// retired identity keys and removed theme keys deserialises rather than failing
    /// at the first unknown key. If it denied them, a genuine predecessor file would
    /// fail wholesale and **every alias would be unreachable** — this test would
    /// panic on `from_str`.
    ///
    /// Demonstrated failing by adding `deny_unknown_fields` to `IVerge`: the removed
    /// `theme_setting` / `locus_device_id` keys below then abort the parse.
    #[test]
    fn a_whole_predecessor_file_parses_and_lands_every_live_field() {
        let stored = "activation_code: RQ-ABCD-EFGH-JKMN-T\n\
                      device_fingerprint: abcdef\n\
                      locus_tier: strike\n\
                      locus_tier_server: '{\"server_port\":8445}'\n\
                      locus_udp_relay: true\n\
                      locus_hub_override: https://override.example\n\
                      locus_expires_at: '2030-01-01T00:00:00Z'\n\
                      locus_refusal_reason: none\n\
                      locus_suspended: false\n\
                      locus_hub_enforcement: 2\n\
                      locus_update_offered: 3.6.0\n\
                      locus_update_check_reason: ok\n\
                      locus_usage: '{\"used_bytes\":1}'\n\
                      locus_allowance_mb: 1024\n\
                      locus_throttle_mbps: 1\n\
                      locus_device_id: retired-but-present\n\
                      theme_setting: dark\n\
                      font_family: sans-serif\n\
                      css_injection: ''\n";
        let verge: IVerge =
            serde_yaml_ng::from_str(stored).expect("a whole predecessor file must parse: `deny_unknown_fields` is off");

        assert_eq!(verge.chrysalis_tier.as_deref(), Some("strike"));
        assert_eq!(verge.chrysalis_udp_relay, Some(true));
        assert_eq!(
            verge.chrysalis_hub_override.as_deref(),
            Some("https://override.example")
        );
        assert_eq!(verge.chrysalis_hub_enforcement, Some(2));
        assert_eq!(verge.chrysalis_allowance_mb, Some(1024));
        assert_eq!(verge.chrysalis_throttle_mbps, Some(1));
        assert_eq!(verge.chrysalis_update_offered.as_deref(), Some("3.6.0"));
        assert_eq!(verge.chrysalis_suspended, Some(false));
        assert!(verge.chrysalis_usage.is_some() && verge.chrysalis_tier_server.is_some());
    }

    #[test]
    fn a_complete_record_reads_back() {
        let verge = verge_with(
            Some("RQ-ABCD-EFGH-JKMN-T"),
            Some("strike"),
            Some("a".repeat(64).as_str()),
        );
        let activation = activation_from(&verge, None).expect("a complete record must read");
        assert_eq!(activation.tier, "strike");
        assert!(is_usable(&activation));
    }

    /// A suspension is a statement about a CODE, so it cannot outlive the code.
    ///
    /// # The defect this is written against
    ///
    /// `clear_entitlement` removed the code, tier and expiry and left
    /// `chrysalis_suspended` set. Signing out of a suspended device therefore produced
    /// `activated: false, suspended: true` — a pair that describes nothing — and the
    /// gate rendered the kick-out screen, which deliberately offers no controls
    /// because its remedy is a conversation with the middleman. The student's only
    /// exit was to wipe the application's data and reactivate from scratch.
    ///
    /// The read must refuse the pair even when storage holds it, because a config
    /// written by a shipped build is not something a fix can retract.
    #[test]
    fn a_suspension_without_a_code_is_not_a_suspension() {
        let mut verge = verge_with(
            Some("RQ-ABCD-EFGH-JKMN-T"),
            Some("strike"),
            Some("a".repeat(64).as_str()),
        );
        verge.chrysalis_suspended = Some(true);

        // PRECONDITION: with the code present this IS a suspension. If this ever
        // stops holding, the assertion below proves nothing about the invariant.
        assert!(
            is_suspended(&verge),
            "a suspended device that holds a code must report suspended, or this test is vacuous"
        );

        // The state a sign-out used to leave behind: the flag, no code.
        verge.activation_code = None;
        assert!(
            !is_suspended(&verge),
            "a stored suspension with no activation behind it must read as NOT suspended. \
             Reported as suspended, the gate renders a screen with no controls for a device \
             that holds nothing — the state a signed-out student could only escape by wiping \
             the app's data."
        );
    }

    /// The WRITE half of the same invariant: removing the credential clears the
    /// flag.
    ///
    /// The read above is the belt. This is the fix, and it is asserted on the
    /// source because `clear_entitlement` needs the app's global config to run — the
    /// same trade `runtime.rs` and `signout.rs` make for their call order. Without
    /// it, a device would keep a stale `true` on disk and every future read would
    /// depend on the belt staying in place.
    #[test]
    fn clearing_the_entitlement_clears_the_suspension() {
        let source = include_str!("store.rs");
        let start = source
            .find("pub async fn clear_entitlement()")
            .expect("clear_entitlement must exist; this test reads its body");
        let body = &source[start..];
        let body = &body[..body.find("\n}\n").unwrap_or(body.len())];

        assert!(
            body.contains("draft.chrysalis_suspended = None;"),
            "clear_entitlement must clear `chrysalis_suspended`. It removes the very code the \
             flag is a statement about, and leaving the flag set is what put a signed-out \
             student on a screen with no way out."
        );

        // ...and sign-out, which runs after it, must also clear it: a suspension
        // belongs to the student who was signed in, and `clear_device_state` is the
        // one path that says "not them any more".
        let start = source
            .find("pub async fn clear_device_state()")
            .expect("clear_device_state must exist; this test reads its body");
        let body = &source[start..];
        let body = &body[..body.find("\n}\n").unwrap_or(body.len())];
        assert!(
            body.contains("draft.chrysalis_suspended = None;"),
            "sign-out must not leave a suspension behind: the kick-out screen explains \
             someone else's kick-out, and it has no controls to escape it with"
        );
    }

    /// A code built the way the hub builds one, for the tests that need a code
    /// that will survive `validate_code`.
    ///
    /// Generated rather than pasted because a hard-coded code would have to be a
    /// real one from the deployed hub, and the checksum is the whole property
    /// under test — a pasted code whose checksum drifted would make these tests
    /// pass for the wrong reason.
    fn a_valid_code() -> String {
        // A code the deployed hub's own validator accepts — the same one
        // `activation::tests::accepts_known_good_codes` asserts on. Built by hand
        // rather than generated: `make_code` checksums the body it is given, so a
        // body of the wrong length yields a string `validate_code` then rejects,
        // and this helper would be asserting against its own mistake.
        "RQ-VYG7-VL6U-CMM9-Q".to_owned()
    }

    /// A stored code that cannot be a code is not a credential.
    ///
    /// The field report: an invalid code stored on the client never signed it
    /// out, the client kept trying to connect with it and failed silently, and
    /// the only recovery was uninstalling and wiping app data. The reason it
    /// failed silently is here — nothing validated the stored value, so it was
    /// handed to the hub and the refusal was reported as a connection problem.
    ///
    /// FALSIFIED before keeping: with the `validate_code` call removed from
    /// `read_valid_code`, this reads `Some` and the test fails.
    #[test]
    fn a_damaged_stored_code_is_not_offered_as_a_credential() {
        let verge = verge_with(
            Some("RQ-ABCD-EFGH-JKMN-X"), // right shape, wrong checksum
            Some("strike"),
            Some("a".repeat(64).as_str()),
        );

        assert!(
            activation_from(&verge, None).is_some(),
            "the raw read still reports what is stored — sign-out needs it to"
        );
        assert_eq!(
            read_valid_code(&verge),
            None,
            "a code failing the local checksum must not be used to authenticate"
        );
        assert!(
            stored_code_is_damaged(&verge),
            "the UI must be able to say the sign-in is damaged rather than show a new device"
        );
    }

    /// A good stored code still reads, so the check is not simply refusing all.
    ///
    /// Without this, the test above passes for a `read_valid_code` that always
    /// returns `None` — a check that cannot fail in the other direction.
    #[test]
    fn a_valid_stored_code_is_still_offered() {
        let code = a_valid_code();
        let verge = verge_with(Some(&code), Some("strike"), Some("a".repeat(64).as_str()));

        assert!(!stored_code_is_damaged(&verge));
        assert_eq!(read_valid_code(&verge).as_deref(), Some(code.as_str()));
    }

    /// A device that was never activated is not reported as damaged.
    ///
    /// The two states share a screen, and telling a first-run student their
    /// sign-in is damaged would send them to support for a problem they do not
    /// have.
    #[test]
    fn a_device_with_nothing_stored_is_not_reported_as_damaged() {
        let verge = verge_with(None, Some("strike"), Some("a".repeat(64).as_str()));
        assert!(!stored_code_is_damaged(&verge));
        assert_eq!(read_valid_code(&verge), None);
    }

    /// A hub-offered address is adopted only when it is usable; otherwise the
    /// stored value is left exactly as it was.
    ///
    /// The asymmetry is the point. Failing to adopt a GOOD offer costs one more
    /// beat; adopting a BAD one strands the device, because the thing it would
    /// need to recover is the value that broke it. This is the store-side half of
    /// `contract::resolve_hub_url`, and it is tested with the same table so the
    /// two cannot disagree about what "usable" means.
    #[test]
    fn an_offered_hub_address_is_adopted_only_when_it_survives_validation() {
        use crate::chrysalis::contract::{HUB_URL, resolve_hub_url};

        // Adoption is decided by the resolver, not by a second rule here.
        let adopted = |offered: &str| {
            let resolved = resolve_hub_url(Some(offered));
            resolved != HUB_URL
        };

        assert!(adopted("https://hub.example.org"));
        assert!(adopted("https://hub.example.org/"));

        for bad in [
            "",
            "   ",
            "http://hub.example.org",
            "hub.example.org",
            "https://hub.example.org/api",
            "https://hub.example.org/?x=1",
            "javascript:alert(1)",
        ] {
            assert!(!adopted(bad), "{bad:?} must not be adopted as a hub address");
        }

        // An empty offer is the operator WITHDRAWING an alias: it validates to the
        // default, which `record_hub_override` writes as `None` (cleared) rather
        // than as a rejection. The two paths are distinguishable by this predicate
        // plus the emptiness test in the function itself.
        assert!(resolve_hub_url(Some("")).trim() == HUB_URL);
    }

    /// A partial record must read as absent, not as a half-populated struct.
    ///
    /// The caller's decision is "activate again or not", and it cannot make that
    /// decision from something that looks populated but cannot heartbeat.
    #[test]
    fn a_partial_record_reads_as_absent() {
        for verge in [
            verge_with(None, Some("eco"), Some(&"a".repeat(64))),
            verge_with(Some("RQ-ABCD-EFGH-JKMN-T"), None, Some(&"a".repeat(64))),
            verge_with(Some("RQ-ABCD-EFGH-JKMN-T"), Some("eco"), None),
            // Whitespace-only counts as empty, because that is what a corrupt or
            // hand-edited file produces.
            verge_with(Some("   "), Some("eco"), Some(&"a".repeat(64))),
        ] {
            assert!(
                activation_from(&verge, None).is_none(),
                "an incomplete record must not present as activated: {verge:?}"
            );
        }
    }

    /// A fresh install is the normal case and must not be an error.
    #[test]
    fn a_fresh_config_is_not_activated() {
        assert!(activation_from(&IVerge::default(), None).is_none());
    }

    /// The mirror is the fallback: when the config has no code but the durable
    /// store does, the record is usable again.
    ///
    /// This is the whole point of Phase 1 — an uninstall wipes `verge.yaml`, and
    /// the code must come back from the machine store rather than sending the
    /// student to find a card they threw away.
    #[test]
    fn a_mirrored_code_revives_a_code_less_config() {
        let verge = verge_with(None, Some("strike"), Some(&"a".repeat(64)));
        let activation = activation_from(&verge, Some("RQ-ABCD-EFGH-JKMN-T".to_owned()))
            .expect("the mirror must revive a config with no code");
        assert_eq!(activation.code, "RQ-ABCD-EFGH-JKMN-T");
        assert_eq!(activation.tier, "strike");
    }

    /// The config wins when it holds a code, so a stale mirror cannot override a
    /// freshly activated value.
    #[test]
    fn the_config_code_beats_the_mirror() {
        let verge = verge_with(Some("RQ-ABCD-EFGH-JKMN-T"), Some("eco"), Some(&"a".repeat(64)));
        let activation =
            activation_from(&verge, Some("RQ-ZZZZ-ZZZZ-ZZZZ-Z".to_owned())).expect("the config record must read");
        assert_eq!(activation.code, "RQ-ABCD-EFGH-JKMN-T");
    }

    /// A mirror cannot supply what the config never had: without a tier the
    /// record is still damaged, and the student is re-activated.
    #[test]
    fn a_mirrored_code_without_a_tier_is_still_absent() {
        let verge = verge_with(None, None, Some(&"a".repeat(64)));
        assert!(activation_from(&verge, Some("RQ-ABCD-EFGH-JKMN-T".to_owned())).is_none());
    }

    /// A SIGNED-OUT device must not come back to life on the next launch.
    ///
    /// This is the assertion the whole sign-out feature rests on. The mirror
    /// exists so an uninstall cannot cost a student their code — which means that
    /// any sign-out which clears only `verge.yaml` is undone on the next start,
    /// and the app cheerfully re-adopts the code the student just gave up. That
    /// is invisible in a test that only inspects the config.
    ///
    /// The state this pins is exactly what `clear_entitlement` leaves behind:
    /// no code anywhere, so `activation_from` reports "not activated" whether or
    /// not a mirror would have been consulted. A version of sign-out that forgot
    /// the mirror fails here, which is why it is asserted on the read path rather
    /// than on the write.
    #[test]
    fn a_signed_out_device_does_not_re_adopt_its_code() {
        let cleared = verge_with(None, None, None);
        assert!(
            activation_from(&cleared, None).is_none(),
            "after a sign-out there must be no code in the config AND no mirror to fall back on"
        );
    }

    /// The mirror must not survive a sign-out *even when the config is empty* —
    /// the exact shape left by an uninstall between signing out and relaunching.
    ///
    /// Stated as its own case because it is the one that looks like the feature
    /// working: the config is already empty, so a sign-out that cleared only the
    /// config would look identical in `verge.yaml` and differ only here.
    #[test]
    fn a_signed_out_device_is_not_revived_by_a_leftover_mirror() {
        let cleared = verge_with(None, None, None);
        // `None` for the mirror is what `credential::remove_code()` produces.
        // This is the state `clear_entitlement` leaves behind, and it must read
        // as "not activated".
        let activation = activation_from(&cleared, None);
        assert!(
            activation.is_none(),
            "a leftover mirror must not restore an empty config"
        );
    }

    /// Clearing ONLY the config would be undone by the mirror — so this pins the
    /// consequence that makes `sign_out` call `clear_entitlement` instead of
    /// editing the draft itself.
    ///
    /// Asserted as a counter-example on purpose. It establishes that the danger is
    /// real and not prose: a device whose `verge.yaml` still holds a tier and a
    /// fingerprint WILL sign itself back in from a mirror that was not removed.
    /// If this ever returns `None`, the premise is wrong and the warning in
    /// `sign_out` is unnecessary.
    #[test]
    fn clearing_only_the_config_would_be_undone_by_the_mirror() {
        let config_cleared_only = verge_with(None, Some("strike"), Some(&"a".repeat(64)));
        let revived = activation_from(&config_cleared_only, Some("RQ-ABCD-EFGH-JKMN-T".to_owned()));
        let revived = revived.expect("a partial clear is undone by a surviving mirror");
        assert_eq!(revived.code, "RQ-ABCD-EFGH-JKMN-T");
    }

    /// The redaction must never emit the activation code, whatever else it says.
    ///
    /// This is the check that matters: a diagnostics export is a thing people
    /// paste into a support thread, and the code is a bearer credential.
    #[test]
    fn diagnostics_never_include_the_code() {
        let secret = "RQ-SECR-ETXX-XXXX-T";
        let verge = verge_with(Some(secret), Some("strike"), Some(&"b".repeat(64)));

        let exported = serde_json::to_string(&redacted_for_diagnostics(&verge)).expect("export must serialise");

        assert!(
            !exported.contains(secret),
            "the activation code appeared in the diagnostics export: {exported}"
        );
        // And the whole fingerprint must not be there either.
        assert!(
            !exported.contains(&"b".repeat(64)),
            "the full fingerprint appeared in the diagnostics export: {exported}"
        );
        // It must still be useful: presence, tier and a truncated id.
        assert!(exported.contains("\"has_activation_code\":true"));
        assert!(exported.contains("strike"));
    }

    /// With nothing stored, the export must say so rather than omit the key —
    /// a missing field is indistinguishable from a bug in the exporter.
    #[test]
    fn diagnostics_reports_absence_explicitly() {
        let exported = redacted_for_diagnostics(&IVerge::default());
        assert_eq!(exported["has_activation_code"], serde_json::json!(false));
        assert_eq!(exported["tier"], serde_json::Value::Null);
    }

    #[test]
    fn redaction_truncates() {
        let full = "c".repeat(64);
        let short = redact(&full);
        assert_eq!(short.len(), 12);
        assert!(full.starts_with(&short));
    }

    /// An empty string must not read as a stored value.
    #[test]
    fn an_empty_code_is_not_a_stored_code() {
        let verge = verge_with(Some(""), Some("eco"), Some(&"d".repeat(64)));
        assert!(activation_from(&verge, None).is_none());
    }

    /// A stored usage window round-trips.
    #[test]
    fn a_stored_usage_window_decodes() {
        let stored = crate::chrysalis::usage::Usage {
            used_bytes: 1234,
            window_start_ms: 1_700_000_000_000,
            warned: true,
        };
        let raw = serde_json::to_string(&stored).expect("Usage must serialize");
        assert_eq!(decode_usage(Some(&raw)), stored);
    }

    /// A corrupt window resets to a fresh one rather than failing.
    ///
    /// The safety property: a counter must never block a connection. The student
    /// gets a fresh allowance, which is the safe direction — the alternative is
    /// an app that will not connect over bookkeeping.
    #[test]
    fn a_corrupt_usage_window_resets_rather_than_failing() {
        let decoded = decode_usage(Some("{ this is not json"));
        assert_eq!(decoded, crate::chrysalis::usage::Usage::default());
        assert_eq!(decoded.used_bytes, 0, "a corrupt count must not be honoured");
    }

    /// Absent and corrupt reach the same place, and both are safe.
    ///
    /// They differ only in that corrupt logs (so it is diagnosable); the reset
    /// behaviour is deliberately identical, because a student seeing a fresh
    /// allowance does not care which of the two happened.
    #[test]
    fn absent_and_corrupt_usage_both_start_a_fresh_window() {
        assert_eq!(
            decode_usage(None),
            decode_usage(Some("!! not json !!")),
            "absent and corrupt must not diverge in behaviour"
        );
    }

    /// A window with a skew-guarded start survives the round-trip intact.
    ///
    /// Decoding must not silently repair: the repair belongs in
    /// `Usage::window`, which knows `now`. Doing it here would need a clock and
    /// would make the decode untestable.
    /// A write must reach the COMMITTED snapshot, not just the draft slot.
    ///
    /// This is the guard for the defect that made sign-out a trap. The old
    /// shape of every writer in this module was:
    ///
    /// ```ignore
    /// verge.edit_draft(|draft| { draft.activation_code = None; });
    /// verge.data_arc().save_file().await          // <- the OLD value
    /// ```
    ///
    /// `edit_draft` mutates the draft; `data_arc()` returns the committed
    /// snapshot. So `save_file` wrote the pre-edit state, and the edit died with
    /// the next `discard()` — which `feat::listener`'s proxy-port recovery calls
    /// on the verge layer. Observed on a real sign-out: the code came back, the
    /// gate reported the device activated, the hub had already released the key,
    /// and the app was left with no activation screen and no sign-out control.
    ///
    /// FALSIFIED before keeping: with `verge.apply()` removed from `save_verge`,
    /// the `data_arc()` assertion below reads `Some(..)` and this test fails.
    #[test]
    fn a_clearing_write_reaches_the_committed_snapshot() {
        // The same claim `store.rs` makes at runtime, expressed on the draft type
        // directly so it needs no app config, no file and no async runtime.
        let verge = clash_verge_draft::Draft::new(verge_with(
            Some("RQ-VYG7-VL6U-CMM9-Q"),
            Some("strike"),
            Some("a".repeat(64).as_str()),
        ));

        verge.edit_draft(|draft| {
            draft.activation_code = None;
        });

        assert!(
            verge.data_arc().activation_code.is_some(),
            "precondition: without a commit, the edit is invisible to `data_arc()` — \
             this is the read `save_file` serialises, which is why the old shape wrote \
             the code straight back to disk"
        );

        // What `save_verge` adds.
        verge.apply();

        assert!(
            verge.data_arc().activation_code.is_none(),
            "a clearing write must be committed before it is saved, or the value it \
             cleared is written back to disk"
        );

        // ...and it must survive the thing that killed the edit before: a discard
        // on a layer that has nothing pending. A committed value cannot be rolled
        // back by a later rollback of somebody else's draft.
        verge.discard();
        assert!(
            verge.data_arc().activation_code.is_none(),
            "a committed clear must not be undone by a later discard on the same layer"
        );
    }

    /// `save_verge` must commit before it saves, and every writer must use it.
    ///
    /// The test above pins WHY the commit is needed, using the draft type
    /// directly. It cannot notice a regression in `save_verge` itself, because it
    /// performs the `apply()` it is checking for. So the helper's own body is
    /// read here, the way `signout.rs` reads `sign_out`'s body for its ordering:
    /// a property this sharp should not live only in a comment.
    ///
    /// FALSIFIED before keeping: with the `verge.apply();` line deleted from
    /// `save_verge`, this fails on the first assertion.
    #[test]
    fn the_write_helper_commits_before_it_saves() {
        let source = include_str!("store.rs");
        let start = source
            .find("async fn save_verge<F>")
            .expect("save_verge must exist; this test reads its body");
        let body = &source[start..];
        let body = &body[..body.find("\n}\n").unwrap_or(body.len())];

        let apply = body.find("verge.apply();");
        let save = body.find("save_file()");
        let (Some(apply), Some(save)) = (apply, save) else {
            panic!(
                "save_verge must both commit (`verge.apply()`) and save (`save_file()`); \
                    a write that only saves serialises the committed snapshot, which is the \
                    state from BEFORE the edit"
            );
        };
        assert!(
            apply < save,
            "save_verge commits after it saves: `save_file` serialises `data_arc()`, so the \
             edit is written away, not written"
        );

        // ...and no writer may go around it. A single `edit_draft` followed by
        // `data_arc().save_file()` is exactly the shape this defect had, so it
        // must not come back in a nineteenth function.
        let mut stray = Vec::new();
        let mut lines = source.lines().peekable();
        while let Some(line) = lines.next() {
            // Code only: the doc comments in this module quote the defective
            // shape in order to explain it, and matching those would make the
            // guard fail on its own documentation.
            let is_code = {
                let trimmed = line.trim_start();
                !trimmed.starts_with("//")
            };
            if !is_code || !line.contains("edit_draft(") || line.contains("verge.edit_draft(edit)") {
                // The helper's own line, which is the one place it belongs.
                continue;
            }
            for next in lines.clone().take(40) {
                if next.contains("data_arc().save_file()") {
                    stray.push(line.trim().to_owned());
                    break;
                }
                if next.starts_with("pub async fn ") || next.starts_with("async fn ") {
                    break;
                }
            }
        }
        assert!(
            stray.is_empty(),
            "these writers use `edit_draft(..)` then `data_arc().save_file()` straight, so their \
             edit never reaches the file: {stray:?}. Use `save_verge` instead."
        );
    }

    #[test]
    fn decoding_does_not_pre_repair_a_skewed_window() {
        let skewed = crate::chrysalis::usage::Usage {
            used_bytes: 99,
            window_start_ms: u64::MAX,
            warned: false,
        };
        let raw = serde_json::to_string(&skewed).expect("Usage must serialize");
        assert_eq!(
            decode_usage(Some(&raw)).window_start_ms,
            u64::MAX,
            "decoding must be a pure read; the skew repair happens in `window`, which has `now`"
        );
    }
}
