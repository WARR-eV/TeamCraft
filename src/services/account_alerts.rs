//! Notices when an administrator touches the account of a member of a
//! need-to-know group (#438, Phase 0): a password reset or a new e-mail
//! address would let them sign in as that member or receive their
//! notifications, past `admin_read = none`. The user and the managers of
//! every such group are told; nothing happens for other accounts.

use sqlx::PgConnection;
use uuid::Uuid;

use crate::{
    auth::Actor,
    domain::NotificationKind,
    error::AppResult,
    models::User,
    services::{
        notifications::{self, Notice, Subject},
        project_policy,
    },
};

/// The restricted groups with a need-to-know policy the user is a member of.
async fn groups_under_policy(conn: &mut PgConnection, user_id: Uuid) -> AppResult<Vec<Uuid>> {
    Ok(sqlx::query_scalar::<_, Uuid>(
        "SELECT p.id FROM project_members pm
         JOIN projects p ON p.id = pm.project_id
         JOIN project_policies pp ON pp.project_id = p.id
         WHERE pm.user_id = $1 AND p.visibility = 'restricted' ORDER BY p.code",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?)
}

fn who(actor: Option<&Actor>) -> &str {
    actor.map_or("the server administrator (command line)", |a| {
        a.username.as_str()
    })
}

fn own_notice(title: &str, body: String) -> Notice {
    Notice {
        kind: NotificationKind::AccessAlert,
        title: title.to_string(),
        body,
        link: "/account".into(),
        subject_type: "",
        subject_ref: String::new(),
        subject: Subject::Personal,
        redacted: None,
    }
}

/// The password of `user` was set by somebody else (`actor = None`: the
/// command line).
pub(crate) async fn password_reset(
    conn: &mut PgConnection,
    actor: Option<&Actor>,
    user: &User,
) -> AppResult<()> {
    if actor.is_some_and(|a| a.id == user.id) {
        return Ok(());
    }
    let groups = groups_under_policy(conn, user.id).await?;
    if groups.is_empty() {
        return Ok(());
    }
    let notice = own_notice(
        "Your password was reset",
        format!(
            "{} set a new password for your account. If you did not ask for this, tell the \
             managers of your project groups.",
            who(actor)
        ),
    );
    notifications::notify(conn, actor, &[user.id], &notice).await?;
    for project_id in groups {
        if let Some(code) = project_policy::code_under_policy(conn, project_id).await? {
            project_policy::note_account_change(
                conn,
                actor,
                project_id,
                format!("Password of a member of {code} was reset"),
                format!(
                    "{} set a new password for the account of {}, a member of {code}.",
                    who(actor),
                    user.username
                ),
            )
            .await?;
        }
    }
    Ok(())
}

/// An administrator changed the e-mail address of `user`; `old` is the
/// address before. The old address is told, so the change does not go
/// unnoticed by its holder.
pub(crate) async fn email_changed(
    conn: &mut PgConnection,
    actor: &Actor,
    user: &User,
    old: Option<&str>,
) -> AppResult<()> {
    if actor.id == user.id {
        return Ok(());
    }
    let groups = groups_under_policy(conn, user.id).await?;
    if groups.is_empty() {
        return Ok(());
    }
    let notice = own_notice(
        "Your e-mail address was changed",
        format!(
            "{} changed the e-mail address of your account; notifications no longer go to this \
             address. If you did not ask for this, tell the managers of your project groups.",
            actor.username
        ),
    );
    match old {
        Some(address) => {
            notifications::notify_address(conn, actor, user.id, address, &notice).await?
        }
        None => {
            notifications::notify(conn, Some(actor), &[user.id], &notice).await?;
        }
    }
    for project_id in groups {
        if let Some(code) = project_policy::code_under_policy(conn, project_id).await? {
            project_policy::note_account_change(
                conn,
                Some(actor),
                project_id,
                format!("E-mail address of a member of {code} was changed"),
                format!(
                    "{} changed the e-mail address of {}, a member of {code}.",
                    actor.username, user.username
                ),
            )
            .await?;
        }
    }
    Ok(())
}
