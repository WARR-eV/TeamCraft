//! Leak paths of need-to-know groups closed by issue #438, Phase 0: files of
//! restricted groups are not kept in browser caches, the managers (and the
//! member) learn about password resets, changed e-mail addresses and
//! membership changes, and a chunked upload cannot adopt a stored file by
//! announcing its SHA-256.

mod common;

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use teamcraft::{
    domain::Role,
    services::{notifications, users},
};

macro_rules! app_or_skip {
    () => {
        match common::setup().await {
            Some(app) => app,
            None => return,
        }
    };
}

/// A restricted group `NTK` whose manager and member is the owner of
/// `token`; with `policy` also a need-to-know policy.
async fn restricted_group(app: &common::TestApp, token: &str, policy: bool) {
    let r = app
        .api(
            Method::POST,
            "/api/v1/projects",
            token,
            Some(json!({ "code": "NTK", "name": "Need to know", "visibility": "restricted" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    if policy {
        let r = app
            .api(
                Method::PUT,
                "/api/v1/projects/NTK/policy",
                token,
                Some(json!({ "admin_read": "with_reason" })),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    }
}

/// Uploads `content` to a new part of `project` and returns the file's id.
async fn part_with_file(
    app: &common::TestApp,
    token: &str,
    project: &str,
    content: &[u8],
) -> String {
    let number = app
        .create_item(
            token,
            json!({ "item_type": "part", "name": "Part", "project": project }),
        )
        .await;
    let r = app
        .api_upload(
            &format!("/api/v1/items/{number}/revisions/A/files"),
            token,
            "frame.step",
            content,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    r.json()[0]["id"].as_str().unwrap().to_string()
}

async fn cache_control(app: &common::TestApp, uri: &str, token: &str) -> String {
    let r = app.api(Method::GET, uri, token, None).await;
    assert_eq!(r.status, StatusCode::OK, "{uri}: {}", r.text());
    r.header("cache-control").expect("a Cache-Control header")
}

#[tokio::test]
async fn files_of_restricted_groups_are_not_kept_by_the_browser() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROCKET"]).await;
    restricted_group(&app, &erika, false).await;
    let secret = part_with_file(&app, &erika, "NTK", b"secret content").await;
    let open = part_with_file(&app, &erika, "ROCKET", b"open content").await;

    let content = |id: &str| format!("/api/v1/files/{id}/content");
    assert_eq!(
        cache_control(&app, &content(&secret), &erika).await,
        "private, no-store"
    );
    assert_eq!(
        cache_control(&app, &content(&open), &erika).await,
        "private, no-cache"
    );

    // the same file through the web UI, also when a range is asked for
    let cookie = app.login("erika").await;
    let request = Request::builder()
        .method(Method::GET)
        .uri(format!("/files/{secret}/download"))
        .header(header::COOKIE, &cookie)
        .header(header::RANGE, "bytes=2-")
        .body(Body::empty())
        .unwrap();
    let r = app.send(request).await;
    assert_eq!(r.status, StatusCode::PARTIAL_CONTENT, "{}", r.text());
    assert_eq!(
        r.header("cache-control").as_deref(),
        Some("private, no-store")
    );
    app.teardown().await;
}

async fn alerts(app: &common::TestApp, user: &str) -> Vec<String> {
    let actor = app.actor(user).await;
    notifications::list(&app.pool, &actor, false, 50)
        .await
        .expect("list notifications")
        .into_iter()
        .filter(|n| n.kind == "access_alert")
        .map(|n| format!("{} | {}", n.title, n.body))
        .collect()
}

async fn count_with(app: &common::TestApp, user: &str, title: &str) -> usize {
    alerts(app, user)
        .await
        .iter()
        .filter(|a| a.starts_with(title))
        .count()
}

async fn add_member(app: &common::TestApp, token: &str, username: &str) {
    let r = app
        .api(
            Method::POST,
            "/api/v1/projects/NTK/members",
            token,
            Some(json!({ "username": username })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
}

#[tokio::test]
async fn managers_are_told_about_membership_changes_of_groups_with_a_policy() {
    let app = app_or_skip!();
    let (_, erika) = app.user("erika", Role::Editor).await;
    let (_, root) = app.user("root", Role::Admin).await;
    app.user("vera", Role::Editor).await;
    restricted_group(&app, &erika, true).await;

    add_member(&app, &root, "vera").await;
    assert_eq!(count_with(&app, "erika", "Members of NTK changed").await, 1);
    // the same member again changes nothing
    add_member(&app, &root, "vera").await;
    assert_eq!(count_with(&app, "erika", "Members of NTK changed").await, 1);

    let id = app.project_id("NTK").await;
    let vera = app.actor("vera").await;
    let admin = app.actor("root").await;
    teamcraft::services::projects::remove_member(
        &app.pool,
        &admin,
        teamcraft::ids::ProjectId(id),
        teamcraft::ids::UserId(vera.id),
    )
    .await
    .expect("remove the member");
    let seen = alerts(&app, "erika").await;
    assert!(
        seen.iter().any(|a| a.contains("root removed vera")),
        "{seen:?}"
    );
    app.teardown().await;
}

#[tokio::test]
async fn a_group_without_a_policy_sends_no_new_notices() {
    let app = app_or_skip!();
    let (_, erika) = app.user("erika", Role::Editor).await;
    let (_, root) = app.user("root", Role::Admin).await;
    let (vera, _) = app.user("vera", Role::Editor).await;
    restricted_group(&app, &erika, false).await;
    add_member(&app, &root, "vera").await;
    let admin = app.actor("root").await;
    users::set_password(&app.pool, Some(&admin), vera.id, "another-long-password")
        .await
        .expect("reset the password");
    assert!(alerts(&app, "erika").await.is_empty());
    assert!(alerts(&app, "vera").await.is_empty());
    app.teardown().await;
}

/// Records e-mails instead of sending them.
#[derive(Default)]
struct Outbox {
    mails: std::sync::Mutex<Vec<String>>,
}

impl teamcraft::delivery::MailSender for Outbox {
    fn send(
        &self,
        message: lettre::Message,
    ) -> teamcraft::delivery::BoxFuture<'_, anyhow::Result<()>> {
        let text = String::from_utf8_lossy(&message.formatted()).to_string();
        self.mails.lock().unwrap().push(text);
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn a_reset_password_and_a_new_address_are_reported() {
    let app = app_or_skip!();
    let (_, erika) = app.user("erika", Role::Editor).await;
    app.user("root", Role::Admin).await;
    let (vera, _) = app.user("vera", Role::Editor).await;
    restricted_group(&app, &erika, true).await;
    add_member(&app, &erika, "vera").await;
    sqlx::query("UPDATE users SET email = 'old@example.test' WHERE id = $1")
        .bind(vera.id)
        .execute(&app.pool)
        .await
        .unwrap();
    let admin = app.actor("root").await;

    users::set_password(&app.pool, Some(&admin), vera.id, "another-long-password")
        .await
        .expect("reset the password");
    assert_eq!(count_with(&app, "vera", "Your password was reset").await, 1);
    assert_eq!(
        count_with(&app, "erika", "Password of a member of NTK was reset").await,
        1
    );
    // the password notice is on its way to the unchanged address
    sqlx::query("UPDATE notifications SET email_state = 'skipped'")
        .execute(&app.pool)
        .await
        .unwrap();

    users::update(
        &app.pool,
        &admin,
        vera.id,
        users::UserUpdate {
            display_name: "vera (test)".into(),
            email: Some("new@example.test".into()),
            role: Role::Editor,
            active: true,
        },
    )
    .await
    .expect("change the address");
    assert_eq!(
        count_with(
            &app,
            "erika",
            "E-mail address of a member of NTK was changed"
        )
        .await,
        1
    );
    let seen = alerts(&app, "erika").await;
    assert!(
        !seen.iter().any(|a| a.contains("@example.test")),
        "{seen:?}"
    );

    let outbox = std::sync::Arc::new(Outbox::default());
    let delivery = teamcraft::delivery::Delivery::with_senders(
        "https://plm.example.test",
        "TeamCraft",
        Some((outbox.clone(), "TeamCraft <teamcraft@example.test>")),
        None,
    )
    .unwrap();
    delivery.run_once(&app.pool).await.unwrap();
    let mails = outbox.mails.lock().unwrap().clone();
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert!(mails[0].contains("old@example.test"), "{}", mails[0]);
    assert!(!mails[0].contains("new@example.test"), "{}", mails[0]);
    app.teardown().await;
}

async fn chunk(app: &common::TestApp, token: &str, id: &str, offset: u64, bytes: &[u8]) {
    let request = Request::builder()
        .method(Method::PATCH)
        .uri(format!("/api/v1/uploads/{id}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/offset+octet-stream")
        .header("Upload-Offset", offset.to_string())
        .body(Body::from(bytes.to_vec()))
        .unwrap();
    let r = app.send(request).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
}

async fn finish(app: &common::TestApp, token: &str, id: &str) -> common::Response {
    app.api(
        Method::POST,
        &format!("/api/v1/uploads/{id}/finish"),
        token,
        None,
    )
    .await
}

/// Knowing the SHA-256 and size of a file somebody else stored must not be
/// enough to get it into an own revision.
#[tokio::test]
async fn an_announced_hash_does_not_stand_in_for_the_bytes() {
    let app = app_or_skip!();
    let (_, erika) = app.user("erika", Role::Editor).await;
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    restricted_group(&app, &erika, false).await;
    let secret = b"the secret drawing";
    part_with_file(&app, &erika, "NTK", secret).await;
    let number = app
        .create_item(
            &max,
            json!({ "item_type": "part", "name": "Own part", "project": "ROVER" }),
        )
        .await;
    let body: Value = json!({ "item": number, "revision": "A", "filename": "copy.step",
                              "size": secret.len(),
                              "sha256": hex::encode(Sha256::digest(secret)) });
    let r = app
        .api(Method::POST, "/api/v1/uploads", &max, Some(body))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let id = r.json()["id"].as_str().unwrap().to_string();

    // nothing sent
    let r = finish(&app, &max, &id).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    // a part of it
    chunk(&app, &max, &id, 0, b"the ").await;
    let r = finish(&app, &max, &id).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    // other bytes of the right length: refused, and the session starts over
    chunk(&app, &max, &id, 4, &[b'x'; 14]).await;
    let r = finish(&app, &max, &id).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text());
    let r = finish(&app, &max, &id).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());

    let files = app
        .api(
            Method::GET,
            &format!("/api/v1/items/{number}/revisions/A/files"),
            &max,
            None,
        )
        .await;
    assert_eq!(files.json(), json!([]), "{}", files.text());
    app.teardown().await;
}
