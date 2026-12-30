//! Language of the web UI (#476): chosen on the account, it goes before the
//! browser's `Accept-Language` for the pages and the flash messages; the
//! default `system` follows the browser.

mod common;

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
};
use teamcraft::domain::Role;

macro_rules! app_or_skip {
    () => {
        match common::setup().await {
            Some(app) => app,
            None => return,
        }
    };
}

const ORIGIN: &str = "http://localhost:8080";
const GERMAN: &str = "de-DE,de;q=0.9,en;q=0.5";

/// Saves a language from a browser that prefers German.
async fn choose(app: &common::TestApp, cookie: &str, language: &str) -> common::Response {
    let request = Request::builder()
        .method(Method::POST)
        .uri("/account/language")
        .header(header::HOST, "localhost:8080")
        .header(header::ORIGIN, ORIGIN)
        .header(header::COOKIE, cookie)
        .header(header::ACCEPT_LANGUAGE, GERMAN)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!("language={language}")))
        .unwrap();
    app.send(request).await
}

async fn page(app: &common::TestApp, cookie: &str, accept: &str) -> String {
    let request = Request::builder()
        .uri("/account")
        .header(header::COOKIE, cookie)
        .header(header::ACCEPT_LANGUAGE, accept)
        .body(Body::empty())
        .unwrap();
    app.send(request).await.text()
}

/// Kind and text of the flash message an answer sets.
fn flash(r: &common::Response) -> (String, String) {
    let value = r
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|c| c.strip_prefix("tc_flash="))
        .map(|c| c.split(';').next().unwrap().to_string())
        .expect("a flash message");
    let json: serde_json::Value = serde_json::from_slice(&hex::decode(value).unwrap()).unwrap();
    let text = |key: &str| json[key].as_str().unwrap().to_string();
    (text("kind"), text("message"))
}

#[tokio::test]
async fn the_saved_language_goes_before_the_browsers() {
    let app = app_or_skip!();
    app.user("max", Role::Editor).await;
    let max = app.login("max").await;
    assert_eq!(app.actor("max").await.language, "system");
    assert!(page(&app, &max, GERMAN).await.contains("<html lang=\"de\""));
    assert!(page(&app, &max, "fr").await.contains("<html lang=\"en\""));

    let r = choose(&app, &max, "en").await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.text());
    assert_eq!(flash(&r).1, "Language changed to English");
    assert_eq!(app.actor("max").await.language, "en");
    assert!(page(&app, &max, GERMAN).await.contains("<html lang=\"en\""));

    let r = choose(&app, &max, "de").await;
    assert_eq!(flash(&r).1, "Sprache auf Deutsch geändert");
    let html = page(&app, &max, "en").await;
    assert!(html.contains("<html lang=\"de\""));
    assert!(html.contains("<option value=\"de\" selected>"));
    // a flash message of another handler, in the saved language
    let r = app
        .post_form(
            "/account/preferred-cad",
            Some(&max),
            Some(ORIGIN),
            &[("preferred_cad", "")],
        )
        .await;
    assert_eq!(flash(&r).1, "Alle CAD-Formate werden gleich angezeigt");

    let r = choose(&app, &max, "system").await;
    assert_eq!(flash(&r).1, "Die Sprache richtet sich nach Ihrem Browser");
    assert!(page(&app, &max, "en").await.contains("<html lang=\"en\""));
}

#[tokio::test]
async fn an_unknown_language_is_refused() {
    let app = app_or_skip!();
    app.user("max", Role::Viewer).await;
    let max = app.login("max").await;
    let r = choose(&app, &max, "fr").await;
    assert_eq!(flash(&r).0, "error");
    assert_eq!(app.actor("max").await.language, "system");
    // a stored value that is no longer shipped follows the browser
    sqlx::query("UPDATE users SET language = 'xx' WHERE username = 'max'")
        .execute(&app.pool)
        .await
        .unwrap();
    assert_eq!(app.actor("max").await.language, "system");
}

/// Error messages (#477): the page words them in the reader's language, the
/// API follows `Accept-Language`, codes stay as they are.
#[tokio::test]
async fn error_messages_follow_the_language() {
    let app = app_or_skip!();
    let (_, token) = app.user("max", Role::Editor).await;
    let max = app.login("max").await;
    for (accept, message) in [
        (GERMAN, "Artikel 'NOPE-1' nicht gefunden."),
        ("fr", "Item 'NOPE-1' not found."),
    ] {
        let request = Request::builder()
            .uri("/api/v1/items/NOPE-1")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::ACCEPT_LANGUAGE, accept)
            .body(Body::empty())
            .unwrap();
        let r = app.send(request).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND);
        assert_eq!(r.json()["error"]["code"], "not_found");
        assert_eq!(r.json()["error"]["message"], message);
    }
    let request = Request::builder()
        .uri("/no-such-page")
        .header(header::COOKIE, &max)
        .header(header::ACCEPT_LANGUAGE, GERMAN)
        .body(Body::empty())
        .unwrap();
    let r = app.send(request).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert!(r.text().contains("Die gesuchte Seite gibt es nicht."));
}
