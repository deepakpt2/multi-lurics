//! Catalogue invariants: write authorization, version guards, public reads, and one record per name
//! however many songs are saved at once.

mod common;

use axum::http::{Method, StatusCode};
use axum::Router;
use common::*;
use domain::Role;
use serde_json::{json, Value};
use sqlx::PgPool;

async fn create(r: &Router, cookie: &str, path: &str, body: Value) -> Value {
    let res = post(r, &format!("/api/v1/{path}"), body, Some(cookie)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let id = res.body["id"].as_str().unwrap();
    assert_eq!(res.headers["location"], format!("/api/v1/{path}/{id}"));
    res.body
}

async fn patch(r: &Router, uri: &str, body: Value, cookie: Option<&str>) -> Res {
    send(r, Method::PATCH, uri, Some(body), cookie).await
}

fn field_codes(res: &Res) -> Vec<(String, String)> {
    res.body["errors"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| (e["field"].as_str().unwrap().into(), e["code"].as_str().unwrap().into()))
                .collect()
        })
        .unwrap_or_default()
}

fn id(v: &Value) -> &str {
    v["id"].as_str().unwrap()
}

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn unauthorized_writes_are_rejected(pool: PgPool) {
    let r = router(&pool);
    let (_, owner) = signed_in(&pool, &r, "owner@example.com", None).await;
    let (_, stranger) = signed_in(&pool, &r, "stranger@example.com", None).await;
    let (_, moderator) = signed_in(&pool, &r, "mod@example.com", Some(Role::Moderator)).await;

    let artist = create(&r, &owner, "artists", json!({ "name": "A", "kind": "group" })).await;
    let song = new_song(&pool, &owner, json!({ "title": "W" })).await;
    let album = create(&r, &owner, "albums", json!({ "title": "L", "kind": "album" })).await;
    let audit_before = count(&pool, "SELECT count(*) FROM audit_log").await;

    // Anonymous: every write is 401, before the body is even considered.
    for path in ["artists", "songs", "albums"] {
        post(&r, &format!("/api/v1/{path}"), json!({}), None)
            .await
            .assert_problem(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    let targets = [
        (
            format!("/api/v1/artists/{}", id(&artist)),
            json!({ "expected_version": 1, "name": "Hijacked" }),
        ),
        (
            format!("/api/v1/songs/{}", id(&song)),
            json!({ "expected_version": 1, "title": "Hijacked" }),
        ),
        (
            format!("/api/v1/albums/{}", id(&album)),
            json!({ "expected_version": 1, "title": "Hijacked" }),
        ),
    ];
    for (uri, body) in &targets {
        patch(&r, uri, body.clone(), None)
            .await
            .assert_problem(StatusCode::UNAUTHORIZED, "unauthenticated");
        // Another member may not edit someone else's record.
        patch(&r, uri, body.clone(), Some(&stranger))
            .await
            .assert_problem(StatusCode::FORBIDDEN, "forbidden");
        // A forged cookie is just anonymous.
        patch(&r, uri, body.clone(), Some("lyrics_session=forged"))
            .await
            .assert_problem(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    // Missing CSRF header is refused even with a valid session.
    let mut req = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/v1/artists")
        .header("content-type", "application/json")
        .header("cookie", &owner);
    req = req.header("accept", "application/json");
    raw(
        &r,
        req.body(axum::body::Body::from(r#"{"name":"N","kind":"person"}"#))
            .unwrap(),
    )
    .await
    .assert_problem(StatusCode::FORBIDDEN, "csrf_header_missing");

    assert_eq!(count(&pool, "SELECT count(*) FROM audit_log").await, audit_before);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM artists WHERE name = 'Hijacked'").await,
        0
    );
    let unchanged = get(&r, &format!("/api/v1/artists/{}", id(&artist)), None).await;
    assert_eq!(unchanged.body["version"], 1);

    // The creator and a moderator are allowed; the actor is taken from the session, not the body.
    for (uri, body) in &targets {
        let res = patch(&r, uri, body.clone(), Some(&moderator)).await;
        assert_eq!(res.status, StatusCode::OK, "{uri}: {}", res.body);
    }
    let res = patch(
        &r,
        &format!("/api/v1/artists/{}", id(&artist)),
        json!({ "expected_version": 2, "name": "Renamed", "created_by": "00000000-0000-4000-8000-000000000000" }),
        Some(&owner),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["created_by"], artist["created_by"]);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn versions_guard_updates_and_changes_are_audited(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    let song = new_song(&pool, &c, json!({ "title": "W", "singers": [{ "name": "A" }] })).await;

    // Names are never unique: two artists may share one.
    create(&r, &c, "artists", json!({ "name": "Same", "kind": "person" })).await;
    create(
        &r,
        &c,
        "artists",
        json!({ "name": "Same", "kind": "person", "disambiguation": "the drummer" }),
    )
    .await;

    // Version guard, missing version, null clears, absent leaves unchanged.
    let uri = format!("/api/v1/songs/{}", id(&song));
    let res = patch(&r, &uri, json!({ "title": "W!" }), Some(&c)).await;
    assert_eq!(field_codes(&res), [("expected_version".into(), "required".into())]);
    let res = patch_song(
        &r,
        id(&song),
        json!({ "expected_version": 1, "year": 1985, "singers": [{ "name": "B" }] }),
        Some(&c),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (res.body["year"].clone(), res.body["title"].clone()),
        (json!(1985), json!("W"))
    );
    let cleared = patch_song(&r, id(&song), json!({ "expected_version": 2, "year": null }), Some(&c)).await;
    assert_eq!(cleared.body["year"], Value::Null, "{}", cleared.body);
    let res = patch(&r, &uri, json!({ "expected_version": 1, "title": "Stale" }), Some(&c)).await;
    res.assert_problem(StatusCode::CONFLICT, "version_conflict");
    assert_eq!(res.body["current_version"], 3);
    // A no-op patch changes nothing and audits nothing.
    let audits = count(&pool, "SELECT count(*) FROM audit_log").await;
    let res = patch_song(&r, id(&song), json!({ "expected_version": 3, "title": "W" }), Some(&c)).await;
    assert_eq!(res.body["version"], 3);
    assert_eq!(count(&pool, "SELECT count(*) FROM audit_log").await, audits);

    // Two edits of one version at once: one wins.
    let (x, y) = tokio::join!(
        patch(&r, &uri, json!({ "expected_version": 3, "year": 1990 }), Some(&c)),
        patch(&r, &uri, json!({ "expected_version": 3, "year": 1991 }), Some(&c)),
    );
    let mut statuses = [x.status, y.status];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::CONFLICT],
        "{} / {}",
        x.body,
        y.body
    );

    let album = create(&r, &c, "albums", json!({ "title": "LP", "kind": "soundtrack" })).await;
    let res = patch(
        &r,
        &format!("/api/v1/albums/{}", id(&album)),
        json!({ "expected_version": 1, "release_year": 1990 }),
        Some(&c),
    )
    .await;
    assert_eq!(res.body["release_year"], 1990, "{}", res.body);

    // Every consequential change was audited.
    let actions: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT action FROM audit_log WHERE action LIKE '%.%' ORDER BY 1")
            .fetch_all(&pool)
            .await
            .unwrap();
    for a in [
        "album.created",
        "album.updated",
        "artist.created",
        "credits.changed",
        "song.created",
        "song.updated",
    ] {
        assert!(actions.contains(&a.to_owned()), "{a} missing from {actions:?}");
    }
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn reads_are_public_and_errors_are_problems(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    let artist = create(&r, &c, "artists", json!({ "name": "Fairuz", "kind": "person" })).await;
    create(&r, &c, "artists", json!({ "name": "100% Pure_", "kind": "group" })).await;

    let list = get(&r, "/api/v1/artists?prefix=FAIR", None).await;
    assert_eq!(list.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(list.body["items"][0]["id"], artist["id"]);
    // LIKE metacharacters in the prefix are literal.
    assert_eq!(
        get(&r, "/api/v1/artists?prefix=%25", None).await.body["items"],
        json!([])
    );
    assert_eq!(
        get(&r, "/api/v1/artists?prefix=100%25%20P", None).await.body["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        get(&r, "/api/v1/artists?kind=group", None).await.body["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    get(&r, "/api/v1/artists?kind=band", None)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
    get(&r, "/api/v1/artists?limit=0", None)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
    get(&r, "/api/v1/artists?cursor=nope", None)
        .await
        .assert_problem(StatusCode::BAD_REQUEST, "invalid_cursor");
    get(&r, "/api/v1/artists/not-a-uuid", None)
        .await
        .assert_problem(StatusCode::NOT_FOUND, "not_found");
    get(&r, "/api/v1/albums/00000000-0000-4000-8000-000000000000", None)
        .await
        .assert_problem(StatusCode::NOT_FOUND, "not_found");

    let res = post(&r, "/api/v1/artists", json!({ "name": " ", "kind": "band" }), Some(&c)).await;
    res.assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
    assert_eq!(
        field_codes(&res),
        [
            ("name".into(), "required".into()),
            ("kind".into(), "invalid_choice".into())
        ]
    );
    let detail = get(&r, &format!("/api/v1/artists/{}", id(&artist)), None).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.body["credits"], json!([]));
}

/// People typing the same new names at the same moment end up with one of each.
#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn songs_saved_at_once_share_new_people_and_albums(pool: PgPool) {
    let r = router(&pool);
    let (_, a) = signed_in(&pool, &r, "a@example.com", None).await;
    let (_, b) = signed_in(&pool, &r, "b@example.com", None).await;
    let form = |title: &str| {
        song_form(
            json!({ "title": title, "singers": [{ "name": "Janaki" }], "composers": [{ "name": "janaki" }],
                          "album": { "name": "Together" }, "raga": "Mohanam", "tags": ["night"] }),
        )
    };
    let (x, y) = tokio::join!(
        post(&r, "/api/v1/songs", form("One"), Some(&a)),
        post(&r, "/api/v1/songs", form("Two"), Some(&b)),
    );
    for res in [&x, &y] {
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    for table in ["artists", "albums", "ragas", "tags"] {
        assert_eq!(
            count(&pool, &format!("SELECT count(*) FROM {table}")).await,
            1,
            "{table}"
        );
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM songs WHERE album_id IS NOT NULL").await,
        2
    );
}
