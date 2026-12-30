//! Commands the user interface calls through `window.__TAURI__.core.invoke`.
//! Every network access and every file system access of the app is here.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::Notify;

use crate::{
    acp, addfiles,
    api::{self, Api, ApiError, Transfer},
    bomimport, cadaddin, cadexport, cadlaunch, cadlink, folderimport, layout, localchanges,
    localserver, policy, profiles, scbridge, scprops,
    settings::{self, Settings, TokenStorage},
    signin, update, workspace, AppState,
};

type CmdResult<T> = Result<T, ApiError>;

/// A setting a policy fixes (#378) cannot be changed in the app.
const MANAGED: &str = "This setting is set by your organization.";

pub(crate) fn snapshot(state: &State<'_, AppState>) -> Settings {
    state.settings.lock().expect("settings lock").clone()
}

/// The API client for the configured server (and token, if signed in).
fn api_of(state: &State<'_, AppState>) -> CmdResult<Api> {
    let s = snapshot(state);
    let base = s
        .server_url
        .ok_or_else(|| ApiError::local("No TeamCraft server configured."))?;
    Ok(Api {
        client: state.client.clone(),
        base,
        token: s.token,
    })
}

pub(crate) fn signed_in_api(state: &State<'_, AppState>) -> CmdResult<Api> {
    let api = api_of(state)?;
    if api.token.is_none() {
        return Err(ApiError {
            status: 401,
            message: "Please sign in.".into(),
        });
    }
    Ok(api)
}

/// The default working folder (`Documents/TeamCraft`); connections after the
/// first get theirs next to it (src/profiles.rs).
/// The root of new working folders: the policy `WorkspaceRoot` (#378), else
/// `Documents/TeamCraft`.
pub(crate) fn default_workspace(app: &AppHandle) -> PathBuf {
    if let Some(root) = &policy::current().workspace_root {
        return root.clone();
    }
    app.path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("TeamCraft")
}

pub(crate) fn workspace_root(app: &AppHandle, state: &State<'_, AppState>) -> PathBuf {
    snapshot(state)
        .workspace_dir
        .unwrap_or_else(|| default_workspace(app))
}

/// Runs the work of a command that can block on the blocking thread pool.
///
/// Tauri runs a command without `async` on the main thread, in the order the
/// calls came: while it works, the window handles no other command, event or
/// repaint. Work that can wait – the OS keychain (it may wait for the user's
/// answer to a prompt), the working folder (it may be on a slow or unreachable
/// network drive), the system's programs (on macOS opening the browser waits
/// for `open`), the crash store, reading the settings (a connection change
/// holds them while it talks to the keychain) – runs here: neither on the main thread
/// nor on a worker of the async runtime, where it would hold up the tasks
/// queued there (a running Get, the live updates). `what` names the work in
/// the message of a panic, which only a debug build sees: a release build
/// aborts on a panic (`panic = "abort"`, the crash hook records it first).
/// Which commands stay on the main thread, and why:
/// `tests::MAIN_THREAD_COMMANDS`.
pub(crate) async fn blocking<T: Send + 'static>(
    app: AppHandle,
    what: &'static str,
    work: impl FnOnce(&AppHandle, &State<'_, AppState>) -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    tokio::task::spawn_blocking(move || {
        let state = app.state::<AppState>();
        work(&app, &state)
    })
    .await
    .map_err(|e| ApiError::local(format!("{what} failed: {e}")))?
}

/// Opens `url` in the default browser. The call waits until the system took
/// the address (`open` on macOS, up to 250 ms on Linux): call it through
/// [`blocking`], as [`open_in_browser`] does.
fn browse(app: &AppHandle, url: &str) -> CmdResult<()> {
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| ApiError::local(format!("The browser could not be opened: {e}")))
}

/// [`browse`] off the main thread.
async fn open_in_browser(app: AppHandle, url: String) -> CmdResult<()> {
    blocking(app, "Opening the browser", move |app, _| browse(app, &url)).await
}

/// Opens a file or folder with the system's program (Explorer, Finder, the
/// CAD program). The call waits for the system too, on Windows for the
/// program that takes the file: call it through [`blocking`], as
/// [`open_file`] does.
fn open_with_system(app: &AppHandle, path: &std::path::Path) -> CmdResult<()> {
    refuse_programs(path)?;
    app.opener()
        .open_path(path.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| ApiError::local(format!("Could not open {}: {e}", path.display())))
}

/// The files of the working folder come from other people: one the system
/// would run is opened neither by the system nor by a CAD program.
fn refuse_programs(path: &std::path::Path) -> CmdResult<()> {
    if crate::layout::starts_a_program(path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        return Err(ApiError::local(format!(
            "{name} can run commands on this computer, so TeamCraft does not open it. Use “Show in folder” and start it yourself if you trust where it comes from."
        )));
    }
    Ok(())
}

/// [`open_with_system`] off the main thread.
async fn open_file(app: AppHandle, path: PathBuf) -> CmdResult<()> {
    blocking(app, "Opening the file", move |app, _| {
        open_with_system(app, &path)
    })
    .await
}

fn update_settings(
    state: &State<'_, AppState>,
    change: impl FnOnce(&mut Settings),
) -> CmdResult<Settings> {
    let mut s = state.settings.lock().expect("settings lock");
    change_saved(&mut s, change, |next| next.save(&state.config_dir))
        .map_err(|e| ApiError::local(format!("Settings could not be saved: {e}")))?;
    Ok(s.clone())
}

/// Like [`update_settings`], but keeps the change in memory even when the
/// save fails: for state that is already in effect – the started local
/// server, the started agent, its picked model – which the app must at
/// least remember for this session.
fn remember_settings(
    state: &State<'_, AppState>,
    change: impl FnOnce(&mut Settings),
) -> CmdResult<Settings> {
    let mut s = state.settings.lock().expect("settings lock");
    change_kept(&mut s, change, |next| next.save(&state.config_dir))
        .map_err(|e| ApiError::local(format!("Settings could not be saved: {e}")))?;
    Ok(s.clone())
}

/// Applies `change` to the settings in memory and then saves them; a failed
/// save is returned but the change stays (see [`remember_settings`]).
fn change_kept<E>(
    s: &mut Settings,
    change: impl FnOnce(&mut Settings),
    save: impl FnOnce(&Settings) -> Result<(), E>,
) -> Result<(), E> {
    change(s);
    save(s)
}

/// Applies `change` to a copy of the settings and keeps it only when `save`
/// stored it: a failed save leaves the settings in memory as they were – as
/// the UI shows them after the error (it puts the control back).
fn change_saved<E>(
    s: &mut Settings,
    change: impl FnOnce(&mut Settings),
    save: impl FnOnce(&Settings) -> Result<(), E>,
) -> Result<(), E> {
    let mut next = s.clone();
    change(&mut next);
    save(&next)?;
    *s = next;
    Ok(())
}

#[derive(Serialize)]
pub struct Session {
    pub server_url: Option<String>,
    pub signed_in: bool,
    pub skin: String,
    pub workspace_dir: PathBuf,
    /// The working folder exists already: *Getting started* opens it only
    /// then – the wizard creates no folder (#422).
    pub workspace_exists: bool,
    pub version: &'static str,
    /// The label of a testing build (`build_label`); `null` in a release.
    pub build: Option<&'static str>,
    pub device: String,
    /// Zoom factor of the user interface.
    pub zoom: f64,
    /// Where the token is kept: `file` makes the UI warn (no OS keychain).
    pub token_storage: Option<TokenStorage>,
    /// The regular check for a newer release is switched on.
    pub update_check: bool,
    /// Check-out of an assembly also gets its parts.
    pub checkout_parts: bool,
    /// The working folder is watched in the background (src/folderwatch.rs).
    pub watch_folder: bool,
    /// Outdated copies are replaced when the app starts.
    pub get_at_start: bool,
    /// The 3D mouse settings (#380), `null` = the defaults.
    pub space_mouse: Option<serde_json::Value>,
    /// After a crash, ask at the next start whether to share the report.
    pub crash_prompt: bool,
    /// Show the *Support us on Ko-fi* tag once at this start (#403): the
    /// policy, else the user's choice.
    pub donate_tag: bool,
    /// The daily usage report to the own server (#473): the policy, else the
    /// user's choice.
    pub usage_report: bool,
    /// `DO_NOT_TRACK` or `TEAMCRAFT_NO_TELEMETRY` keeps the report off.
    pub usage_opted_out: bool,
    /// *Settings → Report problems to* (#381); `None` = GitHub.
    pub report_url: Option<String>,
    /// A *with local server* installation: the connect screen offers *Try
    /// TeamCraft on this computer* (src/localserver.rs).
    pub local_server_available: bool,
    /// The configured server is the local test server: the UI starts it
    /// (`local_server_start`) before it signs in or opens the main window.
    pub local_server_in_use: bool,
    /// Managed deployment policies (#378): the organisation and the settings
    /// fixed by a policy.
    pub policy: policy::PolicyView,
    /// The first-start wizard: `done`, `dismissed` or none (#422).
    pub onboarding: Option<String>,
}

#[tauri::command]
pub async fn session(app: AppHandle) -> CmdResult<Session> {
    // whether the working folder exists: it may be on a network drive
    blocking(app, "Reading the session", |app, state| {
        let s = snapshot(state);
        let workspace_dir = workspace_root(app, state);
        Ok(Session {
            workspace_exists: workspace_dir.is_dir(),
            workspace_dir,
            token_storage: s.token.as_ref().and(s.token_storage),
            update_check: policy::current().update_check(s.update_check),
            checkout_parts: s.checkout_parts != Some(false),
            watch_folder: s.watch_folder != Some(false),
            get_at_start: s.get_at_start != Some(false),
            space_mouse: s.space_mouse.clone(),
            report_url: policy::current().report_target(s.report_url.clone()),
            crash_prompt: policy::current().crash_prompt(s.crash_prompt),
            donate_tag: policy::current().donate_tag(s.donate_tag),
            usage_report: usage_on(policy::current(), s.usage_report),
            usage_opted_out: crate::usage::environment_opted_out(),
            server_url: s.server_url.clone(),
            signed_in: s.token.is_some(),
            skin: s.skin.clone().unwrap_or_else(|| "teamcraft".into()),
            version: env!("CARGO_PKG_VERSION"),
            build: crate::build_label::build_label(),
            device: crate::device_name(),
            zoom: s.zoom.unwrap_or(1.0),
            local_server_available: localserver::sidecar().is_some(),
            local_server_in_use: local_server_in_use(&s),
            policy: policy::current().view(),
            onboarding: profiles::onboarding(&s),
        })
    })
    .await
}

/// Whether the configured server is the app's local test server.
fn local_server_in_use(s: &Settings) -> bool {
    s.local_server_port.is_some()
        && s.server_url.as_deref().and_then(localserver::port_of) == s.local_server_port
}

/// *Try TeamCraft on this computer*: starts the bundled server
/// (`teamcraft local`, src/localserver.rs) and returns its address. The
/// port of the last start is kept, so that the address – and with it the
/// sign-in token – stays the same; if another program took it meanwhile, a
/// new one is chosen and the stored address follows (same server, the token
/// stays valid). A server already answering there (started by another
/// window or `teamcraft local` on the command line) is used as it is.
#[tauri::command]
pub async fn local_server_start(app: AppHandle, state: State<'_, AppState>) -> CmdResult<String> {
    if policy::current().server_locked() {
        return Err(ApiError::local(
            "Your organization set the TeamCraft server – the local test server cannot be used.",
        ));
    }
    {
        let mut running = state.local_server.lock().expect("local server lock");
        if let Some(r) = running.as_mut() {
            if matches!(r.child.try_wait(), Ok(None)) {
                return Ok(localserver::url(r.port));
            }
        }
    }
    let sidecar = localserver::sidecar().ok_or_else(|| {
        ApiError::local(
            "This installation has no local server (download TeamCraft with local server).",
        )
    })?;
    let s = snapshot(&state);
    let probe = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|e| ApiError::local(e.to_string()))?;
    let stored = s.local_server_port;
    let port = match stored {
        Some(port) if localserver::ready(&probe, port).await => {
            return Ok(localserver::url(port));
        }
        Some(port) if localserver::port_free(port) => port,
        _ => localserver::free_port().map_err(|e| ApiError::local(e.to_string()))?,
    };
    let pg_bin = app
        .path()
        .resource_dir()
        .ok()
        .and_then(|dir| localserver::bundled_pg_bin(&dir));
    let log = state.config_dir.join("local-server.log");
    std::fs::create_dir_all(&state.config_dir).map_err(|e| ApiError::local(e.to_string()))?;
    let running = localserver::start(&probe, &sidecar, pg_bin.as_deref(), port, &log)
        .await
        .map_err(ApiError::local)?;
    *state.local_server.lock().expect("local server lock") = Some(running);
    let was_in_use = local_server_in_use(&s);
    remember_settings(&state, |s| {
        s.local_server_port = Some(port);
        if was_in_use {
            s.server_url = Some(localserver::url(port));
        }
    })?;
    Ok(localserver::url(port))
}

/// Would this address (as typed) reach another computer over plain
/// `http://`? The connect dialog warns while the user types.
#[tauri::command]
pub fn server_url_insecure(url: String) -> bool {
    settings::normalize_server_url(&url).is_ok_and(|base| settings::insecure_http(&base))
}

/// Checks that the address is a TeamCraft server and makes it the active
/// connection: a saved connection to it comes back with its sign-in, a new
/// server gets a connection – and a working folder – of its own; the sign-in
/// of the server left behind is kept for switching back (#323).
#[tauri::command]
pub async fn set_server(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
) -> CmdResult<String> {
    let base = settings::normalize_server_url(&url).map_err(ApiError::local)?;
    policy::current()
        .check_server(&base)
        .map_err(ApiError::local)?;
    let api = Api {
        client: state.client.clone(),
        base: base.clone(),
        token: None,
    };
    let index = api
        .json(Method::GET, "", None)
        .await
        .map_err(|e| ApiError {
            status: e.status,
            message: format!("{base} does not answer like a TeamCraft server: {e}"),
        })?;
    if index["name"] != "TeamCraft REST API" {
        return Err(ApiError::local(format!(
            "{base} is not a TeamCraft server."
        )));
    }
    if snapshot(&state).server_url.as_deref() != Some(base.as_str()) {
        // the agent works with the token of the server left behind
        stop_agent(&state);
    }
    let root = default_workspace(&app);
    change_connection(&state, |s, dir, parking| {
        profiles::connect(s, dir, &settings::OsKeychain, parking, &base, &root)
    })?;
    Ok(base)
}

/// Changes the saved connections under the settings lock and saves them.
fn change_connection(
    state: &State<'_, AppState>,
    change: impl FnOnce(&mut Settings, &std::path::Path, &profiles::OsParking<'_>) -> anyhow::Result<()>,
) -> CmdResult<()> {
    let dir = state.config_dir.clone();
    let parking = profiles::OsParking { dir: &dir };
    let mut s = state.settings.lock().expect("settings lock");
    change(&mut s, &dir, &parking).map_err(|e| ApiError::local(e.to_string()))?;
    s.save(&dir)
        .map_err(|e| ApiError::local(format!("Settings could not be saved: {e}")))
}

/// The saved connections (#322, #323), the active one first.
#[tauri::command]
pub async fn connections(app: AppHandle) -> CmdResult<Vec<profiles::ProfileView>> {
    blocking(app, "Reading the connections", |_, state| {
        let mut s = state.settings.lock().expect("settings lock");
        if profiles::ensure_active(&mut s).is_some() {
            let _ = s.save(&state.config_dir);
        }
        Ok(profiles::list(&s))
    })
    .await
}

/// Switches to a saved connection; the UI reloads afterwards.
#[tauri::command]
pub async fn switch_connection(app: AppHandle, id: String) -> CmdResult<()> {
    blocking(app, "Switching the connection", move |_, state| {
        let target = snapshot(state)
            .profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.server_url.clone());
        if let Some(server) = target {
            policy::current()
                .check_server(&server)
                .map_err(ApiError::local)?;
        }
        stop_agent(state);
        change_connection(state, |s, dir, parking| {
            profiles::switch(s, dir, &settings::OsKeychain, parking, &id)
        })
    })
    .await
}

/// Another account on the active server: the current sign-in is kept for
/// switching back, the new connection starts signed out with a working folder
/// of its own.
#[tauri::command]
pub async fn add_account(app: AppHandle) -> CmdResult<()> {
    blocking(app, "Adding an account", |app, state| {
        let server = snapshot(state)
            .server_url
            .ok_or_else(|| ApiError::local("No TeamCraft server configured."))?;
        stop_agent(state);
        let root = default_workspace(app);
        change_connection(state, |s, dir, parking| {
            profiles::add(s, dir, &settings::OsKeychain, parking, &server, &root).map(|_| ())
        })
    })
    .await
}

/// Forgets a saved connection that is not active (and its sign-in); its
/// working folder stays on disk.
#[tauri::command]
pub async fn remove_connection(app: AppHandle, id: String) -> CmdResult<()> {
    blocking(app, "Removing the connection", move |_, state| {
        change_connection(state, |s, _, parking| profiles::remove(s, parking, &id))
    })
    .await
}

/// Notes the signed-in account on the active connection; the settings are
/// written only when it changed (this also runs on every `GET /me`).
fn remember_user(state: &State<'_, AppState>, user: &Value) {
    let (Some(username), display) = (user["username"].as_str(), user["display_name"].as_str())
    else {
        return;
    };
    let mut s = state.settings.lock().expect("settings lock");
    if profiles::record_user(&mut s, username, display.unwrap_or(username)) {
        let _ = s.save(&state.config_dir);
    }
}

/// Whether this app fits the server version (`compat::notice`): a message for
/// the user, or `null`. Needs no sign-in; a server that does not answer is not
/// reported here (other calls show that).
#[tauri::command]
pub async fn server_notice(state: State<'_, AppState>) -> CmdResult<Option<String>> {
    let api = api_of(&state)?;
    let Ok(index) = api.json(Method::GET, "", None).await else {
        return Ok(None);
    };
    Ok(index["version"]
        .as_str()
        .and_then(|server| crate::compat::notice(env!("CARGO_PKG_VERSION"), server)))
}

/// What the connected server needs of the desktop app (#468), for the update
/// window: the server's version, the desktop `major.minor` it needs, whether
/// the release the window offers fits it, and the line to show.
#[derive(Serialize)]
pub struct ServerCompat {
    pub server: String,
    pub needs: String,
    pub offered_fits: bool,
    /// The line for the update window (`compat::update_note`), or `null`.
    pub note: Option<String>,
}

/// [`ServerCompat`] for the release `offered`; `null` when the
/// server does not answer or hides its version. Needs no sign-in.
#[tauri::command]
pub async fn server_compat(
    state: State<'_, AppState>,
    offered: String,
) -> CmdResult<Option<ServerCompat>> {
    let api = api_of(&state)?;
    let Ok(index) = api.json(Method::GET, "", None).await else {
        return Ok(None);
    };
    let Some(server) = index["version"].as_str().filter(|v| v.len() <= 32) else {
        return Ok(None);
    };
    let Some(needs) = crate::compat::needs(server) else {
        return Ok(None);
    };
    Ok(Some(ServerCompat {
        server: server.to_string(),
        needs,
        offered_fits: crate::compat::fits(&offered, server),
        note: crate::compat::update_note(env!("CARGO_PKG_VERSION"), &offered, server),
    }))
}

/// What the connected server says it runs.
#[derive(Serialize)]
pub struct ServerVersion {
    pub version: String,
    /// The label of a testing build; a release and an older server send none.
    pub build: Option<String>,
}

/// The version the server says it runs (`GET /api/v1`), for problem reports
/// (#381); `null` when it does not answer. Needs no sign-in. The UI asks at
/// every connection (connect.js), so the crash reports of this session name
/// it too (`crash::set_server_version`).
#[tauri::command]
pub async fn server_version(state: State<'_, AppState>) -> CmdResult<Option<ServerVersion>> {
    let api = api_of(&state)?;
    let server = match api.json(Method::GET, "", None).await {
        Ok(index) => index["version"]
            .as_str()
            .filter(|v| {
                v.len() <= 32
                    && v.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
            })
            .map(|version| ServerVersion {
                version: version.to_string(),
                build: index["build"].as_str().and_then(crate::build_label::clean),
            }),
        Err(_) => None,
    };
    crate::crash::set_server_version(
        server.as_ref().map(|s| s.version.as_str()),
        server.as_ref().and_then(|s| s.build.as_deref()),
    );
    Ok(server)
}

fn store_token(state: &State<'_, AppState>, token: String) -> CmdResult<()> {
    let mut s = state.settings.lock().expect("settings lock");
    s.save_token(&state.config_dir, Some(token))
        .map_err(|e| ApiError::local(format!("The sign-in could not be stored: {e}")))
}

/// Sign-in through the browser (single sign-on).
#[tauri::command]
pub async fn sign_in_browser(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Value> {
    let api = api_of(&state)?;
    // A fresh cancel signal per attempt: `notify_one` keeps a permit, so a
    // cancel between two steps (or before the wait started) is not lost, and
    // an old cancel never affects the next attempt.
    let cancel = Arc::new(Notify::new());
    *state.sign_in_cancel.lock().expect("sign-in lock") = Some(cancel.clone());
    let flow = async {
        let attempt = signin::prepare(&api.base, &crate::device_name()).await?;
        open_in_browser(app.clone(), attempt.url.clone()).await?;
        let code = match signin::wait_for_callback(&attempt, &cancel).await? {
            signin::Callback::Code(code) => code,
            signin::Callback::Denied => {
                return Err(ApiError::local("The sign-in was cancelled in the browser."))
            }
        };
        let result = signin::exchange(&api, &code, &attempt.verifier).await?;
        let token = result["token"]
            .as_str()
            .ok_or_else(|| ApiError::local("The server sent no token."))?
            .to_string();
        Ok::<_, ApiError>((token, result["user"].clone()))
    };
    // cancelling drops the flow at whatever step it is in
    let outcome = tokio::select! {
        _ = cancel.notified() => Err(ApiError::local("Sign-in cancelled.")),
        result = flow => result,
    };
    state.sign_in_cancel.lock().expect("sign-in lock").take();
    let (token, user) = outcome?;
    store_token(&state, token)?;
    remember_user(&state, &user);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_focus();
    }
    Ok(user)
}

/// Stops a browser sign-in immediately, whatever step it is in.
#[tauri::command]
pub fn cancel_sign_in(state: State<'_, AppState>) {
    if let Some(cancel) = state.sign_in_cancel.lock().expect("sign-in lock").take() {
        cancel.notify_one();
        // the waiting callback listener holds a second waiter
        cancel.notify_waiters();
    }
}

/// Sign-in with a personal access token from the account page.
#[tauri::command]
pub async fn sign_in_token(state: State<'_, AppState>, token: String) -> CmdResult<Value> {
    let token = token.trim().to_string();
    if !token.starts_with("tc_pat_") {
        return Err(ApiError::local(
            "Personal access tokens start with tc_pat_ – create one on your account page.",
        ));
    }
    let mut api = api_of(&state)?;
    api.token = Some(token.clone());
    let me = api.json(Method::GET, "/me", None).await?;
    store_token(&state, token)?;
    remember_user(&state, &me);
    Ok(me)
}

#[tauri::command]
pub async fn sign_out(app: AppHandle) -> CmdResult<()> {
    blocking(app, "Signing out", |_, state| {
        // the agent works with the token that is about to go
        stop_agent(state);
        let mut s = state.settings.lock().expect("settings lock");
        s.save_token(&state.config_dir, None)
            .map_err(|e| ApiError::local(e.to_string()))
    })
    .await
}

#[tauri::command]
pub fn set_skin(state: State<'_, AppState>, skin: String) -> CmdResult<()> {
    let skin: String = skin
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(32)
        .collect();
    update_settings(&state, |s| s.skin = Some(skin))?;
    Ok(())
}

#[tauri::command]
pub async fn set_workspace_dir(app: AppHandle, dir: PathBuf) -> CmdResult<()> {
    if !dir.is_absolute() {
        return Err(ApiError::local("Choose an absolute folder."));
    }
    // the folder may be on a network drive
    blocking(app, "Setting the working folder", move |_, state| {
        std::fs::create_dir_all(&dir)?;
        update_settings(state, |s| s.workspace_dir = Some(dir))?;
        Ok(())
    })
    .await
}

/// The methods of the server's REST API the page may use through [`api`].
fn api_method(name: &str) -> CmdResult<Method> {
    match name.to_ascii_uppercase().as_str() {
        "GET" => Ok(Method::GET),
        "POST" => Ok(Method::POST),
        "PUT" => Ok(Method::PUT),
        "PATCH" => Ok(Method::PATCH),
        "DELETE" => Ok(Method::DELETE),
        other => Err(ApiError::local(format!("Unsupported method {other}."))),
    }
}

/// Generic JSON call: `api("GET", "/items?q=x", null)`.
#[tauri::command]
pub async fn api(
    state: State<'_, AppState>,
    method: String,
    path: String,
    body: Option<Value>,
) -> CmdResult<Value> {
    let method = api_method(&method)?;
    // The app asks for its account at every start (shell.js): a sign-in kept
    // from an older version gets its account noted on the connection (#356).
    let is_me = method == Method::GET && path == "/me";
    let value = signed_in_api(&state)?
        .json(method, &path, body.as_ref())
        .await?;
    if is_me {
        remember_user(&state, &value);
    }
    Ok(value)
}

/// A question in the assistant sidebar (`POST /assistant`, in the user's
/// conversation). Unlike [`api`] it can be cancelled with
/// [`assistant_cancel`]: the request is dropped, so the server stops the run
/// and stores nothing.
#[tauri::command]
pub async fn assistant_send(state: State<'_, AppState>, body: Value) -> CmdResult<Value> {
    let api = signed_in_api(&state)?;
    let cancel = Arc::new(Notify::new());
    *state.assistant_cancel.lock().expect("assistant lock") = Some(cancel.clone());
    let result = tokio::select! {
        answer = api.json(Method::POST, "/assistant", Some(&body)) => answer,
        _ = cancel.notified() => Err(crate::abortable::cancelled("Cancelled.")),
    };
    state
        .assistant_cancel
        .lock()
        .expect("assistant lock")
        .take();
    if result.is_ok() {
        // usage statistics (#383): one per answered question, never its text
        usage(&state, |u| u.count("assistant"));
    }
    result
}

/// Stops the running assistant question, if any.
#[tauri::command]
pub fn assistant_cancel(state: State<'_, AppState>) {
    if let Some(cancel) = state
        .assistant_cancel
        .lock()
        .expect("assistant lock")
        .take()
    {
        cancel.notify_one();
    }
}

/// Content of a file (`kind` = `file` for the current version or `version`)
/// as raw bytes – for the 3D viewer. `view`: the design view of an Inventor
/// assembly the preview mesh shows instead of the active one (`mesh` and
/// `version-mesh` only).
#[tauri::command]
pub async fn file_bytes(
    state: State<'_, AppState>,
    kind: String,
    id: String,
    view: Option<String>,
    model_state: Option<String>,
    request: Option<u64>,
    have: Option<Vec<String>>,
) -> CmdResult<tauri::ipc::Response> {
    let id: String = id
        .chars()
        .filter(|c| c.is_ascii_hexdigit() || *c == '-')
        .collect();
    let path = match kind.as_str() {
        "file" => format!("/files/{id}/content"),
        "version" => format!("/file-versions/{id}/content"),
        // 3D preview meshes, converted by the server
        "mesh" => format!("/files/{id}/mesh"),
        "version-mesh" => format!("/file-versions/{id}/mesh"),
        // the 2D preview of a DXF, Gerber or drill file (JSON)
        "drawing" => format!("/files/{id}/drawing"),
        "version-drawing" => format!("/file-versions/{id}/drawing"),
        // the stacked Gerber and drill files of a revision (the id is its own)
        "board" => format!("/revisions/{id}/board"),
        // preview image stored in Inventor / Solid Edge / SolidWorks files
        "thumbnail" => format!("/files/{id}/thumbnail"),
        // logos an administrator replaced (the id is not used)
        "branding-wide" => "/branding/wide".to_string(),
        "branding-square" => "/branding/square".to_string(),
        // screenshots and PDFs attached to a change request
        "request-attachment" => format!("/change-request-attachments/{id}/content"),
        _ => return Err(ApiError::local("Unknown file kind.")),
    };
    let path = mesh_path_in_view(path, &kind, view.as_deref(), model_state.as_deref());
    let api = signed_in_api(&state)?;
    // the 3D viewer numbers its request and can give it up
    let bytes = match request {
        Some(id) => {
            let have = have.unwrap_or_default();
            let work = api.bytes_timed(&path, &have);
            let (bytes, timing) = state.previews.run(id, work).await?;
            *state
                .preview_timing
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = timing;
            bytes
        }
        None => api.bytes(&path).await?,
    };
    Ok(tauri::ipc::Response::new(bytes))
}

/// The times of the last download of the 3D viewer, for measuring
/// (`ui/js/preview-timing.js`).
#[tauri::command]
pub fn preview_timing(state: State<'_, AppState>) -> crate::api::Timing {
    *state
        .preview_timing
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// The viewer that asked `file_bytes` for `request` is gone.
#[tauri::command]
pub fn preview_cancel(state: State<'_, AppState>, request: u64) {
    state.previews.give_up(request);
}

/// The mesh path of `file_bytes` with the design view `view` and the model
/// state `model_state` as query parameters (meshes only; an empty name is the
/// one saved as active). Dots are encoded too: a name like `A..B` must not
/// look like `..` to `api::check_path`.
fn mesh_path_in_view(
    path: String,
    kind: &str,
    view: Option<&str>,
    model_state: Option<&str>,
) -> String {
    if !matches!(kind, "mesh" | "version-mesh") {
        return path;
    }
    // assemblies with every part once (an older server ignores this and sends
    // the written-out mesh)
    let mut path = format!("{path}?instances=1");
    for (key, value) in [("view", view), ("model_state", model_state)] {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            let value = crate::workspace::enc(value).replace('.', "%2E");
            path.push_str(&format!("&{key}={value}"));
        }
    }
    path
}

/// Asks for a target file with the native save dialog (from Rust, so the web
/// view never chooses paths itself). `None` = cancelled.
pub(crate) async fn ask_save_path(
    app: &AppHandle,
    suggested: &str,
    filter: (&str, &[&str]),
) -> CmdResult<Option<PathBuf>> {
    use tauri_plugin_dialog::DialogExt;
    let app = app.clone();
    let name = workspace::safe_name(suggested);
    let (label, extensions) = (
        filter.0.to_string(),
        filter.1.iter().map(|e| e.to_string()).collect::<Vec<_>>(),
    );
    tokio::task::spawn_blocking(move || {
        let exts: Vec<&str> = extensions.iter().map(String::as_str).collect();
        app.dialog()
            .file()
            .set_file_name(&name)
            .add_filter(&label, &exts)
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| ApiError::local(format!("The save dialog failed: {e}")))
}

/// "Pack and Go": downloads the ZIP of a revision and its structure to a
/// place the user chooses. Returns the path, or `null` when cancelled.
#[tauri::command]
pub async fn save_package(
    app: AppHandle,
    state: State<'_, AppState>,
    item: String,
    code: String,
    rule: Option<String>,
) -> CmdResult<Option<PathBuf>> {
    let api = signed_in_api(&state)?;
    let rule = rule.filter(|r| matches!(r.as_str(), "latest" | "released" | "as_released"));
    let suggested = format!(
        "{}_{}{}.zip",
        item,
        code,
        rule.as_deref().map(|r| format!("_{r}")).unwrap_or_default()
    );
    let Some(target) = ask_save_path(&app, &suggested, ("ZIP archive", &["zip"])).await? else {
        return Ok(None);
    };
    let mut path = format!(
        "/items/{}/revisions/{}/package",
        workspace::enc(&item),
        workspace::enc(&code)
    );
    if let Some(r) = rule {
        path.push_str(&format!("?rule={r}"));
    }
    // a fresh cancel switch for this download (`cancel_package` flips it);
    // `package-progress` events follow it: {received, total?}
    let cancel = Arc::new(AtomicBool::new(false));
    *state.package_cancel.lock().expect("package lock") = cancel.clone();
    let events = app.clone();
    let on_bytes = move |received: u64, total: Option<u64>| {
        let _ = events.emit(
            "package-progress",
            json!({ "received": received, "total": total }),
        );
    };
    api.download_to(&path, &target, &cancel, &on_bytes).await?;
    Ok(Some(target))
}

/// Stops the running Pack and Go download (also while the server is still
/// packing); the partial ZIP is removed and nothing is written.
#[tauri::command]
pub fn cancel_package(state: State<'_, AppState>) {
    state
        .package_cancel
        .lock()
        .expect("package lock")
        .store(true, Ordering::Relaxed);
}

/// Saves bytes from the web view (the STL export of the 3D viewer) to a file
/// the user chooses. The raw request body is the content; the header
/// `x-file-name` the suggested name. Returns the path, or `null`.
#[tauri::command]
pub async fn save_stl(
    app: AppHandle,
    request: tauri::ipc::Request<'_>,
) -> CmdResult<Option<PathBuf>> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(ApiError::local("Expected the STL data as raw bytes."));
    };
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        // sent percent-encoded (encodeURIComponent)
        .map(|v| {
            url::form_urlencoded::parse(format!("n={v}").as_bytes())
                .map(|(_, v)| v.into_owned())
                .next()
                .unwrap_or_default()
        })
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "model.stl".into());
    let bytes = bytes.clone();
    let Some(target) = ask_save_path(&app, &name, ("STL mesh", &["stl"])).await? else {
        return Ok(None);
    };
    tokio::fs::write(&target, bytes).await?;
    Ok(Some(target))
}

/// A progress reporter for Gets: `workspace-progress` events to the user
/// interface. Every Get starts with a fresh cancel flag.
fn progress_events(
    app: &AppHandle,
    state: &State<'_, AppState>,
) -> (
    Arc<AtomicBool>,
    impl FnMut(&workspace::Progress) + Send + 'static,
) {
    state.get_cancel.store(false, Ordering::Relaxed);
    let app = app.clone();
    (state.get_cancel.clone(), move |p: &workspace::Progress| {
        let _ = app.emit("workspace-progress", p);
    })
}

/// Check out: takes the lock on the server (on this revision only) and copies the files into the
/// working folder; the files of the revision become writable.
#[tauri::command]
pub async fn workspace_checkout(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
) -> CmdResult<workspace::Downloaded> {
    usage(&state, |u| u.count("checkout"));
    let api = signed_in_api(&state)?;
    api.json(
        Method::POST,
        &format!(
            "/items/{}/revisions/{}/checkout",
            workspace::enc(&item),
            workspace::enc(&code)
        ),
        None,
    )
    .await?;
    let (cancel, mut progress) = progress_events(&app, &state);
    let root = workspace_root(&app, &state);
    // only the assembly is locked; its parts come read-only, as in Get
    if snapshot(&state).checkout_parts != Some(false) {
        let done = workspace::checkout_with_structure(
            &api,
            &root,
            &item,
            &code,
            "latest",
            &cancel,
            &mut progress,
        )
        .await;
        // the CAD add-ins show the new states at once (src/cadlink.rs)
        state.cad_link.files_changed();
        return done;
    }
    let done = workspace::download_revision(
        &api,
        &root,
        project.as_deref(),
        &item,
        &code,
        None,
        &cancel,
        &mut progress,
    )
    .await;
    state.cad_link.revision_changed(&item, &code);
    done
}

/// *Check out parts…* (issue #415): checks out the ticked revisions of an
/// assembly in one server call and makes their files in the working folder
/// writable; the result lists what the server refused and why.
#[tauri::command]
pub async fn workspace_checkout_many(
    app: AppHandle,
    state: State<'_, AppState>,
    revisions: Vec<workspace::CheckoutPick>,
) -> CmdResult<workspace::CheckedOutMany> {
    usage(&state, |u| u.count("checkout"));
    let api = signed_in_api(&state)?;
    let (cancel, mut progress) = progress_events(&app, &state);
    let root = workspace_root(&app, &state);
    let done = workspace::checkout_many(&api, &root, &revisions, &cancel, &mut progress).await;
    state.cad_link.files_changed();
    done
}

/// Copies the current files of a revision into the working folder without
/// taking the lock (read-only on disk). `only`: just the files at these
/// places (relative paths in the working folder) – *Get all N
/// outdated files* of *Local changes*; local changes are never overwritten.
#[tauri::command]
pub async fn workspace_download(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
    only: Option<Vec<String>>,
) -> CmdResult<workspace::Downloaded> {
    let api = signed_in_api(&state)?;
    let (cancel, mut progress) = progress_events(&app, &state);
    let done = workspace::download_revision(
        &api,
        &workspace_root(&app, &state),
        project.as_deref(),
        &item,
        &code,
        only.as_deref(),
        &cancel,
        &mut progress,
    )
    .await;
    state.cad_link.revision_changed(&item, &code);
    done
}

/// *Discard my changes* (#559): puts the server version (the base the file
/// was copied from) back in place of local changes – from the CAD program's
/// backup folder when a copy there matches byte for byte, else downloaded;
/// the user's copies go to `.teamcraft/recovered/<date>`.
#[tauri::command]
pub async fn workspace_discard(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> CmdResult<crate::discard::Discarded> {
    let api = signed_in_api(&state)?;
    let done = crate::discard::discard(&api, &workspace_root(&app, &state), &paths).await;
    state.cad_link.files_changed();
    done
}

/// The CAD archive: the archived items that still have files in the working
/// folder, each file unchanged, modified, missing or unknown
/// (`src/archived.rs`; writes nothing). `supported` is false against a
/// server without the archive.
#[tauri::command]
pub async fn archived_local_scan(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<crate::archived::ArchivedScan> {
    let api = signed_in_api(&state)?;
    crate::archived::scan(&api, &workspace_root(&app, &state)).await
}

/// *Delete locally* of archived items: the server is asked again which of
/// `items` are archived; their unchanged files are deleted, changed ones are
/// kept – or, with `include_modified` (`includeModified` in JS), moved to
/// `.teamcraft/recovered/<date>`, never deleted (`src/archived.rs`).
#[tauri::command]
pub async fn archived_local_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    items: Vec<String>,
    include_modified: bool,
) -> CmdResult<crate::archived::Deleted> {
    let api = signed_in_api(&state)?;
    let done = crate::archived::delete(
        &api,
        &workspace_root(&app, &state),
        &items,
        include_modified,
    )
    .await;
    // the CAD add-ins show the deleted files as missing (src/cadlink.rs)
    state.cad_link.files_changed();
    done
}

/// *Delete locally* of files deleted on the server (#716): the server is asked
/// for the revision's files first; of `paths`, the unchanged copies of files
/// it no longer has are deleted, changed ones move to
/// `.teamcraft/recovered/<date>` (`src/deleted.rs`).
#[tauri::command]
pub async fn deleted_local_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
    paths: Vec<String>,
) -> CmdResult<crate::archived::Deleted> {
    let api = signed_in_api(&state)?;
    let done = crate::deleted::delete(
        &api,
        &workspace_root(&app, &state),
        project.as_deref(),
        &item,
        &code,
        &paths,
    )
    .await;
    // the CAD add-ins show the deleted files as missing (src/cadlink.rs)
    state.cad_link.files_changed();
    done
}

/// "Get": a revision with its structure (BOM under the revision rule
/// `latest` or `released`) and the CAD files it references – only missing
/// and outdated files are downloaded, with progress events and cancel.
#[tauri::command]
pub async fn workspace_get(
    app: AppHandle,
    state: State<'_, AppState>,
    item: String,
    code: String,
    rule: Option<String>,
) -> CmdResult<workspace::Downloaded> {
    usage(&state, |u| u.count("get_files"));
    let api = signed_in_api(&state)?;
    let (cancel, mut progress) = progress_events(&app, &state);
    let done = workspace::get_structure(
        &api,
        &workspace_root(&app, &state),
        &item,
        &code,
        rule.as_deref().unwrap_or("latest"),
        &cancel,
        &mut progress,
    )
    .await;
    state.cad_link.files_changed();
    done
}

/// Stops the running Get after the current chunk; the files copied so far
/// stay (the next Get continues with the rest).
#[tauri::command]
pub fn workspace_cancel(state: State<'_, AppState>) {
    state.get_cancel.store(true, Ordering::Relaxed);
}

/// The files of a revision in the working folder compared with the server.
#[tauri::command]
pub async fn workspace_status(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
) -> CmdResult<workspace::Status> {
    let api = signed_in_api(&state)?;
    let root = workspace_root(&app, &state);
    let status = workspace::status(&api, &root, project.as_deref(), &item, &code).await?;
    // the SolidCraft plugin shows it (bridge folder, src/scbridge.rs); a
    // failed write only means the plugin shows older state
    if root.is_dir() {
        let value = scbridge::state(scbridge::now_secs(), &item, &code, &status);
        let _ = scbridge::write(&root, &scbridge::state_file(&item, &code), &value);
    }
    // the CAD add-ins with a file of this revision open show it again
    // (src/cadlink.rs): the user interface asks for the status after every
    // check-out, check-in and Get
    state.cad_link.revision_changed(&item, &code);
    Ok(status)
}

/// Check in the chosen files (new versions) and release the lock.
/// `bom_from_references` (`bomFromReferences` in JS, off when left out): also
/// update the BOM from the CAD file on the server (#407).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn workspace_checkin(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
    files: Vec<String>,
    comment: String,
    bom_from_references: Option<bool>,
) -> CmdResult<Value> {
    usage(&state, |u| u.count("checkin"));
    let api = signed_in_api(&state)?;
    let root = workspace_root(&app, &state);
    let cancel = new_upload(&state);
    let progress = upload_progress_events(app);
    let transfer = Transfer {
        cancel: &cancel,
        progress: &progress,
    };
    let done = workspace::check_in(
        &api,
        &root,
        project.as_deref(),
        &item,
        &code,
        &files,
        &comment,
        bom_from_references.unwrap_or(false),
        &transfer,
    )
    .await;
    // the CAD add-ins show the released check-out at once (src/cadlink.rs)
    state.cad_link.revision_changed(&item, &code);
    done
}

/// Park the chosen files: new versions on the server, the lock stays (issue
/// #173, step 10 – work in progress survives a lost laptop).
#[tauri::command]
pub async fn workspace_park(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
    files: Vec<String>,
    comment: String,
) -> CmdResult<Value> {
    usage(&state, |u| u.count("park"));
    let api = signed_in_api(&state)?;
    let root = workspace_root(&app, &state);
    let cancel = new_upload(&state);
    let progress = upload_progress_events(app);
    let transfer = Transfer {
        cancel: &cancel,
        progress: &progress,
    };
    workspace::park(
        &api,
        &root,
        project.as_deref(),
        &item,
        &code,
        &files,
        &comment,
        &transfer,
    )
    .await
}

/// Which of the given check-outs have local changes in the working folder
/// (before *Check in all* and before signing out – issue #173, step 10).
/// Compares one revision after the other; one that cannot be compared is
/// listed as unreadable, not as clean.
#[tauri::command]
pub async fn workspace_local_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    revisions: Vec<layout::CheckoutRef>,
) -> CmdResult<layout::LocalChanges> {
    let api = signed_in_api(&state)?;
    let root = workspace_root(&app, &state);
    let mut results = Vec::with_capacity(revisions.len());
    // (revision id, lower-case file name) → path below the working folder
    let mut rels: HashMap<(String, String), String> = HashMap::new();
    let mut gone = Vec::new();
    let mut deleted = Vec::new();
    for r in revisions {
        let mut lost = Vec::new();
        let mut left_over = Vec::new();
        let files: Result<Vec<(String, String)>, String> =
            workspace::status(&api, &root, r.project.as_deref(), &r.item, &r.code)
                .await
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    // #683: a file that cannot be read may hold changes – the
                    // revision is not compared, so it stays checked out
                    let busy = s
                        .files
                        .iter()
                        .filter_map(|f| f.problem.as_deref())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !busy.is_empty() {
                        return Err(busy);
                    }
                    Ok(s.files
                        .into_iter()
                        .map(|f| {
                            // a file that was never fetched has no base version
                            if f.state == "missing" && f.base_version.is_some() {
                                lost.push(layout::GoneFile {
                                    name: f.name.clone(),
                                    path: f.path.clone(),
                                });
                            }
                            if f.state == "deleted" && f.changed_locally {
                                left_over.push(f.name.clone());
                            }
                            rels.insert((r.id.clone(), f.name.to_lowercase()), f.path);
                            (f.name, f.state)
                        })
                        .collect())
                });
        if !lost.is_empty() {
            gone.push((r.id.clone(), lost));
        }
        if !left_over.is_empty() {
            deleted.push((r.id.clone(), left_over));
        }
        results.push((r, files));
    }
    let mut report = layout::local_changes(results);
    report.gone = gone;
    report.deleted = deleted;
    // where the files to check in are: *Check in all* reads them for the
    // names of new files they use (#561)
    for c in &mut report.changed {
        c.paths = c
            .upload
            .iter()
            .filter_map(|name| {
                rels.get(&(c.revision.id.clone(), name.to_lowercase()))
                    .cloned()
            })
            .collect();
    }
    Ok(report)
}

/// *Local changes* (#416): the modified, outdated, conflicting, new and
/// missing files of every revision in the working folder – a local pass over
/// the state, then the Workspace status of at most
/// [`localchanges::MAX_REVISIONS`] revisions (`src/localchanges.rs`). Unlike
/// [`workspace_status`] it writes nothing: no SolidCraft bridge state, no
/// read-only flags, no `state.json` (`workspace::status_with(.., false)`).
#[tauri::command]
pub async fn local_changes_scan(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<localchanges::LocalChangesScan> {
    let api = signed_in_api(&state)?;
    let root = workspace_root(&app, &state);
    localchanges::scan(&api, &root).await
}

/// A fresh cancel switch for the upload that starts now (`cancel_upload`
/// flips the switch of the running one).
fn new_upload(state: &State<'_, AppState>) -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    *state.upload_cancel.lock().expect("upload lock") = cancel.clone();
    cancel
}

/// Reports the progress of large uploads to the user interface
/// (event `upload-progress`: `{file, sent, total}`; Gets use
/// [`progress_events`]).
fn upload_progress_events(app: AppHandle) -> impl Fn(&str, u64, u64) + Send + Sync {
    move |file: &str, sent: u64, total: u64| {
        let _ = app.emit(
            "upload-progress",
            json!({ "file": file, "sent": sent, "total": total }),
        );
    }
}

/// Stops the running upload before its next chunk; chunks already on the
/// server are discarded and nothing is stored.
#[tauri::command]
pub fn cancel_upload(state: State<'_, AppState>) {
    state
        .upload_cancel
        .lock()
        .expect("upload lock")
        .store(true, Ordering::Relaxed);
}

/// Opens the folder of a revision (or a file of it) with the system's
/// default application; without item and revision the workspace root.
#[tauri::command]
pub async fn workspace_open(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: Option<String>,
    code: Option<String>,
    file: Option<String>,
) -> CmdResult<()> {
    let root = workspace_root(&app, &state);
    let target = match (item, code) {
        (Some(item), Some(code)) => {
            let api = signed_in_api(&state)?;
            match file {
                // Creo: the newest iteration (bracket.prt.7) of bracket.prt.
                Some(name) => {
                    let (dir, found) =
                        workspace::locate(&api, &root, project.as_deref(), &item, &code, &name)
                            .await?;
                    found.unwrap_or(dir)
                }
                None => {
                    let rev =
                        workspace::revision_files(&api, project.as_deref(), &item, &code).await?;
                    workspace::main_dir(&root, project.as_deref(), &rev.files, &rev.item_folder)
                }
            }
        }
        _ => root,
    };
    // the folder may be on a network drive
    blocking(app, "Opening the folder", move |app, _| {
        if !target.exists() {
            std::fs::create_dir_all(&target)?;
        }
        open_with_system(app, &target)
    })
    .await
}

/// Folders of the old layout `<group>/<item>/<revision>/` and what moving
/// them into the working-folder layout would do (nothing is changed).
#[tauri::command]
pub async fn workspace_migration_plan(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<workspace::MigrationPlan> {
    let api = signed_in_api(&state)?;
    workspace::migration_plan(&api, &workspace_root(&app, &state)).await
}

/// Moves the old layout into the working-folder layout (never overwriting
/// anything; every step in `.teamcraft/migration.log`).
#[tauri::command]
pub async fn workspace_migrate(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<workspace::MigrationPlan> {
    let api = signed_in_api(&state)?;
    workspace::migrate(&api, &workspace_root(&app, &state)).await
}

/// Moves the local copies of files the server just moved to other folders
/// (*Move to…*): renames, never overwrites, keeps a copy that is open in a
/// CAD program (`follow.rs`). No server call.
#[tauri::command]
pub async fn workspace_follow_moves(
    app: AppHandle,
    state: State<'_, AppState>,
    moved: Vec<crate::follow::Moved>,
) -> CmdResult<Vec<crate::follow::Outcome>> {
    let root = workspace_root(&app, &state);
    let done = tokio::task::spawn_blocking(move || crate::follow::follow(&root, &moved))
        .await
        .map_err(|e| ApiError::local(format!("Moving the local copies failed: {e}")));
    // the CAD add-ins look at the moved copies again (src/cadlink.rs)
    state.cad_link.files_changed();
    done
}

/// Opens a page of the web UI in the default browser (e.g. `/revisions/<id>`).
#[tauri::command]
pub async fn open_web(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<()> {
    api::check_path(&path)?;
    let base = api_of(&state)?.base;
    open_in_browser(app, format!("{base}{path}")).await
}

/// A newer release than this app (the update notice).
#[derive(Serialize)]
pub struct UpdateNotice {
    pub version: String,
    pub current: &'static str,
}

/// Looks for a newer release – on GitHub at most once an hour, otherwise from
/// the last answer – unless the user switched the check off. Failures (no
/// network, rate limit) show no notice; the next try is an hour later.
#[tauri::command]
pub async fn check_update(state: State<'_, AppState>) -> CmdResult<Option<UpdateNotice>> {
    let s = snapshot(&state);
    if !policy::current().update_check(s.update_check) {
        return Ok(None);
    }
    let mut latest = s.update_latest.clone();
    let now = update::now_secs();
    if update::due(s.update_checked_at, now) {
        // stamped first: a window reload meanwhile does not ask again
        update_settings(&state, |s| s.update_checked_at = Some(now))?;
        if let Ok(found) = update::latest_release().await {
            latest = found.clone();
            update_settings(&state, |s| s.update_latest = found)?;
        }
    }
    let current = env!("CARGO_PKG_VERSION");
    Ok(update::notice_for(
        latest.as_deref(),
        current,
        s.update_dismissed.as_deref(),
        s.update_remind_until,
        now,
    )
    .map(|version| UpdateNotice { version, current }))
}

/// *Skip this version*: hides the notice of this release version (a newer
/// one shows again).
#[tauri::command]
pub fn dismiss_update(state: State<'_, AppState>, version: String) -> CmdResult<()> {
    let version = update::tag_version(&version)
        .ok_or_else(|| ApiError::local(format!("'{version}' is not a version.")))?;
    update_settings(&state, |s| s.update_dismissed = Some(version))?;
    Ok(())
}

/// *Getting started* (#422): the wizard was finished (`done`) or closed with
/// *Don't show again* (`dismissed`); it then no longer opens by itself on
/// this connection (a second server or account offers it once more).
#[tauri::command]
pub fn set_onboarding(state: State<'_, AppState>, value: String) -> CmdResult<()> {
    let value = crate::settings::onboarding_value(&value)
        .ok_or_else(|| ApiError::local(format!("'{value}' is not a state of the wizard.")))?;
    update_settings(&state, |s| profiles::set_onboarding(s, value))?;
    Ok(())
}

/// Pages of the documentation the app links to. The web view names a page,
/// never an address, so it cannot open anything else.
pub fn guide_url(page: &str) -> Option<&'static str> {
    match page {
        "cad-setup" => Some("https://warr-ev.github.io/TeamCraft/admin/cad-setup.html"),
        "getting-started" => {
            Some("https://warr-ev.github.io/TeamCraft/guide/desktop.html#getting-started")
        }
        _ => None,
    }
}

/// Opens a page of the documentation ([`guide_url`]) in the default browser
/// – *Getting started* links the administrator page on CAD setup.
#[tauri::command]
pub async fn open_guide(app: AppHandle, page: String) -> CmdResult<()> {
    let url = guide_url(&page)
        .ok_or_else(|| ApiError::local(format!("'{page}' is not a page of the guide.")))?;
    open_in_browser(app, url.to_string()).await
}

/// *Remind me later*: no notice for three days (#377).
#[tauri::command]
pub fn update_remind_later(state: State<'_, AppState>) -> CmdResult<()> {
    let until = update::now_secs() + update::REMIND_LATER_SECS;
    update_settings(&state, |s| s.update_remind_until = Some(until))?;
    Ok(())
}

/// The answer of *Help → Check for updates*.
#[derive(Serialize)]
pub struct UpdateCheck {
    pub current: &'static str,
    /// The latest release, `None` when none is published yet.
    pub latest: Option<String>,
    pub newer: bool,
}

/// *Help → Check for updates*: asks GitHub now – also when the regular check
/// is switched off – and says whether a newer release is out (#377).
#[tauri::command]
pub async fn check_update_now(state: State<'_, AppState>) -> CmdResult<UpdateCheck> {
    // policy CheckForUpdates = 0 (#378): no checks at all, also on demand
    if policy::current().check_for_updates == Some(false) {
        return Err(ApiError::local(MANAGED));
    }
    let latest = update::latest_release()
        .await
        .map_err(|e| ApiError::local(format!("The release check did not work: {e}")))?;
    let now = update::now_secs();
    update_settings(&state, |s| {
        s.update_checked_at = Some(now);
        s.update_latest = latest.clone();
        // asked on purpose: a running *Remind me later* ends
        s.update_remind_until = None;
    })?;
    let current = env!("CARGO_PKG_VERSION");
    Ok(UpdateCheck {
        newer: latest
            .as_deref()
            .is_some_and(|v| update::is_newer(v, current)),
        latest,
        current,
    })
}

/// What the update window shows for a release: its notes, how this copy was
/// installed and what *Update now* does for it.
#[derive(Serialize)]
pub struct UpdateOffer {
    pub version: String,
    pub current: &'static str,
    pub notes: String,
    pub install: update::InstallKind,
    /// The release file *Update now* downloads; `None` = release page only.
    pub asset: Option<String>,
    /// For package installations: how to update.
    pub package_hint: Option<&'static str>,
}

/// The release of `version` for the update window (#377).
#[tauri::command]
pub async fn update_offer(version: String) -> CmdResult<UpdateOffer> {
    let release = update::release(&version)
        .await
        .map_err(|e| ApiError::local(format!("The release could not be loaded: {e}")))?;
    let install = update::this_install();
    let names: Vec<String> = release.assets.iter().map(|(n, _)| n.clone()).collect();
    let asset = update::pick_asset(
        install,
        std::env::consts::ARCH,
        &release.version,
        localserver::sidecar().is_some(),
        &names,
    )
    .map(str::to_string);
    Ok(UpdateOffer {
        package_hint: (install == update::InstallKind::Package)
            .then(|| update::package_hint(std::env::var_os("FLATPAK_ID").is_some())),
        version: release.version,
        current: env!("CARGO_PKG_VERSION"),
        notes: release.notes,
        install,
        asset,
    })
}

/// The update file downloaded and verified last: the only one
/// [`update_install`] starts – never a path from the web view.
static VERIFIED_UPDATE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// *Update now* / *Download*: downloads this install's file of `version`
/// into the Downloads folder and checks it against the release's
/// `SHA256SUMS.txt`; a mismatch deletes it (#377). Returns the file's path.
#[tauri::command]
pub async fn update_download(app: AppHandle, version: String) -> CmdResult<String> {
    let release = update::release(&version)
        .await
        .map_err(|e| ApiError::local(format!("The release could not be loaded: {e}")))?;
    let names: Vec<String> = release.assets.iter().map(|(n, _)| n.clone()).collect();
    let name = update::pick_asset(
        update::this_install(),
        std::env::consts::ARCH,
        &release.version,
        localserver::sidecar().is_some(),
        &names,
    )
    .ok_or_else(|| ApiError::local("This release has no download for this installation."))?
    .to_string();
    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| ApiError::local(e.to_string()))?;
    let file = update::download_verified(&release, &name, &dir)
        .await
        .map_err(ApiError::local)?;
    *VERIFIED_UPDATE.lock().expect("update lock") = Some(file.clone());
    Ok(file.to_string_lossy().into_owned())
}

/// Starts the verified update: a Windows installer runs and the app closes
/// (the installer replaces it); a `.dmg` opens for dragging the app to
/// *Applications*; anything else is shown in its folder.
#[tauri::command]
pub fn update_install(app: AppHandle) -> CmdResult<()> {
    let file = VERIFIED_UPDATE
        .lock()
        .expect("update lock")
        .clone()
        .filter(|f| f.is_file())
        .ok_or_else(|| ApiError::local("Download and verify the update first."))?;
    let name = file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let installer = name.ends_with(".msi") || name.ends_with("-setup.exe");
    if installer || name.ends_with(".dmg") {
        app.opener()
            .open_path(file.to_string_lossy().to_string(), None::<&str>)
            .map_err(|e| ApiError::local(format!("The update could not be started: {e}")))?;
        if installer {
            app.exit(0);
        }
    } else {
        app.opener()
            .reveal_item_in_dir(&file)
            .map_err(|e| ApiError::local(format!("The folder could not be opened: {e}")))?;
    }
    Ok(())
}

/// The app the restart after a swap starts (#466): the swapped
/// `TeamCraft.exe` (Windows reports the renamed old file as the running
/// one) or the AppImage.
static RESTART_WITH: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// A swap runs ([`update_swap`]): set and cleared by it alone, so two
/// overlapping calls never both pass the check of [`RESTART_WITH`].
static SWAPPING: AtomicBool = AtomicBool::new(false);

/// Clears [`SWAPPING`] however [`update_swap`] returns – after
/// [`RESTART_WITH`] is set on success.
struct SwapRunning;

impl Drop for SwapRunning {
    fn drop(&mut self) {
        SWAPPING.store(false, Ordering::Release);
    }
}

/// *Install* for a portable zip or an AppImage (#466): the verified download
/// replaces this copy of the app in place – the portable folder's files are
/// moved aside (`.old`, removed at the next start) and the new ones put in
/// their place; an AppImage is renamed over. Nothing is changed when a step
/// fails, and a folder the app may not write into is reported. The UI never
/// calls it during a check-in or download.
#[tauri::command]
pub async fn update_swap() -> CmdResult<()> {
    // one swap at a time: a second call while one runs would share its
    // per-process staging folder and remove the first one's unpack
    if SWAPPING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(ApiError::local("TeamCraft is being updated already."));
    }
    let _running = SwapRunning;
    // swapped already (the restart failed): a second swap cannot work –
    // Windows reports the moved-aside TeamCraft.exe.old as the running app
    if RESTART_WITH.lock().expect("restart lock").is_some() {
        return Err(ApiError::local(
            "TeamCraft is updated already – close it and start it again.",
        ));
    }
    let file = VERIFIED_UPDATE
        .lock()
        .expect("update lock")
        .clone()
        .filter(|f| f.is_file())
        .ok_or_else(|| ApiError::local("Download and verify the update first."))?;
    let restart = tokio::task::spawn_blocking(move || swap_now(&file))
        .await
        .map_err(|e| ApiError::local(format!("The update could not be installed: {e}")))?
        .map_err(ApiError::local)?;
    *RESTART_WITH.lock().expect("restart lock") = Some(restart);
    Ok(())
}

/// The swap for this install; the program to restart with.
fn swap_now(file: &std::path::Path) -> Result<PathBuf, String> {
    match update::this_install() {
        update::InstallKind::WindowsPortable => swap_portable(file),
        update::InstallKind::AppImage => {
            let target = std::env::var_os("APPIMAGE")
                .map(PathBuf::from)
                .ok_or_else(|| "The AppImage's own path is not known.".to_string())?;
            update::swap_appimage(file, &target)?;
            Ok(target)
        }
        _ => Err("This installation is updated by its installer or package manager.".into()),
    }
}

/// The portable folder: unpacked with Windows PowerShell's `Expand-Archive`
/// into a staging folder next to the app (the paths go in as environment
/// variables, never into the command), then [`update::swap_moves`].
#[cfg(windows)]
fn swap_portable(zip: &std::path::Path) -> Result<PathBuf, String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe
        .parent()
        .ok_or_else(|| "The app's folder is not known.".to_string())?
        .to_path_buf();
    let app = dir.join("TeamCraft.exe");
    if !exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("TeamCraft.exe"))
    {
        return Err(format!(
            "The app is not named TeamCraft.exe – unpack {} yourself.",
            zip.display()
        ));
    }
    if !update::writable(&dir) {
        return Err(format!(
            "{} is not writable – unpack {} yourself.",
            dir.display(),
            zip.display()
        ));
    }
    // its own staging folder: another instance's start never removes it
    let staging = dir.join(update::staging_name(std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let status = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Expand-Archive -LiteralPath $env:TEAMCRAFT_ZIP -DestinationPath $env:TEAMCRAFT_DEST -Force",
        ])
        .env("TEAMCRAFT_ZIP", zip)
        .env("TEAMCRAFT_DEST", &staging)
        .creation_flags(0x0800_0000)
        .status()
        .map_err(|e| format!("The update could not be unpacked: {e}"))?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err("The update could not be unpacked.".into());
    }
    // a README.txt / LICENSE.txt that is not TeamCraft's stays; an old copy
    // is never renamed over; the next start removes only what is listed
    let result = update::found_in(&staging)
        .and_then(|found| update::swap_moves(&dir, &found, update::existing, |p| p.exists()))
        .and_then(|moves| {
            if moves.is_empty() {
                return Err("The update has no TeamCraft.exe.".to_string());
            }
            update::run_moves(&moves)?;
            let _ = update::record_asides(&dir, &update::asides(&moves));
            Ok(())
        });
    let _ = std::fs::remove_dir_all(&staging);
    result.map(|()| app)
}

#[cfg(not(windows))]
fn swap_portable(_zip: &std::path::Path) -> Result<PathBuf, String> {
    Err("A portable zip is only installed on Windows.".into())
}

/// *Restart now* after [`update_swap`]: starts the new copy and ends this one.
#[tauri::command]
pub fn update_restart(app: AppHandle) -> CmdResult<()> {
    let program = RESTART_WITH
        .lock()
        .expect("restart lock")
        .clone()
        .ok_or_else(|| ApiError::local("Install the update first."))?;
    std::process::Command::new(&program)
        .spawn()
        .map_err(|e| ApiError::local(format!("{} could not be started: {e}", program.display())))?;
    app.exit(0);
    Ok(())
}

/// *Close TeamCraft* after a swap whose restart failed (#466): the files
/// are replaced, the user starts the new version by hand.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}

/// *Settings → Workspace*: a check-out of an assembly gets its parts too.
#[tauri::command]
pub fn set_checkout_parts(state: State<'_, AppState>, enabled: bool) -> CmdResult<()> {
    update_settings(&state, |s| s.checkout_parts = Some(enabled))?;
    Ok(())
}

/// *Settings → Workspace*: watch the working folder in the background.
#[tauri::command]
pub fn set_watch_folder(state: State<'_, AppState>, enabled: bool) -> CmdResult<()> {
    update_settings(&state, |s| s.watch_folder = Some(enabled))?;
    Ok(())
}

/// *Settings → Workspace*: get the latest versions when the app starts.
#[tauri::command]
pub fn set_get_at_start(state: State<'_, AppState>, enabled: bool) -> CmdResult<()> {
    update_settings(&state, |s| s.get_at_start = Some(enabled))?;
    Ok(())
}

/// *Settings → 3D mouse* (#380).
#[tauri::command]
pub async fn set_space_mouse(app: AppHandle, settings: serde_json::Value) -> CmdResult<()> {
    blocking(app, "Saving the 3D mouse settings", move |_, state| {
        update_settings(state, |s| s.space_mouse = Some(settings))?;
        Ok(())
    })
    .await
}

/// The stamp of the working folder (src/folderwatch.rs): metadata of the
/// tracked files only, no content, no server – cheap enough to be taken
/// every few seconds; the interface scans again when it changes.
#[tauri::command]
pub async fn working_folder_stamp(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<crate::folderwatch::FolderStamp> {
    let root = workspace_root(&app, &state);
    tokio::task::spawn_blocking(move || crate::folderwatch::stamp_workspace(&root))
        .await
        .map_err(|e| ApiError::local(format!("Looking at the working folder stopped: {e}")))
}

/// Switches the regular release check on or off.
#[tauri::command]
pub fn set_update_check(state: State<'_, AppState>, enabled: bool) -> CmdResult<()> {
    if policy::current().check_for_updates.is_some() {
        return Err(ApiError::local(MANAGED));
    }
    update_settings(&state, |s| s.update_check = Some(enabled))?;
    Ok(())
}

// ------------------------------------------------------------ crash reports

/// The crash reports waiting for the user's decision (src/crash.rs).
#[derive(Serialize)]
pub struct CrashReports {
    /// How many reports (panics, unexpected exits, UI error sessions).
    pub count: usize,
    pub kinds: Vec<String>,
    /// All reports as the plain, redacted text the user can share.
    pub text: String,
    /// Settings: ask at start-up (off: the reports are only kept locally).
    pub ask: bool,
}

/// The crash commands run off the main thread ([`blocking`]), so two of
/// them can overlap: they read and change the crash store one at a time – a
/// second *Report on GitHub* finds the reports gone and opens nothing.
static CRASH_STORE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn crash_store() -> std::sync::MutexGuard<'static, ()> {
    CRASH_STORE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Crash reports stored by an earlier session, or none.
#[tauri::command]
pub async fn crash_reports(app: AppHandle) -> CmdResult<Option<CrashReports>> {
    blocking(app, "Reading the crash reports", |_, state| {
        let _store = crash_store();
        let Some(dir) = crate::crash::store_dir() else {
            return Ok(None);
        };
        let reports = crate::crash::pending(dir);
        if reports.is_empty() {
            return Ok(None);
        }
        Ok(Some(CrashReports {
            count: reports.len(),
            kinds: reports.iter().map(|r| r.kind.clone()).collect(),
            text: crate::crash::combined(&reports),
            ask: policy::current().crash_prompt(snapshot(state).crash_prompt),
        }))
    })
    .await
}

/// Opens a prefilled new issue on GitHub with the reports – the user reviews
/// and submits it there – and removes them here. The address is built from
/// the stored reports, never from text the web view passes in.
#[tauri::command]
pub async fn crash_reports_open_issue(app: AppHandle) -> CmdResult<()> {
    blocking(app, "Reporting the crash", |app, _| {
        let _store = crash_store();
        let dir = crate::crash::store_dir()
            .ok_or_else(|| ApiError::local("No crash report is stored."))?;
        let reports = crate::crash::pending(dir);
        if reports.is_empty() {
            return Err(ApiError::local("No crash report is stored."));
        }
        let url = crate::crash::issue_url(&crate::crash::combined(&reports));
        browse(app, &url)?;
        crate::crash::discard(dir);
        Ok(())
    })
    .await
}

/// Deletes the stored crash reports without sharing them.
#[tauri::command]
pub async fn crash_reports_discard(app: AppHandle) -> CmdResult<()> {
    blocking(app, "Deleting the crash reports", |_, _| {
        let _store = crash_store();
        if let Some(dir) = crate::crash::store_dir() {
            crate::crash::discard(dir);
        }
        Ok(())
    })
    .await
}

/// Settings → ask after a crash whether to share the report.
#[tauri::command]
pub fn set_crash_prompt(state: State<'_, AppState>, enabled: bool) -> CmdResult<()> {
    if policy::current().crash_report_prompt.is_some() {
        return Err(ApiError::local(MANAGED));
    }
    update_settings(&state, |s| s.crash_prompt = Some(enabled))?;
    Ok(())
}

/// An uncaught error of the user interface (js/crash.js); redacted, deduplicated
/// and capped per session. `true` when it was recorded.
#[tauri::command]
pub async fn record_ui_error(
    app: AppHandle,
    message: String,
    stack: Option<String>,
    source: Option<String>,
) -> CmdResult<bool> {
    blocking(app, "Recording the error", move |_, _| {
        let _store = crash_store();
        Ok(crate::crash::store_dir().is_some_and(|dir| {
            crate::crash::record_ui_error(
                dir,
                &message,
                stack.as_deref().unwrap_or(""),
                source.as_deref().unwrap_or(""),
            )
        }))
    })
    .await
}

/// Opens the page of the release of `version` in the default browser, or the
/// list of releases without a (plain) version – addresses of this repository
/// only (#493).
#[tauri::command]
pub async fn open_release_page(app: AppHandle, version: Option<String>) -> CmdResult<()> {
    open_in_browser(app, update::release_url(version.as_deref())).await
}

// ------------------------------------------------------------ Ko-fi tag (#403)

/// The Ko-fi page of the association that develops TeamCraft. Fixed in the
/// app, not configurable: a policy can only switch the tag off.
pub const DONATE_URL: &str = "https://ko-fi.com/warr_ev";

/// The *Support us on Ko-fi* tag: opens [`DONATE_URL`] in the default
/// browser. The web view cannot pass another address; nothing is sent before
/// the click and nothing is counted.
#[tauri::command]
pub async fn open_donate_page(app: AppHandle) -> CmdResult<()> {
    open_in_browser(app, DONATE_URL.to_string()).await
}

/// Whether the tag was shown in this run of the app – held in memory only,
/// so reconnecting, switching server or reloading the window does not show
/// it again, and the next start does.
static DONATE_TAG_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Show the tag now? Only when it is on (the policy, else the setting) and
/// not yet shown in this run; a `true` answer marks it shown.
fn donate_tag_due_once(enabled: bool, shown: &std::sync::atomic::AtomicBool) -> bool {
    enabled && !shown.swap(true, std::sync::atomic::Ordering::SeqCst)
}

/// Asked by the main window when it opens (ui/js/shell.js): `true` once per
/// start of the app while the tag is on.
#[tauri::command]
pub async fn donate_tag_due(app: AppHandle) -> CmdResult<bool> {
    blocking(app, "Reading the settings", |_, state| {
        let enabled = policy::current().donate_tag(snapshot(state).donate_tag);
        Ok(donate_tag_due_once(enabled, &DONATE_TAG_SHOWN))
    })
    .await
}

/// *Settings → Privacy → Send the anonymous usage report* (#473); refused
/// while the policy `UsageStatistics` fixes it. Off clears the counts kept
/// on this computer that were not sent yet.
#[tauri::command]
pub fn set_usage_report(state: State<'_, AppState>, enabled: bool) -> CmdResult<()> {
    if crate::usage::environment_opted_out() {
        return Err(ApiError::local(
            "DO_NOT_TRACK or TEAMCRAFT_NO_TELEMETRY keeps the usage report switched off.",
        ));
    }
    usage_report_settable(policy::current())?;
    update_settings(&state, |s| apply_usage_report(s, enabled))?;
    Ok(())
}

/// The user may set the usage report unless the policy `UsageStatistics`
/// fixes it.
fn usage_report_settable(policies: &policy::Policies) -> CmdResult<()> {
    if policies.usage_statistics.is_some() {
        return Err(ApiError::local(MANAGED));
    }
    Ok(())
}

/// The user's choice of the usage report; off clears the counts kept on this
/// computer (the installation id, a pending and the last sent report too).
fn apply_usage_report(s: &mut Settings, enabled: bool) {
    s.usage_report = Some(enabled);
    if !enabled {
        s.usage = crate::usage::Usage::default();
    }
}

/// *Settings → Show the "Support us on Ko-fi" tag at start*; refused while a
/// policy (`ShowDonateTag`) fixes it.
#[tauri::command]
pub fn set_donate_tag(state: State<'_, AppState>, enabled: bool) -> CmdResult<()> {
    if policy::current().show_donate_tag.is_some() {
        return Err(ApiError::local(MANAGED));
    }
    update_settings(&state, |s| s.donate_tag = Some(enabled))?;
    Ok(())
}

/// Smallest and largest zoom factor of the user interface.
pub const ZOOM_RANGE: (f64, f64) = (0.5, 2.5);

pub fn clamp_zoom(level: f64) -> f64 {
    if level.is_finite() {
        level.clamp(ZOOM_RANGE.0, ZOOM_RANGE.1)
    } else {
        1.0
    }
}

/// Zooms the user interface (Ctrl + mouse wheel, Ctrl + +/-/0) and remembers
/// the factor for the next start.
#[tauri::command]
pub fn set_zoom(app: AppHandle, state: State<'_, AppState>, level: f64) -> CmdResult<f64> {
    let level = clamp_zoom(level);
    if let Some(window) = app.get_webview_window("main") {
        window
            .set_zoom(level)
            .map_err(|e| ApiError::local(format!("Zoom failed: {e}")))?;
    }
    update_settings(&state, |s| s.zoom = Some(level))?;
    Ok(level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_starts_a_program_is_given_to_no_program() {
        for name in ["macro.py", "drawing.pdf.exe", "part.ipt.lnk"] {
            assert!(
                refuse_programs(std::path::Path::new(name)).is_err(),
                "{name}"
            );
        }
        for name in ["part.ipt", "frame.sldasm", "bracket.FCStd", "model.prt.12"] {
            assert!(
                refuse_programs(std::path::Path::new(name)).is_ok(),
                "{name}"
            );
        }
    }

    /// Every `api("METHOD", …)` of the user interface is a method the command
    /// knows; one it refused made a setting that could never be saved.
    #[test]
    fn every_method_the_page_uses_is_supported() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/ui/js");
        let mut seen = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "js") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for call in text.split("api(\"").skip(1) {
                let method = call.split('"').next().unwrap();
                assert!(api_method(method).is_ok(), "{method} in {}", path.display());
                seen.insert(method.to_string());
            }
        }
        assert!(seen.contains("GET") && seen.contains("PUT"), "{seen:?}");
        assert!(api_method("TRACE").is_err());
    }

    #[test]
    fn a_design_view_goes_into_the_mesh_path_only() {
        let mesh = mesh_path_in_view("/files/1/mesh".into(), "mesh", Some("Front & Top..1"), None);
        assert_eq!(mesh, "/files/1/mesh?instances=1&view=Front+%26+Top%2E%2E1");
        assert!(crate::api::check_path(&mesh).is_ok(), "{mesh}");
        assert_eq!(
            mesh_path_in_view(
                "/file-versions/1/mesh".into(),
                "version-mesh",
                Some("Ansicht"),
                None
            ),
            "/file-versions/1/mesh?instances=1&view=Ansicht"
        );
        assert_eq!(
            mesh_path_in_view("/files/1/mesh".into(), "mesh", Some(""), None),
            "/files/1/mesh?instances=1",
            "an empty name: the active view"
        );
        assert_eq!(
            mesh_path_in_view("/files/1/content".into(), "file", Some("Front"), None),
            "/files/1/content",
            "never on other kinds"
        );
        assert_eq!(
            mesh_path_in_view("/files/1/mesh".into(), "mesh", None, Some("No cover")),
            "/files/1/mesh?instances=1&model_state=No+cover"
        );
    }

    /// The commands that run on the main thread: `#[tauri::command]` on a
    /// function without `async` (see [`blocking`]). Each is instant and keeps
    /// the order of the clicks there: the settings switches (two quick toggles
    /// are stored in the order they were made), the Stop switches (a Stop
    /// reaches the work at once) and answers from memory alone
    /// (`server_url_insecure`, `problem_report`, `agent_status`);
    /// `update_install`, `update_restart` and `quit_app` hand the app over to
    /// the installer or end it. A command that waits for the keychain, the
    /// working folder, the browser or the crash store does not belong here, nor
    /// one that only reads the settings or counts: a connection change holds
    /// the settings while it talks to the keychain, which may wait for a
    /// prompt – a settings switch made meanwhile waits for it.
    const MAIN_THREAD_COMMANDS: &[&str] = &[
        "agent_status",
        "agent_stop",
        "assistant_cancel",
        "cad_export_cancel",
        "cad_place_target",
        "cancel_package",
        "cancel_sign_in",
        "cancel_upload",
        "dismiss_update",
        "preview_cancel",
        "preview_timing",
        "problem_report",
        "quit_app",
        "server_url_insecure",
        "set_checkout_parts",
        "set_crash_prompt",
        "set_donate_tag",
        "set_get_at_start",
        "set_onboarding",
        "set_report_url",
        "set_skin",
        "set_update_check",
        "set_usage_report",
        "set_watch_folder",
        "set_zoom",
        "update_install",
        "update_remind_later",
        "update_restart",
        "workspace_cancel",
    ];

    /// Every command without `async` in src/ is one of [`MAIN_THREAD_COMMANDS`],
    /// and none uses `#[tauri::command(async)]`: that runs its work on a
    /// worker of the async runtime – blocking work goes through [`blocking`].
    #[test]
    fn only_instant_commands_run_on_the_main_thread() {
        let mut sources = Vec::new();
        let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).expect("source folder") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                    sources.push(path);
                }
            }
        }
        let mut sync = Vec::new();
        for path in sources {
            let text = std::fs::read_to_string(&path).expect("source");
            let mut lines = text.lines().map(str::trim);
            while let Some(line) = lines.next() {
                if !line.starts_with("#[tauri::command") {
                    continue;
                }
                // the whole attribute, also over several lines
                let mut attribute = line.to_string();
                while !attribute.contains(']') {
                    attribute.push_str(lines.next().expect("end of the attribute"));
                }
                assert!(
                    !attribute.contains("async"),
                    "{}: {attribute} – use `blocking` instead",
                    path.display()
                );
                let item = lines
                    .by_ref()
                    .find(|l| !l.is_empty() && !l.starts_with("#[") && !l.starts_with("//"))
                    .unwrap_or_default();
                let item = ["pub(crate) ", "pub(super) ", "pub "]
                    .iter()
                    .find_map(|v| item.strip_prefix(v))
                    .unwrap_or(item);
                if item.starts_with("async fn ") {
                    continue;
                }
                let rest = item.strip_prefix("fn ").unwrap_or_else(|| {
                    panic!(
                        "{}: no function after #[tauri::command]: {item}",
                        path.display()
                    )
                });
                let name = rest.split(['(', '<']).next().unwrap_or_default();
                sync.push(name.to_string());
            }
        }
        sync.sort();
        let mut listed: Vec<String> = MAIN_THREAD_COMMANDS.iter().map(|s| s.to_string()).collect();
        listed.sort();
        assert_eq!(
            sync, listed,
            "a command without `async` runs on the main thread: make it `async` (blocking \
             work through `blocking`) or, if it is instant and click order matters, list it"
        );
    }

    /// A setting that could not be saved stays as it was in memory too
    /// (the UI puts its control back): no report counted or sent while the
    /// box shows it off.
    #[test]
    fn a_failed_save_leaves_the_settings_as_they_were() {
        let mut s = Settings {
            usage_report: Some(false),
            ..Settings::default()
        };
        let failed = change_saved(
            &mut s,
            |s| apply_usage_report(s, true),
            |_| Err("disk full"),
        );
        assert_eq!(failed, Err("disk full"));
        assert_eq!(s.usage_report, Some(false));
        let saved = change_saved(
            &mut s,
            |s| apply_usage_report(s, true),
            |next| {
                assert_eq!(
                    next.usage_report,
                    Some(true),
                    "the changed settings are saved"
                );
                Ok::<(), ()>(())
            },
        );
        assert_eq!(saved, Ok(()));
        assert_eq!(s.usage_report, Some(true));
    }

    /// State already in effect (the started local server, the agent and
    /// its model) is remembered for the session even when the save fails.
    #[test]
    fn a_failed_save_keeps_what_is_already_in_effect() {
        let mut s = Settings::default();
        let failed = change_kept(
            &mut s,
            |s| {
                s.local_server_port = Some(5433);
                s.agent = Some("helper".into());
            },
            |next| {
                assert_eq!(next.local_server_port, Some(5433), "the change is saved");
                Err("read-only")
            },
        );
        assert_eq!(failed, Err("read-only"));
        assert_eq!(s.local_server_port, Some(5433));
        assert_eq!(s.agent.as_deref(), Some("helper"));
    }

    #[test]
    fn switching_the_usage_report_off_clears_the_counts() {
        let mut s = Settings::default();
        assert!(gate_usage(
            &mut s,
            &policy::Policies::default(),
            "2026-11-20",
            |u| u.tick()
        ));
        s.usage.pending = Some(json!({ "day": "2026-11-19" }));
        s.usage.last_sent = Some(json!({ "day": "2026-11-18" }));
        let counted = s.usage.clone();
        // on keeps what is counted
        apply_usage_report(&mut s, true);
        assert_eq!((s.usage_report, &s.usage), (Some(true), &counted));
        // off: the installation id, pending and last sent report go too
        apply_usage_report(&mut s, false);
        assert_eq!(s.usage_report, Some(false));
        assert_eq!(s.usage, crate::usage::Usage::default());
        // the policy UsageStatistics fixes it either way
        assert!(usage_report_settable(&policy::Policies::default()).is_ok());
        for fixed in [Some(false), Some(true)] {
            let p = policy::Policies {
                usage_statistics: fixed,
                ..policy::Policies::default()
            };
            assert!(usage_report_settable(&p).is_err());
        }
    }

    #[test]
    fn usage_is_counted_only_while_the_report_is_on() {
        let none = policy::Policies::default();
        // the user's choice: None and on count
        for choice in [None, Some(true)] {
            let mut s = Settings {
                usage_report: choice,
                ..Settings::default()
            };
            assert!(gate_usage(&mut s, &none, "2026-11-20", |u| u.tick()));
            assert_eq!(s.usage.active_minutes, 1);
            assert!(s.usage.install_id.is_some());
        }
        // off by the user: not counted, and older counts are cleared
        let mut s = Settings {
            usage_report: Some(false),
            ..Settings::default()
        };
        s.usage.active_minutes = 7;
        let mut applied = false;
        assert!(gate_usage(&mut s, &none, "2026-11-20", |_| applied = true));
        assert!(!applied);
        assert_eq!(s.usage, crate::usage::Usage::default());
        // nothing to clear: nothing to save
        assert!(!gate_usage(&mut s, &none, "2026-11-20", |u| u.tick()));
        // the policy UsageStatistics = 1 counts despite the user's off …
        let on = policy::Policies {
            usage_statistics: Some(true),
            ..policy::Policies::default()
        };
        assert!(gate_usage(&mut s, &on, "2026-11-20", |u| u.tick()));
        assert_eq!(s.usage.active_minutes, 1);
        // … and the session's checkbox follows it (session())
        assert!(on.usage_report(s.usage_report));
        // = 0 counts nothing despite the user's on
        let off = policy::Policies {
            usage_statistics: Some(false),
            ..policy::Policies::default()
        };
        s.usage_report = Some(true);
        assert!(gate_usage(&mut s, &off, "2026-11-20", |u| u.tick()));
        assert_eq!(s.usage, crate::usage::Usage::default());
        assert!(!off.usage_report(s.usage_report));
    }

    #[test]
    fn zoom_is_clamped() {
        assert_eq!(clamp_zoom(1.2), 1.2);
        assert_eq!(clamp_zoom(0.1), ZOOM_RANGE.0);
        assert_eq!(clamp_zoom(9.0), ZOOM_RANGE.1);
        assert_eq!(clamp_zoom(f64::NAN), 1.0);
    }

    /// *Getting started* opens only fixed https pages of the documentation;
    /// anything else the web view names is refused.
    #[test]
    fn guide_pages_are_fixed_documentation_addresses() {
        for page in ["cad-setup", "getting-started"] {
            let url = guide_url(page).expect(page);
            assert!(
                url.starts_with("https://warr-ev.github.io/TeamCraft/"),
                "{url}"
            );
        }
        for bad in ["", "https://example.org", "../cad-setup", "CAD-SETUP"] {
            assert_eq!(guide_url(bad), None, "{bad:?}");
        }
    }

    /// The Ko-fi tag (#403) opens one fixed https address of ko-fi.com, and
    /// the web view's content security policy does not let ko-fi.com in:
    /// nothing is loaded from there inside the app.
    #[test]
    fn the_donate_link_is_fixed_and_not_in_the_csp() {
        assert_eq!(DONATE_URL, "https://ko-fi.com/warr_ev");
        let conf = include_str!("../tauri.conf.json");
        assert!(conf.contains("\"csp\""), "tauri.conf.json has a CSP");
        assert!(!conf.contains("ko-fi.com"), "ko-fi.com is not in the CSP");
    }

    /// Once per start: the first question while it is on says yes, every
    /// later one no; switched off it never shows and is not used up.
    #[test]
    fn the_donate_tag_is_due_once_per_start() {
        use std::sync::atomic::AtomicBool;
        let shown = AtomicBool::new(false);
        assert!(!donate_tag_due_once(false, &shown), "off: not shown");
        assert!(donate_tag_due_once(true, &shown), "first time");
        assert!(!donate_tag_due_once(true, &shown), "not a second time");
        assert!(!donate_tag_due_once(false, &shown));
    }

    #[test]
    fn only_an_offered_agent_backend_can_be_picked() {
        use acp::AgentBackend::{Company, Local};
        assert!(check_backend(Company, &[Company, Local]).is_ok());
        assert!(check_backend(Local, &[Local]).is_ok());
        let off = check_backend(Local, &[Company]).unwrap_err();
        assert!(off.contains("TEAMCRAFT_LOCAL_AGENTS=off"), "{off}");
        let none = check_backend(Company, &[Local]).unwrap_err();
        assert!(none.contains("no company AI"), "{none}");
        assert!(check_backend(Local, &[]).is_err());
    }

    /// The app starts its local server only while it is the configured one.
    #[test]
    fn the_local_server_is_in_use_only_at_its_own_address() {
        let with = |url: Option<&str>, port: Option<u16>| Settings {
            server_url: url.map(String::from),
            local_server_port: port,
            ..Settings::default()
        };
        assert!(local_server_in_use(&with(
            Some("http://127.0.0.1:18080"),
            Some(18080)
        )));
        assert!(!local_server_in_use(&with(
            Some("http://127.0.0.1:18080"),
            Some(18081)
        )));
        assert!(!local_server_in_use(&with(
            Some("http://127.0.0.1:18080"),
            None
        )));
        assert!(!local_server_in_use(&with(
            Some("https://plm.example.org"),
            Some(18080)
        )));
        assert!(!local_server_in_use(&with(None, Some(18080))));
    }

    #[test]
    fn the_policy_names_backend_and_choices() {
        let mut s = Settings {
            server_url: Some("https://plm.example.org".into()),
            ..Settings::default()
        };
        let me = json!({ "username": "lina", "capabilities": { "assistant": true, "local_agents": true } });
        // both offered, no agent set up, nothing picked: the company AI
        let p = policy_of(&me, &s);
        assert!(p.allowed && p.company);
        assert_eq!(p.backend, "company");
        assert_eq!(p.available, ["company", "local"]);
        s.remember_agent_backend("lina", acp::AgentBackend::Local);
        assert_eq!(policy_of(&me, &s).backend, "local");
        // the administrator turns local agents off: the pick no longer counts
        let off = json!({ "username": "lina", "capabilities": { "assistant": true, "local_agents": false } });
        let p = policy_of(&off, &s);
        assert!(!p.allowed && p.message.is_some());
        assert_eq!(p.backend, "company");
        assert_eq!(p.available, ["company"]);
    }
}

/// Uploads local files into a revision the user has checked out: the files
/// of a new item, or of an item created by the folder import. Creo
/// iterations are uploaded under their logical name (`bracket.prt.7` →
/// `bracket.prt`). `folders` (file name → relative folder, from the folder
/// import) gives every file its place in the project group, so the working
/// folder later mirrors the original folder structure.
///
/// For *New* from files (#359): `refuse_clash` lets the server refuse a file
/// another item of the group has at the same place, `refuse_same_name` one
/// whose name another item uses anywhere in the group – checked atomically
/// while storing (409, nothing stored). With `track`, the uploaded files that
/// sit at their place in the working folder are recorded as the base of the
/// revision (`project` = its group), see `workspace::record_uploaded`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn upload_files(
    app: AppHandle,
    state: State<'_, AppState>,
    item: String,
    code: String,
    paths: Vec<PathBuf>,
    comment: Option<String>,
    folders: Option<HashMap<String, String>>,
    project: Option<String>,
    track: Option<bool>,
    refuse_clash: Option<bool>,
    refuse_same_name: Option<bool>,
) -> CmdResult<Value> {
    let api = signed_in_api(&state)?;
    let files = upload_names(&paths)?;
    if files.is_empty() {
        return Ok(Value::Null);
    }
    let folders: serde_json::Map<String, Value> = folders
        .unwrap_or_default()
        .into_iter()
        .map(|(name, folder)| (name, Value::String(layout::folder_for_upload(&folder))))
        .collect();
    let mut fields = vec![
        ("comment", comment.unwrap_or_default()),
        ("folders", Value::Object(folders).to_string()),
    ];
    if refuse_clash == Some(true) {
        fields.push(("refuse_clash", "true".to_string()));
    }
    if refuse_same_name == Some(true) {
        fields.push(("refuse_same_name", "true".to_string()));
    }
    let cancel = new_upload(&state);
    let progress = upload_progress_events(app.clone());
    let transfer = Transfer {
        cancel: &cancel,
        progress: &progress,
    };
    let result = api
        .send_files(
            &format!(
                "/items/{}/revisions/{}/files",
                workspace::enc(&item),
                workspace::enc(&code)
            ),
            &item,
            &code,
            &files,
            &fields,
            &transfer,
        )
        .await?;
    if track == Some(true) {
        // best effort: the upload itself has succeeded
        let root = workspace_root(&app, &state);
        let _ =
            workspace::record_uploaded(&api, &root, project.as_deref(), &item, &code, &files).await;
        // a new file is from TeamCraft now (src/cadlink.rs)
        state.cad_link.files_changed();
    }
    Ok(result)
}

/// The most files *New* takes at once.
const MAX_NEW_ITEM_FILES: usize = 200;

/// Where a file picked for *New* is (#359): in the working folder below a
/// project group folder – then that group and the folder inside it are the
/// item's place, taken from the file instead of typed – or elsewhere.
#[derive(Clone, Debug, Serialize)]
pub struct NewItemPlace {
    pub path: PathBuf,
    /// File name as the server stores it: composed, a Creo iteration under
    /// its logical name.
    pub name: String,
    /// Below `<working folder>/<group>/`.
    pub inside: bool,
    /// The group folder the file is in (its code), when inside.
    pub project: Option<String>,
    /// Folder inside the group (`""` = its top); `""` when outside.
    pub folder: String,
    pub sha256: String,
    pub size: u64,
    /// `ITEM/REV` when the working folder tracks this file already.
    pub tracked: Option<String>,
    /// `ITEM/REV` when the file was added with *Add files…* and is not
    /// checked in yet.
    pub pending: Option<String>,
}

/// For each picked file: where it is, its SHA-256 and whether it belongs to
/// an item already (`state.json`, `added.json`).
#[tauri::command]
pub async fn new_item_places(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<PathBuf>,
) -> CmdResult<Vec<NewItemPlace>> {
    if paths.len() > MAX_NEW_ITEM_FILES {
        return Err(ApiError::local(format!(
            "Choose at most {MAX_NEW_ITEM_FILES} files."
        )));
    }
    let root = workspace_root(&app, &state);
    let known = layout::State::load(&root);
    let added = addfiles::load(&root);
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        let meta = tokio::fs::metadata(&path).await?;
        if !meta.is_file() {
            return Err(ApiError::local(format!(
                "{} is not a file.",
                path.display()
            )));
        }
        let disk = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
            ApiError::local(format!("{} has no usable file name.", path.display()))
        })?;
        let (logical, _) = workspace::logical_name(disk);
        let name = layout::nfc(logical);
        let rel = layout::rel_below(&root, &path);
        let (inside, project, folder) = match rel.as_deref() {
            Some(rel) => {
                let parts: Vec<&str> = rel.split('/').collect();
                if parts.len() >= 2 && !parts[0].starts_with('.') {
                    let folder = parts[1..parts.len() - 1]
                        .iter()
                        .copied()
                        .map(layout::nfc)
                        .collect::<Vec<_>>()
                        .join("/");
                    (true, Some(layout::nfc(parts[0])), folder)
                } else {
                    (false, None, String::new())
                }
            }
            None => (false, None, String::new()),
        };
        let key = rel.as_deref().map(layout::key_of);
        let tracked = key
            .as_ref()
            .and_then(|k| known.files.get(k))
            .map(|e| format!("{}/{}", e.item, e.revision));
        let pending = key.as_ref().and_then(|k| {
            added
                .iter()
                .find(|p| layout::key_of(&p.rel) == *k)
                .map(|p| format!("{}/{}", p.item, p.revision))
        });
        out.push(NewItemPlace {
            sha256: workspace::sha256_of(&path).await?,
            size: meta.len(),
            path,
            name,
            inside,
            project,
            folder,
            tracked,
            pending,
        });
    }
    Ok(out)
}

/// Copies files picked from outside the working folder into
/// `<working folder>/<project>/<folder>/` for *New* (#359): the originals are
/// never moved or changed. Nothing is copied when a target exists already –
/// no file in the working folder is ever overwritten. Returns the copies.
#[tauri::command]
pub async fn new_item_copy(
    app: AppHandle,
    state: State<'_, AppState>,
    project: String,
    folder: String,
    paths: Vec<PathBuf>,
) -> CmdResult<Vec<PathBuf>> {
    let group = project.trim();
    if group.is_empty() {
        return Err(ApiError::local("Choose a project group."));
    }
    if paths.len() > MAX_NEW_ITEM_FILES {
        return Err(ApiError::local(format!(
            "Choose at most {MAX_NEW_ITEM_FILES} files."
        )));
    }
    let root = workspace_root(&app, &state);
    let folder = layout::folder_for_upload(&folder);
    // plan everything first: refuse before a single byte is copied
    let mut plan: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(paths.len());
    for src in paths {
        let disk = src.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
            ApiError::local(format!("{} has no usable file name.", src.display()))
        })?;
        // picked or dropped from the file manager (#418): regular files only
        if !addfiles::is_regular_file(&src) {
            return Err(ApiError::local(format!(
                "{disk} is not a file – nothing was copied."
            )));
        }
        let rel = layout::local_rel(Some(group), &folder, &layout::nfc(disk));
        let dst = layout::join_rel(&root, &rel);
        if dst == src {
            plan.push((src, dst));
            continue;
        }
        if tokio::fs::try_exists(&dst).await? {
            return Err(ApiError::local(format!(
                "{rel} exists in the working folder already – nothing was copied. \
                 Choose that file instead, or rename the new one."
            )));
        }
        if plan.iter().any(|(_, d)| {
            layout::key_of(&d.to_string_lossy()) == layout::key_of(&dst.to_string_lossy())
        }) {
            return Err(ApiError::local(format!(
                "Two of the chosen files would both become {rel} – nothing was copied."
            )));
        }
        plan.push((src, dst));
    }
    let mut copied: Vec<PathBuf> = Vec::new();
    for (src, dst) in &plan {
        if src == dst {
            continue;
        }
        let step = async {
            if let Some(parent) = dst.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::copy(src, dst).await?;
            // the new item is checked out to the user: its files are writable
            workspace::set_read_only(dst, false)?;
            Ok::<_, std::io::Error>(())
        };
        if let Err(e) = step.await {
            // leave nothing half done behind
            for done in &copied {
                let _ = tokio::fs::remove_file(done).await;
            }
            let _ = tokio::fs::remove_file(dst).await;
            return Err(ApiError::local(format!(
                "{} could not be copied: {e}",
                src.display()
            )));
        }
        copied.push(dst.clone());
    }
    Ok(plan.into_iter().map(|(_, dst)| dst).collect())
}

/// Largest attachment of a change request (the server enforces the same).
const MAX_REQUEST_ATTACHMENT: u64 = 10 * 1024 * 1024;

/// Attaches a screenshot, mark-up or PDF (chosen in the native file dialog)
/// to a change request. The server accepts images and PDF only, decided by
/// the content.
#[tauri::command]
pub async fn upload_request_attachment(
    state: State<'_, AppState>,
    number: String,
    path: PathBuf,
) -> CmdResult<Value> {
    let api = signed_in_api(&state)?;
    let size = tokio::fs::metadata(&path).await?.len();
    if size > MAX_REQUEST_ATTACHMENT {
        return Err(ApiError::local(format!(
            "{} is larger than 10 MiB.",
            path.display()
        )));
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| ApiError::local(format!("{} has no usable file name.", path.display())))?
        .to_string();
    api.multipart(
        &format!("/change-requests/{}/attachments", workspace::enc(&number)),
        &[(name, path.clone())],
        &[],
    )
    .await
}

/// *Import BOM…*: asks for the BOM table or STEP assembly with the native
/// open dialog (from Rust, so the web view never chooses paths itself).
/// `None` = cancelled.
#[tauri::command]
pub async fn pick_bom_file(app: AppHandle) -> CmdResult<Option<PathBuf>> {
    use tauri_plugin_dialog::DialogExt;
    tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("BOM to import")
            .add_filter(
                "BOM tables, STEP assemblies and SolidCraft designs",
                bomimport::EXTENSIONS,
            )
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| ApiError::local(format!("The file dialog failed: {e}")))
}

/// *Import BOM…*: sends the chosen file to the server's BOM import – with
/// `dry_run` for the preview (the plan), then for real.
#[tauri::command]
pub async fn import_bom(
    state: State<'_, AppState>,
    path: PathBuf,
    request: bomimport::Request,
    dry_run: bool,
) -> CmdResult<Value> {
    let api = signed_in_api(&state)?;
    let result = bomimport::send(&api, &path, &request, dry_run).await?;
    if !dry_run {
        // usage statistics (#383): the import itself, never the preview
        usage(&state, |u| u.count("import_bom"));
    }
    Ok(result)
}

/// `(name on the server, local path)` for every path.
fn upload_names(paths: &[PathBuf]) -> CmdResult<Vec<(String, PathBuf)>> {
    paths
        .iter()
        .map(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
                ApiError::local(format!("{} has no usable file name.", path.display()))
            })?;
            let (logical, _) = workspace::logical_name(name);
            Ok((logical.to_string(), path.clone()))
        })
        .collect()
}

#[cfg(test)]
mod upload_tests {
    use super::*;

    #[test]
    fn upload_names_drop_creo_iterations() {
        let names = upload_names(&[
            PathBuf::from("/cad/frame.asm.12"),
            PathBuf::from("/cad/Bracket.ipt"),
        ])
        .unwrap();
        assert_eq!(names[0].0, "frame.asm");
        assert_eq!(names[1].0, "Bracket.ipt");
    }
}

/// The CAD programs on this computer that can export STEP for the 3D
/// preview (Windows: Inventor, Solid Edge; elsewhere none).
#[tauri::command]
pub async fn cad_programs() -> Vec<cadexport::CadProgram> {
    tokio::task::spawn_blocking(cadexport::available)
        .await
        .unwrap_or_default()
}

/// Exports a workspace file of a revision to STEP with the local Inventor or
/// Solid Edge; the STEP file lands next to it (and is checked in with it).
/// Returns the name of the STEP file.
#[tauri::command]
pub async fn cad_export_step(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
    file: String,
) -> CmdResult<String> {
    if file.contains(['/', '\\']) || file == ".." || file.is_empty() {
        return Err(ApiError::local(format!("'{file}' is not a file name.")));
    }
    let api = signed_in_api(&state)?;
    let (_, found) = workspace::locate(
        &api,
        &workspace_root(&app, &state),
        project.as_deref(),
        &item,
        &code,
        &file,
    )
    .await?;
    let Some(input) = found.filter(|p| p.is_file()) else {
        return Err(ApiError::local(format!(
            "{file} is not in the working folder – check out or use “Get files” first."
        )));
    };
    let program = cadexport::program_for(&input);
    let output = tokio::task::spawn_blocking(move || cadexport::export_step(&input))
        .await
        .map_err(|e| ApiError::local(format!("The export stopped: {e}")))?
        .map_err(ApiError::local)?;
    // usage statistics (#383): which program exported, never the file
    let name = match program {
        Some(cadexport::CadProgram::Inventor) => "inventor",
        Some(cadexport::CadProgram::SolidEdge) => "solid-edge",
        Some(cadexport::CadProgram::SolidCraft) => "solidcraft",
        None => "",
    };
    usage(&state, |u| u.count_export(name));
    Ok(output
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string())
}

/// *Skip the export* in the check-in dialog (#342): stops the running STEP
/// export; the check-in goes on without it.
#[tauri::command]
pub fn cad_export_cancel() {
    cadexport::cancel();
}

/// Writes the item number, revision and name (and TeamCraft's ids) into the
/// properties of a SolidCraft design of my check-out, with SolidCraft's
/// command-line tool (#369). Refused for a design that is read-only or open
/// in SolidCraft.
#[tauri::command]
pub async fn solidcraft_write_item_data(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
    file: String,
    data: scprops::ItemData,
) -> CmdResult<()> {
    if file.contains(['/', '\\']) || file == ".." || file.is_empty() {
        return Err(ApiError::local(format!("'{file}' is not a file name.")));
    }
    let api = signed_in_api(&state)?;
    let (_, found) = workspace::locate(
        &api,
        &workspace_root(&app, &state),
        project.as_deref(),
        &item,
        &code,
        &file,
    )
    .await?;
    let Some(design) = found.filter(|p| p.is_file()) else {
        return Err(ApiError::local(format!(
            "{file} is not in the working folder – check out or use “Get files” first."
        )));
    };
    let server = api.base.clone();
    tokio::task::spawn_blocking(move || scprops::write(&design, &data, &server))
        .await
        .map_err(|e| ApiError::local(format!("SolidCraft stopped: {e}")))?
        .map_err(ApiError::local)
}

/// The CAD programs found on this computer (for *Check out and open*).
#[tauri::command]
pub async fn cad_installed() -> Vec<cadlaunch::Installed> {
    tokio::task::spawn_blocking(|| cadlaunch::installed().to_vec())
        .await
        .unwrap_or_default()
}

/// Which program would open a file (shown next to *Check out and open*).
#[tauri::command]
pub async fn cad_open_plan(wish: cadlaunch::Wish) -> cadlaunch::OpenPlan {
    tokio::task::spawn_blocking(move || cadlaunch::plan(cadlaunch::installed(), &wish))
        .await
        .unwrap_or_else(|_| cadlaunch::plan(&[], &cadlaunch::Wish::default()))
}

/// The TeamCraft add-in for Inventor on this computer (*Settings → CAD
/// add-ins*, src/cadaddin.rs).
#[tauri::command]
pub async fn cad_addin_status(app: AppHandle) -> CmdResult<cadaddin::Status> {
    blocking(app, "Reading the CAD add-ins", |app, _| {
        Ok(addin_status(app))
    })
    .await
}

/// Installs (or updates) or removes the add-in; answers with the new status.
#[tauri::command]
pub async fn cad_addin_apply(
    app: AppHandle,
    action: cadaddin::Action,
) -> CmdResult<cadaddin::Status> {
    blocking(app, "Changing the CAD add-in", move |app, _| {
        let target = cadaddin::plugin_dir()
            .ok_or_else(|| ApiError::local("The Inventor add-in exists only on Windows."))?;
        let inventors = cadaddin::inventors(cadlaunch::installed());
        let turned_off = !policy::current().cad_link();
        let running = cadaddin::inventor_running();
        let required = policy::current().cad_addins_required();
        if let Some(why) = cadaddin::required_refusal(action, required)
            .or_else(|| cadaddin::refusal(action, turned_off, running, &inventors))
        {
            return Err(ApiError::local(why));
        }
        match action {
            cadaddin::Action::Install => {
                let bundle = addin_bundle(app)
                    .ok_or_else(|| ApiError::local("The app's resource folder was not found."))?;
                cadaddin::install(&bundle, &target).map_err(ApiError::local)?;
            }
            cadaddin::Action::Remove => {
                cadaddin::remove(&target).map_err(ApiError::local)?;
            }
        }
        Ok(addin_status(app))
    })
    .await
}

fn addin_bundle(app: &AppHandle) -> Option<PathBuf> {
    let resources = app.path().resource_dir().ok()?;
    Some(resources.join(cadaddin::BUNDLE_DIR))
}

fn addin_status(app: &AppHandle) -> cadaddin::Status {
    let mut status = cadaddin::status(
        addin_bundle(app).as_deref(),
        cadaddin::plugin_dir().as_deref(),
        cadlaunch::installed(),
        !policy::current().cad_link(),
    );
    status.required = policy::current().cad_addins_required();
    status
}

/// The policy `CadAddinsRequired`: the add-in is installed or updated in the
/// background at the start of the app. A failure is logged; the next start
/// tries again.
pub fn keep_required_cad_addin(app: AppHandle) {
    if !policy::current().cad_addins_required() {
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let (Some(bundle), Some(target)) = (addin_bundle(&app), cadaddin::plugin_dir()) else {
            return;
        };
        let inventors = cadaddin::inventors(cadlaunch::installed());
        let running = cadaddin::inventor_running();
        if let Err(e) = cadaddin::keep_installed(&bundle, &target, &inventors, running) {
            eprintln!("CAD add-in not installed although required: {e}");
        }
    });
}

/// Opens a workspace file of a revision with the CAD program chosen for it
/// (the project group's default, else the newest installed program that
/// fits the file, else the operating system's default application).
/// An Inventor that already runs with the working folder's project (#350),
/// or a SOLIDWORKS that already runs (#557), opens it as a new window.
/// `choice`: the model state and design view of an Inventor assembly (#656).
/// Returns how it was opened.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn workspace_open_cad(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
    file: String,
    wish: cadlaunch::Wish,
    choice: Option<cadlink::OpenChoice>,
) -> CmdResult<cadlaunch::OpenPlan> {
    usage(&state, |u| u.count("open_cad"));
    let api = signed_in_api(&state)?;
    let root = workspace_root(&app, &state);
    let (_, found) =
        workspace::locate(&api, &root, project.as_deref(), &item, &code, &file).await?;
    let Some(path) = found.filter(|p| p.is_file()) else {
        return Err(ApiError::local(format!(
            "{file} is not in the working folder – check out or use “Get files” first."
        )));
    };
    // before any way to a CAD program: a script given to one would run (#659)
    refuse_programs(&path)?;
    // a group that pins no version lets any running installation open it (#483)
    let any_version = !wish.pins_version();
    let mut plan =
        tokio::task::spawn_blocking(move || cadlaunch::plan(cadlaunch::installed(), &wish))
            .await
            .map_err(|e| ApiError::local(format!("The program could not be chosen: {e}")))?;
    // #607: *Check out and open* gets an item and what it uses, not the
    // group's Inventor project file – without it Inventor would open the file
    // with whatever project it has. Get it first; a failure is only a note.
    let mut got_project = String::new();
    if let (Some(program), Some(code)) = (plan.program.as_ref(), project.as_deref()) {
        let projects = cadlaunch::runner(&program.family).is_some_and(|r| r.projects);
        if projects && !cadlaunch::has_project_file(&path, &root) {
            got_project = match workspace::get_project_file(&api, &root, code, &path).await {
                Ok(Some(name)) => format!("Got the group's Inventor project file {name}."),
                Ok(None) => String::new(),
                Err(e) => format!("The group's Inventor project file could not be got: {e}."),
            };
        }
    }
    // #656: the chosen model state and design view of an Inventor assembly go
    // through the add-in of a running Inventor (src/cadlink.rs); without one
    // the file opens as always, and the note says what the choice needs
    if let (Some(program), Some(choice)) = (plan.program.as_ref(), choice.as_ref()) {
        let hub = &state.cad_link;
        let chosen = cadlink::open_chosen(hub, program, any_version, &path, &root, choice).await;
        match chosen {
            cadlink::Chosen::Taken {
                other,
                note,
                pending,
            } => {
                plan.reused_by(other);
                plan.pending = pending;
                plan.note = cadlaunch::join_notes(&got_project, &note);
                return Ok(plan);
            }
            cadlink::Chosen::Failed(why) => return Err(ApiError::local(why)),
            cadlink::Chosen::Without(note) => {
                got_project = cadlaunch::join_notes(&got_project, &note);
            }
        }
    }
    let with_project_note = |note: String| cadlaunch::join_notes(&got_project, &note);
    if let Some(program) = plan.program.clone() {
        // an Inventor that already runs with this working folder's project
        // (#350), or a running SOLIDWORKS (#557), opens the file as a new
        // window instead of a second instance
        let (asked, file_path) = (program.clone(), path.clone());
        // the running instance answers before it opens the file: a failure
        // after that comes later, as an event the UI shows (#483)
        let report = {
            let (events, name, label) = (app.clone(), file.clone(), program.label.clone());
            move || {
                let (events, name, label) = (events.clone(), name.clone(), label.clone());
                move |reason: String| {
                    let _ = events.emit(
                        "cad-open-failed",
                        json!({ "file": name, "program": label, "reason": reason }),
                    );
                }
            }
        };
        let failed = report();
        let running_root = root.clone();
        let reuse = tokio::task::spawn_blocking(move || {
            cadlaunch::open_in_running(&asked, &file_path, &running_root, any_version, failed)
        })
        .await
        .unwrap_or(cadlaunch::Reuse::NewInstance(String::new()));
        match reuse {
            // no Inventor runs: start it with the working folder's project
            // and open the file once it is ready – `Inventor.exe <file>`
            // would take whatever project was active last
            cadlaunch::Reuse::StartWithProject(ipj) => {
                match cadlaunch::start_with_project(&program, &path, &ipj, report()) {
                    Ok(()) => {
                        plan.note = with_project_note(cadlaunch::start_note(&ipj));
                        return Ok(plan);
                    }
                    Err(e) => {
                        plan.note = with_project_note(format!(
                            "{e} – started without choosing the project."
                        ))
                    }
                }
            }
            cadlaunch::Reuse::Opened(other) => {
                plan.reused_by(other);
                plan.note = with_project_note(String::new());
                return Ok(plan);
            }
            // #607: switched to the working folder's project, then opened
            cadlaunch::Reuse::Switched { other, note } => {
                plan.reused_by(other);
                plan.note = with_project_note(note);
                return Ok(plan);
            }
            // #607: another project with files open – opening it in a second
            // Inventor would use that same project, so it is not opened
            cadlaunch::Reuse::Refused(message) => {
                return Err(ApiError::local(with_project_note(message)));
            }
            cadlaunch::Reuse::NewInstance(note) => plan.note = with_project_note(note),
        }
        match cadlaunch::launch(&program, &path) {
            Ok(()) => return Ok(plan),
            Err(e) => {
                // the system's program as a last resort
                plan.reason = format!("{e} – opened with the default application instead.");
                plan.label = "Default app".into();
                plan.program = None;
                plan.fallback = true;
            }
        }
    }
    open_file(app, path).await?;
    Ok(plan)
}

/// Scans a CAD folder for the import wizard (nothing is uploaded).
#[tauri::command]
pub async fn scan_folder(path: PathBuf) -> CmdResult<folderimport::Scan> {
    tokio::task::spawn_blocking(move || folderimport::scan(&path))
        .await
        .map_err(|e| ApiError::local(format!("The scan stopped: {e}")))?
        .map_err(ApiError::local)
}

// ---------------------------------------------------------------- ACP agents

/// The agent session the desktop runs (at most one).
pub struct RunningAgent {
    /// Number of the session; its events carry it.
    pub session: u64,
    /// Name of the agent in the settings.
    pub name: String,
    pub agent: Arc<acp::Session>,
}

/// Events of an agent session go to the window as `agent` events.
struct AgentSink {
    app: AppHandle,
    session: u64,
}

impl acp::Sink for AgentSink {
    fn emit(&self, event: acp::Event) {
        let _ = self.app.emit(
            "agent",
            acp::Envelope {
                session: self.session,
                event,
            },
        );
    }
}

/// An agent as the settings dialog edits it: the arguments as one line.
#[derive(Serialize, Deserialize)]
pub struct AgentEntry {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: String,
}

#[derive(Serialize)]
pub struct AgentProfiles {
    pub agents: Vec<AgentEntry>,
    pub selected: Option<String>,
    /// Ask before read-only TeamCraft tools too (default: allowed once
    /// without a prompt).
    pub ask_read_only: bool,
}

/// Arguments as one line again (quoted where they contain spaces).
fn join_args(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if a.is_empty() || a.chars().any(char::is_whitespace) {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn profiles_of(s: &Settings) -> AgentProfiles {
    AgentProfiles {
        agents: s
            .agents
            .iter()
            .map(|a| AgentEntry {
                name: a.name.clone(),
                command: a.command.clone(),
                args: join_args(&a.args),
            })
            .collect(),
        selected: s.agent.clone(),
        ask_read_only: s.agent_ask_read_only,
    }
}

/// The configured agents (Settings → Agents).
#[tauri::command]
pub async fn agent_profiles(app: AppHandle) -> CmdResult<AgentProfiles> {
    blocking(app, "Reading the agents", |_, state| {
        Ok(profiles_of(&snapshot(state)))
    })
    .await
}

/// Most agents the settings hold.
const MAX_AGENTS: usize = 20;

fn parse_profiles(agents: Vec<AgentEntry>) -> Result<Vec<acp::AgentProfile>, String> {
    if agents.len() > MAX_AGENTS {
        return Err(format!("At most {MAX_AGENTS} agents."));
    }
    let mut profiles: Vec<acp::AgentProfile> = Vec::new();
    for a in agents {
        let profile = acp::AgentProfile {
            name: a.name.trim().to_string(),
            command: a.command.trim().to_string(),
            args: acp::split_args(&a.args),
        };
        profile.validate()?;
        if profiles.iter().any(|p| p.name == profile.name) {
            return Err(format!("Two agents are called “{}”.", profile.name));
        }
        profiles.push(profile);
    }
    Ok(profiles)
}

/// The agents of `wanted` that start something the settings do not start yet.
fn new_programs<'a>(
    saved: &[acp::AgentProfile],
    wanted: &'a [acp::AgentProfile],
) -> Vec<&'a acp::AgentProfile> {
    wanted
        .iter()
        .filter(|w| {
            !saved
                .iter()
                .any(|s| s.command == w.command && s.args == w.args)
        })
        .collect()
}

/// Asks in a dialog of the system before a new program can be started as an
/// agent: the web view alone must not decide what runs on this computer.
async fn confirm_programs(app: &AppHandle, programs: &[&acp::AgentProfile]) -> CmdResult<bool> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let list = programs
        .iter()
        .map(|p| format!("{}: {} {}", p.name, p.command, join_args(&p.args)))
        .collect::<Vec<_>>()
        .join("\n");
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        app.dialog()
            .message(format!(
                "TeamCraft will be able to start this program on your computer, with your rights:\n\n{list}\n\nOnly continue if you entered it yourself."
            ))
            .title("Local agent")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Save".into(),
                "Cancel".into(),
            ))
            .blocking_show()
    })
    .await
    .map_err(|e| ApiError::local(format!("The confirmation failed: {e}")))
}

#[tauri::command]
pub async fn set_agent_profiles(
    app: AppHandle,
    state: State<'_, AppState>,
    agents: Vec<AgentEntry>,
    ask_read_only: Option<bool>,
) -> CmdResult<AgentProfiles> {
    let profiles = parse_profiles(agents).map_err(ApiError::local)?;
    let saved = snapshot(&state).agents;
    let programs = new_programs(&saved, &profiles);
    if !programs.is_empty() && !confirm_programs(&app, &programs).await? {
        return Err(ApiError::local("Nothing was saved."));
    }
    // asking more takes effect at once, even if saving fails
    if ask_read_only == Some(true) {
        set_running_ask_read_only(&state, true);
    }
    let s = update_settings(&state, |s| {
        if let Some(ask) = ask_read_only {
            s.agent_ask_read_only = ask;
        }
        if !s
            .agent
            .as_ref()
            .is_some_and(|name| profiles.iter().any(|p| &p.name == name))
        {
            s.agent = profiles.first().map(|p| p.name.clone());
        }
        s.agents = profiles;
    })?;
    // a running agent follows the saved setting
    set_running_ask_read_only(&state, s.agent_ask_read_only);
    Ok(profiles_of(&s))
}

fn set_running_ask_read_only(state: &State<'_, AppState>, ask: bool) {
    if let Some(running) = state.agent.lock().expect("agent lock").as_ref() {
        running.agent.set_ask_read_only(ask);
    }
}

/// The read-only tools of TeamCraft's MCP server by its own `tools/list`
/// (`annotations.readOnlyHint`), asked with the signed-in user's token – the
/// list the agent session about to start uses. `None` when the server does
/// not answer with a list (old server, refusal, network error): then every
/// tool call asks, as before.
async fn read_only_tools(api: &Api) -> Option<crate::autoallow::ReadOnlyTools> {
    let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let answer = api.json(Method::POST, "/mcp", Some(&list)).await.ok()?;
    crate::autoallow::ReadOnlyTools::from_tools_list(&answer)
}

#[derive(Serialize)]
pub struct AgentState {
    pub session: u64,
    pub name: String,
    pub info: acp::AgentInfo,
    /// A prompt turn is running.
    pub busy: bool,
    /// The models the agent offers, if it offers a choice.
    pub models: Option<acp::Models>,
}

fn describe(running: &RunningAgent) -> AgentState {
    AgentState {
        session: running.session,
        name: running.name.clone(),
        info: running.agent.info.clone(),
        busy: running.agent.busy(),
        models: running.agent.models(),
    }
}

fn current_agent(state: &State<'_, AppState>) -> CmdResult<Arc<acp::Session>> {
    state
        .agent
        .lock()
        .expect("agent lock")
        .as_ref()
        .map(|r| r.agent.clone())
        .ok_or_else(|| ApiError::local("No agent is running – start one first."))
}

fn stop_agent(state: &State<'_, AppState>) {
    let running = state.agent.lock().expect("agent lock").take();
    if let Some(running) = running {
        running.agent.stop();
    }
}

/// The running agent session, if any (after a reload of the window).
#[tauri::command]
pub fn agent_status(state: State<'_, AppState>) -> Option<AgentState> {
    state
        .agent
        .lock()
        .expect("agent lock")
        .as_ref()
        .map(describe)
}

/// What the Agent view may use: the server's policy and the user's pick.
#[derive(Serialize)]
pub struct AgentPolicy {
    /// The server lets this user run local agents.
    pub allowed: bool,
    /// The server runs its assistant – the company AI.
    pub company: bool,
    /// The Agent view's backend: `company`, `local` or `off` (no AI).
    pub backend: &'static str,
    /// The backends the user may switch between (company first).
    pub available: Vec<&'static str>,
    /// Why local agents are not allowed, naming the administrator setting.
    pub message: Option<String>,
}

fn policy_of(me: &Value, s: &Settings) -> AgentPolicy {
    let gate = acp::local_agents_gate(me);
    let user = me["username"].as_str().unwrap_or_default();
    let (backend, available) =
        acp::choose_backend(me, !s.agents.is_empty(), s.stored_agent_backend(user));
    AgentPolicy {
        allowed: gate.is_ok(),
        company: acp::company_ai(me),
        backend: backend.as_str(),
        available: available.iter().map(|b| b.as_str()).collect(),
        message: gate.err(),
    }
}

/// May the user pick `wanted`? Only a backend the policy offers.
fn check_backend(wanted: acp::AgentBackend, available: &[acp::AgentBackend]) -> Result<(), String> {
    if available.contains(&wanted) {
        return Ok(());
    }
    Err(match wanted {
        acp::AgentBackend::Local => acp::LOCAL_AGENTS_OFF.to_string(),
        _ => "This TeamCraft server has no company AI configured.".to_string(),
    })
}

/// Asks the server what the Agent view may use – local agents
/// (`TEAMCRAFT_LOCAL_AGENTS`) and the company AI (the server's assistant) –
/// and ends a running agent when local agents are off. The user interface
/// calls it after sign-in, when the Agent view opens and every minute; with
/// local agents off the Agent view runs on the company AI, or shows a notice
/// without one. `agent_start`, `agent_prompt` and an allowing
/// `agent_permission` check again.
#[tauri::command]
pub async fn agent_policy(state: State<'_, AppState>) -> CmdResult<AgentPolicy> {
    let api = signed_in_api(&state)?;
    let me = api.json(Method::GET, "/me", None).await?;
    if acp::local_agents_gate(&me).is_err() {
        stop_agent(&state);
    }
    Ok(policy_of(&me, &snapshot(&state)))
}

/// Asks the server again whether local agents are allowed, before a running
/// agent gets a message or a permission: an administrator who turned them
/// off while the app was open ends the agent here, not only at the next
/// sign-in (the user interface also asks every minute, agent_policy).
async fn ensure_local_agents(state: &State<'_, AppState>) -> CmdResult<()> {
    let api = signed_in_api(state)?;
    let me = api.json(Method::GET, "/me", None).await?;
    acp::local_agents_gate(&me).map_err(|message| {
        stop_agent(state);
        ApiError::local(message)
    })
}

/// The user switches the Agent view between the company AI and the local
/// agent; remembered per server and user. The server is asked again, so a
/// backend the policy does not offer (any more) is refused.
#[tauri::command]
pub async fn set_agent_backend(
    state: State<'_, AppState>,
    backend: String,
) -> CmdResult<AgentPolicy> {
    let wanted = acp::AgentBackend::parse(&backend)
        .ok_or_else(|| ApiError::local(format!("Unknown agent backend “{backend}”.")))?;
    let api = signed_in_api(&state)?;
    let me = api.json(Method::GET, "/me", None).await?;
    let has_agents = !snapshot(&state).agents.is_empty();
    let (_, available) = acp::choose_backend(&me, has_agents, None);
    check_backend(wanted, &available).map_err(ApiError::local)?;
    let user = me["username"].as_str().unwrap_or_default().to_string();
    let s = update_settings(&state, |s| s.remember_agent_backend(&user, wanted))?;
    Ok(policy_of(&me, &s))
}

/// Starts a configured agent in the workspace folder and opens a session
/// with TeamCraft's MCP server (the desktop's token, so the user's rights).
#[tauri::command]
pub async fn agent_start(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> CmdResult<AgentState> {
    let api = signed_in_api(&state)?;
    // the server's administrator may have turned local agents off: asked
    // fresh at every start, so a changed setting needs no restart of the app
    let me = api.json(Method::GET, "/me", None).await?;
    acp::local_agents_gate(&me).map_err(ApiError::local)?;
    let profile = snapshot(&state)
        .agents
        .into_iter()
        .find(|a| a.name == name)
        .ok_or_else(|| ApiError::local(format!("There is no agent “{name}” in the settings.")))?;
    stop_agent(&state);
    let root = workspace_root(&app, &state);
    std::fs::create_dir_all(&root)?;
    let session = state.agent_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let sink = Arc::new(AgentSink {
        app: app.clone(),
        session,
    });
    let ask_read_only = snapshot(&state).agent_ask_read_only;
    // fetched per session: it holds one server and one user's token, and a
    // new sign-in ends the agent (also fetched while the setting asks, so
    // turning it off applies to the running agent)
    let read_only_tools = if api.token.is_some() {
        read_only_tools(&api).await
    } else {
        None
    };
    let opts = acp::Options {
        read_only_tools,
        ask_read_only,
        cwd: root,
        mcp: api.token.clone().map(|token| acp::McpServer {
            url: format!("{}/api/v1/mcp", api.base),
            token,
        }),
        client_version: env!("CARGO_PKG_VERSION").to_string(),
        stderr: acp::Tail::default(),
    };
    let agent = Arc::new(
        acp::spawn(&profile, sink, opts)
            .await
            .map_err(ApiError::local)?,
    );
    if state.agent_seq.load(Ordering::SeqCst) != session {
        agent.stop();
        return Err(ApiError::local("Another agent was started meanwhile."));
    }
    // the model picked last for this agent, if it still offers it
    let remembered = snapshot(&state).agent_models.get(&name).cloned();
    if let (Some(model), Some(models)) = (remembered, agent.models()) {
        let offered = models.options.iter().any(|o| o.id == model);
        if offered && models.current.as_deref() != Some(model.as_str()) {
            // a failure keeps the agent's default; the picker shows which
            let _ = agent.set_model(&model).await;
        }
    }
    let _ = remember_settings(&state, |s| s.agent = Some(name.clone()));
    let running = RunningAgent {
        session,
        name,
        agent,
    };
    let described = describe(&running);
    let old = state.agent.lock().expect("agent lock").replace(running);
    if let Some(old) = old {
        old.agent.stop();
    }
    Ok(described)
}

/// Sends a message (with what the user is looking at) and waits for the end
/// of the turn; the answer streams as `agent` events. Returns the stop reason.
#[tauri::command]
pub async fn agent_prompt(
    state: State<'_, AppState>,
    text: String,
    context: Option<acp::PromptContext>,
) -> CmdResult<String> {
    let agent = current_agent(&state)?;
    ensure_local_agents(&state).await?;
    agent
        .prompt(&text, &context.unwrap_or_default())
        .await
        .map_err(ApiError::local)
}

/// The user's answer to a permission request: allow once or reject. The
/// request is named by its session and key – keys restart with every
/// session, so a card of an ended session must not answer a new request.
#[tauri::command]
pub async fn agent_permission(
    state: State<'_, AppState>,
    session: u64,
    key: u64,
    allow: bool,
) -> CmdResult<()> {
    let agent = state
        .agent
        .lock()
        .expect("agent lock")
        .as_ref()
        .filter(|r| r.session == session)
        .map(|r| r.agent.clone())
        .ok_or_else(|| ApiError::local("This request is no longer open."))?;
    if allow {
        ensure_local_agents(&state).await?;
    }
    agent
        .answer_permission(key, allow)
        .await
        .map_err(ApiError::local)
}

/// Switches the agent to one of the models it offers and remembers the pick
/// for its next start. Named by session, like permission answers.
#[tauri::command]
pub async fn agent_set_model(
    state: State<'_, AppState>,
    session: u64,
    model: String,
) -> CmdResult<acp::Models> {
    let (name, agent) = state
        .agent
        .lock()
        .expect("agent lock")
        .as_ref()
        .filter(|r| r.session == session)
        .map(|r| (r.name.clone(), r.agent.clone()))
        .ok_or_else(|| ApiError::local("This agent is no longer running."))?;
    let models = agent.set_model(&model).await.map_err(ApiError::local)?;
    let _ = remember_settings(&state, |s| {
        s.agent_models.insert(name, model);
    });
    Ok(models)
}

/// Stops the running turn of the agent.
#[tauri::command]
pub async fn agent_cancel(state: State<'_, AppState>) -> CmdResult<()> {
    let agent = current_agent(&state)?;
    agent.cancel().await.map_err(ApiError::local)
}

/// Ends the agent process.
#[tauri::command]
pub fn agent_stop(state: State<'_, AppState>) {
    stop_agent(&state);
}

#[cfg(test)]
mod agent_tests {
    use super::*;

    #[test]
    fn agent_entries_round_trip() {
        let profiles = parse_profiles(vec![
            AgentEntry {
                name: " Claude Code ".into(),
                command: "npx".into(),
                args: "-y @zed-industries/claude-code-acp".into(),
            },
            AgentEntry {
                name: "Gemini".into(),
                command: "gemini".into(),
                args: "--experimental-acp --x \"a b\"".into(),
            },
        ])
        .unwrap();
        assert_eq!(profiles[0].name, "Claude Code");
        assert_eq!(
            profiles[0].args,
            vec!["-y", "@zed-industries/claude-code-acp"]
        );
        assert_eq!(
            join_args(&profiles[1].args),
            "--experimental-acp --x \"a b\""
        );
        let twice = vec![
            AgentEntry {
                name: "A".into(),
                command: "a".into(),
                args: String::new(),
            },
            AgentEntry {
                name: "A".into(),
                command: "b".into(),
                args: String::new(),
            },
        ];
        assert!(parse_profiles(twice).is_err());
    }

    /// A program is confirmed once: a renamed agent asks nothing, another
    /// program or other arguments do.
    #[test]
    fn only_new_agent_commands_are_confirmed() {
        let agent = |name: &str, command: &str, args: &[&str]| acp::AgentProfile {
            name: name.into(),
            command: command.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
        };
        let saved = [agent("A", "npx", &["one"])];
        assert!(new_programs(&saved, &[agent("Renamed", "npx", &["one"])]).is_empty());
        for changed in [agent("A", "sh", &["one"]), agent("A", "npx", &["two"])] {
            assert_eq!(new_programs(&saved, &[changed]).len(), 1);
        }
    }
}

/// *Add files…*: asks for the files to add with the native open dialog
/// (several at once). Empty = cancelled.
#[tauri::command]
pub async fn pick_files(app: AppHandle) -> CmdResult<Vec<PathBuf>> {
    use tauri_plugin_dialog::DialogExt;
    tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Files to add")
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| p.into_path().ok())
            .collect()
    })
    .await
    .map_err(|e| ApiError::local(format!("The file dialog failed: {e}")))
}

/// Files dropped on the window from the file manager (#418): the regular
/// files among the dropped paths and how many entries (folders, anything
/// that is not a regular file) were left out. The paths then take the same
/// way as picked ones – *New* or *Add files…* with all their checks.
#[derive(Serialize)]
pub struct DroppedFiles {
    pub files: Vec<PathBuf>,
    pub skipped: usize,
}

#[tauri::command]
pub async fn dropped_files(paths: Vec<PathBuf>) -> CmdResult<DroppedFiles> {
    tokio::task::spawn_blocking(move || {
        let (files, skipped) = addfiles::split_dropped(&paths);
        DroppedFiles { files, skipped }
    })
    .await
    .map_err(|e| ApiError::local(format!("The dropped files could not be read: {e}")))
}

/// *Add files…*: what copying `paths` into the working folder would do
/// (which names become new versions or replace a local file).
#[tauri::command]
pub async fn workspace_add_plan(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
    paths: Vec<PathBuf>,
    subfolder: String,
) -> CmdResult<Vec<addfiles::PlanItem>> {
    let api = signed_in_api(&state)?;
    let rev = workspace::revision_files(&api, project.as_deref(), &item, &code).await?;
    addfiles::plan(
        &workspace_root(&app, &state),
        project.as_deref(),
        &rev.files,
        &rev.item_folder,
        &paths,
        &subfolder,
    )
}

/// *Add files…*: copies the files into the working folder of a revision
/// the user has checked out; the originals stay where they are. Names in
/// `confirmed` may replace existing content. *Check in…* lists the copies as
/// new files.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn workspace_add_files(
    app: AppHandle,
    state: State<'_, AppState>,
    project: Option<String>,
    item: String,
    code: String,
    paths: Vec<PathBuf>,
    subfolder: String,
    confirmed: Vec<String>,
) -> CmdResult<Value> {
    let api = signed_in_api(&state)?;
    let root = workspace_root(&app, &state);
    let rev = workspace::revision_files(&api, project.as_deref(), &item, &code).await?;
    if !rev.locked_by_me {
        return Err(ApiError::local(format!(
            "Check out {item}/{code} first – files can only be added under your check-out."
        )));
    }
    let plan = addfiles::plan(
        &root,
        project.as_deref(),
        &rev.files,
        &rev.item_folder,
        &paths,
        &subfolder,
    )?;
    let (copied, skipped) = addfiles::copy_in(&root, &plan, &confirmed)?;
    let done: Vec<addfiles::PlanItem> = plan
        .into_iter()
        .filter(|p| copied.contains(&p.name))
        .collect();
    addfiles::record(&root, &item, &code, &done)
        .map_err(|e| ApiError::local(format!("Cannot remember the added files: {e}")))?;
    Ok(json!({ "copied": copied, "skipped": skipped }))
}

// ------------------------------------------------------- usage counts (#383)

/// Counts for the own server's usage statistics (src/usage.rs): rolls the
/// day, applies `change` and saves; a failure to save is ignored – counting
/// never gets in the way.
pub(crate) fn usage(state: &State<'_, AppState>, change: impl FnOnce(&mut crate::usage::Usage)) {
    let mut s = state.settings.lock().expect("settings lock");
    let today = crate::usage::today_utc();
    if gate_usage(&mut s, policy::current(), &today, change) {
        let _ = s.save(&state.config_dir);
    }
}

/// Whether the usage report is on: never with `DO_NOT_TRACK` or
/// `TEAMCRAFT_NO_TELEMETRY` in the environment, else the policy, else the
/// user's choice.
fn usage_on(policies: &policy::Policies, user: Option<bool>) -> bool {
    !crate::usage::environment_opted_out() && policies.usage_report(user)
}

/// [`usage`] without the app state: switched off – by the user or the
/// policy UsageStatistics = 0 (#378, #473) – nothing is counted, kept or
/// sent (counts still kept are cleared); else the day rolls to `today` and
/// `change` counts. Returns whether the settings changed (to be saved).
fn gate_usage(
    s: &mut Settings,
    policies: &policy::Policies,
    today: &str,
    change: impl FnOnce(&mut crate::usage::Usage),
) -> bool {
    if !usage_on(policies, s.usage_report) {
        if s.usage != crate::usage::Usage::default() {
            s.usage = crate::usage::Usage::default();
            return true;
        }
        return false;
    }
    s.usage.roll(today, crate::usage::package(), None);
    change(&mut s.usage);
    true
}

/// Counts one of the fixed actions the UI performs (unknown names are
/// ignored).
#[tauri::command]
pub async fn usage_count(app: AppHandle, action: String) -> CmdResult<()> {
    blocking(app, "Counting", move |_, state| {
        usage(state, |u| u.count(&action));
        Ok(())
    })
    .await
}

/// One more minute with the window in front (the UI asks once a minute).
#[tauri::command]
pub async fn usage_tick(app: AppHandle) -> CmdResult<()> {
    blocking(app, "Counting", |_, state| {
        usage(state, |u| u.tick());
        Ok(())
    })
    .await
}

/// *Settings → Privacy → Reset id* (#383): a new random installation id; a
/// report not sent yet is dropped with the old one.
#[tauri::command]
pub async fn usage_reset_id(app: AppHandle) -> CmdResult<()> {
    blocking(app, "Resetting the installation id", |_, state| {
        usage(state, |u| u.reset_id());
        Ok(())
    })
    .await
}

/// Sends a finished day's report to the server the app is signed in to
/// (`POST /api/v1/usage`); kept for *Show what is sent*. A failure is
/// silent – the report is replaced by the next day's.
#[tauri::command]
pub async fn usage_flush(state: State<'_, AppState>) -> CmdResult<()> {
    usage(&state, |_| {});
    if !usage_on(policy::current(), snapshot(&state).usage_report) {
        return Ok(());
    }
    let Some(pending) = snapshot(&state).usage.pending.clone() else {
        return Ok(());
    };
    let api = signed_in_api(&state)?;
    if api
        .json(Method::POST, "/usage", Some(&pending))
        .await
        .is_ok()
    {
        // the lock was not held during the send: the report may have been
        // switched off, or a newer day become pending, meanwhile
        let mut s = state.settings.lock().expect("settings lock");
        let on = usage_on(policy::current(), s.usage_report);
        if crate::usage::after_sent(&mut s.usage, pending, on) {
            let _ = s.save(&state.config_dir);
        }
    }
    Ok(())
}

/// *Settings → Privacy → Show what is sent*: the report being counted
/// today, a finished one waiting to be sent, and the one sent last – only
/// `enabled: false` while the report is switched off.
#[tauri::command]
pub async fn usage_show(app: AppHandle) -> CmdResult<Value> {
    blocking(app, "Reading the usage report", |_, state| {
        usage(state, |_| {});
        let s = snapshot(state);
        let on = usage_on(policy::current(), s.usage_report);
        Ok(crate::usage::show(&s.usage, on, crate::usage::package()))
    })
    .await
}
// ------------------------------------------------------ report a problem (#381)

/// The prefilled, redacted report of a failure for the review dialog.
#[tauri::command]
pub fn problem_report(problem: crate::report::Problem) -> Value {
    let home = crate::report::home();
    json!({
        "title": crate::report::title(&problem, home.as_deref()),
        "body": crate::report::body(&problem, home.as_deref()),
        "target": "github",
    })
}

/// *Open issue form*: the reviewed text in a new issue on GitHub, or in the
/// tracker set under *Settings → Report problems to*. Returns whether the
/// text had to be cut in the address (the UI then copies the full text).
#[tauri::command]
pub async fn problem_report_open(
    app: AppHandle,
    state: State<'_, AppState>,
    title: String,
    body: String,
) -> CmdResult<bool> {
    let base = policy::current()
        .report_target(snapshot(&state).report_url)
        .unwrap_or_else(|| crate::crash::ISSUE_URL.to_string());
    let (url, cut) = crate::report::form_url(&base, &title, &body).map_err(ApiError::local)?;
    open_in_browser(app, url).await?;
    Ok(cut)
}

/// The files of the user's check-outs a report can take along (#470): name,
/// item, revision and size.
#[tauri::command]
pub async fn problem_report_files(app: AppHandle) -> CmdResult<Vec<crate::report::Attachable>> {
    blocking(app, "Reading the working folder", |app, state| {
        let root = workspace_root(app, state);
        let index = crate::layout::State::load(&root);
        Ok(crate::report::checked_out_files(&root, &index))
    })
    .await
}

/// A saved report: the text, and the copy of the attached file.
#[derive(Serialize)]
pub struct SavedReport {
    path: PathBuf,
    file: Option<PathBuf>,
}

/// *Save report…*: the reviewed text into a file the user picks. `file` (the
/// place in the working folder of a file of one of the user's check-outs,
/// #470) is copied into a new folder beside it.
#[tauri::command]
pub async fn problem_report_save(
    app: AppHandle,
    text: String,
    file: Option<String>,
) -> CmdResult<Option<SavedReport>> {
    // looked up before the dialog: nothing is written for another file
    let source = match file {
        Some(rel) => Some(
            blocking(
                app.clone(),
                "Reading the working folder",
                move |app, state| {
                    let root = workspace_root(app, state);
                    let index = crate::layout::State::load(&root);
                    crate::report::checked_out_file(&root, &index, &rel).ok_or_else(|| {
                        ApiError::local(
                        "That file is not in one of your check-outs any more – nothing was saved.",
                    )
                    })
                },
            )
            .await?,
        ),
        None => None,
    };
    let Some(path) = ask_save_path(
        &app,
        "teamcraft-problem-report.md",
        ("Markdown", &["md", "txt"]),
    )
    .await?
    else {
        return Ok(None);
    };
    blocking(app, "Saving the report", move |_, _| {
        std::fs::write(&path, text)
            .map_err(|e| ApiError::local(format!("The report could not be saved: {e}")))?;
        let file = match source {
            Some(source) => Some(crate::report::save_beside(&path, &source).map_err(|e| {
                ApiError::local(format!(
                    "The report was saved, but the file could not be copied beside it: {e}"
                ))
            })?),
            None => None,
        };
        Ok(Some(SavedReport { path, file }))
    })
    .await
}

/// *Settings → Report problems to*: an http(s) address of the operator's
/// tracker (`title` and `body` are added as query parameters); empty = the
/// TeamCraft issue form on GitHub.
#[tauri::command]
pub fn set_report_url(state: State<'_, AppState>, url: String) -> CmdResult<()> {
    if policy::current().report_url.is_some() {
        return Err(ApiError::local(MANAGED));
    }
    let url = url.trim();
    let value = if url.is_empty() {
        None
    } else {
        crate::report::form_url(url, "", "").map_err(ApiError::local)?;
        Some(url.to_string())
    };
    update_settings(&state, |s| s.report_url = value)?;
    Ok(())
}

/// The bridge to the SolidCraft plugin (src/scbridge.rs), for as long as the
/// app runs: every 5 s the plugin's requests are picked up and handed to the
/// user interface (event `solidcraft-request`); every 30 s the heartbeat says
/// that the app runs and whether it reaches the server. Only for a working
/// folder that exists – the bridge never creates one.
pub(crate) async fn solidcraft_bridge(app: AppHandle) {
    let mut tick: u64 = 0;
    loop {
        let (root, api) = {
            let state = app.state::<AppState>();
            (workspace_root(&app, &state), signed_in_api(&state).ok())
        };
        if root.is_dir() {
            let beat = if tick % 6 == 0 {
                let reachable = match &api {
                    Some(api) => api.json(Method::GET, "/me", None).await.is_ok(),
                    None => false,
                };
                Some(scbridge::heartbeat(scbridge::now_secs(), reachable))
            } else {
                None
            };
            let requests = tokio::task::spawn_blocking(move || {
                if let Some(beat) = beat {
                    let _ = scbridge::write(&root, "desktop.json", &beat);
                }
                scbridge::take_requests(&root, scbridge::now_secs())
            })
            .await
            .unwrap_or_default();
            for request in requests {
                let _ = app.emit("solidcraft-request", &request);
            }
        }
        tick = tick.wrapping_add(1);
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
}
