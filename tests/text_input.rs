//! Texts a client sends: composed (Unicode NFC) before they are stored and
//! searched, like file names (`tests/nfc_names.rs`), and a character
//! PostgreSQL cannot store is the client's mistake (400), not an internal
//! error.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::json;
use teamcraft::domain::Role;

macro_rules! app_or_skip {
    () => {
        match common::setup().await {
            Some(app) => app,
            None => return,
        }
    };
}

#[tokio::test]
async fn a_nul_character_is_a_bad_request() {
    let app = app_or_skip!();
    let (_, token) = app.user_in("nul", Role::Editor, &["ROCKET"]).await;
    let part = |name: &str| json!({ "item_type": "part", "name": name, "project": "ROCKET" });
    let number = app.create_item(&token, part("Bracket")).await;

    for (method, uri, body, field) in [
        (
            Method::POST,
            "/api/v1/items".to_string(),
            part("Brack\0et"),
            "Name",
        ),
        (
            Method::PATCH,
            format!("/api/v1/items/{number}/revisions/A"),
            json!({ "description": "for the\0 frame" }),
            "Description",
        ),
    ] {
        let r = app.api(method, &uri, &token, Some(body)).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{uri}: {}", r.text());
        let error = &r.json()["error"];
        assert_eq!(error["code"], "bad_request");
        let message = error["message"].as_str().unwrap();
        assert!(message.starts_with(field), "{message}");
    }

    // a search text is not checked field by field: the database refuses it
    let r = app
        .api(Method::GET, "/api/v1/items?q=Brack%00et", &token, None)
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text());
    assert_eq!(r.json()["error"]["code"], "bad_request");
}

#[tokio::test]
async fn a_search_finds_an_umlaut_in_both_unicode_forms() {
    let app = app_or_skip!();
    let (_, token) = app.user_in("umlaut", Role::Editor, &["ROCKET"]).await;
    // one name from a Mac (decomposed), one composed
    for name in ["Za\u{308}hne links", "Z\u{e4}hne rechts"] {
        let body = json!({ "item_type": "part", "name": name, "project": "ROCKET" });
        let number = app.create_item(&token, body).await;
        let r = app
            .api(
                Method::GET,
                &format!("/api/v1/items/{number}/revisions/A"),
                &token,
                None,
            )
            .await;
        let stored = r.json()["revision"]["name"].as_str().unwrap().to_string();
        assert!(stored.starts_with("Z\u{e4}hne"), "{stored:?}");
    }
    for query in ["Z%C3%A4hne", "Za%CC%88hne"] {
        let r = app
            .api(
                Method::GET,
                &format!("/api/v1/items?q={query}"),
                &token,
                None,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text());
        assert_eq!(r.json()["total"], 2, "{query}: {}", r.text());
    }
}
