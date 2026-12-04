//! The file browser of a project group (`GET /projects/{code}/files`): one
//! folder level per request – its sub-folders with their file counts and its
//! files by name, each with the item it belongs to; the latest revision
//! decides; items without files are listed in their own folder (`items.folder`,
//! the top by default), which is also where their new files go; what
//! outsiders may not see.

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

async fn get(app: &common::TestApp, token: &str, path: &str) -> common::Response {
    app.api(Method::GET, path, token, None).await
}

async fn level(app: &common::TestApp, token: &str, query: &str) -> Value {
    let path = format!("/api/v1/projects/ROVER/files{query}");
    let r = get(app, token, &path).await;
    assert_eq!(r.status, StatusCode::OK, "{path}: {}", r.text());
    r.json()
}

/// Creates an item in `project` and uploads `files` into `folder`.
async fn item(
    app: &common::TestApp,
    token: &str,
    project: &str,
    item_type: &str,
    name: &str,
    folder: &str,
    files: &[&str],
) -> String {
    let number = app
        .create_item(
            token,
            json!({ "item_type": item_type, "name": name, "project": project }),
        )
        .await;
    if !files.is_empty() {
        let parts: Vec<(&str, &[u8])> =
            files.iter().map(|f| (*f, b"\x00data".as_slice())).collect();
        let r = app
            .api_multipart(
                &format!("/api/v1/items/{number}/revisions/A/files"),
                token,
                &parts,
                &[("folder", folder)],
            )
            .await;
        assert!(r.status.is_success(), "upload to {number}: {}", r.text());
    }
    number
}

/// The entries of a level as `filename` (or `(name)` for an item without files).
fn names(level: &Value) -> Vec<String> {
    level["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| match e["filename"].as_str() {
            Some(f) => f.to_string(),
            None => format!("({})", e["name"].as_str().unwrap()),
        })
        .collect()
}

/// The sub-folders of a level as `(name, path, files)`.
fn subfolders(level: &Value) -> Vec<(String, String, i64)> {
    level["folders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["name"].as_str().unwrap().to_string(),
                f["path"].as_str().unwrap().to_string(),
                f["files"].as_i64().unwrap(),
            )
        })
        .collect()
}

fn sub(name: &str, path: &str, files: i64) -> (String, String, i64) {
    (name.to_string(), path.to_string(), files)
}

/// Folders first with the files below them counted, then the files of the
/// folder by name whatever their case, then the items without files.
#[tokio::test]
async fn one_folder_level_with_subfolders_files_and_loose_items() {
    let app = app_or_skip!();
    let (erika_actor, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let bracket = item(
        &app,
        &erika,
        "ROVER",
        "part",
        "Bracket",
        "chassis/brackets",
        &["Bracket.SLDPRT", "Bracket.step"],
    )
    .await;
    item(
        &app,
        &erika,
        "ROVER",
        "assembly",
        "Chassis",
        "chassis",
        &["Chassis.SLDASM"],
    )
    .await;
    let wheel = item(
        &app,
        &erika,
        "ROVER",
        "part",
        "Wheel",
        "",
        &["wheel.SLDPRT"],
    )
    .await;
    item(&app, &erika, "ROVER", "part", "Axle", "", &["Axle.SLDPRT"]).await;
    item(&app, &erika, "ROVER", "document", "Test plan", "", &[]).await;
    item(&app, &erika, "ROVER", "part", "Bought motor", "", &[]).await;
    // another group: none of it shows up
    let (_, max) = app.user_in("max", Role::Editor, &["ROCKET"]).await;
    item(
        &app,
        &max,
        "ROCKET",
        "part",
        "Nozzle",
        "engine",
        &["Nozzle.SLDPRT"],
    )
    .await;

    let top = level(&app, &erika, "").await;
    assert_eq!(top["folder"], "");
    assert_eq!(subfolders(&top), [sub("chassis", "chassis", 3)], "{top}");
    assert_eq!(
        names(&top),
        [
            "Axle.SLDPRT",
            "wheel.SLDPRT",
            "(Bought motor)",
            "(Test plan)"
        ],
        "{top}"
    );
    assert_eq!(top["total"], 4);
    let w = &top["entries"][1];
    assert_eq!(w["item_number"], wheel.as_str());
    assert_eq!(w["item_type"], "part");
    assert_eq!(w["name"], "Wheel");
    assert_eq!(w["code"], "A");
    assert_eq!(w["state"], "in_work");
    assert_eq!(w["format"], "solidworks-part");
    assert_eq!(w["format_kind"], "part");
    assert_eq!(w["format_label"], "SolidWorks part");
    assert_eq!(w["size_bytes"], 5);
    assert!(w["file_id"].is_string(), "{w}");
    // a new item is checked out by the user who created it
    assert_eq!(w["checked_out_by_name"], "erika (test)");
    // by id too: the desktop decides by it whether the lock is the user's own
    assert_eq!(w["checked_out_by"], erika_actor.id.to_string());
    let loose = &top["entries"][3];
    assert!(
        loose["file_id"].is_null() && loose["filename"].is_null(),
        "{loose}"
    );
    assert!(
        loose["size_bytes"].is_null() && loose["format_kind"].is_null(),
        "{loose}"
    );
    assert_eq!(loose["item_type"], "document");
    assert_eq!(loose["format"], "");

    let chassis = level(&app, &erika, "?folder=chassis").await;
    assert_eq!(chassis["folder"], "chassis");
    assert_eq!(
        subfolders(&chassis),
        [sub("brackets", "chassis/brackets", 2)]
    );
    assert_eq!(names(&chassis), ["Chassis.SLDASM"]);
    assert_eq!(chassis["entries"][0]["format_kind"], "assembly");
    assert_eq!(chassis["total"], 1);

    // the folder is normalised like the one of an upload
    let brackets = level(&app, &erika, "?folder=%5Cchassis%5Cbrackets%5C").await;
    assert_eq!(brackets["folder"], "chassis/brackets");
    assert_eq!(subfolders(&brackets), []);
    assert_eq!(names(&brackets), ["Bracket.SLDPRT", "Bracket.step"]);
    assert_eq!(brackets["entries"][0]["item_number"], bracket.as_str());
    assert_eq!(brackets["entries"][1]["item_number"], bracket.as_str());

    // a folder nothing is in: empty, not an error
    let none = level(&app, &erika, "?folder=chassis/nothing").await;
    assert_eq!(subfolders(&none), []);
    assert_eq!(names(&none), Vec::<String>::new());
    assert_eq!(none["total"], 0);

    // pages of the entries; the sub-folders come with every page
    let page = level(&app, &erika, "?limit=2&offset=1").await;
    assert_eq!(names(&page), ["wheel.SLDPRT", "(Bought motor)"]);
    assert_eq!(page["total"], 4);
    assert_eq!(subfolders(&page), [sub("chassis", "chassis", 3)]);

    // a viewer of the instance reads it too
    let (_, vera) = app.user("vera", Role::Viewer).await;
    assert_eq!(
        names(&level(&app, &vera, "?folder=chassis").await),
        ["Chassis.SLDASM"]
    );
}

/// The top of a group names the folders that hold an Inventor project file
/// (`.ipj`, whatever the case of its extension) – once each, by path, never
/// the top itself and nothing of another group; below the top the list is
/// empty (issue #352).
#[tokio::test]
async fn the_top_names_the_folders_of_inventor_project_files() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, max) = app.user_in("max", Role::Editor, &["ROCKET"]).await;

    // no project file yet: nothing to suggest
    item(
        &app,
        &erika,
        "ROVER",
        "part",
        "Wheel",
        "Design/Rover/wheels",
        &["Wheel.ipt"],
    )
    .await;
    let top = level(&app, &erika, "").await;
    assert_eq!(top["project_folders"], json!([]), "{top}");

    item(
        &app,
        &erika,
        "ROVER",
        "document",
        "Rover project",
        "Design/Rover",
        &["Rover.ipj", "Spare.ipj"],
    )
    .await;
    item(
        &app,
        &erika,
        "ROVER",
        "document",
        "Arm project",
        "Design/arm",
        &["ARM.IPJ"],
    )
    .await;
    item(
        &app,
        &erika,
        "ROVER",
        "document",
        "Top project",
        "",
        &["Top.ipj"],
    )
    .await;
    item(
        &app,
        &max,
        "ROCKET",
        "document",
        "Rocket project",
        "Design/Rocket",
        &["Rocket.ipj"],
    )
    .await;

    let top = level(&app, &erika, "").await;
    assert_eq!(
        top["project_folders"],
        json!(["Design/arm", "Design/Rover"]),
        "{top}"
    );
    // the project files are ordinary entries of their folders
    let rover = level(&app, &erika, "?folder=Design/Rover").await;
    assert_eq!(names(&rover), ["Rover.ipj", "Spare.ipj"], "{rover}");
    assert_eq!(rover["entries"][0]["format"], "inventor-project");
    assert_eq!(rover["project_folders"], json!([]), "{rover}");
    // a page further down still names them: they belong to the folder, not the page
    let page = level(&app, &erika, "?limit=1&offset=1").await;
    assert_eq!(
        page["project_folders"],
        json!(["Design/arm", "Design/Rover"]),
        "{page}"
    );
}

/// A folder name is compared as it is: `%` and `_` are no wildcards, and a
/// folder whose name only starts like the listed one is not below it.
#[tokio::test]
async fn folder_names_are_not_patterns() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    item(
        &app,
        &erika,
        "ROVER",
        "part",
        "A",
        "a_b/100%",
        &["a.SLDPRT"],
    )
    .await;
    item(
        &app,
        &erika,
        "ROVER",
        "part",
        "B",
        "axb/100x",
        &["b.SLDPRT"],
    )
    .await;
    item(&app, &erika, "ROVER", "part", "C", "a_b2", &["c.SLDPRT"]).await;
    item(
        &app,
        &erika,
        "ROVER",
        "part",
        "D",
        "a_b/100%/deep",
        &["d.SLDPRT"],
    )
    .await;

    let top = level(&app, &erika, "").await;
    assert_eq!(
        subfolders(&top),
        [
            sub("a_b", "a_b", 2),
            sub("a_b2", "a_b2", 1),
            sub("axb", "axb", 1)
        ],
        "{top}"
    );
    let ab = level(&app, &erika, "?folder=a_b").await;
    assert_eq!(subfolders(&ab), [sub("100%", "a_b/100%", 2)], "{ab}");
    assert_eq!(names(&ab), Vec::<String>::new());
    let pct = level(&app, &erika, "?folder=a_b/100%25").await;
    assert_eq!(subfolders(&pct), [sub("deep", "a_b/100%/deep", 1)], "{pct}");
    assert_eq!(names(&pct), ["a.SLDPRT"]);
}

/// The browser shows the latest revision of an item: after a release and a
/// revise every file is there once, with the new revision and its lock owner.
#[tokio::test]
async fn the_latest_revision_decides() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, olaf) = app.user_in("olaf", Role::Editor, &["ROVER"]).await;
    let part = item(
        &app,
        &erika,
        "ROVER",
        "part",
        "Bracket",
        "chassis",
        &["Bracket.SLDPRT"],
    )
    .await;
    app.release(&erika, ("olaf", &olaf), &[&part]).await;
    let released = level(&app, &erika, "?folder=chassis").await;
    assert_eq!(released["entries"][0]["state"], "released");

    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{part}/revisions/A/revise"),
            &erika,
            None,
        )
        .await;
    assert!(r.status.is_success(), "revise: {}", r.text());
    let l = level(&app, &erika, "?folder=chassis").await;
    assert_eq!(names(&l), ["Bracket.SLDPRT"], "{l}");
    assert_eq!(l["total"], 1);
    let e = &l["entries"][0];
    assert_eq!(e["code"], "B");
    assert_eq!(e["state"], "in_work");
    assert_eq!(e["checked_out_by_name"], "erika (test)");
    assert_eq!(
        subfolders(&level(&app, &erika, "").await),
        [sub("chassis", "chassis", 1)]
    );
}

/// Bad folders are refused, unknown and hidden groups are "not found", and a
/// token is needed.
#[tokio::test]
async fn refusals() {
    let app = app_or_skip!();
    let (_, erika) = app
        .user_in("erika", Role::Editor, &["ROVER", "ROCKET"])
        .await;
    let (_, olaf) = app.user_in("olaf", Role::Editor, &["ROVER"]).await;
    item(
        &app,
        &erika,
        "ROCKET",
        "part",
        "Nozzle",
        "engine",
        &["Nozzle.SLDPRT"],
    )
    .await;

    for bad in ["..%2Foutside", "a%7Cb", "CON"] {
        let r = get(
            &app,
            &erika,
            &format!("/api/v1/projects/ROVER/files?folder={bad}"),
        )
        .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}: {}", r.text());
    }
    let r = get(&app, &erika, "/api/v1/projects/NOPE/files").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let r = get(&app, "bad-token", "/api/v1/projects/ROVER/files").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    // a restricted group looks like a missing one to an outsider
    let (_, admin) = app.user("root", Role::Admin).await;
    let r = app
        .api(
            Method::PUT,
            "/api/v1/projects/ROCKET/visibility",
            &admin,
            Some(json!({ "visibility": "restricted" })),
        )
        .await;
    assert!(r.status.is_success(), "{}", r.text());
    let hidden = get(&app, &olaf, "/api/v1/projects/ROCKET/files").await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    // the same answer as for a code nobody uses (it repeats the code asked for)
    assert_eq!(
        hidden.text().replace("ROCKET", "NOPE"),
        get(&app, &olaf, "/api/v1/projects/NOPE/files").await.text()
    );
    let member = get(&app, &erika, "/api/v1/projects/ROCKET/files").await;
    assert_eq!(member.status, StatusCode::OK, "{}", member.text());
    assert_eq!(member.json()["folders"][0]["name"], "engine");
}

/// An item gets a folder when it is created (API, web form): it is listed
/// there while it has no file, its folder shows up in the level above, files
/// uploaded without a folder go there, and PATCH moves it.
#[tokio::test]
async fn an_item_has_its_own_folder() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let r = app
        .api(
            Method::POST,
            "/api/v1/items",
            &erika,
            Some(
                json!({ "item_type": "part", "name": "Gusset", "project": "ROVER",
                         "folder": "\\chassis\\brackets\\" }),
            ),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let created = r.json();
    let gusset = created["item_number"].as_str().unwrap().to_string();
    // normalised like the folder of a file
    assert_eq!(created["item_folder"], "chassis/brackets");
    let r = get(&app, &erika, &format!("/api/v1/items/{gusset}")).await;
    assert_eq!(
        r.json()["item"]["folder"],
        "chassis/brackets",
        "{}",
        r.text()
    );

    // without a file: in its folder, counted in the folders above it
    let top = level(&app, &erika, "").await;
    assert_eq!(subfolders(&top), [sub("chassis", "chassis", 1)], "{top}");
    assert_eq!(names(&top), Vec::<String>::new(), "{top}");
    let chassis = level(&app, &erika, "?folder=chassis").await;
    assert_eq!(
        subfolders(&chassis),
        [sub("brackets", "chassis/brackets", 1)]
    );
    let brackets = level(&app, &erika, "?folder=chassis/brackets").await;
    assert_eq!(names(&brackets), ["(Gusset)"], "{brackets}");
    assert_eq!(brackets["entries"][0]["item_number"], gusset.as_str());

    // the desktop app reads the folder from the file status
    let r = get(
        &app,
        &erika,
        &format!("/api/v1/items/{gusset}/revisions/A/file-status"),
    )
    .await;
    assert_eq!(r.json()["item_folder"], "chassis/brackets", "{}", r.text());

    // an upload without a folder puts the file into the item's folder; one with
    // a folder wins
    let r = app
        .api_multipart(
            &format!("/api/v1/items/{gusset}/revisions/A/files"),
            &erika,
            &[("Gusset.SLDPRT", b"\x00data".as_slice())],
            &[],
        )
        .await;
    assert!(r.status.is_success(), "{}", r.text());
    let r = app
        .api_multipart(
            &format!("/api/v1/items/{gusset}/revisions/A/files"),
            &erika,
            &[("Gusset.pdf", b"%PDF-1.4".as_slice())],
            &[("folder", "drawings")],
        )
        .await;
    assert!(r.status.is_success(), "{}", r.text());
    let brackets = level(&app, &erika, "?folder=chassis/brackets").await;
    assert_eq!(names(&brackets), ["Gusset.SLDPRT"], "{brackets}");
    assert_eq!(
        names(&level(&app, &erika, "?folder=drawings").await),
        ["Gusset.pdf"]
    );

    // the web form: the folder field (and ?folder= prefills it)
    let cookie = app.login("erika").await;
    let rover = app.project_id("ROVER").await.to_string();
    let page = app
        .get_page(
            &format!("/items/new?project={rover}&folder=frame%2Frails"),
            Some(&cookie),
        )
        .await;
    assert_eq!(page.status, StatusCode::OK);
    // MiniJinja may escape the slash inside the attribute value
    let html = page.text();
    assert!(
        html.contains("value=\"frame/rails\"") || html.contains("value=\"frame&#x2f;rails\""),
        "prefilled"
    );
    let r = app
        .post_form(
            "/items",
            Some(&cookie),
            Some("http://localhost:8080"),
            &[
                ("item_type", "part"),
                ("name", "Rail"),
                ("project_id", &rover),
                ("folder", "frame/rails"),
            ],
        )
        .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.text());
    let rails = level(&app, &erika, "?folder=frame/rails").await;
    assert_eq!(names(&rails), ["(Rail)"], "{rails}");
    let rail = rails["entries"][0]["item_number"]
        .as_str()
        .unwrap()
        .to_string();

    // PATCH moves an item; the folders of its files stay (none here)
    let r = app
        .api(
            Method::PATCH,
            &format!("/api/v1/items/{rail}"),
            &erika,
            Some(json!({ "folder": "frame" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["folder"], "frame");
    assert_eq!(
        names(&level(&app, &erika, "?folder=frame").await),
        ["(Rail)"]
    );
    // a PATCH without a folder keeps it
    let r = app
        .api(
            Method::PATCH,
            &format!("/api/v1/items/{rail}"),
            &erika,
            Some(json!({ "classification": "purchased" })),
        )
        .await;
    assert_eq!(r.json()["folder"], "frame", "{}", r.text());

    // bad folders are refused and create nothing
    for bad in ["../outside", "a|b", "CON"] {
        let r = app
            .api(
                Method::POST,
                "/api/v1/items",
                &erika,
                Some(json!({ "item_type": "part", "name": "Bad", "project": "ROVER", "folder": bad })),
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}: {}", r.text());
        let r = app
            .api(
                Method::PATCH,
                &format!("/api/v1/items/{rail}"),
                &erika,
                Some(json!({ "folder": bad })),
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}: {}", r.text());
    }
    let bad: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM revisions WHERE name = 'Bad'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(bad, 0);

    // the folder is part of an idempotent request
    let body = |folder: &str| {
        json!({ "item_type": "part", "name": "Clip", "project": "ROVER",
                "folder": folder, "idempotency_key": "clip-1" })
    };
    let first = app
        .api(Method::POST, "/api/v1/items", &erika, Some(body("clips")))
        .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.text());
    let again = app
        .api(Method::POST, "/api/v1/items", &erika, Some(body("clips")))
        .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    let other = app
        .api(
            Method::POST,
            "/api/v1/items",
            &erika,
            Some(body("elsewhere")),
        )
        .await;
    assert_eq!(other.status, StatusCode::CONFLICT, "{}", other.text());
}

/// What a whole-group *Get* copies at most (#422, `GET /projects/{code}/size`):
/// the visible items, and the files and bytes of their latest and of their
/// latest released revisions; nothing of another group.
#[tokio::test]
async fn the_size_of_a_whole_group_get() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, rolf) = app.user_in("rolf", Role::Editor, &["ROVER"]).await;
    let (_, max) = app.user_in("max", Role::Editor, &["ROCKET"]).await;

    let path = "/api/v1/projects/ROVER/size";
    let r = get(&app, &erika, path).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(
        r.json(),
        json!({ "items": 0, "latest_files": 0, "latest_bytes": 0,
                "released_items": 0, "released_files": 0, "released_bytes": 0 })
    );

    // every uploaded file is b"\x00data": 5 bytes
    let bracket = item(
        &app,
        &erika,
        "ROVER",
        "part",
        "Bracket",
        "chassis",
        &["Bracket.ipt", "Bracket.step"],
    )
    .await;
    item(&app, &erika, "ROVER", "part", "Wheel", "", &["Wheel.ipt"]).await;
    item(&app, &erika, "ROVER", "part", "Bought motor", "", &[]).await;
    item(&app, &max, "ROCKET", "part", "Nozzle", "", &["Nozzle.ipt"]).await;
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{bracket}/revisions/A/checkin"),
            &erika,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    app.release(&erika, ("rolf", &rolf), &[&bracket]).await;

    let size = get(&app, &erika, path).await.json();
    assert_eq!(
        size,
        json!({ "items": 3, "latest_files": 3, "latest_bytes": 15,
                "released_items": 1, "released_files": 2, "released_bytes": 10 }),
        "the released Bracket counts for both rules, Wheel only for the latest"
    );
    // the other group's member sees only theirs; an unknown group is not found
    let rocket = get(&app, &max, "/api/v1/projects/ROCKET/size").await.json();
    assert_eq!(rocket["items"], 1, "{rocket}");
    assert_eq!(rocket["latest_files"], 1, "{rocket}");
    let r = get(&app, &erika, "/api/v1/projects/NOPE/size").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text());
}

/// The CAD setup a group keeps (#422, `GET /projects/{code}/cad-setup`): its
/// default CAD program and every Inventor project file of a latest revision –
/// also one at the top of the group – by folder.
#[tokio::test]
async fn the_cad_setup_of_a_group() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, max) = app.user_in("max", Role::Editor, &["ROCKET"]).await;

    let path = "/api/v1/projects/ROVER/cad-setup";
    let r = get(&app, &erika, path).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let setup = r.json();
    assert_eq!(setup["default_cad"], "", "{setup}");
    assert_eq!(setup["project_files"], json!([]), "{setup}");
    assert_eq!(setup["more"], false, "{setup}");

    let top = item(
        &app,
        &erika,
        "ROVER",
        "document",
        "Team project",
        "",
        &["Rover.ipj"],
    )
    .await;
    item(
        &app,
        &erika,
        "ROVER",
        "document",
        "Arm project",
        "Design/arm",
        &["ARM.IPJ", "notes.txt"],
    )
    .await;
    item(&app, &erika, "ROVER", "part", "Wheel", "", &["Wheel.ipt"]).await;
    item(
        &app,
        &max,
        "ROCKET",
        "document",
        "Rocket project",
        "",
        &["Rocket.ipj"],
    )
    .await;

    let setup = get(&app, &erika, path).await.json();
    let files: Vec<(String, String, String)> = setup["project_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["folder"].as_str().unwrap().to_string(),
                f["filename"].as_str().unwrap().to_string(),
                f["item_number"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(files.len(), 2, "{setup}");
    assert_eq!(
        (files[0].0.as_str(), files[0].1.as_str()),
        ("", "Rover.ipj"),
        "{setup}"
    );
    assert_eq!(files[0].2, top, "{setup}");
    assert_eq!(
        (files[1].0.as_str(), files[1].1.as_str()),
        ("Design/arm", "ARM.IPJ"),
        "{setup}"
    );
    assert_eq!(setup["project_files"][0]["code"], "A", "{setup}");
    assert_eq!(setup["project_files"][0]["state"], "in_work", "{setup}");

    // the outsider's group answers for its members only
    let r = get(&app, &erika, "/api/v1/projects/NOPE/cad-setup").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text());
    let rocket = get(&app, &max, "/api/v1/projects/ROCKET/cad-setup")
        .await
        .json();
    assert_eq!(
        rocket["project_files"][0]["filename"], "Rocket.ipj",
        "{rocket}"
    );
}

/// A folder created on purpose is listed while it is empty – for everyone
/// in the group – counts no files, is created once, and can be removed
/// again without touching files; viewers and outsiders may not create one.
#[tokio::test]
async fn empty_folders_created_on_purpose() {
    let app = app_or_skip!();
    let (_, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (_, olaf) = app.user_in("olaf", Role::Editor, &["ROVER"]).await;
    let (_, vera) = app.user_in("vera", Role::Viewer, &["ROVER"]).await;
    let (_, max) = app.user_in("max", Role::Editor, &["ROCKET"]).await;
    item(
        &app,
        &erika,
        "ROVER",
        "part",
        "Bracket",
        "chassis",
        &["Bracket.SLDPRT"],
    )
    .await;
    let create = |token: String, path: &'static str| {
        let app = &app;
        async move {
            app.api(
                Method::POST,
                "/api/v1/projects/ROVER/folders",
                &token,
                Some(json!({ "path": path })),
            )
            .await
        }
    };

    let r = create(erika.clone(), "chassis/brake\\left").await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    assert_eq!(r.json()["path"], "chassis/brake/left", "normalised");
    // the same folder again, and the folder of a file: nothing new
    assert_eq!(
        create(olaf.clone(), "chassis/brake/left").await.status,
        StatusCode::OK
    );
    assert_eq!(
        create(erika.clone(), "chassis").await.status,
        StatusCode::OK
    );
    // olaf sees erika's empty folder, counted with 0 files
    let top = level(&app, &olaf, "").await;
    assert_eq!(subfolders(&top), vec![sub("chassis", "chassis", 1)]);
    let chassis = level(&app, &olaf, "?folder=chassis").await;
    assert_eq!(subfolders(&chassis), vec![sub("brake", "chassis/brake", 0)]);
    assert_eq!(names(&chassis), vec!["Bracket.SLDPRT"]);
    let brake = level(&app, &olaf, "?folder=chassis/brake").await;
    assert_eq!(
        subfolders(&brake),
        vec![sub("left", "chassis/brake/left", 0)]
    );
    assert!(names(&brake).is_empty());
    // every folder for the desktop app, with the folders above
    let all = get(&app, &olaf, "/api/v1/projects/ROVER/folders").await;
    assert_eq!(all.status, StatusCode::OK, "{}", all.text());
    assert_eq!(
        all.json()["folders"],
        json!(["chassis", "chassis/brake", "chassis/brake/left"])
    );

    // refusals: a viewer, an outsider, a bad or empty name
    assert_eq!(
        create(vera.clone(), "x").await.status,
        StatusCode::FORBIDDEN
    );
    // ROVER is not restricted: max sees it but is no member
    assert_eq!(create(max.clone(), "x").await.status, StatusCode::FORBIDDEN);
    assert_eq!(
        create(erika.clone(), "../up").await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        create(erika.clone(), " / ").await.status,
        StatusCode::BAD_REQUEST
    );

    // removing it: gone from the listing, the file's folder stays
    let r = app
        .api(
            Method::DELETE,
            "/api/v1/projects/ROVER/folders?path=chassis/brake",
            &erika,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.json()["removed"], 1);
    let chassis = level(&app, &olaf, "?folder=chassis").await;
    assert!(subfolders(&chassis).is_empty());
    assert_eq!(names(&chassis), vec!["Bracket.SLDPRT"]);
    let all = get(&app, &olaf, "/api/v1/projects/ROVER/folders").await;
    assert_eq!(all.json()["folders"], json!(["chassis"]));
}
