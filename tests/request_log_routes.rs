//! `TEAMCRAFT_LOG_ROUTE_TEMPLATES` (#438): the request log names the route,
//! not the item, revision or file in the path. Its own test binary, so no
//! other test changes what tracing records meanwhile.

mod common;

use std::{
    io::Write,
    sync::{Arc, Mutex},
};

use axum::http::{Method, StatusCode};
use serde_json::json;
use teamcraft::domain::Role;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn no_item_number_appears_in_the_request_log() {
    let Some(app) = common::setup_with(&[("TEAMCRAFT_LOG_ROUTE_TEMPLATES", "true")]).await else {
        return;
    };
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROCKET"]).await;
    let number = app
        .create_item(
            &erika,
            json!({ "item_type": "part", "name": "Frame", "project": "ROCKET" }),
        )
        .await;

    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    let r = app
        .api(
            Method::GET,
            &format!("/api/v1/items/{number}"),
            &erika,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    // an address no route matches is not written either
    let unknown = app
        .api(Method::GET, &format!("/nowhere/{number}"), &erika, None)
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    drop(guard);

    let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("/api/v1/items/{number}"), "{log}");
    assert!(log.contains("(unmatched)"), "{log}");
    assert!(!log.contains(&number), "{log}");
    app.teardown().await;
}
