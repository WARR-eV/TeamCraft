//! Downloads check the blob's SHA-256 while they stream (threat model F8): a
//! vault object changed on disk ends the body short – the client discards
//! the download – and leaves an audit record; a range of it is refused.

mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use serde_json::json;
use teamcraft::domain::Role;
use tower::ServiceExt;

macro_rules! app_or_skip {
    () => {
        match common::setup().await {
            Some(app) => app,
            None => return,
        }
    };
}

/// The download through the router, without `TestApp::send` (which expects
/// a body that ends cleanly): the status, the announced length and what
/// arrived – `Err` when the body failed.
async fn download(
    app: &common::TestApp,
    uri: &str,
    token: &str,
    range: Option<&str>,
) -> (StatusCode, u64, Result<Vec<u8>, String>) {
    let mut builder = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    if let Some(range) = range {
        builder = builder.header("range", range);
    }
    let response = app
        .router
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let length = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .map(|b| b.to_vec())
        .map_err(|e| e.to_string());
    (status, length, body)
}

/// Overwrites a vault object in place (it may be read-only on disk).
fn tamper(app: &common::TestApp, sha256: &str, content: &[u8]) {
    let path = app.state.vault.object_path(sha256).unwrap();
    let mut perms = std::fs::metadata(&path).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&path, perms).unwrap();
    std::fs::write(&path, content).unwrap();
}

#[tokio::test]
async fn a_changed_blob_ends_the_download_and_is_audited() {
    let app = app_or_skip!();
    let (_, token) = app.user_in("erika", Role::Editor, &["ROCKET"]).await;
    let r = app
        .api(
            Method::POST,
            "/api/v1/items",
            &token,
            Some(json!({ "item_type": "part", "name": "Bracket", "project": "ROCKET" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let number = r.json()["item_number"].as_str().unwrap().to_string();
    let content = b"bracket notes: wall thickness 3 mm, material 7075-T6";
    let r = app
        .api_upload(
            &format!("/api/v1/items/{number}/revisions/A/files"),
            &token,
            "notes.txt",
            content,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let id = r.json()[0]["id"].as_str().unwrap().to_string();
    let uri = format!("/api/v1/files/{id}/content");

    // intact
    let (status, length, body) = download(&app, &uri, &token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(length, content.len() as u64);
    assert_eq!(body.unwrap(), content);

    // one byte changed on disk: the body fails instead of ending normally
    let r = app
        .api(Method::GET, &format!("/api/v1/files/{id}"), &token, None)
        .await;
    let sha256 = r.json()["sha256"].as_str().unwrap().to_string();
    let mut changed = content.to_vec();
    changed[0] ^= 0x20;
    tamper(&app, &sha256, &changed);
    let (status, length, body) = download(&app, &uri, &token, None).await;
    assert_eq!(status, StatusCode::OK, "the headers went out first");
    assert_eq!(length, content.len() as u64);
    assert!(body.is_err(), "the changed content was served whole");

    // the audit record is written in the background
    let mut recorded = None;
    for _ in 0..50 {
        recorded = sqlx::query_as::<_, (String, String, serde_json::Value)>(
            "SELECT username, entity_type, details FROM audit_log
             WHERE action = 'vault.checksum_mismatch'",
        )
        .fetch_optional(&app.pool)
        .await
        .unwrap();
        if recorded.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let (username, entity_type, details) = recorded.expect("no audit record");
    assert_eq!((username.as_str(), entity_type.as_str()), ("erika", "file"));
    assert_eq!(details["sha256"], sha256);
    assert_ne!(details["actual"], sha256);

    // a range of a changed blob is refused (#659)
    let (status, _, body) = download(&app, &uri, &token, Some("bytes=0-3")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_ne!(body.unwrap(), &changed[..4]);

    // and served again once the content is back
    tamper(&app, &sha256, content);
    let (status, _, body) = download(&app, &uri, &token, Some("bytes=0-3")).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body.unwrap(), &content[..4]);
}
