//! People: the search of the desktop app and the overview of one person (#608).

use super::*;
use crate::services::people;

#[derive(Deserialize)]
pub(super) struct PeopleQuery {
    q: Option<String>,
}

/// `GET /api/v1/users/suggest?q=`: active people whose username or display
/// name contains `q`, at most `people::FIND_MAX` – id, username and display
/// name only.
pub(super) async fn people_suggest(
    State(st): State<AppState>,
    ApiUser(_me): ApiUser,
    Query(query): Query<PeopleQuery>,
) -> AppResult<Json<Value>> {
    let found = people::find(&st.db, query.q.as_deref().unwrap_or("")).await?;
    Ok(Json(json!({ "people": found })))
}

/// `GET /api/v1/users/{id}/overview`: the latest check-ins of a person and
/// the check-outs they hold now, as far as the caller may see them.
pub(super) async fn person_overview(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<people::Overview>> {
    Ok(Json(people::overview(&st.db, &me, id).await?))
}
