//! Moving files to other folders of their group (`POST /api/v1/files/move`,
//! `services::moves`): the preview, all-or-nothing, no check-out needed, the
//! refusals (locked by somebody else or by oneself, released, older revision,
//! name taken, two files to one place), Undo, the item folder that follows,
//! and hidden groups.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use teamcraft::domain::Role;

macro_rules! app_or_skip {
    () => {
        match common::setup().await {
            Some(app) => app,
            None => return,
        }
    };
}

/// Creates an item of `item_type` in ROVER, in `folder`, with one file `name` there
/// and checks it in (no lock left). Returns the item number and file id.
async fn item_with_file(
    app: &common::TestApp,
    token: &str,
    item_type: &str,
    name: &str,
    folder: &str,
) -> (String, String) {
    let r = app
        .api(
            Method::POST,
            "/api/v1/items",
            token,
            Some(json!({ "item_type": item_type, "name": name, "project": "ROVER", "folder": folder })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let number = r.json()["item_number"].as_str().unwrap().to_string();
    let rev = format!("/api/v1/items/{number}/revisions/A");
    let r = app
        .api_multipart(
            &format!("{rev}/files"),
            token,
            &[(name, format!("content of {name}").as_bytes())],
            &[("folder", folder)],
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let file = r.json()[0]["id"].as_str().unwrap().to_string();
    let r = app
        .api_multipart(&format!("{rev}/checkin"), token, &[], &[])
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    (number, file)
}

async fn folder_of(app: &common::TestApp, token: &str, file: &str) -> String {
    let r = app
        .api(Method::GET, &format!("/api/v1/files/{file}"), token, None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    r.json()["folder"].as_str().unwrap().to_string()
}

async fn item_folder(app: &common::TestApp, token: &str, number: &str) -> String {
    let r = app
        .api(Method::GET, &format!("/api/v1/items/{number}"), token, None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    r.json()["item"]["folder"].as_str().unwrap().to_string()
}

async fn mv(app: &common::TestApp, token: &str, files: Value, dry_run: bool) -> common::Response {
    app.api(
        Method::POST,
        "/api/v1/files/move",
        token,
        Some(json!({ "files": files, "dry_run": dry_run })),
    )
    .await
}

fn statuses(plan: &Value) -> Vec<String> {
    plan["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["status"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn files_move_with_a_preview_and_can_be_moved_back() {
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (magnet, magnet_file) = item_with_file(&app, &max, "part", "Magnet.ipt", "Design").await;
    let (_, holder_file) = item_with_file(&app, &max, "part", "Holder.ipt", "Design").await;

    // the preview changes nothing and needs no check-out
    let files = json!([
        { "file": magnet_file, "folder": "Design/Brake" },
        { "file": holder_file, "folder": "\\Design\\Brake\\" }
    ]);
    let r = mv(&app, &max, files.clone(), true).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let plan = r.json();
    assert_eq!(statuses(&plan), vec!["move", "move"]);
    assert_eq!(plan["moving"], 2);
    assert_eq!(plan["refused"], 0);
    assert_eq!(plan["applied"], false);
    assert_eq!(plan["lines"][0]["from"], "Design");
    assert_eq!(plan["lines"][1]["to"], "Design/Brake", "normalised");
    assert_eq!(plan["new_folders"], json!(["ROVER/Design/Brake"]));
    assert_eq!(folder_of(&app, &max, &magnet_file).await, "Design");

    // the move itself
    let r = mv(&app, &max, files, false).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let plan = r.json();
    assert_eq!(plan["applied"], true);
    assert_eq!(plan["moving"], 2);
    assert_eq!(folder_of(&app, &max, &magnet_file).await, "Design/Brake");
    assert_eq!(folder_of(&app, &max, &holder_file).await, "Design/Brake");
    // the item folder was the folder its only file left: it follows
    assert_eq!(item_folder(&app, &max, &magnet).await, "Design/Brake");
    assert!(plan["items_following"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n == magnet.as_str()));
    // no lock was taken or left
    let r = app
        .api(
            Method::GET,
            &format!("/api/v1/items/{magnet}/revisions/A"),
            &max,
            None,
        )
        .await;
    assert!(
        r.json()["revision"]["checked_out_by"].is_null(),
        "{}",
        r.text()
    );
    let rev_id = r.json()["revision"]["id"].as_str().unwrap().to_string();
    let actions = app
        .audit_actions(uuid::Uuid::parse_str(&rev_id).unwrap())
        .await;
    assert!(actions.iter().any(|a| a == "file.folder"), "{actions:?}");

    // the same request again: nothing to do
    let r = mv(
        &app,
        &max,
        json!([{ "file": magnet_file, "folder": "Design/Brake" }]),
        false,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(statuses(&r.json()), vec!["unchanged"]);

    // Undo = the same call with the old folders
    let undo: Vec<Value> = plan["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| json!({ "file": l["file_id"], "folder": l["from"] }))
        .collect();
    let r = mv(&app, &max, Value::Array(undo), false).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(folder_of(&app, &max, &magnet_file).await, "Design");
    assert_eq!(folder_of(&app, &max, &holder_file).await, "Design");
    assert_eq!(item_folder(&app, &max, &magnet).await, "Design");
}

#[tokio::test]
async fn a_move_is_all_or_nothing_and_names_what_cannot_move() {
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, free_file) = item_with_file(&app, &max, "part", "Free.ipt", "Design").await;
    let (locked, locked_file) = item_with_file(&app, &max, "part", "Locked.ipt", "Design").await;
    let (_, taken_file) = item_with_file(&app, &max, "part", "Taken.ipt", "Design").await;
    let (_, _) = item_with_file(&app, &max, "part", "Taken.ipt", "Other").await;

    // erika holds the lock of one of them
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{locked}/revisions/A/checkout"),
            &erika,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());

    let files = json!([
        { "file": free_file, "folder": "Other" },
        { "file": locked_file, "folder": "Other" },
        { "file": taken_file, "folder": "other" }
    ]);
    let r = mv(&app, &max, files.clone(), true).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let plan = r.json();
    assert_eq!(statuses(&plan), vec!["move", "refused", "refused"]);
    assert_eq!(plan["moving"], 1);
    assert_eq!(plan["refused"], 2);
    let why_locked = plan["lines"][1]["reason"].as_str().unwrap();
    assert!(why_locked.contains("checked out by"), "{why_locked}");
    let why_taken = plan["lines"][2]["reason"].as_str().unwrap();
    assert!(why_taken.contains("already belongs to"), "{why_taken}");

    // applying the whole request moves nothing
    let r = mv(&app, &max, files, false).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert!(r.text().contains("Nothing was moved"), "{}", r.text());
    assert_eq!(folder_of(&app, &max, &free_file).await, "Design");

    // the movable one alone moves
    let r = mv(
        &app,
        &max,
        json!([{ "file": free_file, "folder": "Other" }]),
        false,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(folder_of(&app, &max, &free_file).await, "Other");
}

#[tokio::test]
async fn the_files_of_my_own_check_out_do_not_move_on_the_server() {
    // they are moved in the working folder; the check-in takes the folder
    // along (desktop/src/localmove.rs, PATCH /files/{id})
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (number, file) = item_with_file(&app, &max, "part", "Mine.ipt", "Design").await;
    let checkout = format!("/api/v1/items/{number}/revisions/A/checkout");
    let r = app.api(Method::POST, &checkout, &max, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());

    let files = json!([{ "file": file, "folder": "Other" }]);
    let r = mv(&app, &max, files.clone(), true).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let plan = r.json();
    assert_eq!(statuses(&plan), vec!["refused"]);
    let why = plan["lines"][0]["reason"].as_str().unwrap();
    assert!(why.contains("checked out by you"), "{why}");
    assert!(why.contains("working folder"), "{why}");
    let r = mv(&app, &max, files.clone(), false).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert_eq!(folder_of(&app, &max, &file).await, "Design");

    // inside the check-out the folder changes with the file (what the
    // desktop app's check-in does for a file moved in the working folder)
    let r = app
        .api(
            Method::PATCH,
            &format!("/api/v1/files/{file}"),
            &max,
            Some(json!({ "folder": "Other" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(folder_of(&app, &max, &file).await, "Other");

    // checked in: Move to… works again
    let r = app
        .api_multipart(
            &format!("/api/v1/items/{number}/revisions/A/checkin"),
            &max,
            &[],
            &[],
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let r = mv(
        &app,
        &max,
        json!([{ "file": file, "folder": "Design" }]),
        false,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(folder_of(&app, &max, &file).await, "Design");
}

#[tokio::test]
async fn two_files_of_one_name_cannot_move_to_one_place_but_may_swap() {
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (_, a) = item_with_file(&app, &max, "part", "Plate.ipt", "Left").await;
    let (_, b) = item_with_file(&app, &max, "part", "Plate.ipt", "Right").await;

    // both to one folder: the second is refused
    let r = mv(
        &app,
        &max,
        json!([{ "file": a, "folder": "Both" }, { "file": b, "folder": "Both" }]),
        true,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(statuses(&r.json()), vec!["move", "refused"]);

    // swapping the two places is fine: each leaves the place the other gets
    let r = mv(
        &app,
        &max,
        json!([{ "file": a, "folder": "Right" }, { "file": b, "folder": "Left" }]),
        false,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(folder_of(&app, &max, &a).await, "Right");
    assert_eq!(folder_of(&app, &max, &b).await, "Left");
}

/// The place of a file of an archived item is free (#653).
#[tokio::test]
async fn archived_items_hold_no_place() {
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (_, root) = app.user("root", Role::Admin).await;
    let (old, _) = item_with_file(&app, &max, "part", "Magnet.ipt", "Design/Brake").await;
    let (_, file) = item_with_file(&app, &max, "part", "Magnet.ipt", "Design").await;
    let files = json!([{ "file": file, "folder": "Design/Brake" }]);
    let r = mv(&app, &max, files.clone(), true).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(statuses(&r.json()), vec!["refused"]);

    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{old}/trash"),
            &root,
            Some(json!({})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let r = mv(&app, &max, files, false).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(folder_of(&app, &max, &file).await, "Design/Brake");
}

#[tokio::test]
async fn bad_requests_and_people_without_rights_are_refused() {
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (_, viewer) = app.user_in("vera", Role::Viewer, &["ROVER"]).await;
    let (_, file) = item_with_file(&app, &max, "part", "Shaft.ipt", "Design").await;

    for (body, why) in [
        (json!([]), "empty"),
        (
            json!([{ "file": file, "folder": "../outside" }]),
            "invalid folder",
        ),
        (
            json!([{ "file": file, "folder": "A" }, { "file": file, "folder": "B" }]),
            "listed twice",
        ),
    ] {
        let r = mv(&app, &max, body, true).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{why}: {}", r.text());
    }
    let r = mv(
        &app,
        &max,
        json!([{ "file": uuid::Uuid::new_v4(), "folder": "A" }]),
        true,
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text());

    // a viewer sees the file but cannot move it
    let r = mv(
        &app,
        &viewer,
        json!([{ "file": file, "folder": "A" }]),
        true,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(statuses(&r.json()), vec!["refused"]);
    let r = mv(
        &app,
        &viewer,
        json!([{ "file": file, "folder": "A" }]),
        false,
    )
    .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text());
    assert_eq!(folder_of(&app, &max, &file).await, "Design");
}

#[tokio::test]
async fn released_files_stay_where_they_are() {
    let app = app_or_skip!();
    let (_, max) = app.user_in("max", Role::Editor, &["ROVER"]).await;
    let (_, rita) = app.user_in("rita", Role::Editor, &["ROVER"]).await;
    let (number, file) = item_with_file(&app, &max, "part", "Frame.ipt", "Design").await;
    app.release(&max, ("rita", &rita), &[&number]).await;
    let r = mv(
        &app,
        &max,
        json!([{ "file": file, "folder": "Archive" }]),
        true,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(statuses(&r.json()), vec!["refused"]);
    assert_eq!(folder_of(&app, &max, &file).await, "Design");
}
