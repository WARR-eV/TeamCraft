//! 3D mouse settings of the account (#380): stored per user, shown on the
//! account page and handed to the 3D viewer of the browser.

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

const ORIGIN: Option<&str> = Some("http://localhost:8080");
const STEP: &[u8] = b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";

#[tokio::test]
async fn the_settings_are_stored_per_user_and_reach_the_viewer() {
    let app = app_or_skip!();
    let (_, token) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    app.user_in("eva", Role::Editor, &["ROVER"]).await;
    let max = app.login("max").await;
    let eva = app.login("eva").await;

    let r = app
        .post_form(
            "/account/space-mouse",
            Some(&max),
            ORIGIN,
            &[
                ("enabled", "on"),
                ("speed", "150"),
                ("orbit", "model"),
                ("invert_zoom", "on"),
            ],
        )
        .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(
        r.header("location").as_deref(),
        Some("/account#space-mouse")
    );

    let html = app.get_page("/account", Some(&max)).await.text();
    assert!(html.contains("<option value=\"model\" selected>"));
    assert!(html.contains("name=\"invert_zoom\" checked"));

    let number = app
        .create_item(
            &token,
            json!({ "item_type": "part", "name": "Nozzle", "project": "ROVER" }),
        )
        .await;
    let files = format!("/api/v1/items/{number}/revisions/A/files");
    let r = app.api_upload(&files, &token, "nozzle.step", STEP).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let rev = format!("/api/v1/items/{number}/revisions/A");
    let detail = app.api(Method::GET, &rev, &token, None).await.json();
    let file = detail["files"][0]["id"].as_str().unwrap().to_string();

    let page = format!("/files/{file}/preview");
    let html = app.get_page(&page, Some(&max)).await.text();
    assert!(
        html.contains("data-space-mouse=\"{&quot;enabled&quot;:true,&quot;speed&quot;:150"),
        "{html}"
    );
    // another user keeps the defaults
    let html = app.get_page(&page, Some(&eva)).await.text();
    assert!(html.contains("&quot;speed&quot;:100"));
}
