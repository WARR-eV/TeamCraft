//! Live updates (#603): the change feed and its stream – `services::feed`,
//! `crate::live`.

use axum::{
    extract::{Query, State},
    response::Response,
    Json,
};
use serde::Deserialize;

use crate::{auth::ApiUser, error::AppResult, live, services::feed, AppState};

#[derive(Deserialize)]
pub(super) struct FeedQuery {
    since: Option<String>,
}

/// `GET /api/v1/feed?since=<cursor>`: what changed since the cursor of an
/// earlier answer, with the caller's rights; without `since` only the cursor
/// to start from. Not logged as a read: it names only subjects the caller
/// may see.
pub(super) async fn feed_since(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Query(q): Query<FeedQuery>,
) -> AppResult<Json<feed::Feed>> {
    Ok(Json(feed::since(&st.db, &me, q.since.as_deref()).await?))
}

/// `GET /api/v1/feed/stream`: an event stream that says `change` when
/// something changed (then ask the feed) and nothing else.
pub(super) async fn feed_stream(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
) -> AppResult<Response> {
    live::response(&st.live, me.id)
}
