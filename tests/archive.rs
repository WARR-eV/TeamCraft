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
