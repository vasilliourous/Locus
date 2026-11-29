use crate::core::{CoreManager, handle, manager::RunningMode};
use anyhow::Result;
use async_trait::async_trait;
use clash_verge_logging::{Type, logging};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::Manager as _;

/// Chrysalis's application identity. This is the app-data directory name, and it
/// is also what the privileged Service uses to recognise this app: on Windows the
/// owner SID of this directory plus the token file inside it are the
/// credentials the Service checks. See `core::owner_identity`.
///
/// **MOVED FROM `com.locus.client` ON 2026-11-25, and the move is safe for one
/// specific reason: this value is *read*, never compiled into anything that
/// outlives the install.** The update path does not depend on it — the updater is
/// handed a URL by the hub and verifies the bytes against the compiled-in
/// minisign pubkey, neither of which names the identifier (`/api/update` emits no
/// identifier field at all). What it DOES decide is where the activation code,
/// device fingerprint and tier live, which is why the previous value had to stay
/// adoptable: [`LEGACY_APP_IDS`] carries it, and
/// [`migrate_legacy_app_data_dir`] renames the old root on first launch.
///
/// **Ordering is load-bearing.** The adoption runs in `lib::run` *before* the
/// Windows owner repair, the singleton lock and the logger, because all three
/// resolve paths through this root. See the comment there.
#[cfg(not(feature = "verge-dev"))]
pub static APP_ID: &str = "com.chrysalis.client";
/// **DEPRECATED ALIAS — `locus-backup` is retained on purpose, and it is NOT the
/// same kind of name as [`APP_ID`].**
///
/// [`APP_ID`] is a directory *this app* creates and reads on the local disk, so
/// [`migrate_legacy_app_data_dir`] renames it on first launch and the move is
/// invisible. This constant is not that: it is the remote collection name used in
/// WebDAV paths (`{BACKUP_DIR}/{file}` in `core::backup`), so it names a directory
/// on a **server this product does not control**.
///
/// Renaming it would not migrate anything — it would point at a collection that
/// does not exist, so `mkcol` creates an empty one and every backup a user has
/// already uploaded becomes invisible to the app while remaining in their
/// storage. That is indistinguishable from data loss, and there is no migration
/// path short of enumerating and moving every user's remote files.
///
/// It appears in no user-facing string — the product is `Chrysalis` everywhere a
/// person sees it — so a rename buys nothing but the risk above. Retires when a
/// deliberate backup-location migration ships, with the remote move as part of
/// it, never before.
#[cfg(not(feature = "verge-dev"))]
pub static BACKUP_DIR: &str = "locus-backup";

#[cfg(feature = "verge-dev")]
pub static APP_ID: &str = "com.chrysalis.client.dev";
/// The dev channel keeps its own remote collection so a dev build cannot write
/// into a release user's backup directory. Same retention reason as the release
/// value above.
#[cfg(feature = "verge-dev")]
pub static BACKUP_DIR: &str = "locus-backup-dev";

/// Application identities this product used BEFORE it was Chrysalis.
///
/// Kept so one launch can adopt an existing data directory rather than
/// abandoning it — see [`migrate_legacy_app_data_dir`]. These are historical
/// literals: nothing writes them any more, and they must not be "tidied" into
/// the current [`APP_ID`], because then the migration would have nothing to
/// look for.
///
/// **ORDER MATTERS, and the newest first is not a style choice.** The loop in
/// [`adopt_legacy_app_data_dir`] takes the FIRST id that exists, so
/// `com.locus.client` (the fleet's data root until 2026-11-25) must be checked
/// before the Clash Verge Rev one it was itself adopted from. Reversing these
/// would make a machine that never adopted the upstream directory — which is
/// most of them — adopt the wrong one if both are present.
#[cfg(not(feature = "verge-dev"))]
pub(crate) const LEGACY_APP_IDS: &[&str] = &[
    // The identity this product shipped under until the 2026-11-25 move.
    "com.locus.client",
    // The upstream Clash Verge Rev identity the fork was copied from.
    "io.github.clash-verge-rev.clash-verge-rev",
];

/// Development builds live beside the release ones rather than sharing a root.
#[cfg(feature = "verge-dev")]
pub(crate) const LEGACY_APP_IDS: &[&str] = &[
    "com.locus.client.dev",
    "com.locus.client",
    "io.github.clash-verge-rev.clash-verge-rev.dev",
    "io.github.clash-verge-rev.clash-verge-rev",
];

pub static CLASH_CONFIG: &str = "config.yaml";
pub static VERGE_CONFIG: &str = "verge.yaml";
pub static PROFILE_YAML: &str = "profiles.yaml";
/// Marks that the one-shot raise of too-short auto-update intervals has already run.
pub static UPDATE_INTERVAL_MIGRATED: &str = ".update-interval-migrated";

/// Uses the same platform data resolver as Tauri, including before its handle exists.
pub fn app_home_dir() -> Result<PathBuf> {
    ::dirs::data_dir()
        .map(|root| root.join(APP_ID))
        .ok_or_else(|| anyhow::anyhow!("Failed to get the app home directory"))
}

/// What the one-time adoption did, if anything.
///
/// A type rather than `Option<PathBuf>` because the two successes are **not**
/// the same event, and collapsing them is how a student ends up on an empty
/// profile set with nothing anywhere saying so:
///
/// - [`Self::Relocated`] — the old root became the current one. The activation
///   code, device fingerprint and tier moved with it.
/// - [`Self::AdoptedAside`] — a current root **already existed**, so the old one
///   was moved to a sibling name instead of being merged or discarded. The data
///   is safe and reachable, but the app is *not* running on it, which means the
///   code it holds may not be the one this device will use. That distinction is
///   the reason this enum exists: the previous `Option<PathBuf>` reported both
///   as "adopted", and only the first is a success the user need not see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataRootAdoption {
    /// The legacy root was renamed into the current one.
    Relocated {
        /// The path that moved.
        from: PathBuf,
        /// The root that was moved out of the way to make room, when the current
        /// one existed but carried no activation code. Renamed, never deleted and
        /// never merged, so anything set up under the broken install is still on
        /// disk — see `sibling_superseded_path`.
        displaced: Option<PathBuf>,
    },
    /// The current root already existed; the legacy root was renamed aside.
    AdoptedAside {
        /// The path that moved.
        from: PathBuf,
        /// Where it now lives.
        to: PathBuf,
    },
}

impl DataRootAdoption {
    /// The path the adoption acted on, for a log line.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Relocated { from, displaced: None } => from.display().to_string(),
            Self::Relocated {
                from,
                displaced: Some(displaced),
            } => format!(
                "{} (the root it replaced is at {})",
                from.display(),
                displaced.display()
            ),
            Self::AdoptedAside { from, to } => format!("{} (moved aside to {})", from.display(), to.display()),
        }
    }

    /// Whether this outcome means the app is NOT running on the adopted data.
    #[must_use]
    pub const fn is_side_adoption(&self) -> bool {
        matches!(self, Self::AdoptedAside { .. })
    }
}

/// Adopts a pre-Chrysalis data directory, once, on the first launch under the
/// current identity.
///
/// WHY THIS EXISTS: `APP_ID` is not a cosmetic string. It is the app-data root,
/// and on Windows it is also how the privileged Service authenticates the app
/// (the root's owner SID plus the token file inside it). Renaming the product
/// therefore orphans a real directory of user state — activation code, device
/// fingerprint, tier, profiles — and, if it happened while the Service was
/// installed, leaves the Service's registration pointing at the old root.
///
/// The rule is deliberately conservative, because the cost of being wrong is a
/// half-copied config directory:
///
///   * Renames rather than copies. `rename` is atomic within a filesystem, so a
///     crash mid-migration cannot leave two half-populated roots. A rename
///     across filesystems fails, and that failure is reported rather than
///     silently degrading to a copy.
///   * Judges by the **activation code**, not by which directory exists. Only
///     one legacy root has ever existed per build flavour, so this is a
///     single-step migration; the list exists so a future identity change can be
///     added without restructuring the call.
///   * **A root that carries an activation code outranks one that does not.**
///     The candidates are not only the identity names (`com.locus.client` and the
///     upstream one) but also the two forms of moved-aside name a cross-grade
///     leaves behind — `<legacy>.migrated-from-…` written by the Windows
///     installer and `<current>.adopted-from-…` written by this module. Each side
///     used to write a suffix the other did not read, so a device that had been
///     through the broken upgrade had its code on disk under a name nothing
///     looked for.
///   * **When the current root exists but holds no code, it is displaced rather
///     than treated as authoritative.** It is renamed to a sibling — never
///     merged, never deleted — and the root that *does* hold the code takes its
///     place. This used to move the code-bearing root aside and start on the
///     empty one, which is the "the code is in neither app" report: nothing was
///     lost, and nothing was reachable.
///   * **A current root that holds a code is never touched.** Anything wrong with
///     it is the hub's to refresh, and a swap could only lose a record that
///     works.
///   * **A signed-out device adopts nothing that holds a code.** The moved-aside
///     roots are never deleted, so they outlive a sign-out; without this a student
///     who signed out would be signed back in on the next launch. The marker is the
///     same one `credential` uses to stop the mirror doing it.
///
/// Returns what happened, so the caller can log it and surface the second case.
pub fn migrate_legacy_app_data_dir() -> Result<Option<DataRootAdoption>> {
    let Some(data_root) = ::dirs::data_dir() else {
        return Ok(None);
    };
    adopt_legacy_app_data_dir(
        &data_root,
        APP_ID,
        LEGACY_APP_IDS,
        crate::chrysalis::credential::is_signed_out(),
    )
}

/// The body of [`migrate_legacy_app_data_dir`], parameterised by root **and by
/// whether the device is signed out** so it can be tested without reading or
/// writing the real user data directory or the real machine-scoped store.
fn adopt_legacy_app_data_dir(
    data_root: &Path,
    app_id: &str,
    legacy_ids: &[&str],
    signed_out: bool,
) -> Result<Option<DataRootAdoption>> {
    let current = data_root.join(app_id);

    let candidates: Vec<PathBuf> = adoption_candidates(data_root, app_id, legacy_ids)
        .into_iter()
        .filter(|path| path.exists())
        // A signed-out device must not adopt a root that still holds a code.
        //
        // The moved-aside roots outlive a sign-out — nothing deletes them, which is
        // the property that makes them recoverable — so without this a student who
        // signed out would be signed back in on the next launch, and their live root
        // renamed aside for the privilege. That is the same resurrection
        // `credential` blocks with `SIGNED_OUT_MARKER` for the mirror; the file on
        // disk needs the same answer. Their other data is untouched: only a root
        // that still carries a code is skipped, and the code is the entitlement they
        // asked to remove.
        .filter(|path| !signed_out || !holds_activation(path))
        .collect();

    // A root that carries the code wins over one that merely exists; among equals
    // the order is [`adoption_candidates`]'. The `exists` filter above must run
    // first, because [`is_effectively_empty`] answers `false` for a path it cannot
    // read and a missing path is not "populated".
    let chosen = candidates
        .iter()
        .find(|path| holds_activation(path))
        .or_else(|| candidates.iter().find(|path| !is_effectively_empty(path)));

    let Some(legacy) = chosen.cloned() else {
        return Ok(None);
    };

    if !current.exists() {
        return match fs::rename(&legacy, &current) {
            Ok(()) => Ok(Some(DataRootAdoption::Relocated {
                from: legacy,
                displaced: None,
            })),
            Err(error) => {
                // Do NOT fall back to a recursive copy here. A partial copy is
                // worse than no migration: the app would start on a truncated
                // profile set and rewrite it, and the original would look like
                // the stale copy. Report it and let the caller decide.
                Err(anyhow::anyhow!(
                    "could not adopt the pre-Chrysalis data directory {legacy:?} as {current:?}: {error}. \
                     Move it manually (the app will otherwise start with an empty profile set)."
                ))
            }
        };
    }

    // ── The current root already exists ──
    //
    // The rule, in one line: a root holding the student's code is the root the app
    // must run on, whichever name it has.
    //
    // Only a DIRECTORY can be displaced. A file (or anything else) sitting where the
    // data root belongs is not a root this code can reason about, and renaming it
    // would be the "adopt over an occupied destination" case the guard below exists
    // to refuse — `a_file_where_the_root_belongs_is_not_displaced_by_a_code_bearing_root`
    // pins that. The code-bearing root is then left where it is, recoverable by hand.
    if current.is_dir() && !holds_activation(&current) && holds_activation(&legacy) {
        return displace_and_relocate(&current, &legacy);
    }

    // Nothing to gain from the candidate. A copy that was already moved aside stays
    // exactly where it is — moving it again would grow the name by one suffix per
    // launch. Only an identity's own root is worth setting aside, and only when it
    // holds something.
    if is_moved_aside_copy(&legacy, app_id, legacy_ids) || is_effectively_empty(&legacy) {
        return Ok(None);
    }

    let legacy_id = legacy.file_name().and_then(|name| name.to_str()).unwrap_or("data");
    let aside = sibling_adoption_path(&current, legacy_id);
    match fs::rename(&legacy, &aside) {
        Ok(()) => Ok(Some(DataRootAdoption::AdoptedAside {
            from: legacy,
            to: aside,
        })),
        Err(error) => Err(anyhow::anyhow!(
            "found the pre-Chrysalis data directory {legacy:?} but could not move it aside as \
             {aside:?}: {error}. Its contents (including the activation code) are still there; \
             move it manually."
        )),
    }
}

/// Puts a root that carries the entitlement where the app reads it, keeping the
/// root it replaces.
///
/// Reached when the candidate holds a code and the current root does not: the
/// state a cross-grade leaves behind when the new build was started once and made
/// itself a config with no code in it.
fn displace_and_relocate(current: &Path, legacy: &Path) -> Result<Option<DataRootAdoption>> {
    let displaced = if is_effectively_empty(current) {
        // Nothing inside to keep, and renaming would leave an empty folder beside
        // every repaired install. `remove_dir` refuses a non-empty directory, so
        // this cannot disagree with the check above about whether data is at risk.
        fs::remove_dir(current).map_err(|error| {
            anyhow::anyhow!(
                "found the pre-Chrysalis data directory {legacy:?} with an activation code but could not \
                 clear the empty {current:?} out of the way: {error}. Nothing has been deleted."
            )
        })?;
        None
    } else {
        let aside = sibling_superseded_path(current);
        fs::rename(current, &aside).map_err(|error| {
            anyhow::anyhow!(
                "found the pre-Chrysalis data directory {legacy:?} with an activation code but could not \
                 move {current:?} aside as {aside:?}: {error}. Nothing has been deleted; its contents \
                 are still in place."
            )
        })?;
        Some(aside)
    };

    match fs::rename(legacy, current) {
        Ok(()) => Ok(Some(DataRootAdoption::Relocated {
            from: legacy.to_path_buf(),
            displaced,
        })),
        Err(error) => {
            // Put the current root back before reporting: a device with no root at
            // all is worse than one on the wrong root, so this is attempted even
            // though the error already ends this launch's migration.
            let restored = match &displaced {
                Some(aside) => fs::rename(aside, current).is_ok(),
                None => true,
            };
            let recovery = if restored {
                "The current data folder is back where it was.".to_owned()
            } else {
                format!(
                    "The current data folder is at {}. Move it back by hand.",
                    displaced
                        .as_ref()
                        .map_or_else(String::new, |aside| aside.display().to_string())
                )
            };
            Err(anyhow::anyhow!(
                "found the pre-Chrysalis data directory {legacy:?} with an activation code but could not \
                 move it into place at {current:?}: {error}. {recovery}"
            ))
        }
    }
}

/// Every path that could be holding this device's pre-Chrysalis data, in
/// preference order.
///
/// Three families, because three writers existed and all of them ran on devices
/// that still exist:
///
///   * `<legacy_id>` — the identity's own root, from before the move;
///   * `<legacy_id>.migrated-from-…` — the Windows installer's moved-aside form
///     (`packages/windows/migrate-predecessor.nsh`);
///   * `<app_id>.adopted-from-<legacy_id>` — this module's.
///
/// Matching both aside forms is the repair, so it must not depend on either writer
/// being changed — the deployed installers already ran.
fn adoption_candidates(data_root: &Path, app_id: &str, legacy_ids: &[&str]) -> Vec<PathBuf> {
    let ids: Vec<&str> = legacy_ids.iter().copied().filter(|id| *id != app_id).collect();
    let mut out: Vec<PathBuf> = ids.iter().map(|id| data_root.join(id)).collect();

    // Sorted so the choice between two aside copies of the same identity is
    // deterministic rather than whatever `read_dir` happened to return.
    let mut names: Vec<String> = match fs::read_dir(data_root) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
            .collect(),
        // No directory yet. The exact names above still cover a first install, and
        // the caller's `exists` filter drops the ones that are absent.
        Err(_) => Vec::new(),
    };
    names.sort();

    for id in &ids {
        let prefix = format!("{id}.migrated-from-");
        out.extend(
            names
                .iter()
                .filter(|name| name.starts_with(&prefix))
                .map(|name| data_root.join(name)),
        );
    }
    let prefix = format!("{app_id}.adopted-from-");
    out.extend(
        names
            .iter()
            .filter(|name| name.starts_with(&prefix))
            .map(|name| data_root.join(name)),
    );
    out
}

/// Whether this directory holds an activation code — the one thing a cross-grade
/// must not lose.
///
/// Reads `verge.yaml` directly rather than through [`crate::config::Config`],
/// because the adoption runs before the config singleton exists (`lib::run`).
///
/// A file that cannot be parsed counts as **holding** a code. Same rule as
/// [`is_effectively_empty`]: the cost of leaving an unreadable root alone is
/// nothing, and the cost of displacing one that did hold the code is a purchase.
fn holds_activation(root: &Path) -> bool {
    #[derive(serde::Deserialize)]
    struct Record {
        activation_code: Option<String>,
    }

    let path = root.join(VERGE_CONFIG);
    let Ok(text) = fs::read_to_string(&path) else {
        // Absent is entitlement-free; present-but-unreadable is not. Same rule as
        // [`is_effectively_empty`]: never decide on the student's behalf when the
        // look itself failed.
        return path.exists();
    };
    match serde_yaml_ng::from_str::<Record>(&text) {
        Ok(record) => record
            .activation_code
            .as_deref()
            .is_some_and(|code| !code.trim().is_empty()),
        Err(_) => true,
    }
}

/// Whether `path` is a name this module or the installer gave a root it moved
/// aside, rather than an identity's own root.
fn is_moved_aside_copy(path: &Path, app_id: &str, legacy_ids: &[&str]) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    name.starts_with(&format!("{app_id}.adopted-from-"))
        || legacy_ids
            .iter()
            .any(|id| name.starts_with(&format!("{id}.migrated-from-")))
}

/// Whether a directory exists but holds nothing a person would miss.
///
/// Deliberately strict: only a directory with no entries at all counts. Anything
/// with a file or a subdirectory in it is treated as real data, even if a future
/// build would consider it disposable — the cost of moving an uninteresting
/// directory aside is one stray folder, and the cost of the opposite is a
/// student's paid code.
fn is_effectively_empty(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        // Unreadable is NOT empty. An unreadable directory is exactly the case
        // where deciding on the student's behalf is least defensible.
        Err(_) => false,
    }
}

/// The sibling name an already-existing root gets moved to.
///
/// Deterministic rather than random, so a second launch finds the same name
/// instead of accumulating copies. The suffix is the *legacy* id, so the folder
/// names the product whose data it holds — the only thing a person looking at
/// their data directory can act on.
fn sibling_adoption_path(current: &Path, legacy_id: &str) -> PathBuf {
    let name = current.file_name().and_then(|name| name.to_str()).unwrap_or("data");
    current.with_file_name(format!("{name}.adopted-from-{legacy_id}"))
}

/// Where the root the adoption replaces is kept.
///
/// Deterministic for the same reason as [`sibling_adoption_path`], and named for
/// what it is: the root that was in place and carried no entitlement. A suffix is
/// added when the name is already taken, because a device can hold more than one
/// disconnected root — an installer copy and a client copy of the same identity,
/// say — and the alternative is a rename that fails on every launch thereafter.
fn sibling_superseded_path(current: &Path) -> PathBuf {
    let name = current.file_name().and_then(|name| name.to_str()).unwrap_or("data");
    let mut candidate = current.with_file_name(format!("{name}.without-entitlement"));
    let mut index = 2;
    while candidate.exists() {
        candidate = current.with_file_name(format!("{name}.without-entitlement-{index}"));
        index += 1;
    }
    candidate
}

pub fn preinit_app_data_dir() -> Result<PathBuf> {
    app_home_dir()
}

pub fn app_resources_dir() -> Result<PathBuf> {
    let app_handle = handle::Handle::app_handle();

    match app_handle.path().resource_dir() {
        Ok(dir) => Ok(dir.join("resources")),
        Err(e) => {
            logging!(error, Type::File, "Failed to get the resource directory: {e}");
            Err(anyhow::anyhow!("Failed to get the resource directory"))
        }
    }
}

pub fn app_profiles_dir() -> Result<PathBuf> {
    Ok(app_home_dir()?.join("profiles"))
}

pub fn app_icons_dir() -> Result<PathBuf> {
    Ok(app_home_dir()?.join("icons"))
}

pub fn find_target_icons(target: &str) -> Result<Option<String>> {
    let icons_dir = app_icons_dir()?;
    let icon_path = fs::read_dir(&icons_dir)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .find(|path| {
            let prefix_matches = path
                .file_prefix()
                .and_then(|p| p.to_str())
                .is_some_and(|prefix| prefix.starts_with(target));
            let ext_matches = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ico") || ext.eq_ignore_ascii_case("png"));
            prefix_matches && ext_matches
        });

    icon_path.map(|path| path_to_str(&path).map(|s| s.into())).transpose()
}

pub fn app_logs_dir() -> Result<PathBuf> {
    Ok(app_home_dir()?.join("logs"))
}

#[cfg(target_os = "macos")]
pub fn service_logs_root_dir() -> Result<PathBuf> {
    Ok(app_home_dir()?.join("service-logs"))
}

#[cfg(not(target_os = "macos"))]
pub fn service_logs_root_dir() -> Result<PathBuf> {
    app_logs_dir()
}

pub fn app_latest_log() -> Result<PathBuf> {
    Ok(app_logs_dir()?.join("latest.log"))
}

pub fn local_backup_dir() -> Result<PathBuf> {
    let dir = app_home_dir()?.join(BACKUP_DIR);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn clash_path() -> Result<PathBuf> {
    Ok(app_home_dir()?.join(CLASH_CONFIG))
}

pub fn verge_path() -> Result<PathBuf> {
    Ok(app_home_dir()?.join(VERGE_CONFIG))
}

pub fn profiles_path() -> Result<PathBuf> {
    Ok(app_home_dir()?.join(PROFILE_YAML))
}

pub fn update_interval_migrated_path() -> Result<PathBuf> {
    Ok(app_home_dir()?.join(UPDATE_INTERVAL_MIGRATED))
}

#[cfg(target_os = "macos")]
pub fn service_path() -> Result<PathBuf> {
    let res_dir = app_resources_dir()?;
    Ok(res_dir.join("clash-verge-service"))
}

#[cfg(windows)]
pub fn service_path() -> Result<PathBuf> {
    let res_dir = app_resources_dir()?;
    Ok(res_dir.join("clash-verge-service.exe"))
}

pub fn sidecar_log_dir() -> Result<PathBuf> {
    let log_dir = app_logs_dir()?.join("sidecar");
    let _ = std::fs::create_dir_all(&log_dir);

    Ok(log_dir)
}

pub fn service_log_dir() -> Result<PathBuf> {
    let log_dir = service_logs_root_dir()?.join("service");
    let _ = std::fs::create_dir_all(&log_dir);

    Ok(log_dir)
}

pub fn clash_latest_log() -> Result<PathBuf> {
    match *CoreManager::global().get_running_mode() {
        RunningMode::Service => Ok(service_log_dir()?.join("service_latest.log")),
        RunningMode::NotRunning => Ok(sidecar_log_dir()?.join("sidecar_latest.log")),
    }
}

pub fn path_to_str(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| anyhow::anyhow!("failed to get path from {:?}", path))
}

pub fn get_encryption_key() -> Result<Vec<u8>> {
    let app_dir = app_home_dir()?;
    let key_path = app_dir.join(".encryption_key");

    if key_path.exists() {
        fs::read(&key_path).map_err(|e| anyhow::anyhow!("Failed to read encryption key: {}", e))
    } else {
        let mut key = vec![0u8; 32];
        getrandom::fill(&mut key)?;

        if let Some(parent) = key_path.parent() {
            fs::create_dir_all(parent).map_err(|e| anyhow::anyhow!("Failed to create key directory: {}", e))?;
        }
        fs::write(&key_path, &key).map_err(|e| anyhow::anyhow!("Failed to save encryption key: {}", e))?;
        Ok(key)
    }
}

pub fn ipc_path() -> Result<PathBuf> {
    Ok(PathBuf::from(clash_verge_service_ipc::mihomo_ipc_path(
        &crate::core::owner_identity::current_owner_identity()?,
    )))
}

#[cfg(target_os = "macos")]
pub fn sidecar_ipc_path() -> Result<PathBuf> {
    sidecar_ipc_path_for(
        std::path::Path::new(""),
        &crate::core::owner_identity::current_owner_identity()?,
    )
}

#[cfg(not(target_os = "macos"))]
pub fn sidecar_ipc_path() -> Result<PathBuf> {
    Ok(sidecar_ipc_path_for(
        &preinit_app_data_dir()?,
        &crate::core::owner_identity::current_owner_identity()?,
    ))
}

#[cfg(target_os = "linux")]
fn sidecar_ipc_path_for(app_root: &std::path::Path, _identity: &clash_verge_service_ipc::OwnerIdentity) -> PathBuf {
    app_root.join("verge-mihomo.sock")
}

#[cfg(target_os = "macos")]
fn sidecar_ipc_path_for(
    _app_root: &std::path::Path,
    _identity: &clash_verge_service_ipc::OwnerIdentity,
) -> Result<PathBuf> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};

    // SAFETY: A null buffer with size zero asks confstr for the required buffer length.
    let required_len = unsafe { libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, std::ptr::null_mut(), 0) };
    if required_len == 0 {
        return Err(anyhow::anyhow!("macOS per-user temporary directory is unavailable"));
    }

    let mut buffer = vec![0_u8; required_len];
    // SAFETY: buffer is writable for buffer.len() bytes, as required by confstr.
    let written = unsafe { libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, buffer.as_mut_ptr().cast(), buffer.len()) };
    if written == 0 || written > buffer.len() {
        return Err(anyhow::anyhow!("failed to read macOS per-user temporary directory"));
    }

    let root = std::ffi::CStr::from_bytes_until_nul(&buffer)
        .map_err(|_| anyhow::anyhow!("macOS per-user temporary directory is not NUL-terminated"))?;
    #[cfg(feature = "verge-dev")]
    let filename = "verge-mihomo-dev.sock";
    #[cfg(not(feature = "verge-dev"))]
    let filename = "verge-mihomo.sock";
    let path = PathBuf::from(OsStr::from_bytes(root.to_bytes())).join(filename);

    let path_len = path.as_os_str().as_bytes().len();
    if path_len >= 104 {
        return Err(anyhow::anyhow!(
            "macOS Sidecar IPC path is {path_len} bytes, but sockaddr_un.sun_path requires fewer than 104 bytes: {:?}",
            path,
        ));
    }

    Ok(path)
}

#[cfg(windows)]
fn sidecar_ipc_path_for(_app_root: &std::path::Path, identity: &clash_verge_service_ipc::OwnerIdentity) -> PathBuf {
    PathBuf::from(sidecar_pipe_name(identity, cfg!(feature = "verge-dev")))
}

#[cfg(any(windows, test))]
fn sidecar_pipe_name(identity: &clash_verge_service_ipc::OwnerIdentity, is_dev: bool) -> String {
    let flavor = if is_dev { "dev" } else { "release" };
    format!(
        r"\\.\pipe\verge-mihomo-sidecar-{flavor}-{}",
        clash_verge_service_ipc::owner_key(identity)
    )
}

#[cfg(all(test, target_os = "linux"))]
mod ipc_tests {
    use super::sidecar_ipc_path_for;
    use clash_verge_service_ipc::OwnerIdentity;
    use std::path::Path;

    #[test]
    fn sidecar_ipc_stays_in_the_app_root() {
        let identity = OwnerIdentity::Unix { uid: 501, gid: 20 };
        let app_root = Path::new("/home/test/.local/share/io.github.clash-verge-rev.clash-verge-rev");
        let path = sidecar_ipc_path_for(app_root, &identity);

        assert_eq!(path, app_root.join("verge-mihomo.sock"));
        assert_ne!(
            path.to_string_lossy(),
            clash_verge_service_ipc::mihomo_ipc_path(&identity)
        );
    }
}

#[cfg(all(test, target_os = "macos"))]
mod ipc_tests {
    use super::sidecar_ipc_path_for;
    use clash_verge_service_ipc::OwnerIdentity;
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _, path::Path};

    #[test]
    fn sidecar_ipc_ignores_long_app_root_and_fits_sockaddr_un() -> anyhow::Result<()> {
        let identity = OwnerIdentity::Unix { uid: 501, gid: 20 };
        let app_root =
            Path::new("/Users/support/Library/Application Support/io.github.clash-verge-rev.clash-verge-rev.dev");
        let path = sidecar_ipc_path_for(app_root, &identity)?;

        assert!(!path.starts_with(app_root));
        assert!(path.as_os_str().as_bytes().len() < 104);
        #[cfg(feature = "verge-dev")]
        assert_eq!(path.file_name(), Some(OsStr::new("verge-mihomo-dev.sock")));
        #[cfg(not(feature = "verge-dev"))]
        assert_eq!(path.file_name(), Some(OsStr::new("verge-mihomo.sock")));
        assert_eq!(path, sidecar_ipc_path_for(Path::new("/different/root"), &identity)?);
        assert!(path.parent().is_some_and(Path::is_dir));
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod ipc_tests {
    use super::sidecar_ipc_path_for;
    use clash_verge_service_ipc::OwnerIdentity;
    use std::path::Path;

    #[test]
    fn sidecar_ipc_uses_the_current_owners_named_pipe() {
        let identity = OwnerIdentity::Windows {
            sid: "S-1-5-21-1000".to_owned(),
        };
        let path = sidecar_ipc_path_for(Path::new(r"C:\ignored"), &identity);

        assert_eq!(
            path,
            Path::new(&format!(
                r"\\.\pipe\verge-mihomo-sidecar-{}-{}",
                if cfg!(feature = "verge-dev") { "dev" } else { "release" },
                clash_verge_service_ipc::owner_key(&identity)
            ))
        );
    }
}

#[cfg(test)]
mod app_data_migration_tests {
    use super::{APP_ID, DataRootAdoption, LEGACY_APP_IDS, adopt_legacy_app_data_dir};
    use std::fs;

    /// A scratch data root, unique per test so tests can run concurrently.
    struct Scratch {
        root: std::path::PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("chrysalis-migrate-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("create scratch root");
            Self { root }
        }

        fn dir(&self, name: &str) -> std::path::PathBuf {
            self.root.join(name)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// The migration must actually carry the contents across, not just the name —
    /// the whole point is that activation state survives the identity change.
    #[test]
    fn adopts_the_legacy_directory_and_its_contents() {
        let scratch = Scratch::new("adopts");
        let legacy_id = LEGACY_APP_IDS[0];
        let legacy = scratch.dir(legacy_id);
        fs::create_dir_all(legacy.join("profiles")).expect("create legacy root");
        fs::write(legacy.join("verge.yaml"), "activation_code: RQ-AAAA\n").expect("seed legacy file");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("migration runs");

        assert_eq!(
            adopted,
            Some(DataRootAdoption::Relocated {
                from: legacy.clone(),
                displaced: None,
            }),
            "should report what it relocated, and that it was a relocation"
        );
        assert!(!legacy.exists(), "the legacy directory should be gone, not copied");
        let moved = scratch.dir(APP_ID).join("verge.yaml");
        assert!(moved.is_file(), "state must land in the new root");
        assert_eq!(
            fs::read_to_string(&moved).expect("read moved file"),
            "activation_code: RQ-AAAA\n",
            "contents must survive the move"
        );
    }

    /// A non-empty legacy root is **moved aside** when the current root already
    /// holds an activation code of its own.
    ///
    /// THIS IS THE REGRESSION THIS TEST EXISTS FOR. The adoption used to return
    /// early whenever the current root existed, which is the state an update
    /// produces: the new build starts once, creates an empty root, and from then
    /// on every launch declares "already adopted" and leaves the activation code
    /// in a directory nothing reads.
    ///
    /// The code-bearing current root is the half that must never be disturbed —
    /// that is the record the student is actually using. The case where the
    /// current root holds *no* code is [`a_moved_aside_copy_repairs_a_codeless_root`],
    /// which replaces it instead of moving the code aside.
    ///
    /// Demonstrated failing by restoring the early `return Ok(None)` — the
    /// assertions below then see `None` and no sibling directory.
    #[test]
    fn a_populated_legacy_root_is_moved_aside_when_the_current_one_exists() {
        let scratch = Scratch::new("aside");
        let current = scratch.dir(APP_ID);
        fs::create_dir_all(&current).expect("create current root");
        fs::write(current.join("verge.yaml"), "activation_code: RQ-CURRENT\n").expect("seed current file");

        let legacy_id = LEGACY_APP_IDS[0];
        let legacy = scratch.dir(legacy_id);
        fs::create_dir_all(&legacy).expect("create legacy root");
        fs::write(legacy.join("verge.yaml"), "activation_code: RQ-PAID\n").expect("seed legacy");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("migration runs");

        let Some(DataRootAdoption::AdoptedAside { from, to }) = adopted else {
            panic!("a populated legacy root beside a current one must be moved aside, got {adopted:?}");
        };
        assert_eq!(from, legacy);
        assert!(
            to.starts_with(&current) || to.parent() == current.parent(),
            "the aside directory must be a sibling of the current root: {to:?}"
        );
        assert!(
            to.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.contains(legacy_id)),
            "the aside directory must name the product whose data it holds, got {to:?}"
        );
        assert!(
            !legacy.exists(),
            "the legacy root must have moved, not been left in place"
        );
        assert_eq!(
            fs::read_to_string(to.join("verge.yaml")).expect("read aside file"),
            "activation_code: RQ-PAID\n",
            "the code must survive the move — this is the whole point"
        );
        assert_eq!(
            fs::read_to_string(current.join("verge.yaml")).expect("read current file"),
            "activation_code: RQ-CURRENT\n",
            "the current root must not be merged into or overwritten"
        );
    }

    /// The repair: a device whose code was moved aside under the **installer's**
    /// name is put back on it.
    ///
    /// This is the state every device that took 3.5.1/3.5.2 is in — the installer
    /// found a Chrysalis root already present and renamed the Locus root to
    /// `<legacy>.migrated-from-<Product>-<version>`, a name no reader matched. The
    /// current root holds a config (the new build made one on its first launch)
    /// but no code.
    ///
    /// Demonstrated failing by making `holds_activation` answer `false`: the
    /// current root is then never displaced and the code stays stranded.
    #[test]
    fn a_moved_aside_copy_repairs_a_codeless_root() {
        let scratch = Scratch::new("repair-installer");
        let current = scratch.dir(APP_ID);
        fs::create_dir_all(current.join("logs")).expect("create current root");
        fs::write(current.join("verge.yaml"), "clash_core: verge-mihomo\n").expect("seed codeless current");

        let legacy_id = LEGACY_APP_IDS[0];
        let aside = scratch.dir(&format!("{legacy_id}.migrated-from-Locus-3.4.4"));
        fs::create_dir_all(&aside).expect("create moved-aside root");
        fs::write(aside.join("verge.yaml"), "activation_code: RQ-PAID\n").expect("seed code");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("migration runs");

        let Some(DataRootAdoption::Relocated { from, displaced }) = adopted else {
            panic!("a codeless current root must be displaced by the one holding the code, got {adopted:?}");
        };
        assert_eq!(from, aside, "the report must name the root that moved into place");
        let displaced = displaced.expect("the codeless root must be kept, not deleted");
        assert_eq!(
            fs::read_to_string(current.join("verge.yaml")).expect("read current file"),
            "activation_code: RQ-PAID\n",
            "the app must now be reading the root that holds the code"
        );
        assert_eq!(
            fs::read_to_string(displaced.join("verge.yaml")).expect("read displaced file"),
            "clash_core: verge-mihomo\n",
            "the root that was replaced must survive intact"
        );
        assert!(
            displaced.join("logs").is_dir(),
            "nothing in the displaced root may be dropped"
        );
        assert!(
            !aside.exists(),
            "the code-bearing root must have moved, not been copied"
        );
    }

    /// The same repair, for the name **this module** writes.
    ///
    /// Both forms exist in the field — the installer wrote one, and the first
    /// adoption, before this change, wrote the other. Reading only one of them was
    /// the defect, so both are pinned.
    #[test]
    fn a_client_adopted_aside_copy_repairs_a_codeless_root() {
        let scratch = Scratch::new("repair-client");
        let current = scratch.dir(APP_ID);
        fs::create_dir_all(&current).expect("create current root");
        fs::write(current.join("verge.yaml"), "clash_core: verge-mihomo\n").expect("seed codeless current");

        let legacy_id = LEGACY_APP_IDS[0];
        let aside = scratch.dir(&format!("{APP_ID}.adopted-from-{legacy_id}"));
        fs::create_dir_all(&aside).expect("create moved-aside root");
        fs::write(aside.join("verge.yaml"), "activation_code: RQ-PAID\n").expect("seed code");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("migration runs");

        assert!(
            matches!(adopted, Some(DataRootAdoption::Relocated { .. })),
            "a copy moved aside by this module must be adoptable too, got {adopted:?}"
        );
        assert_eq!(
            fs::read_to_string(current.join("verge.yaml")).expect("read current file"),
            "activation_code: RQ-PAID\n"
        );
    }

    /// Running the repair twice must not touch anything the second time.
    ///
    /// The migration runs on every launch, so "safe to re-run" is not a nicety: it
    /// is the property that keeps a repair from becoming an every-start event that
    /// shuffles the student's data directory.
    #[test]
    fn the_repair_is_idempotent() {
        let scratch = Scratch::new("repair-twice");
        let current = scratch.dir(APP_ID);
        fs::create_dir_all(&current).expect("create current root");
        fs::write(current.join("verge.yaml"), "clash_core: verge-mihomo\n").expect("seed codeless current");

        let legacy_id = LEGACY_APP_IDS[0];
        let aside = scratch.dir(&format!("{legacy_id}.migrated-from-Locus-3.4.4"));
        fs::create_dir_all(&aside).expect("create moved-aside root");
        fs::write(aside.join("verge.yaml"), "activation_code: RQ-PAID\n").expect("seed code");

        let first = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("first run");
        assert!(first.is_some(), "the first run must repair");

        let second = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("second run");
        assert_eq!(
            second, None,
            "a repaired device must be a quiet no-op on the next launch"
        );
        assert_eq!(
            fs::read_to_string(current.join("verge.yaml")).expect("read current file"),
            "activation_code: RQ-PAID\n",
            "the second run must not shuffle the root that is now correct"
        );
        let displaced: Vec<_> = fs::read_dir(&scratch.root)
            .expect("read scratch")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains("without-entitlement"))
            .collect();
        assert_eq!(
            displaced.len(),
            1,
            "the displaced root must not be duplicated on every launch"
        );
    }

    /// A current root whose config cannot be read is **not** displaced.
    ///
    /// Fail closed: the cost of leaving it alone is nothing, and the cost of moving
    /// a root that did hold the code is a purchase. A `verge.yaml` that is a
    /// directory is the portable way to make the read fail without depending on
    /// permissions (a root-owned CI runner ignores `chmod 000`).
    #[test]
    fn an_unreadable_config_is_treated_as_holding_the_code() {
        let scratch = Scratch::new("unreadable");
        let current = scratch.dir(APP_ID);
        fs::create_dir_all(current.join("verge.yaml")).expect("create a verge.yaml that cannot be read");

        let legacy_id = LEGACY_APP_IDS[0];
        let aside = scratch.dir(&format!("{legacy_id}.migrated-from-Locus-3.4.4"));
        fs::create_dir_all(&aside).expect("create moved-aside root");
        fs::write(aside.join("verge.yaml"), "activation_code: RQ-PAID\n").expect("seed code");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("migration runs");

        assert_eq!(
            adopted, None,
            "a current root this code cannot read must be left alone, not replaced"
        );
        assert!(aside.exists(), "and the code-bearing root must still be there");
    }

    /// A non-directory at the data-root path is never displaced, even when a
    /// code-bearing root is available.
    ///
    /// The repair only reasons about directories: renaming an unexpected file out
    /// of the way would be the "adopt over an occupied destination" case the
    /// existing guard refuses, and nothing in that state tells us what the file is.
    /// The code-bearing root is left in place and is recoverable by hand.
    #[test]
    fn a_file_where_the_root_belongs_is_not_displaced_by_a_code_bearing_root() {
        let scratch = Scratch::new("file-in-the-way-with-code");
        fs::write(scratch.dir(APP_ID), "not a data root").expect("block the destination");

        let legacy_id = LEGACY_APP_IDS[0];
        let aside = scratch.dir(&format!("{legacy_id}.migrated-from-Locus-3.4.4"));
        fs::create_dir_all(&aside).expect("create moved-aside root");
        fs::write(aside.join("verge.yaml"), "activation_code: RQ-PAID\n").expect("seed code");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("no error");

        assert_eq!(adopted, None, "a non-directory destination must be left alone");
        assert_eq!(
            fs::read_to_string(scratch.dir(APP_ID)).expect("read the file"),
            "not a data root",
            "the file must not have been moved"
        );
        assert!(aside.exists(), "the code-bearing root must still be there");
    }

    /// A **signed-out** device must not be signed back in from a moved-aside root.
    ///
    /// This is the hazard the repair creates, and it is the same one the
    /// `SIGNED_OUT_MARKER` exists for in `chrysalis::credential`: a moved-aside root
    /// is never deleted, so it outlives a sign-out, and a rule of "a root with a code
    /// wins" would undo the student's explicit removal on the next launch — and
    /// rename their live root aside while doing it.
    ///
    /// Demonstrated failing by hard-coding `signed_out` to `false`: the code is
    /// adopted back and the current root is displaced.
    #[test]
    fn a_signed_out_device_does_not_adopt_its_code_back() {
        let scratch = Scratch::new("signed-out");
        let current = scratch.dir(APP_ID);
        fs::create_dir_all(&current).expect("create current root");
        fs::write(current.join("verge.yaml"), "clash_core: verge-mihomo\n").expect("seed signed-out current");

        let legacy_id = LEGACY_APP_IDS[0];
        let aside = scratch.dir(&format!("{legacy_id}.migrated-from-Locus-3.4.4"));
        fs::create_dir_all(&aside).expect("create moved-aside root");
        fs::write(aside.join("verge.yaml"), "activation_code: RQ-PAID\n").expect("seed code");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, true).expect("migration runs");

        assert_eq!(
            adopted, None,
            "a signed-out device must adopt nothing, so nothing is resurrected"
        );
        assert!(
            !fs::read_to_string(current.join("verge.yaml"))
                .unwrap_or_default()
                .contains("RQ-PAID"),
            "the code must not appear in the root the app reads"
        );
        assert!(aside.exists(), "and the aside root is left untouched");
    }

    /// A second displacement must not fail because the first name is taken.
    ///
    /// A device can hold two disconnected roots of the same identity — an installer
    /// copy and a client copy — so `.without-entitlement` can already exist when the
    /// next swap needs a name. The suffix keeps that from becoming a rename that
    /// errors on every launch thereafter.
    #[test]
    fn a_second_displacement_does_not_collide() {
        let scratch = Scratch::new("displace-twice");
        let current = scratch.dir(APP_ID);
        fs::create_dir_all(current.join("logs")).expect("create current root");
        fs::write(current.join("verge.yaml"), "clash_core: verge-mihomo\n").expect("seed codeless current");

        // The name the first displacement would have used is already occupied.
        fs::create_dir_all(scratch.dir(&format!("{APP_ID}.without-entitlement"))).expect("occupy the first name");

        let legacy_id = LEGACY_APP_IDS[0];
        let aside = scratch.dir(&format!("{legacy_id}.migrated-from-Locus-3.4.4"));
        fs::create_dir_all(&aside).expect("create moved-aside root");
        fs::write(aside.join("verge.yaml"), "activation_code: RQ-PAID\n").expect("seed code");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false)
            .expect("a taken aside name must not be an error");

        let Some(DataRootAdoption::Relocated { displaced, .. }) = adopted else {
            panic!("the repair must still run, got {adopted:?}");
        };
        let displaced = displaced.expect("the codeless root must be kept");
        assert!(
            displaced.to_string_lossy().contains("without-entitlement-2"),
            "the collision must take the next free name, got {displaced:?}"
        );
        assert!(displaced.join("verge.yaml").is_file());
    }

    /// An *empty* legacy root beside a current one is a quiet no-op.
    ///
    /// Without this, every launch would litter the data directory with an empty
    /// `....adopted-from-...` folder, and a second run would find the first one's
    /// leftovers and keep going.
    #[test]
    fn an_empty_legacy_root_is_not_worth_moving_aside() {
        let scratch = Scratch::new("aside-empty");
        fs::create_dir_all(scratch.dir(APP_ID)).expect("create current root");
        let legacy_id = LEGACY_APP_IDS[0];
        fs::create_dir_all(scratch.dir(legacy_id)).expect("create empty legacy root");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("migration runs");

        assert_eq!(adopted, None, "an empty legacy root carries nothing to preserve");
        assert!(
            scratch.dir(legacy_id).exists(),
            "an empty legacy root is left where it is rather than renamed"
        );
    }

    /// A candidate equal to the current id must never be "adopted": that is a
    /// self-rename, which `fs::rename` reports as success while moving nothing.
    #[test]
    fn the_current_identity_is_never_its_own_candidate() {
        let scratch = Scratch::new("self");
        let current = scratch.dir(APP_ID);
        fs::create_dir_all(&current).expect("create current root");
        fs::write(current.join("verge.yaml"), "keep\n").expect("seed");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, &[APP_ID], false).expect("migration runs");

        assert_eq!(adopted, None);
        assert_eq!(
            fs::read_to_string(current.join("verge.yaml")).expect("read current file"),
            "keep\n",
            "an id equal to the current one must be skipped, not renamed onto itself"
        );
    }

    /// An existing Chrysalis root is never **overwritten or merged into**. This is
    /// what makes it safe to call the migration unconditionally on every launch.
    ///
    /// The legacy root is no longer "left alone", and that change is the point of
    /// [`a_populated_legacy_root_is_moved_aside_when_the_current_one_exists`]: the
    /// old assertion here (`assert!(legacy.exists())`) encoded the defect. Leaving
    /// a populated legacy root in place is safe for the current launch and fatal
    /// for the student, because nothing ever looks at that directory again.
    #[test]
    fn never_overwrites_an_existing_chrysalis_root() {
        let scratch = Scratch::new("idempotent");
        let current = scratch.dir(APP_ID);
        fs::create_dir_all(&current).expect("create current root");
        fs::write(current.join("verge.yaml"), "current\n").expect("seed current file");

        let legacy_id = LEGACY_APP_IDS[0];
        let legacy = scratch.dir(legacy_id);
        fs::create_dir_all(&legacy).expect("create legacy root");
        fs::write(legacy.join("verge.yaml"), "legacy\n").expect("seed legacy file");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("migration runs");

        assert!(
            matches!(adopted, Some(DataRootAdoption::AdoptedAside { .. })),
            "a populated legacy root beside a current one is preserved aside, got {adopted:?}"
        );
        assert_eq!(
            fs::read_to_string(current.join("verge.yaml")).expect("read current file"),
            "current\n",
            "the current root must be left exactly as it was — this is the half that \
             must never change, because merging two profile sets is worse than either"
        );
        assert!(
            !legacy.exists(),
            "the legacy root must have moved aside rather than being left where nothing reads it"
        );
    }

    /// No legacy directory is the normal first-install case: it must be a quiet
    /// no-op, not an error.
    #[test]
    fn a_fresh_install_is_a_no_op() {
        let scratch = Scratch::new("fresh");
        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("migration runs");
        assert!(adopted.is_none());
        assert!(
            !scratch.dir(APP_ID).exists(),
            "nothing should be created when there is nothing to adopt"
        );
    }

    /// Candidates are tried in order, so a newer legacy identity wins over an
    /// older one when both are somehow present.
    #[test]
    fn prefers_the_first_candidate_that_exists() {
        let scratch = Scratch::new("order");
        let first = "com.example.newer";
        let second = "com.example.older";
        fs::create_dir_all(scratch.dir(second)).expect("create older root");
        fs::write(scratch.dir(second).join("marker"), "older\n").expect("seed older");
        fs::create_dir_all(scratch.dir(first)).expect("create newer root");
        fs::write(scratch.dir(first).join("marker"), "newer\n").expect("seed newer");

        let adopted =
            adopt_legacy_app_data_dir(&scratch.root, APP_ID, &[first, second], false).expect("migration runs");

        assert_eq!(
            adopted,
            Some(DataRootAdoption::Relocated {
                from: scratch.dir(first),
                displaced: None,
            })
        );
        assert_eq!(
            fs::read_to_string(scratch.dir(APP_ID).join("marker")).expect("read adopted marker"),
            "newer\n"
        );
        assert!(scratch.dir(second).exists(), "the unchosen candidate must be untouched");
    }

    /// The identity literals are load-bearing: they are what the migration looks
    /// for. Pinning them here means a careless rename shows up as a test failure
    /// rather than as silently-abandoned user state in the field.
    #[test]
    fn the_upstream_identity_is_still_a_migration_candidate() {
        assert!(
            LEGACY_APP_IDS.contains(&"io.github.clash-verge-rev.clash-verge-rev"),
            "the identity the fork was copied from must remain a candidate, or existing \
             installs will silently start from an empty data root"
        );
        assert!(
            !LEGACY_APP_IDS.contains(&APP_ID),
            "the current identity must not be a migration candidate — it would match a root \
             this build just created"
        );
    }

    /// **THE 2026-11-25 IDENTITY MOVE, PINNED.**
    ///
    /// `APP_ID` moved from `com.locus.client`, and every installed machine has its
    /// activation code, device fingerprint and tier under the old root. This test
    /// asserts the two things that make the move survivable, in the order that
    /// makes it survivable:
    ///
    ///   1. the old id IS a candidate — delete it and every existing install
    ///      starts from an empty profile set and has to re-activate;
    ///   2. it is checked BEFORE the upstream Clash Verge Rev id — the scan takes
    ///      the first candidate that holds a code, and otherwise the first
    ///      non-empty one, so a machine that was never copied from upstream (most
    ///      of them) has no upstream directory, while a machine that HAS one must
    ///      still prefer its own data.
    ///
    /// A test rather than a comment because the failure mode is silent: nothing
    /// errors, the app simply starts empty and the user re-enters their code.
    #[test]
    fn the_pre_move_identity_is_a_candidate_and_precedes_upstream() {
        let moved_from = if cfg!(feature = "verge-dev") {
            "com.locus.client.dev"
        } else {
            "com.locus.client"
        };
        let moved_from_idx = LEGACY_APP_IDS.iter().position(|id| *id == moved_from);
        assert!(
            moved_from_idx.is_some(),
            "`{moved_from}` must stay a migration candidate: it is the data root every \
             install before 2026-11-25 writes its activation code, device fingerprint and \
             tier into. Without it those installs start from an empty root."
        );

        let upstream = if cfg!(feature = "verge-dev") {
            "io.github.clash-verge-rev.clash-verge-rev.dev"
        } else {
            "io.github.clash-verge-rev.clash-verge-rev"
        };
        if let Some(upstream_idx) = LEGACY_APP_IDS.iter().position(|id| *id == upstream) {
            assert!(
                moved_from_idx.expect("asserted above") < upstream_idx,
                "the pre-move identity must be tried BEFORE {upstream}: the adoption loop \
                 takes the first candidate that exists, and preferring the upstream \
                 directory would hand an install someone else's old profile set. \
                 Actual order: {LEGACY_APP_IDS:?}"
            );
        }
    }

    /// The release identity and the dev identity must not be reachable from each
    /// other's candidate list, or a dev build would adopt a release data root (or
    /// the reverse) and two installations would fight over one directory.
    #[test]
    fn the_other_channels_identity_is_not_a_candidate() {
        let other = if cfg!(feature = "verge-dev") {
            "com.chrysalis.client"
        } else {
            "com.chrysalis.client.dev"
        };
        assert!(
            !LEGACY_APP_IDS.contains(&other),
            "`{other}` belongs to the other channel and must never be adopted — the two \
             roots are deliberately separate"
        );
    }

    /// The migration must not silently degrade into a copy. A rename that cannot
    /// happen is reported so the user can move the directory by hand, instead of
    /// losing data to a half-written root.
    ///
    /// The failure is provoked the only way it can happen in practice on a
    /// same-filesystem rename: by making the destination un-renamable. An
    /// unwritable parent directory gives EACCES on the rename without the
    /// destination existing, which is exactly the "current root missing but the
    /// move failed" path.
    ///
    /// The legacy root holds a file because a root with nothing in it is not a
    /// candidate at all — there is nothing to adopt and nothing to report.
    #[test]
    #[cfg(unix)]
    fn a_failed_rename_is_reported_rather_than_copied() {
        use std::os::unix::fs::PermissionsExt as _;

        let scratch = Scratch::new("rename-failure");
        let legacy_id = LEGACY_APP_IDS[0];
        let legacy = scratch.dir(legacy_id);
        fs::create_dir_all(&legacy).expect("create legacy root");

        // Make the data root read-only so the rename into it cannot proceed.
        // Skipped when running as root, where permissions do not apply.
        fs::write(legacy.join("marker"), "paid\n").expect("seed legacy file");
        let original = fs::metadata(&scratch.root).expect("stat scratch root").permissions();
        fs::set_permissions(&scratch.root, fs::Permissions::from_mode(0o555)).expect("chmod scratch root");

        let result = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false);

        // Restore before asserting so the Drop cleanup can still remove the tree.
        fs::set_permissions(&scratch.root, original).expect("restore scratch root permissions");

        if unsafe { libc::geteuid() } == 0 {
            // root ignores the directory bits, so the failure cannot be provoked.
            return;
        }

        assert!(
            result.is_err(),
            "a rename that cannot happen must be an error, not a silent copy"
        );
        assert!(legacy.exists(), "the original must be left intact for a manual move");
    }

    /// A stale file (not a directory) sitting where the app data root belongs is
    /// treated as "the current root exists" and nothing is adopted.
    ///
    /// This pins the guard's actual predicate, which is `exists()` rather than
    /// `is_dir()`. That is the safe choice: the alternative would try to rename a
    /// directory over an unexpected file, and the app would then fail to start on
    /// a data root that is not a directory — a worse outcome than skipping an
    /// adoption the user can perform by hand.
    #[test]
    fn a_file_where_the_root_belongs_skips_the_migration() {
        let scratch = Scratch::new("file-in-the-way");
        let legacy_id = LEGACY_APP_IDS[0];
        let legacy = scratch.dir(legacy_id);
        fs::create_dir_all(&legacy).expect("create legacy root");
        fs::write(scratch.dir(APP_ID), "not a data root").expect("block the destination");

        let adopted = adopt_legacy_app_data_dir(&scratch.root, APP_ID, LEGACY_APP_IDS, false).expect("no error");

        assert!(adopted.is_none(), "an occupied destination is not adopted over");
        assert!(legacy.exists(), "the legacy directory must be left intact");
    }
}

#[async_trait]
pub trait PathBufExec {
    async fn remove_if_exists(&self) -> Result<()>;
}

#[async_trait]
impl PathBufExec for PathBuf {
    async fn remove_if_exists(&self) -> Result<()> {
        if self.exists() {
            tokio::fs::remove_file(self).await?;
            logging!(debug, Type::File, "Removed file: {:?}", self);
        }
        Ok(())
    }
}

#[cfg(test)]
mod windows_pipe_name_tests {
    use super::sidecar_pipe_name;
    use clash_verge_service_ipc::OwnerIdentity;

    #[test]
    fn windows_sidecar_pipe_separates_dev_and_release_for_the_same_owner() {
        let identity = OwnerIdentity::Windows {
            sid: "S-1-5-21-1000".to_owned(),
        };
        let owner_key = clash_verge_service_ipc::owner_key(&identity);

        assert_eq!(
            sidecar_pipe_name(&identity, false),
            format!(r"\\.\pipe\verge-mihomo-sidecar-release-{owner_key}")
        );
        assert_eq!(
            sidecar_pipe_name(&identity, true),
            format!(r"\\.\pipe\verge-mihomo-sidecar-dev-{owner_key}")
        );
    }
}
