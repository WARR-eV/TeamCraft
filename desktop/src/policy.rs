//! Managed deployment policies (#378): settings an IT department fixes for
//! every computer (or user) with the operating system's usual tools. The app
//! only reads them – once at start – and never sends them anywhere.
//!
//! | Policy               | Value                                                        |
//! |----------------------|--------------------------------------------------------------|
//! | `ServerUrl`          | the TeamCraft server (`https://…`); other servers are refused |
//! | `AllowOtherServers`  | 1: other servers may be added although `ServerUrl` is set     |
//! | `CheckForUpdates`    | 1: on, cannot be turned off; 0: no checks at all              |
//! | `CrashReportPrompt`  | 0: reports stay on this computer, never offered for sharing; 1: always offered |
//! | `WorkspaceRoot`      | default working-folder root (an absolute path)               |
//! | `OrganizationName`   | shown as *Managed by …* (one line, at most 64 characters)     |
//! | `UsageStatistics`    | 0: never sent, kept or asked; 1: sent, cannot be turned off (#383) |
//! | `ReportUrl`          | where *Report a problem* sends reports: the organisation's tracker (`https://…`) |
//! | `ShowDonateTag`      | 0: the *Support us on Ko-fi* tag is never shown; 1: shown once per start, cannot be turned off (#403) |
//! | `CadAddins`          | 0: no link to the add-ins in CAD programs (Inventor) – no pipe or socket; 1: on (the default) |
//! | `CadAddinsRequired`  | 1: the app installs and updates the Inventor add-in it carries, and does not remove it |
//!
//! Where they come from:
//!
//! * **Windows:** registry values under `Software\Policies\TeamCraft` –
//!   `HKEY_LOCAL_MACHINE` wins over `HKEY_CURRENT_USER`, value by value
//!   (`REG_DWORD` for the switches, `REG_SZ` for the texts), read with the
//!   registry API, so that names and folders with umlauts or other non-ASCII
//!   characters arrive as written. A key that is not there means no
//!   policies; a key or value that cannot be read is logged
//!   ([`log_failure`]).
//! * **macOS:** a configuration profile for the preference domain
//!   [`MAC_DOMAIN`] – the computer's managed preferences win over the user's
//!   (`/Library/Managed Preferences/[<user>/]<domain>.plist`, read with
//!   `plutil -convert json`).
//! * **Linux (and others):** the JSON object in [`LINUX_FILE`].
//!
//! A value of the wrong type or out of range counts as not set; removing a
//! policy brings back the user's own choice (the settings file keeps it).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Serialize;
use serde_json::Value;
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS},
    System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_QUERY_VALUE,
    },
};

/// The Linux (and fallback) policy file.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
pub const LINUX_FILE: &str = "/etc/teamcraft/policies.json";
/// The macOS preference domain of the configuration profile.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const MAC_DOMAIN: &str = "io.github.rudalabs.teamcraft";
/// The registry key below `HKLM` and `HKCU`.
#[cfg_attr(not(windows), allow(dead_code))]
pub const REGISTRY_KEY: &str = r"Software\Policies\TeamCraft";
/// The file in the config directory that says why policies could not be read.
pub const FAILURE_LOG: &str = "policy-error.log";
/// Longest organisation name shown.
pub const MAX_ORGANIZATION: usize = 64;

/// The policies in force; every field `None` = not set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Policies {
    pub server_url: Option<String>,
    pub allow_other_servers: Option<bool>,
    pub check_for_updates: Option<bool>,
    pub crash_report_prompt: Option<bool>,
    pub workspace_root: Option<PathBuf>,
    pub organization_name: Option<String>,
    pub usage_statistics: Option<bool>,
    pub report_url: Option<String>,
    pub show_donate_tag: Option<bool>,
    pub cad_addins: Option<bool>,
    pub cad_addins_required: Option<bool>,
}

/// One raw value as a source stores it.
#[cfg_attr(windows, allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Raw {
    Number(i64),
    Bool(bool),
    Text(String),
}

/// A switch: `0`/`1` (or `false`/`true` in a JSON file or profile).
fn switch(raw: Option<&Raw>) -> Option<bool> {
    match raw? {
        Raw::Number(0) | Raw::Bool(false) => Some(false),
        Raw::Number(1) | Raw::Bool(true) => Some(true),
        _ => None,
    }
}

fn text(raw: Option<&Raw>) -> Option<&str> {
    match raw? {
        Raw::Text(t) => Some(t.as_str()),
        _ => None,
    }
}

/// `OrganizationName`: one line of at most [`MAX_ORGANIZATION`] characters,
/// no control characters, not blank.
fn organization(raw: Option<&Raw>) -> Option<String> {
    let name = text(raw)?.trim();
    let fits = !name.is_empty()
        && name.chars().count() <= MAX_ORGANIZATION
        && !name.chars().any(char::is_control);
    fits.then(|| name.to_string())
}

/// `ReportUrl`: an http(s) address the report form accepts (`report::form_url`).
fn report_url(raw: Option<&Raw>) -> Option<String> {
    let url = text(raw)?.trim();
    (url.len() <= 1024 && crate::report::form_url(url, "", "").is_ok()).then(|| url.to_string())
}

/// `WorkspaceRoot`: an absolute path (Windows: with a drive or a UNC share).
fn workspace_root(raw: Option<&Raw>) -> Option<PathBuf> {
    let path = text(raw)?.trim();
    let absolute = Path::new(path).is_absolute()
        || (path.len() > 2
            && path.as_bytes()[1] == b':'
            && path.as_bytes()[0].is_ascii_alphabetic())
        || path.starts_with(r"\\");
    (absolute && !path.contains('\0') && path.len() <= 1024).then(|| PathBuf::from(path))
}

impl Policies {
    /// The policies from a lookup of raw values by policy name; anything of
    /// the wrong type or out of range is left out.
    pub fn from_lookup(get: impl Fn(&str) -> Option<Raw>) -> Policies {
        Policies {
            server_url: text(get("ServerUrl").as_ref())
                .and_then(|u| crate::settings::normalize_server_url(u).ok()),
            allow_other_servers: switch(get("AllowOtherServers").as_ref()),
            check_for_updates: switch(get("CheckForUpdates").as_ref()),
            crash_report_prompt: switch(get("CrashReportPrompt").as_ref()),
            workspace_root: workspace_root(get("WorkspaceRoot").as_ref()),
            organization_name: organization(get("OrganizationName").as_ref()),
            usage_statistics: switch(get("UsageStatistics").as_ref()),
            report_url: report_url(get("ReportUrl").as_ref()),
            show_donate_tag: switch(get("ShowDonateTag").as_ref()),
            cad_addins: switch(get("CadAddins").as_ref()),
            cad_addins_required: switch(get("CadAddinsRequired").as_ref()),
        }
    }

    /// The policies of a JSON object (the Linux file, a macOS profile as
    /// JSON); anything else counts as no policies.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn from_json(text: &str) -> Policies {
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else {
            return Policies::default();
        };
        Policies::from_lookup(|name| json_raw(map.get(name)?))
    }

    /// Takes every policy `other` sets that this one does not.
    #[cfg_attr(not(any(windows, target_os = "macos", test)), allow(dead_code))]
    fn or(self, other: Policies) -> Policies {
        Policies {
            server_url: self.server_url.or(other.server_url),
            allow_other_servers: self.allow_other_servers.or(other.allow_other_servers),
            check_for_updates: self.check_for_updates.or(other.check_for_updates),
            crash_report_prompt: self.crash_report_prompt.or(other.crash_report_prompt),
            workspace_root: self.workspace_root.or(other.workspace_root),
            organization_name: self.organization_name.or(other.organization_name),
            usage_statistics: self.usage_statistics.or(other.usage_statistics),
            report_url: self.report_url.or(other.report_url),
            show_donate_tag: self.show_donate_tag.or(other.show_donate_tag),
            cad_addins: self.cad_addins.or(other.cad_addins),
            cad_addins_required: self.cad_addins_required.or(other.cad_addins_required),
        }
    }

    /// Whether any policy is set (the app is managed).
    pub fn any(&self) -> bool {
        self != &Policies::default()
    }

    /// The server is fixed: no other server may be added or switched to.
    pub fn server_locked(&self) -> bool {
        self.server_url.is_some() && self.allow_other_servers != Some(true)
    }

    /// Refuses a server other than the one the policy fixes.
    pub fn check_server(&self, base: &str) -> Result<(), String> {
        match &self.server_url {
            Some(fixed) if self.server_locked() && fixed != base => Err(format!(
                "Your organization set the TeamCraft server to {fixed} – other servers cannot be used."
            )),
            _ => Ok(()),
        }
    }

    /// The regular release check: the policy, else the user's choice (`None` = on).
    pub fn update_check(&self, user: Option<bool>) -> bool {
        self.check_for_updates.unwrap_or(user != Some(false))
    }

    /// Where problem reports go: the policy, else the user's tracker (`None` =
    /// the TeamCraft issue form on GitHub).
    pub fn report_target(&self, user: Option<String>) -> Option<String> {
        self.report_url.clone().or(user)
    }

    /// The question after a crash: the policy, else the user's choice.
    pub fn crash_prompt(&self, user: Option<bool>) -> bool {
        self.crash_report_prompt.unwrap_or(user != Some(false))
    }

    /// The daily usage report to the own server (#383, #473): the policy
    /// `UsageStatistics`, else the user's choice (`None` = sent). Off means
    /// nothing is counted, kept or sent.
    pub fn usage_report(&self, user: Option<bool>) -> bool {
        self.usage_statistics.unwrap_or(user != Some(false))
    }

    /// The *Support us on Ko-fi* tag at start (#403): the policy, else the
    /// user's choice (`None` = shown).
    pub fn donate_tag(&self, user: Option<bool>) -> bool {
        self.show_donate_tag.unwrap_or(user != Some(false))
    }

    /// The link to the add-ins in CAD programs (src/cadlink.rs): on unless
    /// the policy `CadAddins` is 0. There is no user setting for it yet.
    pub fn cad_link(&self) -> bool {
        self.cad_addins != Some(false)
    }

    /// The add-in must be on this computer (src/cadaddin.rs): the policy
    /// `CadAddinsRequired`, unless `CadAddins` turned the add-ins off.
    pub fn cad_addins_required(&self) -> bool {
        self.cad_addins_required == Some(true) && self.cad_link()
    }

    /// What the UI shows: the organisation and which settings are fixed.
    pub fn view(&self) -> PolicyView {
        let mut managed = Vec::new();
        if self.server_locked() {
            managed.push("server");
        }
        if self.check_for_updates.is_some() {
            managed.push("update_check");
        }
        if self.crash_report_prompt.is_some() {
            managed.push("crash_prompt");
        }
        if self.usage_statistics.is_some() {
            managed.push("usage_statistics");
        }
        if self.report_url.is_some() {
            managed.push("report_url");
        }
        if self.show_donate_tag.is_some() {
            managed.push("donate_tag");
        }
        if self.cad_addins.is_some() {
            managed.push("cad_addins");
        }
        if self.cad_addins_required.is_some() {
            managed.push("cad_addins_required");
        }
        PolicyView {
            managed: self.any(),
            organization: self.organization_name.clone(),
            server_url: self.server_url.clone(),
            fixed: managed,
            workspace_root: self.workspace_root.is_some(),
        }
    }
}

/// The policy state as the UI gets it (part of the session).
#[derive(Clone, Debug, Serialize)]
pub struct PolicyView {
    /// Any policy is set.
    pub managed: bool,
    /// *Managed by …*
    pub organization: Option<String>,
    /// The server the policy names (prefilled on the connect screen).
    pub server_url: Option<String>,
    /// Settings fixed by a policy: shown as *Set by your organization*, disabled.
    pub fixed: Vec<&'static str>,
    /// `WorkspaceRoot` is set: the organization chose where working folders
    /// go, so *Getting started* (#422) shows the folder as a line instead of
    /// a step.
    pub workspace_root: bool,
}

#[cfg_attr(windows, allow(dead_code))]
fn json_raw(value: &Value) -> Option<Raw> {
    match value {
        Value::Bool(b) => Some(Raw::Bool(*b)),
        Value::Number(n) => n.as_i64().map(Raw::Number),
        Value::String(s) => Some(Raw::Text(s.clone())),
        _ => None,
    }
}

/// The registry types of the values the app takes, as Windows numbers them.
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_DWORD: u32 = 4;
const REG_QWORD: u32 = 11;

/// A registry value as the API returns it: numbers, and texts as UTF-16 up to
/// the first NUL (`REG_EXPAND_SZ` as written, not expanded). Other types are
/// left out.
#[cfg_attr(not(windows), allow(dead_code))]
fn registry_raw(kind: u32, data: &[u8]) -> Option<Raw> {
    match kind {
        REG_DWORD => <[u8; 4]>::try_from(data)
            .ok()
            .map(|b| Raw::Number(i64::from(u32::from_le_bytes(b)))),
        REG_QWORD => <[u8; 8]>::try_from(data)
            .ok()
            .and_then(|b| i64::try_from(u64::from_le_bytes(b)).ok())
            .map(Raw::Number),
        REG_SZ | REG_EXPAND_SZ => {
            let units: Vec<u16> = data
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&unit| unit != 0)
                .collect();
            Some(Raw::Text(String::from_utf16_lossy(&units)))
        }
        _ => None,
    }
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
fn os_error(code: u32) -> std::io::Error {
    std::io::Error::from_raw_os_error(code as i32)
}

/// The value `name` of an open key; `None` when it is not there.
#[cfg(windows)]
fn registry_value(key: HKEY, name: &str) -> std::io::Result<Option<Raw>> {
    let name = wide(name);
    let mut data = vec![0u8; 512];
    loop {
        let mut kind = 0;
        let mut len = u32::try_from(data.len()).unwrap_or(u32::MAX);
        // SAFETY: `key` is open, `name` ends in a NUL and `data` holds `len`
        // bytes.
        let code = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut len,
            )
        };
        match code {
            ERROR_SUCCESS => return Ok(registry_raw(kind, &data[..len as usize])),
            ERROR_FILE_NOT_FOUND => return Ok(None),
            ERROR_MORE_DATA => data.resize(len as usize, 0),
            _ => return Err(os_error(code)),
        }
    }
}

/// The policies below one registry key, and what could not be read. A key
/// that is not there means no policies. The registry view is the process's
/// own.
#[cfg(windows)]
fn registry(hive: HKEY, path: &str) -> (Policies, Vec<String>) {
    let mut key: HKEY = std::ptr::null_mut();
    let wide_path = wide(path);
    // SAFETY: `wide_path` ends in a NUL and `key` takes one handle.
    let code = unsafe { RegOpenKeyExW(hive, wide_path.as_ptr(), 0, KEY_QUERY_VALUE, &mut key) };
    match code {
        ERROR_SUCCESS => {}
        ERROR_FILE_NOT_FOUND => return (Policies::default(), Vec::new()),
        _ => return (Policies::default(), vec![os_error(code).to_string()]),
    }
    let failures = std::cell::RefCell::new(Vec::new());
    let policies = Policies::from_lookup(|name| {
        registry_value(key, name).unwrap_or_else(|e| {
            failures.borrow_mut().push(format!("{name}: {e}"));
            None
        })
    });
    // SAFETY: opened above and not used any more.
    unsafe { RegCloseKey(key) };
    (policies, failures.into_inner())
}

/// What could not be read, for [`log_failure`].
static FAILURE: OnceLock<String> = OnceLock::new();

/// Writes what [`load`] could not read to [`FAILURE_LOG`] in `dir` (the
/// release build has no console); without a failure an older file goes.
pub fn log_failure(dir: &Path) {
    let path = dir.join(FAILURE_LOG);
    let Some(failure) = FAILURE.get() else {
        let _ = std::fs::remove_file(path);
        return;
    };
    let text = format!("Desktop policies could not be read:\n{failure}\n");
    if let Err(e) = std::fs::write(&path, text) {
        eprintln!("{} not written: {e}", path.display());
    }
}

/// Reads the policies of this computer and user (see the module docs).
pub fn read() -> Policies {
    #[cfg(windows)]
    {
        let mut failures = Vec::new();
        let mut read_hive = |label: &str, hive: HKEY| {
            let (policies, failed) = registry(hive, REGISTRY_KEY);
            for f in failed {
                failures.push(format!(r"{label}\{REGISTRY_KEY}: {f}"));
            }
            policies
        };
        let policies =
            read_hive("HKLM", HKEY_LOCAL_MACHINE).or(read_hive("HKCU", HKEY_CURRENT_USER));
        if !failures.is_empty() {
            let failure = failures.join("\n");
            eprintln!("desktop policies could not be read:\n{failure}");
            let _ = FAILURE.set(failure);
        }
        policies
    }
    #[cfg(target_os = "macos")]
    {
        let profile = |path: PathBuf| {
            if !path.is_file() {
                return Policies::default();
            }
            std::process::Command::new("/usr/bin/plutil")
                .args(["-convert", "json", "-o", "-"])
                .arg(&path)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| Policies::from_json(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or_default()
        };
        let managed = PathBuf::from("/Library/Managed Preferences");
        let user = std::env::var("USER").unwrap_or_default();
        let computer = profile(managed.join(format!("{MAC_DOMAIN}.plist")));
        let for_user = if user.is_empty() || user.contains('/') {
            Policies::default()
        } else {
            profile(managed.join(&user).join(format!("{MAC_DOMAIN}.plist")))
        };
        computer.or(for_user)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::fs::read_to_string(LINUX_FILE)
            .map(|text| Policies::from_json(&text))
            .unwrap_or_default()
    }
}

static CURRENT: OnceLock<Policies> = OnceLock::new();

/// Reads the policies once, at start.
pub fn load() -> &'static Policies {
    CURRENT.get_or_init(read)
}

/// The policies read at start (none before [`load`]).
pub fn current() -> &'static Policies {
    static NONE: OnceLock<Policies> = OnceLock::new();
    CURRENT
        .get()
        .unwrap_or_else(|| NONE.get_or_init(Policies::default))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_values_are_checked() {
        let p = Policies::from_json(
            r#"{"ServerUrl": "https://plm.example.org/", "AllowOtherServers": 0,
                "CheckForUpdates": 1, "CrashReportPrompt": false,
                "WorkspaceRoot": "D:\\CAD", "OrganizationName": "  Example Lab  ",
                "UsageStatistics": 0}"#,
        );
        assert_eq!(p.server_url.as_deref(), Some("https://plm.example.org"));
        assert_eq!(p.allow_other_servers, Some(false));
        assert_eq!(p.check_for_updates, Some(true));
        assert_eq!(p.crash_report_prompt, Some(false));
        // a drive path counts as absolute on every system (the policy file
        // may be written for Windows computers)
        assert_eq!(p.workspace_root, Some(PathBuf::from(r"D:\CAD")));
        assert!(p.view().workspace_root, "Getting started shows it as set");
        assert!(!Policies::default().view().workspace_root);
        assert_eq!(p.organization_name.as_deref(), Some("Example Lab"));
        assert_eq!(p.usage_statistics, Some(false));
        assert!(p.any() && p.server_locked());
    }

    #[test]
    fn wrong_types_and_ranges_count_as_not_set() {
        let p = Policies::from_json(
            r#"{"ServerUrl": "ftp://x", "AllowOtherServers": 2, "CheckForUpdates": "1",
                "CrashReportPrompt": -1, "WorkspaceRoot": "relative/dir",
                "OrganizationName": "two\nlines", "UsageStatistics": 1.5}"#,
        );
        assert_eq!(p, Policies::default());
        assert!(!p.any());
        let long = format!(
            r#"{{"OrganizationName": "{}"}}"#,
            "x".repeat(MAX_ORGANIZATION + 1)
        );
        assert_eq!(Policies::from_json(&long).organization_name, None);
        let fits = format!(
            r#"{{"OrganizationName": "{}"}}"#,
            "ü".repeat(MAX_ORGANIZATION)
        );
        assert!(
            Policies::from_json(&fits).organization_name.is_some(),
            "characters, not bytes"
        );
        // not an object, or not JSON: no policies
        assert_eq!(Policies::from_json("[1]"), Policies::default());
        assert_eq!(
            Policies::from_json("CheckForUpdates=1"),
            Policies::default()
        );
    }

    #[test]
    fn windows_paths_are_absolute_too() {
        let root = |p: &str| {
            Policies::from_json(&serde_json::json!({ "WorkspaceRoot": p }).to_string())
                .workspace_root
        };
        assert!(root(r"D:\CAD").is_some());
        assert!(root(r"\\fileserver\cad").is_some());
        assert!(root("CAD").is_none());
        assert!(root("").is_none());
    }

    /// A text as the registry stores it: UTF-16 with a closing NUL.
    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    /// The policies of one registry value.
    fn from_registry(value: &str, kind: u32, data: &[u8]) -> Policies {
        Policies::from_lookup(|name| (name == value).then(|| registry_raw(kind, data)).flatten())
    }

    #[test]
    fn registry_values_are_decoded() {
        for kind in [REG_SZ, REG_EXPAND_SZ] {
            assert_eq!(
                registry_raw(kind, &utf16("Prüflabor Ω")),
                Some(Raw::Text("Prüflabor Ω".into()))
            );
        }
        assert_eq!(registry_raw(REG_SZ, &[]), Some(Raw::Text(String::new())));
        assert_eq!(
            registry_raw(REG_DWORD, &1u32.to_le_bytes()),
            Some(Raw::Number(1))
        );
        assert_eq!(
            registry_raw(REG_QWORD, &0u64.to_le_bytes()),
            Some(Raw::Number(0))
        );
        assert_eq!(registry_raw(REG_DWORD, &[1]), None, "too short");
        // REG_BINARY and REG_MULTI_SZ are not taken
        for kind in [3, 7] {
            assert_eq!(registry_raw(kind, &utf16("x")), None, "{kind}");
        }
    }

    /// Writes a key of its own below `HKCU` and reads it as [`read`] does.
    #[cfg(windows)]
    #[test]
    fn the_registry_is_read() {
        let path = format!(r"Software\TeamCraftPolicyTest{}", std::process::id());
        let key = format!(r"HKCU\{path}");
        let reg = |args: &[&str]| {
            let status = std::process::Command::new("reg")
                .args(args)
                .status()
                .expect("reg");
            assert!(status.success(), "reg {args:?}");
        };
        for (name, kind, value) in [
            ("OrganizationName", "REG_SZ", "Prüflabor Ω e.V."),
            ("WorkspaceRoot", "REG_EXPAND_SZ", r"D:\Prüfstände"),
            ("CheckForUpdates", "REG_DWORD", "0"),
            ("ServerUrl", "REG_MULTI_SZ", "https://plm.example.org"),
        ] {
            reg(&["add", &key, "/v", name, "/t", kind, "/d", value, "/f"]);
        }
        let (p, failed) = registry(HKEY_CURRENT_USER, &path);
        reg(&["delete", &key, "/f"]);
        assert_eq!(failed, Vec::<String>::new());
        assert_eq!(p.organization_name.as_deref(), Some("Prüflabor Ω e.V."));
        assert_eq!(p.workspace_root, Some(PathBuf::from(r"D:\Prüfstände")));
        assert_eq!(p.check_for_updates, Some(false));
        assert_eq!(p.server_url, None, "REG_MULTI_SZ is the wrong type");
        let (gone, failed) = registry(HKEY_CURRENT_USER, &path);
        assert_eq!(gone, Policies::default(), "no key, no policies");
        assert!(failed.is_empty(), "{failed:?}");
    }

    /// The example file for Linux shows every policy with a value the app
    /// takes (its folder is absolute on Unix only).
    #[cfg(unix)]
    #[test]
    fn the_linux_example_sets_every_policy() {
        let p = Policies::from_json(include_str!(
            "../../deploy/desktop-policies/linux/policies.json"
        ));
        assert!(p.server_url.is_some() && p.workspace_root.is_some());
        assert!(p.organization_name.is_some() && p.report_url.is_some());
        for switch in [
            p.allow_other_servers,
            p.check_for_updates,
            p.crash_report_prompt,
            p.usage_statistics,
            p.show_donate_tag,
            p.cad_addins,
            p.cad_addins_required,
        ] {
            assert!(switch.is_some(), "{p:?}");
        }
    }

    #[test]
    fn the_computer_wins_value_by_value() {
        let machine = Policies::from_json(r#"{"CheckForUpdates": 0}"#);
        let user = Policies::from_json(r#"{"CheckForUpdates": 1, "OrganizationName": "Lab"}"#);
        let p = machine.or(user);
        assert_eq!(p.check_for_updates, Some(false));
        assert_eq!(p.organization_name.as_deref(), Some("Lab"));
    }

    #[test]
    fn a_policy_wins_over_the_user_and_its_absence_brings_the_choice_back() {
        let none = Policies::default();
        assert!(none.update_check(None) && !none.update_check(Some(false)));
        assert!(none.crash_prompt(None) && !none.crash_prompt(Some(false)));
        let on = Policies::from_json(r#"{"CheckForUpdates": 1, "CrashReportPrompt": 1}"#);
        assert!(on.update_check(Some(false)) && on.crash_prompt(Some(false)));
        let off = Policies::from_json(r#"{"CheckForUpdates": 0, "CrashReportPrompt": 0}"#);
        assert!(!off.update_check(Some(true)) && !off.crash_prompt(None));
        assert_eq!(off.view().fixed, vec!["update_check", "crash_prompt"]);
    }

    #[test]
    fn the_report_tracker_is_an_http_address_and_wins_over_the_user() {
        let p = Policies::from_json(r#"{"ReportUrl": " https://tracker.example.org/new "}"#);
        assert_eq!(
            p.report_url.as_deref(),
            Some("https://tracker.example.org/new")
        );
        assert_eq!(
            p.report_target(Some("https://mine.example.org".into()))
                .as_deref(),
            Some("https://tracker.example.org/new")
        );
        assert_eq!(p.view().fixed, vec!["report_url"]);
        for bad in [
            r#""javascript:alert(1)""#,
            r#""file:///etc/passwd""#,
            r#""tracker""#,
            "1",
        ] {
            let p = Policies::from_json(&format!(r#"{{"ReportUrl": {bad}}}"#));
            assert_eq!(p.report_url, None, "{bad}");
        }
        let none = Policies::default();
        assert_eq!(none.report_target(None), None, "GitHub");
        assert_eq!(
            none.report_target(Some("https://mine.example.org".into()))
                .as_deref(),
            Some("https://mine.example.org")
        );
    }

    #[test]
    fn the_usage_statistics_policy_wins_over_the_user() {
        // not set: each user chooses (#473), sent unless switched off
        let none = Policies::default();
        assert!(none.usage_report(None));
        assert!(none.usage_report(Some(true)));
        assert!(!none.usage_report(Some(false)));
        assert!(!none.view().fixed.contains(&"usage_statistics"));
        // 0: nothing sent or kept, users cannot turn it on
        let off = Policies::from_json(r#"{"UsageStatistics": 0}"#);
        assert!(!off.usage_report(None) && !off.usage_report(Some(true)));
        assert_eq!(off.view().fixed, vec!["usage_statistics"]);
        // 1: sent, users cannot turn it off
        let on = Policies::from_json(r#"{"UsageStatistics": 1}"#);
        assert!(on.usage_report(Some(false)) && on.usage_report(None));
        assert_eq!(on.view().fixed, vec!["usage_statistics"]);
    }

    #[test]
    fn the_donate_tag_policy_wins_over_the_user() {
        let none = Policies::default();
        assert!(none.donate_tag(None), "shown unless switched off");
        assert!(none.donate_tag(Some(true)));
        assert!(!none.donate_tag(Some(false)));
        assert!(!none.view().fixed.contains(&"donate_tag"));

        let off = Policies::from_json(r#"{"ShowDonateTag": 0}"#);
        assert_eq!(off.show_donate_tag, Some(false));
        assert!(!off.donate_tag(None) && !off.donate_tag(Some(true)));
        assert_eq!(off.view().fixed, vec!["donate_tag"]);
        assert!(off.any());

        let on = Policies::from_json(r#"{"ShowDonateTag": true}"#);
        assert!(on.donate_tag(Some(false)));
        assert_eq!(on.view().fixed, vec!["donate_tag"]);

        for bad in [r#""0""#, "2", "-1", "0.5", "null"] {
            let p = Policies::from_json(&format!(r#"{{"ShowDonateTag": {bad}}}"#));
            assert_eq!(p.show_donate_tag, None, "{bad}");
            assert!(!p.view().fixed.contains(&"donate_tag"), "{bad}");
        }

        // the registry: a REG_DWORD switch, not REG_SZ
        let dword = from_registry("ShowDonateTag", REG_DWORD, &0u32.to_le_bytes());
        let string = from_registry("ShowDonateTag", REG_SZ, &utf16("0"));
        assert_eq!(dword.show_donate_tag, Some(false));
        assert_eq!(string.show_donate_tag, None);

        // the computer wins over the user, value by value
        let machine = Policies::from_json(r#"{"ShowDonateTag": 0}"#);
        let user = Policies::from_json(r#"{"ShowDonateTag": 1}"#);
        assert_eq!(machine.or(user).show_donate_tag, Some(false));
        let user_only = Policies::default().or(Policies::from_json(r#"{"ShowDonateTag": 1}"#));
        assert_eq!(user_only.show_donate_tag, Some(true));
    }

    #[test]
    fn the_cad_addins_policy_turns_the_link_off() {
        // not set: on
        let none = Policies::default();
        assert!(none.cad_link());
        assert!(!none.view().fixed.contains(&"cad_addins"));

        let off = Policies::from_json(r#"{"CadAddins": 0}"#);
        assert_eq!(off.cad_addins, Some(false));
        assert!(!off.cad_link());
        assert!(off.any());
        assert_eq!(off.view().fixed, vec!["cad_addins"]);

        let on = Policies::from_json(r#"{"CadAddins": true}"#);
        assert!(on.cad_link());
        assert_eq!(on.view().fixed, vec!["cad_addins"]);

        for bad in [r#""0""#, "2", "-1", "0.5", "null"] {
            let p = Policies::from_json(&format!(r#"{{"CadAddins": {bad}}}"#));
            assert_eq!(p.cad_addins, None, "{bad}");
            assert!(p.cad_link(), "{bad}");
        }

        // the registry: a REG_DWORD switch, not REG_SZ
        let dword = from_registry("CadAddins", REG_DWORD, &0u32.to_le_bytes());
        let string = from_registry("CadAddins", REG_SZ, &utf16("0"));
        assert!(!dword.cad_link());
        assert!(string.cad_link());

        // the computer wins over the user
        let machine = Policies::from_json(r#"{"CadAddins": 0}"#);
        let user = Policies::from_json(r#"{"CadAddins": 1}"#);
        assert!(!machine.or(user).cad_link());
    }

    #[test]
    fn the_cad_addin_is_required_only_while_the_add_ins_are_on() {
        assert!(!Policies::default().cad_addins_required());
        let required = Policies::from_json(r#"{"CadAddinsRequired": 1}"#);
        assert!(required.cad_addins_required());
        assert_eq!(required.view().fixed, vec!["cad_addins_required"]);
        let off = Policies::from_json(r#"{"CadAddins": 0, "CadAddinsRequired": 1}"#);
        assert!(!off.cad_addins_required());
        let not = Policies::from_json(r#"{"CadAddinsRequired": 0}"#);
        assert!(!not.cad_addins_required());
    }

    #[test]
    fn a_fixed_server_refuses_others_unless_allowed() {
        let p = Policies::from_json(r#"{"ServerUrl": "https://plm.example.org"}"#);
        assert!(p.check_server("https://plm.example.org").is_ok());
        let err = p.check_server("https://other.example.org").unwrap_err();
        assert!(err.contains("Your organization"), "{err}");
        assert_eq!(p.view().fixed, vec!["server"]);
        let open = Policies::from_json(
            r#"{"ServerUrl": "https://plm.example.org", "AllowOtherServers": 1}"#,
        );
        assert!(!open.server_locked());
        assert!(open.check_server("https://other.example.org").is_ok());
        assert!(Policies::default()
            .check_server("https://any.example.org")
            .is_ok());
    }
}
