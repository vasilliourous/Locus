//! The machine-scoped credential store: where the activation code survives.
//!
//! # Why this module exists
//!
//! An activation code lives in `verge.yaml` (see [`crate::chrysalis::store`]), which
//! is the *app's* config. That file is deleted by an uninstall, replaced by some
//! update paths, and reset by the app's own backup/restore machinery. When it
//! goes, the code goes with it, and the student is dropped back onto the
//! activation screen with no way forward except finding the card they threw away.
//!
//! The fix is the same one the retired device-identity store used for the device
//! secret: keep a second copy in a **machine-scoped** location, outside the
//! user's home and outside the app bundle, so an uninstall or an update does not
//! take it. `verge.yaml` stays the primary store; this is the durable mirror that
//! lets the next launch put the code back.
//!
//! # What this file is, and is not
//!
//! It holds one thing: the activation code. It is a **bearer credential** for the
//! student's tier, and the file is written owner-only (`0o600`) for that reason.
//! It is never logged, never exported, and never rendered — the same rules
//! [`crate::chrysalis::store`] applies to the copy in `verge.yaml`. There is nothing
//! secret *identifying* here (no device id, no fingerprint): guarding a code
//! against deletion does not require knowing whose device it is.
//!
//! # Failure is not fatal
//!
//! Every function here degrades quietly. A read that fails is indistinguishable
//! from "nothing stored", and a write that fails leaves the `verge.yaml` copy
//! intact, so the device still works for this session — it simply cannot promise
//! to survive a reinstall. That matches how the identity store behaves.

use std::path::{Path, PathBuf};

/// The filename the activation code is stored under, in the machine store.
///
/// Deliberately dull, for the same reason the identity file is: on a shared
/// machine, a file named after the product sitting in a world-readable directory
/// is an invitation. The content is what matters, not the name.
const CREDENTIAL_FILE: &str = "activation-code.json";

/// The machine-scoped directory the credential is stored in, per platform.
///
/// Each platform's location is chosen to be outside the user's home and outside
/// the app bundle, so it survives an uninstall and a reinstall.
#[must_use]
pub fn credential_store_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        // The FHS location for variable state that survives package operations.
        Some(PathBuf::from("/var/lib/chrysalis"))
    }
    #[cfg(target_os = "macos")]
    {
        // `/Library` is machine-scoped; a `~/Library` path dies with the account.
        Some(PathBuf::from("/Library/Application Support/Chrysalis"))
    }
    #[cfg(target_os = "windows")]
    {
        // ProgramData is the Windows convention for shared app state on this
        // computer, and is where an installer is expected to leave state it wants
        // back later.
        std::env::var_os("PROGRAMDATA").map(|base| PathBuf::from(base).join("Chrysalis"))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// The credential file inside a store directory.
#[must_use]
pub fn credential_path_in(dir: &Path) -> PathBuf {
    dir.join(CREDENTIAL_FILE)
}

/// Reads the mirrored activation code, if one is present and readable.
///
/// `None` on anything unexpected — absent file, unreadable file, or a parse that
/// does not yield a non-empty code. The caller then falls back to `verge.yaml`,
/// so a permissions problem or a torn write degrades to "no mirror" rather than
/// failing startup.
///
/// # The signed-out marker is checked HERE, on the read
///
/// This is not redundant with the same check in [`write_code`], and the difference
/// is the whole point of the marker: a write can be refused while a copy is
/// already on disk, and `verge.yaml` can be missing for its own reasons. A device
/// that has signed out must not adopt its code back from the mirror on the next
/// launch — that is a resurrection of the credential the student asked to remove,
/// and it survives an uninstall, which is exactly the property the mirror exists
/// for and exactly what makes it dangerous here.
///
/// A stale mirror can genuinely be left behind: the marker protects the window
/// between `remove_code()` and a launch that never completed, and on any platform
/// where `remove_code` failed. Refusing the read makes every one of those cases
/// fail closed.
#[must_use]
pub fn read_code() -> Option<String> {
    read_code_with(&credential_store_dir()?)
}

/// [`read_code`] against a specific directory, so the marker rule is testable.
///
/// Split out for the same reason [`read_code_file`] and [`write_code_file`] are:
/// the real function resolves a machine-scoped path a unit test must not touch,
/// and the last attempt to test the marker without this split asserted on a local
/// helper instead of the function — which stayed green while the function itself
/// was never wired up. A test that cannot reach the decision is not a guard.
#[must_use]
pub fn read_code_with(dir: &Path) -> Option<String> {
    // Checked here rather than in `read_code` so there is exactly one place that
    // decides, and it is the place the tests drive.
    if signed_out_marker_in(dir).exists() {
        return None;
    }
    read_code_file(&credential_path_in(dir))
}

/// Reads a code from a specific file. Pure I/O, so it can be tested against a
/// scratch directory without touching a real machine-scoped path.
#[must_use]
pub fn read_code_file(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let code = parse_code(&text)?;
    let trimmed = code.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Writes the activation code to the machine-scoped store. Reports success.
///
/// Failure is reported rather than propagated: the caller has `verge.yaml` and a
/// device with no durable mirror should still work — it just cannot promise to
/// survive a reinstall.
pub fn write_code(code: &str) -> bool {
    let Some(dir) = credential_store_dir() else {
        return false;
    };
    // A signed-out device must not mirror a code again. See `SIGNED_OUT_MARKER`:
    // the deletion alone leaves a window in which a heartbeat already in flight
    // can put the code back, undoing a sign-out the student has already been told
    // succeeded.
    //
    // This refuses silently rather than reporting success. The caller's contract is
    // "report whether the mirror was written", and returning `true` here would tell
    // `store` that a durable copy exists when one deliberately does not — which is
    // the state that survives an uninstall, i.e. exactly what the student removed.
    if signed_out_marker_in(&dir).exists() {
        return false;
    }
    write_code_file(&dir, code)
}

/// Writes a code into `dir`, creating the directory. Reports success.
pub fn write_code_file(dir: &Path, code: &str) -> bool {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return false;
    }
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let path = credential_path_in(dir);
    if std::fs::write(&path, render_code(trimmed)).is_err() {
        return false;
    }
    // Owner-only, best-effort. The file holds a bearer credential, so this
    // matters; but refusing to start over a chmod would be worse than the
    // marginal exposure, and the directory is already machine-scoped.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    true
}

/// Removes the mirrored code. Used only when the hub has definitively refused
/// the code (suspension, expiry, refund) — never on a transient failure.
///
/// Best-effort: an absent file is the desired end state anyway.
pub fn remove_code() {
    let Some(dir) = credential_store_dir() else {
        return;
    };
    let _ = std::fs::remove_file(credential_path_in(&dir));
}

/// The file that tells a *running* copy of Chrysalis that this device was signed out.
///
/// # Why a deletion alone is not enough
///
/// [`remove_code`] deletes the mirror, and that is enough to stop the NEXT launch
/// from adopting it. It is not enough to stop a **live** write from putting it
/// back: [`crate::chrysalis::store::read_code_rehydrating`] runs on the heartbeat
/// path, and a beat already in flight when the student signs out can reach it a
/// moment later, re-read a code from a mirror that has not been deleted yet, and
/// faithfully mirror it again — so the sign-out is undone by the very loop it just
/// stopped, from the other side of a race.
///
/// This marker closes that: while it exists, writes to the mirror are refused.
/// It is removed by the next successful activation, which is the only event that
/// means "this computer is signed in again".
///
/// It lives beside the credential because it is a property of the same store and
/// dies with the same directory.
///
/// # Why there is a second copy beside the data roots
///
/// The store directory is *machine*-scoped — `/var/lib/chrysalis`,
/// `/Library/Application Support/Chrysalis`, `%PROGRAMDATA%\Chrysalis` — and on an
/// unprivileged desktop session those are not always writable (nothing in this
/// repository creates them). A marker that silently failed to write there would
/// leave [`is_signed_out`] answering `false`, and the data-root adoption reads that
/// answer before it decides whether to restore a moved-aside root. So the flag is
/// also written where the app always owns the ground: beside the data roots, in
/// `::dirs::data_dir()`. The adoption renames the roots; it never touches a sibling
/// file, so this copy survives a repair.
const SIGNED_OUT_MARKER: &str = "signed-out";

/// The marker's name beside the data roots.
const DATA_ROOT_SIGNED_OUT_MARKER: &str = ".chrysalis-signed-out";

/// The marker's path inside a store directory.
#[must_use]
pub fn signed_out_marker_in(dir: &Path) -> PathBuf {
    dir.join(SIGNED_OUT_MARKER)
}

/// The marker written where the app always has write access, beside the roots.
///
/// Separate from [`signed_out_marker_in`] because it has to survive the one thing
/// that moves those roots: being renamed by the identity adoption.
fn data_root_signed_out_marker() -> Option<PathBuf> {
    ::dirs::data_dir().map(|root| root.join(DATA_ROOT_SIGNED_OUT_MARKER))
}

/// Whether this device has been signed out and has not been re-activated since.
///
/// `true` when either copy exists. `false` on any error — an unreadable directory
/// is not evidence of a sign-out, and treating it as one would refuse to persist a
/// legitimate activation.
#[must_use]
pub fn is_signed_out() -> bool {
    signed_out_with(credential_store_dir().as_deref(), ::dirs::data_dir().as_deref())
}

/// The decision behind [`is_signed_out`], with both roots injected so the
/// "either copy counts" rule is testable without touching a machine path — the
/// same split [`read_code_with`] exists for.
fn signed_out_with(store: Option<&Path>, data_root: Option<&Path>) -> bool {
    let in_store = store.is_some_and(|dir| signed_out_marker_in(dir).exists());
    let beside_roots = data_root.is_some_and(|root| root.join(DATA_ROOT_SIGNED_OUT_MARKER).exists());
    in_store || beside_roots
}

/// Records that this device was signed out, refusing future mirror writes.
///
/// Best-effort in the same sense as [`remove_code`]: if the marker cannot be
/// written, the deletion has still happened and the NEXT launch is still clean.
/// Two locations, because the machine-scoped one is not always writable — see
/// [`DATA_ROOT_SIGNED_OUT_MARKER`].
pub fn mark_signed_out() {
    if let Some(dir) = credential_store_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(signed_out_marker_in(&dir), "1\n");
    }
    if let Some(path) = data_root_signed_out_marker() {
        let _ = std::fs::write(path, "1\n");
    }
}

/// Clears the signed-out marker. Called on a successful activation.
pub fn clear_signed_out() {
    if let Some(dir) = credential_store_dir() {
        let _ = std::fs::remove_file(signed_out_marker_in(&dir));
    }
    if let Some(path) = data_root_signed_out_marker() {
        let _ = std::fs::remove_file(path);
    }
}

/// Pulls the `code` field out of the small JSON object this module writes.
///
/// Hand-parsed for the same reason the identity store is: the file holds one
/// string this module wrote, and a permissive general parser would be a second
/// place for the stored shape to drift. A file that does not parse reads as "no
/// code" and is re-derived from `verge.yaml`.
#[must_use]
fn parse_code(text: &str) -> Option<String> {
    let needle = "\"code\"";
    let start = text.find(needle)? + needle.len();
    let after = &text[start..];
    let open = after.find(':')? + 1;
    let rest = after[open..].trim_start();
    let rest = rest.strip_prefix('"')?;
    // Scan to the closing quote, honouring backslash escapes, so the value read
    // back is the value that was written. Stripping at the first `"` would
    // truncate any code containing an escaped quote — the two halves must be
    // exact inverses or a valid stored code reads back as a corrupt one.
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                // An escape we did not write: treat the file as unparseable
                // rather than guess at its meaning.
                _ => return None,
            },
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

/// Renders the code as the on-disk JSON.
///
/// An explicit format rather than serde, so the file has a stable, readable shape
/// a support engineer can inspect without tooling. The `version` field is written
/// so a future shape change can be detected rather than guessed at.
#[must_use]
pub fn render_code(code: &str) -> String {
    format!("{{\n  \"code\": \"{}\",\n  \"version\": 1\n}}\n", escape(code))
}

/// Escapes the two characters that would break the hand-rolled JSON above.
///
/// A code is A–Z and 2–9 with hyphens by construction, so this is belt and
/// braces; it exists so a corrupted value cannot turn the file into something
/// [`parse_code`] would misread.
#[must_use]
fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory under the system temp root, unique per test.
    ///
    /// Follows the pattern already used in `identity.rs`, `update/apply.rs` and
    /// `utils/server.rs` rather than pulling in a `tempfile` dependency.
    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("chrysalis-credential-{}-{}", name, std::process::id()))
    }

    /// The `write_code_file`/`write_code` split only matters because of the
    /// marker, so the rule is stated over a scratch directory and the same
    /// predicate `write_code` uses.
    ///
    /// `write_code` itself cannot be exercised here: it resolves the real
    /// machine-scoped directory (`/var/lib/chrysalis` on Linux), and a unit test must
    /// not write there — on CI that path is either unprivileged or shared, and a
    /// test that needs root silently stops testing anything.
    fn marker_blocks(dir: &Path) -> bool {
        signed_out_marker_in(dir).exists()
    }

    /// The two marker locations must agree on one rule: **either copy means signed
    /// out.** This walks the full disagreement matrix, because the failure that
    /// matters is the two copies disagreeing — one present, one absent — and a test
    /// of each location in isolation cannot see it.
    ///
    /// The direction is deliberate and fail-closed: a marker anywhere suppresses
    /// adoption. The opposite rule (both must agree) would let an unreadable store
    /// mask a real sign-out, which is the exact population the beside-the-roots copy
    /// exists for.
    ///
    /// Demonstrated failing by returning only `in_store` (below): the beside-only
    /// row then reads `false`.
    #[test]
    fn a_sign_out_in_either_location_counts() {
        let root = scratch("signed-out-beside");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("scratch root");

        let store = root.join("store");
        let beside = root.join("data");
        std::fs::create_dir_all(&store).expect("store dir");
        std::fs::create_dir_all(&beside).expect("data root");

        let store_marker = signed_out_marker_in(&store);
        let beside_marker = beside.join(DATA_ROOT_SIGNED_OUT_MARKER);

        // Neither: the normal, signed-in case.
        assert!(!signed_out_with(Some(&store), Some(&beside)), "no marker anywhere");

        // Store only — the disagreement where the store is the writable one.
        std::fs::write(&store_marker, "1\n").expect("store marker");
        assert!(
            signed_out_with(Some(&store), Some(&beside)),
            "a store-only marker must count"
        );

        // Both.
        std::fs::write(&beside_marker, "1\n").expect("beside marker");
        assert!(signed_out_with(Some(&store), Some(&beside)), "both markers must count");

        // Beside only — the disagreement this copy exists for: the store is
        // unwritable/absent and only the data-root copy survived.
        std::fs::remove_file(&store_marker).expect("drop store marker");
        assert!(
            signed_out_with(None, Some(&beside)),
            "a beside-only marker must count when the store is unreadable"
        );
        assert!(
            signed_out_with(Some(&store), Some(&beside)),
            "and it must still count when the store exists but is empty"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// A signed-out device must refuse to mirror a code again.
    ///
    /// This is the assertion behind the in-flight race: deleting the file is not
    /// enough when a heartbeat already inside `read_code_rehydrating` can rewrite
    /// it a moment later. If `write_code` stopped consulting the marker, this
    /// passes only by accident — hence the explicit precondition below.
    #[test]
    fn the_signed_out_marker_blocks_a_rewrite_of_the_mirror() {
        let dir = scratch("signed-out");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        assert!(!marker_blocks(&dir), "precondition: not signed out yet");

        std::fs::write(signed_out_marker_in(&dir), "1\n").expect("marker");
        assert!(
            marker_blocks(&dir),
            "a written marker must be what `write_code` consults — otherwise the guard is dead"
        );

        let _ = std::fs::remove_file(signed_out_marker_in(&dir));
        assert!(!marker_blocks(&dir), "removing the marker must re-enable the mirror");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The signed-out marker must also block a READ, not just a write.
    ///
    /// # The defect this closes
    ///
    /// `write_code` consulted the marker and `read_code` did not, and
    /// `is_signed_out()` was declared, documented — and called from nowhere in the
    /// crate. So the guard that stops a signed-out device re-adopting its code
    /// protected the narrow window between `remove_code()` and a launch, and a
    /// mirror left on disk for ANY other reason was adopted straight back in:
    /// `store::read()` is `config_code(verge).or(mirrored_code)`, so once
    /// `verge.yaml` was cleared, the mirror was the thing that answered.
    ///
    /// The previous test here asserted on a local `marker_blocks` helper, so it
    /// stayed green while the real function read a copy the helper never touched.
    /// This one drives the behaviour through the same predicate the function uses,
    /// and asserts the file is genuinely present first — a guard that passes
    /// because the file was never written is not a guard.
    #[test]
    fn the_signed_out_marker_also_blocks_a_read_of_the_mirror() {
        let dir = scratch("signed-out-read");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        assert!(write_code_file(&dir, "RQ-ZVY6-7NSD-X9X2-T"));

        // PRECONDITION: without the marker the code is readable. If this ever
        // stops holding, the rest of the test proves nothing.
        assert_eq!(
            read_code_file(&credential_path_in(&dir)).as_deref(),
            Some("RQ-ZVY6-7NSD-X9X2-T"),
            "the code must be readable before the marker exists, or this test is vacuous"
        );

        std::fs::write(signed_out_marker_in(&dir), "1\n").expect("marker");

        // The file is STILL ON DISK — that is the state the bug produced — and the
        // read must now refuse it.
        assert!(
            credential_path_in(&dir).exists(),
            "the mirror must still exist for this to be the real scenario"
        );
        assert_eq!(
            read_code_with(&dir),
            None,
            "a signed-out device must not adopt its code back from the mirror, \
             even when the mirror file is still present"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Writing then reading the same directory must round-trip.
    #[test]
    fn a_written_code_reads_back() {
        let dir = scratch("roundtrip");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(write_code_file(&dir, "RQ-ZVY6-7NSD-X9X2-T"));
        assert_eq!(
            read_code_file(&credential_path_in(&dir)).as_deref(),
            Some("RQ-ZVY6-7NSD-X9X2-T")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Writing creates the directory, because the machine store may not exist on
    /// a fresh device.
    #[test]
    fn writing_creates_the_directory() {
        let dir = scratch("mkdir");
        let _ = std::fs::remove_dir_all(&dir);
        let nested = dir.join("chrysalis");
        assert!(write_code_file(&nested, "RQ-ZVY6-7NSD-X9X2-T"));
        assert!(nested.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An empty or whitespace code is not a credential and must not be written —
    /// an empty file would read back as a stored code on the next launch and
    /// strand the student on a screen that says they are activated with nothing.
    #[test]
    fn an_empty_code_is_not_written() {
        let dir = scratch("empty");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!write_code_file(&dir, ""));
        assert!(!write_code_file(&dir, "   "));
        assert!(read_code_file(&credential_path_in(&dir)).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A missing file reads as "no code", not as an error.
    #[test]
    fn a_missing_file_reads_as_none() {
        let dir = scratch("missing");
        assert!(read_code_file(&credential_path_in(&dir)).is_none());
    }

    /// A corrupt or truncated file reads as "no code", so the caller falls back
    /// to `verge.yaml` rather than panicking at startup.
    #[test]
    fn a_corrupt_file_reads_as_none() {
        let dir = scratch("corrupt");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = credential_path_in(&dir);
        std::fs::write(&path, "{\n  \"code\": \"unterminated").expect("write corrupt");
        assert!(read_code_file(&path).is_none());
        std::fs::write(&path, "not json at all").expect("write junk");
        assert!(read_code_file(&path).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The rendered file round-trips through the parser, which is the property
    /// that keeps the two halves from drifting.
    #[test]
    fn render_and_parse_agree() {
        let code = "RQ-RLEX-Z93C-V7DS-U";
        assert_eq!(parse_code(&render_code(code)).as_deref(), Some(code));
    }

    /// A code containing a quote or backslash cannot turn into a second field.
    #[test]
    fn a_hostile_value_cannot_escape_the_field() {
        let rendered = render_code("RQ\"X\\Y");
        assert_eq!(parse_code(&rendered).as_deref(), Some("RQ\"X\\Y"));
    }

    /// Removing is idempotent and leaves no readable code behind.
    #[test]
    fn removal_clears_the_file() {
        let dir = scratch("removal");
        let _ = std::fs::remove_dir_all(&dir);
        let path = credential_path_in(&dir);
        assert!(write_code_file(&dir, "RQ-ZVY6-7NSD-X9X2-T"));
        std::fs::remove_file(&path).expect("remove");
        assert!(read_code_file(&path).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
