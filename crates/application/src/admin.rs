//! Administration: the audit trail and user accounts. Accounts are never deleted: they are disabled, and
//! what their owner contributed is kept, removed, or removed selectively, always restorably.

use crate::catalogue::record;
use crate::pagination::{self, Cursor, Page};
use crate::removals::{self, conflict, Takedown};
use crate::{auth, authz, images, App, AppError, RequestMeta};
use chrono::{DateTime, Utc};
use domain::{DomainError, Principal, Role};
use infrastructure::audit::{self, AuditFilter, AuditRow};
use infrastructure::{repo, AppTx};
use serde_json::json;
use sqlx::{Connection, PgConnection};
use std::collections::HashMap;
use uuid::Uuid;

/// Admin-only, newest-first audit trail.
pub async fn list_audit(
    app: &App,
    principal: &Principal,
    mut filter: AuditFilter,
    cursor: Option<&str>,
    limit: Option<i64>,
) -> Result<Page<AuditRow>, AppError> {
    // Checked here as well as by the route extractor: use cases never rely on the caller.
    authz::require_role(principal, Role::Admin)?;
    let limit = pagination::limit(limit)?;
    let after = cursor.map(Cursor::decode).transpose()?.map(|c| (c.ts, c.id));
    for text in [&mut filter.action, &mut filter.target_type] {
        *text = text
            .take()
            .map(|t| t.trim().chars().take(100).collect::<String>())
            .filter(|t| !t.is_empty());
    }
    let mut conn = app.pool.acquire().await?;
    let rows = audit::list(&mut conn, &filter, after, limit + 1).await?;
    Ok(Page::from_overfetch(rows, limit, |r| Cursor {
        ts: r.occurred_at,
        id: r.id,
    }))
}

pub struct AdminUser {
    pub id: uuid::Uuid,
    pub email: String,
    pub display_name: String,
    pub status: String,
    pub roles: Vec<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub must_change_password: bool,
}

impl From<repo::AdminUserRow> for AdminUser {
    fn from(r: repo::AdminUserRow) -> Self {
        Self {
            id: r.id,
            email: r.email,
            display_name: r.display_name,
            status: r.status,
            roles: r.roles,
            created_at: r.created_at,
            must_change_password: r.must_change_password,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct UserFilter {
    /// Matches email or display name (case-insensitive substring).
    pub q: Option<String>,
    /// `moderator` or `admin`.
    pub role: Option<String>,
    /// `unverified`, `active` or `disabled`.
    pub status: Option<String>,
}

/// Admin-only user directory.
pub async fn list_users(
    app: &App,
    principal: &Principal,
    f: UserFilter,
    cursor: Option<&str>,
    limit: Option<i64>,
) -> Result<Page<AdminUser>, AppError> {
    authz::require_role(principal, Role::Admin)?;
    let limit = pagination::limit(limit)?;
    let after = cursor.map(Cursor::decode).transpose()?.map(|c| (c.ts, c.id));
    let pattern = f.q.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        let esc: String = s
            .chars()
            .take(100)
            .flat_map(|c| match c {
                '%' | '_' | '\\' => vec!['\\', c],
                _ => vec![c],
            })
            .collect();
        format!("%{esc}%")
    });
    let role = f
        .role
        .as_deref()
        .filter(|r| !r.is_empty())
        .map(parse_role)
        .transpose()?;
    let status = match f.status.as_deref().filter(|s| !s.is_empty()) {
        None => None,
        Some(s @ ("unverified" | "active" | "disabled")) => Some(s),
        Some(_) => return Err(DomainError::invalid("status", "invalid_choice").into()),
    };
    let mut conn = app.pool.acquire().await?;
    let rows = repo::list_users(
        &mut conn,
        pattern.as_deref(),
        role.map(Role::as_str),
        status,
        after,
        limit + 1,
    )
    .await?;
    Ok(Page::from_overfetch(
        rows.into_iter().map(AdminUser::from).collect(),
        limit,
        |u: &AdminUser| Cursor {
            ts: u.created_at,
            id: u.id,
        },
    ))
}

#[derive(Clone, Copy)]
pub enum Change {
    Grant(Role),
    Revoke(Role),
}

pub fn parse_role(s: &str) -> Result<Role, AppError> {
    Role::parse(s).ok_or_else(|| {
        AppError::Validation(vec![domain::FieldViolation {
            field: "role",
            code: "invalid",
        }])
    })
}

/// Locks the account being changed; admins cannot change their own (so the last admin can never lock
/// themselves out). Returns its status.
async fn lock_other(conn: &mut PgConnection, principal: &Principal, user_id: Uuid) -> Result<String, AppError> {
    if user_id == principal.user_id {
        return Err(conflict("own_account"));
    }
    repo::lock_user(conn, user_id)
        .await?
        .ok_or(AppError::NotFound { entity: "user" })
}

/// Grants or revokes a role. Idempotent. The row lock serialises concurrent changes; the change and its
/// audit entry commit together.
pub async fn change_role(
    app: &App,
    principal: &Principal,
    meta: &RequestMeta,
    user_id: Uuid,
    change: Change,
) -> Result<AdminUser, AppError> {
    authz::require_role(principal, Role::Admin)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let status = lock_other(&mut tx, principal, user_id).await?;
    let (action, role, changed) = match change {
        Change::Grant(r) => (
            "admin.role_granted",
            r,
            repo::grant_role(&mut tx, user_id, r, Some(principal.user_id)).await?,
        ),
        Change::Revoke(r) => ("admin.role_revoked", r, repo::revoke_role(&mut tx, user_id, r).await?),
    };
    if changed {
        record(
            &mut tx,
            principal,
            meta,
            action,
            "user",
            user_id,
            Some(json!({ "status": status })),
            Some(json!({ "role": role.as_str() })),
        )
        .await?;
    }
    let user = one(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok(user)
}

// ---------- what an account contributed ----------

/// One thing a person added.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ContentItem {
    /// `song`, `artist`, `album`, `lyric`, `comment`, `image`, `translation` or `alias`.
    pub kind: String,
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub state: String,
    /// It is currently up, so it can be taken down.
    pub removable: bool,
    /// Other people's work depends on it: their lyrics on this song, or their songs under this artist or
    /// album. "Remove everything" leaves these in place.
    pub shared: bool,
    pub label: Option<String>,
    pub context: Option<String>,
    pub song_id: Option<Uuid>,
    /// The removal currently holding it down.
    pub removal_id: Option<Uuid>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ReportAgainst {
    pub id: Uuid,
    pub target_type: String,
    pub target_id: Uuid,
    pub reason: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub label: Option<String>,
}

pub struct Activity {
    pub user: AdminUser,
    pub items: Vec<ContentItem>,
    /// More exist than are listed.
    pub truncated: bool,
    pub reports_against: Vec<ReportAgainst>,
}

const ACTIVITY_CAP: i64 = 1000;

/// A song is "in use by others" when somebody else's lyrics are on it.
const CONTENT: &str = "WITH others AS (
        SELECT DISTINCT song_id FROM contributions
        WHERE created_by <> $1 AND status IN ('pending', 'approved', 'published')),
    items AS (
        SELECT 'song' AS kind, s.id, s.created_at,
               CASE WHEN s.hidden_at IS NOT NULL THEN 'removed'
                    WHEN entity_is_listed('song', s.id) THEN 'public' ELSE 'unpublished' END AS state,
               s.hidden_at IS NULL AS removable,
               s.id IN (SELECT song_id FROM others) AS shared
        FROM songs s WHERE s.created_by = $1
        UNION ALL
        SELECT 'artist', a.id, a.created_at, CASE WHEN a.hidden_at IS NULL THEN 'public' ELSE 'removed' END,
               a.hidden_at IS NULL,
               EXISTS (SELECT 1 FROM song_credits x JOIN songs s ON s.id = x.song_id
                       WHERE x.artist_id = a.id AND (s.created_by <> $1 OR s.id IN (SELECT song_id FROM others)))
        FROM artists a WHERE a.created_by = $1
        UNION ALL
        SELECT 'album', a.id, a.created_at, CASE WHEN a.hidden_at IS NULL THEN 'public' ELSE 'removed' END,
               a.hidden_at IS NULL,
               EXISTS (SELECT 1 FROM songs s
                       WHERE s.album_id = a.id AND (s.created_by <> $1 OR s.id IN (SELECT song_id FROM others)))
        FROM albums a WHERE a.created_by = $1
        UNION ALL
        SELECT 'lyric', c.id, c.created_at, c.status, c.status IN ('pending', 'approved', 'published'), false
        FROM contributions c WHERE c.created_by = $1
        UNION ALL
        SELECT 'comment', m.id, m.created_at, m.status, m.status = 'visible', false
        FROM comments m WHERE m.author_id = $1 AND m.status <> 'removed'
        UNION ALL
        SELECT 'image', i.id, i.created_at, i.status,
               i.status IN ('approved', 'pending') AND i.entity_id IS NOT NULL, false
        FROM entity_images i WHERE i.created_by = $1 AND i.status <> 'draft'
        UNION ALL
        SELECT 'translation', l.id, l.created_at, l.verification_state, l.verification_state <> 'rejected', false
        FROM entity_localizations l WHERE l.created_by = $1 AND l.merged_from_id IS NULL
        UNION ALL
        SELECT 'alias', a.id, a.created_at, a.verification_state, a.verification_state <> 'rejected', false
        FROM entity_aliases a WHERE a.created_by = $1)
    SELECT i.*, content_label(i.kind, i.id) AS label, content_context(i.kind, i.id) AS context,
           content_song(i.kind, i.id) AS song_id,
           (SELECT r.id FROM content_removals r
            WHERE r.kind = i.kind AND r.target_id = i.id AND r.restored_at IS NULL) AS removal_id
    FROM items i";

pub async fn activity(app: &App, principal: &Principal, user_id: Uuid) -> Result<Activity, AppError> {
    authz::require_role(principal, Role::Admin)?;
    let mut conn = app.pool.acquire().await?;
    let user = one(&mut conn, user_id).await?;
    let mut items: Vec<ContentItem> = sqlx::query_as(&format!(
        "{CONTENT} ORDER BY i.removable DESC, i.created_at DESC, i.id LIMIT $2"
    ))
    .bind(user_id)
    .bind(ACTIVITY_CAP + 1)
    .fetch_all(&mut *conn)
    .await?;
    let truncated = items.len() as i64 > ACTIVITY_CAP;
    items.truncate(ACTIVITY_CAP as usize);
    let reports_against = sqlx::query_as(
        "SELECT r.id, r.target_type, r.target_id, r.reason, r.status, r.created_at,
                content_label(CASE r.target_type WHEN 'comment' THEN 'comment' ELSE 'lyric' END, r.target_id) AS label
         FROM reports r
         WHERE content_author(CASE r.target_type WHEN 'comment' THEN 'comment' ELSE 'lyric' END, r.target_id) = $1
         ORDER BY r.created_at DESC, r.id LIMIT 100",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Activity {
        user,
        items,
        truncated,
        reports_against,
    })
}

// ---------- disabling and enabling ----------

#[derive(Debug, Clone, Default)]
pub struct Disable {
    /// Why; recorded in the audit log and on anything removed.
    pub reason: Option<String>,
    /// `keep`, `all` or `selected`.
    pub content: String,
    /// What to remove with `selected`: (kind, id).
    pub items: Vec<(String, Uuid)>,
}

pub struct AccountChange {
    pub user: AdminUser,
    /// How many contributions were taken down.
    pub removed: i64,
    /// How many removals were undone.
    pub restored: i64,
    /// Removals asked to be undone that cannot be right now (for example a song that is still hidden).
    pub not_restored: Vec<Uuid>,
}

const DISABLED: &str = "Account disabled";

/// Takedowns run from the things attached to the records outwards; restoring runs the other way.
fn order(kind: &str) -> usize {
    removals::KINDS.iter().position(|k| *k == kind).unwrap_or(usize::MAX)
}

/// Disables the account, ends its sessions and takes down the chosen contributions, all together.
/// Calling it again on a disabled account removes more.
pub async fn disable_user(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    user_id: Uuid,
    input: Disable,
) -> Result<AccountChange, AppError> {
    authz::require_role(p, Role::Admin)?;
    let reason = match input.reason.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) => removals::reason(r)?,
        None => DISABLED.to_owned(),
    };
    let choice = match input.content.as_str() {
        "keep" | "all" if !input.items.is_empty() => return Err(DomainError::invalid("items", "not_allowed").into()),
        c @ ("keep" | "all") => c,
        "selected" if input.items.is_empty() => return Err(DomainError::invalid("items", "required").into()),
        c @ "selected" => c,
        "" => return Err(DomainError::invalid("content", "required").into()),
        _ => return Err(DomainError::invalid("content", "invalid_choice").into()),
    };

    let mut tx = AppTx::begin(&app.pool).await?;
    let before = lock_other(&mut tx, p, user_id).await?;
    let after = repo::set_disabled(&mut tx, user_id, true).await?;
    repo::delete_user_sessions(&mut tx, user_id).await?;

    let mut picked: Vec<(&'static str, Uuid)> = Vec::new();
    if choice != "keep" {
        let theirs: Vec<ContentItem> = sqlx::query_as(CONTENT).bind(user_id).fetch_all(&mut *tx).await?;
        if choice == "all" {
            for item in theirs.iter().filter(|i| i.removable && !i.shared) {
                picked.push((removals::kind_of(&item.kind)?, item.id));
            }
        } else {
            let by_key: HashMap<(&str, Uuid), &ContentItem> =
                theirs.iter().map(|i| ((i.kind.as_str(), i.id), i)).collect();
            for (kind, id) in &input.items {
                let kind = removals::kind_of(kind)?;
                // Only what this person added can be removed here; what is already down is left as it is.
                let item = by_key
                    .get(&(kind, *id))
                    .ok_or_else(|| DomainError::invalid("items", "unknown_item"))?;
                if item.removable && !picked.contains(&(kind, *id)) {
                    picked.push((kind, *id));
                }
            }
        }
    }
    picked.sort_by_key(|(kind, id)| (std::cmp::Reverse(order(kind)), *id));
    let batch = Uuid::new_v4();
    for (kind, target) in &picked {
        let takedown = Takedown {
            kind,
            target: *target,
            reason: &reason,
            batch: Some(batch),
            parent: None,
            penalise: false,
        };
        removals::remove_in_tx(&mut tx, p, meta, takedown).await?;
    }
    let images = if choice == "all" {
        reject_suggestions(&mut tx, p, meta, user_id, &reason).await?
    } else {
        Vec::new()
    };

    let removed = picked.len() as i64;
    if after != before || removed > 0 {
        let action = if after != before {
            "admin.user_disabled"
        } else {
            "admin.user_content_removed"
        };
        record(
            &mut tx,
            p,
            meta,
            action,
            "user",
            user_id,
            Some(json!({ "status": before })),
            Some(json!({ "status": after, "reason": reason, "content": choice, "removed": removed })),
        )
        .await?;
    }
    let user = one(&mut tx, user_id).await?;
    tx.commit().await?;
    for image in images {
        let _ = app.media.delete_prefix(&image.to_string()).await;
    }
    Ok(AccountChange {
        user,
        removed,
        restored: 0,
        not_restored: Vec::new(),
    })
}

/// Turns down everything of theirs still waiting for review that was never public. Returns pictures whose
/// files are no longer needed.
async fn reject_suggestions(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    user_id: Uuid,
    reason: &str,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query(
        "UPDATE lyric_corrections SET status = 'rejected', decided_by = $2, decided_at = now(), decision_note = $3
         WHERE created_by = $1 AND status = 'pending'",
    )
    .bind(user_id)
    .bind(p.user_id)
    .bind(reason)
    .execute(&mut *conn)
    .await?;
    let proposals: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE entity_proposals SET status = 'rejected', decided_by = $2, decided_at = now(), decision_note = $3
         WHERE created_by = $1 AND status = 'pending' RETURNING id",
    )
    .bind(user_id)
    .bind(p.user_id)
    .bind(reason)
    .fetch_all(&mut *conn)
    .await?;
    let mut files = Vec::new();
    for proposal in proposals {
        record(
            conn,
            p,
            meta,
            "entity_proposal.rejected",
            "entity_proposal",
            proposal,
            None,
            Some(json!({ "reason": reason })),
        )
        .await?;
        files.extend(images::reject_for_proposal(conn, p, meta, proposal).await?);
    }
    Ok(files)
}

/// Lets the person sign in again and undoes the chosen removals of their contributions.
pub async fn enable_user(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    user_id: Uuid,
    restore: Vec<Uuid>,
) -> Result<AccountChange, AppError> {
    authz::require_role(p, Role::Admin)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let before = lock_other(&mut tx, p, user_id).await?;
    let after = repo::set_disabled(&mut tx, user_id, false).await?;

    let mut wanted: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, kind FROM content_removals
         WHERE id = ANY($1) AND subject_user = $2 AND restored_at IS NULL AND parent_id IS NULL",
    )
    .bind(&restore)
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    if restore.iter().any(|id| !wanted.iter().any(|(w, _)| w == id)) {
        return Err(DomainError::invalid("restore", "unknown_item").into());
    }
    wanted.sort_by_key(|(id, kind)| (order(kind), *id));
    let mut restored = 0;
    let mut not_restored = Vec::new();
    for (id, _) in wanted {
        // Each in its own savepoint: one that cannot come back does not stop the rest.
        let mut step = Connection::begin(&mut *tx).await?;
        match removals::restore_in_tx(&mut step, p, meta, id).await {
            Ok(()) => {
                step.commit().await?;
                restored += 1;
            }
            Err(AppError::Conflict { .. }) => {
                step.rollback().await?;
                not_restored.push(id);
            }
            Err(e) => return Err(e),
        }
    }
    if after != before || restored > 0 {
        let action = if after != before {
            "admin.user_enabled"
        } else {
            "admin.user_content_restored"
        };
        record(
            &mut tx,
            p,
            meta,
            action,
            "user",
            user_id,
            Some(json!({ "status": before })),
            Some(json!({ "status": after, "restored": restored })),
        )
        .await?;
    }
    let user = one(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok(AccountChange {
        user,
        removed: 0,
        restored,
        not_restored,
    })
}

// ---------- account help ----------

/// Confirms an email address on the person's behalf, for when the confirmation message never arrived.
pub async fn verify_email(app: &App, p: &Principal, meta: &RequestMeta, user_id: Uuid) -> Result<AdminUser, AppError> {
    authz::require_role(p, Role::Admin)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let before = lock_other(&mut tx, p, user_id).await?;
    if before == "disabled" {
        return Err(conflict("account_disabled"));
    }
    if repo::activate_user(&mut tx, user_id).await? {
        record(
            &mut tx,
            p,
            meta,
            "admin.user_email_verified",
            "user",
            user_id,
            Some(json!({ "status": before })),
            Some(json!({ "status": "active" })),
        )
        .await?;
    }
    let user = one(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok(user)
}

/// Sends the person the same password reset message they could ask for themselves.
pub async fn send_password_reset(app: &App, p: &Principal, meta: &RequestMeta, user_id: Uuid) -> Result<(), AppError> {
    authz::require_role(p, Role::Admin)?;
    let mut conn = app.pool.acquire().await?;
    let user = one(&mut conn, user_id).await?;
    if user.status == "disabled" {
        return Err(conflict("account_disabled"));
    }
    drop(conn);
    auth::request_password_reset(app, meta, &user.email, None).await?;
    let mut tx = AppTx::begin(&app.pool).await?;
    record(
        &mut tx,
        p,
        meta,
        "admin.password_reset_sent",
        "user",
        user_id,
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Signs the person out everywhere and makes their next session set a new password before anything else.
pub async fn require_password_change(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    user_id: Uuid,
) -> Result<AdminUser, AppError> {
    authz::require_role(p, Role::Admin)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    if lock_other(&mut tx, p, user_id).await? == "disabled" {
        return Err(conflict("account_disabled"));
    }
    let changed = repo::require_password_change(&mut tx, user_id).await?;
    let revoked = repo::delete_user_sessions(&mut tx, user_id).await?;
    if changed || revoked > 0 {
        record(
            &mut tx,
            p,
            meta,
            "admin.password_change_required",
            "user",
            user_id,
            None,
            Some(json!({ "sessions_revoked": revoked })),
        )
        .await?;
    }
    let user = one(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok(user)
}

async fn one(conn: &mut PgConnection, id: Uuid) -> Result<AdminUser, AppError> {
    repo::get_admin_user(conn, id)
        .await?
        .map(AdminUser::from)
        .ok_or(AppError::NotFound { entity: "user" })
}
