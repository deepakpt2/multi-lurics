//! A person's account as an administrator sees it: what they contributed, disabling and enabling, and
//! help with signing in. Accounts are never deleted.

use crate::extract::{Admin, ApiJson, ApiPath, Meta, RequireRole};
use crate::problem::{ApiResult, Problem};
use crate::routes::AdminUser;
use application::admin;
use application::App;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// One thing a person added.
#[derive(Serialize, ToSchema)]
pub struct ContentItem {
    /// `song`, `artist`, `album`, `lyric`, `comment`, `image`, `translation` or `alias`.
    pub kind: String,
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub state: String,
    /// It is up now, so it can be taken down.
    pub removable: bool,
    /// Other people's work depends on it. "Remove everything" leaves these in place.
    pub shared: bool,
    pub label: Option<String>,
    pub context: Option<String>,
    pub song_id: Option<Uuid>,
    /// The removal holding it down, if one does.
    pub removal_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct ReportAgainst {
    pub id: Uuid,
    /// `contribution` or `comment`.
    pub target_type: String,
    pub target_id: Uuid,
    pub reason: String,
    /// `open`, `upheld` or `dismissed`.
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub label: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct UserActivity {
    pub user: AdminUser,
    /// Removable items first, then newest first.
    pub items: Vec<ContentItem>,
    /// More exist than are listed.
    pub truncated: bool,
    pub reports_against: Vec<ReportAgainst>,
}

#[derive(Deserialize, ToSchema)]
pub struct ContentRef {
    pub kind: String,
    pub id: Uuid,
}

#[derive(Deserialize, ToSchema)]
pub struct UserDisable {
    /// What happens to their contributions: `keep` them, remove `all` that nobody else's work depends on,
    /// or remove the `selected` ones.
    pub content: String,
    /// With `selected`, what to remove.
    #[serde(default)]
    pub items: Vec<ContentRef>,
    pub reason: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct UserEnable {
    /// Removals of their contributions to undo.
    #[serde(default)]
    pub restore: Vec<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct AccountChange {
    pub user: AdminUser,
    /// Contributions taken down.
    pub removed: i64,
    /// Removals undone.
    pub restored: i64,
    /// Removals that could not be undone now, for example lyrics of a song that is still removed.
    pub not_restored: Vec<Uuid>,
}

impl From<admin::AccountChange> for AccountChange {
    fn from(c: admin::AccountChange) -> Self {
        Self {
            user: c.user.into(),
            removed: c.removed,
            restored: c.restored,
            not_restored: c.not_restored,
        }
    }
}

#[utoipa::path(get, path = "/api/v1/admin/users/{id}/activity", tag = "admin", params(("id" = Uuid, Path)),
    security(("session" = [])), responses(
    (status = 200, body = UserActivity),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json")))]
pub async fn user_activity(
    State(app): State<App>,
    RequireRole(p, ..): RequireRole<Admin>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<UserActivity>> {
    let a = admin::activity(&app, &p, id).await?;
    Ok(Json(UserActivity {
        user: a.user.into(),
        items: a
            .items
            .into_iter()
            .map(|i| ContentItem {
                kind: i.kind,
                id: i.id,
                created_at: i.created_at,
                state: i.state,
                removable: i.removable,
                shared: i.shared,
                label: i.label,
                context: i.context,
                song_id: i.song_id,
                removal_id: i.removal_id,
            })
            .collect(),
        truncated: a.truncated,
        reports_against: a
            .reports_against
            .into_iter()
            .map(|r| ReportAgainst {
                id: r.id,
                target_type: r.target_type,
                target_id: r.target_id,
                reason: r.reason,
                status: r.status,
                created_at: r.created_at,
                label: r.label,
            })
            .collect(),
    }))
}

#[utoipa::path(post, path = "/api/v1/admin/users/{id}/disable", tag = "admin", params(("id" = Uuid, Path)),
    request_body = UserDisable, security(("session" = [])),
    description = "Disables the account, ends its sessions and removes the chosen contributions. Calling it again removes more. Audited.",
    responses(
    (status = 200, body = AccountChange),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`own_account`: admins cannot change their own account"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn disable_user(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Admin>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<UserDisable>,
) -> ApiResult<Json<AccountChange>> {
    let input = admin::Disable {
        reason: b.reason,
        content: b.content,
        items: b.items.into_iter().map(|i| (i.kind, i.id)).collect(),
    };
    Ok(Json(admin::disable_user(&app, &p, &meta, id, input).await?.into()))
}

#[utoipa::path(post, path = "/api/v1/admin/users/{id}/enable", tag = "admin", params(("id" = Uuid, Path)),
    request_body = UserEnable, security(("session" = [])),
    description = "Re-enables a disabled account and undoes the chosen removals. Audited.",
    responses(
    (status = 200, body = AccountChange),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`own_account`"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn enable_user(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Admin>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<UserEnable>,
) -> ApiResult<Json<AccountChange>> {
    Ok(Json(admin::enable_user(&app, &p, &meta, id, b.restore).await?.into()))
}

#[utoipa::path(post, path = "/api/v1/admin/users/{id}/verify-email", tag = "admin", params(("id" = Uuid, Path)),
    security(("session" = [])), description = "Confirms the email address on the person's behalf.", responses(
    (status = 200, body = AdminUser),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`own_account` or `account_disabled`")))]
pub async fn verify_user_email(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Admin>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<AdminUser>> {
    Ok(Json(admin::verify_email(&app, &p, &meta, id).await?.into()))
}

#[utoipa::path(post, path = "/api/v1/admin/users/{id}/password-reset", tag = "admin", params(("id" = Uuid, Path)),
    security(("session" = [])), responses(
    (status = 204, description = "A password reset message was queued"),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`account_disabled`")))]
pub async fn send_user_password_reset(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Admin>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<StatusCode> {
    admin::send_password_reset(&app, &p, &meta, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/v1/admin/users/{id}/require-password-change", tag = "admin", params(("id" = Uuid, Path)),
    security(("session" = [])),
    description = "Ends the person's sessions; after signing in again they must set a new password before anything else. Audited.",
    responses(
    (status = 200, body = AdminUser),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`own_account` or `account_disabled`")))]
pub async fn require_password_change(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Admin>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<AdminUser>> {
    Ok(Json(admin::require_password_change(&app, &p, &meta, id).await?.into()))
}
