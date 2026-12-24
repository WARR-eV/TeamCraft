//! The CAD archive with trash requests end to end: CAD editors send an
//! item to the trash (a request the group's managers decide), managers and
//! administrators archive at once, archived items leave lists, search,
//! suggestions, the file browser and the size of a group Get, and nothing of
//! them changes until they are restored. Checked-out items, open change
//! orders and used items, hidden groups, offboarded requesters, the desktop
//! lookup and the web forms.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use teamcraft::{domain::Role, services::notifications};
use uuid::Uuid;

macro_rules! app_or_skip {
    () => {
        match common::setup().await {
            Some(app) => app,
            None => return,
        }
    };
}

const ORIGIN: &str = "http://localhost:8080";

/// Makes `username` a manager of the group `code`.
async fn make_manager(app: &common::TestApp, username: &str, code: &str) {
    let user = app.actor(username).await;
    sqlx::query(
        "INSERT INTO project_members (project_id, user_id, manager)
         SELECT id, $2, TRUE FROM projects WHERE code = $1
         ON CONFLICT (project_id, user_id) DO UPDATE SET manager = TRUE",
    )
    .bind(code)
    .bind(user.id)
    .execute(&app.pool)
    .await
    .expect("make a manager");
}

/// A part of ROVER, checked in (new items are checked out to their author).
async fn checked_in_part(app: &common::TestApp, token: &str, name: &str) -> String {
    let number = app
        .create_item(
            token,
            json!({ "item_type": "part", "name": name, "project": "ROVER" }),
        )
        .await;
    check_in(app, token, &number).await;
    number
}

async fn check_in(app: &common::TestApp, token: &str, number: &str) {
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{number}/revisions/A/checkin"),
            token,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "check in {number}: {}", r.text());
}

async fn item_id(app: &common::TestApp, number: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM items WHERE number = $1")
        .bind(number)
        .fetch_one(&app.pool)
        .await
        .expect("item exists")
}

async fn trash(app: &common::TestApp, token: &str, number: &str, body: Value) -> common::Response {
    app.api(
        Method::POST,
        &format!("/api/v1/items/{number}/trash"),
        token,
        Some(body),
    )
    .await
}

async fn decide(
    app: &common::TestApp,
    token: &str,
    request: &str,
    body: Value,
) -> common::Response {
    app.api(
        Method::POST,
        &format!("/api/v1/archive/requests/{request}/decide"),
        token,
        Some(body),
    )
    .await
}

async fn archive_info(app: &common::TestApp, token: &str, number: &str) -> common::Response {
    app.api(
        Method::GET,
        &format!("/api/v1/items/{number}/archive"),
        token,
        None,
    )
    .await
}

async fn worklist(app: &common::TestApp, token: &str) -> Value {
    let r = app.api(Method::GET, "/api/v1/worklist", token, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    r.json()
}

/// Item numbers of an item list answer.
fn numbers(list: &Value) -> Vec<String> {
    list["items"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|i| i["number"].as_str().unwrap_or_default().to_string())
        .collect()
}

async fn listed(app: &common::TestApp, token: &str, query: &str) -> Vec<String> {
    let r = app
        .api(Method::GET, &format!("/api/v1/items?{query}"), token, None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{query}: {}", r.text());
    numbers(&r.json())
}

/// Titles of a user's notifications, newest first.
async fn notices(app: &common::TestApp, username: &str) -> Vec<String> {
    let actor = app.actor(username).await;
    notifications::list(&app.pool, &actor, false, 50)
        .await
        .expect("list notifications")
        .into_iter()
        .map(|n| format!("{} | {}", n.title, n.body))
        .collect()
}

#[tokio::test]
async fn editors_request_and_managers_decide() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, mona) = app.user_in("mona", Role::Editor, &["ROVER"]).await;
    let (_, vera) = app.user_in("vera", Role::Viewer, &["ROVER"]).await;
    let (_, otto) = app.user_in("otto", Role::Editor, &["ROCKET"]).await;
    make_manager(&app, "mona", "ROVER").await;
    let part = checked_in_part(&app, &erika, "Old bracket").await;
    let id = item_id(&app, &part).await;

    // what the button does for whom
    let r = archive_info(&app, &erika, &part).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["trash_action"], "request", "{}", r.text());
    assert_eq!(r.json()["can_decide"], false);
    assert!(r.json()["archived_at"].is_null());
    let r = archive_info(&app, &mona, &part).await;
    assert_eq!(r.json()["trash_action"], "archive", "{}", r.text());
    assert_eq!(r.json()["can_decide"], true);
    let r = archive_info(&app, &otto, &part).await;
    assert_eq!(r.json()["trash_action"], "refuse", "{}", r.text());
    let r = archive_info(&app, &vera, &part).await;
    assert_eq!(r.json()["trash_action"], "refuse", "{}", r.text());

    // viewers and editors of other groups cannot send it to the trash
    let r = trash(&app, &vera, &part, json!({})).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text());
    let r = trash(&app, &otto, &part, json!({})).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text());
    // an over-long reason is refused before anything happens
    let r = trash(&app, &erika, &part, json!({ "reason": "x".repeat(2001) })).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text());

    // a CAD editor's trash button sends a request
    let r = trash(
        &app,
        &erika,
        &part,
        json!({ "reason": "Replaced by the new bracket" }),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let body = r.json();
    assert_eq!(body["outcome"], "requested", "{body}");
    assert!(body["item"]["archived_at"].is_null(), "not archived yet");
    assert_eq!(body["request"]["requested_by_name"], "erika (test)");
    assert_eq!(body["request"]["reason"], "Replaced by the new bracket");
    assert_eq!(body["request"]["status"], "pending");
    let first = body["request"]["id"].as_str().unwrap().to_string();

    // one open request per item, naming who sent it
    let r = trash(&app, &erika, &part, json!({})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(r.text().contains("by you"), "{}", r.text());
    let (_, emil) = app.user_in("emil", Role::Editor, &["ROVER"]).await;
    let r = trash(&app, &emil, &part, json!({})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(r.text().contains("erika (test)"), "{}", r.text());

    // the request waits in the managers' worklist, marked with its requester
    let w = worklist(&app, &mona).await;
    let to_decide = w["archive_requests_to_decide"].as_array().unwrap();
    assert_eq!(to_decide.len(), 1, "{w}");
    assert_eq!(to_decide[0]["item_number"], part.as_str());
    assert_eq!(to_decide[0]["requested_by_name"], "erika (test)");
    assert_eq!(to_decide[0]["requester_active"], true);
    assert_eq!(to_decide[0]["used_in"], 0);
    assert!(to_decide[0]["checked_out"].is_null());
    let w = worklist(&app, &erika).await;
    assert_eq!(w["archive_requests_to_decide"].as_array().unwrap().len(), 0);
    assert_eq!(w["my_archive_requests"].as_array().unwrap().len(), 1, "{w}");
    let r = app
        .api(Method::GET, "/api/v1/archive/requests", &mona, None)
        .await;
    assert_eq!(
        r.json()["to_decide"].as_array().unwrap().len(),
        1,
        "{}",
        r.text()
    );
    assert!(
        notices(&app, "mona")
            .await
            .iter()
            .any(|n| n.contains(&format!("Trash request for {part}"))
                && n.contains("Replaced by the new bracket")),
        "the managers are told"
    );
    // still in the daily work while undecided
    assert!(listed(&app, &erika, "project=ROVER").await.contains(&part));

    // only managers decide; only the requester withdraws
    let r = decide(&app, &erika, &first, json!({ "decision": "archive" })).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text());
    let r = decide(&app, &mona, &first, json!({ "decision": "maybe" })).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text());
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/archive/requests/{first}/withdraw"),
            &mona,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text());

    // Keep: the requester is told, the request is closed
    let r = decide(
        &app,
        &mona,
        &first,
        json!({ "decision": "keep", "note": "Still on the spare parts list" }),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["status"], "rejected");
    assert_eq!(r.json()["decided_by_name"], "mona (test)");
    assert_eq!(r.json()["decision_note"], "Still on the spare parts list");
    assert!(notices(&app, "erika")
        .await
        .iter()
        .any(|n| n.contains(&format!("{part} is kept")) && n.contains("spare parts")));
    let r = decide(&app, &mona, &first, json!({ "decision": "archive" })).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(r.text().contains("already decided"), "{}", r.text());
    assert_eq!(
        worklist(&app, &mona).await["archive_requests_to_decide"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // a new request after a decision; the requester withdraws it
    let r = trash(&app, &erika, &part, json!({})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let second = r.json()["request"]["id"].as_str().unwrap().to_string();
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/archive/requests/{second}/withdraw"),
            &erika,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["status"], "withdrawn");
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/archive/requests/{second}/withdraw"),
            &erika,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());

    // Archive: the item leaves the daily work, the requester is told
    let r = trash(&app, &erika, &part, json!({ "reason": "Obsolete" })).await;
    let third = r.json()["request"]["id"].as_str().unwrap().to_string();
    let r = decide(&app, &mona, &third, json!({ "decision": "archive" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["status"], "approved");
    let r = archive_info(&app, &erika, &part).await;
    assert!(!r.json()["archived_at"].is_null(), "{}", r.text());
    assert_eq!(
        r.json()["reason"],
        "Obsolete",
        "the request's reason is kept"
    );
    assert_eq!(r.json()["archived_by_name"], "mona (test)");
    assert_eq!(r.json()["history"].as_array().unwrap().len(), 3);
    assert!(!listed(&app, &erika, "project=ROVER").await.contains(&part));
    assert!(notices(&app, "erika")
        .await
        .iter()
        .any(|n| n.contains(&format!("{part} is in the archive"))));
    assert_eq!(
        worklist(&app, &erika).await["my_archive_requests"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let actions = app.audit_actions(id).await;
    for action in [
        "item.archive_request",
        "item.archive_keep",
        "item.archive_withdraw",
        "item.archive",
    ] {
        assert!(actions.iter().any(|a| a == action), "{action}: {actions:?}");
    }
    app.teardown().await;
}

#[tokio::test]
async fn managers_archive_at_once_and_archived_items_leave_the_daily_work() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, mona) = app.user_in("mona", Role::Editor, &["ROVER"]).await;
    make_manager(&app, "mona", "ROVER").await;
    let part = checked_in_part(&app, &erika, "Quokka bracket").await;
    let keep = checked_in_part(&app, &erika, "Quokka clamp").await;
    let id = item_id(&app, &part).await;
    let asm = app
        .create_item(
            &erika,
            json!({ "item_type": "assembly", "name": "Quokka frame", "project": "ROVER" }),
        )
        .await;
    let r = app
        .api(Method::GET, "/api/v1/projects/ROVER/size", &erika, None)
        .await;
    let items_before = r.json()["items"].as_i64().unwrap();

    // a manager's trash button archives at once
    let r = trash(&app, &mona, &part, json!({ "reason": "Old design" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["outcome"], "archived", "{}", r.text());
    assert!(r.json()["request"].is_null());
    assert!(!r.json()["item"]["archived_at"].is_null());
    let r = trash(&app, &mona, &part, json!({})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(r.text().contains("already in the archive"), "{}", r.text());
    let r = trash(&app, &erika, &part, json!({})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());

    // left out of lists, search, suggestions, file browser and group size …
    let list = listed(&app, &erika, "project=ROVER").await;
    assert!(!list.contains(&part) && list.contains(&keep), "{list:?}");
    assert!(!listed(&app, &erika, "q=Quokka").await.contains(&part));
    assert!(!listed(&app, &erika, "q=Quokka&archived=exclude")
        .await
        .contains(&part));
    // … but found on purpose
    assert_eq!(
        listed(&app, &erika, "project=ROVER&archived=only").await,
        vec![part.clone()]
    );
    let all = listed(&app, &erika, "q=Quokka&archived=include").await;
    assert!(all.contains(&part) && all.contains(&keep), "{all:?}");
    let r = app
        .api(Method::GET, "/api/v1/items/suggest?q=Quokka", &erika, None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert!(!r.text().contains(&part), "suggestions: {}", r.text());
    assert!(r.text().contains(&keep), "suggestions: {}", r.text());
    let r = app
        .api(Method::GET, "/api/v1/projects/ROVER/files", &erika, None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert!(!r.text().contains(&part), "file browser: {}", r.text());
    let r = app
        .api(Method::GET, "/api/v1/projects/ROVER/size", &erika, None)
        .await;
    assert_eq!(r.json()["items"].as_i64().unwrap(), items_before - 1);
    // the item itself can still be opened, read-only
    let r = app
        .api(Method::GET, &format!("/api/v1/items/{part}"), &erika, None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert!(!r.json()["item"]["archived_at"].is_null(), "{}", r.text());
    assert_eq!(r.json()["item"]["archive_reason"], "Old design");

    // nothing of it changes
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{part}/revisions/A/checkout"),
            &erika,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(r.text().contains("archived"), "{}", r.text());
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{asm}/revisions/A/bom"),
            &erika,
            Some(json!({ "child": part, "quantity": 2 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(r.text().contains("archive"), "{}", r.text());
    let r = app
        .api(
            Method::PATCH,
            &format!("/api/v1/items/{part}"),
            &erika,
            Some(json!({ "project": "ROVER", "folder": "old" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());

    // restore: managers only, then it is back
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{part}/restore"),
            &erika,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text());
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{part}/restore"),
            &mona,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert!(r.json()["archived_at"].is_null(), "{}", r.text());
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{part}/restore"),
            &mona,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(listed(&app, &erika, "project=ROVER").await.contains(&part));
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{asm}/revisions/A/bom"),
            &erika,
            Some(json!({ "child": part, "quantity": 2 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());

    let actions = app.audit_actions(id).await;
    assert!(actions.iter().any(|a| a == "item.archive"), "{actions:?}");
    assert!(actions.iter().any(|a| a == "item.restore"), "{actions:?}");
    app.teardown().await;
}

#[tokio::test]
async fn checked_out_items_open_changes_and_used_items_wait() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, mona) = app.user_in("mona", Role::Editor, &["ROVER"]).await;
    make_manager(&app, "mona", "ROVER").await;

    // a checked-out item: a request is possible, archiving waits
    let held = app
        .create_item(
            &erika,
            json!({ "item_type": "part", "name": "Held part", "project": "ROVER" }),
        )
        .await;
    let r = archive_info(&app, &mona, &held).await;
    let blockers = r.json()["blockers"].clone();
    assert_eq!(blockers.as_array().unwrap().len(), 1, "{blockers}");
    assert!(blockers[0]
        .as_str()
        .unwrap()
        .contains("checked out by erika (test)"));
    let r = trash(&app, &mona, &held, json!({})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(r.text().contains("checked out"), "{}", r.text());
    let r = trash(&app, &erika, &held, json!({})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let request = r.json()["request"]["id"].as_str().unwrap().to_string();
    let w = worklist(&app, &mona).await;
    assert_eq!(
        w["archive_requests_to_decide"][0]["checked_out"], "A by erika (test)",
        "{w}"
    );
    let r = decide(&app, &mona, &request, json!({ "decision": "archive" })).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    // the refused decision leaves the request open; Keep still works
    let r = archive_info(&app, &mona, &held).await;
    assert_eq!(r.json()["request"]["status"], "pending", "{}", r.text());
    check_in(&app, &erika, &held).await;
    let r = decide(&app, &mona, &request, json!({ "decision": "archive" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());

    // an open change order
    let part = app
        .create_item(
            &erika,
            json!({ "item_type": "part", "name": "Changing part", "project": "ROVER" }),
        )
        .await;
    check_in(&app, &erika, &part).await;
    let r = app
        .api(
            Method::POST,
            "/api/v1/changes",
            &erika,
            Some(json!({ "title": "Rework" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let change = r.json()["number"].as_str().unwrap().to_string();
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/changes/{change}/items"),
            &erika,
            Some(json!({ "item": part })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let r = trash(&app, &mona, &part, json!({})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(r.text().contains(&change), "{}", r.text());

    // an item that a non-archived assembly uses: only with confirm_used
    let bolt = app
        .create_item(
            &erika,
            json!({ "item_type": "part", "name": "Used bolt", "project": "ROVER" }),
        )
        .await;
    check_in(&app, &erika, &bolt).await;
    let asm = app
        .create_item(
            &erika,
            json!({ "item_type": "assembly", "name": "Wheel", "project": "ROVER" }),
        )
        .await;
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{asm}/revisions/A/bom"),
            &erika,
            Some(json!({ "child": bolt, "quantity": 4 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let r = archive_info(&app, &mona, &bolt).await;
    assert_eq!(r.json()["used_in_total"], 1, "{}", r.text());
    assert_eq!(r.json()["used_in"][0], asm.as_str());
    let r = trash(&app, &mona, &bolt, json!({})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(
        r.text().contains("still used by 1 item") && r.text().contains(&asm),
        "{}",
        r.text()
    );
    // a request records it, the manager confirms when deciding
    let r = trash(&app, &erika, &bolt, json!({})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let request = r.json()["request"]["id"].as_str().unwrap().to_string();
    assert_eq!(r.json()["request"]["used_in"], 1, "{}", r.text());
    let r = decide(&app, &mona, &request, json!({ "decision": "archive" })).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    let r = decide(
        &app,
        &mona,
        &request,
        json!({ "decision": "archive", "confirm_used": true }),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["status"], "approved");
    // the assembly keeps its line; the desktop learns the item is still used
    let r = app
        .api(
            Method::POST,
            "/api/v1/archive/lookup",
            &erika,
            Some(json!({ "numbers": [bolt, asm, part] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let archived = r.json()["archived"].as_array().unwrap().clone();
    assert_eq!(archived.len(), 1, "{archived:?}");
    assert_eq!(archived[0]["number"], bolt.as_str());
    assert_eq!(archived[0]["used_in"], 1);
    assert_eq!(archived[0]["project_code"], "ROVER");
    assert_eq!(archived[0]["archived_by_name"], "mona (test)");
    app.teardown().await;
}

#[tokio::test]
async fn hidden_groups_offboarded_requesters_and_administrators() {
    let app = app_or_skip!();
    let (_, erika) = app.user("erika", Role::Editor).await;
    let (_, nina) = app.user("nina", Role::Editor).await;
    let (_, otto) = app.user_in("otto", Role::Editor, &["ROVER"]).await;
    let (_, root) = app.user("root", Role::Admin).await;
    let r = app
        .api(
            Method::POST,
            "/api/v1/projects",
            &erika,
            Some(json!({ "code": "NTK", "name": "Need to know", "visibility": "restricted" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let nina_actor = app.actor("nina").await;
    sqlx::query(
        "INSERT INTO project_members (project_id, user_id)
         SELECT id, $1 FROM projects WHERE code = 'NTK'",
    )
    .bind(nina_actor.id)
    .execute(&app.pool)
    .await
    .unwrap();
    let secret = app
        .create_item(
            &nina,
            json!({ "item_type": "part", "name": "Secret part", "project": "NTK" }),
        )
        .await;
    check_in(&app, &nina, &secret).await;
    let r = trash(
        &app,
        &nina,
        &secret,
        json!({ "reason": "no longer needed" }),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["outcome"], "requested");
    let request = r.json()["request"]["id"].as_str().unwrap().to_string();

    // outsiders: hidden like a missing item, in every channel
    let r = archive_info(&app, &otto, &secret).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text());
    let r = trash(&app, &otto, &secret, json!({})).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text());
    let r = decide(&app, &otto, &request, json!({ "decision": "keep" })).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text());
    assert!(!r.text().contains(&secret), "{}", r.text());
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/archive/requests/{request}/withdraw"),
            &otto,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text());
    let w = worklist(&app, &otto).await;
    assert!(!w.to_string().contains(&secret), "{w}");
    let r = app
        .api(
            Method::POST,
            "/api/v1/archive/lookup",
            &otto,
            Some(json!({ "numbers": [secret] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["archived"].as_array().unwrap().len(), 0);

    // the requester is offboarded: the request stays, marked, for the manager
    sqlx::query("UPDATE users SET active = FALSE WHERE username = 'nina'")
        .execute(&app.pool)
        .await
        .unwrap();
    let w = worklist(&app, &erika).await;
    let to_decide = w["archive_requests_to_decide"].as_array().unwrap();
    assert_eq!(to_decide.len(), 1, "{w}");
    assert_eq!(to_decide[0]["requester_active"], false);
    assert_eq!(to_decide[0]["requested_by_name"], "nina (test)");
    let r = decide(&app, &erika, &request, json!({ "decision": "keep" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());

    // administrators archive at once and see every group's requests
    let open = checked_in_part(&app, &otto, "Plain part").await;
    let r = trash(&app, &otto, &open, json!({})).await;
    assert_eq!(r.json()["outcome"], "requested", "{}", r.text());
    let w = worklist(&app, &root).await;
    assert!(
        w["archive_requests_to_decide"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["item_number"] == open.as_str()),
        "{w}"
    );
    // ROVER has no manager: the administrators are told
    assert!(notices(&app, "root")
        .await
        .iter()
        .any(|n| n.contains(&format!("Trash request for {open}"))));
    let other = checked_in_part(&app, &otto, "Other part").await;
    let r = trash(&app, &root, &other, json!({})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["outcome"], "archived", "{}", r.text());
    // an administrator archiving an item with an open request approves it
    let r = trash(&app, &root, &open, json!({})).await;
    assert_eq!(r.json()["outcome"], "archived", "{}", r.text());
    let r = archive_info(&app, &otto, &open).await;
    let history = r.json()["history"].clone();
    assert_eq!(history[0]["status"], "approved", "{history}");
    assert_eq!(history[0]["decided_by_name"], "root (test)");
    assert!(notices(&app, "otto")
        .await
        .iter()
        .any(|n| n.contains(&format!("{open} is in the archive"))));
    app.teardown().await;
}

#[tokio::test]
async fn the_lookup_takes_a_bounded_list() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let r = app
        .api(
            Method::POST,
            "/api/v1/archive/lookup",
            &erika,
            Some(json!({ "numbers": [] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["archived"], json!([]));
    let many: Vec<String> = (0..5001).map(|i| format!("N-{i}")).collect();
    let r = app
        .api(
            Method::POST,
            "/api/v1/archive/lookup",
            &erika,
            Some(json!({ "numbers": many })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text());
    let r = app
        .api(
            Method::POST,
            "/api/v1/archive/lookup",
            &erika,
            Some(json!({})),
        )
        .await;
    assert!(r.status.is_client_error(), "{} {}", r.status, r.text());
    app.teardown().await;
}

#[tokio::test]
async fn the_web_ui_sends_to_trash_decides_and_restores() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, _mona) = app.user_in("mona", Role::Editor, &["ROVER"]).await;
    make_manager(&app, "mona", "ROVER").await;
    let part = checked_in_part(&app, &erika, "Web bracket").await;
    let id = item_id(&app, &part).await;
    let revision: Uuid = sqlx::query_scalar("SELECT id FROM revisions WHERE item_id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let page = format!("/revisions/{revision}");
    let erika_cookie = app.login("erika").await;
    let mona_cookie = app.login("mona").await;

    // the revision page offers the trash button
    let r = app.get_page(&page, Some(&erika_cookie)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.text().contains("Send to trash"), "the button is there");

    // a CAD editor sends it to the trash
    let r = app
        .post_form(
            &format!("/items/{id}/trash"),
            Some(&erika_cookie),
            Some(ORIGIN),
            &[("reason", "Replaced"), ("back", &page)],
        )
        .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.text());
    let r = app.get_page(&page, Some(&erika_cookie)).await;
    assert!(r.text().contains("Trash request"), "{}", r.text());

    // the manager sees it on /archive with the requester, and keeps it
    let r = app.get_page("/archive", Some(&mona_cookie)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.text().contains(&part) && r.text().contains("erika (test)"));
    // a form without a decision decides nothing
    let r = app
        .post_form(
            &format!("/items/{id}/archive/decide"),
            Some(&mona_cookie),
            Some(ORIGIN),
            &[("back", &page)],
        )
        .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.text());
    let w = worklist(&app, &erika).await;
    assert_eq!(w["my_archive_requests"].as_array().unwrap().len(), 1, "{w}");
    let r = app
        .post_form(
            &format!("/items/{id}/archive/decide"),
            Some(&mona_cookie),
            Some(ORIGIN),
            &[("decision", "keep"), ("back", &page)],
        )
        .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.text());
    let w = worklist(&app, &erika).await;
    assert_eq!(w["my_archive_requests"].as_array().unwrap().len(), 0, "{w}");

    // the manager archives directly, then restores
    let r = app
        .post_form(
            &format!("/items/{id}/trash"),
            Some(&mona_cookie),
            Some(ORIGIN),
            &[("back", &page)],
        )
        .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.text());
    let r = app.get_page(&page, Some(&mona_cookie)).await;
    assert!(
        r.text().contains("Restore from the archive"),
        "{}",
        r.text()
    );
    let r = app
        .get_page("/items?archived=only", Some(&mona_cookie))
        .await;
    assert!(r.text().contains(&part), "the archive view lists it");
    let r = app.get_page("/items", Some(&mona_cookie)).await;
    assert!(!r.text().contains(&part), "the item list leaves it out");
    let r = app
        .post_form(
            &format!("/items/{id}/restore"),
            Some(&mona_cookie),
            Some(ORIGIN),
            &[("back", &page)],
        )
        .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.text());
    let r = app.get_page("/items", Some(&mona_cookie)).await;
    assert!(r.text().contains(&part), "restored");
    app.teardown().await;
}

// ---------------------------------------------------------------------------
// Archived items in the file browser (#652)
// ---------------------------------------------------------------------------

/// Who looks into ROVER: username, role, groups, the group they manage, and
/// whether the archived items of ROVER are for them.
type Browser = (
    &'static str,
    Role,
    &'static [&'static str],
    Option<&'static str>,
    bool,
);

const BROWSERS: [Browser; 6] = [
    ("vera", Role::Viewer, &["ROVER"], None, false),
    // a viewer marked as manager manages nothing
    ("victor", Role::Viewer, &["ROVER"], Some("ROVER"), false),
    ("erika", Role::Editor, &["ROVER", "ROCKET"], None, false),
    (
        "rolf",
        Role::Editor,
        &["ROVER", "ROCKET"],
        Some("ROCKET"),
        false,
    ),
    ("mona", Role::Editor, &["ROVER"], Some("ROVER"), true),
    ("root", Role::Admin, &[], None, true),
];

/// The users of [`BROWSERS`] and the items they look for, all named *Quokka …*.
struct BrowserCase {
    /// Username, token, whether they may see archived items of ROVER.
    users: Vec<(&'static str, String, bool)>,
    /// In ROVER, not archived, without a file.
    kept: String,
    /// In ROVER, archived; its one file is in the folder `frame`.
    old: String,
    /// In ROCKET, archived.
    other: String,
    /// Without a project group, archived.
    loose: String,
}

impl BrowserCase {
    fn token(&self, username: &str) -> &str {
        let user = self.users.iter().find(|u| u.0 == username);
        &user.expect("a user of BROWSERS").1
    }
}

async fn browser_case(app: &common::TestApp) -> BrowserCase {
    let mut case = BrowserCase {
        users: Vec::new(),
        kept: String::new(),
        old: String::new(),
        other: String::new(),
        loose: String::new(),
    };
    for (name, role, groups, manages, may) in BROWSERS {
        let (_, token) = app.user_in(name, role, groups).await;
        if let Some(code) = manages {
            make_manager(app, name, code).await;
        }
        case.users.push((name, token, may));
    }
    let (erika, root) = (
        case.token("erika").to_string(),
        case.token("root").to_string(),
    );
    case.kept = checked_in_part(app, &erika, "Quokka clamp").await;
    case.old = app
        .create_item(
            &erika,
            json!({ "item_type": "part", "name": "Quokka bracket", "project": "ROVER" }),
        )
        .await;
    let r = app
        .api_multipart(
            &format!("/api/v1/items/{}/revisions/A/files", case.old),
            &erika,
            &[("bracket.txt", b"old".as_slice())],
            &[("folder", "frame")],
        )
        .await;
    assert!(r.status.is_success(), "upload: {}", r.text());
    check_in(app, &erika, &case.old).await;
    case.other = app
        .create_item(
            &erika,
            json!({ "item_type": "part", "name": "Quokka nozzle", "project": "ROCKET" }),
        )
        .await;
    check_in(app, &erika, &case.other).await;
    case.loose = checked_in_part(app, &erika, "Quokka jig").await;
    for number in [&case.old, &case.other, &case.loose] {
        let r = trash(app, &root, number, json!({})).await;
        assert_eq!(r.status, StatusCode::OK, "{number}: {}", r.text());
        assert_eq!(r.json()["outcome"], "archived", "{}", r.text());
    }
    sqlx::query("UPDATE items SET project_id = NULL WHERE number = $1")
        .bind(&case.loose)
        .execute(&app.pool)
        .await
        .expect("take the item out of its group");
    case
}

/// One folder of ROVER in the file browser, as `token` gets it.
async fn browse(app: &common::TestApp, token: &str, query: &str) -> Value {
    let path = format!("/api/v1/projects/ROVER/files{query}");
    let r = app.api(Method::GET, &path, token, None).await;
    assert_eq!(r.status, StatusCode::OK, "{path}: {}", r.text());
    r.json()
}

/// The item numbers of a file browser answer.
fn browsed(level: &Value) -> Vec<String> {
    level["entries"]
        .as_array()
        .unwrap_or_else(|| panic!("{level}"))
        .iter()
        .map(|e| e["item_number"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// A page as the session `cookie` sees it.
async fn page_text(app: &common::TestApp, uri: &str, cookie: &str) -> String {
    let r = app.get_page(uri, Some(cookie)).await;
    assert_eq!(r.status, StatusCode::OK, "{uri}: {}", r.text());
    r.text()
}

/// `GET /projects/{code}/files`: archived items are left out for everybody
/// and come on request to who restores them – managers of the group and
/// administrators. The answer says whether they are shown and whether the
/// caller may ask; for the others the parameter does nothing.
#[tokio::test]
async fn the_file_browser_lists_archived_items_for_managers_on_request() {
    let app = app_or_skip!();
    let case = browser_case(&app).await;
    let kept = vec![case.kept.clone()];
    for (who, token, may) in &case.users {
        let may = *may;
        let top = browse(&app, token, "").await;
        assert_eq!(browsed(&top), kept, "{who}: {top}");
        assert!(top["entries"][0]["archived_at"].is_null(), "{who}: {top}");
        assert_eq!(top["folders"], json!([]), "{who}: {top}");
        assert_eq!(top["archived_shown"], json!(false), "{who}: {top}");
        assert_eq!(top["can_show_archived"], json!(may), "{who}: {top}");
        // the same people who restore the item
        let info = archive_info(&app, token, &case.old).await;
        assert_eq!(
            info.json()["can_decide"],
            json!(may),
            "{who}: {}",
            info.text()
        );

        let top = browse(&app, token, "?archived=include").await;
        let frame = browse(&app, token, "?folder=frame&archived=include").await;
        assert_eq!(top["archived_shown"], json!(may), "{who}: {top}");
        assert_eq!(top["can_show_archived"], json!(may), "{who}: {top}");
        assert_eq!(browsed(&top), kept, "{who}: {top}");
        if may {
            // the counts of the folders follow
            assert_eq!(top["folders"][0]["name"], "frame", "{who}: {top}");
            assert_eq!(top["folders"][0]["files"], json!(1), "{who}: {top}");
            assert_eq!(browsed(&frame), vec![case.old.clone()], "{who}: {frame}");
            assert_eq!(frame["total"], json!(1), "{who}: {frame}");
            let entry = &frame["entries"][0];
            assert!(entry["archived_at"].is_string(), "{who}: {frame}");
        } else {
            assert_eq!(top["folders"], json!([]), "{who}: {top}");
            assert!(browsed(&frame).is_empty(), "{who}: {frame}");
            assert_eq!(frame["total"], json!(0), "{who}: {frame}");
        }
        // only `include` switches them on
        let only = browse(&app, token, "?archived=only").await;
        assert_eq!(only["archived_shown"], json!(false), "{who}: {only}");
        assert_eq!(browsed(&only), kept, "{who}: {only}");
    }
    app.teardown().await;
}

/// A restricted group that keeps administrators out (`admin_read` none):
/// asking for archived items widens what is listed, never what may be read.
#[tokio::test]
async fn archived_items_of_a_hidden_group_stay_hidden_from_an_administrator() {
    let app = app_or_skip!();
    let case = browser_case(&app).await;
    let rover = app.project_id("ROVER").await;
    let old_id = item_id(&app, &case.old).await;
    for sql in [
        "UPDATE projects SET visibility = 'restricted' WHERE id = $1",
        "INSERT INTO project_policies (project_id, admin_read) VALUES ($1, 'none')",
    ] {
        sqlx::query(sql)
            .bind(rover)
            .execute(&app.pool)
            .await
            .expect("restrict the group");
    }
    let path = "/api/v1/projects/ROVER/files?folder=frame&archived=include";
    let r = app.api(Method::GET, path, case.token("root"), None).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text());
    let cookie = app.login("root").await;
    let search = "/vault?q=Quokka&archived=include";
    let html = page_text(&app, search, &cookie).await;
    assert!(html.contains(&case.other), "of a group they can read");
    assert!(!html.contains(&case.old) && !html.contains(&case.kept));
    let uri = format!(
        "/live/matches?page={}&ids={old_id}",
        teamcraft::util::pct_encode(search)
    );
    let r = app.get_page(&uri, Some(&cookie)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["matches"], json!([]), "{}", r.text());
    // the manager of the group still gets them
    let frame = browse(&app, case.token("mona"), "?folder=frame&archived=include").await;
    assert_eq!(browsed(&frame), vec![case.old.clone()], "{frame}");
    app.teardown().await;
}

/// The vault page: every visit starts without archived items, the switch is
/// offered to who may use it and carried by the links of the page, the counts
/// follow it, a list across groups shows a manager the archived items of their
/// own groups only, and the live updates of the page follow the same rule.
#[tokio::test]
async fn the_vault_page_shows_archived_items_to_managers_on_request() {
    let app = app_or_skip!();
    let case = browser_case(&app).await;
    let rover = app.project_id("ROVER").await;
    let old_id = item_id(&app, &case.old).await;
    let folder = format!("/vault?folder={rover}");
    let with_archived = format!("{folder}&archived=include");
    let counted =
        |n: i32| format!("<span class=\"id\">ROVER</span> <span class=\"count\">{n}</span>");
    for (who, _, may) in &case.users {
        let (who, may) = (*who, *may);
        let cookie = app.login(who).await;
        let html = page_text(&app, &folder, &cookie).await;
        assert!(html.contains(&case.kept), "{who}");
        assert!(!html.contains(&case.old), "{who}: left out");
        assert!(html.contains(&counted(1)), "{who}: not counted");
        assert_eq!(html.contains(">Show archived items</a>"), may, "{who}");

        let html = page_text(&app, &with_archived, &cookie).await;
        assert!(html.contains(&case.kept), "{who}");
        assert_eq!(html.contains(&case.old), may, "{who}");
        assert_eq!(html.contains("badge-archived"), may, "{who}");
        assert_eq!(html.contains(">Hide archived items</a>"), may, "{who}");
        assert!(html.contains(&counted(if may { 2 } else { 1 })), "{who}");
        // carried on for who manages any group, dropped for everybody else
        let carried = html.contains("href=\"/vault?folder=mine&amp;archived=include\"");
        assert_eq!(carried, may || who == "rolf", "{who}");

        // across groups: a manager only the archived items of their own group
        let html = page_text(&app, "/vault?q=Quokka&archived=include", &cookie).await;
        assert!(html.contains(&case.kept), "{who}");
        assert_eq!(html.contains(&case.old), may, "{who}");
        let of_rocket = who == "rolf" || who == "root";
        assert_eq!(html.contains(&case.other), of_rocket, "{who}");
        assert_eq!(html.contains(&case.loose), who == "root", "{who}");
        let html = page_text(&app, "/vault?q=Quokka", &cookie).await;
        for number in [&case.old, &case.other, &case.loose] {
            assert!(!html.contains(number.as_str()), "{who}: {number}");
        }
        // without a project group: administrators only
        let html = page_text(&app, "/vault?folder=none&archived=include", &cookie).await;
        assert_eq!(html.contains(&case.loose), who == "root", "{who}");

        // the live updates of the page: which changed items it lists
        for (page, listed) in [(&folder, false), (&with_archived, may)] {
            let uri = format!(
                "/live/matches?page={}&ids={old_id}",
                teamcraft::util::pct_encode(page)
            );
            let r = app.get_page(&uri, Some(&cookie)).await;
            assert_eq!(r.status, StatusCode::OK, "{who} {page}: {}", r.text());
            let expected = if listed { json!([old_id]) } else { json!([]) };
            assert_eq!(r.json()["matches"], expected, "{who} {page}");
        }
    }
    app.teardown().await;
}

/// The archived item in the vault: a favorite folder leaves it out like the
/// other folders (the user's own list keeps it), its detail pane says why
/// nothing can be done, and a manager restores it from there.
#[tokio::test]
async fn an_archived_item_in_the_vault_is_read_only_until_a_manager_restores_it() {
    let app = app_or_skip!();
    let case = browser_case(&app).await;
    let (erika, mona) = (app.login("erika").await, app.login("mona").await);
    for user in ["erika", "mona"] {
        let path = format!("/api/v1/items/{}/favorite", case.old);
        let r = app.api(Method::POST, &path, case.token(user), None).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text());
        let r = app
            .api(Method::GET, "/api/v1/favorites", case.token(user), None)
            .await;
        assert_eq!(r.json()[0]["number"], json!(case.old), "{}", r.text());
        assert!(r.json()[0]["archived_at"].is_string(), "{}", r.text());
    }
    for (cookie, may) in [(&erika, false), (&mona, true)] {
        let html = page_text(&app, "/vault?folder=favorites", cookie).await;
        assert!(!html.contains(&case.old));
        let html = page_text(&app, "/vault?folder=favorites&archived=include", cookie).await;
        assert_eq!(html.contains(&case.old), may);
    }

    let old_id = item_id(&app, &case.old).await;
    let revision: Uuid = sqlx::query_scalar("SELECT id FROM revisions WHERE item_id = $1")
        .bind(old_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let rover = app.project_id("ROVER").await;
    let folder = format!("/vault?folder={rover}");
    let selected = format!("{folder}&archived=include&rev={revision}");
    for (cookie, may) in [(&erika, false), (&mona, true)] {
        let html = page_text(&app, &selected, cookie).await;
        assert!(html.contains("is in the archive"), "{html}");
        assert!(!html.contains("/checkout?back="), "nothing to check out");
        assert_eq!(html.contains("Restore from the archive"), may);
    }
    let restore = format!("/items/{old_id}/restore");
    let back = [("back", selected.as_str())];
    let r = app
        .post_form(&restore, Some(&mona), Some(ORIGIN), &back)
        .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.text());
    assert_eq!(r.header("location").as_deref(), Some(selected.as_str()));
    let html = page_text(&app, &folder, &mona).await;
    assert!(html.contains(&case.old), "restored: listed for everybody");
    app.teardown().await;
}

/// Item numbers of the checks in a user's worklist.
async fn checks(app: &common::TestApp, token: &str) -> Vec<String> {
    worklist(app, token).await["impacts"]
        .as_array()
        .expect("impacts")
        .iter()
        .map(|i| i["item_number"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[tokio::test]
async fn archived_dependents_are_not_checked_until_they_are_restored() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, mona) = app.user_in("mona", Role::Editor, &["ROVER"]).await;
    make_manager(&app, "mona", "ROVER").await;
    // part <- frame (goes to the archive) <- rover
    let part = checked_in_part(&app, &erika, "Bracket").await;
    let mut child = part.clone();
    let mut assemblies = Vec::new();
    for name in ["Old frame", "Rover"] {
        let number = app
            .create_item(
                &erika,
                json!({ "item_type": "assembly", "name": name, "project": "ROVER" }),
            )
            .await;
        let r = app
            .api(
                Method::POST,
                &format!("/api/v1/items/{number}/revisions/A/bom"),
                &erika,
                Some(json!({ "child": child, "quantity": 1, "find_number": 10 })),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
        check_in(&app, &erika, &number).await;
        child = number.clone();
        assemblies.push(number);
    }
    let (frame, rover) = (&assemblies[0], &assemblies[1]);
    let r = trash(&app, &mona, frame, json!({ "confirm_used": true })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["outcome"], "archived", "{}", r.text());

    // the impact analysis leaves the archived frame out, not what uses it
    let change = app
        .submit_change(&erika, "Release", &[&part], &["mona"])
        .await;
    let r = app
        .api(
            Method::GET,
            &format!("/api/v1/changes/{change}/impact"),
            &erika,
            None,
        )
        .await;
    let listed: Vec<String> = r
        .json()
        .as_array()
        .expect("dependents")
        .iter()
        .map(|d| d["item_number"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(listed, vec![rover.clone()], "{}", r.text());

    // the release asks nobody to check the frame
    let r = app.review(&change, &mona, "approve", "").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["change"]["status"], "released", "{}", r.text());
    assert_eq!(checks(&app, &erika).await, Vec::<String>::new());
    assert!(
        !notices(&app, "erika")
            .await
            .iter()
            .any(|n| n.contains("Check needed")),
        "no notification about an archived item"
    );

    // restored, the check waits in the worklist; archived again, it is gone
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{frame}/restore"),
            &mona,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(checks(&app, &erika).await, vec![frame.clone()]);
    let r = trash(&app, &mona, frame, json!({ "confirm_used": true })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(checks(&app, &erika).await, Vec::<String>::new());
    app.teardown().await;
}
