//! Live updates (#603): the change feed `GET /api/v1/feed?since=` names what
//! changed since a cursor – with the reader's rights, nothing missed when
//! transactions commit late, nothing held back by a long transaction – and
//! the stream `GET /api/v1/feed/stream` says when to ask it; a web page asks
//! `GET /live/feed` from the cursor it was rendered with.

mod common;

use std::{pin::Pin, time::Duration};

use axum::{
    body::{Body, HttpBody},
    http::{header, Method, Request, StatusCode},
};
use serde_json::{json, Value};
use teamcraft::{
    domain::Role,
    services::{audit, feed},
};
use tower::ServiceExt;

macro_rules! app_or_skip {
    () => {
        match common::setup().await {
            Some(app) => app,
            None => return,
        }
    };
}

/// The feed `token` gets, from `since` or from the start.
async fn feed_of(app: &common::TestApp, token: &str, since: Option<&str>) -> Value {
    let uri = match since {
        Some(cursor) => format!("/api/v1/feed?since={cursor}"),
        None => "/api/v1/feed".to_string(),
    };
    let r = app.api(Method::GET, &uri, token, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let feed = r.json();
    assert!(
        feed::Cursor::parse(feed["cursor"].as_str().unwrap_or("")).is_some(),
        "{feed}"
    );
    feed
}

fn cursor(feed: &Value) -> String {
    feed["cursor"].as_str().unwrap().to_string()
}

fn subjects(feed: &Value) -> Vec<Value> {
    assert_eq!(feed["reset"], false, "{feed}");
    feed["subjects"].as_array().unwrap().clone()
}

/// The subjects of `kind` about `item_number`.
fn about<'a>(subjects: &'a [Value], kind: &str, item_number: &str) -> Vec<&'a Value> {
    subjects
        .iter()
        .filter(|s| s["kind"] == kind && s["item_number"] == item_number)
        .collect()
}

fn has_action(subject: &Value, action: &str) -> bool {
    subject["actions"]
        .as_array()
        .is_some_and(|a| a.iter().any(|x| x == action))
}

#[tokio::test]
async fn the_feed_names_what_changed_since_the_cursor() {
    let app = app_or_skip!();
    let (max_actor, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (_, erika) = app.user_in("erika", Role::Viewer, &["ROVER"]).await;
    let start = feed_of(&app, &max, None).await;
    assert_eq!(start["reset"], false);
    assert!(subjects(&start).is_empty(), "no since: only the cursor");

    let number = app
        .create_item(
            &max,
            json!({ "item_type": "part", "name": "Wheel hub", "project": "ROVER" }),
        )
        .await;
    let created = feed_of(&app, &max, Some(&cursor(&start))).await;
    let s = subjects(&created);
    assert!(
        s.iter().any(|x| x["item_number"] == number.as_str()),
        "the new item: {created}"
    );

    let rev = format!("/api/v1/items/{number}/revisions/A");
    let r = app
        .api_multipart(
            &format!("{rev}/checkin"),
            &max,
            &[("hub.step", b"STEP v1")],
            &[],
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let before = feed_of(&app, &erika, None).await;
    let r = app
        .api(Method::POST, &format!("{rev}/checkout"), &max, None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());

    // another member of the group learns who checked out what
    let after = feed_of(&app, &erika, Some(&cursor(&before))).await;
    let s = subjects(&after);
    let revs = about(&s, "revision", &number);
    assert_eq!(revs.len(), 1, "{after}");
    let r = revs[0];
    assert_eq!(r["revision_code"], "A");
    assert!(has_action(r, "revision.checkout"), "{r}");
    assert_eq!(r["checked_out_by"], max_actor.id.to_string());
    assert_eq!(r["checked_out_by_name"], "max (test)");
    assert!(r["item_id"].is_string() && r["id"].is_string(), "{r}");
    assert_eq!(r["project_code"], "ROVER", "{r}");
    assert!(
        r.get("summary").is_none() && r.get("details").is_none(),
        "subjects only: {r}"
    );

    // nothing new: nothing named, the cursor moves on
    let again = feed_of(&app, &erika, Some(&cursor(&after))).await;
    assert!(subjects(&again).is_empty(), "{again}");
    app.teardown().await;
}

#[tokio::test]
async fn the_feed_never_names_what_the_reader_may_not_see() {
    let app = app_or_skip!();
    let (max_actor, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (_, erika) = app.user("erika", Role::Editor).await;
    let max_start = feed_of(&app, &max, None).await;
    let erika_start = feed_of(&app, &erika, None).await;
    let r = app
        .api(
            Method::POST,
            "/api/v1/projects",
            &max,
            Some(json!({ "code": "NTK", "name": "Need to know", "visibility": "restricted" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    sqlx::query(
        "INSERT INTO project_members (project_id, user_id)
         SELECT id, $1 FROM projects WHERE code = 'NTK' ON CONFLICT DO NOTHING",
    )
    .bind(max_actor.id)
    .execute(&app.pool)
    .await
    .unwrap();
    let secret = app
        .create_item(
            &max,
            json!({ "item_type": "part", "name": "Secret part", "project": "NTK" }),
        )
        .await;
    let group_id = app.project_id("NTK").await.to_string();

    let seen = feed_of(&app, &erika, Some(&cursor(&erika_start))).await;
    let text = seen.to_string();
    assert!(!text.contains(&secret), "{text}");
    assert!(!text.contains(&group_id), "{text}");
    assert!(
        !text.contains("Secret part") && !text.contains("NTK"),
        "{text}"
    );

    // a member sees it
    let mine = feed_of(&app, &max, Some(&cursor(&max_start))).await;
    assert!(
        subjects(&mine)
            .iter()
            .any(|s| s["item_number"] == secret.as_str()),
        "{mine}"
    );
    app.teardown().await;
}

#[tokio::test]
async fn a_late_commit_is_not_missed_and_a_long_transaction_holds_back_nobody() {
    let app = app_or_skip!();
    let (max_actor, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let first = app
        .create_item(
            &max,
            json!({ "item_type": "part", "name": "Late part", "project": "ROVER" }),
        )
        .await;
    let second = app
        .create_item(
            &max,
            json!({ "item_type": "part", "name": "Quick part", "project": "ROVER" }),
        )
        .await;
    let r = app
        .api(Method::GET, &format!("/api/v1/items/{first}"), &max, None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let first_id: uuid::Uuid = r.json()["item"]["id"].as_str().unwrap().parse().unwrap();
    let start = feed_of(&app, &max, None).await;

    // a transaction writes an entry and stays open …
    let mut long = app.pool.begin().await.unwrap();
    audit::record(
        &mut long,
        Some(&max_actor),
        "item.update",
        "item",
        Some(first_id),
        "a change that commits late",
        json!({}),
    )
    .await
    .unwrap();
    // … while another change commits
    let r = app
        .api_multipart(
            &format!("/api/v1/items/{second}/revisions/A/checkin"),
            &max,
            &[("quick.step", b"STEP v1")],
            &[],
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());

    // the committed change is not held back by the open transaction
    let mid = feed_of(&app, &max, Some(&cursor(&start))).await;
    let s = subjects(&mid);
    assert!(
        s.iter().any(|x| x["item_number"] == second.as_str()),
        "{mid}"
    );
    assert!(
        !s.iter().any(|x| x["item_number"] == first.as_str()),
        "not committed yet: {mid}"
    );

    // the late entry comes with the next answer, the quick one not again
    long.commit().await.unwrap();
    let end = feed_of(&app, &max, Some(&cursor(&mid))).await;
    let s = subjects(&end);
    let late = about(&s, "item", &first);
    assert_eq!(late.len(), 1, "{end}");
    assert!(has_action(late[0], "item.update"), "{end}");
    assert!(
        !s.iter().any(|x| x["item_number"] == second.as_str()),
        "{end}"
    );
    app.teardown().await;
}

#[tokio::test]
async fn a_cursor_that_cannot_be_caught_up_from_says_reset() {
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    for bad in ["garbage", "5:4:", "1:2:3:4", "%20"] {
        let f = feed_of(&app, &max, Some(bad)).await;
        assert_eq!(f["reset"], true, "{bad}: {f}");
        assert!(f["subjects"].as_array().unwrap().is_empty());
    }
    // a cursor from the future (another database, a restored backup)
    let now = cursor(&feed_of(&app, &max, None).await);
    let xmax: u64 = now.split(':').nth(1).unwrap().parse().unwrap();
    let future = format!("{0}:{0}:", xmax + 1000);
    let f = feed_of(&app, &max, Some(&future)).await;
    assert_eq!(f["reset"], true, "{f}");
    app.teardown().await;
}

#[tokio::test]
async fn an_entry_restored_from_another_cluster_never_looks_new() {
    let app = app_or_skip!();
    let (max_actor, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let number = app
        .create_item(
            &max,
            json!({ "item_type": "part", "name": "Restored part", "project": "ROVER" }),
        )
        .await;
    let r = app
        .api(Method::GET, &format!("/api/v1/items/{number}"), &max, None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let item_id: uuid::Uuid = r.json()["item"]["id"].as_str().unwrap().parse().unwrap();
    let start = feed_of(&app, &max, None).await;
    let (watched, _) = feed::watch(&app.pool, None).await.unwrap();

    // an entry as pg_restore brings it from another cluster: a transaction
    // id ahead of this cluster's counter
    sqlx::query(
        "INSERT INTO audit_log (user_id, username, action, entity_type, entity_id, summary,
                                writer_xid)
         VALUES ($1, 'max', 'item.update', 'item', $2, 'restored entry',
                 (pg_snapshot_xmax(pg_current_snapshot())::text::bigint + 1000000)::text::xid8)",
    )
    .bind(max_actor.id)
    .bind(item_id)
    .execute(&app.pool)
    .await
    .unwrap();

    let f = feed_of(&app, &max, Some(&cursor(&start))).await;
    assert!(subjects(&f).is_empty(), "never new: {f}");
    let (_, changed) = feed::watch(&app.pool, Some(&watched)).await.unwrap();
    assert!(!changed, "wakes nobody");

    // the start of the server clears it; the entry itself stays
    assert_eq!(feed::forget_foreign_xids(&app.pool).await.unwrap(), 1);
    let kept: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE summary = 'restored entry' AND writer_xid IS NULL",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(kept, 1);
    assert_eq!(feed::forget_foreign_xids(&app.pool).await.unwrap(), 0);
    app.teardown().await;
}

/// The next piece of an event stream, within 10 s.
async fn next_text(body: &mut Pin<Box<Body>>) -> String {
    let frame = tokio::time::timeout(
        Duration::from_secs(10),
        std::future::poll_fn(|cx| body.as_mut().poll_frame(cx)),
    )
    .await
    .expect("a line in time")
    .expect("the stream is open")
    .expect("no error");
    String::from_utf8(frame.into_data().unwrap_or_default().to_vec()).unwrap()
}

/// Reads the stream until `wanted` came.
async fn read_until(body: &mut Pin<Box<Body>>, wanted: &str) {
    let mut seen = String::new();
    while !seen.contains(wanted) {
        seen.push_str(&next_text(body).await);
        assert!(seen.len() < 10_000, "{seen}");
    }
}

#[tokio::test]
async fn the_stream_says_ready_and_change_and_frees_its_place() {
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let request = |token: Option<&str>| {
        let mut b = Request::builder()
            .method(Method::GET)
            .uri("/api/v1/feed/stream");
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        b.body(Body::empty()).unwrap()
    };
    let r = app.send(request(None)).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    let response = app
        .router
        .clone()
        .oneshot(request(Some(&max)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let h = response.headers();
    assert_eq!(h[header::CONTENT_TYPE], "text/event-stream");
    assert_eq!(h["x-accel-buffering"], "no");
    let mut body = Box::pin(response.into_body());
    read_until(&mut body, "event: ready").await;
    assert_eq!(app.state.live.streams(), 1);
    app.state.live.changed();
    read_until(&mut body, "event: change").await;

    // the client goes: its place is free again at once
    drop(body);
    let mut waited = 0;
    while app.state.live.streams() > 0 {
        assert!(waited < 100, "the stream's place was not given back");
        tokio::time::sleep(Duration::from_millis(50)).await;
        waited += 1;
    }
    app.teardown().await;
}

#[tokio::test]
async fn the_watcher_sees_every_commit() {
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (start, changed) = feed::watch(&app.pool, None).await.unwrap();
    assert!(!changed, "the first look only takes the snapshot");
    let (same, changed) = feed::watch(&app.pool, Some(&start)).await.unwrap();
    assert!(!changed, "nothing happened");
    app.create_item(
        &max,
        json!({ "item_type": "part", "name": "Seen part", "project": "ROVER" }),
    )
    .await;
    let (after, changed) = feed::watch(&app.pool, Some(&same)).await.unwrap();
    assert!(changed, "the new item's entries");
    let (_, changed) = feed::watch(&app.pool, Some(&after)).await.unwrap();
    assert!(!changed, "each change wakes once");
    app.teardown().await;
}

/// The cursor a web page was rendered with (`<meta name="tc-live">`).
fn page_cursor(html: &str) -> String {
    let start = html
        .find(r#"<meta name="tc-live" content=""#)
        .expect("a signed-in page carries its live cursor")
        + r#"<meta name="tc-live" content=""#.len();
    let end = start + html[start..].find('"').unwrap();
    html[start..end].to_string()
}

/// The web UI asks the same feed with the browser session: from the cursor
/// the page was rendered with, which already covers the user's own change
/// that led to the page, so the page does not load again for it.
#[tokio::test]
async fn a_web_page_asks_the_feed_from_its_own_cursor() {
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (_, erika) = app.user_in("erika", Role::Viewer, &["ROVER"]).await;
    let cookie = app.login("erika").await;
    let mine = app
        .create_item(
            &max,
            json!({ "item_type": "part", "name": "Before the page", "project": "ROVER" }),
        )
        .await;

    let page = app.get_page("/", Some(&cookie)).await;
    assert_eq!(page.status, StatusCode::OK);
    let html = page.text();
    assert!(
        html.contains(r#"<script src="/static/live.js?v="#),
        "{html}"
    );
    let at_page = page_cursor(&html);

    // nothing after the page: nothing named – the change before it is on it
    let r = app
        .get_page(&format!("/live/feed?since={at_page}"), Some(&cookie))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(
        r.headers.get(header::CACHE_CONTROL).unwrap(),
        "no-store",
        "never cached"
    );
    let f = r.json();
    assert!(
        !subjects(&f)
            .iter()
            .any(|x| x["item_number"] == mine.as_str()),
        "{f}"
    );
    // the bell of the page header, with its texts
    assert!(f["bell"]["unread"].is_i64(), "{f}");
    assert!(
        f["bell"]["title"]
            .as_str()
            .is_some_and(|t| t.starts_with("Notifications")),
        "{f}"
    );

    // a change after the page is named, with its group
    let later = app
        .create_item(
            &max,
            json!({ "item_type": "part", "name": "After the page", "project": "ROVER" }),
        )
        .await;
    let r = app
        .get_page(&format!("/live/feed?since={at_page}"), Some(&cookie))
        .await;
    let f = r.json();
    let s = subjects(&f);
    let named = about(&s, "item", &later);
    assert_eq!(named.len(), 1, "{f}");
    assert_eq!(named[0]["project_code"], "ROVER");
    assert!(!s.iter().any(|x| x["item_number"] == mine.as_str()), "{f}");
    // the same answer the REST API gives the same user
    let api = feed_of(&app, &erika, Some(&at_page)).await;
    assert_eq!(api["subjects"], f["subjects"]);

    // signed out: a 401 the script stops at, no login page
    for path in ["/live/feed", "/live/stream"] {
        let r = app.get_page(path, None).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{path}: {}", r.text());
    }
    app.teardown().await;
}
