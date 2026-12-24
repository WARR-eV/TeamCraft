//! *Check out and open*: which CAD program on this computer opens a file,
//! and starting it.
//!
//! The installed programs are found where their installers put them – no
//! program is asked, nothing is read from inside a program:
//!
//! * **Windows:** the versioned folders below *Program Files*
//!   (`Autodesk\Inventor 2026\Bin\Inventor.exe`, `Siemens\Solid Edge 2025`,
//!   `Siemens\NX2312`, `PTC\Creo 10.0.0.0`, `Dassault Systemes\B33`,
//!   `FreeCAD 1.0`, `Rhino 8`, `SketchUp\SketchUp 2024`) and for SOLIDWORKS,
//!   whose folder carries no version, the keys `HKLM\SOFTWARE\SolidWorks\
//!   SOLIDWORKS <year>` with their `Setup\SolidWorks Folder` value (read
//!   with `reg query`).
//! * **macOS:** the app bundles in `/Applications` and `~/Applications`
//!   (FreeCAD, Rhino, SketchUp, Fusion).
//! * **Linux:** FreeCAD on the `PATH`.
//!
//! The choice ([`plan`]): a file of the project group's default program
//! opens in the group's version, or – not installed here – in the newest
//! installed version of that program. A group without a default, and a file
//! of another program, open in the newest installed version of the file's
//! own program (its format family from the server, `format_info.family`).
//! Without such a program, and for neutral files (STEP, PDF, …), the
//! operating system opens the file with its default application.
//!
//! **A running Inventor** ([`open_in_running`], Windows): when an Inventor
//! the user started is already running and is the installation [`plan`]
//! chose – or any installed version, when the project group asks for none
//! ([`Wish::pins_version`]; with several versions installed the one the user
//! runs is used instead of starting the newest, #483) –
//! the file opens there when that Inventor has the working folder's
//! Inventor project ([`project_file`]) active – or when the working folder
//! has none: a new instance would start with the same, last active project
//! anyway (#483). With another project active and **no file open** the
//! script switches it to the working folder's project first
//! (`DesignProjects.AddExisting`, `Activate`; [`Running::Switched`], #607);
//! with files open it is left alone and the file is **not opened**
//! ([`Reuse::Refused`]) – a second instance would start with that same
//! project. A working folder without the group's project file gets it from
//! the server first ([`server_project_for`], `workspace::get_project_file`,
//! #607). It opens there as a new document window instead of in a second
//! instance (#350), and the app brings that window to the front itself
//! (`AllowSetForegroundWindow`, `SetForegroundWindow` on `MainFrameHWND`):
//! Windows lets only the foreground process – TeamCraft, at the click –
//! raise a window, not the background script (research page *Opening a file
//! in the running CAD program*, #483). Inventor is asked through its documented COM interface
//! (`GetActiveObject`, `InstallPath`,
//! `DesignProjectManager.ActiveDesignProject`, `Documents.Open`) by a short
//! Windows PowerShell script, like the STEP export (`cadexport.rs`); calls
//! Inventor rejects while busy are asked again for up to 10 s (before the
//! answer only until [`ASK_DEADLINE_SECS`]). Any other answer starts a new
//! instance as before, with a note why – also an Inventor that runs in the
//! user's own session but cannot be asked, with the reason the script found
//! (Constrained Language mode, TeamCraft or Inventor elevated, still
//! starting – waited for until the deadline –, busy) or does not answer
//! within [`ASK_LIMIT`], and a script that did not run at all (the first line
//! of its error output). An Inventor of another Windows session
//! (another user) does not count. When the running instance fails to open
//! the file after it answered, the app is told on the side.
//!
//! **No Inventor running** (Windows): when the working folder has a project
//! file, `Inventor.exe <file>` would start with whatever project was active
//! last. Instead `Inventor.exe` starts alone ([`start_command`]; not
//! `ipj.exe <project>`, which shows the Project Editor window, #607) and
//! [`INVENTOR_START_SCRIPT`] waits for it, switches the project through the
//! API while nothing is open, and opens the file
//! ([`Reuse::StartWithProject`], [`start_with_project`]); the app does not
//! wait, a failure is reported on the side.
//!
//! **A running SOLIDWORKS** (#557, Windows): the same route through its
//! documented API ([`SOLIDWORKS_OPEN_SCRIPT`]: `GetActiveObject`,
//! `StartupProcessCompleted`, `GetExecutablePath`, the process window,
//! `GetOpenDocumentByName`, `GetOpenDocSpec` + `OpenDoc7`, `ActivateDoc3`) –
//! `SLDWORKS.exe <file>` starts a new session every time, which SOLIDWORKS
//! answers with errors about its log. SOLIDWORKS has no project files, so
//! only the installation is compared. [`RUNNERS`] lists the programs asked
//! this way.
//!
//! Not tested against real installations in the development environment;
//! the paths are the installers' defaults.

use std::{
    cmp::Ordering,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use serde::{Deserialize, Serialize};

/// A CAD program found on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Installed {
    /// Format family of the server (`inventor`, `solidworks`, …).
    pub family: String,
    /// Version as the installer names it (`2026`, `10.0.0.0`, `B33`); empty
    /// when the installation does not tell.
    pub version: String,
    /// "Inventor 2026"
    pub label: String,
    /// The program (Windows, Linux) or the app bundle (macOS).
    pub path: PathBuf,
}

/// Where a program installs: below `parent`, one folder per version named
/// `prefix` + version, the program at `exe` inside it (empty = the folder
/// itself, a macOS app bundle).
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub family: &'static str,
    /// Short name for the button ("Inventor").
    pub short: &'static str,
    /// Folder below the base folder, `/`-separated (empty = the base itself).
    pub parent: &'static str,
    pub prefix: &'static str,
    pub exe: &'static str,
    /// A folder without a version counts too (`FreeCAD.app`).
    pub plain: bool,
}

const fn layout(
    family: &'static str,
    short: &'static str,
    parent: &'static str,
    prefix: &'static str,
    exe: &'static str,
) -> Layout {
    Layout {
        family,
        short,
        parent,
        prefix,
        exe,
        plain: false,
    }
}

/// Below each *Program Files* folder.
#[cfg_attr(not(windows), allow(dead_code))]
pub const WINDOWS: [Layout; 9] = [
    layout(
        "inventor",
        "Inventor",
        "Autodesk",
        "Inventor ",
        "Bin/Inventor.exe",
    ),
    layout(
        "solid-edge",
        "Solid Edge",
        "Siemens",
        "Solid Edge ",
        "Program/Edge.exe",
    ),
    layout("nx", "NX", "Siemens", "NX", "NXBIN/ugraf.exe"),
    layout(
        "creo",
        "Creo",
        "PTC",
        "Creo ",
        "Parametric/bin/parametric.exe",
    ),
    layout(
        "catia",
        "CATIA",
        "Dassault Systemes",
        "B",
        "win_b64/code/bin/CNEXT.exe",
    ),
    layout("freecad", "FreeCAD", "", "FreeCAD ", "bin/FreeCAD.exe"),
    layout("rhino", "Rhino", "", "Rhino ", "System/Rhino.exe"),
    layout(
        "sketchup",
        "SketchUp",
        "SketchUp",
        "SketchUp ",
        "SketchUp.exe",
    ),
    // the version comes from the registry (`solidworks_from_registry`);
    // this finds an installation the registry does not name
    Layout {
        family: "solidworks",
        short: "SolidWorks",
        parent: "SOLIDWORKS Corp",
        prefix: "SOLIDWORKS",
        exe: "SLDWORKS.exe",
        plain: true,
    },
];

/// In `/Applications` and `~/Applications`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const MACOS: [Layout; 4] = [
    Layout {
        family: "freecad",
        short: "FreeCAD",
        parent: "",
        prefix: "FreeCAD",
        exe: "",
        plain: true,
    },
    layout("rhino", "Rhino", "", "Rhino ", ""),
    layout("sketchup", "SketchUp", "", "SketchUp ", "SketchUp.app"),
    Layout {
        family: "fusion",
        short: "Fusion",
        parent: "",
        prefix: "Autodesk Fusion",
        exe: "",
        plain: true,
    },
];

/// The short name of a family ("Inventor"), the family id when no layout
/// names it.
pub fn short_name(family: &str) -> String {
    WINDOWS
        .iter()
        .chain(MACOS.iter())
        .find(|l| l.family == family)
        .map_or_else(|| family.to_string(), |l| l.short.to_string())
}

fn label(short: &str, version: &str) -> String {
    if version.is_empty() {
        short.to_string()
    } else {
        format!("{short} {version}")
    }
}

/// The version in a folder name below `parent`, if the folder belongs to
/// the layout: `Inventor 2026` → `2026`, `Rhino 8.app` → `8`, `NX2312` →
/// `2312`. A version starts with a digit (`B33`: after the prefix `B`), so
/// `Inventor Nastran 2026` or `Backup` never count; with `plain` the bare
/// prefix counts too (version `""`).
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub fn folder_version(layout: &Layout, folder: &str) -> Option<String> {
    let head = folder.get(..layout.prefix.len())?;
    if !head.eq_ignore_ascii_case(layout.prefix) {
        return None;
    }
    let rest = &folder[layout.prefix.len()..];
    let rest = rest
        .strip_suffix(".app")
        .or_else(|| rest.strip_suffix(".APP"))
        .unwrap_or(rest)
        .trim();
    if rest.is_empty() {
        return layout.plain.then(String::new);
    }
    rest.starts_with(|c: char| c.is_ascii_digit())
        .then(|| rest.to_string())
}

/// Joins a `/`-separated relative path.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn join(base: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .filter(|p| !p.is_empty())
        .fold(base.to_path_buf(), |p, part| p.join(part))
}

/// The installations of the layouts below the base folders.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub fn scan(bases: &[PathBuf], layouts: &[Layout]) -> Vec<Installed> {
    let mut found = Vec::new();
    for base in bases {
        for layout in layouts {
            let parent = join(base, layout.parent);
            let Ok(entries) = std::fs::read_dir(&parent) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let Some(version) = folder_version(layout, &name) else {
                    continue;
                };
                let path = join(&entry.path(), layout.exe);
                let present = if layout.exe.is_empty() || layout.exe.ends_with(".app") {
                    path.is_dir()
                } else {
                    path.is_file()
                };
                if present && !found.iter().any(|f: &Installed| f.path == path) {
                    found.push(Installed {
                        family: layout.family.to_string(),
                        label: label(layout.short, &version),
                        version,
                        path,
                    });
                }
            }
        }
    }
    found
}

/// Subkeys of a `reg query <key>` listing whose last part starts with
/// `prefix` and goes on with a version: `…\SolidWorks\SOLIDWORKS 2025` →
/// (`2025`, the full key).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn reg_subkeys(listing: &str, prefix: &'static str) -> Vec<(String, String)> {
    let layout = layout("", "", "", prefix, "");
    listing
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("HKEY_"))
        .filter_map(|key| {
            let last = key.rsplit('\\').next()?;
            Some((folder_version(&layout, last)?, key.to_string()))
        })
        .collect()
}

/// The data of value `name` in a `reg query <key> /v <name>` answer
/// (`    SolidWorks Folder    REG_SZ    C:\Program Files\…\`).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn reg_value(answer: &str, name: &str) -> Option<String> {
    answer.lines().find_map(|line| {
        let rest = line.trim().strip_prefix(name)?.trim_start();
        let rest = rest
            .strip_prefix("REG_SZ")
            .or_else(|| rest.strip_prefix("REG_EXPAND_SZ"))?;
        let value = rest.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// Version parts as numbers: `10.0.2.0` → [10, 0, 2, 0], `B33` → [33].
fn numbers(version: &str) -> Vec<u64> {
    version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse().ok())
        .collect()
}

/// Orders versions by their numbers (`2026` > `2025`, `10.0` > `9.1`,
/// `B33` > `B28`); a known version is newer than none.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    numbers(a)
        .cmp(&numbers(b))
        .then_with(|| a.len().cmp(&b.len()))
}

/// Whether an installed version is the wanted one: the same numbers
/// (`NX 2312` = `2312`), or the same text without case and spaces.
pub fn same_version(installed: &str, wanted: &str) -> bool {
    let squash = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let n = numbers(wanted);
    (!n.is_empty() && numbers(installed) == n) || squash(installed) == squash(wanted)
}

/// The installation of `family` to use: the wanted version if installed
/// (`exact`), otherwise the newest installed version.
pub fn choose<'a>(
    installed: &'a [Installed],
    family: &str,
    version: &str,
) -> Option<(&'a Installed, bool)> {
    let candidates = installed.iter().filter(|i| i.family == family);
    if !version.is_empty() {
        if let Some(hit) = candidates
            .clone()
            .filter(|i| same_version(&i.version, version))
            .max_by(|a, b| compare_versions(&a.version, &b.version))
        {
            return Some((hit, true));
        }
    }
    candidates
        .max_by(|a, b| compare_versions(&a.version, &b.version))
        .map(|i| (i, version.is_empty()))
}

/// What the user interface knows about a file and its project group.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Wish {
    /// The file's format family (`format_info.family`); empty = a neutral
    /// file.
    pub file_family: String,
    /// The group's default program (`default_cad`) and version.
    pub group_family: String,
    pub group_version: String,
}

impl Wish {
    /// Whether the project group asks for one version of the file's
    /// program (its default program is the file's, with a version). Only
    /// then must a running Inventor be that installation; otherwise any
    /// installed version the user already runs opens the file (#483) –
    /// [`plan`] would choose the newest one, which is no better a guess.
    pub fn pins_version(&self) -> bool {
        !self.file_family.is_empty()
            && self.group_family == self.file_family
            && !self.group_version.is_empty()
    }
}

/// How a file is opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OpenPlan {
    /// The program; `None` = the operating system's default application.
    pub program: Option<Installed>,
    /// Text next to the button: "Inventor 2026", "Default app".
    pub label: String,
    /// Why this program (the tooltip).
    pub reason: String,
    /// The program that was asked for is not the one used (another
    /// version, or not installed).
    pub fallback: bool,
    /// The file opened in an instance that was already running (#350).
    pub reused: bool,
    /// Why a running instance was not used (empty = nothing to say).
    pub note: String,
    /// Not empty: the program is still opening the file, and this is what to
    /// say instead of "Opened".
    pub pending: String,
}

impl OpenPlan {
    /// A running instance opened the file; `other` is its label when it is
    /// another installation than the planned one (empty = that one).
    pub fn reused_by(&mut self, other: String) {
        self.reused = true;
        if !other.is_empty() {
            self.reason = format!(
                "{other} was already running – it opened the file (the project group asks for no version; {} would have started otherwise).",
                self.label
            );
            self.label = other;
        }
    }
}

/// Two notes for the user as one; either may be empty.
pub fn join_notes(first: &str, second: &str) -> String {
    match (first.is_empty(), second.is_empty()) {
        (true, _) => second.to_string(),
        (false, true) => first.to_string(),
        (false, false) => format!("{first} {second}"),
    }
}

/// Chooses the program for a file (see the module documentation).
pub fn plan(installed: &[Installed], wish: &Wish) -> OpenPlan {
    let system = |reason: String, fallback: bool| OpenPlan {
        program: None,
        label: "Default app".into(),
        reason,
        fallback,
        reused: false,
        note: String::new(),
        pending: String::new(),
    };
    let file = wish.file_family.as_str();
    if file.is_empty() {
        return system(
            "Not the file of one CAD program – the operating system opens it with its default application.".into(),
            false,
        );
    }
    let from_group = !wish.group_family.is_empty() && wish.group_family == file;
    let version = if from_group {
        wish.group_version.as_str()
    } else {
        ""
    };
    let wanted = label(&short_name(file), version);
    match choose(installed, file, version) {
        Some((program, exact)) => {
            let reason = if from_group && exact && !version.is_empty() {
                format!("{wanted} is the default CAD program of the project group.")
            } else if from_group && !version.is_empty() {
                format!(
                    "{wanted}, the default of the project group, is not installed on this computer – the newest installed version opens the file."
                )
            } else if from_group {
                format!(
                    "{} is the default CAD program of the project group – the newest installed version opens the file.",
                    short_name(file)
                )
            } else if wish.group_family.is_empty() {
                format!(
                    "The project group has no default CAD program – the newest installed version of {} opens the file.",
                    short_name(file)
                )
            } else {
                format!(
                    "A {} file (the group's default is {}) – the newest installed version of {} opens it.",
                    short_name(file),
                    short_name(&wish.group_family),
                    short_name(file)
                )
            };
            OpenPlan {
                label: program.label.clone(),
                program: Some(program.clone()),
                reason,
                fallback: !exact,
                reused: false,
                note: String::new(),
                pending: String::new(),
            }
        }
        None => system(
            format!(
                "{wanted} was not found on this computer – the operating system opens the file with its default application."
            ),
            true,
        ),
    }
}

/// The folders the programs are looked for in on this system.
fn installed_now() -> Vec<Installed> {
    #[cfg(windows)]
    {
        let mut bases: Vec<PathBuf> = Vec::new();
        for var in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(dir) = std::env::var_os(var).map(PathBuf::from) {
                if !bases.contains(&dir) {
                    bases.push(dir);
                }
            }
        }
        let mut found = platform::solidworks_from_registry();
        for i in scan(&bases, &WINDOWS) {
            if !found.iter().any(|f| f.path == i.path) {
                found.push(i);
            }
        }
        found
    }
    #[cfg(target_os = "macos")]
    {
        let mut bases = vec![PathBuf::from("/Applications")];
        if let Some(home) = std::env::var_os("HOME") {
            bases.push(PathBuf::from(home).join("Applications"));
        }
        scan(&bases, &MACOS)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        on_path("freecad", &["freecad", "FreeCAD"])
    }
}

/// A program on the `PATH` (Linux), without a version.
#[cfg(not(any(windows, target_os = "macos")))]
fn on_path(family: &str, names: &[&str]) -> Vec<Installed> {
    let Some(path) = std::env::var_os("PATH") else {
        return Vec::new();
    };
    std::env::split_paths(&path)
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| p.is_file())
        .map(|path| Installed {
            family: family.to_string(),
            version: String::new(),
            label: short_name(family),
            path,
        })
        .into_iter()
        .collect()
}

/// The CAD programs of this computer, found once per start of the app.
pub fn installed() -> &'static [Installed] {
    static FOUND: OnceLock<Vec<Installed>> = OnceLock::new();
    FOUND.get_or_init(installed_now)
}

/// Starts `program` with `file` (macOS: `open -a <bundle> <file>`). The
/// program keeps running after the app; its exit is collected on the side.
pub fn launch(program: &Installed, file: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = std::process::Command::new("open");
        c.arg("-a").arg(&program.path).arg(file);
        c
    };
    #[cfg(not(target_os = "macos"))]
    let mut command = {
        let mut c = std::process::Command::new(&program.path);
        c.arg(file);
        if let Some(dir) = file.parent() {
            c.current_dir(dir);
        }
        c
    };
    let mut child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("{} could not be started: {e}", program.label))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// A running Inventor (#350) or SOLIDWORKS (#557)
// ---------------------------------------------------------------------------

/// A CAD program whose running instance is asked to open a file (Windows):
/// the process it runs as, the script that asks it, and where its install
/// folder is.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Runner {
    /// Format family (`inventor`, `solidworks`).
    pub family: &'static str,
    /// The program's image name as `tasklist` lists it.
    pub image: &'static str,
    /// The Windows PowerShell script that asks the running instance; it
    /// answers as [`parse_answer`] reads.
    pub script: &'static str,
    /// Folders from the program up to the install folder the running
    /// instance reports: `Bin\Inventor.exe` → 2, `SLDWORKS.exe` → 1.
    pub install_depth: usize,
    /// Whether the working folder's project file is compared (Inventor's
    /// `.ipj`); SOLIDWORKS has none.
    pub projects: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Runner {
    /// The install folder of the program at `program`, as the running
    /// instance reports it (`…\Inventor 2026`, `…\SOLIDWORKS Corp\SOLIDWORKS`).
    pub fn install_dir<'a>(&self, program: &'a Path) -> Option<&'a Path> {
        program.ancestors().nth(self.install_depth)
    }
}

/// The programs whose running instance opens a file instead of a second
/// one; their image names and install depths match [`WINDOWS`].
pub const RUNNERS: [Runner; 2] = [
    Runner {
        family: "inventor",
        image: "Inventor.exe",
        script: INVENTOR_OPEN_SCRIPT,
        install_depth: 2,
        projects: true,
    },
    Runner {
        family: "solidworks",
        image: "SLDWORKS.exe",
        script: SOLIDWORKS_OPEN_SCRIPT,
        install_depth: 1,
        projects: false,
    },
];

/// The [`Runner`] of a format family; `None` for programs that are always
/// started anew.
pub fn runner(family: &str) -> Option<&'static Runner> {
    RUNNERS.iter().find(|r| r.family == family)
}

/// The extension of Inventor project files.
const PROJECT_EXTENSION: &str = "ipj";

/// How long a running Inventor may take to say whether it opens the file
/// (a busy or blocked instance: a new one starts instead). Opening the file
/// itself is not waited for – a large assembly loads for minutes.
#[cfg_attr(not(windows), allow(dead_code))]
pub const ASK_LIMIT: std::time::Duration = std::time::Duration::from_secs(20);

/// How long [`INVENTOR_OPEN_SCRIPT`] asks a busy Inventor again before it
/// answers (`AddSeconds` in the script): below [`ASK_LIMIT`], with time for
/// PowerShell to start. Opening the file afterwards keeps the full retries.
#[allow(dead_code)] // the script has the number; a test pins the two together
pub const ASK_DEADLINE_SECS: u64 = 14;

/// The Inventor project file (`.ipj`) of a file in the working folder: the
/// nearest folder, from the file's own up to the working folder `root`,
/// that holds exactly one. A folder with several makes it unknown, and so
/// does a file outside the working folder (`None` for both).
pub fn project_file(file: &Path, root: &Path) -> Option<PathBuf> {
    let mut found = nearest_project_files(file, root)?;
    (found.len() == 1).then(|| found.remove(0))
}

/// Whether a folder from the file's own up to the working folder `root`
/// holds a project file at all – one, or several that make it unknown.
pub fn has_project_file(file: &Path, root: &Path) -> bool {
    nearest_project_files(file, root).is_some()
}

/// The project files of the nearest folder, from the file's own up to
/// `root`, that has any; `None` when none has one or the file is outside.
fn nearest_project_files(file: &Path, root: &Path) -> Option<Vec<PathBuf>> {
    for dir in file.ancestors().skip(1) {
        if !dir.starts_with(root) {
            return None;
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            let found: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case(PROJECT_EXTENSION))
                })
                .collect();
            if !found.is_empty() {
                return Some(found);
            }
        }
        if dir == root {
            return None;
        }
    }
    None
}

/// The group's project file a working folder without one needs for `file`
/// (#607): of the project files on the server – each given by the local
/// folder it belongs in (`dirs`) – the one [`project_file`] would choose
/// once it is there: the nearest folder, from the file's own up to `root`,
/// with exactly one. A folder with several makes it unknown, and so does a
/// file outside the working folder (`None` for both). Folders compare as
/// the file systems of Windows and macOS do, ignoring case.
pub fn server_project_for(file: &Path, root: &Path, dirs: &[PathBuf]) -> Option<usize> {
    let key = |p: &Path| crate::layout::key_of(p.to_string_lossy().trim_end_matches(['/', '\\']));
    for dir in file.ancestors().skip(1) {
        if !dir.starts_with(root) {
            return None;
        }
        let wanted = key(dir);
        let mut here = dirs
            .iter()
            .enumerate()
            .filter(|(_, d)| key(d) == wanted)
            .map(|(i, _)| i);
        if let Some(first) = here.next() {
            return here.next().is_none().then_some(first);
        }
        if dir == root {
            return None;
        }
    }
    None
}

/// What a running Inventor or SOLIDWORKS answered when asked to open a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Running {
    /// No instance the user started runs.
    Nothing,
    /// It opens the file as a new document window. The install folder of
    /// the running instance when it is another installation than the one
    /// asked for (only when any version may open the file, see
    /// [`Wish::pins_version`]); empty = the installation asked for.
    Opening(String),
    /// Another installation runs (its install folder).
    OtherVersion(String),
    /// It has another project active (its project file; empty = none) and
    /// files open, so it was not switched (#607).
    OtherProject(String),
    /// It had another project active (`from`, empty = none) and no file
    /// open: it was switched to the working folder's project and opens the
    /// file (#607); `dir` as in [`Running::Opening`].
    Switched { dir: String, from: String },
    /// It runs, but could not be asked, with the reason the script found
    /// (see [`running_note`]): `constrained` (PowerShell in Constrained
    /// Language mode), `self-elevated` (TeamCraft runs as administrator),
    /// `elevated` (Inventor does), `starting` (not in the running object
    /// table or not ready before the deadline), `busy` (it rejected the
    /// questions, or did not answer within [`ASK_LIMIT`]); empty or unknown =
    /// no reason known.
    Unreachable(String),
    /// The script could not run at all: the first line of its error output
    /// (an execution policy set by the organization, for example).
    Failed(String),
}

/// One line of [`INVENTOR_OPEN_SCRIPT`]'s answer: `none`, `opening` (or
/// `opening <install folder>` for another installation), `unreachable`
/// (with a reason), `version <install folder>` or `project <project file>`;
/// `None` for any other line.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_answer(line: &str) -> Option<Running> {
    let line = line.trim();
    let rest = |word: &str| {
        line.strip_prefix(word)
            .filter(|r| r.is_empty() || r.starts_with(' '))
            .map(|r| r.trim().to_string())
    };
    match line {
        "none" => Some(Running::Nothing),
        _ => rest("opening")
            .map(Running::Opening)
            .or_else(|| rest("unreachable").map(Running::Unreachable))
            .or_else(|| rest("version").map(Running::OtherVersion))
            .or_else(|| rest("project").map(Running::OtherProject)),
    }
}

/// The line [`INVENTOR_OPEN_SCRIPT`] prints before `opening` when it
/// switched the running Inventor to the working folder's project (#607):
/// `activated <project it had>` (empty = none); `None` for any other line.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_activated(line: &str) -> Option<String> {
    let line = line.trim();
    line.strip_prefix("activated")
        .filter(|r| r.is_empty() || r.starts_with(' '))
        .map(|r| r.trim().to_string())
}

/// The answer once the lines before it are known: `opening` after
/// `activated` is [`Running::Switched`] (#607); any other answer stays.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn after_activation(answer: Running, activated: Option<String>) -> Running {
    match (answer, activated) {
        (Running::Opening(dir), Some(from)) => Running::Switched { dir, from },
        (answer, _) => answer,
    }
}

/// The last part of a Windows or Unix path (`C:\…\Inventor 2025` →
/// `Inventor 2025`), without the `.ipj` of a project file.
fn last_part(path: &str) -> String {
    let name = path
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default();
    let dot = name.len().saturating_sub(PROJECT_EXTENSION.len() + 1);
    match name.get(dot..) {
        Some(ext) if dot > 0 && ext.eq_ignore_ascii_case(".ipj") => name[..dot].to_string(),
        _ => name.to_string(),
    }
}

/// How a note names a running installation by its install folder: the
/// folder's name when it carries a version (`Inventor 2025`), otherwise the
/// program and the folder (`SolidWorks in C:\…\SOLIDWORKS` – SOLIDWORKS'
/// folder has no version in its name).
fn running_name(dir: &str, wanted: &Installed) -> String {
    let name = last_part(dir);
    if numbers(&name).is_empty() {
        format!(
            "{} in {}",
            short_name(&wanted.family),
            dir.trim().trim_end_matches(['\\', '/'])
        )
    } else {
        name
    }
}

/// The note shown when a running Inventor or SOLIDWORKS was not used
/// (`None` when none runs, or when it opened the file); it names the
/// program of `wanted`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn running_note(
    running: &Running,
    wanted: &Installed,
    project: Option<&Path>,
) -> Option<String> {
    let program = short_name(&wanted.family);
    match running {
        Running::Nothing | Running::Opening(_) | Running::Switched { .. } => None,
        Running::Unreachable(why) => Some(match why.as_str() {
            "constrained" => format!("{program} is running, but Windows PowerShell may only run in Constrained Language mode on this computer (a policy of your organization), so TeamCraft cannot ask it – opened in a new instance."),
            "self-elevated" => format!("{program} is running, but TeamCraft runs as administrator and cannot reach a program started normally – start TeamCraft without “Run as administrator”. Opened in a new instance."),
            "elevated" => format!("{program} is running as administrator, so TeamCraft cannot reach it – start {program} normally. Opened in a new instance."),
            "starting" => format!("{program} is still starting – opened in a new instance."),
            _ => format!("{program} is running but did not answer (busy with a dialog, or started as administrator) – opened in a new instance."),
        }),
        Running::Failed(why) if why.is_empty() => Some(format!(
            "TeamCraft could not ask the running {program} – opened in a new instance."
        )),
        Running::Failed(why) => Some(format!(
            "TeamCraft could not ask the running {program} ({why}) – opened in a new instance."
        )),
        Running::OtherVersion(dir) => Some(format!(
            "{} is running, not {} – opened in a new instance.",
            running_name(dir, wanted),
            wanted.label
        )),
        Running::OtherProject(active) => {
            let active = if active.is_empty() {
                "no project".to_string()
            } else {
                format!("the project {}", last_part(active))
            };
            Some(match project {
                Some(own) => format!(
                    "Inventor is running with {active}, not {} – opened in a new instance.",
                    last_part(&own.to_string_lossy())
                ),
                // the script compares only when the working folder has one
                None => format!("Inventor is running with {active} – opened in a new instance."),
            })
        }
    }
}

/// The process ids of the program `image` in a `tasklist /FO CSV /NH`
/// answer (`"Inventor.exe","1234",…`); any other answer, a localised "no
/// tasks" message too, gives none.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn tasklist_pids(answer: &str, image: &str) -> Vec<u32> {
    answer
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix('"')?;
            let (name, rest) = rest.split_once('"')?;
            if !name.eq_ignore_ascii_case(image) {
                return None;
            }
            let pid = rest.strip_prefix(",\"")?.split('"').next()?;
            pid.parse().ok()
        })
        .collect()
}

/// The line [`INVENTOR_OPEN_SCRIPT`] prints after `opening` with the handle
/// of Inventor's main window (`window <decimal>`), which the app brings to
/// the front; `None` for any other line and for a null handle.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_window(line: &str) -> Option<isize> {
    line.trim()
        .strip_prefix("window ")?
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|h| *h != 0)
        .and_then(|h| isize::try_from(h).ok())
}

/// Asks a running Inventor to open a file, and answers with one line (see
/// [`parse_answer`]) – before `Documents.Open`, so the app does not wait
/// for a large assembly to load. Only an instance the user can see in their
/// own Windows session counts: an invisible one is an automation run (a
/// STEP export, `cadexport.rs`), one in another session another user's.
/// The questions before the answer are asked again only until
/// [`ASK_DEADLINE_SECS`], so the answer comes within [`ASK_LIMIT`]. After
/// `opening`, the main window's handle is one more line ([`parse_window`]),
/// raised by the app, and so is a failure to open the file
/// ([`parse_failure`]).
#[cfg_attr(not(windows), allow(dead_code))]
pub const INVENTOR_OPEN_SCRIPT: &str = r#"param([Parameter(Mandatory = $true)][string]$Path, [Parameter(Mandatory = $true)][string]$InstallDir, [string]$Project = '', [switch]$AnyVersion)
# an organization's policy (AppLocker, WDAC) can run scripts in Constrained
# Language mode: Inventor's COM object cannot be reached there and nothing
# below would run - say so first, with a cmdlet that works in that mode
if ($ExecutionContext.SessionState.LanguageMode -ne 'FullLanguage') { Write-Output 'unreachable constrained'; exit 0 }
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
function Say([string]$Line) { [Console]::Out.WriteLine($Line); [Console]::Out.Flush() }
function Same([string]$A, [string]$B) {
    if (-not $A -or -not $B) { return $false }
    return [IO.Path]::GetFullPath($A).TrimEnd('\') -ieq [IO.Path]::GetFullPath($B).TrimEnd('\')
}
# Inventor rejects calls while it is busy (RPC_E_CALL_REJECTED 0x80010001,
# RPC_E_SERVERCALL_RETRYLATER 0x8001010A): ask again for up to 10 s, and not
# after $Until. PowerShell wraps the COM error (MethodInvocationException …):
# the innermost one counts.
function Ask([scriptblock]$Do, $Until = $null) {
    for ($i = 0; ; $i++) {
        try { return (& $Do) }
        catch {
            $e = $_.Exception; while ($e.InnerException) { $e = $e.InnerException }
            if ($i -ge 20 -or ($Until -and [DateTime]::UtcNow -ge $Until) -or ($e.HResult -ne -2147418111 -and $e.HResult -ne -2147417846)) { throw }
            Start-Sleep -Milliseconds 500
        }
    }
}
# the answer is due within the app's limit (ASK_LIMIT, PowerShell's start included)
$deadline = [DateTime]::UtcNow.AddSeconds(14)
# Inventor enters the running object table once it has started: a visible
# Inventor of this session that is not there yet is asked again every 500 ms
while ($true) {
    try { $app = [Runtime.InteropServices.Marshal]::GetActiveObject('Inventor.Application'); break }
    catch {
        # only a visible Inventor in this user's own session counts (#483): another
        # session's (remote desktop, fast user switching), a hidden automation run
        # (STEP export) or one shutting down is none for this user
        $seen = @()
        try {
            $own = (Get-Process -Id $PID).SessionId
            $seen = @(Get-Process -Name Inventor -ErrorAction SilentlyContinue |
                Where-Object { $_.SessionId -eq $own -and $_.MainWindowHandle -ne [IntPtr]::Zero })
        } catch { }
        if ($seen.Count -eq 0) { Say 'none'; exit 0 }
        # the running object table is kept apart per integrity level: an elevated
        # TeamCraft cannot reach an Inventor started normally, nor the reverse
        $admin = $false
        try { $admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) } catch { }
        if ($admin) { Say 'unreachable self-elevated'; exit 0 }
        # the program path of an elevated process cannot be read from a normal one
        if (@($seen | Where-Object { -not $_.Path }).Count -gt 0) { Say 'unreachable elevated'; exit 0 }
        if ([DateTime]::UtcNow -ge $deadline) { Say 'unreachable starting'; exit 0 }
        Start-Sleep -Milliseconds 500
    }
}
try {
    if (-not (Ask { $app.Visible } $deadline)) { Say 'none'; exit 0 }
    # Ready: Inventor has finished starting; without the property it counts as ready
    while ($true) {
        try {
            $ready = [bool](Ask { $app.Ready } $deadline)
        } catch { $ready = $true }
        if ($ready) { break }
        if ([DateTime]::UtcNow -ge $deadline) { Say 'unreachable starting'; exit 0 }
        Start-Sleep -Milliseconds 500
    }
    $dir = [string](Ask { $app.InstallPath } $deadline)
    # another installation only when the project group asks for no version
    # (-AnyVersion): with several versions installed, the one the user runs
    # opens the file instead of a second instance of the newest (#483)
    if (-not $AnyVersion -and -not (Same $dir $InstallDir)) { Say "version $dir"; exit 0 }
    # without a project file in the working folder there is nothing to compare:
    # a new instance would start with the same (last active) project
    if ($Project) {
        # one question: no project gives $null, [string] makes it ''
        $active = [string](Ask { $app.DesignProjectManager.ActiveDesignProject.FullFileName } $deadline)
        if (-not (Same $active $Project)) {
            # #607: a new instance would start with this same, last active
            # project - switch this one instead, which Inventor allows only
            # with every document closed; with files open, or when the switch
            # fails, it stays as it is and the file is not opened
            if ([int](Ask { $app.Documents.Count } $deadline) -gt 0) { Say "project $active"; exit 0 }
            try {
                [void](Ask { $m = $app.DesignProjectManager; $hit = $null; foreach ($p in $m.DesignProjects) { if (Same $p.FullFileName $Project) { $hit = $p } }; if ($null -eq $hit) { $hit = $m.DesignProjects.AddExisting($Project) }; $hit.Activate($true) } $deadline)
            } catch { Say "project $active"; exit 0 }
            Say "activated $active"
        }
    }
    # its main window: the app raises it - the process the user just clicked
    # in may bring a window to the front, a background script may not (#483)
    $hwnd = 0
    try {
        $hwnd = [int64](Ask { $app.MainFrameHWND } $deadline)
    } catch { }
} catch { Say 'unreachable busy'; exit 0 }
# the install folder is named only when it is another installation
$where = ''
if (-not (Same $dir $InstallDir)) { $where = " $dir" }
Say "opening$where"
if ($hwnd -ne 0) {
    Say "window $hwnd"
}
# the app no longer waits: a failure is one more line. A document loaded only
# as a reference of an open assembly has no window – Open shows it.
try {
    # the whole lookup is one question: Inventor may reject any of its calls
    $doc = Ask { $found = $null; foreach ($d in $app.Documents.VisibleDocuments) { if (Same $d.FullFileName $Path) { $found = $d } }; $found }
    if ($null -eq $doc) { [void](Ask { $app.Documents.Open($Path, $true) }) } else { [void](Ask { $doc.Activate() }) }
} catch {
    $e = $_.Exception; while ($e.InnerException) { $e = $e.InnerException }
    $why = $e.Message -replace '\s+', ' '
    Say "failed $why"
}
"#;

/// [`INVENTOR_OPEN_SCRIPT`] for SOLIDWORKS (#557): the same answers, the
/// same deadline, retries, session filter and elevation checks, through
/// SOLIDWORKS' documented API (research page *Opening a file in the running
/// CAD program*, section 8). Ready is `StartupProcessCompleted`, the
/// installation the folder of `GetExecutablePath()` (compared with the
/// folder of `SLDWORKS.exe`), the window the main window of the `SLDWORKS`
/// process; there is no project to compare. After `opening`, a document that is already loaded –
/// open, or a component of an open assembly – is activated by its file name
/// (`ActivateDoc3`), any other is opened first (`GetOpenDocSpec` +
/// `OpenDoc7`). Every member is called late-bound (`Read-Sw`, `Invoke-Sw`):
/// PowerShell's own COM binding reads them as empty when the registry names a
/// missing type library (an uninstalled SOLIDWORKS version).
#[cfg_attr(not(windows), allow(dead_code))]
pub const SOLIDWORKS_OPEN_SCRIPT: &str = r#"param([Parameter(Mandatory = $true)][string]$Path, [Parameter(Mandatory = $true)][string]$InstallDir, [switch]$AnyVersion)
# an organization's policy (AppLocker, WDAC) can run scripts in Constrained
# Language mode: the COM object of SOLIDWORKS cannot be reached there and
# nothing below would run - say so first, with a cmdlet that works in that mode
if ($ExecutionContext.SessionState.LanguageMode -ne 'FullLanguage') { Write-Output 'unreachable constrained'; exit 0 }
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
function Say([string]$Line) { [Console]::Out.WriteLine($Line); [Console]::Out.Flush() }
function Same([string]$A, [string]$B) {
    if (-not $A -or -not $B) { return $false }
    return [IO.Path]::GetFullPath($A).TrimEnd('\') -ieq [IO.Path]::GetFullPath($B).TrimEnd('\')
}
# SOLIDWORKS rejects calls while it is busy (RPC_E_CALL_REJECTED 0x80010001,
# RPC_E_SERVERCALL_RETRYLATER 0x8001010A): ask again for up to 10 s, and not
# after $Until. PowerShell wraps the COM error: the innermost one counts.
function Ask([scriptblock]$Do, $Until = $null) {
    for ($i = 0; ; $i++) {
        try { return (& $Do) }
        catch {
            $e = $_.Exception; while ($e.InnerException) { $e = $e.InnerException }
            if ($i -ge 20 -or ($Until -and [DateTime]::UtcNow -ge $Until) -or ($e.HResult -ne -2147418111 -and $e.HResult -ne -2147417846)) { throw }
            Start-Sleep -Milliseconds 500
        }
    }
}
# every member of SOLIDWORKS is read and called late-bound through IDispatch:
# PowerShell's own COM binding (a member read with a dot) needs the type
# library the registry names, and reads every member as empty, without an
# error, when it points to a missing one (TYPE_E_ELEMENTNOTFOUND, left over by
# an uninstalled SOLIDWORKS version) - the running one then looked like none.
# $ByRef: the index of an out parameter, passed by reference (else
# DISP_E_TYPEMISMATCH).
function Read-Sw($Object, [string]$Name) {
    return [System.__ComObject].InvokeMember($Name, [Reflection.BindingFlags]::GetProperty, $null, $Object, $null)
}
function Invoke-Sw($Object, [string]$Name, [object[]]$Arguments = @(), [int]$ByRef = -1) {
    $how = $null
    if ($ByRef -ge 0) {
        $m = New-Object Reflection.ParameterModifier $Arguments.Count
        $m[$ByRef] = $true
        $how = [Reflection.ParameterModifier[]]@($m)
    }
    return [System.__ComObject].InvokeMember($Name, [Reflection.BindingFlags]::InvokeMethod, $null, $Object, $Arguments, $how, $null, $null)
}
# the answer is due within the app's limit (ASK_LIMIT, PowerShell's start included)
$deadline = [DateTime]::UtcNow.AddSeconds(14)
# SOLIDWORKS enters the running object table once it has started: a visible
# SOLIDWORKS of this session that is not there yet is asked again every 500 ms
while ($true) {
    try { $app = [Runtime.InteropServices.Marshal]::GetActiveObject('SldWorks.Application'); break }
    catch {
        # only a visible SOLIDWORKS in this user's own session counts: another
        # session's, a hidden automation run or one shutting down is none
        $seen = @()
        try {
            $own = (Get-Process -Id $PID).SessionId
            $seen = @(Get-Process -Name SLDWORKS -ErrorAction SilentlyContinue |
                Where-Object { $_.SessionId -eq $own -and $_.MainWindowHandle -ne [IntPtr]::Zero })
        } catch { }
        if ($seen.Count -eq 0) { Say 'none'; exit 0 }
        # the running object table is kept apart per integrity level: an elevated
        # TeamCraft cannot reach a SOLIDWORKS started normally, nor the reverse
        $admin = $false
        try { $admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) } catch { }
        if ($admin) { Say 'unreachable self-elevated'; exit 0 }
        # the program path of an elevated process cannot be read from a normal one
        if (@($seen | Where-Object { -not $_.Path }).Count -gt 0) { Say 'unreachable elevated'; exit 0 }
        if ([DateTime]::UtcNow -ge $deadline) { Say 'unreachable starting'; exit 0 }
        Start-Sleep -Milliseconds 500
    }
}
try {
    if (-not (Ask { Read-Sw $app 'Visible' } $deadline)) { Say 'none'; exit 0 }
    # StartupProcessCompleted (SOLIDWORKS 2015 and later): the start and its
    # add-ins are done; without the property (an error, or nothing read) it
    # counts as done
    while ($true) {
        try {
            $ready = Ask { Read-Sw $app 'StartupProcessCompleted' } $deadline
            $ready = ($null -eq $ready) -or [bool]$ready
        } catch { $ready = $true }
        if ($ready) { break }
        if ([DateTime]::UtcNow -ge $deadline) { Say 'unreachable starting'; exit 0 }
        Start-Sleep -Milliseconds 500
    }
    # the folder of the running program: the help leaves open whether the
    # path names SLDWORKS.exe or its folder, so both are taken
    $dir = [string](Ask { Invoke-Sw $app 'GetExecutablePath' } $deadline)
    if ($dir -match '\.exe$') { $dir = Split-Path -Parent $dir }
    # another installation only when the project group asks for no version
    # (-AnyVersion, #483)
    if (-not $AnyVersion -and -not (Same $dir $InstallDir)) { Say "version $dir"; exit 0 }
} catch { Say 'unreachable busy'; exit 0 }
# its main window: the app raises it - the process the user just clicked
# in may bring a window to the front, a background script may not (#483).
# The window of the visible process of this installation: the Frame method
# cannot be called late-bound ("write-only property"). An elevated process
# has no readable path and is left out; with two such processes the one
# that opens the file is not known, so none is raised.
$hwnd = 0
try {
    $own = (Get-Process -Id $PID).SessionId
    $main = @(Get-Process -Name SLDWORKS -ErrorAction SilentlyContinue |
        Where-Object { $_.SessionId -eq $own -and $_.MainWindowHandle -ne [IntPtr]::Zero -and $_.Path -and (Same (Split-Path -Parent $_.Path) $dir) })
    if ($main.Count -eq 1) { $hwnd = [int64]$main[0].MainWindowHandle }
} catch { }
# the install folder is named only when it is another installation
$where = ''
if (-not (Same $dir $InstallDir)) { $where = " $dir" }
Say "opening$where"
if ($hwnd -ne 0) {
    Say "window $hwnd"
}
# the app no longer waits: a failure is one more line. A loaded document -
# open, or a component of an open assembly - is activated by its file name
# with the extension (a part and an assembly may share the base name); any
# other is opened first, which does not always make it the active one.
try {
    $loaded = Ask { Invoke-Sw $app 'GetOpenDocumentByName' @($Path) }
    if ($null -eq $loaded) {
        $spec = Ask { Invoke-Sw $app 'GetOpenDocSpec' @($Path) }
        $doc = Ask { Invoke-Sw $app 'OpenDoc7' @($spec) }
        if ($null -eq $doc) {
            $code = [string](Ask { Read-Sw $spec 'Error' })
            Say "failed load error $code (swFileLoadError_e)"
            exit 0
        }
    }
    $name = [IO.Path]::GetFileName($Path)
    try {
        # the last argument is the out parameter Errors, not read
        [void](Ask { Invoke-Sw $app 'ActivateDoc3' @($name, $true, 0, [int]0) 3 })
    } catch {
        # a document just opened is in front already; one that was loaded is not
        if ($null -ne $loaded) { throw }
    }
} catch {
    $e = $_.Exception; while ($e.InnerException) { $e = $e.InnerException }
    $why = $e.Message -replace '\s+', ' '
    Say "failed $why"
}
"#;

/// The line [`INVENTOR_OPEN_SCRIPT`] prints when the file could not be
/// opened after it answered `opening`: `failed <reason>` → the reason (may
/// be empty); `None` for any other line.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_failure(line: &str) -> Option<String> {
    let line = line.trim();
    line.strip_prefix("failed")
        .filter(|r| r.is_empty() || r.starts_with(' '))
        .map(|r| r.trim().to_string())
}

/// What the wait for the script's answer gives: an answer as read; no answer
/// within [`ASK_LIMIT`] means a running Inventor that did not answer (only
/// asked after `tasklist` saw one) – the script is stopped (`true`); a script
/// that ended without an answer gives nothing to say.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn answer_after(
    received: Result<Running, std::sync::mpsc::RecvTimeoutError>,
) -> (Running, bool) {
    match received {
        Ok(answer) => (answer, false),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            (Running::Unreachable("busy".into()), true)
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => (Running::Nothing, false),
    }
}

/// How *Check out and open* goes on after asking a running instance.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))] // `Opened` is only constructed on Windows
pub enum Reuse {
    /// The running instance opens the file. The label of that instance
    /// (`Inventor 2025`) when it is another installation than the one
    /// [`plan`] chose; empty = the chosen one.
    Opened(String),
    /// Start a new instance; the note says why a running one was not used
    /// (empty = none runs).
    NewInstance(String),
    /// No Inventor runs and the working folder has a project file: start
    /// Inventor **with that project** and open the file in it once it is
    /// ready ([`start_with_project`]) – `Inventor.exe <file>` would start
    /// with whatever project was active last.
    StartWithProject(PathBuf),
    /// The running Inventor had another project active and no file open:
    /// it was switched to the working folder's project and opens the file
    /// (#607). `other` as in [`Reuse::Opened`]; `note` says what changed.
    Switched { other: String, note: String },
    /// Not opened (#607): the running Inventor has another project active
    /// and files open, so it cannot be switched – and a new instance would
    /// start with that same, last active project. The message says what to
    /// do.
    Refused(String),
}

/// What a running instance's answer means for *Check out and open*: the
/// note of a new instance (see [`running_note`]), or the file opened there –
/// with the label of the running installation when it is not `wanted`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn reuse_after(running: Running, wanted: &Installed, project: Option<&Path>) -> Reuse {
    let label = |dir: &str| {
        if dir.trim().is_empty() {
            String::new()
        } else {
            running_name(dir, wanted)
        }
    };
    match (running, project) {
        (Running::Opening(dir), _) => Reuse::Opened(label(&dir)),
        // #607: it had another project and nothing open – switched
        (Running::Switched { dir, from }, own) => Reuse::Switched {
            other: label(&dir),
            note: switched_note(&from, own),
        },
        // none runs: a new Inventor gets the working folder's project
        (Running::Nothing, Some(own)) => Reuse::StartWithProject(own.to_path_buf()),
        // #607: another project with files open – a new instance would
        // start with that same, last active project: not opened
        (Running::OtherProject(active), Some(own)) => Reuse::Refused(refused_note(&active, own)),
        (other, project) => {
            Reuse::NewInstance(running_note(&other, wanted, project).unwrap_or_default())
        }
    }
}

/// "the project Default" / "no project" for an active project file.
fn project_words(active: &str) -> String {
    if active.trim().is_empty() {
        "no project".to_string()
    } else {
        format!("the project {}", last_part(active))
    }
}

/// The note after the running Inventor was switched to the working
/// folder's project (#607).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn switched_note(from: &str, own: Option<&Path>) -> String {
    let own = own
        .map(|p| last_part(&p.to_string_lossy()))
        .unwrap_or_default();
    format!(
        "Inventor had {} active and no file open – TeamCraft switched it to the project {own}, the one of this working folder.",
        project_words(from)
    )
}

/// The message when a running Inventor with another project and open
/// files cannot open the file (#607).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn refused_note(active: &str, own: &Path) -> String {
    format!(
        "Not opened: Inventor is running with {}, not {}, and could not be switched to it (Inventor changes its project only with every file closed); a second Inventor would start with the same project. Close the files in Inventor (or Inventor itself), then open the file again.",
        project_words(active),
        last_part(&own.to_string_lossy())
    )
}

/// How long [`INVENTOR_START_SCRIPT`] waits for an Inventor it started to be
/// ready (a cold start with add-ins takes a minute or more).
#[cfg_attr(not(windows), allow(dead_code))]
pub const START_WAIT_SECS: u64 = 240;

/// What starts Inventor for the project file `project` (Windows):
/// `Inventor.exe` alone, with no file, so that nothing is open and
/// [`INVENTOR_START_SCRIPT`] can activate the project through the API
/// once Inventor is ready. Not `Bin\ipj.exe "<project>"`, the program of
/// the `.ipj` association: tried with Inventor 2027 (2026-12-16), it shows
/// the *Inventor Project Editor* window and starts nothing until the user
/// clicks *Inventor* (#607; research page *Opening a file in the running
/// CAD program*, section 5).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn start_command(program: &Path, project: &Path) -> (PathBuf, Vec<PathBuf>) {
    let _ = project;
    (program.to_path_buf(), Vec::new())
}

/// The note after *Check out and open* started Inventor with the project.
pub fn start_note(project: &Path) -> String {
    format!(
        "Inventor starts with the project {} – the file opens as soon as Inventor is ready.",
        last_part(&project.to_string_lossy())
    )
}

/// Whether a line of [`INVENTOR_START_SCRIPT`] says the file is open.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_opened(line: &str) -> bool {
    line.trim() == "opened"
}

/// Waits for the Inventor [`start_command`] started and opens the file in
/// it (#350 follow-up: *Check out and open* with no Inventor running always
/// gets the working folder's project). It looks for a **visible** Inventor
/// of the chosen installation in the running object table until
/// [`START_WAIT_SECS`], waits for `Ready`, compares
/// `ActiveDesignProject.FullFileName` with the project file and – when it
/// differs and no document is in memory, which `DesignProject.Activate`
/// requires – activates it (`DesignProjects` item with that file, else
/// `AddExisting`; `Activate(True)` also makes it the default of the next
/// session). Then it prints `window <handle>` (raised by the app) and opens
/// the file: `opened`, or `failed <why>` for anything that went wrong.
#[cfg_attr(not(windows), allow(dead_code))]
pub const INVENTOR_START_SCRIPT: &str = r#"param([Parameter(Mandatory = $true)][string]$Path, [Parameter(Mandatory = $true)][string]$InstallDir, [Parameter(Mandatory = $true)][string]$Project, [int]$WaitSeconds = 240)
if ($ExecutionContext.SessionState.LanguageMode -ne 'FullLanguage') { Write-Output 'failed Windows PowerShell may only run in Constrained Language mode on this computer (a policy of your organization), so TeamCraft cannot reach Inventor - open the file there'; exit 0 }
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
function Say([string]$Line) { [Console]::Out.WriteLine($Line); [Console]::Out.Flush() }
function Same([string]$A, [string]$B) {
    if (-not $A -or -not $B) { return $false }
    return [IO.Path]::GetFullPath($A).TrimEnd('\') -ieq [IO.Path]::GetFullPath($B).TrimEnd('\')
}
# Inventor rejects calls while it is busy (RPC_E_CALL_REJECTED 0x80010001,
# RPC_E_SERVERCALL_RETRYLATER 0x8001010A): ask again for up to 10 s
function Ask([scriptblock]$Do, $Until = $null) {
    for ($i = 0; ; $i++) {
        try { return (& $Do) }
        catch {
            $e = $_.Exception; while ($e.InnerException) { $e = $e.InnerException }
            if ($i -ge 20 -or ($Until -and [DateTime]::UtcNow -ge $Until) -or ($e.HResult -ne -2147418111 -and $e.HResult -ne -2147417846)) { throw }
            Start-Sleep -Milliseconds 500
        }
    }
}
$deadline = [DateTime]::UtcNow.AddSeconds($WaitSeconds)
# the Inventor just started enters the running object table once it is up;
# only a visible one of the installation that was started counts (a hidden
# STEP export is not it)
$app = $null
while ($null -eq $app) {
    try {
        $found = [Runtime.InteropServices.Marshal]::GetActiveObject('Inventor.Application')
        if ((Ask { $found.Visible } $deadline) -and (Same ([string](Ask { $found.InstallPath } $deadline)) $InstallDir)) { $app = $found }
    } catch { }
    if ($null -eq $app) {
        if ([DateTime]::UtcNow -ge $deadline) { Say 'failed Inventor did not start within the time TeamCraft waits - open the file there'; exit 0 }
        Start-Sleep -Milliseconds 1000
    }
}
# Ready: Inventor has finished starting; without the property it counts as ready
while ($true) {
    try { $ready = [bool](Ask { $app.Ready } $deadline) } catch { $ready = $true }
    if ($ready) { break }
    if ([DateTime]::UtcNow -ge $deadline) { Say 'failed Inventor did not finish starting within the time TeamCraft waits - open the file there'; exit 0 }
    Start-Sleep -Milliseconds 500
}
try {
    # one question: no project gives $null, [string] makes it ''
    $active = [string](Ask { $app.DesignProjectManager.ActiveDesignProject.FullFileName } $deadline)
    if (-not (Same $active $Project)) {
        # Activate requires every document to be closed
        if ([int](Ask { $app.Documents.Count } $deadline) -gt 0) { Say "failed Inventor started with the project $active and already has files open, so TeamCraft cannot switch it to $Project"; exit 0 }
        $manager = $app.DesignProjectManager
        $wanted = Ask { $hit = $null; foreach ($p in $manager.DesignProjects) { if (Same $p.FullFileName $Project) { $hit = $p } }; $hit } $deadline
        if ($null -eq $wanted) { $wanted = Ask { $manager.DesignProjects.AddExisting($Project) } $deadline }
        [void](Ask { $wanted.Activate($true) } $deadline)
        Say 'activated'
    }
    $hwnd = 0
    try { $hwnd = [int64](Ask { $app.MainFrameHWND } $deadline) } catch { }
    if ($hwnd -ne 0) { Say "window $hwnd" }
    [void](Ask { $app.Documents.Open($Path, $true) })
    Say 'opened'
} catch {
    $e = $_.Exception; while ($e.InnerException) { $e = $e.InnerException }
    $why = $e.Message -replace '\s+', ' '
    Say "failed $why"
}
"#;

/// Starts Inventor with the working folder's project file `project` and
/// opens `file` in it once it is ready ([`start_command`],
/// [`INVENTOR_START_SCRIPT`]); returns as soon as both are started – a
/// problem afterwards reaches `failed` (on the side, later). Windows only;
/// elsewhere an error, and the caller starts the program as before.
pub fn start_with_project(
    program: &Installed,
    file: &Path,
    project: &Path,
    failed: impl FnOnce(String) + Send + 'static,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        starting::start(program, file, project, failed)
    }
    #[cfg(not(windows))]
    {
        let _ = (program, file, project, failed);
        Err("Starting with a project is only done on Windows".into())
    }
}

/// Opens `file` in a running instance of `program` when that is the
/// installation [`plan`] chose – or any installed version when
/// `any_version` (the project group pins none, [`Wish::pins_version`]) –
/// and, for Inventor, has the working folder's project active (#350;
/// Inventor and SOLIDWORKS (#557) on Windows, see [`RUNNERS`] – any other
/// program, and anywhere else, nothing is asked and a new instance starts,
/// as before). The answer comes before the file is open: when the running
/// instance then fails to open it, `failed` gets the reason (on the side,
/// later).
pub fn open_in_running(
    program: &Installed,
    file: &Path,
    root: &Path,
    any_version: bool,
    failed: impl FnOnce(String) + Send + 'static,
) -> Reuse {
    let Some(runner) = runner(&program.family) else {
        return Reuse::NewInstance(String::new());
    };
    #[cfg(windows)]
    {
        let project = if runner.projects {
            project_file(file, root)
        } else {
            None
        };
        let answer = running::ask(
            runner,
            program,
            file,
            project.as_deref(),
            any_version,
            failed,
        );
        reuse_after(answer, program, project.as_deref())
    }
    #[cfg(not(windows))]
    {
        let _ = (runner, file, root, any_version, failed);
        Reuse::NewInstance(String::new())
    }
}

/// Lets the process `pid` (a connected CAD add-in's) bring its windows to the
/// front; only works right after a click of the user. Windows; elsewhere
/// nothing happens.
pub fn allow_foreground(pid: u32) {
    #[cfg(windows)]
    foreground::allow(pid);
    #[cfg(not(windows))]
    let _ = pid;
}

/// Brings the main window of a running `program` to the front, as its
/// TeamCraft add-in names it (src/cadlink.rs) – only a window that belongs to
/// one of the program's processes. Windows; elsewhere nothing happens.
pub fn raise_window(program: &Installed, window: i64) {
    #[cfg(windows)]
    {
        if let (Some(runner), Ok(handle)) = (runner(&program.family), isize::try_from(window)) {
            foreground::raise(handle, &running::running_pids(runner.image));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (program, window);
    }
}

/// What a script that ended without an answer said on its error output: the
/// first line that is not empty, cut at 160 characters ([`Running::Failed`]);
/// nothing said – [`Running::Nothing`], a new instance without a note.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn script_failure(errors: &str) -> Running {
    match errors.lines().map(str::trim).find(|l| !l.is_empty()) {
        None => Running::Nothing,
        Some(line) => {
            let mut cut: String = line.chars().take(160).collect();
            if cut.len() < line.len() {
                cut.push('…');
            }
            Running::Failed(cut)
        }
    }
}

/// Bringing Inventor's or SOLIDWORKS' window to the front (#483, #557):
/// Windows lets only the
/// process the user works in – TeamCraft, at the click – set the foreground
/// window, or a process it allowed; a background script cannot.
#[cfg(windows)]
mod foreground {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(process_id: u32) -> i32;
        fn GetWindowThreadProcessId(window: *mut c_void, process_id: *mut u32) -> u32;
        fn IsWindow(window: *mut c_void) -> i32;
        fn IsIconic(window: *mut c_void) -> i32;
        fn ShowWindow(window: *mut c_void, command: i32) -> i32;
        fn SetForegroundWindow(window: *mut c_void) -> i32;
    }

    /// `ShowWindow`: restore a minimized window.
    const SW_RESTORE: i32 = 9;

    /// Lets the process `pid` bring its own windows (and dialogs) to the
    /// front.
    pub fn allow(pid: u32) {
        // SAFETY: a plain value argument; a refusal only leaves it behind.
        unsafe {
            AllowSetForegroundWindow(pid);
        }
    }

    /// Restores (when minimized) and raises the window `handle` – only when
    /// it belongs to one of `pids`, the processes of the program (Inventor,
    /// SOLIDWORKS) seen running.
    pub fn raise(handle: isize, pids: &[u32]) {
        let window = handle as *mut c_void;
        // SAFETY: the calls take a window handle and plain values; the handle
        // is checked with IsWindow first, and a stale one only makes them fail.
        unsafe {
            if IsWindow(window) == 0 {
                return;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(window, &mut pid);
            if !pids.contains(&pid) {
                return;
            }
            AllowSetForegroundWindow(pid);
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
    }
}

#[cfg(windows)]
mod running {
    use super::*;
    use std::{
        io::{BufRead, Read},
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        sync::mpsc,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// The ids of the running processes of `image` (`Inventor.exe`,
    /// `SLDWORKS.exe`) – `tasklist` starts much faster than PowerShell, which
    /// is then only started when one runs.
    pub(super) fn running_pids(image: &str) -> Vec<u32> {
        Command::new("tasklist")
            .arg("/FI")
            .arg(format!("IMAGENAME eq {image}"))
            .args(["/FO", "CSV", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| tasklist_pids(&String::from_utf8_lossy(&o.stdout), image))
            .unwrap_or_default()
    }

    /// The first 4 KiB of the script's error output, read on the side so that
    /// the script never blocks on a full pipe.
    pub(super) fn first_errors(err: std::process::ChildStderr) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            const KEEP: usize = 4096;
            let mut err = err;
            let mut kept = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                match err.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let room = KEEP.saturating_sub(kept.len());
                        kept.extend_from_slice(&buf[..n.min(room)]);
                    }
                }
            }
            String::from_utf8_lossy(&kept).into_owned()
        })
    }

    pub fn ask(
        runner: &Runner,
        program: &Installed,
        file: &Path,
        project: Option<&Path>,
        any_version: bool,
        failed: impl FnOnce(String) + Send + 'static,
    ) -> Running {
        // Bin\Inventor.exe, SLDWORKS.exe → the install folder the program reports
        let Some(install) = runner.install_dir(&program.path) else {
            return Running::Nothing;
        };
        let pids = running_pids(runner.image);
        if pids.is_empty() {
            return Running::Nothing;
        }
        // TeamCraft has the foreground (the user just clicked): the program
        // may bring its windows and dialogs to the front while it opens the file
        for pid in &pids {
            super::foreground::allow(*pid);
        }
        let script = std::env::temp_dir().join(format!(
            "teamcraft-open-in-{}-{}-{}.ps1",
            runner.family,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        if std::fs::write(&script, runner.script).is_err() {
            return Running::Nothing;
        }
        let mut command = Command::new("powershell.exe");
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script)
            .arg("-Path")
            .arg(file)
            .arg("-InstallDir")
            .arg(install);
        if let Some(project) = project {
            command.arg("-Project").arg(project);
        }
        if any_version {
            command.arg("-AnyVersion");
        }
        let mut child = match command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(child) => child,
            Err(_) => {
                let _ = std::fs::remove_file(&script);
                return Running::Nothing;
            }
        };
        let errors = child.stderr.take().map(first_errors);
        let (tx, rx) = mpsc::channel();
        if let Some(out) = child.stdout.take() {
            let pids = pids.clone();
            std::thread::spawn(move || {
                let mut answered = false;
                let mut activated = None;
                let mut failed = Some(failed);
                for line in std::io::BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    if !answered {
                        if let Some(from) = parse_activated(&line) {
                            // #607: switched to the working folder's project
                            activated = Some(from);
                        } else if let Some(answer) = parse_answer(&line) {
                            answered = true;
                            let _ = tx.send(after_activation(answer, activated.take()));
                        }
                    } else if let Some(why) = parse_failure(&line) {
                        // after `opening`: the app already answered, so the
                        // failure is reported on the side
                        if let Some(report) = failed.take() {
                            report(why);
                        }
                    } else if let Some(window) = parse_window(&line) {
                        // after `opening`: the program's main window to the front
                        super::foreground::raise(window, &pids);
                    }
                }
            });
        }
        let received = rx.recv_timeout(ASK_LIMIT);
        let ended_silently = matches!(received, Err(mpsc::RecvTimeoutError::Disconnected));
        let (mut answer, stuck) = answer_after(received);
        if ended_silently {
            // no answer at all (an execution policy, for example): say why
            let said = errors.and_then(|e| e.join().ok()).unwrap_or_default();
            answer = script_failure(&said);
        }
        // the script goes on opening the file; collected on the side
        std::thread::spawn(move || {
            if stuck {
                let _ = child.kill();
            }
            let _ = child.wait();
            let _ = std::fs::remove_file(&script);
        });
        answer
    }
}

/// [`start_with_project`] on Windows: Inventor through [`start_command`],
/// then [`INVENTOR_START_SCRIPT`] in the background.
#[cfg(windows)]
mod starting {
    use super::*;
    use std::{
        io::BufRead,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub fn start(
        program: &Installed,
        file: &Path,
        project: &Path,
        failed: impl FnOnce(String) + Send + 'static,
    ) -> Result<(), String> {
        let install = runner("inventor")
            .and_then(|r| r.install_dir(&program.path))
            .ok_or_else(|| format!("{} has no install folder", program.label))?
            .to_path_buf();
        let (exe, args) = start_command(&program.path, project);
        let mut inventor = Command::new(&exe);
        inventor.args(&args);
        if let Some(dir) = project.parent() {
            inventor.current_dir(dir);
        }
        let mut started = inventor
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{} could not be started: {e}", program.label))?;
        std::thread::spawn(move || {
            let _ = started.wait();
        });
        // the script waits for that Inventor and opens the file in it
        let script = std::env::temp_dir().join(format!(
            "teamcraft-start-inventor-{}-{}.ps1",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        if let Err(e) = std::fs::write(&script, INVENTOR_START_SCRIPT) {
            failed(format!(
                "Inventor was started, but TeamCraft could not prepare opening the file ({e}) – open it there"
            ));
            return Ok(());
        }
        let child = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script)
            .arg("-Path")
            .arg(file)
            .arg("-InstallDir")
            .arg(&install)
            .arg("-Project")
            .arg(project)
            .arg("-WaitSeconds")
            .arg(START_WAIT_SECS.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(e) => {
                let _ = std::fs::remove_file(&script);
                failed(format!(
                    "Inventor was started, but TeamCraft could not run Windows PowerShell to open the file ({e}) – open it there"
                ));
                return Ok(());
            }
        };
        let errors = child.stderr.take().map(super::running::first_errors);
        let out = child.stdout.take();
        std::thread::spawn(move || {
            let mut failed = Some(failed);
            let mut done = false;
            if let Some(out) = out {
                for line in std::io::BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    if parse_opened(&line) {
                        done = true;
                    } else if let Some(why) = parse_failure(&line) {
                        done = true;
                        if let Some(report) = failed.take() {
                            report(why);
                        }
                    } else if let Some(window) = parse_window(&line) {
                        // the window of the Inventor just started to the front
                        let pids = super::running::running_pids("Inventor.exe");
                        super::foreground::raise(window, &pids);
                    }
                }
            }
            let _ = child.wait();
            let _ = std::fs::remove_file(&script);
            if !done {
                // the script ended without a word (an execution policy, say)
                let said = errors.and_then(|e| e.join().ok()).unwrap_or_default();
                let why = match script_failure(&said) {
                    Running::Failed(line) => format!(" ({line})"),
                    _ => String::new(),
                };
                if let Some(report) = failed.take() {
                    report(format!(
                        "Inventor was started, but TeamCraft could not open the file in it{why} – open it there"
                    ));
                }
            }
        });
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{os::windows::process::CommandExt, process::Command};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn reg(args: &[&str]) -> Option<String> {
        let out = Command::new("reg")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// `HKLM\SOFTWARE\SolidWorks\SOLIDWORKS <year>\Setup` → `SolidWorks Folder`.
    pub fn solidworks_from_registry() -> Vec<Installed> {
        let Some(listing) = reg(&["query", r"HKLM\SOFTWARE\SolidWorks"]) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for (version, key) in reg_subkeys(&listing, "SOLIDWORKS ") {
            let setup = format!(r"{key}\Setup");
            let Some(folder) = reg(&["query", &setup, "/v", "SolidWorks Folder"])
                .and_then(|a| reg_value(&a, "SolidWorks Folder"))
            else {
                continue;
            };
            let path = PathBuf::from(folder.trim_end_matches('\\')).join("SLDWORKS.exe");
            if path.is_file() && !found.iter().any(|f: &Installed| f.path == path) {
                found.push(Installed {
                    family: "solidworks".into(),
                    label: label("SolidWorks", &version),
                    version,
                    path,
                });
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(family: &str, version: &str) -> Installed {
        Installed {
            family: family.into(),
            version: version.into(),
            label: label(&short_name(family), version),
            path: PathBuf::from(format!("/p/{family}-{version}")),
        }
    }

    #[test]
    fn a_plan_says_which_running_instance_opened_the_file() {
        let installed = [inst("inventor", "2026")];
        let wish = Wish {
            file_family: "inventor".into(),
            ..Wish::default()
        };
        let mut same = plan(&installed, &wish);
        let reason = same.reason.clone();
        same.reused_by(String::new());
        assert!(same.reused);
        assert_eq!(same.label, "Inventor 2026");
        assert_eq!(same.reason, reason, "the planned one: nothing to explain");
        let mut other = plan(&installed, &wish);
        other.reused_by("Inventor 2025".into());
        assert!(other.reused);
        assert_eq!(other.label, "Inventor 2025");
        assert!(
            other
                .reason
                .starts_with("Inventor 2025 was already running")
                && other.reason.contains("Inventor 2026 would have started"),
            "{}",
            other.reason
        );
        assert_eq!(join_notes("", ""), "");
        assert_eq!(join_notes("One.", ""), "One.");
        assert_eq!(join_notes("", "Two."), "Two.");
        assert_eq!(join_notes("One.", "Two."), "One. Two.");
    }

    #[test]
    fn folder_names_give_the_version() {
        let inventor = WINDOWS[0];
        assert_eq!(
            folder_version(&inventor, "Inventor 2026").as_deref(),
            Some("2026")
        );
        assert_eq!(
            folder_version(&inventor, "inventor 2025").as_deref(),
            Some("2025")
        );
        assert_eq!(folder_version(&inventor, "Inventor Nastran 2026"), None);
        assert_eq!(folder_version(&inventor, "Inventor"), None, "no version");
        assert_eq!(folder_version(&inventor, "Inv"), None);
        let nx = WINDOWS[2];
        assert_eq!(folder_version(&nx, "NX2312").as_deref(), Some("2312"));
        assert_eq!(folder_version(&nx, "NX 1980").as_deref(), Some("1980"));
        let catia = WINDOWS[4];
        assert_eq!(folder_version(&catia, "B33").as_deref(), Some("33"));
        assert_eq!(folder_version(&catia, "Backup"), None);
        let rhino = MACOS[1];
        assert_eq!(folder_version(&rhino, "Rhino 8.app").as_deref(), Some("8"));
        let freecad = MACOS[0];
        assert_eq!(folder_version(&freecad, "FreeCAD.app").as_deref(), Some(""));
        assert_eq!(folder_version(&freecad, "FreeCAD_old.app"), None);
    }

    #[test]
    fn scan_finds_versioned_installations() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().to_path_buf();
        for rel in [
            "Autodesk/Inventor 2025/Bin/Inventor.exe",
            "Autodesk/Inventor 2026/Bin/Inventor.exe",
            "Autodesk/Inventor Nastran 2026/Bin/Inventor.exe",
            "SOLIDWORKS Corp/SOLIDWORKS/SLDWORKS.exe",
            "FreeCAD 1.0/bin/FreeCAD.exe",
        ] {
            let p = join(&base, rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"").unwrap();
        }
        // a folder without the program is no installation
        std::fs::create_dir_all(join(&base, "Autodesk/Inventor 2024/Bin")).unwrap();
        let mut found: Vec<(String, String)> = scan(&[base.clone(), base], &WINDOWS)
            .into_iter()
            .map(|i| (i.family, i.label))
            .collect();
        found.sort();
        assert_eq!(
            found,
            vec![
                ("freecad".into(), "FreeCAD 1.0".into()),
                ("inventor".into(), "Inventor 2025".into()),
                ("inventor".into(), "Inventor 2026".into()),
                ("solidworks".into(), "SolidWorks".into()),
            ]
        );
    }

    #[test]
    fn registry_answers_are_read() {
        let listing = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\SolidWorks\\Applications\r\n\
            HKEY_LOCAL_MACHINE\\SOFTWARE\\SolidWorks\\SOLIDWORKS 2024\r\n\
            HKEY_LOCAL_MACHINE\\SOFTWARE\\SolidWorks\\SOLIDWORKS 2025\r\n";
        let keys = reg_subkeys(listing, "SOLIDWORKS ");
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[1].0, "2025");
        assert!(keys[1].1.ends_with("SOLIDWORKS 2025"));
        let answer = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\SolidWorks\\SOLIDWORKS 2025\\Setup\r\n    \
            SolidWorks Folder    REG_SZ    C:\\Program Files\\SOLIDWORKS Corp\\SOLIDWORKS\\\r\n";
        assert_eq!(
            reg_value(answer, "SolidWorks Folder").as_deref(),
            Some("C:\\Program Files\\SOLIDWORKS Corp\\SOLIDWORKS\\")
        );
        assert_eq!(reg_value(answer, "Other"), None);
    }

    #[test]
    fn versions_are_ordered_by_their_numbers() {
        assert_eq!(compare_versions("2026", "2025"), Ordering::Greater);
        assert_eq!(compare_versions("10.0.0.0", "9.1.0.0"), Ordering::Greater);
        assert_eq!(compare_versions("33", "28"), Ordering::Greater);
        assert_eq!(compare_versions("2312", "1980"), Ordering::Greater);
        assert_eq!(compare_versions("", "1"), Ordering::Less);
        assert!(same_version("2312", "NX 2312"));
        assert!(same_version("2026", "2026"));
        assert!(!same_version("2025", "2026"));
    }

    #[test]
    fn the_group_version_wins_else_the_newest() {
        let all = [
            inst("inventor", "2025"),
            inst("inventor", "2026"),
            inst("inventor", "2027"),
            inst("solidworks", "2025"),
        ];
        let (p, exact) = choose(&all, "inventor", "2026").unwrap();
        assert_eq!((p.version.as_str(), exact), ("2026", true));
        let (p, exact) = choose(&all, "inventor", "2024").unwrap();
        assert_eq!(
            (p.version.as_str(), exact),
            ("2027", false),
            "newest instead"
        );
        let (p, exact) = choose(&all, "inventor", "").unwrap();
        assert_eq!((p.version.as_str(), exact), ("2027", true));
        assert!(choose(&all, "nx", "").is_none());
    }

    #[test]
    fn plans_follow_the_group_and_the_file() {
        let all = [
            inst("inventor", "2025"),
            inst("inventor", "2026"),
            inst("solidworks", "2024"),
        ];
        let wish = |file: &str, group: &str, version: &str| Wish {
            file_family: file.into(),
            group_family: group.into(),
            group_version: version.into(),
        };
        // the group's version
        let p = plan(&all, &wish("inventor", "inventor", "2025"));
        assert_eq!(p.label, "Inventor 2025");
        assert!(!p.fallback);
        assert!(p
            .reason
            .contains("default CAD program of the project group"));
        // the group's version is missing: the newest one
        let p = plan(&all, &wish("inventor", "inventor", "2027"));
        assert_eq!(p.label, "Inventor 2026");
        assert!(p.fallback && p.reason.contains("not installed"));
        // no default: the newest version that fits the file
        let p = plan(&all, &wish("inventor", "", ""));
        assert_eq!(p.label, "Inventor 2026");
        assert!(p.reason.contains("no default CAD program"), "{}", p.reason);
        // a file of another program than the group's
        let p = plan(&all, &wish("solidworks", "inventor", "2026"));
        assert_eq!(p.label, "SolidWorks 2024");
        // not installed: the operating system
        let p = plan(&all, &wish("nx", "", ""));
        assert!(p.program.is_none() && p.fallback);
        assert!(p.reason.contains("NX was not found"), "{}", p.reason);
        // neutral files
        let p = plan(&all, &wish("", "inventor", "2026"));
        assert!(p.program.is_none() && !p.fallback);
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"").unwrap();
    }

    #[test]
    fn the_nearest_single_project_file_counts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("TeamCraft");
        let design = root.join("GRAKSLER").join("Design");
        let part = design.join("Arm").join("A-100").join("arm.ipt");
        touch(&part);
        // nothing up to the working folder: unknown
        assert_eq!(project_file(&part, &root), None);
        // the group's project file, found from a sub folder
        touch(&design.join("Graksler 4.3.IPJ"));
        assert_eq!(
            project_file(&part, &root),
            Some(design.join("Graksler 4.3.IPJ"))
        );
        // a nearer one wins
        touch(&design.join("Arm").join("Arm.ipj"));
        assert_eq!(
            project_file(&part, &root),
            Some(design.join("Arm").join("Arm.ipj"))
        );
        // two in the nearest folder that has any: unknown, not the next one up
        touch(&design.join("Arm").join("Old.ipj"));
        assert_eq!(project_file(&part, &root), None);
        // the working folder itself is searched, nothing above it
        let other = root.join("OTHER").join("x.ipt");
        touch(&other);
        touch(&dir.path().join("Above.ipj"));
        assert_eq!(project_file(&other, &root), None);
        touch(&root.join("Root.ipj"));
        assert_eq!(project_file(&other, &root), Some(root.join("Root.ipj")));
        // a file outside the working folder
        assert_eq!(project_file(&dir.path().join("loose.ipt"), &root), None);
    }

    #[test]
    fn a_project_file_of_any_kind_is_seen() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("TeamCraft");
        let part = root.join("G").join("Design").join("Arm").join("arm.ipt");
        touch(&part);
        assert!(!has_project_file(&part, &root));
        // two in one folder: unknown for project_file, but there (#607:
        // nothing is fetched then)
        touch(&root.join("G").join("Design").join("A.ipj"));
        touch(&root.join("G").join("Design").join("B.ipj"));
        assert_eq!(project_file(&part, &root), None);
        assert!(has_project_file(&part, &root));
        // above the working folder does not count
        touch(&dir.path().join("Above.ipj"));
        assert!(!has_project_file(
            &dir.path().join("x").join("y.ipt"),
            &root
        ));
    }

    #[test]
    fn the_servers_project_file_is_chosen_as_a_local_one_would_be() {
        let root = PathBuf::from("/w/TeamCraft-plm.example.org");
        let part = root
            .join("GRAKSLER")
            .join("GRAKSLER")
            .join("Design")
            .join("Bremse")
            .join("actuationbracket.iam");
        let design = root.join("GRAKSLER").join("GRAKSLER").join("Design");
        // the group's project file in a folder above the file (#607)
        assert_eq!(
            server_project_for(&part, &root, std::slice::from_ref(&design)),
            Some(0)
        );
        // the folder named in another case, as the server may send it
        let upper = root.join("GRAKSLER").join("GRAKSLER").join("DESIGN");
        assert_eq!(server_project_for(&part, &root, &[upper]), Some(0));
        // a nearer one wins; one of another branch does not count
        let bremse = design.join("Bremse");
        let other = design.join("Fahrwerk");
        assert_eq!(
            server_project_for(
                &part,
                &root,
                &[design.clone(), other.clone(), bremse.clone()]
            ),
            Some(2)
        );
        assert_eq!(server_project_for(&part, &root, &[other]), None);
        // two in the nearest folder that has any: unknown, as for local ones
        assert_eq!(
            server_project_for(&part, &root, &[bremse.clone(), bremse, design.clone()]),
            None
        );
        // at the top of the working folder, and nothing above it
        assert_eq!(
            server_project_for(&part, &root, std::slice::from_ref(&root)),
            Some(0)
        );
        assert_eq!(
            server_project_for(&part, &root, &[PathBuf::from("/w")]),
            None
        );
        // a file outside the working folder, and no project files at all
        assert_eq!(
            server_project_for(Path::new("/elsewhere/a.iam"), &root, &[design]),
            None
        );
        assert_eq!(server_project_for(&part, &root, &[]), None);
    }

    #[test]
    fn a_switch_before_opening_is_read() {
        assert_eq!(
            parse_activated(r"activated C:\x\Default.ipj").as_deref(),
            Some(r"C:\x\Default.ipj")
        );
        assert_eq!(parse_activated("activated \r").as_deref(), Some(""));
        assert_eq!(parse_activated("activatedx"), None);
        assert_eq!(parse_activated("opening"), None);
        // `opening` after it is a switch; any other answer stays as it is
        assert_eq!(
            after_activation(
                Running::Opening(String::new()),
                Some(r"C:\x\Default.ipj".into())
            ),
            Running::Switched {
                dir: String::new(),
                from: r"C:\x\Default.ipj".into()
            }
        );
        assert_eq!(
            after_activation(Running::Opening(String::new()), None),
            Running::Opening(String::new())
        );
        assert_eq!(
            after_activation(Running::Nothing, Some(String::new())),
            Running::Nothing
        );
    }

    #[test]
    fn the_running_inventor_answers_are_read() {
        assert_eq!(parse_answer("none\r"), Some(Running::Nothing));
        assert_eq!(
            parse_answer(" opening "),
            Some(Running::Opening(String::new()))
        );
        // another installation opens it (the group pins no version, #483)
        assert_eq!(
            parse_answer(r"opening C:\Program Files\Autodesk\Inventor 2025\"),
            Some(Running::Opening(
                r"C:\Program Files\Autodesk\Inventor 2025\".into()
            ))
        );
        assert_eq!(parse_answer("openings"), None);
        assert_eq!(
            parse_answer("unreachable"),
            Some(Running::Unreachable(String::new()))
        );
        // with the reason the script found (#483)
        for why in [
            "constrained",
            "self-elevated",
            "elevated",
            "starting",
            "busy",
        ] {
            assert_eq!(
                parse_answer(&format!("unreachable {why}\r")),
                Some(Running::Unreachable(why.into()))
            );
        }
        assert_eq!(
            parse_answer(r"version C:\Program Files\Autodesk\Inventor 2025\"),
            Some(Running::OtherVersion(
                r"C:\Program Files\Autodesk\Inventor 2025\".into()
            ))
        );
        assert_eq!(
            parse_answer(r"project C:\TeamCraft\OTHER\Other.ipj"),
            Some(Running::OtherProject(
                r"C:\TeamCraft\OTHER\Other.ipj".into()
            ))
        );
        // no active project: the bare word
        assert_eq!(
            parse_answer("project "),
            Some(Running::OtherProject(String::new()))
        );
        assert_eq!(parse_answer("projects x"), None);
        assert_eq!(parse_answer("WARNING: something"), None);
        assert_eq!(parse_answer(""), None);
        // the word, never a prefix of it
        assert_eq!(
            parse_answer("unreachable \r"),
            Some(Running::Unreachable(String::new()))
        );
        assert_eq!(parse_answer("unreachables"), None);
        // a failure after `opening` is not an answer
        assert_eq!(parse_answer("failed The file is locked."), None);
    }

    #[test]
    fn a_failure_after_opening_is_read() {
        assert_eq!(
            parse_failure("failed Cannot open C:\\w\\a.ipt.\r").as_deref(),
            Some(r"Cannot open C:\w\a.ipt.")
        );
        assert_eq!(parse_failure("failed").as_deref(), Some(""));
        assert_eq!(parse_failure("failedx"), None);
        assert_eq!(parse_failure("opening"), None);
        assert_eq!(parse_failure(""), None);
    }

    #[test]
    fn no_answer_in_time_is_an_inventor_that_did_not_answer() {
        use std::sync::mpsc::RecvTimeoutError;
        let wanted = inst("inventor", "2026");
        // tasklist saw Inventor, the script did not answer within ASK_LIMIT:
        // the script is stopped, and the note says why a new instance starts
        let (answer, stop) = answer_after(Err(RecvTimeoutError::Timeout));
        assert_eq!(
            (answer.clone(), stop),
            (Running::Unreachable("busy".into()), true)
        );
        assert!(running_note(&answer, &wanted, None)
            .unwrap()
            .starts_with("Inventor is running but did not answer"));
        // a script that ended without an answer: nothing to say
        assert_eq!(
            answer_after(Err(RecvTimeoutError::Disconnected)),
            (Running::Nothing, false)
        );
        assert_eq!(
            answer_after(Ok(Running::Opening(String::new()))),
            (Running::Opening(String::new()), false)
        );
    }

    #[test]
    fn the_script_says_only_what_is_read() {
        // every answer the script prints is one parse_answer knows
        let says = said(INVENTOR_OPEN_SCRIPT);
        assert_eq!(
            says,
            vec![
                // not in the running object table: none in this session, or
                // why a visible one of this session cannot be reached (#483)
                "none",
                "unreachable self-elevated",
                "unreachable elevated",
                "unreachable starting",
                // asked: not visible, not ready in time, another version or
                // project, busy
                "none",
                "unreachable starting",
                "version $dir",
                "project $active",
                // #607: another project and no file open - switched, said
                // before the answer; a switch that failed is the same answer
                "project $active",
                "activated $active",
                "unreachable busy",
                "opening$where",
                // after the answer: the window to raise, a failure to open
                "window $hwnd",
                "failed $why"
            ]
        );
        let (answers, after) = says.split_at(says.len() - 2);
        for said in answers {
            if said.starts_with("activated") {
                // not an answer: the note before `opening` (#607)
                let line = said.replace("$active", r"C:\p.ipj");
                assert_eq!(parse_answer(&line), None);
                assert_eq!(parse_activated(&line).as_deref(), Some(r"C:\p.ipj"));
                continue;
            }
            for place in ["", r" C:\x"] {
                let line = said
                    .replace("$dir", r"C:\x")
                    .replace("$active", r"C:\p.ipj")
                    .replace("$where", place);
                assert!(parse_answer(&line).is_some(), "{line}");
            }
        }
        // Constrained Language mode is told first, with a cmdlet that works
        // there, before anything that would fail in that mode (#483)
        let constrained = INVENTOR_OPEN_SCRIPT
            .find("if ($ExecutionContext.SessionState.LanguageMode -ne 'FullLanguage') { Write-Output 'unreachable constrained'; exit 0 }")
            .unwrap();
        assert!(constrained < INVENTOR_OPEN_SCRIPT.find("[Console]::").unwrap());
        assert_eq!(
            parse_answer("unreachable constrained"),
            Some(Running::Unreachable("constrained".into()))
        );
        // another installation is used only when the group pins no version
        // (#483), and it is named in the answer
        assert!(INVENTOR_OPEN_SCRIPT.contains(
            "if (-not $AnyVersion -and -not (Same $dir $InstallDir)) { Say \"version $dir\""
        ));
        assert!(INVENTOR_OPEN_SCRIPT
            .contains("if (-not (Same $dir $InstallDir)) { $where = \" $dir\" }"));
        // the window is raised by the app, not by the background script
        // (Windows lets only the foreground process do it, #483)
        assert!(INVENTOR_OPEN_SCRIPT.contains("Ask { $app.MainFrameHWND } $deadline"));
        assert!(!INVENTOR_OPEN_SCRIPT.contains("AppActivate"));
        assert!(!INVENTOR_OPEN_SCRIPT.contains("WScript.Shell"));
        let window = after[0].replace("$hwnd", "132456");
        assert_eq!(parse_answer(&window), None);
        assert_eq!(parse_failure(&window), None);
        assert_eq!(parse_window(&window), Some(132456));
        // the failure after `opening` is its own line, never an answer
        let failed = after[1].replace("$why", "Locked.");
        assert_eq!(parse_answer(&failed), None);
        assert_eq!(parse_window(&failed), None);
        assert_eq!(parse_failure(&failed).as_deref(), Some("Locked."));
        // the answer comes before the file is opened (a large assembly loads
        // for minutes), and only the user's visible instance is used
        let opening = INVENTOR_OPEN_SCRIPT.find("Say \"opening$where\"").unwrap();
        assert!(INVENTOR_OPEN_SCRIPT.find("Say \"window $hwnd\"").unwrap() > opening);
        assert!(INVENTOR_OPEN_SCRIPT.find("Documents.Open").unwrap() > opening);
        assert!(INVENTOR_OPEN_SCRIPT.contains("if (-not (Ask { $app.Visible } $deadline))"));
        assert!(!INVENTOR_OPEN_SCRIPT.contains("New-Object -ComObject 'Inventor.Application'"));
        // not in the ROT (#483): only a visible Inventor of this user's own
        // Windows session is one that cannot be reached – another session's
        // or a hidden automation run is none; a starting one is asked again
        // until the deadline, which is set before the first question
        let rot = INVENTOR_OPEN_SCRIPT.find("GetActiveObject").unwrap();
        assert!(INVENTOR_OPEN_SCRIPT.find("$deadline =").unwrap() < rot);
        let guarded = INVENTOR_OPEN_SCRIPT
            .find("try {\n    if (-not (Ask { $app.Visible }")
            .unwrap();
        let first_catch = &INVENTOR_OPEN_SCRIPT[rot..guarded];
        assert!(
            first_catch.contains("$_.SessionId -eq $own"),
            "{first_catch}"
        );
        assert!(first_catch.contains("MainWindowHandle -ne [IntPtr]::Zero"));
        assert!(first_catch.contains("if ($seen.Count -eq 0) { Say 'none'; exit 0 }"));
        assert!(first_catch
            .contains("IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)"));
        assert!(first_catch.contains(
            "if ([DateTime]::UtcNow -ge $deadline) { Say 'unreachable starting'; exit 0 }"
        ));
        assert!(first_catch.contains("Start-Sleep -Milliseconds 500"));
        // after `opening` every failure is caught and reported, and only a
        // document with a window is activated
        let open = &INVENTOR_OPEN_SCRIPT[opening..];
        assert!(open.contains("$app.Documents.VisibleDocuments"));
        assert!(open.contains("Say \"failed $why\""));
        // the project is compared only when the working folder has one
        // (#483): Inventor always has a project active, Default at least
        let compare = INVENTOR_OPEN_SCRIPT.find("if ($Project) {").unwrap();
        assert!(
            INVENTOR_OPEN_SCRIPT
                .find("Say \"project $active\"")
                .unwrap()
                > compare
        );
        // a busy Inventor is asked again (RPC_E_CALL_REJECTED,
        // RPC_E_SERVERCALL_RETRYLATER) – on the innermost error, PowerShell
        // wraps the COM one – at most 20 times
        assert!(INVENTOR_OPEN_SCRIPT.contains("-2147418111"));
        assert!(INVENTOR_OPEN_SCRIPT.contains("-2147417846"));
        assert!(INVENTOR_OPEN_SCRIPT.contains("while ($e.InnerException)"));
        assert!(INVENTOR_OPEN_SCRIPT.contains("$i -ge 20"));
    }

    /// Every question to Inventor goes through `Ask` (asked again while
    /// busy), and every one before the answer is inside the `try` that
    /// answers `unreachable busy` and stops at the deadline. Inventor's
    /// objects are held only in `$app`, `$d` and `$doc`: every member access
    /// on them is inside an `Ask { … }` on its line.
    #[test]
    fn every_question_to_inventor_is_asked_again_and_answered() {
        let script = INVENTOR_OPEN_SCRIPT;
        let rot = script.find("GetActiveObject").unwrap();
        for line in script[rot..].lines() {
            for object in ["$app.", "$d.", "$doc."] {
                for (at, _) in line.match_indices(object) {
                    let asked = line[..at].rfind("Ask {").is_some_and(|ask| {
                        // the Ask's block is still open at the access
                        let inside = &line[ask..at];
                        inside.matches('{').count() > inside.matches('}').count()
                    });
                    assert!(asked, "a question outside Ask: {line}");
                }
            }
        }
        // no other variable keeps one of Inventor's objects ($ready and
        // $hwnd hold a yes/no and a number); inside one Ask block, as in the
        // project switch (#607), a variable lives only for that question
        for line in script[rot..].lines() {
            let held = line
                .trim_start()
                .split_once(" = ")
                .map(|(v, _)| v)
                .filter(|v| v.starts_with('$'));
            if let Some(var) = held.filter(|_| line.contains("Ask {")) {
                assert!(
                    ["$dir", "$active", "$doc", "$ready", "$hwnd"].contains(&var),
                    "an object of Inventor kept in {var}: {line}"
                );
            }
        }
        let opening = script.find("Say \"opening$where\"").unwrap();
        let start = script
            .find("try {\n    if (-not (Ask { $app.Visible }")
            .unwrap();
        let end = start
            + script[start..]
                .find("} catch { Say 'unreachable busy'")
                .unwrap();
        assert!(end < opening);
        let mut asked = 0;
        for (at, _) in script[rot..opening].match_indices("$app.") {
            let at = rot + at;
            assert!(at > start && at < end, "outside the try: {}", &script[at..]);
        }
        for line in script[start..end].lines().filter(|l| l.contains("Ask {")) {
            asked += 1;
            assert!(line.contains("} $deadline"), "no deadline: {line}");
        }
        // Visible, Ready, InstallPath, the active project, the open documents
        // and the switch to the working folder's project (#607), the main window
        assert_eq!(asked, 7);
    }

    /// The questions before the answer stop at the deadline, which leaves
    /// time for PowerShell to start and for the last call within ASK_LIMIT;
    /// without it, three questions of 10 s each would run past it.
    #[test]
    fn the_answer_comes_within_the_limit() {
        assert!(INVENTOR_OPEN_SCRIPT.contains(&format!("AddSeconds({ASK_DEADLINE_SECS})")));
        // PowerShell's start (up to 3 s), one more retry pause and the call
        // that is running at the deadline
        let margin = 5;
        assert!(ASK_DEADLINE_SECS + margin <= ASK_LIMIT.as_secs());
        let retry = INVENTOR_OPEN_SCRIPT.contains("($Until -and [DateTime]::UtcNow -ge $Until)");
        assert!(retry, "Ask stops at the deadline");
    }

    #[test]
    fn notes_say_why_a_new_instance_starts() {
        let wanted = inst("inventor", "2026");
        assert_eq!(running_note(&Running::Nothing, &wanted, None), None);
        assert_eq!(
            running_note(&Running::Opening(String::new()), &wanted, None),
            None
        );
        let other = Running::OtherVersion(r"C:\Program Files\Autodesk\Inventor 2025\".into());
        assert_eq!(
            running_note(&other, &wanted, None).unwrap(),
            "Inventor 2025 is running, not Inventor 2026 – opened in a new instance."
        );
        let own = PathBuf::from("/w/GRAKSLER/Design/Graksler 4.3.ipj");
        let project = Running::OtherProject(
            r"C:\Users\Public\Documents\Autodesk\Inventor 2026\Default.ipj".into(),
        );
        assert_eq!(
            running_note(&project, &wanted, Some(&own)).unwrap(),
            "Inventor is running with the project Default, not Graksler 4.3 – opened in a new instance."
        );
        let none = Running::OtherProject(String::new());
        assert_eq!(
            running_note(&none, &wanted, Some(&own)).unwrap(),
            "Inventor is running with no project, not Graksler 4.3 – opened in a new instance."
        );
        // without a project file in the working folder (#483) only the
        // running one is named
        let default = Running::OtherProject(r"C:\x\Default.ipj".into());
        assert_eq!(
            running_note(&default, &wanted, None).unwrap(),
            "Inventor is running with the project Default – opened in a new instance."
        );
        assert_eq!(
            running_note(&none, &wanted, None).unwrap(),
            "Inventor is running with no project – opened in a new instance."
        );
        let note = running_note(&Running::Unreachable(String::new()), &wanted, None).unwrap();
        assert!(
            note.starts_with("Inventor is running but did not answer"),
            "{note}"
        );
        assert!(note.contains("administrator"), "{note}");
        // each reason the script found has its own note (#483)
        let note =
            |why: &str| running_note(&Running::Unreachable(why.into()), &wanted, None).unwrap();
        assert!(note("constrained").contains("Constrained Language mode"));
        assert!(note("self-elevated").contains("TeamCraft runs as administrator"));
        assert!(note("elevated").contains("Inventor is running as administrator"));
        assert!(note("starting").contains("still starting"));
        assert!(note("busy").starts_with("Inventor is running but did not answer"));
        assert!(note("anything else").starts_with("Inventor is running but did not answer"));
        for why in [
            "constrained",
            "self-elevated",
            "elevated",
            "starting",
            "busy",
        ] {
            assert!(
                note(why).ends_with("opened in a new instance.")
                    || note(why).ends_with("Opened in a new instance."),
                "{why}"
            );
        }
        // a script that could not run says why
        assert_eq!(
            running_note(&Running::Failed("Scripts are disabled.".into()), &wanted, None).unwrap(),
            "TeamCraft could not ask the running Inventor (Scripts are disabled.) – opened in a new instance."
        );
        assert_eq!(
            running_note(&Running::Failed(String::new()), &wanted, None).unwrap(),
            "TeamCraft could not ask the running Inventor – opened in a new instance."
        );
    }

    #[test]
    fn a_script_that_did_not_run_says_why() {
        // the first line of the error output, cut at 160 characters
        let policy = "\r\nFile C:\\t\\x.ps1 cannot be loaded because running scripts is disabled on this system.\r\nAt line:1 char:1\r\n";
        assert_eq!(
            script_failure(policy),
            Running::Failed(
                r"File C:\t\x.ps1 cannot be loaded because running scripts is disabled on this system."
                    .into()
            )
        );
        let long = "x".repeat(400);
        match script_failure(&long) {
            Running::Failed(cut) => {
                assert_eq!(cut.chars().count(), 161);
                assert!(cut.ends_with('…'));
            }
            other => panic!("{other:?}"),
        }
        // nothing said: nothing to tell (a new instance without a note)
        assert_eq!(script_failure(""), Running::Nothing);
        assert_eq!(script_failure(" \r\n\n"), Running::Nothing);
    }

    #[test]
    fn the_window_line_is_read() {
        assert_eq!(parse_window("window 132456\r"), Some(132456));
        assert_eq!(parse_window(" window  987 "), Some(987));
        // a null or broken handle raises nothing
        assert_eq!(parse_window("window 0"), None);
        assert_eq!(parse_window("window"), None);
        assert_eq!(parse_window("window x"), None);
        assert_eq!(parse_window("windows 5"), None);
        assert_eq!(parse_window("opening"), None);
    }

    #[test]
    fn tasklist_answers_are_read() {
        let running = "\"Inventor.exe\",\"10244\",\"Console\",\"1\",\"1.234.567 K\"\r\n";
        assert_eq!(tasklist_pids(running, "Inventor.exe"), vec![10244]);
        assert_eq!(
            tasklist_pids(&running.to_lowercase(), "Inventor.exe"),
            vec![10244]
        );
        // two instances (two versions side by side)
        let two =
            format!("{running}\"Inventor.exe\",\"5120\",\"Console\",\"1\",\"2,345,678 K\"\r\n");
        assert_eq!(tasklist_pids(&two, "Inventor.exe"), vec![10244, 5120]);
        assert!(tasklist_pids(
            "INFORMATION: Es werden keine Aufgaben mit den angegebenen Kriterien ausgeführt.\r\n",
            "Inventor.exe"
        )
        .is_empty());
        assert!(tasklist_pids("\"InventorHelper.exe\",\"1\"", "Inventor.exe").is_empty());
        assert!(tasklist_pids("\"Inventor.exe\",\"x\"", "Inventor.exe").is_empty());
        assert!(tasklist_pids("", "Inventor.exe").is_empty());
    }

    #[test]
    fn only_inventor_and_solidworks_are_asked_and_only_on_windows() {
        assert!(runner("inventor").is_some());
        assert!(runner("solidworks").is_some(), "#557");
        for family in ["nx", "creo", "catia", "solid-edge", "freecad", ""] {
            assert!(runner(family).is_none(), "{family}");
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.prt");
        // any other program always starts anew
        assert_eq!(
            open_in_running(&inst("nx", "2312"), &file, dir.path(), true, |_| {}),
            Reuse::NewInstance(String::new())
        );
        // elsewhere than on Windows nothing is asked
        if cfg!(not(windows)) {
            for family in ["inventor", "solidworks"] {
                assert_eq!(
                    open_in_running(&inst(family, "2026"), &file, dir.path(), true, |_| {}),
                    Reuse::NewInstance(String::new()),
                    "{family}"
                );
            }
        }
    }

    /// The runners match the install layouts: the image is the layout's
    /// program, the install depth its folders (`Bin/Inventor.exe` → 2).
    #[test]
    fn runners_match_the_install_layouts() {
        for r in RUNNERS {
            let layout = WINDOWS.iter().find(|l| l.family == r.family).unwrap();
            let exe = layout.exe.rsplit('/').next().unwrap();
            assert!(exe.eq_ignore_ascii_case(r.image), "{}", r.family);
            assert_eq!(
                layout.exe.split('/').count(),
                r.install_depth,
                "{}",
                r.family
            );
        }
        let inventor = runner("inventor").unwrap();
        let path = PathBuf::from("C:/Program Files/Autodesk/Inventor 2026/Bin/Inventor.exe");
        assert_eq!(
            inventor.install_dir(&path),
            Some(Path::new("C:/Program Files/Autodesk/Inventor 2026"))
        );
        assert!(inventor.projects);
        let solidworks = runner("solidworks").unwrap();
        let path = PathBuf::from("C:/Program Files/SOLIDWORKS Corp/SOLIDWORKS/SLDWORKS.exe");
        assert_eq!(
            solidworks.install_dir(&path),
            Some(Path::new("C:/Program Files/SOLIDWORKS Corp/SOLIDWORKS"))
        );
        assert!(!solidworks.projects, "SOLIDWORKS has no project files");
        assert_eq!(inventor.script, INVENTOR_OPEN_SCRIPT);
        assert_eq!(solidworks.script, SOLIDWORKS_OPEN_SCRIPT);
    }

    /// What a script prints: the text after each `Say `, up to `;`, without
    /// its quotes.
    fn said(script: &str) -> Vec<&str> {
        script
            .lines()
            .flat_map(|l| l.split("Say ").skip(1))
            .map(|s| {
                s.split(';')
                    .next()
                    .unwrap()
                    .trim()
                    .trim_matches(['\'', '"'])
            })
            .collect()
    }

    #[test]
    fn the_solidworks_script_says_only_what_is_read() {
        let script = SOLIDWORKS_OPEN_SCRIPT;
        let says = said(script);
        assert_eq!(
            says,
            vec![
                // not in the running object table: none in this session, or
                // why a visible one of this session cannot be reached
                "none",
                "unreachable self-elevated",
                "unreachable elevated",
                "unreachable starting",
                // asked: not visible, not started in time, another version,
                // busy
                "none",
                "unreachable starting",
                "version $dir",
                "unreachable busy",
                "opening$where",
                // after the answer: the window to raise, a failure to open
                "window $hwnd",
                "failed load error $code (swFileLoadError_e)",
                "failed $why"
            ]
        );
        let (answers, after) = says.split_at(says.len() - 3);
        for said in answers {
            for place in ["", r" C:\x"] {
                let line = said.replace("$dir", r"C:\x").replace("$where", place);
                assert!(parse_answer(&line).is_some(), "{line}");
            }
        }
        let window = after[0].replace("$hwnd", "132456");
        assert_eq!(parse_answer(&window), None);
        assert_eq!(parse_window(&window), Some(132456));
        for failure in &after[1..] {
            let line = failure.replace("$code", "2").replace("$why", "Locked.");
            assert_eq!(parse_answer(&line), None, "{line}");
            assert_eq!(parse_window(&line), None, "{line}");
            assert!(
                parse_failure(&line).is_some_and(|w| !w.is_empty()),
                "{line}"
            );
        }
        // Constrained Language mode is told first, with a cmdlet that works there
        let constrained = script
            .find("if ($ExecutionContext.SessionState.LanguageMode -ne 'FullLanguage') { Write-Output 'unreachable constrained'; exit 0 }")
            .unwrap();
        assert!(constrained < script.find("[Console]::").unwrap());
        // SOLIDWORKS' own objects and process, never Inventor's
        assert!(script.contains("GetActiveObject('SldWorks.Application')"));
        assert!(script.contains("Get-Process -Name SLDWORKS "));
        assert!(!script.contains("Inventor"));
        assert!(!script.contains("New-Object -ComObject"));
        // only the user's visible session counts, a starting one is waited for
        assert!(script.contains("$_.SessionId -eq $own"));
        assert!(script.contains("MainWindowHandle -ne [IntPtr]::Zero"));
        assert!(script.contains("if (-not (Ask { Read-Sw $app 'Visible' } $deadline))"));
        assert!(script.contains("Ask { Read-Sw $app 'StartupProcessCompleted' } $deadline"));
        // the installation: another one only when the group pins no version
        assert!(script.contains("Ask { Invoke-Sw $app 'GetExecutablePath' } $deadline"));
        assert!(script.contains("if ($dir -match '\\.exe$') { $dir = Split-Path -Parent $dir }"));
        assert!(script.contains(
            "if (-not $AnyVersion -and -not (Same $dir $InstallDir)) { Say \"version $dir\""
        ));
        // no project: SOLIDWORKS has none, the app passes none
        assert!(!script.contains("$Project"));
        // the window is raised by the app, not by the background script: the
        // one of the visible process of this installation (the Frame method
        // cannot be called late-bound); an elevated one without a readable
        // path is left out, and with two the window is not guessed
        assert!(script.contains("$_.Path -and (Same (Split-Path -Parent $_.Path) $dir)"));
        assert!(
            script.contains("if ($main.Count -eq 1) { $hwnd = [int64]$main[0].MainWindowHandle }")
        );
        assert!(!script.contains(".Frame("));
        assert!(!script.contains("AppActivate"));
        // the answer comes before the file is opened or activated
        let opening = script.find("Say \"opening$where\"").unwrap();
        for call in [
            "Invoke-Sw $app 'GetOpenDocumentByName' @($Path)",
            "Invoke-Sw $app 'GetOpenDocSpec' @($Path)",
            "Invoke-Sw $app 'OpenDoc7' @($spec)",
            "Read-Sw $spec 'Error'",
            // Errors, the out parameter, by reference
            "Invoke-Sw $app 'ActivateDoc3' @($name, $true, 0, [int]0) 3",
        ] {
            assert!(script.find(call).unwrap() > opening, "{call}");
        }
        // a loaded document is activated, not opened again; by its file name
        assert!(script.contains("if ($null -eq $loaded) {"));
        assert!(script.contains("$name = [IO.Path]::GetFileName($Path)"));
        assert!(script.contains("if ($null -ne $loaded) { throw }"));
        // busy calls are asked again, on the innermost error, at most 20 times
        assert!(script.contains("-2147418111") && script.contains("-2147417846"));
        assert!(script.contains("while ($e.InnerException)"));
        assert!(script.contains("$i -ge 20"));
        assert!(script.contains(&format!("AddSeconds({ASK_DEADLINE_SECS})")));
        assert!(script.contains("($Until -and [DateTime]::UtcNow -ge $Until)"));
    }

    /// Every question to SOLIDWORKS goes late-bound through `Read-Sw` or
    /// `Invoke-Sw` inside `Ask`, and every one before the answer is inside
    /// the `try` that answers `unreachable busy`, with the deadline. Its
    /// objects are held only in `$app`, `$loaded`, `$spec` and `$doc`.
    #[test]
    fn every_question_to_solidworks_is_asked_again_and_answered() {
        let script = SOLIDWORKS_OPEN_SCRIPT;
        let rot = script.find("GetActiveObject").unwrap();
        for line in script[rot..].lines() {
            // a member read with a dot is empty when the registry names a
            // missing type library (an uninstalled version)
            for object in ["$app.", "$loaded.", "$spec.", "$doc."] {
                assert!(!line.contains(object), "a member read with a dot: {line}");
            }
            for object in ["-Sw $app", "-Sw $loaded", "-Sw $spec", "-Sw $doc"] {
                for (at, _) in line.match_indices(object) {
                    let asked = line[..at].rfind("Ask {").is_some_and(|ask| {
                        let inside = &line[ask..at];
                        inside.matches('{').count() > inside.matches('}').count()
                    });
                    assert!(asked, "a question outside Ask: {line}");
                }
            }
            let held = line.trim_start().split_once(" = ").map(|(v, _)| v);
            if let Some(var) = held.filter(|_| line.contains("Ask {")) {
                assert!(
                    ["$dir", "$ready", "$hwnd", "$loaded", "$spec", "$doc", "$code"].contains(&var),
                    "an object of SOLIDWORKS kept in {var}: {line}"
                );
            }
        }
        let opening = script.find("Say \"opening$where\"").unwrap();
        let start = script
            .find("try {\n    if (-not (Ask { Read-Sw $app 'Visible' }")
            .unwrap();
        let end = start
            + script[start..]
                .find("} catch { Say 'unreachable busy'")
                .unwrap();
        assert!(end < opening);
        for (at, _) in script[rot..opening].match_indices("-Sw $app") {
            let at = rot + at;
            assert!(at > start && at < end, "outside the try: {}", &script[at..]);
        }
        let asked: Vec<&str> = script[start..end]
            .lines()
            .filter(|l| l.contains("Ask {"))
            .collect();
        for line in &asked {
            assert!(line.contains("} $deadline"), "no deadline: {line}");
        }
        // Visible, StartupProcessCompleted, GetExecutablePath
        assert_eq!(asked.len(), 3);
    }

    #[test]
    fn notes_name_solidworks_and_its_folder() {
        let wanted = inst("solidworks", "2025");
        let note =
            |why: &str| running_note(&Running::Unreachable(why.into()), &wanted, None).unwrap();
        assert!(note("busy").starts_with("SolidWorks is running but did not answer"));
        assert_eq!(
            note("elevated"),
            "SolidWorks is running as administrator, so TeamCraft cannot reach it – start SolidWorks normally. Opened in a new instance."
        );
        assert!(note("starting").starts_with("SolidWorks is still starting"));
        assert!(note("constrained").starts_with("SolidWorks is running, but Windows PowerShell"));
        assert!(note("self-elevated").contains("TeamCraft runs as administrator"));
        for why in [
            "constrained",
            "self-elevated",
            "elevated",
            "starting",
            "busy",
        ] {
            assert!(!note(why).contains("Inventor"), "{why}");
        }
        assert_eq!(
            running_note(&Running::Failed(String::new()), &wanted, None).unwrap(),
            "TeamCraft could not ask the running SolidWorks – opened in a new instance."
        );
        // SOLIDWORKS' install folder carries no version: the folder is named
        let other = Running::OtherVersion(r"C:\Program Files\SOLIDWORKS Corp\SOLIDWORKS\".into());
        assert_eq!(
            running_note(&other, &wanted, None).unwrap(),
            r"SolidWorks in C:\Program Files\SOLIDWORKS Corp\SOLIDWORKS is running, not SolidWorks 2025 – opened in a new instance."
        );
        assert_eq!(
            reuse_after(
                Running::Opening(r"D:\SW2024\SOLIDWORKS Corp\SOLIDWORKS".into()),
                &wanted,
                None
            ),
            Reuse::Opened(r"SolidWorks in D:\SW2024\SOLIDWORKS Corp\SOLIDWORKS".into())
        );
        // a folder with a version keeps its own name
        assert_eq!(
            reuse_after(
                Running::Opening(r"C:\Program Files\SOLIDWORKS 2024".into()),
                &wanted,
                None
            ),
            Reuse::Opened("SOLIDWORKS 2024".into())
        );
        assert_eq!(
            reuse_after(Running::Opening(String::new()), &wanted, None),
            Reuse::Opened(String::new())
        );
    }

    #[test]
    fn only_a_group_with_a_version_pins_the_running_installation() {
        let wish = |file: &str, group: &str, version: &str| Wish {
            file_family: file.into(),
            group_family: group.into(),
            group_version: version.into(),
        };
        // the group's default program with a version: that installation only
        assert!(wish("inventor", "inventor", "2025").pins_version());
        // no default, a default without a version, another program's file or
        // a neutral file: any version the user already runs (#483)
        assert!(!wish("inventor", "", "").pins_version());
        assert!(!wish("inventor", "inventor", "").pins_version());
        assert!(!wish("inventor", "solidworks", "2024").pins_version());
        assert!(!wish("", "", "").pins_version());
    }

    #[test]
    fn a_running_instance_of_another_version_is_named() {
        let wanted = inst("inventor", "2026");
        // the chosen installation opened it: nothing more to say
        assert_eq!(
            reuse_after(Running::Opening(String::new()), &wanted, None),
            Reuse::Opened(String::new())
        );
        // another installation opened it (the group pins no version)
        assert_eq!(
            reuse_after(
                Running::Opening(r"C:\Program Files\Autodesk\Inventor 2025\".into()),
                &wanted,
                None
            ),
            Reuse::Opened("Inventor 2025".into())
        );
        // any other answer starts a new instance, with the note why
        assert_eq!(
            reuse_after(Running::Nothing, &wanted, None),
            Reuse::NewInstance(String::new())
        );
        assert_eq!(
            reuse_after(
                Running::OtherVersion(r"C:\Program Files\Autodesk\Inventor 2025".into()),
                &wanted,
                None
            ),
            Reuse::NewInstance(
                "Inventor 2025 is running, not Inventor 2026 – opened in a new instance.".into()
            )
        );
    }

    #[test]
    fn no_inventor_running_starts_one_with_the_working_folders_project() {
        let wanted = inst("inventor", "2026");
        let ipj = PathBuf::from(r"C:\TeamCraft\GRAKSLER\Graksler 4.3.ipj");
        // none runs and the working folder has a project file: start with it
        assert_eq!(
            reuse_after(Running::Nothing, &wanted, Some(&ipj)),
            Reuse::StartWithProject(ipj.clone())
        );
        // none runs and no project file: as before, nothing to choose
        assert_eq!(
            reuse_after(Running::Nothing, &wanted, None),
            Reuse::NewInstance(String::new())
        );
        // one runs with another project and files open (#607): not opened –
        // a second instance would start with that same, last active project
        assert_eq!(
            reuse_after(
                Running::OtherProject(r"C:\x\Default.ipj".into()),
                &wanted,
                Some(&ipj)
            ),
            Reuse::Refused(
                "Not opened: Inventor is running with the project Default, not Graksler 4.3, and could not be switched to it (Inventor changes its project only with every file closed); a second Inventor would start with the same project. Close the files in Inventor (or Inventor itself), then open the file again."
                    .into()
            )
        );
        assert!(refused_note("", &ipj).contains("running with no project, not Graksler 4.3"));
        // one ran with another project and nothing open: the script switched
        // it, and the note says so (#607)
        assert_eq!(
            reuse_after(
                Running::Switched {
                    dir: String::new(),
                    from: r"C:\x\Default.ipj".into()
                },
                &wanted,
                Some(&ipj)
            ),
            Reuse::Switched {
                other: String::new(),
                note: "Inventor had the project Default active and no file open – TeamCraft switched it to the project Graksler 4.3, the one of this working folder."
                    .into()
            }
        );
        // switched in another installation (the group pins no version)
        assert_eq!(
            reuse_after(
                Running::Switched {
                    dir: r"C:\Program Files\Autodesk\Inventor 2025\".into(),
                    from: String::new()
                },
                &wanted,
                Some(&ipj)
            ),
            Reuse::Switched {
                other: "Inventor 2025".into(),
                note: "Inventor had no project active and no file open – TeamCraft switched it to the project Graksler 4.3, the one of this working folder."
                    .into()
            }
        );
        // without a project file to compare nothing is refused
        assert_eq!(
            reuse_after(Running::OtherProject(String::new()), &wanted, None),
            Reuse::NewInstance(
                "Inventor is running with no project – opened in a new instance.".into()
            )
        );
        // a script that could not run says so; no project switch is tried
        assert!(matches!(
            reuse_after(Running::Failed("policy".into()), &wanted, Some(&ipj)),
            Reuse::NewInstance(_)
        ));
        assert_eq!(
            start_note(&ipj),
            "Inventor starts with the project Graksler 4.3 – the file opens as soon as Inventor is ready."
        );
    }

    #[test]
    fn inventor_starts_alone_never_through_the_project_editor() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("Inventor 2027").join("Bin");
        std::fs::create_dir_all(&bin).unwrap();
        let program = bin.join("Inventor.exe");
        touch(&program);
        let ipj = dir.path().join("work").join("Rover.ipj");
        // ipj.exe next to it shows the Project Editor window (#607): Inventor
        // starts alone, with no file, and the script activates the project
        touch(&bin.join("ipj.exe"));
        assert_eq!(start_command(&program, &ipj), (program.clone(), Vec::new()));
    }

    #[test]
    fn the_start_script_waits_activates_and_says_only_what_is_read() {
        let script = INVENTOR_START_SCRIPT;
        for line in said(script) {
            // `if (…) { Say "window $hwnd" }`: the closing brace and quote of
            // a one-line block stay on what `said` gives
            let line = line.trim_end_matches(['}', ' ', '"', '\'']);
            assert!(
                line == "activated"
                    || parse_opened(line)
                    || parse_window(&line.replace("$hwnd", "1")).is_some()
                    || parse_failure(line).is_some(),
                "a line nobody reads: {line}"
            );
        }
        assert!(parse_opened(" opened "));
        assert!(!parse_opened("opening"));
        // the app passes the wait; the script has the same default
        assert!(script.contains(&format!("[int]$WaitSeconds = {START_WAIT_SECS}")));
        // only a visible Inventor of the started installation counts
        assert!(script.contains("Ask { $found.Visible } $deadline"));
        assert!(
            script.contains("Same ([string](Ask { $found.InstallPath } $deadline)) $InstallDir")
        );
        // the project is switched only with no document in memory, through
        // the documented API, and before the file is opened
        let count = script.find("$app.Documents.Count").unwrap();
        let add = script.find("DesignProjects.AddExisting($Project)").unwrap();
        let activate = script.find("$wanted.Activate($true)").unwrap();
        let open = script.find("$app.Documents.Open($Path, $true)").unwrap();
        assert!(count < add && add < activate && activate < open);
        assert!(script.find("Say \"window $hwnd\"").unwrap() < open);
        // Constrained Language mode is said first, with a cmdlet that works there
        let constrained = script.find("'FullLanguage'").unwrap();
        assert!(constrained < script.find("[Console]::").unwrap());
        assert!(!script.contains("New-Object -ComObject 'Inventor.Application'"));
    }
}
