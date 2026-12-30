//! TeamCraft – an open-source product lifecycle management (PLM) system.
//!
//! The crate is organised in layers:
//!
//! * [`domain`] – pure rules (roles, lifecycle, numbering, validation)
//! * [`services`] – business logic on top of PostgreSQL, used by both front ends
//! * [`web`] – server-rendered HTML user interface (cookie sessions)
//! * [`api`] – JSON REST API under `/api/v1` (bearer tokens)
//! * [`mcp`] – Model Context Protocol server at `/api/v1/mcp` for AI assistants
//! * [`assistant`] – built-in assistant (Claude via the Anthropic API) using the MCP tools

// The `json!` endpoint index in `api::index` (`GET /api/v1`) outgrew the
// default limit of 128.
#![recursion_limit = "256"]

/// SQL text put together at run time from this crate's own parts – the
/// shared `…_SELECT` column lists, `services::access` filters, placeholder
/// numbers, names from fixed lists – never from request data, which always
/// goes in as a bind parameter. sqlx 0.9 takes only `&'static str` without an
/// audit marker (`sqlx::SqlSafeStr`); `sql!` is that marker for `format!`:
/// `sqlx::query_as::<_, Item>(sql!("{ITEM_SELECT} WHERE i.id = $1"))`. SQL
/// held in a variable is wrapped in `sqlx::AssertSqlSafe` where it is used.
/// Review every new use like any other SQL: nothing a user typed may reach
/// the text. Defined before the modules, so every module of the crate can use
/// it without an import; the integration tests call `teamcraft::sql!`.
#[macro_export]
macro_rules! sql {
    ($($arg:tt)*) => {
        ::sqlx::AssertSqlSafe(::std::format!($($arg)*))
    };
}

pub mod api;
pub mod assets;
pub mod assistant;
pub mod auth;
pub mod backup;
pub mod backupcrypt;
pub mod bomtable;
pub mod build_label;
pub mod cadformat;
pub mod cadrefs;
pub mod catprod;
pub mod config;
pub mod db;
pub mod delivery;
pub mod domain;
pub mod drawing;
pub mod error;
pub mod filecache;
pub mod fusion;
#[doc(hidden)]
pub mod fuzz_harness;
pub mod htmltext;
pub mod httprange;
pub mod i18n;
pub mod ids;
pub mod invasm;
pub mod invpart;
pub mod invplace;
pub mod invstates;
pub mod isolated;
pub mod live;
pub mod llm;
pub mod localserver;
pub mod malware;
pub mod massprops;
pub mod mattermost;
pub mod mcp;
pub mod mesh;
pub mod metrics;
pub mod models;
pub mod notify;
pub mod nxasm;
pub mod nxpart;
pub mod oidc;
pub mod pagecontext;
pub mod pdftext;
pub mod preview;
pub mod resultscan;
pub mod sandbox;
pub mod scbom;
pub mod scdesign;
pub mod services;
pub mod shape;
pub mod simmesh;
pub mod solversummary;
pub mod stepbom;
pub mod swpart;
pub mod templates;
pub mod textindex;
pub mod thumbnail;
#[cfg(test)]
mod ui_vectors;
pub mod util;
pub mod vault;
pub mod web;
pub mod webhooks;

use std::{any::Any, sync::Arc};

use anyhow::Context;
use axum::{
    extract::State,
    http::{header, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::json;
use sqlx::PgPool;
use tower_http::{
    catch_panic::CatchPanicLayer,
    set_header::SetResponseHeaderLayer,
    trace::{DefaultOnResponse, TraceLayer},
};
use tracing::Level;

use crate::{config::Config, oidc::OidcClient, preview::Previews, vault::Vault};

/// Shared state of the HTTP server.
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<Config>,
    pub templates: Arc<minijinja::Environment<'static>>,
    pub vault: Vault,
    pub oidc: Option<Arc<OidcClient>>,
    /// Cached 3D preview meshes (see `preview`).
    pub previews: Arc<Previews>,
    /// The built-in assistant; `None` without `TEAMCRAFT_ANTHROPIC_API_KEY`.
    pub assistant: Option<Arc<assistant::Assistant>>,
    /// Sends outgoing event webhooks ("Send test", "Retry"; the background
    /// task has its own).
    pub webhooks: webhooks::Dispatcher,
    /// Failed password sign-ins per username and client address.
    pub sign_in: Arc<auth::SignInThrottle>,
    /// Request counters for `GET /metrics`.
    pub metrics: Arc<metrics::Metrics>,
    /// Live updates (#603): the signal of the change watcher and the open
    /// streams of `GET /api/v1/feed/stream` (see `live`).
    pub live: Arc<live::Live>,
    /// One-time code of the first-start setup, new at every start (see
    /// `auth::setup_code`); logged with the setup link.
    pub setup_code: Arc<str>,
}

impl AppState {
    pub async fn new(config: Config, db: PgPool) -> anyhow::Result<AppState> {
        let vault = Vault::open(&config.vault_dir)
            .await
            .with_context(|| {
                format!(
                    "cannot open the file vault at {}",
                    config.vault_dir.display()
                )
            })?
            .with_scanner(config.clamd.clone());
        let mut templates =
            templates::environment(&config.instance_name).context("loading templates failed")?;
        // "Get TeamCraft Desktop" links of the web UI (#411); unset = no links
        if let Some(url) = &config.desktop_download_url {
            templates.add_global("desktop_download_url", url.clone());
        }
        if let Some(a) = &config.assistant {
            // privacy wording of the assistant panels: where the data goes
            templates.add_global(
                "assistant_destination",
                format!(
                    "the AI provider configured by your administrator ({}, {})",
                    a.provider.as_str(),
                    a.host()
                ),
            );
        }
        let oidc = match &config.oidc {
            Some(o) => Some(Arc::new(OidcClient::new(o.clone(), &config.public_url)?)),
            None => None,
        };
        let previews = Arc::new(Previews::new(&vault, config.preview));
        crate::pdftext::configure(config.preview.max_memory_bytes);
        let assistant = match &config.assistant {
            Some(a) => Some(Arc::new({
                if let Some(warning) = a.insecure_key_warning() {
                    tracing::warn!("{warning}");
                }
                assistant::Assistant::new(a).context("setting up the assistant failed")?
            })),
            None => None,
        };
        let webhooks = webhooks::Dispatcher::from_config(&config)
            .context("setting up the webhook delivery failed")?;
        let sign_in = Arc::new(auth::SignInThrottle::new(
            config.signin_max_failures,
            auth::SIGN_IN_WINDOW,
        ));
        Ok(AppState {
            db,
            live: Arc::new(live::Live::new()),
            sign_in,
            metrics: Arc::default(),
            setup_code: auth::setup_code().into(),
            config: Arc::new(config),
            templates: Arc::new(templates),
            vault,
            oidc,
            previews,
            assistant,
            webhooks,
        })
    }
}

/// Content-Security-Policy of every response that does not set its own
/// (the desktop sign-in page derives its policy from it).
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; img-src 'self' data:; \
     style-src 'self'; script-src 'self'; object-src 'none'; frame-ancestors 'none'; \
     base-uri 'self'; form-action 'self'";

/// Builds the complete HTTP application.
pub fn router(state: AppState) -> Router {
    let hsts = state.config.cookie_secure;
    let route_templates = state.config.log_route_templates;
    let app = Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics_endpoint))
        // the identity provider posts here; outside the web pages' cross-site
        // guard, the signed logout token is the credential (issue #173)
        .route(
            "/auth/oidc/backchannel-logout",
            axum::routing::post(web::oidc_backchannel_logout),
        )
        .nest("/api/v1", api::router(&state))
        .merge(web::router(&state))
        // files and previews of restricted groups never stay in a browser
        // cache (#438); applied after the routes, so the matched one is known
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            filecache::no_store_for_restricted,
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::REFERRER_POLICY,
            HeaderValue::from_static("same-origin"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CONTENT_SECURITY_POLICY),
        ))
        // other sites neither share a window with these pages nor embed
        // their answers (images, downloads)
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("cross-origin-opener-policy"),
            HeaderValue::from_static("same-origin"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("same-origin"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("permissions-policy"),
            HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
        ))
        .layer(tower::util::option_layer(hsts.then(|| {
            SetResponseHeaderLayer::if_not_present(
                header::STRICT_TRANSPORT_SECURITY,
                HeaderValue::from_static("max-age=31536000"),
            )
        })));
    guarded(app, state.metrics.clone())
        .layer(
            // One INFO line per request. Only the path is recorded: query
            // strings can carry one-time OIDC codes and search terms. With
            // TEAMCRAFT_LOG_ROUTE_TEMPLATES only the route is (#438).
            TraceLayer::new_for_http()
                .make_span_with(move |req: &axum::http::Request<axum::body::Body>| {
                    let id = req
                        .extensions()
                        .get::<RequestId>()
                        .map(|r| r.0.as_str())
                        .unwrap_or("");
                    tracing::info_span!(
                        "http",
                        method = %req.method(),
                        path = %logged_path(req.extensions(), req.uri(), route_templates),
                        request_id = %id
                    )
                })
                .on_request(())
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        // outermost: the id is known to the trace span, the error pages and
        // every response header (#381)
        .layer(axum::middleware::from_fn(assign_request_id))
        .with_state(state)
}

/// What a log line says about the address of a request. With
/// `route_templates` (`TEAMCRAFT_LOG_ROUTE_TEMPLATES`, #438) only the route
/// (`/api/v1/items/{number}`): paths name items, revisions and files. An
/// address no route matches is not written either.
pub(crate) fn logged_path<'a>(
    extensions: &'a axum::http::Extensions,
    uri: &'a axum::http::Uri,
    route_templates: bool,
) -> &'a str {
    if !route_templates {
        return uri.path();
    }
    extensions
        .get::<axum::extract::MatchedPath>()
        .map_or("(unmatched)", |m| m.as_str())
}

tokio::task_local! {
    /// The id of the request being answered, for code that does not get the
    /// request (the error notification).
    static CURRENT_REQUEST: String;
}

/// The id of the request this task answers; `None` outside a request.
pub(crate) fn current_request_id() -> Option<String> {
    CURRENT_REQUEST.try_with(String::clone).ok()
}

/// Name of the header that carries the id of a request (#381).
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// Id of one HTTP request (#381): sent back as `x-request-id`, written to
/// the request's log line and shown on error pages, so a bug report can be
/// matched to the server log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestId(pub String);

/// Whether an incoming `x-request-id` (from a reverse proxy) is taken over:
/// 1–64 characters of `[A-Za-z0-9-]`, nothing that could break a log line
/// or a header.
pub fn valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Gives every request an id: a valid incoming `x-request-id` or a new
/// UUID. Stored in the request extensions and set on the response.
async fn assign_request_id(
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let name = HeaderName::from_static(REQUEST_ID_HEADER);
    let id = request
        .headers()
        .get(&name)
        .and_then(|v| v.to_str().ok())
        .filter(|v| valid_request_id(v))
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let value = HeaderValue::from_str(&id).expect("an id of [A-Za-z0-9-] is a header value");
    request.headers_mut().insert(name.clone(), value.clone());
    request.extensions_mut().insert(RequestId(id.clone()));
    let mut response = CURRENT_REQUEST.scope(id, next.run(request)).await;
    response.headers_mut().insert(name, value);
    response
}

/// Liveness probe: the process is up and serving HTTP.
async fn healthz() -> &'static str {
    "ok"
}

/// Readiness probe: database reachable and vault writable.
async fn readyz(State(state): State<AppState>) -> Response {
    let db = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.db)
        .await;
    let vault = state.vault.check_writable().await;
    let ok = db.is_ok() && vault.is_ok();
    let body = json!({
        "status": if ok { "ok" } else { "unavailable" },
        "database": if db.is_ok() { "ok" } else { "error" },
        "vault": if vault.is_ok() { "ok" } else { "error" },
        "version": env!("CARGO_PKG_VERSION"),
    });
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (status, Json(body)).into_response()
}

fn panic_response(err: Box<dyn Any + Send + 'static>) -> Response {
    let detail = if let Some(s) = err.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = err.downcast_ref::<&str>() {
        s.to_string()
    } else {
        "unknown panic".to_string()
    };
    tracing::error!(panic = %detail, "request handler panicked");
    notify::report_error("request handler panicked");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": { "code": "internal", "message": "Internal server error." } })),
    )
        .into_response()
}

/// Prometheus metrics: 404 unless `TEAMCRAFT_METRICS_TOKEN` is set, 401
/// without that token as bearer token (see `metrics`).
async fn metrics_endpoint(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Response {
    let Some(expected) = state.config.metrics_token.as_deref() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let given = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    if !metrics::token_matches(given, expected) {
        return (
            StatusCode::UNAUTHORIZED,
            [
                (header::WWW_AUTHENTICATE, "Bearer"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            "metrics token required\n",
        )
            .into_response();
    }
    let count = |gauge: &'static str, sql: &'static str| {
        let pool = state.db.clone();
        async move {
            match sqlx::query_scalar::<_, i64>(sql).fetch_one(&pool).await {
                Ok(n) => n as f64,
                Err(e) => {
                    // the gauge shows NaN; the log says why
                    tracing::warn!(gauge, error = %e, "metrics: counting the backlog failed");
                    f64::NAN
                }
            }
        }
    };
    let (webhooks, mail, chat) = tokio::join!(
        count(
            "teamcraft_webhook_deliveries_pending",
            "SELECT COUNT(*) FROM webhook_deliveries WHERE status = 'pending'"
        ),
        count(
            "teamcraft_notification_emails_pending",
            "SELECT COUNT(*) FROM notifications WHERE email_state = 'pending'"
        ),
        count(
            "teamcraft_notification_chat_pending",
            "SELECT COUNT(*) FROM notifications WHERE chat_state = 'pending'"
        ),
    );
    let (previews_running, previews_waiting) = state.previews.queue();
    let gauges = [
        (
            "teamcraft_db_pool_connections",
            "Open database connections.",
            f64::from(state.db.size()),
        ),
        (
            "teamcraft_db_pool_idle_connections",
            "Idle database connections.",
            state.db.num_idle() as f64,
        ),
        (
            "teamcraft_db_pool_max_connections",
            "Largest number of database connections (TEAMCRAFT_DB_MAX_CONNECTIONS).",
            f64::from(state.config.db_max_connections),
        ),
        (
            "teamcraft_db_pool_timeouts",
            "Requests since the start that found no free database connection within 10 s (answered 503).",
            crate::error::POOL_TIMEOUTS.load(std::sync::atomic::Ordering::Relaxed) as f64,
        ),
        (
            "teamcraft_webhook_deliveries_pending",
            "Webhook deliveries waiting to be sent.",
            webhooks,
        ),
        (
            "teamcraft_notification_emails_pending",
            "E-mails waiting to be sent.",
            mail,
        ),
        (
            "teamcraft_notification_chat_pending",
            "Chat messages waiting to be sent.",
            chat,
        ),
        (
            "teamcraft_preview_conversions_running",
            "3D preview conversions running now (this server).",
            previews_running as f64,
        ),
        (
            "teamcraft_preview_conversions_waiting",
            "3D preview conversions waiting for a free slot (this server).",
            previews_waiting as f64,
        ),
    ];
    (
        [
            (
                header::CONTENT_TYPE,
                "text/plain; version=0.0.4; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        state.metrics.render(env!("CARGO_PKG_VERSION"), &gauges),
    )
        .into_response()
}

/// Turns a panic into a 500 page and counts every answered request for
/// `/metrics`. The counter sits outside the panic catcher, so a panicking
/// handler is counted as `5xx` (see the test below).
fn guarded<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    metrics: Arc<metrics::Metrics>,
) -> Router<S> {
    router.layer(CatchPanicLayer::custom(panic_response)).layer(
        axum::middleware::from_fn_with_state(metrics, count_requests),
    )
}

/// Counts every answered request for `/metrics`. The latency ends when the
/// response headers are ready; a streamed body (downloads) is not included.
async fn count_requests(
    State(metrics): State<Arc<metrics::Metrics>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let started = std::time::Instant::now();
    let response = next.run(request).await;
    metrics.record(response.status().as_u16(), started.elapsed());
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;

    async fn boom() -> &'static str {
        panic!("handler bug")
    }

    /// The point of the layer order: a panic is caught inside the counter,
    /// so it arrives there as a 500 and is counted as `5xx`.
    #[tokio::test]
    async fn a_panicking_request_is_counted_as_5xx() {
        let metrics = Arc::new(metrics::Metrics::default());
        let app = guarded(
            Router::new()
                .route("/boom", get(boom))
                .route("/ok", get(healthz)),
            metrics.clone(),
        );
        let request = |uri: &str| {
            axum::http::Request::builder()
                .uri(uri)
                .body(axum::body::Body::empty())
                .unwrap()
        };
        let answer = app.clone().oneshot(request("/boom")).await.unwrap();
        assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let answer = app.oneshot(request("/ok")).await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
        let text = metrics.render("t", &[]);
        assert!(
            text.contains("teamcraft_http_requests_total{class=\"5xx\"} 1"),
            "{text}"
        );
        assert!(text.contains("teamcraft_http_requests_total{class=\"2xx\"} 1"));
        assert!(text.contains("teamcraft_http_request_duration_seconds_count 2"));
    }

    #[test]
    fn only_short_plain_request_ids_are_taken_over() {
        assert!(valid_request_id("3f2a-77b0"));
        assert!(valid_request_id(&"a".repeat(64)));
        assert!(!valid_request_id(""));
        assert!(!valid_request_id(&"a".repeat(65)));
        assert!(!valid_request_id("abc def"));
        assert!(!valid_request_id("abc\nINFO forged"));
        assert!(!valid_request_id("<script>"));
    }

    async fn echo_id(axum::Extension(id): axum::Extension<RequestId>) -> String {
        id.0
    }

    /// The handler sees the id that the response header carries; a valid
    /// incoming id is kept, an invalid one replaced by a new UUID.
    #[tokio::test]
    async fn every_response_carries_the_request_id() {
        let app = Router::new()
            .route("/id", get(echo_id))
            .layer(axum::middleware::from_fn(assign_request_id));
        let call = |incoming: Option<&str>| {
            let mut b = axum::http::Request::builder().uri("/id");
            if let Some(v) = incoming {
                b = b.header(REQUEST_ID_HEADER, v);
            }
            let app = app.clone();
            let request = b.body(axum::body::Body::empty()).unwrap();
            async move {
                let answer = app.oneshot(request).await.unwrap();
                let header = answer.headers()[REQUEST_ID_HEADER]
                    .to_str()
                    .unwrap()
                    .to_string();
                let body = axum::body::to_bytes(answer.into_body(), 1024)
                    .await
                    .unwrap();
                (header, String::from_utf8(body.to_vec()).unwrap())
            }
        };
        let (header, body) = call(None).await;
        assert_eq!(header, body);
        assert!(uuid::Uuid::parse_str(&header).is_ok(), "{header}");
        let (header, body) = call(Some("proxy-42")).await;
        assert_eq!((header.as_str(), body.as_str()), ("proxy-42", "proxy-42"));
        let (header, body) = call(Some("bad id")).await;
        assert_eq!(header, body);
        assert!(uuid::Uuid::parse_str(&header).is_ok(), "{header}");
    }
}
