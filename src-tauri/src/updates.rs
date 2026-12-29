//! Newer versions of the program: looks for one, fetches it, and installs it when the program
//! ends. Nothing else in the app uses the network.
//!
//! The setup file waits in memory until then, so a window that is open is never touched. The
//! plugin has checked its signature by the time it gets here: only files that were signed with
//! the key of the project are ever started.
//!
//! In Linux an AppImage is one file, which is replaced without a word. A `.deb` belongs to the
//! system: replacing it asks for a password, so that only happens when the user says so.
//!
//! Installing is the last thing that happens before the program ends, so nobody is left to say
//! that it went wrong. A note stays behind instead, and the next start reads it.

use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Manager, async_runtime};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

use crate::{data_dir, settings, test_data_dir};

const TIME_TO_ANSWER: Duration = Duration::from_secs(30);
/// Slow lines exist, and nobody waits for it.
const TIME_TO_DOWNLOAD: Duration = Duration::from_secs(30 * 60);
/// The setup of Windows works by itself, and the old program can be opened again meanwhile.
const TIME_TO_INSTALL: Duration = Duration::from_secs(2 * 60);

const ATTEMPT: &str = "update.json";

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Search {
    /// Downloaded; it will be installed as planned.
    Ready {
        version: String,
        /// Only `Plan::Restart` installs it, because it asks for a password.
        by_hand: bool,
    },
    UpToDate,
    /// The server could not be reached.
    Offline,
    Failed,
    /// This copy was not installed by the setup file, so there is nothing to replace.
    NotInstalled,
}

/// What happens to a version that is ready.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Plan {
    #[default]
    WhenClosed,
    /// When the program closes, which is about to happen; then it starts again.
    Restart,
    Never,
}

/// What the interface has to know before it searches.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Standing {
    /// Nothing is installed when the program closes, because that asks for a password.
    by_hand: bool,
    missed: Option<Missed>,
}

/// A version that was to be installed when the program ended, and is not there.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Missed {
    version: String,
    /// Nothing is broken: the window that asks for the password was closed.
    no_password: bool,
}

/// The note for the next start.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attempt {
    /// The version that was running. If it still is, nothing was installed.
    from: String,
    version: String,
    /// In seconds since 1970.
    at: u64,
    /// `None` until something is known, and always in Windows, where the setup ends this process.
    failure: Option<Failure>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Failure {
    NoPassword,
    Broken,
}

type Installed = Result<(), (Failure, String)>;

#[derive(Default)]
pub struct Updates {
    ready: Mutex<Option<Ready>>,
    plan: Mutex<Plan>,
    /// Two searches at once would download the same file twice.
    search: async_runtime::Mutex<()>,
}

struct Ready {
    update: Update,
    setup: Vec<u8>,
}

impl Updates {
    pub fn plan(&self, plan: Plan) {
        *lock(&self.plan) = plan;
    }
}

/// Tells of a missed version once.
pub fn standing(app: &AppHandle) -> Standing {
    let running = app.package_info().version.to_string();
    Standing {
        by_hand: asks_for_password(bundle_type()),
        missed: data_dir(app)
            .ok()
            .and_then(|dir| take_missed(&dir, &running, now())),
    }
}

fn take_missed(dir: &Path, running: &str, now: u64) -> Option<Missed> {
    let note = settings::read(dir, ATTEMPT).ok()??;
    let attempt: Option<Attempt> = serde_json::from_str(&note).ok();
    let missed = attempt.filter(|attempt| attempt.from == running);
    if let Some(Attempt {
        at, failure: None, ..
    }) = missed
        && now.saturating_sub(at) < TIME_TO_INSTALL.as_secs()
    {
        return None;
    }
    if let Err(error) = fs::remove_file(dir.join(ATTEMPT)) {
        log::warn!("The note about the last update stays: {error}");
    }
    let attempt = missed?;
    log::warn!("Version {} was not installed", attempt.version);
    Some(Missed {
        version: attempt.version,
        no_password: attempt.failure == Some(Failure::NoPassword),
    })
}

fn remember(app: &AppHandle, attempt: &Attempt) {
    let written = data_dir(app).and_then(|dir| {
        let note = serde_json::to_string(attempt).map_err(|error| error.to_string())?;
        settings::write(&dir, ATTEMPT, &note).map_err(|error| error.to_string())
    });
    if let Err(error) = written {
        log::warn!("The next start will not know of this update: {error}");
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

pub async fn search(app: &AppHandle) -> Search {
    if !is_installed() {
        return Search::NotInstalled;
    }
    match find(app).await {
        Ok(Some(version)) => Search::Ready {
            version,
            by_hand: asks_for_password(bundle_type()),
        },
        Ok(None) => Search::UpToDate,
        Err(error) => {
            log::warn!("No newer version could be fetched: {error}");
            if is_offline(&error) {
                Search::Offline
            } else {
                Search::Failed
            }
        }
    }
}

/// Gives the version that is ready now.
async fn find(app: &AppHandle) -> Result<Option<String>, Error> {
    let updates = app.state::<Updates>();
    let _only_one = updates.search.lock().await;
    let updater = app.updater_builder().timeout(TIME_TO_ANSWER).build()?;
    let Some(mut update) = updater.check().await? else {
        // Perhaps the version that was fetched before has been taken back since.
        *lock(&updates.ready) = None;
        return Ok(None);
    };
    let version = update.version.clone();
    let is_here = lock(&updates.ready)
        .as_ref()
        .is_some_and(|ready| ready.update.version == version);
    if !is_here {
        update.timeout = Some(TIME_TO_DOWNLOAD);
        let setup = update.download(|_, _| {}, || {}).await?;
        log::info!("Version {version} is ready ({} bytes)", setup.len());
        *lock(&updates.ready) = Some(Ready { update, setup });
    }
    Ok(Some(version))
}

/// The last thing the program does. Starts the setup, if there is one, and ends the process.
pub fn install_if_ready(app: &AppHandle) {
    let Some(updates) = app.try_state::<Updates>() else {
        return;
    };
    let plan = *lock(&updates.plan);
    let Some(Ready { update, setup }) = lock(&updates.ready).take() else {
        return;
    };
    if !is_wanted(plan, bundle_type()) {
        return;
    }
    log::info!("Installing version {}", update.version);
    let mut attempt = Attempt {
        from: app.package_info().version.to_string(),
        version: update.version.clone(),
        at: now(),
        failure: None,
    };
    remember(app, &attempt);
    let update = update.restart_after_install(plan == Plan::Restart);
    let installed = match install_deb(app, &setup) {
        Some(installed) => installed,
        None => update
            .install(setup)
            .map_err(|error| (Failure::Broken, error.to_string())),
    };
    if let Err((failure, error)) = installed {
        // The old version stays whole. The next start says so, and tries again.
        log::error!("The new version could not be installed: {error}");
        attempt.failure = Some(failure);
        remember(app, &attempt);
    }
    // The setup of Windows opens the program by itself. Elsewhere nobody does, and whoever asked
    // for a restart gets the program back also when no password was given.
    if plan == Plan::Restart && !cfg!(windows) {
        app.cleanup_before_exit();
        tauri::process::restart(&app.env());
    }
}

/// Installs a `.deb` with the password window of the system, which asks once. The plugin goes on
/// asking whoever refuses, in windows of its own. `None`: this is not a `.deb`, or the system
/// has no such window, so the plugin has to find a way.
#[cfg(target_os = "linux")]
fn install_deb(app: &AppHandle, setup: &[u8]) -> Option<Installed> {
    use std::io::ErrorKind;
    use std::process::Command;

    /// What `pkexec` gives when its window was closed (its manual, "RETURN VALUE").
    const DISMISSED: i32 = 126;
    let broken = |error: String| Some(Err((Failure::Broken, error)));

    if bundle_type() != Some(BundleType::Deb) {
        return None;
    }
    // In a folder that everybody can write to, the file could be swapped before it is installed.
    let folder = app.path().app_cache_dir().ok()?;
    let package = folder.join("update.deb");
    if let Err(error) = fs::create_dir_all(&folder).and_then(|()| fs::write(&package, setup)) {
        return broken(error.to_string());
    }
    let status = Command::new("pkexec")
        .args(["dpkg", "-i"])
        .arg(&package)
        .status();
    let _ = fs::remove_file(&package);
    match status {
        Ok(status) if status.success() => Some(Ok(())),
        Ok(status) if status.code() == Some(DISMISSED) => Some(Err((
            Failure::NoPassword,
            "no password was given".to_owned(),
        ))),
        Ok(status) => broken(format!("pkexec: {status}")),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => broken(error.to_string()),
    }
}

#[cfg(not(target_os = "linux"))]
fn install_deb(_: &AppHandle, _: &[u8]) -> Option<Installed> {
    None
}

/// A question for the password while the program closes would come out of nowhere.
fn is_wanted(plan: Plan, bundle: Option<BundleType>) -> bool {
    match plan {
        Plan::Never => false,
        Plan::Restart => true,
        Plan::WhenClosed => !asks_for_password(bundle),
    }
}

fn asks_for_password(bundle: Option<BundleType>) -> bool {
    matches!(bundle, Some(BundleType::Deb | BundleType::Rpm))
}

/// Not while developing, not for a program that was only built, and never during a test, which
/// would replace the program of whoever runs it.
fn is_installed() -> bool {
    bundle_type().is_some() && test_data_dir().is_none()
}

fn is_offline(error: &Error) -> bool {
    matches!(error, Error::Reqwest(cause) if cause.is_connect() || cause.is_timeout())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use polyfinch_files::testing::TempDir;

    #[test]
    fn a_program_that_was_only_built_is_left_alone() {
        assert!(!is_installed());
    }

    #[test]
    fn answers_and_plans_have_the_names_of_the_interface_contract() {
        let json = |search| serde_json::to_string(&search).unwrap();
        let (version, by_hand) = ("0.2.0".to_owned(), true);
        assert_eq!(
            json(Search::Ready { version, by_hand }),
            r#"{"kind":"ready","version":"0.2.0","byHand":true}"#
        );
        for (search, name) in [
            (Search::UpToDate, "upToDate"),
            (Search::Offline, "offline"),
            (Search::Failed, "failed"),
            (Search::NotInstalled, "notInstalled"),
        ] {
            assert_eq!(json(search), format!(r#"{{"kind":"{name}"}}"#));
        }
        for (name, expected) in [
            ("whenClosed", Plan::WhenClosed),
            ("restart", Plan::Restart),
            ("never", Plan::Never),
        ] {
            let plan: Plan = serde_json::from_value(name.into()).unwrap();
            assert_eq!(plan, expected);
        }
    }

    #[test]
    fn what_asks_for_a_password_waits_for_the_button() {
        for (plan, bundle, expected) in [
            (Plan::WhenClosed, BundleType::Nsis, true),
            (Plan::WhenClosed, BundleType::AppImage, true),
            (Plan::WhenClosed, BundleType::Deb, false),
            (Plan::Restart, BundleType::Deb, true),
            (Plan::Never, BundleType::Nsis, false),
            (Plan::Never, BundleType::Deb, false),
        ] {
            assert_eq!(is_wanted(plan, Some(bundle)), expected);
        }
    }

    /// What a start of `running` says, `seconds` after 0.4.0 has tried to install 0.5.0.
    fn next_start(
        dir: &TempDir,
        failure: Option<Failure>,
        running: &str,
        seconds: u64,
    ) -> Option<Missed> {
        let (from, version) = ("0.4.0".to_owned(), "0.5.0".to_owned());
        let attempt = Attempt {
            from,
            version,
            at: 1000,
            failure,
        };
        let note = serde_json::to_string(&attempt).unwrap();
        settings::write(&dir.0, ATTEMPT, &note).unwrap();
        take_missed(&dir.0, running, 1000 + seconds)
    }

    #[test]
    fn the_next_start_says_once_what_was_not_installed() {
        let dir = TempDir::new("missed");
        for (failure, no_password) in [(Failure::NoPassword, true), (Failure::Broken, false)] {
            let version = "0.5.0".to_owned();
            assert_eq!(
                next_start(&dir, Some(failure), "0.4.0", 1),
                Some(Missed {
                    version,
                    no_password
                })
            );
            assert_eq!(take_missed(&dir.0, "0.4.0", 1002), None);
        }
        assert_eq!(dir.files(), [""; 0]);
    }

    #[test]
    fn a_version_that_was_installed_is_not_missed() {
        let dir = TempDir::new("installed");
        assert_eq!(next_start(&dir, None, "0.5.0", 1), None);
        // Somebody has helped with the setup file of a later version.
        assert_eq!(next_start(&dir, Some(Failure::Broken), "0.6.0", 9000), None);
        assert_eq!(dir.files(), [""; 0]);
    }

    #[test]
    fn a_setup_that_may_still_be_working_gets_time() {
        let dir = TempDir::new("working");
        assert_eq!(next_start(&dir, None, "0.4.0", 5), None);
        assert_eq!(dir.files(), [ATTEMPT]);
        let missed = next_start(&dir, None, "0.4.0", 600).unwrap();
        assert!(!missed.no_password);
    }

    #[test]
    fn a_damaged_note_is_thrown_away() {
        let dir = TempDir::new("damaged");
        assert_eq!(take_missed(&dir.0, "0.4.0", 0), None);
        settings::write(&dir.0, ATTEMPT, "{").unwrap();
        assert_eq!(take_missed(&dir.0, "0.4.0", 0), None);
        assert_eq!(dir.files(), [""; 0]);
    }

    #[test]
    fn the_standing_has_the_names_of_the_interface_contract() {
        let missed = Some(Missed {
            version: "0.5.0".to_owned(),
            no_password: true,
        });
        let by_hand = true;
        assert_eq!(
            serde_json::to_string(&Standing { by_hand, missed }).unwrap(),
            r#"{"byHand":true,"missed":{"version":"0.5.0","noPassword":true}}"#
        );
    }

    #[test]
    fn only_a_server_that_cannot_be_reached_counts_as_offline() {
        assert!(!is_offline(&Error::ReleaseNotFound));
        assert!(!is_offline(&Error::EmptyEndpoints));
    }
}
