//! Live updates of the web UI (#603, docs/src/research/live-updates.md): the
//! change feed and its event stream for a signed-in browser – the same
//! `services::feed` and `crate::live` as the REST API's `GET /api/v1/feed`
//! and `GET /api/v1/feed/stream`, with the browser session instead of a
//! token. `static/live.js` holds one stream per browser and asks the feed
//! from the cursor each page was rendered with (`WebCtx::live_cursor`).
//! A list that is not bound to a group (the item list and search, the vault's
//! lists) asks `GET /live/matches` whether changed items it does not show
//! fall into it now.

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderValue, Uri},
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::WebUser,
    error::{AppError, AppResult},
    i18n, live,
    services::{feed, items, notifications},
    AppState,
};

#[derive(Deserialize)]
pub(super) struct FeedQuery {
    since: Option<String>,
}

/// The bell in the page header, as `templates/base.html` draws it: the
/// number of unread notifications and the texts of its tooltip and label.
#[derive(Serialize)]
struct Bell {
    unread: i64,
    title: String,
    label: String,
}

/// An answer of `GET /live/feed`: the feed and the bell.
#[derive(Serialize)]
struct WebFeed {
    #[serde(flatten)]
    feed: feed::Feed,
    bell: Bell,
}

/// The bell's texts in `lang`, as `templates/base.html` writes them.
fn bell(lang: &str, unread: i64) -> Bell {
    let name = i18n::t(lang, "nav.notifications", &[]);
    if unread == 0 {
        return Bell {
            unread,
            title: name.clone(),
            label: name,
        };
    }
    let count = i18n::t(
        lang,
        "nav.notifications.unread",
        &[("count".to_string(), unread.to_string())],
    );
    Bell {
        unread,
        title: format!("{name} – {count}"),
        label: format!("{name}, {count}"),
    }
}

/// `GET /live/feed?since=<cursor>`: what changed since the cursor with the
/// user's rights (`services::feed::since`), and the bell. Not logged as a
/// read; never cached.
pub(super) async fn feed_since(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    headers: HeaderMap,
    Query(q): Query<FeedQuery>,
) -> AppResult<Response> {
    let feed = feed::since(&st.db, &me, q.since.as_deref()).await?;
    let unread = notifications::unread_count(&st.db, &me).await?;
    let lang = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .map_or("en", i18n::negotiate);
    let mut response = Json(WebFeed {
        feed,
        bell: bell(lang, unread),
    })
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

#[derive(Deserialize)]
pub(super) struct MatchesQuery {
    /// Path and query string of the list page (`/items?type=part`).
    page: String,
    /// Item ids, comma-separated, at most `items::MATCHING_MAX`.
    #[serde(default)]
    ids: String,
}

/// An answer of `GET /live/matches`.
#[derive(Serialize)]
struct Matches {
    matches: Vec<Uuid>,
}

/// The item ids of `GET /live/matches`: comma-separated, at most
/// [`items::MATCHING_MAX`].
fn parse_ids(text: &str) -> AppResult<Vec<Uuid>> {
    let bad = || {
        AppError::BadRequest(format!(
            "ids: at most {} item ids, comma-separated.",
            items::MATCHING_MAX
        ))
    };
    let ids = text
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(Uuid::parse_str)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| bad())?;
    if ids.len() > items::MATCHING_MAX {
        return Err(bad());
    }
    Ok(ids)
}

/// The list page of `GET /live/matches`: a path with its query string on
/// this server (no scheme, no host), `/items` or `/vault`.
fn list_page(page: &str) -> AppResult<Uri> {
    let refused = || AppError::BadRequest("page: /items or /vault with its query string.".into());
    if !page.starts_with('/') || page.starts_with("//") {
        return Err(refused());
    }
    let uri: Uri = page.parse().map_err(|_| refused())?;
    match uri.path() {
        "/items" | "/vault" => Ok(uri),
        _ => Err(refused()),
    }
}

/// `GET /live/matches?page=<list page>&ids=<item ids>`: which of the items
/// the list page shows now – on that very page of the list – with the user's
/// read rights and the page's own query (`items::search` with its filter and
/// page number, `explorer::list` with its folder and limit). A list page asks it for the items the
/// feed named that it does not show yet: a new one, or one a change brought
/// into its filter. A filter the page itself would refuse matches nothing.
/// Not logged as a read; never cached.
pub(super) async fn matches(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    Query(q): Query<MatchesQuery>,
) -> AppResult<Response> {
    let ids = parse_ids(&q.ids)?;
    let uri = list_page(&q.page)?;
    let matches = if uri.path() == "/items" {
        match super::items::list_filter_of(&uri) {
            Some((filter, page)) => match items::matching(&st.db, &me, &filter, page, &ids).await {
                Ok(found) => found,
                // a search value that does not fit its attribute: no rows
                Err(e) if super::is_user_error(&e) => Vec::new(),
                Err(e) => return Err(e),
            },
            None => Vec::new(),
        }
    } else {
        super::explorer::matching(&st, &me, &uri, &ids).await?
    };
    let mut response = Json(Matches { matches }).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

/// `GET /live/stream`: the event stream (`ready`, `change`, keep-alive) –
/// one per browser, `static/live.js` shares it between the tabs.
pub(super) async fn stream(
    State(st): State<AppState>,
    WebUser(me): WebUser,
) -> AppResult<Response> {
    live::response(&st.live, me.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_ids_are_item_ids_within_the_limit() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        assert_eq!(parse_ids(&format!("{a}, {b},")).unwrap(), vec![a, b]);
        assert!(parse_ids("").unwrap().is_empty());
        assert!(parse_ids("not-an-id").is_err());
        let many = (0..=items::MATCHING_MAX)
            .map(|_| Uuid::new_v4().to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_ids(&many).is_err());
    }

    #[test]
    fn matches_are_asked_for_the_list_pages_of_this_server_only() {
        assert_eq!(
            list_page("/items?type=part&q=bracket").unwrap().query(),
            Some("type=part&q=bracket")
        );
        assert_eq!(list_page("/vault?folder=none").unwrap().path(), "/vault");
        assert!(list_page("/vault").is_ok());
        for page in [
            "",
            "items",
            "/items/123",
            "/changes",
            "//evil.example/items",
            "https://evil.example/items",
        ] {
            assert!(list_page(page).is_err(), "{page}");
        }
    }

    /// The bell's texts are those of the page header.
    #[test]
    fn the_bell_reads_like_the_header() {
        let none = bell("en", 0);
        assert_eq!(none.unread, 0);
        assert_eq!(none.title, "Notifications");
        assert_eq!(none.label, "Notifications");
        let one = bell("en", 1);
        assert_eq!(one.title, "Notifications – 1 unread notification");
        assert_eq!(one.label, "Notifications, 1 unread notification");
        let many = bell("de", 3);
        assert_eq!(
            many.title,
            "Benachrichtigungen – 3 ungelesene Benachrichtigungen"
        );
    }
}
