//! User administration: roles, disabling, listing. Admin only, audited, serialised.

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use domain::Role;
use serde_json::json;
use sqlx::PgPool;

const QUEUE: &str = "/api/v1/moderation/contributions";

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn only_admins_may_administer_users(pool: PgPool) {
    let r = router(&pool);
    let (member, m) = signed_in(&pool, &r, "m@example.com", None).await;
    let (_, moderator) = signed_in(&pool, &r, "mod@example.com", Some(Role::Moderator)).await;
    let calls = [
        (Method::GET, "/api/v1/admin/users".to_string()),
        (Method::PUT, format!("/api/v1/admin/users/{member}/roles/moderator")),
        (Method::DELETE, format!("/api/v1/admin/users/{member}/roles/moderator")),
        (Method::POST, format!("/api/v1/admin/users/{member}/disable")),
        (Method::POST, format!("/api/v1/admin/users/{member}/enable")),
    ];
    for (method, uri) in calls {
        send(&r, method.clone(), &uri, None, None)
            .await
            .assert_problem(StatusCode::UNAUTHORIZED, "unauthenticated");
        for cookie in [&m, &moderator] {
            assert_eq!(
                send(&r, method.clone(), &uri, None, Some(cookie)).await.status,
                StatusCode::FORBIDDEN,
                "{method} {uri}"
            );
        }
    }
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM user_roles WHERE user_id = (SELECT id FROM users WHERE email='m@example.com')"
        )
        .await,
        0
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn grant_and_revoke_moderator_takes_effect_and_is_audited(pool: PgPool) {
    let r = router(&pool);
    let (_, admin) = signed_in(&pool, &r, "admin@example.com", Some(Role::Admin)).await;
    let (user, cookie) = signed_in(&pool, &r, "u@example.com", None).await;
    assert_eq!(get(&r, QUEUE, Some(&cookie)).await.status, StatusCode::FORBIDDEN);

    let uri = format!("/api/v1/admin/users/{user}/roles/moderator");
    let res = send(&r, Method::PUT, &uri, None, Some(&admin)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["roles"], json!(["moderator"]));
    // Immediate: the existing session sees the new role.
    assert_eq!(get(&r, QUEUE, Some(&cookie)).await.status, StatusCode::OK);
    // Idempotent, and only one audit entry for the real change.
    assert_eq!(
        send(&r, Method::PUT, &uri, None, Some(&admin)).await.status,
        StatusCode::OK
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_log WHERE action = 'admin.role_granted'"
        )
        .await,
        1
    );

    assert_eq!(
        send(&r, Method::DELETE, &uri, None, Some(&admin)).await.body["roles"],
        json!([])
    );
    assert_eq!(get(&r, QUEUE, Some(&cookie)).await.status, StatusCode::FORBIDDEN);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_log WHERE action = 'admin.role_revoked'"
        )
        .await,
        1
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn invalid_role_unknown_user_and_own_account_are_refused(pool: PgPool) {
    let r = router(&pool);
    let (admin_id, admin) = signed_in(&pool, &r, "admin@example.com", Some(Role::Admin)).await;
    let (user, _) = signed_in(&pool, &r, "u@example.com", None).await;

    let bad = send(
        &r,
        Method::PUT,
        &format!("/api/v1/admin/users/{user}/roles/owner"),
        None,
        Some(&admin),
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad.body["errors"][0]["field"], "role");

    let ghost = uuid::Uuid::new_v4();
    send(
        &r,
        Method::POST,
        &format!("/api/v1/admin/users/{ghost}/disable"),
        Some(json!({ "content": "keep" })),
        Some(&admin),
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "not_found");

    for uri in [
        format!("/api/v1/admin/users/{admin_id}/disable"),
        format!("/api/v1/admin/users/{admin_id}/roles/admin"),
    ] {
        let method = if uri.ends_with("disable") {
            Method::POST
        } else {
            Method::DELETE
        };
        let body = (method == Method::POST).then(|| json!({ "content": "keep" }));
        send(&r, method, &uri, body, Some(&admin))
            .await
            .assert_problem(StatusCode::CONFLICT, "own_account");
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM audit_log WHERE action LIKE 'admin.%'").await,
        0
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn disabling_ends_sessions_blocks_login_and_can_be_undone(pool: PgPool) {
    let r = router(&pool);
    let (_, admin) = signed_in(&pool, &r, "admin@example.com", Some(Role::Admin)).await;
    let (user, cookie) = signed_in(&pool, &r, "u@example.com", None).await;
    assert_eq!(get(&r, "/api/v1/me", Some(&cookie)).await.status, StatusCode::OK);

    let off = send(
        &r,
        Method::POST,
        &format!("/api/v1/admin/users/{user}/disable"),
        Some(json!({ "content": "keep" })),
        Some(&admin),
    )
    .await;
    assert_eq!(off.body["user"]["status"], "disabled", "{}", off.body);
    assert_eq!(
        get(&r, "/api/v1/me", Some(&cookie)).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        count(
            &pool,
            &format!("SELECT count(*) FROM sessions WHERE user_id = '{user}'")
        )
        .await,
        0
    );
    let login = post(
        &r,
        "/api/v1/auth/login",
        json!({ "email": "u@example.com", "password": PASSWORD }),
        None,
    )
    .await;
    assert_ne!(login.status, StatusCode::OK);

    let on = send(
        &r,
        Method::POST,
        &format!("/api/v1/admin/users/{user}/enable"),
        Some(json!({})),
        Some(&admin),
    )
    .await;
    assert_eq!(on.body["user"]["status"], "active", "{}", on.body);
    let login = post(
        &r,
        "/api/v1/auth/login",
        json!({ "email": "u@example.com", "password": PASSWORD }),
        None,
    )
    .await;
    assert_eq!(login.status, StatusCode::OK);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_log WHERE action IN ('admin.user_disabled','admin.user_enabled')"
        )
        .await,
        2
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn directory_lists_searches_and_pages(pool: PgPool) {
    let r = router(&pool);
    let (_, admin) = signed_in(&pool, &r, "admin@example.com", Some(Role::Admin)).await;
    signed_in(&pool, &r, "asha@example.com", Some(Role::Moderator)).await;
    signed_in(&pool, &r, "ravi@example.com", None).await;

    let all = get(&r, "/api/v1/admin/users", Some(&admin)).await;
    assert_eq!(all.body["items"].as_array().unwrap().len(), 3);
    assert!(all.body["items"][0].get("password_hash").is_none());

    let found = get(&r, "/api/v1/admin/users?q=ASH", Some(&admin)).await;
    assert_eq!(found.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(found.body["items"][0]["roles"], json!(["moderator"]));
    // LIKE wildcards are literal.
    assert_eq!(
        get(&r, "/api/v1/admin/users?q=%25", Some(&admin)).await.body["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let p1 = get(&r, "/api/v1/admin/users?limit=2", Some(&admin)).await;
    assert_eq!(p1.body["items"].as_array().unwrap().len(), 2);
    let cursor = p1.body["next_cursor"].as_str().unwrap();
    let p2 = get(
        &r,
        &format!("/api/v1/admin/users?limit=2&cursor={cursor}"),
        Some(&admin),
    )
    .await;
    assert_eq!(p2.body["items"].as_array().unwrap().len(), 1);
    assert!(p2.body["next_cursor"].is_null());
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn concurrent_changes_are_serialised(pool: PgPool) {
    let r = router(&pool);
    let (_, a1) = signed_in(&pool, &r, "a1@example.com", Some(Role::Admin)).await;
    let (_, a2) = signed_in(&pool, &r, "a2@example.com", Some(Role::Admin)).await;
    let (user, _) = signed_in(&pool, &r, "u@example.com", None).await;
    let uri = format!("/api/v1/admin/users/{user}/roles/moderator");
    let (x, y) = tokio::join!(
        send(&r, Method::PUT, &uri, None, Some(&a1)),
        send(&r, Method::PUT, &uri, None, Some(&a2)),
    );
    assert_eq!((x.status, y.status), (StatusCode::OK, StatusCode::OK));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_log WHERE action = 'admin.role_granted'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            &format!("SELECT count(*) FROM user_roles WHERE user_id = '{user}'")
        )
        .await,
        1
    );
}

async fn sign_in(r: &axum::Router, email: &str, password: &str) -> Res {
    post(
        r,
        "/api/v1/auth/login",
        json!({ "email": email, "password": password }),
        None,
    )
    .await
}

const NEW_PASSWORD: &str = "a wholly different password";

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_person_changes_their_password_and_other_sessions_end(pool: PgPool) {
    let r = router(&pool);
    let (_, here) = signed_in(&pool, &r, "u@example.com", None).await;
    let elsewhere = sign_in(&r, "u@example.com", PASSWORD).await.session_cookie().unwrap();
    let change = |body: serde_json::Value, cookie: Option<String>| {
        let r = r.clone();
        async move { post(&r, "/api/v1/me/password", body, cookie.as_deref()).await }
    };
    change(
        json!({ "current_password": PASSWORD, "new_password": NEW_PASSWORD }),
        None,
    )
    .await
    .assert_problem(StatusCode::UNAUTHORIZED, "unauthenticated");
    for (body, field, code) in [
        (json!({ "new_password": NEW_PASSWORD }), "current_password", "required"),
        (
            json!({ "current_password": "not the password", "new_password": NEW_PASSWORD }),
            "current_password",
            "incorrect",
        ),
        (
            json!({ "current_password": PASSWORD, "new_password": "short" }),
            "new_password",
            "too_short",
        ),
        (
            json!({ "current_password": PASSWORD, "new_password": PASSWORD }),
            "new_password",
            "password_unchanged",
        ),
    ] {
        let res = change(body, Some(here.clone())).await;
        res.assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
        assert_eq!(
            res.body["errors"],
            json!([{ "field": field, "code": code }]),
            "{}",
            res.body
        );
    }
    let res = change(
        json!({ "current_password": PASSWORD, "new_password": NEW_PASSWORD }),
        Some(here.clone()),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(get(&r, "/api/v1/me", Some(&here)).await.status, StatusCode::OK);
    assert_eq!(
        get(&r, "/api/v1/me", Some(&elsewhere)).await.status,
        StatusCode::UNAUTHORIZED
    );
    sign_in(&r, "u@example.com", PASSWORD)
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "invalid_credentials");
    assert_eq!(sign_in(&r, "u@example.com", NEW_PASSWORD).await.status, StatusCode::OK);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_log WHERE action = 'user.password_changed'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM outbox WHERE topic = 'email.password_changed'"
        )
        .await,
        1
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_required_password_change_blocks_everything_else_until_done(pool: PgPool) {
    let r = router(&pool);
    let (admin_id, admin) = signed_in(&pool, &r, "admin@example.com", Some(Role::Admin)).await;
    let (user, before) = signed_in(&pool, &r, "u@example.com", Some(Role::Moderator)).await;
    let uri = format!("/api/v1/admin/users/{user}/require-password-change");

    send(&r, Method::POST, &uri, None, None)
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "unauthenticated");
    assert_eq!(
        send(&r, Method::POST, &uri, None, Some(&before)).await.status,
        StatusCode::FORBIDDEN
    );
    let own = format!("/api/v1/admin/users/{admin_id}/require-password-change");
    send(&r, Method::POST, &own, None, Some(&admin))
        .await
        .assert_problem(StatusCode::CONFLICT, "own_account");

    let res = send(&r, Method::POST, &uri, None, Some(&admin)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["must_change_password"], true);
    // Signed out at once.
    assert_eq!(
        get(&r, "/api/v1/me", Some(&before)).await.status,
        StatusCode::UNAUTHORIZED
    );

    let login = sign_in(&r, "u@example.com", PASSWORD).await;
    assert_eq!(login.status, StatusCode::OK, "{}", login.body);
    assert_eq!(login.body["must_change_password"], true);
    let owing = login.session_cookie().unwrap();
    assert_eq!(
        get(&r, "/api/v1/me", Some(&owing)).await.body["must_change_password"],
        true
    );
    // Neither their role nor their own pages work; public pages read as for a visitor.
    for uri in [QUEUE, "/api/v1/me/legal-notices"] {
        get(&r, uri, Some(&owing))
            .await
            .assert_problem(StatusCode::FORBIDDEN, "password_change_required");
    }
    assert_eq!(get(&r, "/api/v1/articles", Some(&owing)).await.status, StatusCode::OK);
    // Keeping the old password does not satisfy it.
    post(
        &r,
        "/api/v1/me/password",
        json!({ "new_password": PASSWORD }),
        Some(&owing),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
    let done = post(
        &r,
        "/api/v1/me/password",
        json!({ "new_password": NEW_PASSWORD }),
        Some(&owing),
    )
    .await;
    assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.body);
    assert_eq!(
        get(&r, "/api/v1/me", Some(&owing)).await.body["must_change_password"],
        false
    );
    assert_eq!(get(&r, QUEUE, Some(&owing)).await.status, StatusCode::OK);
    // From now on the current password is asked for again.
    post(
        &r,
        "/api/v1/me/password",
        json!({ "new_password": "yet another password" }),
        Some(&owing),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_log WHERE action = 'admin.password_change_required'"
        )
        .await,
        1
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn resetting_by_email_also_satisfies_a_required_change(pool: PgPool) {
    let r = router(&pool);
    let (_, admin) = signed_in(&pool, &r, "admin@example.com", Some(Role::Admin)).await;
    let (user, _) = signed_in(&pool, &r, "u@example.com", None).await;
    let uri = format!("/api/v1/admin/users/{user}/require-password-change");
    assert_eq!(
        send(&r, Method::POST, &uri, None, Some(&admin)).await.status,
        StatusCode::OK
    );
    assert_eq!(
        post(
            &r,
            "/api/v1/auth/password-reset",
            json!({ "email": "u@example.com" }),
            None
        )
        .await
        .status,
        StatusCode::ACCEPTED
    );
    let token = token_from_outbox(&pool, "email.password_reset_requested", "u@example.com").await;
    let body = json!({ "token": token, "new_password": NEW_PASSWORD });
    assert_eq!(
        post(&r, "/api/v1/auth/password-reset/confirm", body, None).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        sign_in(&r, "u@example.com", NEW_PASSWORD).await.body["must_change_password"],
        false
    );
}
