//! Activation: code validation and the `/api/activate` + `/api/code-lookup`
//! calls.
//!
//! Ports the contract from `legacy/wails-client/internal/activation/`. The
//! semantics are not negotiable — they are the existing agreement with the hub
//! and with codes already printed on physical cards.

use crate::chrysalis::contract::{ActivateResponse, CodeRequest, LookupResponse, LookupStatus};
use anyhow::{Context as _, Result, bail};
use serde::Serialize;

/// The characters an activation code may contain, excluding `I`, `O`, `0` and
/// `1` so a code cannot be misread off a card.
///
/// **Frozen.** The hub's generator, its validator and this all compute the same
/// Luhn-mod-N checksum over this alphabet; disagreeing on it makes every
/// generated code fail on the device.
pub const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// The prefix on every Chrysalis activation code.
pub const PREFIX: &str = "RQ";

/// Length of the code without separators: `RQ` + 3×4 + 1 checksum = 15.
pub const CODE_LEN: usize = 15;

/// Base of the Luhn-mod-N checksum (the alphabet size).
const BASE: u32 = 32;

/// Why a code was rejected, so the UI can say something useful.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CodeError {
    /// Not the right shape: wrong length, wrong prefix, or a character outside
    /// the alphabet. Reported before any network call.
    Malformed { detail: String },
    /// The shape is right but the checksum does not match — almost always a
    /// mistyped character, so the message should point at the code itself.
    ChecksumFailed,
}

impl std::fmt::Display for CodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed { detail } => write!(f, "{detail}"),
            Self::ChecksumFailed => write!(
                f,
                "That code does not look right — check it against the card and try again"
            ),
        }
    }
}

impl std::error::Error for CodeError {}

/// Strips formatting and uppercases: hyphens, spaces and any other separator are
/// tolerated so a student can paste a code however they have it written down.
fn strip_formatting(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// The index of a character in the alphabet, or `None` if it is not in it.
fn char_index(c: u8) -> Option<u32> {
    CHARSET
        .iter()
        .position(|&candidate| candidate == c)
        .map(|index| index as u32)
}

/// Validates an activation code **entirely offline**.
///
/// This runs before any request so a typo costs nothing and the student gets an
/// answer immediately instead of after a 30-second round trip. It is the same
/// check the hub performs, which is the point: both sides must agree, or a code
/// accepted here is rejected there.
///
/// The checksum covers the whole body **including** the `RQ` prefix. That detail
/// is easy to get wrong from a code read, and getting it wrong rejects every
/// valid code.
pub fn validate_code(code: &str) -> std::result::Result<String, CodeError> {
    let cleaned = strip_formatting(code);

    if cleaned.len() != CODE_LEN {
        return Err(CodeError::Malformed {
            detail: format!(
                "A Chrysalis code is {CODE_LEN} characters — that one is {}",
                cleaned.len()
            ),
        });
    }

    if !cleaned.starts_with(PREFIX) {
        return Err(CodeError::Malformed {
            detail: format!("A Chrysalis code starts with {PREFIX}"),
        });
    }

    for c in cleaned.bytes() {
        if char_index(c).is_none() {
            return Err(CodeError::Malformed {
                detail: format!(
                    "That code contains '{c}', which is not used in Chrysalis codes \
                     (the alphabet omits I, O, 0 and 1)"
                ),
            });
        }
    }

    if !luhn_checksum_ok(&cleaned) {
        return Err(CodeError::ChecksumFailed);
    }

    Ok(format_code(&cleaned))
}

/// Verifies the trailing checksum character against the rest of the code.
fn luhn_checksum_ok(cleaned: &str) -> bool {
    let bytes = cleaned.as_bytes();
    let Some((body, check)) = bytes.split_at_checked(bytes.len() - 1) else {
        return false;
    };

    let Some(expected) = checksum_char(body) else {
        return false;
    };

    check.first() == Some(&expected)
}

/// Computes the Luhn-mod-N checksum character for a body.
///
/// Doubling walks right-to-left from the last body character, which is the
/// convention the hub's generator uses.
fn checksum_char(body: &[u8]) -> Option<u8> {
    let mut sum = 0_u32;
    let mut double = false;

    for &c in body.iter().rev() {
        let mut value = char_index(c)?;
        if double {
            value *= 2;
            if value >= BASE {
                value = value - BASE + 1;
            }
        }
        sum += value;
        double = !double;
    }

    let index = (BASE - (sum % BASE)) % BASE;
    CHARSET.get(index as usize).copied()
}

/// Formats a cleaned code into its canonical hyphenated form
/// (`RQ-XXXX-XXXX-XXXX-C`).
///
/// The hub stores and looks codes up in **exactly** this form, so the client
/// must transmit it this way. A code sent unhyphenated 404s the lookup — which
/// is how the old client's heartbeats silently stopped matching after a
/// paste that skipped normalisation.
#[must_use]
pub fn format_code(cleaned: &str) -> String {
    if cleaned.len() != CODE_LEN {
        return cleaned.to_owned();
    }
    format!(
        "{}-{}-{}-{}-{}",
        &cleaned[0..2],
        &cleaned[2..6],
        &cleaned[6..10],
        &cleaned[10..14],
        &cleaned[14..15]
    )
}

/// Generates a valid code with the given body prefix.
///
/// Only useful for tests and local tooling — the hub owns real code issuance.
/// Present so tests can build codes that pass the same checksum the hub
/// enforces, rather than hardcoding magic strings that silently go stale.
#[cfg(test)]
pub fn make_code(body: &str) -> String {
    let mut full = body.to_owned();
    let check = checksum_char(full.as_bytes()).expect("body must be in the charset");
    full.push(char::from(check));
    format_code(&full)
}

/// What happened when a code was submitted to the hub.
///
/// Every arm is a distinct user-facing situation. Collapsing them into
/// "failed" is what made the old client unusable in the field: a student whose
/// code was bound to their *old* laptop needs "already in use on another
/// device", not "activation failed".
#[derive(Debug, Clone)]
pub enum ActivationOutcome {
    /// Activated, or re-activated on the same device. Both succeed by design.
    Activated {
        code: String,
        tier: String,
        fingerprint: String,
        config: Option<crate::chrysalis::contract::TierConfig>,
        udp_relay: bool,
        /// The code's expiry as the hub reported it at activation time, if any.
        ///
        /// Carried so the entitlement can be stored complete in one operation
        /// and the Account screen shows the date immediately. The hub also sends
        /// it on every heartbeat, so this is not the only source — but without it
        /// a freshly activated device displays no expiry until the first beat
        /// lands, which the student reads as the feature not working.
        expires_at: Option<String>,
    },
    /// The code is bound to a different device. Reversible by an operator
    /// unbinding it.
    BoundToAnotherDevice,
    /// An operator suspended the code.
    Suspended,
    /// The code is past its expiry.
    Expired,
    /// This DEVICE already holds a different live code.
    ///
    /// Distinct from [`Self::BoundToAnotherDevice`], which is the same mistake
    /// in the other direction: that one means "this code belongs to someone
    /// else", this one means "this machine already belongs to another code".
    /// The student's next step differs — here they have a spare code and no
    /// free machine — so collapsing the two would send them to a middleman
    /// with the wrong question.
    ///
    /// Also distinct because it is the only refusal an honest buyer can
    /// trigger accidentally: buying a second code, or replacing a laptop
    /// without unbinding first.
    DeviceAlreadyActivated,
    /// The code does not exist in the hub's database.
    NotFound,
    /// Too many attempts from this address. Retrying immediately makes it worse.
    RateLimited { retry_after_secs: Option<u64> },
    /// Anything else, carrying the hub's own message.
    ServerError { code: i32, message: String },
}

impl ActivationOutcome {
    /// Whether this outcome means the device is now activated.
    #[must_use]
    pub const fn is_success(&self) -> bool {
        matches!(self, Self::Activated { .. })
    }
}

/// Classifies a hub response body into an outcome.
///
/// Split out from the HTTP call so the mapping is testable without a network,
/// which is the only way to pin the fragile parts — see the message-substring
/// test below.
fn classify(response: ActivateResponse) -> ActivationOutcome {
    match response.code {
        200 => ActivationOutcome::Activated {
            code: String::new(), // filled in by the caller, which knows the code
            tier: response.tier.clone().unwrap_or_default(),
            fingerprint: response.device_fingerprint.clone().unwrap_or_default(),
            config: response.server_config.clone(),
            udp_relay: response.udp_relay,
            expires_at: response.expires_at,
        },
        403 => {
            // Bound and suspended are BOTH 403, distinguished only by the
            // hub's wording. That is fragile, and it is the existing contract
            // with deployed clients: the hub must not reword these messages
            // without shipping a matching client.
            // `tests/activation_contract.rs` now pins the hub's exact strings
            // against this classifier — before 2026-10-01 nothing did, and this
            // comment cited a test that did not exist.
            if response.message.to_ascii_lowercase().contains("suspended") {
                ActivationOutcome::Suspended
            } else {
                ActivationOutcome::BoundToAnotherDevice
            }
        }
        404 => ActivationOutcome::NotFound,
        410 => ActivationOutcome::Expired,
        // 409 is the "one code per device" refusal. Checked by STATUS, not by
        // wording, so the message can be improved without breaking this — which
        // is the mistake the 403 arm below is stuck with.
        409 => ActivationOutcome::DeviceAlreadyActivated,
        429 => ActivationOutcome::RateLimited { retry_after_secs: None },
        // Old hubs do not send 409 for this. A newer hub's refusal therefore
        // arrives at an older build through this arm, which is why the message
        // must be legible on its own.
        code => ActivationOutcome::ServerError {
            code,
            message: response.message,
        },
    }
}

/// Result of a read-only code lookup, ready for the activation screen.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeCheck {
    /// Whether the code can be activated on this device right now.
    pub ready: bool,
    /// The tier the code grants, when the hub disclosed it.
    pub tier: Option<String>,
    pub expires_at: Option<String>,
    /// A sentence to show the student verbatim.
    pub message: String,
}

/// Turns a lookup response into something the activation screen can render.
#[must_use]
fn classify_lookup(response: &LookupResponse) -> CodeCheck {
    let tier = response.tier.clone();
    let (ready, fallback) = match response.status {
        LookupStatus::Ok | LookupStatus::Unbound => (true, "Ready to activate"),
        // Already redeemed: still activatable, because re-activating restores
        // the student's own access. The screen says so rather than refusing.
        //
        // `ready` stays `true` and must: the lookup is advisory and
        // `/api/activate` is the authority, which re-issues the entitlement to
        // whoever presents the code (see `activation.pb.js` — there is no device
        // identity left to check against, so refusing here would strand every
        // reinstalling student).
        //
        // The FALLBACK text says "already in use" first, because the hub's own
        // message is used in preference to it and the hub's sentence is the one
        // that must not mislead. The original fallback described the recovery
        // ("entering it again will restore your access") and never said the code
        // was in use at all — so an operator testing whether a hub checks
        // redeemed codes read the reassurance as "the hub thinks this is
        // unused", which is the opposite of what it had just checked. Both
        // halves are stated now, in the order the student needs them.
        LookupStatus::AlreadyUsed => (
            true,
            "This code is already in use — if it is yours, re-activating restores your access",
        ),
        // The code is in use on a machine that has not signed out, so
        // `/api/activate` will answer 409. `ready: false` is the hub stating a
        // fact, not this client guessing: the two are kept in step by
        // `a_redeemed_code_is_refused_on_a_second_device` in
        // `tests/activation_contract.rs`, which reads the hook.
        //
        // An older hub never sends this variant (a redeemed code was always
        // "ready" there), so no deployed client loses a code to it.
        LookupStatus::BoundOther => (
            false,
            "This code is already in use on another device — sign out there first, or use this code on that device",
        ),
        LookupStatus::Suspended => (false, "This code has been suspended"),
        LookupStatus::Expired => (false, "This code has expired"),
        LookupStatus::NotFound => (false, "That code was not found"),
        // An unknown status means a hub this build does not understand — a NEWER
        // hub, or a transient failure. It must NOT block: the lookup is an
        // advisory pre-check, and `/api/activate` is the authority that answers
        // the same question. Refusing here means a client can never activate a
        // code on a hub that has moved ahead of it, which is how a student gets
        // permanently stuck at the prompt — unable even to update, since the
        // update path is behind this gate.
        //
        // `ready` is therefore true, but the message does not claim the code is
        // fine; it says we could not check and proceeds.
        LookupStatus::Unknown => (true, "Could not check this code — trying it anyway"),
    };

    CodeCheck {
        ready,
        tier,
        expires_at: response.expires_at.clone(),
        message: response.message.clone().unwrap_or_else(|| fallback.to_owned()),
    }
}

/// Posts a JSON body to a hub endpoint and returns the parsed response.
///
/// The client comes from [`crate::chrysalis::hub`], not from a builder here: a
/// hand-built client trusts only the operating system's certificate store, and
/// on a Windows machine that has not taken its root-certificate updates that
/// store cannot verify the hub's chain. The student sees "invalid peer
/// certificate: Expired" for a certificate that is valid for months — see that
/// module for the full mechanism.
///
/// Deliberately does **not** decode into a typed error: a hub that returns a
/// 403 with a JSON body still carries the classification, so the body is parsed
/// regardless of status and only genuinely unreadable responses become errors.
async fn post_json<T, B>(path: &str, body: B) -> Result<T>
where
    T: serde::de::DeserializeOwned,
    B: Serialize + Sync,
{
    let hub = crate::chrysalis::contract::hub_url().await;
    let url = format!("{hub}{path}");

    // The routing decision, including the maintenance tunnel. See
    // `activation_tunnel::hub_client_for` — the preference is set by a previous
    // call that produced no HTTP response at all, which is what a network that
    // blocks the hub by name does.
    let hub_client =
        crate::chrysalis::activation_tunnel::hub_client_for(&hub, crate::chrysalis::hub::Timeout::Activation).await;
    if hub_client.diagnosis().is_some() {
        // Once per process is enough; the diagnosis is a property of the
        // machine, not of this request. The warn names the store, so a support
        // log no longer reads as though the hub's certificate expired.
        tracing::warn!(target: "chrysalis::hub", "{}", hub_client.describe());
    }

    let response = match hub_client.client().post(&url).json(&body).send().await {
        Ok(response) => response,
        Err(error) => {
            // No HTTP status at all means nothing answered. That is the one signal
            // the maintenance tunnel is for, and it is checked BEFORE the
            // classifier below because a TLS-inspecting appliance truncates the
            // stream: it arrives as a decode error, not a reset, so
            // `Failure::classify` reports `Transport` and the older tunnel retry
            // never fires on the network this exists for.
            match retry_over_maintenance(&error, path, &hub, &body).await {
                Ok(Some(response)) => return parse_hub_response(response).await,
                Ok(None) => {}
                // The local engine had died. That is not a reason to try another
                // route: it is a restart, and the message must not describe the
                // network this request never reached.
                Err(engine_dead) => return Err(engine_dead),
            }

            // Before giving up, consider that the network may be blocking the hub
            // BY NAME. A reset during the handshake or a refusal are the two
            // signatures of exactly that — a filtering appliance tears the flow
            // down after reading the name, and which of the two the client sees
            // depends on how far the appliance got. The activation tunnel is the
            // one transport that presents no name. Only those failures are
            // retried — see `Failure::retryable_over_tunnel` for why a DNS
            // failure, a certificate error or a timeout must not be.
            let failure = crate::chrysalis::hub::Failure::classify(&error);
            if failure.retryable_over_tunnel() && crate::chrysalis::activation_tunnel::activation_tunnel_available() {
                tracing::warn!(
                    target: "chrysalis::activation_tunnel",
                    "the direct connection to the hub was reset; trying {path} through the activation tunnel"
                );
                match crate::chrysalis::activation_tunnel::post(path, &body, crate::chrysalis::hub::Timeout::Activation)
                    .await
                {
                    Ok(value) => return Ok(value),
                    Err(tunnel_error) => {
                        // The tunnel did not carry it. That is true whether it was
                        // attempted and failed or refused before sending (its own
                        // error says which); "was tried as well and also failed"
                        // was false for the refusal and named a second blocked
                        // route that was never tested.
                        return Err(anyhow::anyhow!(
                            "could not reach the Chrysalis hub at {url}: {}.{} {}",
                            describe_chain(&error),
                            failure.remedy().map(|remedy| format!(" {remedy}")).unwrap_or_default(),
                            crate::chrysalis::activation_tunnel::did_not_carry(&format!("{tunnel_error:#}")),
                        ));
                    }
                }
            }

            let remedy = failure.remedy().map(|remedy| format!(" {remedy}")).unwrap_or_default();
            anyhow::bail!(
                "could not reach the Chrysalis hub at {url}: {}.{remedy}",
                describe_chain(&error)
            )
        }
    };

    parse_hub_response(response).await
}

/// One retry of `path` through the maintenance route, when this failure calls for
/// it.
///
/// Extracted from `post_json`'s error arm for two reasons that are the same
/// reason: the arm already reads the hub's answer, classifies the failure and
/// may fall back to the activation tunnel, and adding the maintenance branch
/// inline pushed the function past this crate's cognitive-complexity limit. Doing
/// it here also gives the rule one home, so the three call sites cannot drift.
///
/// Returns `None` when there is nothing further to report — this failure is not
/// one the route should carry (a hub that ANSWERED any status is reachable, and
/// switching routes would only make a working call slower), or no route could be
/// formed or the retry was made and failed. The log line distinguishes which.
async fn retry_over_maintenance<B: Serialize + Sync>(
    error: &reqwest::Error,
    path: &str,
    hub: &str,
    body: &B,
) -> Result<Option<reqwest::Response>> {
    if !crate::chrysalis::activation_tunnel::note_failure_and_decide_retry(error) {
        return Ok(None);
    }
    let url = format!("{hub}{path}");
    // `_retry`, not `hub_client_for`: this is the one call site allowed to START a
    // maintenance engine. Reading only a warm one meant a cold launch found none and
    // retried direct into the same failure — see `maintenance_proxy_or_start`.
    let retry = match crate::chrysalis::activation_tunnel::hub_client_for_retry(
        hub,
        crate::chrysalis::hub::Timeout::Activation,
    )
    .await
    {
        Ok(client) => client,
        Err(reason) => {
            // Nothing was sent through a route that does not exist. The reason is
            // a state, so this line cannot read as a retry that was made and failed.
            tracing::warn!(
                target: "chrysalis::activation_tunnel",
                "the direct connection produced no response, and no maintenance route could be \
                 formed ({reason:?}); {path} was not retried through it"
            );
            return Ok(None);
        }
    };
    tracing::warn!(
        target: "chrysalis::activation_tunnel",
        "the direct connection to the hub produced no response; retrying {path} through the maintenance tunnel"
    );
    let sent = crate::chrysalis::activation_tunnel::while_in_flight(retry.client().post(&url).json(body).send()).await;
    if crate::chrysalis::activation_tunnel::log_retry_outcome(&sent) {
        return Ok(sent.ok());
    }
    if crate::chrysalis::activation_tunnel::note_engine_gone().await {
        // A restart, not a route change: the request never left this machine.
        return Err(anyhow::anyhow!(
            "{}",
            crate::chrysalis::activation_tunnel::engine_dead_message()
        ));
    }
    Ok(None)
}

/// Reads a hub response body and parses it.
///
/// Extracted so the maintenance-route retry parses through exactly the same rules
/// as the direct route: a 4xx still carries a JSON `message`, so the body is read
/// and parsed regardless of status, and only an unreadable body becomes an error.
/// A second parse path is how two routes start disagreeing about what the hub
/// said.
async fn parse_hub_response<T: serde::de::DeserializeOwned>(response: reqwest::Response) -> Result<T> {
    let status = response.status();
    let text = response
        .text()
        .await
        .with_context(|| format!("the hub returned an unreadable response ({status})"))?;

    serde_json::from_str(&text)
        .with_context(|| format!("the hub returned something that is not a Chrysalis response ({status}): {text}"))
}

/// Renders a `reqwest::Error` **and its source chain**, which `{error}` and
/// `{error:#}` both fail to do.
///
/// This is a corrected version of the fix `MAINTENANCE-TUNNEL.md` §12.1 originally
/// proposed. That section said to format `"{error:#}"`, on the assumption that
/// `#` makes `reqwest::Error`'s `Display` print its causes. **It does not.**
/// `reqwest::Error`'s `Display` writes only the kind and the URL:
///
/// ```text
/// error sending request for url (https://…/api/activate)
/// ```
///
/// and `{:#}` produces the *identical* string, because `Display` never consults
/// the formatter's alternate flag. Measured on a mid-handshake reset, 2026-11-01:
///
/// ```text
/// Display(default) = error sending request for url (…)
/// Display({:#})   = error sending request for url (…)      ← no change
/// Display(chain)   = error sending request for url (…): client error (Connect):
///                    Connection reset by peer (os error 104)
/// ```
///
/// So the chain is walked by hand. Without this, the one sentence that would have
/// named censorship — "Connection reset by peer" — is the one sentence the
/// student never sees.
fn describe_chain(error: &reqwest::Error) -> String {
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

/// Activates this device with an activation code.
///
/// Validates locally first, so a typo never costs a request — and, because the
/// hub rate-limits activation aggressively (5 attempts per 10 minutes per
/// address), so a student cannot lock themselves out of the one screen that
/// would have explained their mistake.
///
/// Retrying is deliberately absent. The old client retried transport failures
/// but not client errors, and that distinction matters more than it looks:
/// retrying a *bound* code hammers the hub and delays the error the student
/// needs to see, while a dropped request on school WiFi is worth one more try.
/// Transport retries are the caller's business; this function makes exactly one
/// attempt so the behaviour is obvious.
pub async fn activate(code: &str, fingerprint: &str) -> Result<ActivationOutcome> {
    let canonical = validate_code(code).map_err(anyhow::Error::new)?;

    // The fingerprint is a rate-limit and support key only. The hub no longer
    // binds a code to a device, so it is not compared against anything — but a
    // missing value would still change the rate-limit bucket, so a short one is
    // refused rather than silently sent.
    if fingerprint.len() < 16 {
        bail!("refusing to activate with a device fingerprint that is too short");
    }

    let body = CodeRequest {
        code: &canonical,
        fingerprint,
        // Device recognition is gone; these wire fields stay (a deployed hub
        // still reads them) but carry nothing.
        verifier: "",
        device_id: "",
        store: "",
    };
    let response: ActivateResponse = post_json("/api/activate", &body).await?;

    let mut outcome = classify(response);
    if let ActivationOutcome::Activated { code: slot, .. } = &mut outcome {
        slot.clone_from(&canonical);
    }
    Ok(outcome)
}

/// Asks the hub whether a code is usable, **without binding anything**.
///
/// Lets the activation screen tell a student their code is real before they
/// commit to a round-trip that binds their device. A transport failure is
/// reported as an error so the caller can degrade to the activate-time check,
/// rather than showing a false "this code is bad".
pub async fn lookup_code(code: &str, fingerprint: &str) -> Result<CodeCheck> {
    let canonical = validate_code(code).map_err(anyhow::Error::new)?;

    let body = CodeRequest {
        code: &canonical,
        fingerprint,
        // The lookup is read-only and binds nothing, so it carries no identity.
        verifier: "",
        device_id: "",
        store: "",
    };
    let response: LookupResponse = post_json("/api/code-lookup", &body).await?;

    Ok(classify_lookup(&response))
}

// `Recognition`, `recognise` and `store_label` — REMOVED.
//
// These described the `/api/device-recognise` call, which asked the hub whether
// it remembered this device so the code prompt could be skipped. That whole
// mechanism is gone: the client authenticates with its activation code and
// nothing else. See `crate::chrysalis::credential` for how the code survives a
// reinstall now.

/// What the hub did with a sign-out notification.
///
/// Three outcomes, kept distinct because the student is told which one happened
/// and only one of them is silence:
///
/// * [`Self::Recorded`] — the hub noted that this code was signed out of. The
///   key can be entered on another machine straight away.
/// * [`Self::NothingToRelease`] — the hub has no live redemption for this code,
///   so there was nothing to record. This is not a failure: a device that was
///   signed out twice, or whose code the operator already released, lands here,
///   and the student's local state is exactly what they asked for.
/// * an `Err` — the hub could not be reached or answered unintelligibly. The
///   caller reports this as "signed out here, but we could not tell Chrysalis",
///   which is true and actionable, rather than as a failed sign-out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseOutcome {
    /// The hub recorded the release.
    Recorded,
    /// The hub answered, and had nothing to release.
    NothingToRelease,
}

/// Tells the hub that this device has signed out of its code.
///
/// # Why this is a separate call and not part of `/api/activate`
///
/// Activation is the one endpoint that mints an entitlement, and it is rate
/// limited at five attempts per ten minutes per address. Signing out is not an
/// attempt at anything, must never eat that budget, and must work on a code the
/// hub has otherwise refused. It is its own endpoint with its own bucket.
///
/// # Why it is best-effort at this layer
///
/// The device half of signing out is the part the student asked for and it works
/// with no network. If the hub cannot be reached, the sign-out still happens —
/// the caller says so. So this returns an error rather than pretending, and the
/// caller decides; it never refuses the local half.
///
/// # What it is not allowed to do
///
/// It does not clear `codes.activated_at`. Possession of a code is enough to
/// release this device's hold on it, but not to restart the term or to free the
/// code for a stranger — see [`crate::chrysalis::contract::ReleaseRequest`] and the
/// hub hook it talks to.
pub async fn release(code: &str, fingerprint: &str) -> Result<ReleaseOutcome> {
    let canonical = validate_code(code).map_err(anyhow::Error::new)?;

    if fingerprint.len() < 16 {
        // Same rule as activation: a short fingerprint changes the hub's
        // rate-limit bucket, which would let one machine's releases land in a
        // shared bucket.
        bail!("refusing to release with a device fingerprint that is too short");
    }

    let body = crate::chrysalis::contract::ReleaseRequest {
        code: &canonical,
        fingerprint,
    };
    let response: crate::chrysalis::contract::ReleaseResponse = post_json("/api/release-entitlement", &body).await?;

    // Switched on the hub's own code, not the HTTP status — see
    // `ReleaseResponse`. 200 means it recorded something; 404 means "not
    // redeemed", which is a no-op success for the student. Anything else is a
    // refusal we cannot interpret, and it is reported rather than assumed.
    match response.code {
        200 => Ok(ReleaseOutcome::Recorded),
        404 => Ok(ReleaseOutcome::NothingToRelease),
        other => bail!(
            "the Chrysalis hub refused the sign-out ({}): {}",
            other,
            if response.message.is_empty() {
                "no reason given"
            } else {
                &response.message
            }
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Known-good codes. Ported from the old client's test vectors so the
    /// checksum implementation is pinned against the hub's, not re-derived.
    const VALID: &[&str] = &["RQ-ZVY6-7NSD-X9X2-T", "RQ-RLEX-Z93C-V7DS-U", "RQ-VYG7-VL6U-CMM9-Q"];

    #[test]
    fn accepts_known_good_codes() {
        for code in VALID {
            assert!(
                validate_code(code).is_ok(),
                "{code} should validate — it is a real code format"
            );
        }
    }

    #[test]
    fn rejects_a_bad_checksum() {
        // Same shape as a valid code, last character changed.
        let bad = "RQ-ZVY6-7NSD-X9X2-A";
        assert_eq!(validate_code(bad), Err(CodeError::ChecksumFailed));
    }

    /// A code is validated the same way no matter how the student pastes it.
    /// This is what stops "it doesn't work" reports caused by formatting.
    #[test]
    fn tolerates_any_pasted_formatting() {
        let canonical = "RQ-ZVY6-7NSD-X9X2-T";
        for variant in [
            "RQZVY67NSDX9X2T",
            "rq-zvy6-7nsd-x9x2-t",
            "RQ ZVY6 7NSD X9X2 T",
            "  RQ-ZVY6-7NSD-X9X2-T  ",
        ] {
            assert_eq!(
                validate_code(variant).expect("variant should normalise"),
                canonical,
                "{variant} should normalise to the canonical form"
            );
        }
    }

    #[test]
    fn rejects_a_wrong_length() {
        assert!(matches!(
            validate_code("RQ-ZVY6-7NSD-X9X2"),
            Err(CodeError::Malformed { .. })
        ));
        assert!(matches!(validate_code(""), Err(CodeError::Malformed { .. })));
    }

    #[test]
    fn rejects_a_wrong_prefix() {
        assert!(matches!(
            validate_code("MY-ZVY6-7NSD-X9X2-T"),
            Err(CodeError::Malformed { .. })
        ));
    }

    /// The alphabet omits these precisely because they are unreadable on a
    /// card; a "code" containing them is a misread, not a code.
    #[test]
    fn rejects_characters_outside_the_alphabet() {
        for bad in ["RQ-ZVY6-7NSD-X9XI-T", "RQ-ZVY6-7NSD-X9X0-T"] {
            assert!(
                matches!(validate_code(bad), Err(CodeError::Malformed { .. })),
                "{bad} should be rejected: I and 0 are not in the alphabet"
            );
        }
    }

    /// The generation path and the validation path must agree, or locally
    /// generated test codes would be rejected by the check that is meant to
    /// guard them.
    #[test]
    fn generated_codes_round_trip() {
        for body in ["RQZVY67NSDX9X2", "RQABCDEFGHJKMN", "RQ23456789WXYZ"] {
            let code = make_code(body);
            assert!(
                validate_code(&code).is_ok(),
                "{code} was generated by this module and must validate"
            );
        }
    }

    /// The 403 split is the fragile part of the contract, so it is pinned
    /// here. Both cases are 403; only the wording separates them.
    #[test]
    fn separates_suspended_from_bound_by_message() {
        let suspended = ActivateResponse {
            code: 403,
            message: "Account suspended — contact your middleman".into(),
            tier: None,
            device_fingerprint: None,
            server_config: None,
            udp_relay: false,
            expires_at: None,
        };
        assert!(matches!(classify(suspended), ActivationOutcome::Suspended));

        let bound = ActivateResponse {
            code: 403,
            message: "Code is already bound to another device".into(),
            tier: None,
            device_fingerprint: None,
            server_config: None,
            udp_relay: false,
            expires_at: None,
        };
        assert!(matches!(classify(bound), ActivationOutcome::BoundToAnotherDevice));
    }

    /// The "one code per device" refusal is 409, and must NOT be read as either
    /// of the 403 cases.
    ///
    /// This is the regression that matters most in this file. The hub refuses
    /// three different things — suspended, code-bound-elsewhere, and
    /// device-already-activated — and the first two are distinguished only by
    /// the wording of a 403. If the new refusal had reused 403, an old client
    /// would have shown a student "this code is suspended" when the truth was
    /// "this machine already has a code", sending them to a middleman with
    /// entirely the wrong question.
    ///
    /// Pinned by STATUS, so the hub's message can be reworded freely.
    #[test]
    fn maps_the_one_code_per_device_refusal_to_its_own_outcome() {
        let already = ActivateResponse {
            code: 409,
            message: "This device is already activated on another Chrysalis code.".into(),
            tier: None,
            device_fingerprint: None,
            server_config: None,
            udp_relay: false,
            expires_at: None,
        };
        assert!(matches!(classify(already), ActivationOutcome::DeviceAlreadyActivated));

        // The wording must not be able to masquerade as a suspension, because
        // the oldest builds in the field classify a 403 by looking for exactly
        // that word. A 409 never reaches that arm — this asserts the message is
        // also safe for a client that only sees the text, e.g. through the
        // ServerError fallback of a build older than this one.
        let as_text = "This device is already activated on another Chrysalis code. \
                       One code works on one device.";
        assert!(
            !as_text.to_ascii_lowercase().contains("suspended"),
            "the one-code-per-device message must not contain the word a 403 \
             classifier looks for"
        );
    }

    /// Expiry is 410, not 403. Getting this wrong tells an expired student
    /// their code is in use on another device and sends them to the wrong fix.
    #[test]
    fn maps_expiry_and_absence_to_distinct_outcomes() {
        let expired = ActivateResponse {
            code: 410,
            message: "Code has expired".into(),
            tier: None,
            device_fingerprint: None,
            server_config: None,
            udp_relay: false,
            expires_at: None,
        };
        assert!(matches!(classify(expired), ActivationOutcome::Expired));

        let missing = ActivateResponse {
            code: 404,
            message: "Code not found".into(),
            tier: None,
            device_fingerprint: None,
            server_config: None,
            udp_relay: false,
            expires_at: None,
        };
        assert!(matches!(classify(missing), ActivationOutcome::NotFound));
    }

    /// Re-activating on the same device is a success, not an error. A student
    /// who reinstalls and pastes their code again must not be told it is dead.
    #[test]
    fn reactivation_on_the_same_device_succeeds() {
        let again = ActivateResponse {
            code: 200,
            message: "Device already activated".into(),
            tier: Some("eco".into()),
            device_fingerprint: Some("abc".into()),
            server_config: None,
            udp_relay: false,
            expires_at: None,
        };
        let outcome = classify(again);
        assert!(outcome.is_success());
        if let ActivationOutcome::Activated { tier, .. } = outcome {
            assert_eq!(tier, "eco");
        }
    }

    /// The lookup is advisory. A code that is *known bad* blocks; anything the
    /// client cannot interpret must PROCEED, to the authority that can answer.
    #[test]
    fn lookup_classification_covers_the_redeemed_and_unknown_cases() {
        let ready = classify_lookup(&LookupResponse {
            status: LookupStatus::Unbound,
            tier: Some("strike".into()),
            expires_at: None,
            message: None,
        });
        assert!(ready.ready);
        assert_eq!(ready.tier.as_deref(), Some("strike"));

        // A code the student has already used is STILL ready to activate: doing
        // so restores their access. Reporting it as not-ready would turn every
        // reinstall into a support call.
        let reused = classify_lookup(&LookupResponse {
            status: LookupStatus::AlreadyUsed,
            tier: None,
            expires_at: None,
            message: None,
        });
        assert!(reused.ready, "an already-used code must still be activatable");

        // ...but a code held by a device that has NOT signed out is not, because
        // `/api/activate` refuses it with 409. The two answers are the hub's, and
        // `a_redeemed_code_is_refused_on_a_second_device` pins the hook they come
        // from; this pins the reading of them.
        let elsewhere = classify_lookup(&LookupResponse {
            status: LookupStatus::BoundOther,
            tier: None,
            expires_at: None,
            message: None,
        });
        assert!(
            !elsewhere.ready,
            "a code in use on another device must not be offered as ready: activation will \
             refuse it, and the student would spend an attempt learning that"
        );
        assert!(
            elsewhere.message.contains("another device"),
            "the screen must say WHERE the code is in use, not merely that it is: {}",
            elsewhere.message
        );

        // THE REGRESSION THIS PINS: an unrecognised status must not block.
        //
        // It used to return `ready: false`, which meant a client meeting a hub
        // whose status vocabulary had moved ahead of it could never activate at
        // all — and could not update out of it either, because the updater runs
        // behind this gate. Found live 2026-10-03 when the hub began sending
        // `already_used` to clients that only knew the old names.
        let unknown = classify_lookup(&LookupResponse {
            status: LookupStatus::Unknown,
            tier: None,
            expires_at: None,
            message: None,
        });
        assert!(
            unknown.ready,
            "an unknown lookup status must fall through to activation, not block it"
        );
    }

    /// The wire names the hub uses for a redeemed code must all be understood.
    ///
    /// `bound_this_device` and `already_used` are the "it is yours, go ahead"
    /// pair; `bound_other` is the "it is somebody else's machine" one. Reading any
    /// of them as `Unknown` is the dead end that stranded reinstalling students on
    /// 2026-10-03, so each is pinned to the variant it must land on — and the two
    /// groups are pinned apart, because swapping them would either promise an
    /// activation that will be refused or refuse one that would have worked.
    #[test]
    fn the_redeemed_status_names_are_both_understood() {
        for name in ["bound_this_device", "already_used"] {
            let parsed: LookupStatus =
                serde_json::from_value(serde_json::json!(name)).expect("a redeemed status must deserialize");
            assert_eq!(
                parsed,
                LookupStatus::AlreadyUsed,
                "`{name}` must map to AlreadyUsed (a code that is yours and awaitable), \
                 not to Unknown"
            );
        }

        let other: LookupStatus =
            serde_json::from_value(serde_json::json!("bound_other")).expect("a frozen status must deserialize");
        assert_eq!(
            other,
            LookupStatus::BoundOther,
            "`bound_other` must not decay to Unknown: Unknown falls through to activation, which \
             would spend an attempt on a code the hub is going to refuse"
        );
    }

    /// A genuinely unknown name still degrades safely — to `Unknown`, which the
    /// classifier now treats as "try anyway", never as a refusal.
    #[test]
    fn a_genuinely_unknown_status_does_not_fail_to_parse() {
        let parsed: LookupStatus =
            serde_json::from_value(serde_json::json!("some_future_status")).expect("must not hard-fail");
        assert_eq!(parsed, LookupStatus::Unknown);
    }

    /// The checksum must agree with the **deployed hub**, not merely with
    /// itself. A client that computes a different checksum accepts codes the
    /// hub rejects (or worse, rejects codes the hub will honour), and every
    /// printed card becomes unreliable.
    ///
    /// Verified against the live hub on 2026-09-25:
    ///
    ///   RQ-ZVY6-7NSD-X9X2-T -> {"status":"not_found"}      (checksum passed)
    ///   RQ-ZVY6-7NSD-X9X2-A -> {"status":"not_found","message":"Invalid code format"}
    ///
    /// That pair is the contract: same shape, one character different in the
    /// checksum position, and the hub's answer flips from "not found" to
    /// "invalid format". These assertions encode it without a network call.
    #[test]
    fn checksum_agrees_with_the_deployed_hub() {
        assert!(
            validate_code("RQ-ZVY6-7NSD-X9X2-T").is_ok(),
            "the hub reached the database lookup for this code, so its checksum is valid"
        );
        assert_eq!(
            validate_code("RQ-ZVY6-7NSD-X9X2-A"),
            Err(CodeError::ChecksumFailed),
            "the hub answered 'Invalid code format' for this code; we must reject it locally too"
        );
    }

    /// The hub's own wording wins when it sends one — it is the message a
    /// support conversation will quote.
    #[test]
    fn a_hub_message_is_shown_verbatim() {
        let check = classify_lookup(&LookupResponse {
            status: LookupStatus::Suspended,
            tier: None,
            expires_at: None,
            message: Some("This code has been suspended — contact your middleman".into()),
        });
        assert_eq!(check.message, "This code has been suspended — contact your middleman");
    }
}
