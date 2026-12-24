use axum::{
    extract::{Query, State},
    http::{header, HeaderMap},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

use super::{finish, redirect_flash, render, render_public, Flash, WebCtx};
use crate::{
    auth::WebUser,
    error::AppResult,
    services::{
        audit::{self, ActivityFilter},
        changes, checkouts, impacts, requests, revisions, simulations, stats, users,
    },
    AppState,
};

/// Rows of *Recent activity* on the dashboard.
const ACTIVITY_ROWS: i64 = 15;

pub async fn show(State(st): State<AppState>, ctx: WebCtx) -> AppResult<Response> {
    // administrators and group managers see the others' entries by default
    let filter = audit::default_activity_filter(&st.db, &ctx.me).await?;
    let (
        stats,
        checkouts,
        reviews,
        my_changes,
        activity,
        impacts,
        assigned,
        my_requests,
        (attention, attention_total, attention_capped),
    ) = tokio::try_join!(
        stats::load(&st.db, &ctx.me),
        revisions::checked_out_by(&st.db, &ctx.me),
        changes::pending_reviews(&st.db, &ctx.me),
        changes::open_by(&st.db, &ctx.me),
        audit::recent(&st.db, &ctx.me, ACTIVITY_ROWS, &filter),
        impacts::open_for(&st.db, &ctx.me),
        requests::assigned_to(&st.db, &ctx.me),
        requests::open_by(&st.db, &ctx.me),
        simulations::needing_attention(&st.db, &ctx.me, 10),
    )?;
    render(
        &st,
        &ctx,
        "dashboard.html",
        json!({
            "stats": stats,
            "checkouts": checkouts,
            "reviews": reviews,
            "my_changes": my_changes,
            "activity": activity,
            "activity_filtered": filter != ActivityFilter::everyone(),
            "activity_filter": {
                "exclude_self": filter.exclude_self,
                "default_exclude_self": filter.exclude_self,
            },
            "impact_groups": impacts::group_by_dependent(impacts),
            "assigned_requests": assigned,
            "my_requests": my_requests,
            "attention_simulations": attention,
            "attention_total": attention_total,
            "attention_capped": attention_capped,
        }),
    )
}

#[derive(Deserialize)]
pub struct ActivityQuery {
    exclude_self: Option<bool>,
    include: Option<String>,
    exclude: Option<String>,
}

/// `GET /dashboard/activity?exclude_self=&include=&exclude=`: the rows of
/// *Recent activity* for another filter (static/app.js swaps them in).
/// Without `exclude_self` the reader's default applies
/// ([`audit::default_activity_filter`]); `include` / `exclude` take
/// comma-separated user ids. Visibility and redaction as on the page.
pub async fn activity(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    headers: HeaderMap,
    Query(q): Query<ActivityQuery>,
) -> AppResult<Response> {
    let exclude_self = match q.exclude_self {
        Some(v) => v,
        None => audit::hides_own_activity_by_default(&st.db, &me).await?,
    };
    let filter =
        ActivityFilter::from_params(exclude_self, q.include.as_deref(), q.exclude.as_deref())?;
    let activity = audit::recent(&st.db, &me, ACTIVITY_ROWS, &filter).await?;
    // a fragment without flash: the next page keeps a pending message
    render_public(
        &st,
        "activity_feed.html",
        json!({
            "activity": activity,
            "activity_filtered": filter != ActivityFilter::everyone(),
            // the dates of the fragment in the page's language (#477)
            "lang": headers
                .get(header::ACCEPT_LANGUAGE)
                .and_then(|v| v.to_str().ok())
                .map_or("en", crate::i18n::negotiate),
        }),
        None,
    )
}

#[derive(Deserialize)]
pub struct PeopleQuery {
    q: Option<String>,
}

/// `GET /users/suggest?q=`: the people picker of the activity filter –
/// id, username, display name and whether active, at most 10
/// ([`users::suggest`]).
pub async fn people_suggest(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    Query(q): Query<PeopleQuery>,
) -> AppResult<Response> {
    let people = users::suggest(&st.db, &me, q.q.as_deref().unwrap_or("")).await?;
    let mut response = axum::Json(json!({ "people": people })).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}
/// "Check in all my check-outs": releases every lock of the user without new
/// files (one transaction per revision) and reports the result.
pub async fn checkin_all(State(st): State<AppState>, ctx: WebCtx) -> AppResult<Response> {
    let result = checkouts::check_in_all(&st.db, &ctx.me, None).await;
    match result {
        Ok(outcomes) => {
            let message = checkouts::summary(&outcomes);
            let flash = if outcomes.iter().all(|o| o.ok) {
                Flash::success(message)
            } else {
                Flash::error(message)
            };
            Ok(redirect_flash(&st, "/", flash))
        }
        Err(e) => finish(&st, Err::<(), _>(e), "/", |()| ("/".into(), String::new())),
    }
}
