//! People in the desktop app (#608): the search by name, the overview of a
//! person (latest check-ins, check-outs held now) as far as the reader may
//! see it, and a part as an STL or STEP file.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use teamcraft::domain::Role;
use uuid::Uuid;

macro_rules! app_or_skip {
    () => {
        match common::setup().await {
            Some(app) => app,
            None => return,
        }
    };
}

const CUBE: &[u8] = include_bytes!("fixtures/cube.step");
/// An Inventor part: a disc with a hole, 8 faces.
const RING: &[u8] =
    include_bytes!("fixtures/cad/nist/ftc-11/inventor-2021/INV_nist_ftc_11_asme1_2021.ipt");

async fn get(app: &common::TestApp, token: &str, uri: &str) -> common::Response {
    app.api(Method::GET, uri, token, None).await
}

/// A part of a group, checked out to its author.
async fn new_part(app: &common::TestApp, token: &str, name: &str, project: &str) -> String {
    app.create_item(
        token,
        json!({ "item_type": "part", "name": name, "project": project }),
    )
    .await
}

/// Stores a file in revision A of an item; returns the file's id.
async fn upload(
    app: &common::TestApp,
    token: &str,
    item: &str,
    filename: &str,
    content: &[u8],
) -> String {
    let uri = format!("/api/v1/items/{item}/revisions/A/files");
    let r = app.api_upload(&uri, token, filename, content).await;
    assert_eq!(r.status, StatusCode::CREATED, "{filename}: {}", r.text());
    r.json()[0]["id"].as_str().unwrap().to_string()
}

/// `checkin` or `checkout` of revision A.
async fn lock(app: &common::TestApp, token: &str, item: &str, action: &str) {
    let uri = format!("/api/v1/items/{item}/revisions/A/{action}");
    let r = app.api(Method::POST, &uri, token, None).await;
    assert_eq!(r.status, StatusCode::OK, "{action} {item}: {}", r.text());
}

async fn restrict(app: &common::TestApp, project: &str) {
    sqlx::query("UPDATE projects SET visibility = 'restricted' WHERE code = $1")
        .bind(project)
        .execute(&app.pool)
        .await
        .unwrap();
}

/// The values of `key` in a list of objects.
fn column<'a>(list: &'a Value, key: &str) -> Vec<&'a str> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|row| row[key].as_str().unwrap())
        .collect()
}

/// The people the search finds for `q` (percent-encoded).
async fn find(app: &common::TestApp, token: &str, q: &str) -> Value {
    let r = get(app, token, &format!("/api/v1/users/suggest?q={q}")).await;
    assert_eq!(r.status, StatusCode::OK, "{q}: {}", r.text());
    r.json()["people"].clone()
}

#[tokio::test]
async fn people_are_found_by_username_and_display_name() {
    let app = app_or_skip!();
    let (_, root) = app.user("root", Role::Admin).await;
    let (leo, _) = app.user("leo", Role::Editor).await;
    let (_, vera) = app.user("vera", Role::Viewer).await;
    app.user("leonie", Role::Viewer).await;
    sqlx::query("UPDATE users SET display_name = 'Structures lead' WHERE username = 'leo'")
        .execute(&app.pool)
        .await
        .unwrap();

    // the exact username first; only what everybody may see of a person
    let people = find(&app, &vera, "LEO").await;
    assert_eq!(column(&people, "username"), ["leo", "leonie"]);
    assert_eq!(
        people[0],
        json!({ "id": leo.id, "username": "leo", "display_name": "Structures lead" })
    );
    assert_eq!(
        column(&find(&app, &vera, "ures%20lead").await, "username"),
        ["leo"]
    );
    for nobody in ["", "%20", "zzz", "%25"] {
        assert_eq!(find(&app, &vera, nobody).await, json!([]), "'{nobody}'");
    }
    let r = get(&app, &vera, "/api/v1/users/suggest").await;
    assert_eq!(r.json(), json!({ "people": [] }));

    // no deactivated people, for administrators neither
    sqlx::query("UPDATE users SET active = FALSE WHERE username = 'leonie'")
        .execute(&app.pool)
        .await
        .unwrap();
    assert_eq!(column(&find(&app, &root, "leo").await, "username"), ["leo"]);

    // a handful at most
    sqlx::query(
        "INSERT INTO users (id, username, display_name, auth_source, oidc_subject, role)
         SELECT gen_random_uuid(), 'crew-' || n, 'Crew ' || n, 'oidc', 'crew-' || n, 'viewer'
         FROM generate_series(1, 7) n",
    )
    .execute(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        column(&find(&app, &vera, "crew").await, "username"),
        ["crew-1", "crew-2", "crew-3", "crew-4", "crew-5"]
    );
    let r = get(&app, "tc_pat_unknown", "/api/v1/users/suggest?q=leo").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    app.teardown().await;
}

#[tokio::test]
async fn the_overview_shows_what_the_reader_may_see() {
    let app = app_or_skip!();
    let (leo_actor, leo) = app.user_in("leo", Role::Editor, &["ROVER", "ARM"]).await;
    let (erika_actor, erika) = app.user_in("erika", Role::Editor, &["ROVER"]).await;
    let (vera_actor, vera) = app.user("vera", Role::Viewer).await;
    let of = |user: Uuid| format!("/api/v1/users/{user}/overview");

    // nothing yet
    let r = get(&app, &vera, &of(vera_actor.id)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(
        r.json(),
        json!({ "person": { "id": vera_actor.id, "username": "vera", "display_name": "vera (test)" },
                "checkins": [], "checkouts": [] })
    );

    let bracket = new_part(&app, &leo, "Bracket", "ROVER").await;
    let step = upload(&app, &leo, &bracket, "bracket.step", CUBE).await;
    upload(&app, &leo, &bracket, "notes.txt", b"torque 12 Nm").await;
    // the same name: a second version of the file
    let second = upload(&app, &leo, &bracket, "bracket.step", b"ISO-10303-21; v2").await;
    assert_eq!(second, step);
    lock(&app, &leo, &bracket, "checkin").await;
    // somebody else stores the third version
    lock(&app, &erika, &bracket, "checkout").await;
    upload(&app, &erika, &bracket, "bracket.step", b"ISO-10303-21; v3").await;
    let gripper = new_part(&app, &leo, "Gripper", "ARM").await;
    upload(&app, &leo, &gripper, "gripper.txt", b"soft jaws").await;
    // checked out without a file: no check-in
    let empty = new_part(&app, &leo, "Empty", "ROVER").await;

    let j = get(&app, &vera, &of(leo_actor.id)).await.json();
    // the latest first
    assert_eq!(column(&j["checkins"], "item_number"), [&gripper, &bracket]);
    let of_bracket = &j["checkins"][1];
    assert_eq!(of_bracket["code"], "A");
    assert_eq!(of_bracket["name"], "Bracket");
    assert_eq!(of_bracket["project_code"], "ROVER");
    assert_eq!(of_bracket["file_count"], 2);
    let files = &of_bracket["files"];
    assert_eq!(column(files, "filename"), ["bracket.step", "notes.txt"]);
    assert_eq!(files[0]["id"], step.as_str());
    assert_eq!(files[0]["version"], 2, "the person's newest version");
    assert_eq!(files[0]["current_version"], 3);
    assert_eq!(files[0]["stl"], "tessellated");
    assert_eq!(files[0]["checked_in_at"], of_bracket["checked_in_at"]);
    assert_eq!(files[1]["version"], 1);
    assert_eq!(files[1]["stl"], Value::Null);
    // held now: the longest first; the bracket is in somebody else's hands
    assert_eq!(column(&j["checkouts"], "item_number"), [&gripper, &empty]);
    assert!(j["checkouts"][0]["checked_out_at"].is_string());
    let j = get(&app, &vera, &of(erika_actor.id)).await.json();
    assert_eq!(column(&j["checkins"], "item_number"), [&bracket]);
    assert_eq!(j["checkins"][0]["file_count"], 1);
    assert_eq!(j["checkins"][0]["files"][0]["version"], 3);
    assert_eq!(column(&j["checkouts"], "item_number"), [&bracket]);

    // a hidden group leaves no trace for an outsider
    restrict(&app, "ARM").await;
    let r = get(&app, &vera, &of(leo_actor.id)).await;
    let j = r.json();
    assert_eq!(column(&j["checkins"], "item_number"), [&bracket]);
    assert_eq!(column(&j["checkouts"], "item_number"), [&empty]);
    for hidden in [gripper.as_str(), "ARM", "Gripper", "gripper.txt"] {
        assert!(!r.text().contains(hidden), "{hidden}: {}", r.text());
    }
    let j = get(&app, &leo, &of(leo_actor.id)).await.json();
    assert_eq!(j["checkins"].as_array().unwrap().len(), 2);
    assert_eq!(j["checkouts"].as_array().unwrap().len(), 2);

    // unknown and deactivated people are not found
    let missing = get(&app, &vera, &of(Uuid::new_v4())).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    sqlx::query("UPDATE users SET active = FALSE WHERE username = 'leo'")
        .execute(&app.pool)
        .await
        .unwrap();
    let gone = get(&app, &vera, &of(leo_actor.id)).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    assert_eq!(gone.json()["error"], missing.json()["error"]);
    app.teardown().await;
}

#[tokio::test]
async fn files_taken_over_by_a_new_revision_are_no_check_ins() {
    let app = app_or_skip!();
    let (leo_actor, leo) = app.user_in("leo", Role::Editor, &["ROVER"]).await;
    let (_, rolf) = app.user("rolf", Role::Editor).await;
    let bracket = new_part(&app, &leo, "Bracket", "ROVER").await;
    upload(&app, &leo, &bracket, "bracket.step", CUBE).await;
    lock(&app, &leo, &bracket, "checkin").await;
    app.release(&leo, ("rolf", &rolf), &[&bracket]).await;
    let r = app
        .api(
            Method::POST,
            &format!("/api/v1/items/{bracket}/revisions/A/revise"),
            &leo,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let uri = format!("/api/v1/users/{}/overview", leo_actor.id);
    let j = get(&app, &rolf, &uri).await.json();
    assert_eq!(column(&j["checkins"], "code"), ["A"]);
    app.teardown().await;
}

#[tokio::test]
async fn a_part_is_answered_as_an_stl_file() {
    let app = app_or_skip!();
    let (_, leo) = app.user_in("leo", Role::Editor, &["ROVER"]).await;
    let (_, vera) = app.user("vera", Role::Viewer).await;
    let part = new_part(&app, &leo, "Cube", "ROVER").await;
    let cube = upload(&app, &leo, &part, "cube.step", CUBE).await;
    let stl = |file: &str, query: &str| format!("/api/v1/files/{file}/stl{query}");

    let r = get(&app, &vera, &stl(&cube, "?deviation=0.05")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.header("content-type").as_deref(), Some("model/stl"));
    let disposition = r.header("content-disposition").unwrap();
    assert!(disposition.contains("\"cube.stl\""), "{disposition}");
    assert!(!r.body.starts_with(b"solid"), "binary STL");
    let mesh = teamcraft::mesh::read("stl", &r.body).unwrap();
    assert!(mesh.triangle_count() >= 12);
    assert_eq!(r.body.len(), 84 + 50 * mesh.triangle_count());
    let b = mesh.bounds();
    assert!((b[3] - b[0] - 10.0).abs() < 1e-3, "10 mm: {b:?}");
    // the length unit set for the file counts
    sqlx::query("INSERT INTO file_mass_settings (file_id, length_unit) VALUES ($1, 'in')")
        .bind(cube.parse::<Uuid>().unwrap())
        .execute(&app.pool)
        .await
        .unwrap();
    let r = get(&app, &vera, &stl(&cube, "")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let b = teamcraft::mesh::read("stl", &r.body).unwrap().bounds();
    assert!((b[3] - b[0] - 254.0).abs() < 1e-2, "10 inches: {b:?}");

    for deviation in ["abc", "", "0", "-1", "11", "NaN", "inf"] {
        let query = format!("?deviation={deviation}");
        let r = get(&app, &leo, &stl(&cube, &query)).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{query}");
        assert!(r.text().contains("from 0.001 to 10"), "{}", r.text());
    }

    // no assemblies, nothing without a 3D preview
    let pair = String::from_utf8_lossy(CUBE).replace(
        "DATA;\n",
        "DATA;\n#9001=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','','',#1,#2,$);\n",
    );
    let refused: [(&str, &[u8], &str); 4] = [
        ("frame.iam", b"no real assembly", "not assemblies"),
        ("pair.step", pair.as_bytes(), "is an assembly"),
        ("scan.xyz", b"0 0 0\n1 0 0\n0 1 0\n", "point clouds"),
        ("notes.txt", b"torque 12 Nm", "no 3D preview"),
    ];
    for (filename, content, why) in refused {
        let file = upload(&app, &leo, &part, filename, content).await;
        let r = get(&app, &leo, &stl(&file, "")).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{filename}");
        assert!(r.text().contains(why), "{filename}: {}", r.text());
    }

    // hidden like a missing file
    restrict(&app, "ROVER").await;
    let hidden = get(&app, &vera, &stl(&cube, "")).await;
    let missing = get(&app, &vera, &stl(&Uuid::new_v4().to_string(), "")).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    assert_eq!(hidden.json()["error"], missing.json()["error"]);
    app.teardown().await;
}

/// The Inventor part `file` with a document of another model state in it; it
/// does not say which state it was saved in.
fn with_model_states(file: &[u8]) -> Vec<u8> {
    let file = std::io::Cursor::new(file.to_vec());
    let mut ole = cfb::CompoundFile::open(file).unwrap();
    ole.create_storage_all("/MemberDocs/xOtherState").unwrap();
    ole.flush().unwrap();
    ole.into_inner().into_inner()
}

/// The solid of an Inventor part comes as a STEP file, without Inventor – and
/// only that of a part, only for people who may see the file.
#[tokio::test]
async fn an_inventor_part_is_answered_as_a_step_file() {
    let app = app_or_skip!();
    let (_, leo) = app.user_in("leo", Role::Editor, &["ROVER"]).await;
    let (_, vera) = app.user("vera", Role::Viewer).await;
    let part = new_part(&app, &leo, "Ring", "ROVER").await;
    let ring = upload(&app, &leo, &part, "Ring ä.ipt", RING).await;
    let step = |file: &str| format!("/api/v1/files/{file}/step");

    let r = get(&app, &vera, &step(&ring)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(r.header("content-type").as_deref(), Some("model/step"));
    let disposition = r.header("content-disposition").unwrap();
    assert!(disposition.contains("Ring%20%C3%A4.step"), "{disposition}");
    let text = r.text();
    assert!(text.starts_with("ISO-10303-21;"));
    assert_eq!(text.matches("=ADVANCED_FACE(").count(), 8);
    assert_eq!(r.header("x-teamcraft-note"), None);
    // a part that may have been saved in another model state says so: in a
    // note, in its name and inside
    let states = upload(&app, &leo, &part, "States.ipt", &with_model_states(RING)).await;
    let r = get(&app, &vera, &step(&states)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let note = r.header("x-teamcraft-note").unwrap();
    assert!(note.contains("model state it was last saved in"), "{note}");
    let disposition = r.header("content-disposition").unwrap();
    assert!(
        disposition.contains("States (model state as saved).step"),
        "{disposition}"
    );
    assert!(r.text().contains("'States (model state as saved)'"));
    // a version by its id, named like its download
    let versions = get(&app, &vera, &format!("/api/v1/files/{ring}/versions")).await;
    let version = versions.json()[0]["id"].as_str().unwrap().to_string();
    let r = get(
        &app,
        &vera,
        &format!("/api/v1/file-versions/{version}/step"),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let disposition = r.header("content-disposition").unwrap();
    assert!(disposition.contains(".v1.step"), "{disposition}");

    let refused: [(&str, &[u8], &str); 4] = [
        ("cube.step", CUBE, "only Inventor parts"),
        ("frame.iam", b"no real assembly", "only Inventor parts"),
        ("notes.txt", b"torque 12 Nm", "only Inventor parts"),
        ("broken.ipt", b"no compound file", "no Inventor file"),
    ];
    for (filename, content, why) in refused {
        let file = upload(&app, &leo, &part, filename, content).await;
        let r = get(&app, &leo, &step(&file)).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{filename}");
        assert!(r.text().contains(why), "{filename}: {}", r.text());
    }

    // hidden like a missing file
    restrict(&app, "ROVER").await;
    let missing = get(&app, &vera, &step(&Uuid::new_v4().to_string())).await;
    let hidden = get(&app, &vera, &step(&ring)).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    assert_eq!(hidden.json()["error"], missing.json()["error"]);
    let hidden = format!("/api/v1/file-versions/{version}/step");
    let hidden = get(&app, &vera, &hidden).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    app.teardown().await;
}

/// The exact surfaces of an Inventor part for *Measure*: for the triangles of
/// its preview mesh, for everyone who may see the file and nobody else.
#[tokio::test]
async fn the_exact_surfaces_of_a_part_belong_to_its_mesh() {
    let app = app_or_skip!();
    let (_, leo) = app.user_in("leo", Role::Editor, &["ROVER"]).await;
    let (_, vera) = app.user("vera", Role::Viewer).await;
    let part = new_part(&app, &leo, "Ring", "ROVER").await;
    let ring = upload(&app, &leo, &part, "ring.ipt", RING).await;
    let surfaces = |file: &str| format!("/api/v1/files/{file}/surfaces");

    let r = get(&app, &vera, &surfaces(&ring)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert_eq!(
        r.header("content-type").as_deref(),
        Some("application/json")
    );
    let found = r.json();
    assert_eq!(found["shown"], 8);
    assert_eq!(found["faces"].as_array().unwrap().len(), 8);
    assert_eq!(found["edges"].as_array().unwrap().len(), 8);
    assert_eq!(found["edges"][0]["kind"], "circle");
    assert_eq!(found["edges_left_out"], 0);
    let bore = found["shapes"].as_array().unwrap().iter().find(|s| {
        s["kind"] == "cylinder" && s["hollow"] == true && s["radius"].as_f64() == Some(16.0)
    });
    assert!(bore.is_some(), "{found}");
    let mesh = get(&app, &vera, &format!("/api/v1/files/{ring}/mesh")).await;
    let indices = u32::from_le_bytes(mesh.body[12..16].try_into().unwrap());
    assert_eq!(found["triangles"].as_u64(), Some(u64::from(indices / 3)));

    let versions = get(&app, &vera, &format!("/api/v1/files/{ring}/versions")).await;
    let version = versions.json()[0]["id"].as_str().unwrap().to_string();
    let of_version = format!("/api/v1/file-versions/{version}/surfaces");
    assert_eq!(get(&app, &vera, &of_version).await.json(), found);

    let cube = upload(&app, &leo, &part, "cube.step", CUBE).await;
    let r = get(&app, &leo, &surfaces(&cube)).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert!(r.text().contains("only Inventor parts"), "{}", r.text());

    // hidden like a missing file
    restrict(&app, "ROVER").await;
    let missing = get(&app, &vera, &surfaces(&Uuid::new_v4().to_string())).await;
    let hidden = get(&app, &vera, &surfaces(&ring)).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    assert_eq!(hidden.json()["error"], missing.json()["error"]);
    let hidden = get(&app, &vera, &of_version).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    app.teardown().await;
}

#[tokio::test]
async fn an_stl_or_step_export_is_logged_like_a_download() {
    let app = app_or_skip!();
    let (_, leo) = app.user_in("leo", Role::Editor, &["ROVER"]).await;
    let part = new_part(&app, &leo, "Cube", "ROVER").await;
    let cube = upload(&app, &leo, &part, "cube.step", CUBE).await;
    let ring = upload(&app, &leo, &part, "ring.ipt", RING).await;
    restrict(&app, "ROVER").await;
    sqlx::query(
        "INSERT INTO project_policies (project_id, read_log)
         SELECT id, TRUE FROM projects WHERE code = 'ROVER'
         ON CONFLICT (project_id) DO UPDATE SET read_log = TRUE",
    )
    .execute(&app.pool)
    .await
    .unwrap();
    for uri in [format!("{cube}/stl"), format!("{ring}/step")] {
        let r = get(&app, &leo, &format!("/api/v1/files/{uri}")).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text());
        let logged: (String, Option<Uuid>) = sqlx::query_as(
            "SELECT kind, object_id FROM access_log WHERE username = 'leo'
             ORDER BY at DESC LIMIT 1",
        )
        .fetch_one(&app.pool)
        .await
        .unwrap();
        let file = uri.split('/').next().unwrap().parse::<Uuid>().unwrap();
        assert_eq!(logged, ("download".to_string(), Some(file)));
    }
    app.teardown().await;
}
