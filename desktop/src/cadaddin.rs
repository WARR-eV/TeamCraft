//! *Settings → CAD add-ins*: installs, updates and removes the TeamCraft
//! add-in for Autodesk Inventor for this user – what
//! `plugins/cad-addins/inventor/install.ps1` does, from the app.
//!
//! The add-in's files are **bundled with the app** in the resource folder
//! [`BUNDLE_DIR`] when the installer was built with them (`desktop/README.md`,
//! *CAD add-in files in the installer*). A build without them says so and
//! installs nothing. No Autodesk file is ever among them.
//!
//! They go to `%APPDATA%\Autodesk\ApplicationPlugins\TeamCraft\`: one folder
//! for every Inventor version from [`OLDEST_INVENTOR`] of this user, without
//! administrator rights.
//!
//! Rules of the folder work:
//!
//! * only the files of [`FILES`] are written or deleted; anything else in the
//!   folder stays;
//! * the new folder is prepared **next to** `ApplicationPlugins` (Inventor
//!   reads every manifest below it) and swapped in by renaming, so a failure
//!   leaves the old installation as it was;
//! * nothing is changed while Inventor runs: it keeps a loaded add-in's files
//!   open;
//! * the policy `CadAddins` = 0 (src/policy.rs) refuses install and update;
//!   removing stays possible;
//! * the policy `CadAddinsRequired` = 1 installs and updates the add-in at
//!   the start of the app ([`keep_installed`]) and refuses removing it;
//! * Inventor's own *Block* of an unsigned add-in (2027) is the user's to
//!   lift in its Add-In Manager – the app never touches it.
//!
//! The logic takes the folders as arguments and is tested on every system;
//! only [`plugin_dir`] and the process check are Windows's.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::Serialize;

use crate::cadlaunch::{compare_versions, Installed};

/// Where the bundled add-in lies below the app's resource folder.
pub const BUNDLE_DIR: &str = "cad-addins/inventor";
/// The oldest Inventor the add-in loads in (.NET 8), as its manifest says.
pub const OLDEST_INVENTOR: u32 = 2025;

/// The add-in's files and whether it cannot do without them – the list of
/// `install.ps1` (a test compares the two).
pub const FILES: [(&str, bool); 8] = [
    ("TeamCraft.Inventor.addin", true),
    ("TeamCraft.Inventor.dll", true),
    ("TeamCraft.Inventor.deps.json", true),
    ("TeamCraft.Inventor.pdb", false),
    ("TeamCraft.Cad.Core.dll", true),
    ("TeamCraft.Cad.Core.pdb", false),
    ("TeamCraft.Cad.Windows.dll", true),
    ("TeamCraft.Cad.Windows.pdb", false),
];
/// The file that names the add-in's version.
const DEPS: &str = "TeamCraft.Inventor.deps.json";

/// Folder work of one kind at a time (two clicks, two windows).
static WORK: Mutex<()> = Mutex::new(());

/// What the plug-in folder holds, compared with the bundled files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// None of the add-in's files.
    None,
    /// Exactly the bundled ones.
    Current,
    /// Complete, but other files than the bundled ones.
    Different,
    /// Complete, of a later version than the bundled one.
    Newer,
    /// Some of the files the add-in needs are missing.
    Incomplete,
    /// Complete; this build bundles no add-in to compare with.
    Unknown,
}

/// One Inventor found on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Inventor {
    pub label: String,
    pub version: String,
    pub supported: bool,
}

/// What *Settings → CAD add-ins* shows.
#[derive(Clone, Debug, Serialize)]
pub struct Status {
    /// This system can have the add-in (Windows with an `%APPDATA%`).
    pub available: bool,
    /// The policy `CadAddins` is 0.
    pub turned_off: bool,
    /// The policy `CadAddinsRequired` is in force (set by the caller).
    pub required: bool,
    /// This build carries the add-in's files.
    pub bundled: bool,
    pub bundled_version: Option<String>,
    pub installed: State,
    pub installed_version: Option<String>,
    pub inventors: Vec<Inventor>,
    /// The plug-in folder, as text.
    pub folder: String,
}

/// `%APPDATA%\Autodesk\ApplicationPlugins\TeamCraft`; `None` off Windows.
pub fn plugin_dir() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let appdata = PathBuf::from(std::env::var_os("APPDATA")?);
    appdata.is_absolute().then(|| plugin_dir_below(&appdata))
}

fn plugin_dir_below(appdata: &Path) -> PathBuf {
    appdata
        .join("Autodesk")
        .join("ApplicationPlugins")
        .join("TeamCraft")
}

/// The Inventor installations, newest first; a version from
/// [`OLDEST_INVENTOR`] on is supported.
pub fn inventors(installed: &[Installed]) -> Vec<Inventor> {
    let mut found: Vec<&Installed> = installed
        .iter()
        .filter(|i| i.family == "inventor")
        .collect();
    found.sort_by(|a, b| compare_versions(&b.version, &a.version));
    found
        .iter()
        .map(|i| Inventor {
            label: i.label.clone(),
            version: i.version.clone(),
            supported: supported(&i.version),
        })
        .collect()
}

fn supported(version: &str) -> bool {
    let year: String = version.chars().take_while(char::is_ascii_digit).collect();
    year.parse::<u32>().is_ok_and(|y| y >= OLDEST_INVENTOR)
}

/// Whether `bundle` holds every file the add-in needs.
pub fn bundled(bundle: &Path) -> bool {
    FILES
        .iter()
        .filter(|(_, required)| *required)
        .all(|(name, _)| bundle.join(name).is_file())
}

/// The add-in's version in `folder`: the .NET build writes it into
/// [`DEPS`] (`libraries` → `TeamCraft.Inventor/0.1.0`).
pub fn version_in(folder: &Path) -> Option<String> {
    let text = fs::read_to_string(folder.join(DEPS)).ok()?;
    let value: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let version = value["libraries"]
        .as_object()?
        .keys()
        .find_map(|k| k.strip_prefix("TeamCraft.Inventor/"))?;
    let plain = !version.is_empty()
        && version.len() <= 32
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    plain.then(|| version.to_string())
}

/// What `target` holds compared with `bundle` (`None`: nothing bundled).
pub fn state(bundle: Option<&Path>, target: &Path) -> State {
    if !FILES.iter().any(|(name, _)| target.join(name).is_file()) {
        return State::None;
    }
    if !bundled(target) {
        return State::Incomplete;
    }
    let Some(bundle) = bundle.filter(|b| bundled(b)) else {
        return State::Unknown;
    };
    // byte for byte: two builds of one version are different add-ins
    let same = FILES.iter().all(|(name, _)| {
        let from = bundle.join(name);
        !from.is_file()
            || matches!((fs::read(&from), fs::read(target.join(name))), (Ok(a), Ok(b)) if a == b)
    });
    if same {
        return State::Current;
    }
    match (version_in(target), version_in(bundle)) {
        (Some(there), Some(here)) if compare_versions(&there, &here).is_gt() => State::Newer,
        _ => State::Different,
    }
}

/// The status from the folders; `target` `None` = not available here.
pub fn status(
    bundle: Option<&Path>,
    target: Option<&Path>,
    installed: &[Installed],
    turned_off: bool,
) -> Status {
    let bundle = bundle.filter(|b| bundled(b));
    let installed_state = target.map_or(State::None, |t| state(bundle, t));
    Status {
        available: target.is_some(),
        turned_off,
        required: false,
        bundled: bundle.is_some(),
        bundled_version: bundle.and_then(version_in),
        installed: installed_state,
        installed_version: target.and_then(version_in),
        inventors: inventors(installed),
        folder: target.map_or_else(String::new, |t| t.display().to_string()),
    }
}

/// The folders next to `ApplicationPlugins` for the swap: the new
/// installation and the one it replaces. Same volume, so renaming works, and
/// outside the folder Inventor searches for manifests.
fn neighbours(target: &Path) -> Result<(PathBuf, PathBuf), String> {
    let autodesk = target
        .parent()
        .and_then(Path::parent)
        .ok_or("The add-in folder has no parent folder.")?;
    Ok((
        autodesk.join("TeamCraft-addin.new"),
        autodesk.join("TeamCraft-addin.old"),
    ))
}

/// Refuses a `folder` that is a file or a link: its content is somewhere else.
fn plain_folder(folder: &Path) -> Result<(), String> {
    match fs::symlink_metadata(folder) {
        Ok(m) if !m.is_dir() => Err(format!(
            "{} is not a plain folder – nothing was changed.",
            folder.display()
        )),
        _ => Ok(()),
    }
}

/// Deletes the add-in's files of `folder` – no other – and the folder itself
/// when nothing is left in it.
fn clear(folder: &Path) -> Result<(), String> {
    plain_folder(folder)?;
    for (name, _) in FILES {
        match fs::remove_file(folder.join(name)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(failed(folder, &e)),
        }
    }
    let _ = fs::remove_dir(folder);
    Ok(())
}

/// Moves what is not ours from `from` into `to`, never over an existing file.
fn keep_others(from: &Path, to: &Path) {
    let Ok(entries) = fs::read_dir(from) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let ours = FILES.iter().any(|(f, _)| name.eq_ignore_ascii_case(f));
        let dest = to.join(&name);
        if !ours && fs::symlink_metadata(&dest).is_err() {
            let _ = fs::rename(entry.path(), dest);
        }
    }
}

/// Cleans up after a swap that was interrupted (the app or the computer
/// stopped in the middle).
fn recover(target: &Path, new: &Path, old: &Path) -> Result<(), String> {
    plain_folder(target)?;
    if new.exists() {
        clear(new)?;
    }
    if old.exists() {
        plain_folder(old)?;
        if target.exists() {
            keep_others(old, target);
            clear(old)?;
        } else {
            fs::rename(old, target).map_err(|e| failed(old, &e))?;
        }
    }
    Ok(())
}

fn failed(path: &Path, e: &std::io::Error) -> String {
    format!(
        "Could not change {}: {e}. Close Inventor if it is open and try again.",
        path.display()
    )
}

/// Installs or updates: `bundle` → `target`.
pub fn install(bundle: &Path, target: &Path) -> Result<(), String> {
    let _one = WORK.lock().unwrap_or_else(|e| e.into_inner());
    if !bundled(bundle) {
        return Err("This build of TeamCraft does not carry the add-in files.".into());
    }
    let (new, old) = neighbours(target)?;
    recover(target, &new, &old)?;
    let plugins = target
        .parent()
        .ok_or("The add-in folder has no parent folder.")?;
    fs::create_dir_all(plugins).map_err(|e| failed(plugins, &e))?;
    let prepared = (|| {
        fs::create_dir(&new).map_err(|e| failed(&new, &e))?;
        for (name, _) in FILES {
            let from = bundle.join(name);
            if from.is_file() {
                fs::copy(&from, new.join(name)).map_err(|e| failed(&new, &e))?;
            }
        }
        if target.exists() {
            fs::rename(target, &old).map_err(|e| failed(target, &e))?;
        }
        fs::rename(&new, target).map_err(|e| {
            // back as it was
            let _ = fs::rename(&old, target);
            failed(target, &e)
        })
    })();
    if let Err(e) = prepared {
        let _ = clear(&new);
        return Err(e);
    }
    if old.exists() {
        keep_others(&old, target);
        // what cannot be deleted now is cleaned up the next time
        let _ = clear(&old);
    }
    Ok(())
}

/// Removes the add-in's files from `target`; `true` when the folder stays
/// because it holds other files.
pub fn remove(target: &Path) -> Result<bool, String> {
    let _one = WORK.lock().unwrap_or_else(|e| e.into_inner());
    let (new, old) = neighbours(target)?;
    recover(target, &new, &old)?;
    if !target.exists() {
        return Ok(false);
    }
    // moved away first: a folder in use stays complete
    fs::rename(target, &old).map_err(|e| failed(target, &e))?;
    if let Err(e) = clear(&old) {
        let _ = fs::rename(&old, target);
        return Err(e);
    }
    if old.exists() {
        fs::rename(&old, target).map_err(|e| failed(&old, &e))?;
    }
    Ok(target.exists())
}

/// What the user asked for (*Update* is an install).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Install,
    Remove,
}

/// Why `action` is refused before any file is touched.
pub fn refusal(
    action: Action,
    turned_off: bool,
    inventor_running: bool,
    inventors: &[Inventor],
) -> Option<&'static str> {
    if action == Action::Install {
        if turned_off {
            return Some("Your organization turned off the TeamCraft add-ins.");
        }
        if !inventors.iter().any(|i| i.supported) {
            return Some("No Inventor 2025 or later was found on this computer.");
        }
    }
    inventor_running.then_some(
        "Inventor is running and keeps the add-in's files open. Close Inventor, then try again.",
    )
}

/// Why removing is refused while the policy requires the add-in.
pub fn required_refusal(action: Action, required: bool) -> Option<&'static str> {
    (required && action == Action::Remove)
        .then_some("Your organization requires the TeamCraft add-in on this computer.")
}

/// For the policy `CadAddinsRequired`: installs the bundled add-in when none,
/// an incomplete one or another build is there; a newer one stays. Nothing
/// happens while Inventor runs, without a supported Inventor or without
/// bundled files. `true` when it installed.
pub fn keep_installed(
    bundle: &Path,
    target: &Path,
    inventors: &[Inventor],
    inventor_running: bool,
) -> Result<bool, String> {
    if refusal(Action::Install, false, inventor_running, inventors).is_some() || !bundled(bundle) {
        return Ok(false);
    }
    match state(Some(bundle), target) {
        State::None | State::Different | State::Incomplete => {
            install(bundle, target).map(|()| true)
        }
        State::Current | State::Newer | State::Unknown => Ok(false),
    }
}

/// Whether an `Inventor.exe` runs on this computer. A `tasklist` that does not
/// run counts as no: the swap then fails on files in use and changes nothing.
pub fn inventor_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq Inventor.exe", "/FO", "CSV", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| {
                let answer = String::from_utf8_lossy(&o.stdout);
                !crate::cadlaunch::tasklist_pids(&answer, "Inventor.exe").is_empty()
            })
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A build of the add-in: every file holds `content`, the deps file
    /// names `version`.
    fn build(dir: &Path, version: &str, content: &str) {
        fs::create_dir_all(dir).unwrap();
        for (name, _) in FILES {
            fs::write(dir.join(name), content).unwrap();
        }
        fs::write(
            dir.join(DEPS),
            format!(
                r#"{{"libraries": {{"TeamCraft.Inventor/{version}": {{}}}}, "c": "{content}"}}"#
            ),
        )
        .unwrap();
    }

    fn folders() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("bundle");
        let target = plugin_dir_below(&tmp.path().join("appdata"));
        (tmp, bundle, target)
    }

    fn inventor(version: &str) -> Installed {
        Installed {
            family: "inventor".into(),
            version: version.into(),
            label: format!("Inventor {version}"),
            path: PathBuf::new(),
        }
    }

    #[test]
    fn the_files_are_the_ones_of_install_ps1() {
        let script = include_str!("../../plugins/cad-addins/inventor/install.ps1");
        let list = script.split("$files = @(").nth(1).unwrap();
        let list = list.split(')').next().unwrap();
        let mut theirs: Vec<&str> = list.split('\'').skip(1).step_by(2).collect();
        let mut ours: Vec<&str> = FILES.iter().map(|(n, _)| *n).collect();
        theirs.sort_unstable();
        ours.sort_unstable();
        assert_eq!(ours, theirs);
    }

    #[test]
    fn a_required_add_in_is_installed_updated_and_not_removed() {
        let (_tmp, bundle, target) = folders();
        let found = inventors(&[inventor("2026")]);
        // nothing bundled, no Inventor for it, or Inventor running: untouched
        assert_eq!(keep_installed(&bundle, &target, &found, false), Ok(false));
        build(&bundle, "0.2.0", "new");
        assert_eq!(keep_installed(&bundle, &target, &[], false), Ok(false));
        assert_eq!(keep_installed(&bundle, &target, &found, true), Ok(false));
        assert_eq!(state(Some(&bundle), &target), State::None);

        assert_eq!(keep_installed(&bundle, &target, &found, false), Ok(true));
        assert_eq!(state(Some(&bundle), &target), State::Current);
        assert_eq!(keep_installed(&bundle, &target, &found, false), Ok(false));

        build(&target, "0.1.0", "old");
        assert_eq!(keep_installed(&bundle, &target, &found, false), Ok(true));
        assert_eq!(state(Some(&bundle), &target), State::Current);

        build(&target, "0.3.0", "newer");
        assert_eq!(keep_installed(&bundle, &target, &found, false), Ok(false));
        assert_eq!(state(Some(&bundle), &target), State::Newer);

        assert!(required_refusal(Action::Remove, true).is_some());
        assert_eq!(required_refusal(Action::Remove, false), None);
        assert_eq!(required_refusal(Action::Install, true), None);
    }

    #[test]
    fn inventor_from_2025_is_supported_newest_first() {
        let mut other = inventor("2026");
        other.family = "solid-edge".into();
        let found = inventors(&[inventor("2024"), inventor("2027"), other, inventor("2025")]);
        let seen: Vec<(&str, bool)> = found
            .iter()
            .map(|i| (i.version.as_str(), i.supported))
            .collect();
        assert_eq!(seen, [("2027", true), ("2025", true), ("2024", false)]);
    }

    #[test]
    fn install_update_and_remove() {
        let (_tmp, bundle, target) = folders();
        build(&bundle, "0.1.0", "first");
        assert_eq!(state(Some(&bundle), &target), State::None);
        install(&bundle, &target).unwrap();
        assert_eq!(state(Some(&bundle), &target), State::Current);
        assert_eq!(version_in(&target).as_deref(), Some("0.1.0"));

        build(&bundle, "0.2.0", "second");
        assert_eq!(state(Some(&bundle), &target), State::Different);
        install(&bundle, &target).unwrap();
        assert_eq!(state(Some(&bundle), &target), State::Current);

        assert!(!remove(&target).unwrap());
        assert!(!target.exists());
        let (new, old) = neighbours(&target).unwrap();
        assert!(!new.exists() && !old.exists());
        // removing what is not there is fine
        assert!(!remove(&target).unwrap());
    }

    #[test]
    fn states_of_other_builds() {
        let (_tmp, bundle, target) = folders();
        build(&bundle, "0.2.0", "here");
        build(&target, "0.10.0", "there");
        assert_eq!(state(Some(&bundle), &target), State::Newer);
        build(&target, "0.2.0", "another build");
        assert_eq!(state(Some(&bundle), &target), State::Different);
        assert_eq!(state(None, &target), State::Unknown);
        fs::remove_file(target.join("TeamCraft.Cad.Core.dll")).unwrap();
        assert_eq!(state(Some(&bundle), &target), State::Incomplete);
    }

    #[test]
    fn a_missing_optional_file_is_no_difference_to_a_bundle_without_it() {
        let (_tmp, bundle, target) = folders();
        build(&bundle, "0.1.0", "x");
        fs::remove_file(bundle.join("TeamCraft.Inventor.pdb")).unwrap();
        install(&bundle, &target).unwrap();
        assert!(!target.join("TeamCraft.Inventor.pdb").exists());
        assert_eq!(state(Some(&bundle), &target), State::Current);
    }

    #[test]
    fn other_files_of_the_folder_stay() {
        let (_tmp, bundle, target) = folders();
        build(&bundle, "0.1.0", "x");
        fs::create_dir_all(target.join("mine")).unwrap();
        fs::write(target.join("mine").join("notes.txt"), "keep").unwrap();
        fs::write(bundle.join("Autodesk.Inventor.Interop.dll"), "never").unwrap();
        install(&bundle, &target).unwrap();
        assert!(!target.join("Autodesk.Inventor.Interop.dll").exists());
        assert_eq!(
            fs::read_to_string(target.join("mine/notes.txt")).unwrap(),
            "keep"
        );
        assert!(remove(&target).unwrap());
        assert_eq!(state(Some(&bundle), &target), State::None);
        assert_eq!(
            fs::read_to_string(target.join("mine/notes.txt")).unwrap(),
            "keep"
        );
    }

    #[test]
    fn a_build_without_the_files_changes_nothing() {
        let (_tmp, bundle, target) = folders();
        build(&target, "0.1.0", "installed");
        fs::create_dir_all(&bundle).unwrap();
        assert!(install(&bundle, &target).is_err());
        assert_eq!(state(None, &target), State::Unknown);
        let s = status(Some(&bundle), Some(&target), &[], false);
        assert!(s.available && !s.bundled && s.bundled_version.is_none());
        assert_eq!(s.installed_version.as_deref(), Some("0.1.0"));
    }

    #[test]
    fn an_interrupted_swap_is_cleaned_up() {
        let (_tmp, bundle, target) = folders();
        build(&bundle, "0.2.0", "new");
        let (new, old) = neighbours(&target).unwrap();
        // stopped between the two renames
        build(&old, "0.1.0", "old");
        fs::write(old.join("notes.txt"), "keep").unwrap();
        build(&new, "0.2.0", "half");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        install(&bundle, &target).unwrap();
        assert_eq!(state(Some(&bundle), &target), State::Current);
        assert_eq!(
            fs::read_to_string(target.join("notes.txt")).unwrap(),
            "keep"
        );
        assert!(!new.exists() && !old.exists());
    }

    #[test]
    fn a_file_in_place_of_the_folder_is_left_alone() {
        let (_tmp, bundle, target) = folders();
        build(&bundle, "0.1.0", "x");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "a file").unwrap();
        assert!(install(&bundle, &target).is_err());
        assert!(remove(&target).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "a file");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_is_left_alone() {
        let (tmp, bundle, target) = folders();
        build(&bundle, "0.1.0", "x");
        let elsewhere = tmp.path().join("elsewhere");
        build(&elsewhere, "0.0.1", "theirs");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &target).unwrap();
        assert!(install(&bundle, &target).is_err());
        assert!(remove(&target).is_err());
        assert_eq!(version_in(&elsewhere).as_deref(), Some("0.0.1"));
    }

    #[test]
    fn what_is_refused() {
        let new = inventors(&[inventor("2026")]);
        let old = inventors(&[inventor("2024")]);
        assert_eq!(refusal(Action::Install, false, false, &new), None);
        assert!(refusal(Action::Install, true, false, &new)
            .unwrap()
            .contains("turned off"));
        assert!(refusal(Action::Install, false, false, &old).is_some());
        assert!(refusal(Action::Install, false, true, &new)
            .unwrap()
            .contains("Close Inventor"));
        // removing: also when turned off or Inventor is gone, not while it runs
        assert_eq!(refusal(Action::Remove, true, false, &[]), None);
        assert!(refusal(Action::Remove, false, true, &new).is_some());
    }
}
