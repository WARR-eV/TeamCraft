//! Live updates of the web UI (#603, docs/src/research/live-updates.md): the
//! change feed and its event stream for a signed-in browser – the same
//! `services::feed` and `crate::live` as the REST API's `GET /api/v1/feed`
//! and `GET /api/v1/feed/stream`, with the browser session instead of a
//! token. `static/live.js` holds one stream per browser and asks the feed
//! from the cursor each page was rendered with (`WebCtx::live_cursor`).

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::WebUser,
    error::AppResult,
    i18n, live,
    services::{feed, notifications},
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
