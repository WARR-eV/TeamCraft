//! `Cache-Control: no-store` for files and previews of restricted project
//! groups (#438): on a shared computer nothing of such a group stays in the
//! browser cache. Everything else keeps the header its handler set
//! (`private, no-cache`: kept, but revalidated before use).
//!
//! One middleware for web UI and REST API, so a handler cannot forget it;
//! [`ROUTES`] is the list of routes that answer with file content or what is
//! derived from it. A new such route belongs there.

use axum::{
    extract::{MatchedPath, RawPathParams, Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::Response,
    RequestExt,
};
use uuid::Uuid;

use crate::{
    services::restricted_content::{self, Object},
    AppState,
};

/// Marks an answer put together from several items (an assembly preview):
/// it is not kept when any restricted group exists, whatever the group of
/// the object asked for.
#[derive(Clone, Copy, Debug)]
pub struct Composed;

/// What decides for a route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    /// The group of the object `{id}` names.
    Id(Object),
    /// Content of several items: any restricted group.
    AnyGroup,
}

/// Every route that answers with file content, a preview or an export.
const ROUTES: &[(&str, Of)] = &[
    ("/files/{id}/download", Of::Id(Object::File)),
    ("/files/{id}/thumbnail", Of::Id(Object::File)),
    ("/files/{id}/preview", Of::Id(Object::File)),
    ("/files/{id}/mesh", Of::Id(Object::File)),
    ("/files/{id}/drawing", Of::Id(Object::File)),
    ("/file-versions/{id}/drawing", Of::Id(Object::FileVersion)),
    ("/file-versions/{id}/download", Of::Id(Object::FileVersion)),
    ("/file-versions/{id}/preview", Of::Id(Object::FileVersion)),
    ("/file-versions/{id}/mesh", Of::Id(Object::FileVersion)),
    ("/file-versions/{id}/step", Of::Id(Object::FileVersion)),
    ("/file-versions/{id}/surfaces", Of::Id(Object::FileVersion)),
    (
        "/file-versions/{id}/annotations",
        Of::Id(Object::FileVersion),
    ),
    ("/request-attachments/{id}", Of::Id(Object::Attachment)),
    ("/revisions/{id}/thumbnail", Of::Id(Object::Revision)),
    ("/revisions/{id}/board/data", Of::Id(Object::Revision)),
    ("/api/v1/revisions/{id}/board", Of::Id(Object::Revision)),
    (
        "/revisions/{id}/simulation/results.csv",
        Of::Id(Object::Revision),
    ),
    ("/revisions/{id}/bom.csv", Of::AnyGroup),
    ("/revisions/{id}/bom.xlsx", Of::AnyGroup),
    ("/revisions/{id}/bom/compare.xlsx", Of::AnyGroup),
    ("/revisions/{id}/mass.csv", Of::AnyGroup),
    ("/revisions/{id}/mass.json", Of::AnyGroup),
    ("/revisions/{id}/package.zip", Of::AnyGroup),
    ("/api/v1/files/{id}/content", Of::Id(Object::File)),
    ("/api/v1/files/{id}/thumbnail", Of::Id(Object::File)),
    ("/api/v1/files/{id}/mesh", Of::Id(Object::File)),
    ("/api/v1/files/{id}/drawing", Of::Id(Object::File)),
    (
        "/api/v1/file-versions/{id}/drawing",
        Of::Id(Object::FileVersion),
    ),
    ("/api/v1/files/{id}/stl", Of::Id(Object::File)),
    ("/api/v1/files/{id}/step", Of::Id(Object::File)),
    ("/api/v1/files/{id}/surfaces", Of::Id(Object::File)),
    ("/api/v1/files/{id}/design-views", Of::Id(Object::File)),
    ("/api/v1/files/{id}/components", Of::Id(Object::File)),
    ("/api/v1/files/{id}/other-state", Of::Id(Object::File)),
    (
        "/api/v1/file-versions/{id}/content",
        Of::Id(Object::FileVersion),
    ),
    (
        "/api/v1/file-versions/{id}/mesh",
        Of::Id(Object::FileVersion),
    ),
    (
        "/api/v1/file-versions/{id}/step",
        Of::Id(Object::FileVersion),
    ),
    (
        "/api/v1/file-versions/{id}/surfaces",
        Of::Id(Object::FileVersion),
    ),
    (
        "/api/v1/file-versions/{id}/design-views",
        Of::Id(Object::FileVersion),
    ),
    (
        "/api/v1/file-versions/{id}/components",
        Of::Id(Object::FileVersion),
    ),
    (
        "/api/v1/file-versions/{id}/other-state",
        Of::Id(Object::FileVersion),
    ),
    (
        "/api/v1/file-versions/{id}/annotations",
        Of::Id(Object::FileVersion),
    ),
    ("/api/v1/revisions/{id}/thumbnail", Of::Id(Object::Revision)),
    (
        "/api/v1/items/{number}/revisions/{code}/package",
        Of::AnyGroup,
    ),
    (
        "/api/v1/items/{number}/revisions/{code}/bom.xlsx",
        Of::AnyGroup,
    ),
    (
        "/api/v1/items/{number}/revisions/{code}/bom/compare.xlsx",
        Of::AnyGroup,
    ),
    (
        "/api/v1/change-request-attachments/{id}/content",
        Of::Id(Object::Attachment),
    ),
];

fn rule(route: &str) -> Option<Of> {
    ROUTES.iter().find(|(r, _)| *r == route).map(|(_, of)| *of)
}

/// The middleware: after the handler has answered (and so has checked the
/// rights), replaces `Cache-Control` for content of a restricted group. When
/// the group cannot be read, the answer is not kept either.
pub async fn no_store_for_restricted(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let of = if request.method() == Method::GET || request.method() == Method::HEAD {
        request
            .extensions()
            .get::<MatchedPath>()
            .and_then(|m| rule(m.as_str()))
    } else {
        None
    };
    let Some(of) = of else {
        return next.run(request).await;
    };
    let id = match request.extract_parts::<RawPathParams>().await {
        Ok(params) => params
            .iter()
            .find(|(name, _)| *name == "id")
            .and_then(|(_, value)| Uuid::parse_str(value).ok()),
        Err(_) => None,
    };
    let mut response = next.run(request).await;
    if !(response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED) {
        return response;
    }
    let restricted = if response.extensions().get::<Composed>().is_some() || of == Of::AnyGroup {
        restricted_content::any_group(&state.db).await
    } else {
        match (of, id) {
            (Of::Id(object), Some(id)) => restricted_content::of(&state.db, object, id).await,
            _ => Ok(false),
        }
    };
    if restricted.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "cannot tell whether an answer is restricted");
        true
    }) {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_route_has_its_id_or_covers_every_group() {
        for (route, of) in ROUTES {
            if matches!(of, Of::Id(_)) {
                assert!(route.contains("{id}"), "{route}");
            }
            assert_eq!(rule(route), Some(*of), "{route} is listed twice");
        }
        assert_eq!(rule("/api/v1/items/{number}"), None);
    }

    /// A route that was renamed would silently keep its old header: every
    /// listed one is still registered in a router.
    #[test]
    fn every_listed_route_exists() {
        let api = include_str!("api/mod.rs");
        let web = include_str!("web/mod.rs");
        for (route, _) in ROUTES {
            let (source, path) = match route.strip_prefix("/api/v1") {
                Some(path) => (api, path),
                None => (web, *route),
            };
            assert!(source.contains(&format!("\"{path}\"")), "{route} is gone");
        }
    }
}
