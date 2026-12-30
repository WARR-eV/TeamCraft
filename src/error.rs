//! Application error type shared by services, the JSON API and the web UI.
//!
//! [`AppError`] renders as a JSON error body. The web UI router installs a
//! middleware that picks up the [`ErrorInfo`] response extension and replaces
//! the body with an HTML error page (or a redirect to the login page).

use axum::{
    body::Body,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("Authentication required.")]
    Unauthorized,
    #[error("{0}")]
    PayloadTooLarge(String),
    /// An external service the request depends on failed or is busy
    /// (`503`); the message is shown to the user, nothing is reported.
    #[error("{0}")]
    Unavailable(String),
    /// Too many failed attempts (`429` with `Retry-After`); the message is
    /// shown to the user, `retry_after` says when the next attempt counts.
    #[error("{message}")]
    TooManyRequests {
        message: String,
        retry_after: std::time::Duration,
    },
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("template error: {0}")]
    Template(#[from] minijinja::Error),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

pub type AppResult<T> = Result<T, AppError>;

/// Error details attached to error responses as a response extension.
#[derive(Clone, Debug)]
pub struct ErrorInfo {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

/// What a request is told when every database connection is busy.
const BUSY: &str =
    "The server is busy right now (all database connections are in use). Try again in a moment.";

/// Shown when PostgreSQL refuses a character of the request.
const UNSTORABLE: &str = "The request contains a character that cannot be stored (NUL).";

/// PostgreSQL refused a text for a character it cannot store: a NUL in a text
/// or JSON value (`22021`, `22P05`). `domain::limit_text` names the field;
/// this catches what does not go through it (search texts, paths, filters).
fn is_unstorable_text(err: &sqlx::Error) -> bool {
    matches!(err, sqlx::Error::Database(db)
        if matches!(db.code().as_deref(), Some("22021" | "22P05")))
}

/// Requests that found no free database connection within the acquire
/// timeout since the start (`teamcraft_db_pool_timeouts` in `/metrics`, #317).
pub static POOL_TIMEOUTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl AppError {
    pub fn not_found(what: impl Into<String>) -> Self {
        AppError::NotFound(what.into())
    }

    pub fn status(&self) -> StatusCode {
        match self {
            AppError::NotFound(_) => StatusCode::NOT_FOUND,
            AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
            AppError::Conflict(_) => StatusCode::CONFLICT,
            AppError::Forbidden(_) => StatusCode::FORBIDDEN,
            AppError::Unauthorized => StatusCode::UNAUTHORIZED,
            AppError::PayloadTooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
            AppError::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
            AppError::TooManyRequests { .. } => StatusCode::TOO_MANY_REQUESTS,
            AppError::Database(sqlx::Error::RowNotFound) => StatusCode::NOT_FOUND,
            AppError::Database(sqlx::Error::PoolTimedOut) => StatusCode::SERVICE_UNAVAILABLE,
            AppError::Database(e) if is_unstorable_text(e) => StatusCode::BAD_REQUEST,
            AppError::Database(_)
            | AppError::Io(_)
            | AppError::Template(_)
            | AppError::Other(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            AppError::NotFound(_) => "not_found",
            AppError::BadRequest(_) => "bad_request",
            AppError::Conflict(_) => "conflict",
            AppError::Forbidden(_) => "forbidden",
            AppError::Unauthorized => "unauthorized",
            AppError::PayloadTooLarge(_) => "payload_too_large",
            AppError::Unavailable(_) => "unavailable",
            AppError::TooManyRequests { .. } => "too_many_requests",
            AppError::Database(sqlx::Error::RowNotFound) => "not_found",
            AppError::Database(sqlx::Error::PoolTimedOut) => "unavailable",
            AppError::Database(e) if is_unstorable_text(e) => "bad_request",
            AppError::Database(_)
            | AppError::Io(_)
            | AppError::Template(_)
            | AppError::Other(_) => "internal",
        }
    }

    /// What the error notification says about an error: its kind only. The
    /// text can name items and files and stays in the server log (#438).
    pub(crate) fn report_kind(&self) -> &'static str {
        match self {
            AppError::Database(_) => "database error",
            AppError::Io(_) => "file system error",
            AppError::Template(_) => "page template error",
            _ => "internal error",
        }
    }

    /// Message that is safe to show to end users (internal details are hidden).
    pub fn public_message(&self) -> String {
        match self {
            AppError::Database(sqlx::Error::RowNotFound) => "Not found.".to_string(),
            AppError::Database(sqlx::Error::PoolTimedOut) => BUSY.to_string(),
            AppError::Database(e) if is_unstorable_text(e) => UNSTORABLE.to_string(),
            AppError::Database(_)
            | AppError::Io(_)
            | AppError::Template(_)
            | AppError::Other(_) => {
                "Internal server error. The incident has been logged.".to_string()
            }
            other => other.to_string(),
        }
    }

    /// Maps unique-constraint violations to a friendly conflict message.
    pub fn unique_violation(err: sqlx::Error, message: impl Into<String>) -> Self {
        if let sqlx::Error::Database(db) = &err {
            if db.is_unique_violation() {
                return AppError::Conflict(message.into());
            }
        }
        AppError::Database(err)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();
        if matches!(self, AppError::Database(sqlx::Error::PoolTimedOut)) {
            // load, not a defect: counted for /metrics and logged, not reported (#317)
            POOL_TIMEOUTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            tracing::warn!(
                "no free database connection within the acquire timeout – raise \
                 TEAMCRAFT_DB_MAX_CONNECTIONS (docs: Operations → Database connections)"
            );
        } else if status.is_server_error() && !matches!(self, AppError::Unavailable(_)) {
            tracing::error!(error = %self, "request failed");
            crate::notify::report_error(self.report_kind());
        } else if matches!(&self, AppError::Database(e) if is_unstorable_text(e)) {
            tracing::warn!(error = %self, "the database refused a text of the request");
        }
        let info = ErrorInfo {
            status,
            code: self.code(),
            message: self.public_message(),
        };
        let body = json!({ "error": { "code": info.code, "message": info.message } });
        let mut response = (status, Json(body)).into_response();
        if let AppError::TooManyRequests { retry_after, .. } = &self {
            response.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from(retry_after.as_secs().max(1)),
            );
        }
        response.extensions_mut().insert(info);
        response
    }
}

/// An error answer with its message in `lang` (#477): the status, the code,
/// every header and every other field of the body stay, and English and
/// answers that are no error pass through untouched.
pub(crate) async fn localized(response: Response, lang: &str) -> Response {
    if lang == "en" || response.extensions().get::<ErrorInfo>().is_none() {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    // the body is one this module built: small, and in memory already
    let Ok(bytes) = axum::body::to_bytes(body, usize::MAX).await else {
        return Response::from_parts(parts, Body::empty());
    };
    let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    if let Some(message) = value.pointer_mut("/error/message") {
        if let Some(text) = message
            .as_str()
            .map(|english| crate::i18n::error_message(lang, english))
        {
            *message = text.into();
        }
    }
    parts.headers.remove(axum::http::header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(value.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn an_exhausted_pool_is_a_503_and_counted() {
        let e = AppError::Database(sqlx::Error::PoolTimedOut);
        assert_eq!(e.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(e.code(), "unavailable");
        assert!(
            e.public_message().contains("busy"),
            "{}",
            e.public_message()
        );
        let before = POOL_TIMEOUTS.load(std::sync::atomic::Ordering::Relaxed);
        let r = e.into_response();
        assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(POOL_TIMEOUTS.load(std::sync::atomic::Ordering::Relaxed) > before);
        // other database errors stay internal errors
        let e = AppError::Database(sqlx::Error::PoolClosed);
        assert_eq!(e.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn an_error_answer_is_translated_and_keeps_its_code() {
        let response = AppError::not_found("Item not found.").into_response();
        let response = localized(response, "de").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["code"], "not_found");
        assert_eq!(body["error"]["message"], "Artikel nicht gefunden.");
    }

    #[test]
    fn too_many_requests_is_429_with_retry_after() {
        let e = AppError::TooManyRequests {
            message: "Too many failed attempts.".into(),
            retry_after: Duration::from_millis(1500),
        };
        assert_eq!(e.code(), "too_many_requests");
        assert_eq!(e.public_message(), "Too many failed attempts.");
        let r = e.into_response();
        assert_eq!(r.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(r.headers()[axum::http::header::RETRY_AFTER], "1");
        // never 0 seconds: a client would retry at once
        let r = AppError::TooManyRequests {
            message: String::new(),
            retry_after: Duration::ZERO,
        }
        .into_response();
        assert_eq!(r.headers()[axum::http::header::RETRY_AFTER], "1");
    }
}
