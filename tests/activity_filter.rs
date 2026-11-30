//! Whose entries *Recent activity* shows: administrators and group managers
//! see only the others' activity by default, everybody else everyone as
//! before; `exclude_self`, `include=` and `exclude=` narrow the feed on the
//! dashboard (`GET /dashboard/activity`, cookie) and in the REST API
//! (`GET /api/v1/activity`, whose default stays "everyone"); the people
//! picker (`GET /users/suggest`) finds users by part of their name.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use teamcraft::{
    domain::Role,
    services::audit::{self, ActivityFilter},
};
use uuid::Uuid;

macro_rules! app_or_skip {
    () => {
        match common::setup().await {
            Some(app) => app,
            None => return,
        }
    };
}

/// The users of the feed's entries in an API answer.
fn authors(body: &Value) -> Vec<String> {
    body.as_array()
        .unwrap_or_else(|| panic!("no list: {body}"))
        .iter()
        .map(|e| e["username"].as_str().unwrap().to_string())
        .collect()
}

async fn api_activity(app: &common::TestApp, token: &str, query: &str) -> Vec<String> {
    let r = app
        .api(
            Method::GET,
            &format!("/api/v1/activity?limit=50{query}"),
            token,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "activity {query}: {}", r.text());
    authors(&r.json())
}

/// An administrator, a manager of ROCKET, two CAD editors and a viewer; every
/// one but the viewer creates an item, so each has an entry in the feed.
/// Returns the item numbers by username.
async fn team(app: &common::TestApp) -> Vec<(&'static str, String, String)> {
    let mut made = Vec::new();
    for (name, role) in [
        ("boss", Role::Admin),
        ("mona", Role::Editor),
        ("eric", Role::Editor),
        ("emil", Role::Editor),
    ] {
        let (_, token) = app.user_in(name, role, &["ROCKET"]).await;
        let number = app
            .create_item(
                &token,
                json!({ "item_type": "part", "name": format!("Part of {name}"), "project": "ROCKET" }),
            )
            .await;
        made.push((name, token, number));
    }
    sqlx::query(
        "UPDATE project_members SET manager = true
         WHERE user_id = (SELECT id FROM users WHERE username = 'mona')",
    )
    .execute(&app.pool)
    .await
    .expect("make mona a manager");
    app.user_in("vera", Role::Viewer, &["ROCKET"]).await;
    made
}

#[tokio::test]
async fn managers_and_admins_see_only_the_others_by_default() {
    let app = app_or_skip!();
    let made = team(&app).await;
    let number = |name: &str| made.iter().find(|m| m.0 == name).unwrap().2.clone();

    for (name, hides) in [
        ("boss", true),
        ("mona", true),
        ("eric", false),
        ("vera", false),
    ] {
        let actor = app.actor(name).await;
        assert_eq!(
            audit::hides_own_activity_by_default(&app.pool, &actor)
                .await
                .unwrap(),
            hides,
            "{name}"
        );
        let filter = audit::default_activity_filter(&app.pool, &actor)
            .await
            .unwrap();
        let entries = audit::recent(&app.pool, &actor, 50, &filter).await.unwrap();
        let own = entries.iter().any(|e| e.user_id == Some(actor.id));
        if name != "vera" {
            assert_eq!(own, !hides, "{name}: own entries in the default feed");
        }
        assert!(
            entries.iter().any(|e| e.username == "eric") || name == "eric",
            "{name} sees the others"
        );
    }

    // the dashboard: the manager's own item is not in the rows, the others' are
    let cookie = app.login("mona").await;
    let page = app.get_page("/", Some(&cookie)).await;
    assert_eq!(page.status, StatusCode::OK);
    let html = page.text();
    let feed = html
        .split("data-activity-feed")
        .nth(1)
        .expect("activity feed on the dashboard");
    assert!(feed.contains(&number("eric")), "others' activity: {feed}");
    assert!(
        !feed.contains(&number("mona")),
        "own activity hidden: {feed}"
    );
    assert!(html.contains("data-default-exclude-self=\"true\""));
    assert!(html.contains("data-activity-self checked"));

    // a CAD editor's dashboard is unchanged: their own entries included
    let cookie = app.login("eric").await;
    let html = app.get_page("/", Some(&cookie)).await.text();
    let feed = html.split("data-activity-feed").nth(1).unwrap();
    assert!(feed.contains(&number("eric")), "own activity: {feed}");
    assert!(feed.contains(&number("mona")));
    assert!(html.contains("data-default-exclude-self=\"false\""));
    assert!(!html.contains("data-activity-self checked"));

    // the filter line sits in the heading's row, after the heading
    let head = html
        .split("<div class=\"card-head activity-head\">")
        .nth(1)
        .unwrap();
    let head = head.split("data-activity-feed").next().unwrap();
    assert!(head.trim_start().starts_with("<h2>Recent activity</h2>"));
    assert!(head.contains("data-activity-search"));

    // the REST feed keeps its default for everyone (desktop Home tab)
    let mona = &made.iter().find(|m| m.0 == "mona").unwrap().1;
    assert!(api_activity(&app, mona, "").await.contains(&"mona".into()));
    assert!(!api_activity(&app, mona, "&exclude_self=true")
        .await
        .contains(&"mona".into()));
    app.teardown().await;
}

#[tokio::test]
async fn the_filter_shows_only_or_never_the_picked_people() {
    let app = app_or_skip!();
    let made = team(&app).await;
    let eric = app.actor("eric").await.id;
    let emil = app.actor("emil").await.id;
    let token = made.iter().find(|m| m.0 == "eric").unwrap().1.clone();

    // service: include, exclude and exclude_self combine (all must hold)
    let actor = app.actor("eric").await;
    let only = ActivityFilter {
        include: vec![emil],
        ..ActivityFilter::default()
    };
    let rows = audit::recent(&app.pool, &actor, 50, &only).await.unwrap();
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|e| e.user_id == Some(emil)));
    let never = ActivityFilter {
        exclude: vec![emil],
        exclude_self: true,
        ..ActivityFilter::default()
    };
    let rows = audit::recent(&app.pool, &actor, 50, &never).await.unwrap();
    assert!(rows.iter().any(|e| e.username == "mona"));
    assert!(rows
        .iter()
        .all(|e| e.user_id != Some(emil) && e.user_id != Some(eric)));

    // API
    let all = api_activity(&app, &token, "").await;
    for name in ["boss", "mona", "eric", "emil"] {
        assert!(all.contains(&name.to_string()), "{name} in {all:?}");
    }
    let only = api_activity(&app, &token, &format!("&include={emil},{eric}")).await;
    assert!(only.iter().all(|n| n == "emil" || n == "eric"), "{only:?}");
    assert!(only.contains(&"emil".into()) && only.contains(&"eric".into()));
    let never = api_activity(&app, &token, &format!("&exclude={emil}")).await;
    assert!(!never.contains(&"emil".into()) && never.contains(&"eric".into()));
    let r = app
        .api(
            Method::GET,
            "/api/v1/activity?include=not-an-id",
            &token,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text());
    let too_many = (0..=ActivityFilter::MAX_PEOPLE)
        .map(|_| Uuid::new_v4().to_string())
        .collect::<Vec<_>>()
        .join(",");
    let r = app
        .api(
            Method::GET,
            &format!("/api/v1/activity?exclude={too_many}"),
            &token,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text());

    // the dashboard's rows for another filter (static/app.js)
    let number = |name: &str| made.iter().find(|m| m.0 == name).unwrap().2.clone();
    let cookie = app.login("mona").await;
    let r = app.get_page("/dashboard/activity", Some(&cookie)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let rows = r.text();
    assert!(!rows.contains("<html"), "a fragment, not a page");
    assert!(!rows.contains(&number("mona")), "the manager's default");
    let rows = app
        .get_page("/dashboard/activity?exclude_self=false", Some(&cookie))
        .await
        .text();
    assert!(rows.contains(&number("mona")) && rows.contains(&number("eric")));
    let rows = app
        .get_page(
            &format!("/dashboard/activity?exclude_self=false&include={emil}"),
            Some(&cookie),
        )
        .await
        .text();
    assert!(rows.contains(&number("emil")) && !rows.contains(&number("eric")));
    let nobody = Uuid::new_v4();
    let rows = app
        .get_page(
            &format!("/dashboard/activity?include={nobody}"),
            Some(&cookie),
        )
        .await
        .text();
    assert!(
        rows.contains("No activity of the people in the filter"),
        "{rows}"
    );
    // signed out: no rows
    let r = app.get_page("/dashboard/activity", None).await;
    assert_ne!(r.status, StatusCode::OK);
    app.teardown().await;
}

#[tokio::test]
async fn the_people_picker_finds_names_and_hides_deactivated_users_from_non_admins() {
    let app = app_or_skip!();
    team(&app).await;
    sqlx::query("UPDATE users SET active = false WHERE username = 'emil'")
        .execute(&app.pool)
        .await
        .unwrap();
    let names = |body: Value| -> Vec<String> {
        body["people"]
            .as_array()
            .unwrap_or_else(|| panic!("{body}"))
            .iter()
            .map(|p| {
                assert!(p.get("email").is_none() && p.get("role").is_none(), "{p}");
                p["username"].as_str().unwrap().to_string()
            })
            .collect()
    };
    let cookie = app.login("eric").await;
    let r = app.get_page("/users/suggest?q=E", Some(&cookie)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let found = names(r.json());
    assert!(found.contains(&"eric".into()), "{found:?}");
    assert!(!found.contains(&"emil".into()), "deactivated: {found:?}");
    // part of the display name ("<username> (test)"), any case; % is literal
    let found = names(
        app.get_page("/users/suggest?q=ONA%20(TE", Some(&cookie))
            .await
            .json(),
    );
    assert_eq!(found, vec!["mona".to_string()]);
    let found = names(
        app.get_page("/users/suggest?q=%25", Some(&cookie))
            .await
            .json(),
    );
    assert!(found.is_empty(), "{found:?}");
    let found = names(
        app.get_page("/users/suggest?q=", Some(&cookie))
            .await
            .json(),
    );
    assert!(found.is_empty());

    let cookie = app.login("boss").await;
    let found = names(
        app.get_page("/users/suggest?q=emil", Some(&cookie))
            .await
            .json(),
    );
    assert_eq!(
        found,
        vec!["emil".to_string()],
        "admins find deactivated users"
    );
    app.teardown().await;
}
