//! Authentication primitives: password hashing, random tokens, cookies and
//! the request extractors that resolve the current user.
//!
//! * Browser users authenticate with a session cookie (`tc_session`).
//! * API clients authenticate with a personal access token sent as
//!   `Authorization: Bearer tc_pat_…`. The API never accepts cookies, which
//!   keeps it immune to CSRF.

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, Salt, SaltString},
    Argon2,
};
use axum::{
    extract::{FromRequestParts, OriginalUri},
    http::{header, request::Parts, HeaderMap, Method},
};
use rand::{rngs::SysRng, TryRng};
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    config::Config,
    domain::{Role, TokenScope},
    error::{AppError, AppResult},
    ids::UserId,
    services, AppState,
};

pub const SESSION_COOKIE: &str = "tc_session";
pub const FLASH_COOKIE: &str = "tc_flash";
pub const SESSION_TOKEN_PREFIX: &str = "tc_sess_";
pub const API_TOKEN_PREFIX: &str = "tc_pat_";

/// The authenticated user on whose behalf a request is executed.
#[derive(Clone, Debug, Serialize)]
pub struct Actor {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    /// UI skin (see `domain::SKINS`).
    pub skin: String,
    /// Preferred CAD program (a format family, see `cadformat::families`);
    /// `""` = show all files alike.
    pub preferred_cad: String,
    /// Language of the web UI (`en`, `de`; see `i18n::LANGUAGES`);
    /// `system` = the browser's `Accept-Language`.
    pub language: String,
    /// Project groups the user is a member of.
    pub projects: Vec<Uuid>,
    /// Restricted project groups the user is NOT a member of; always empty
    /// for administrators. Never serialized: it names groups the user may
    /// not know about. The SQL guards in `services::access` bind it.
    #[serde(skip)]
    pub hidden_projects: Vec<Uuid>,
}

impl Actor {
    /// The actor's user id, typed (`crate::ids`).
    pub fn user_id(&self) -> UserId {
        UserId(self.id)
    }

    /// Whether the actor may read data of a project group (`None` = items
    /// without a group, readable by everyone).
    pub fn can_see_project(&self, project_id: Option<Uuid>) -> bool {
        project_id.is_none_or(|p| !self.hidden_projects.contains(&p))
    }

    /// The same actor without the read rights to `groups` (an interface that
    /// is switched off for them, see `services::project_policy`): they are
    /// hidden like groups the user is no member of.
    pub fn without_groups(mut self, groups: &[Uuid]) -> Actor {
        for g in groups {
            if !self.hidden_projects.contains(g) {
                self.hidden_projects.push(*g);
            }
        }
        self.projects.retain(|p| !groups.contains(p));
        self
    }

    /// A webhook evaluated as a virtual reader: it sees its own group and
    /// every internal group; a global webhook (`project_id = None`) sees
    /// internal groups only. `restricted` = all restricted groups.
    pub fn for_webhook(project_id: Option<Uuid>, restricted: &[Uuid]) -> Actor {
        Actor {
            id: Uuid::nil(),
            username: "webhook".into(),
            display_name: "Webhook".into(),
            role: Role::Viewer,
            skin: String::new(),
            preferred_cad: String::new(),
            language: String::new(),
            projects: project_id.into_iter().collect(),
            hidden_projects: restricted
                .iter()
                .copied()
                .filter(|p| Some(*p) != project_id)
                .collect(),
        }
    }

    /// An actor for unit tests.
    #[doc(hidden)]
    pub fn test(role: Role, projects: Vec<Uuid>, hidden_projects: Vec<Uuid>) -> Actor {
        Actor {
            id: Uuid::new_v4(),
            username: "test".into(),
            display_name: "Test".into(),
            role,
            skin: "teamcraft".into(),
            preferred_cad: String::new(),
            language: String::new(),
            projects,
            hidden_projects,
        }
    }

    /// The system itself (background workers): sees everything.
    pub fn system() -> Actor {
        Actor {
            id: Uuid::nil(),
            username: "system".into(),
            display_name: "TeamCraft".into(),
            role: Role::Admin,
            skin: String::new(),
            preferred_cad: String::new(),
            language: String::new(),
            projects: Vec::new(),
            hidden_projects: Vec::new(),
        }
    }

    /// Fails with `403 Forbidden` unless the actor has at least role `min`.
    pub fn require(&self, min: Role) -> AppResult<()> {
        if self.role >= min {
            Ok(())
        } else {
            Err(AppError::Forbidden(format!(
                "This action requires the '{}' role.",
                min.label()
            )))
        }
    }

    pub fn is_admin(&self) -> bool {
        self.role >= Role::Admin
    }

    /// CAD editor or admin (may edit at least somewhere).
    pub fn can_edit(&self) -> bool {
        self.role >= Role::Editor
    }

    /// Whether the actor may modify data of a project group. Admins may edit
    /// everything, CAD editors only the projects they are members of; items
    /// without a project (legacy data) are editable by every CAD editor.
    pub fn can_edit_project(&self, project_id: Option<Uuid>) -> bool {
        match self.role {
            Role::Admin => true,
            Role::Editor => project_id.is_none_or(|p| self.projects.contains(&p)),
            Role::Viewer => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Passwords
// ---------------------------------------------------------------------------

/// Hashes a password with Argon2id (OWASP recommended default parameters).
pub fn hash_password(password: &str) -> AppResult<String> {
    // 16 random bytes from the OS; argon2's own `SaltString::generate` wants
    // the RNG trait of an older rand_core than the rand we use
    let mut bytes = [0u8; Salt::RECOMMENDED_LENGTH];
    os_random(&mut bytes);
    let salt = SaltString::encode_b64(&bytes)
        .map_err(|e| AppError::Other(anyhow::anyhow!("password salt failed: {e}")))?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::Other(anyhow::anyhow!("password hashing failed: {e}")))
}

/// Verifies a password against a stored PHC hash string.
pub fn verify_password(password: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

/// A valid hash used to spend the same time on unknown usernames as on
/// wrong passwords, so login timing does not reveal which users exist.
/// It hashes a random value made at start-up: the hash never verifies
/// anything (the unknown-user branch always answers `false`), so the code
/// holds no fixed "dummy password" either.
static DUMMY_HASH: LazyLock<String> =
    LazyLock::new(|| hash_password(&random_hex()).expect("hashing works"));

/// Runs Argon2 on the blocking thread pool (it is deliberately CPU heavy).
pub async fn hash_password_async(password: String) -> AppResult<String> {
    tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|e| AppError::Other(anyhow::anyhow!("hashing task failed: {e}")))?
}

/// Verifies on the blocking pool. `hash = None` performs a dummy verification.
pub async fn verify_password_async(password: String, hash: Option<String>) -> bool {
    tokio::task::spawn_blocking(move || match hash {
        Some(hash) => verify_password(&password, &hash),
        None => {
            let _ = verify_password(&password, &DUMMY_HASH);
            false
        }
    })
    .await
    .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------

/// Generates a random token with 256 bits of entropy, e.g. `tc_pat_3f9a…`.
pub fn generate_token(prefix: &str) -> String {
    format!("{prefix}{}", random_hex())
}

/// 256 random bits from the OS, hex-encoded (64 characters).
fn random_hex() -> String {
    let mut bytes = [0u8; 32];
    os_random(&mut bytes);
    hex::encode(bytes)
}

/// Fills `buf` with random bytes from the operating system (rand's `SysRng`,
/// getrandom) – the one source of tokens, salts, nonces and passwords of the
/// server. Panics only when the OS cannot give any: nothing safe can be made
/// without them (rand's `fill_bytes` panicked the same way).
pub fn os_random(buf: &mut [u8]) {
    SysRng
        .try_fill_bytes(buf)
        .expect("the operating system's random source failed");
}

/// The one-time code of the first-start setup (128 random bits, hex): the
/// server logs the setup link with it, and only that link offers *Create the
/// administrator* – a request through a reverse proxy on the same computer
/// looks local otherwise (see `web::auth_pages::setup_open`).
pub fn setup_code() -> String {
    let mut bytes = [0u8; 16];
    os_random(&mut bytes);
    hex::encode(bytes)
}

/// Compares two secrets without stopping at the first difference.
pub fn secrets_equal(given: &str, expected: &str) -> bool {
    let (a, b) = (given.as_bytes(), expected.as_bytes());
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

/// Tokens are high-entropy, so a fast hash is sufficient for storage.
pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

// ---------------------------------------------------------------------------
// Cookies
// ---------------------------------------------------------------------------

/// Returns the value of the cookie `name` from the request headers.
pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.trim().to_string())
}

fn cookie_attributes(config: &Config, max_age_secs: u64) -> String {
    let secure = if config.cookie_secure { "; Secure" } else { "" };
    format!("Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}{secure}")
}

pub fn session_cookie(config: &Config, token: &str) -> String {
    format!(
        "{SESSION_COOKIE}={token}; {}",
        cookie_attributes(config, config.session_ttl.as_secs())
    )
}

pub fn clear_session_cookie(config: &Config) -> String {
    format!("{SESSION_COOKIE}=; {}", cookie_attributes(config, 0))
}

/// The key that ties an SSO login to this browser ([`crate::oidc::BROWSER_COOKIE`]),
/// for as long as a login may take; sent to the SSO routes only.
pub fn oidc_browser_cookie(config: &Config, key: &str) -> String {
    let secure = if config.cookie_secure { "; Secure" } else { "" };
    format!(
        "{}={key}; Path=/auth/oidc; HttpOnly; SameSite=Lax; Max-Age=900{secure}",
        crate::oidc::BROWSER_COOKIE
    )
}

pub fn flash_cookie(config: &Config, encoded: &str) -> String {
    format!(
        "{FLASH_COOKIE}={encoded}; {}",
        cookie_attributes(config, 60)
    )
}

pub fn clear_flash_cookie(config: &Config) -> String {
    format!("{FLASH_COOKIE}=; {}", cookie_attributes(config, 0))
}

// ---------------------------------------------------------------------------
// Extractors
// ---------------------------------------------------------------------------

/// What the public account of a hosted live demo (`TEAMCRAFT_DEMO_USER`) is
/// told when it tries to change something.
pub const DEMO_READ_ONLY: &str = "This is a read-only live demo: look around as much as you \
     like, but nothing can be changed here. Install TeamCraft to try it with your own data.";

/// Refuses (403) every request of the live demo's public account that could
/// change something: only `GET`, `HEAD`, signing out and the browser
/// confirmation of the desktop sign-in (#325, under a random computer name,
/// `services::desktop::demo_device`) pass – also for routes that read
/// through a `POST`, which keeps the rule simple and complete. The desktop
/// app's token then reads like the browser and is refused every write here. Every other account is unaffected, so an administrator still
/// seeds and runs the demo.
fn refuse_demo_write(state: &AppState, parts: &Parts, actor: &Actor) -> Result<(), AppError> {
    if !state.config.is_demo_user(&actor.username)
        || matches!(parts.method, Method::GET | Method::HEAD)
    {
        return Ok(());
    }
    let path = parts
        .extensions
        .get::<OriginalUri>()
        .map_or_else(|| parts.uri.path(), |uri| uri.0.path());
    if path == "/logout" || path == "/desktop/authorize" {
        return Ok(());
    }
    Err(AppError::Forbidden(DEMO_READ_ONLY.into()))
}

/// Extracts the user of a browser session. Rejects with `401`, which the web
/// UI turns into a redirect to the login page.
pub struct WebUser(pub Actor);

impl FromRequestParts<AppState> for WebUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if let Some(actor) = parts.extensions.get::<Actor>() {
            refuse_demo_write(state, parts, actor)?;
            return Ok(WebUser(actor.clone()));
        }
        let token = cookie_value(&parts.headers, SESSION_COOKIE)
            .filter(|t| !t.is_empty())
            .ok_or(AppError::Unauthorized)?;
        let (actor, started) = services::users::session_actor(&state.db, &token)
            .await?
            .ok_or(AppError::Unauthorized)?;
        // conditions on membership that depend on the request (#151)
        let origin = Origin {
            client: request_client(parts, state),
            session_started: Some(started),
            key: Some(hash_token(&token)[..16].to_string()),
            token: false,
        };
        let actor = services::membership_conditions::apply(&state.db, actor, &origin).await?;
        parts.extensions.insert(actor.clone());
        parts.extensions.insert(origin);
        refuse_demo_write(state, parts, &actor)?;
        Ok(WebUser(actor))
    }
}

/// The client address of a request (see [`client_address`]).
fn request_client(parts: &Parts, state: &AppState) -> Option<IpAddr> {
    let peer = parts
        .extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip());
    client_address(&parts.headers, peer, &state.config.trusted_proxies)
}

/// Where the signed-in request comes from (client address, session start, a
/// key of the session or token), set by [`WebUser`] and [`ApiCaller`]; long
/// work on behalf of the request (the assistant) applies the conditions on
/// membership again with it. Empty when the request has no user.
pub use services::membership_conditions::Origin;

impl FromRequestParts<AppState> for Origin {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(parts
            .extensions
            .get::<Origin>()
            .cloned()
            .unwrap_or_default())
    }
}

/// Extracts the user of an API request from a bearer token.
///
/// Built on [`ApiCaller`], so the token's scope is enforced on every API
/// route that takes an `ApiUser`.
pub struct ApiUser(pub Actor);

impl FromRequestParts<AppState> for ApiUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let caller = ApiCaller::from_request_parts(parts, state).await?;
        Ok(ApiUser(caller.actor))
    }
}

/// The user of an API request and the scope of its token. Refuses (403) a
/// request outside the scope: a `read_only` token may only send `GET`/`HEAD`
/// requests and post to the MCP endpoint (whose dispatcher allows it the
/// read-only tools only), an `mcp_only` token may only post to the MCP
/// endpoint (`domain::TokenScope::allows_request`).
#[derive(Clone, Debug)]
pub struct ApiCaller {
    pub actor: Actor,
    pub scope: TokenScope,
}

impl FromRequestParts<AppState> for ApiCaller {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let caller = if let Some(caller) = parts.extensions.get::<ApiCaller>() {
            caller.clone()
        } else if let Some(actor) = parts.extensions.get::<Actor>() {
            // resolved from a browser session by `WebUser`: no token, no scope
            ApiCaller {
                actor: actor.clone(),
                scope: TokenScope::Full,
            }
        } else {
            let token = parts
                .headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| {
                    v.strip_prefix("Bearer ")
                        .or_else(|| v.strip_prefix("bearer "))
                })
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or(AppError::Unauthorized)?;
            let (actor, scope) = services::users::actor_for_api_token(&state.db, token)
                .await?
                .ok_or(AppError::Unauthorized)?;
            // conditions on membership that depend on the request (#151);
            // a token's age is the user's last sign-in (checked in SQL)
            let origin = Origin {
                client: request_client(parts, state),
                session_started: None,
                key: Some(hash_token(token)[..16].to_string()),
                token: true,
            };
            let actor = services::membership_conditions::apply(&state.db, actor, &origin).await?;
            let caller = ApiCaller { actor, scope };
            parts.extensions.insert(caller.actor.clone());
            parts.extensions.insert(caller.clone());
            parts.extensions.insert(origin);
            caller
        };
        // the full path: routes nested under /api/v1 see only their own part
        let path = parts
            .extensions
            .get::<OriginalUri>()
            .map_or_else(|| parts.uri.path(), |uri| uri.0.path());
        if !caller.scope.allows_request(parts.method.as_str(), path) {
            return Err(AppError::Forbidden(caller.scope.refusal().into()));
        }
        refuse_demo_write(state, parts, &caller.actor)?;
        Ok(caller)
    }
}

/// Channel and client address of a request, for the read log of restricted
/// groups (`services::access_log`). Never rejects: a bearer token means the
/// API channel, otherwise the browser session.
impl FromRequestParts<AppState> for services::access_log::AccessCtx {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let bearer = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.len() > 7 && v[..7].eq_ignore_ascii_case("bearer "));
        Ok(services::access_log::AccessCtx {
            channel: if bearer {
                services::access_log::Channel::Api
            } else {
                services::access_log::Channel::Web
            },
            client: request_client(parts, state),
        })
    }
}

// ---------------------------------------------------------------------------
// Sign-in throttle
// ---------------------------------------------------------------------------

/// How long failed sign-ins are counted (from the first failure).
pub const SIGN_IN_WINDOW: Duration = Duration::from_secs(15 * 60);
/// A client address may fail this many times the per-username limit: an
/// office behind one NAT address shares it.
pub const SIGN_IN_ADDRESS_FACTOR: u32 = 5;
/// Counters kept at most; beyond, new usernames are not counted (client
/// addresses still are), so the map stays bounded under a spray.
const SIGN_IN_MAX_ENTRIES: usize = 100_000;

/// Failed password sign-ins per username and per client address
/// (`TEAMCRAFT_SIGNIN_MAX_FAILURES` within [`SIGN_IN_WINDOW`]); once a
/// counter is full, sign-in for that name or address is refused with 429
/// until the window has passed – without checking the password. Counted in
/// memory per server process; a successful sign-in clears the username's
/// counter, not the address's (else an attacker with an account of their
/// own could reset it between guesses).
#[derive(Debug)]
pub struct SignInThrottle {
    max_failures: u32,
    window: Duration,
    counters: Mutex<HashMap<String, (Instant, u32)>>,
}

impl SignInThrottle {
    /// `max_failures` 0 turns the throttle off.
    pub fn new(max_failures: u32, window: Duration) -> SignInThrottle {
        SignInThrottle {
            max_failures,
            window,
            counters: Mutex::new(HashMap::new()),
        }
    }

    /// The counters a sign-in attempt touches.
    pub fn keys(username: &str, client: Option<IpAddr>) -> Vec<String> {
        let mut keys = vec![format!("user:{}", username.trim().to_ascii_lowercase())];
        if let Some(ip) = client {
            keys.push(format!("ip:{ip}"));
        }
        keys
    }

    fn limit(&self, key: &str) -> u32 {
        if key.starts_with("ip:") {
            self.max_failures.saturating_mul(SIGN_IN_ADDRESS_FACTOR)
        } else {
            self.max_failures
        }
    }

    fn counters(&self) -> std::sync::MutexGuard<'_, HashMap<String, (Instant, u32)>> {
        self.counters.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `Some(wait)` when one of the counters is full.
    pub fn blocked(&self, keys: &[String]) -> Option<Duration> {
        if self.max_failures == 0 {
            return None;
        }
        let now = Instant::now();
        let counters = self.counters();
        keys.iter()
            .filter_map(|k| {
                let (start, n) = counters.get(k)?;
                let elapsed = now.saturating_duration_since(*start);
                (elapsed < self.window && *n >= self.limit(k)).then(|| self.window - elapsed)
            })
            .max()
    }

    /// Counts a failed attempt.
    pub fn failed(&self, keys: &[String]) {
        if self.max_failures == 0 {
            return;
        }
        let now = Instant::now();
        let window = self.window;
        let mut counters = self.counters();
        if counters.len() >= SIGN_IN_MAX_ENTRIES {
            counters.retain(|_, (start, _)| now.saturating_duration_since(*start) < window);
        }
        for key in keys {
            let full = counters.len() >= SIGN_IN_MAX_ENTRIES;
            if full && !key.starts_with("ip:") && !counters.contains_key(key) {
                continue;
            }
            let entry = counters.entry(key.clone()).or_insert((now, 0));
            if now.saturating_duration_since(entry.0) >= window {
                *entry = (now, 0);
            }
            entry.1 = entry.1.saturating_add(1);
        }
    }

    /// A successful sign-in clears the username's counter.
    pub fn succeeded(&self, username: &str) {
        self.counters()
            .remove(&format!("user:{}", username.trim().to_ascii_lowercase()));
    }
}

/// Entries of `X-Forwarded-For` read at most: a proxy chain is a few hops
/// long, the rest of a longer header is the client's own text.
const MAX_FORWARDED_HOPS: usize = 32;

/// The client address of a request (GHSA-98v7-pm3r-5934, F20).
///
/// The peer, unless the peer is one of the `trusted` proxies
/// (`TEAMCRAFT_TRUSTED_PROXIES`, default loopback only). Then the
/// `X-Forwarded-For` entries are read from the right – every proxy appends
/// the address it received the request from, a client can only write to the
/// left – skipping further trusted proxies, and the first other address is
/// the client. An entry that is not an address ends the walk at the last
/// trusted hop. A private peer is no longer enough: behind Docker's published
/// port the peer is the bridge gateway, and on a campus network every client
/// has a private address. Requests without a peer (in-process tests) read
/// the header as if a trusted proxy had sent it.
pub fn client_address(
    headers: &HeaderMap,
    peer: Option<IpAddr>,
    trusted: &[services::membership_conditions::Network],
) -> Option<IpAddr> {
    let is_trusted = |ip: IpAddr| trusted.iter().any(|n| n.contains(ip));
    if let Some(ip) = peer {
        if !is_trusted(ip) {
            return Some(ip);
        }
    }
    let mut client = peer;
    let mut hops = 0;
    'walk: for value in headers.get_all("x-forwarded-for").iter().rev() {
        let Ok(text) = value.to_str() else { break };
        for entry in text.rsplit(',') {
            hops += 1;
            if hops > MAX_FORWARDED_HOPS {
                break 'walk;
            }
            let Ok(ip) = entry.trim().parse::<IpAddr>() else {
                break 'walk;
            };
            client = Some(ip);
            if !is_trusted(ip) {
                break 'walk;
            }
        }
    }
    client
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn sign_in_throttle_counts_per_name_and_address() {
        let t = SignInThrottle::new(3, Duration::from_secs(60));
        let ip: IpAddr = "203.0.113.7".parse().unwrap();
        let erika = SignInThrottle::keys(" Erika ", Some(ip));
        assert_eq!(erika, ["user:erika", "ip:203.0.113.7"]);
        for _ in 0..3 {
            assert_eq!(t.blocked(&erika), None);
            t.failed(&erika);
        }
        let wait = t.blocked(&erika).expect("the name is blocked");
        assert!(wait <= Duration::from_secs(60) && wait > Duration::from_secs(50));
        // another name from the same address: the address has room (3 × 5)
        let max = SignInThrottle::keys("max", Some(ip));
        assert_eq!(t.blocked(&max), None);
        for _ in 0..11 {
            t.failed(&max);
        }
        assert!(
            t.blocked(&SignInThrottle::keys("anna", Some(ip))).is_none(),
            "14 of 15"
        );
        t.failed(&SignInThrottle::keys("anna", Some(ip)));
        assert!(
            t.blocked(&SignInThrottle::keys("anna", Some(ip))).is_some(),
            "the address is full"
        );
        assert!(t.blocked(&SignInThrottle::keys("anna", None)).is_none());
        // success clears the name, not the address
        t.succeeded("ERIKA");
        assert!(t.blocked(&["user:erika".to_string()]).is_none());
        assert!(t.blocked(&erika).is_some(), "the address stays counted");

        // the window passes
        let short = SignInThrottle::new(1, Duration::from_millis(30));
        let k = SignInThrottle::keys("x", None);
        short.failed(&k);
        assert!(short.blocked(&k).is_some());
        std::thread::sleep(Duration::from_millis(40));
        assert!(short.blocked(&k).is_none());
        short.failed(&k);
        assert!(short.blocked(&k).is_some(), "a new window starts");

        // 0 = off
        let off = SignInThrottle::new(0, Duration::from_secs(60));
        for _ in 0..100 {
            off.failed(&k);
        }
        assert!(off.blocked(&k).is_none());
    }

    #[test]
    fn client_addresses_behind_a_proxy() {
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            HeaderValue::from_static("198.51.100.1, 203.0.113.9"),
        );
        use services::membership_conditions::Network;
        let loopback = [
            Network::parse("127.0.0.0/8").unwrap(),
            Network::parse("::1").unwrap(),
        ];
        let proxy: IpAddr = "127.0.0.1".parse().unwrap();
        let public: IpAddr = "192.0.2.44".parse().unwrap();
        // the proxy's own entry, not what the client prepended
        assert_eq!(
            client_address(&h, Some(proxy), &loopback),
            "203.0.113.9".parse().ok()
        );
        // a client talking to the server directly cannot choose its address
        assert_eq!(client_address(&h, Some(public), &loopback), Some(public));
        assert_eq!(
            client_address(&HeaderMap::new(), Some(proxy), &loopback),
            Some(proxy)
        );
        assert_eq!(
            client_address(&h, None, &loopback),
            "203.0.113.9".parse().ok()
        );
        let mut bad = HeaderMap::new();
        bad.insert("x-forwarded-for", HeaderValue::from_static("not-an-ip"));
        assert_eq!(client_address(&bad, Some(proxy), &loopback), Some(proxy));
        // IPv4 peer mapped into IPv6 (dual-stack listener) is still loopback
        let mapped: IpAddr = "::ffff:127.0.0.1".parse().unwrap();
        assert_eq!(
            client_address(&h, Some(mapped), &loopback),
            "203.0.113.9".parse().ok()
        );
    }

    /// GHSA-98v7-pm3r-5934 (F20): a private peer is not a proxy unless listed.
    #[test]
    fn forwarded_for_is_only_read_from_trusted_proxies() {
        use services::membership_conditions::Network;
        let loopback = [Network::parse("127.0.0.0/8").unwrap()];
        let mut spoofed = HeaderMap::new();
        spoofed.insert("x-forwarded-for", HeaderValue::from_static("10.1.2.3"));
        // Docker's bridge gateway or a client on the campus network
        for peer in ["172.17.0.1", "10.20.30.40", "192.168.1.50", "fd00::5"] {
            let peer: IpAddr = peer.parse().unwrap();
            assert_eq!(
                client_address(&spoofed, Some(peer), &loopback),
                Some(peer),
                "{peer}"
            );
        }
        // no proxy trusted at all: even loopback is the client
        let proxy: IpAddr = "127.0.0.1".parse().unwrap();
        assert_eq!(client_address(&spoofed, Some(proxy), &[]), Some(proxy));

        // two proxies (edge proxy on another host → gate on this host): the
        // walk skips both and stops at the first untrusted entry
        let chain = [
            Network::parse("127.0.0.0/8").unwrap(),
            Network::parse("192.168.2.10").unwrap(),
        ];
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            HeaderValue::from_static("10.9.9.9, 198.51.100.7, 192.168.2.10"),
        );
        assert_eq!(
            client_address(&h, Some(proxy), &chain),
            "198.51.100.7".parse().ok()
        );
        // only the gate trusted: the edge proxy's address is the client
        assert_eq!(
            client_address(&h, Some(proxy), &loopback),
            "192.168.2.10".parse().ok()
        );
        // the edge proxy talking to the server directly
        let edge: IpAddr = "192.168.2.10".parse().unwrap();
        let mut one = HeaderMap::new();
        one.insert("x-forwarded-for", HeaderValue::from_static("198.51.100.7"));
        assert_eq!(
            client_address(&one, Some(edge), &chain),
            "198.51.100.7".parse().ok()
        );

        // several header lines count as one list, the last line last
        let mut lines = HeaderMap::new();
        lines.append("x-forwarded-for", HeaderValue::from_static("10.9.9.9"));
        lines.append("x-forwarded-for", HeaderValue::from_static("198.51.100.8"));
        assert_eq!(
            client_address(&lines, Some(proxy), &loopback),
            "198.51.100.8".parse().ok()
        );

        // every hop trusted: the leftmost one
        let mut inner = HeaderMap::new();
        inner.insert(
            "x-forwarded-for",
            HeaderValue::from_static("127.0.0.2, 127.0.0.3"),
        );
        assert_eq!(
            client_address(&inner, Some(proxy), &loopback),
            "127.0.0.2".parse().ok()
        );

        // a garbage entry ends the walk at the last trusted hop
        let mut junk = HeaderMap::new();
        junk.insert(
            "x-forwarded-for",
            HeaderValue::from_static("10.9.9.9, junk, 192.168.2.10"),
        );
        assert_eq!(
            client_address(&junk, Some(proxy), &chain),
            "192.168.2.10".parse().ok()
        );

        // a header of thousands of trusted entries is not walked to its end
        let long = String::from("10.0.0.1,") + &vec!["127.0.0.9"; 5000].join(",");
        let mut huge = HeaderMap::new();
        huge.insert("x-forwarded-for", HeaderValue::from_str(&long).unwrap());
        assert_eq!(
            client_address(&huge, Some(proxy), &loopback),
            "127.0.0.9".parse().ok()
        );
    }

    #[test]
    fn password_hash_round_trip() {
        // random passwords: no hard-coded credential, even in a test
        let (password, other) = (random_hex(), random_hex());
        let hash = hash_password(&password).unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password(&password, &hash));
        assert!(!verify_password(&other, &hash));
        assert!(!verify_password(&password, "not-a-hash"));
    }

    #[test]
    fn tokens_are_random_and_hashed() {
        let a = generate_token(API_TOKEN_PREFIX);
        let b = generate_token(API_TOKEN_PREFIX);
        assert_ne!(a, b);
        assert!(a.starts_with("tc_pat_"));
        assert_eq!(a.len(), "tc_pat_".len() + 64);
        assert_eq!(hash_token(&a), hash_token(&a));
        assert_ne!(hash_token(&a), hash_token(&b));
        assert_eq!(hash_token(&a).len(), 64);
    }

    #[test]
    fn cookie_parsing() {
        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("a=1; tc_session=abc ; b=2"),
        );
        headers.append(header::COOKIE, HeaderValue::from_static("tc_flash=ff"));
        assert_eq!(
            cookie_value(&headers, SESSION_COOKIE).as_deref(),
            Some("abc")
        );
        assert_eq!(cookie_value(&headers, FLASH_COOKIE).as_deref(), Some("ff"));
        assert_eq!(cookie_value(&headers, "missing"), None);
    }

    #[test]
    fn actor_role_checks() {
        let rocket = Uuid::new_v4();
        let rover = Uuid::new_v4();
        let mut actor = Actor {
            id: Uuid::new_v4(),
            username: "eng".into(),
            display_name: "Eng".into(),
            role: Role::Editor,
            skin: "teamcraft".into(),
            preferred_cad: String::new(),
            language: String::new(),
            projects: vec![rocket],
            hidden_projects: vec![],
        };
        assert!(actor.require(Role::Viewer).is_ok());
        assert!(actor.require(Role::Editor).is_ok());
        assert!(actor.require(Role::Admin).is_err());
        assert!(actor.can_edit());
        assert!(!actor.is_admin());
        // project groups
        assert!(actor.can_edit_project(Some(rocket)));
        assert!(!actor.can_edit_project(Some(rover)));
        assert!(
            actor.can_edit_project(None),
            "legacy items without a project"
        );
        actor.role = Role::Admin;
        assert!(
            actor.can_edit_project(Some(rover)),
            "admins edit everything"
        );
        actor.role = Role::Viewer;
        assert!(!actor.can_edit_project(Some(rocket)), "viewers never edit");
    }

    #[test]
    fn actor_read_visibility() {
        let open = Uuid::new_v4();
        let secret = Uuid::new_v4();
        let actor = Actor::test(Role::Editor, vec![open], vec![secret]);
        assert!(actor.can_see_project(None), "items without a group");
        assert!(actor.can_see_project(Some(open)));
        assert!(!actor.can_see_project(Some(secret)));
        let admin = Actor::test(Role::Admin, vec![], vec![]);
        assert!(admin.can_see_project(Some(secret)));
        // webhooks: own group plus internal groups
        let hook = Actor::for_webhook(Some(secret), &[secret, open]);
        assert!(hook.can_see_project(Some(secret)));
        assert!(!hook.can_see_project(Some(open)));
        let global = Actor::for_webhook(None, &[secret]);
        assert!(!global.can_see_project(Some(secret)));
    }

    #[test]
    fn actor_serialization_skips_hidden_projects() {
        let secret = Uuid::new_v4();
        let actor = Actor::test(Role::Viewer, vec![], vec![secret]);
        let json = serde_json::to_string(&actor).unwrap();
        assert!(!json.contains("hidden_projects"));
        assert!(!json.contains(&secret.to_string()));
    }
}
