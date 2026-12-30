//! The signed-in user's own account: skin, language, password and API tokens.

use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    http::{header, HeaderMap},
    response::Response,
    Form,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::messages::{accept_language, tr};
use super::{finish, redirect_flash, render, skin_cookie, Flash, WebCtx};
use crate::{
    auth, domain,
    error::{AppError, AppResult},
    services::{notifications, users},
    AppState,
};

async fn render_account(
    st: &AppState,
    ctx: &WebCtx,
    new_token: Option<Value>,
) -> AppResult<Response> {
    let user = users::get(&st.db, ctx.me.id).await?;
    let tokens = users::list_tokens(&st.db, ctx.me.id).await?;
    let settings = notifications::settings(&st.db, ctx.me.id).await?;
    let space_mouse = users::space_mouse(&st.db, &ctx.me).await?;
    let axes: Vec<Value> = domain::SPACE_MOUSE_AXES
        .iter()
        .enumerate()
        .map(|(i, key)| {
            json!({ "key": key, "invert": space_mouse.invert[i], "speed": space_mouse.axis_speed[i] })
        })
        .collect();
    let kinds: Vec<Value> = domain::NotificationKind::MUTABLE
        .iter()
        .map(|k| {
            json!({ "value": k.as_str(), "label": k.label(),
                    "on": !settings.muted.iter().any(|m| m == k.as_str()) })
        })
        .collect();
    render(
        st,
        ctx,
        "account.html",
        json!({
            "user": user,
            "tokens": tokens,
            "new_token": new_token,
            "api_base": format!("{}/api/v1", st.config.public_url),
            // idle limit of single sign-on users' tokens (0 = none)
            "sso_token_idle_days": st.config.oidc_token_idle_days,
            // longest lifetime of a new token (0 = none, #313)
            "token_max_days": st.config.token_max_days,
            "skins": domain::SKINS,
            "space_mouse": { "settings": space_mouse, "axes": axes },
            "cad_families": crate::cadformat::families()
                .iter()
                .map(|s| json!({ "id": s.id, "short": s.short, "name": s.name }))
                .collect::<Vec<_>>(),
            "notify": {
                "settings": settings,
                "kinds": kinds,
                "email_enabled": st.config.smtp.is_some(),
                "mattermost_enabled": st.config.mattermost.is_some(),
                "mattermost_direct": st.config.mattermost.as_ref().is_some_and(|m| m.is_direct()),
                "mattermost_legacy_webhook": st.config.mattermost.as_ref().is_some_and(|m| m.is_legacy_webhook()),
            },
        }),
    )
}

#[derive(Deserialize)]
pub struct SkinForm {
    #[serde(default)]
    skin: String,
    /// Where to go afterwards (the Appearance choice in the user menu
    /// returns to the page it was used on); default: the account page.
    back: Option<String>,
}

pub async fn set_skin(
    State(st): State<AppState>,
    ctx: WebCtx,
    Form(form): Form<SkinForm>,
) -> AppResult<Response> {
    let back = form
        .back
        .as_deref()
        .map(|b| crate::util::safe_redirect_target(Some(b)))
        .unwrap_or_else(|| "/account#appearance".to_string());
    match users::set_skin(&st.db, &ctx.me, &form.skin).await {
        Ok(()) => {
            let name = domain::SKINS
                .iter()
                .find(|s| s.id == form.skin)
                .map(|s| s.name)
                .unwrap_or("default");
            let mut response = redirect_flash(
                &st,
                &back,
                Flash::success(tr(ctx.lang, "flash.account.appearance", &[("name", &name)])),
            );
            if let Some(cookie) = skin_cookie(&st, &form.skin) {
                response.headers_mut().append(header::SET_COOKIE, cookie);
            }
            Ok(response)
        }
        Err(e) if super::is_user_error(&e) => {
            Ok(redirect_flash(&st, &back, Flash::error(e.public_message())))
        }
        Err(e) => Err(e),
    }
}

#[derive(Deserialize)]
pub struct PreferredCadForm {
    /// A format family (`cadformat::families`) or empty = show all.
    #[serde(default)]
    preferred_cad: String,
}

/// Saves the preferred CAD program (display of file lists only).
pub async fn set_preferred_cad(
    State(st): State<AppState>,
    ctx: WebCtx,
    Form(form): Form<PreferredCadForm>,
) -> AppResult<Response> {
    let back = "/account#cad-preference";
    let family = form.preferred_cad.trim();
    let result = users::set_preferred_cad(&st.db, &ctx.me, family).await;
    let message = match crate::cadformat::system(family) {
        Some(s) if !family.is_empty() => {
            tr(ctx.lang, "flash.account.cad", &[("program", &s.short)])
        }
        _ => tr(ctx.lang, "flash.account.cad_all", &[]),
    };
    finish(&st, result, back, |()| (back.to_string(), message))
}

/// Saves the 3D mouse settings of the browser's 3D viewer.
pub async fn set_space_mouse(
    State(st): State<AppState>,
    ctx: WebCtx,
    Form(form): Form<HashMap<String, String>>,
) -> AppResult<Response> {
    let back = "/account#space-mouse";
    let settings = domain::SpaceMouseSettings::from_form(&form);
    let result = users::set_space_mouse(&st.db, &ctx.me, &settings).await;
    let message = tr(ctx.lang, "flash.account.space_mouse", &[]);
    finish(&st, result, back, |()| (back.to_string(), message))
}

#[derive(Deserialize)]
pub struct LanguageForm {
    /// `en`, `de` or `system` = the browser's language.
    #[serde(default)]
    language: String,
}

/// Saves the language of the web UI.
pub async fn set_language(
    State(st): State<AppState>,
    ctx: WebCtx,
    headers: HeaderMap,
    Form(form): Form<LanguageForm>,
) -> AppResult<Response> {
    let back = "/account#language-choice";
    let result = users::set_language(&st.db, &ctx.me, &form.language).await;
    // the message is already in the chosen language
    let message = match crate::i18n::supported(&form.language) {
        Some(lang) => {
            let name = tr(lang, &format!("language.{lang}"), &[]);
            tr(lang, "flash.account.language", &[("language", &name)])
        }
        None => tr(
            accept_language(&headers),
            "flash.account.language_system",
            &[],
        ),
    };
    finish(&st, result, back, |()| (back.to_string(), message))
}

pub async fn show(State(st): State<AppState>, ctx: WebCtx) -> AppResult<Response> {
    render_account(&st, &ctx, None).await
}

#[derive(Deserialize)]
pub struct PasswordForm {
    #[serde(default)]
    current_password: String,
    #[serde(default)]
    new_password: String,
    #[serde(default)]
    confirm_password: String,
}

pub async fn change_password(
    State(st): State<AppState>,
    ctx: WebCtx,
    headers: HeaderMap,
    Form(form): Form<PasswordForm>,
) -> AppResult<Response> {
    let result = async {
        if form.new_password != form.confirm_password {
            return Err(AppError::BadRequest(
                "The new passwords do not match.".into(),
            ));
        }
        let this_session = auth::cookie_value(&headers, auth::SESSION_COOKIE);
        users::change_own_password(
            &st.db,
            &st.sign_in,
            &ctx.me,
            &form.current_password,
            &form.new_password,
            this_session.as_deref(),
        )
        .await
    }
    .await;
    finish(&st, result, "/account", |_| {
        (
            "/account".into(),
            tr(ctx.lang, "flash.account.password_changed", &[]),
        )
    })
}

#[derive(Deserialize)]
pub struct TokenForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    expires_days: String,
    #[serde(default)]
    scope: String,
}

pub async fn create_token(
    State(st): State<AppState>,
    ctx: WebCtx,
    Form(form): Form<TokenForm>,
) -> AppResult<Response> {
    let result = async {
        let days = match form.expires_days.trim() {
            "" | "never" => None,
            d => Some(
                d.parse::<i64>()
                    .map_err(|_| AppError::BadRequest("Choose a token lifetime.".into()))?,
            ),
        };
        // no choice (an older form or a script) = full, as before scopes existed
        let scope = match form.scope.trim() {
            "" => Some(domain::TokenScope::Full),
            s => domain::TokenScope::parse(s),
        }
        .ok_or_else(|| AppError::BadRequest("Choose what the token may do.".into()))?;
        let asked = users::TokenLifetime::fixed(days);
        let limits = st.config.token_limits();
        let lifetime = users::token_lifetime_for(&st.db, ctx.me.id, asked, limits).await?;
        users::create_token(&st.db, &ctx.me, &form.name, lifetime, scope).await
    }
    .await;
    match result {
        // The plaintext is shown exactly once, so render instead of redirecting.
        Ok((token, plaintext)) => {
            render_account(
                &st,
                &ctx,
                Some(json!({ "name": token.name, "value": plaintext, "scope": token.scope })),
            )
            .await
        }
        Err(e) if super::is_user_error(&e) => Ok(super::redirect_flash(
            &st,
            "/account",
            Flash::error(e.public_message()),
        )),
        Err(e) => Err(e),
    }
}

pub async fn revoke_token(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Form(form): Form<super::items::BackForm>,
) -> AppResult<Response> {
    let back = form
        .back
        .as_deref()
        .map(|b| crate::util::safe_redirect_target(Some(b)))
        .unwrap_or_else(|| "/account".to_string());
    let result = users::revoke_token(&st.db, &ctx.me, id).await;
    finish(&st, result, &back, |_| {
        (
            back.clone(),
            tr(ctx.lang, "flash.account.token_revoked", &[]),
        )
    })
}
