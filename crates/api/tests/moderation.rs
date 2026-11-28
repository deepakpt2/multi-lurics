//! Moderation and account control: nothing is deleted, every takedown can be undone, a disabled account's
//! contributions are kept, removed or removed selectively, and duplicates and misspelt names can be fixed.

mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use common::*;
use domain::Role;
use image::{DynamicImage, ImageFormat, RgbImage};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::io::Cursor;
use uuid::Uuid;
use worker::{run_once, LogOnly, SearchIndexer};

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap_or_else(|| panic!("no id in {v}")).to_owned()
}

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

async fn index(pool: &PgPool) {
    let h = SearchIndexer {
        pool: pool.clone(),
        inner: LogOnly,
        revalidate: None,
    };
    while run_once(pool, &h).await.unwrap() > 0 {}
}

struct World {
    pool: PgPool,
    r: Router,
    member: String,
    member_id: Uuid,
    other: String,
    other_id: Uuid,
    moderator: String,
    admin: String,
    admin_id: Uuid,
}

async fn world(pool: &PgPool) -> World {
    let r = router(pool);
    let (member_id, member) = signed_in(pool, &r, "member@example.com", None).await;
    let (other_id, other) = signed_in(pool, &r, "other@example.com", None).await;
    let (_, moderator) = signed_in(pool, &r, "mod@example.com", Some(Role::Moderator)).await;
    let (admin_id, admin) = signed_in(pool, &r, "admin@example.com", Some(Role::Admin)).await;
    World {
        pool: pool.clone(),
        r,
        member,
        member_id,
        other,
        other_id,
        moderator,
        admin,
        admin_id,
    }
}

/// A request that must succeed.
async fn ok(w: &World, method: Method, uri: &str, body: Option<Value>, who: &str) -> Value {
    let res = send(&w.r, method.clone(), uri, body, Some(who)).await;
    assert!(res.status.is_success(), "{method} {uri}: {} {}", res.status, res.body);
    res.body
}

async fn read(w: &World, uri: &str, who: &str) -> Value {
    ok(w, Method::GET, uri, None, who).await
}

async fn make(w: &World, uri: &str, body: Value, who: &str) -> Value {
    ok(w, Method::POST, uri, Some(body), who).await
}

async fn status(w: &World, uri: &str, who: Option<&str>) -> StatusCode {
    get(&w.r, uri, who).await.status
}

async fn song(w: &World, who: &str, title: &str, extra: Value) -> Value {
    let mut body = json!({ "title": title });
    for (k, v) in extra.as_object().expect("song fields") {
        body[k] = v.clone();
    }
    new_song(&w.pool, who, body).await
}

async fn artist(w: &World, who: &str, name: &str) -> Value {
    make(w, "/api/v1/artists", json!({ "name": name, "kind": "person" }), who).await
}

/// Lyrics submitted by `who` and published by the moderator.
async fn lyric(w: &World, who: &str, song: &str, lang: &str, text: &str) -> String {
    let made = make(
        w,
        &format!("/api/v1/songs/{song}/contributions"),
        json!({ "type": "original", "language": lang, "script": "Latn", "body": text }),
        who,
    )
    .await;
    let c = id(&made);
    if made["status"] != "published" {
        make(
            w,
            &format!("/api/v1/contributions/{c}/publish"),
            json!({ "expected_parent_revision_id": made["current_revision_id"] }),
            &w.moderator,
        )
        .await;
    }
    c
}

async fn comment(w: &World, who: &str, contribution: &str, body: &str) -> String {
    id(&make(
        w,
        &format!("/api/v1/contributions/{contribution}/comments"),
        json!({ "body": body }),
        who,
    )
    .await)
}

async fn take_down(w: &World, kind: &str, target: &str) -> Res {
    post(
        &w.r,
        "/api/v1/moderation/removals",
        json!({ "kind": kind, "target_id": target, "reason": "spam" }),
        Some(&w.moderator),
    )
    .await
}

/// Removes and returns the removal id.
async fn removed(w: &World, kind: &str, target: &str) -> String {
    let res = take_down(w, kind, target).await;
    assert_eq!(res.status, StatusCode::CREATED, "{kind}: {}", res.body);
    id(&res.body)
}

async fn restore(w: &World, removal: &str) -> Res {
    send(
        &w.r,
        Method::POST,
        &format!("/api/v1/moderation/removals/{removal}/restore"),
        None,
        Some(&w.moderator),
    )
    .await
}

async fn restored(w: &World, removal: &str) {
    let res = restore(w, removal).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.body["restored_at"].is_string(), "{}", res.body);
}

fn items(v: &Value) -> &Vec<Value> {
    v["items"].as_array().unwrap_or_else(|| panic!("no items in {v}"))
}

fn has(list: &Value, wanted: &str) -> bool {
    items(list).iter().any(|i| i["id"] == wanted)
}

async fn found(w: &World, q: &str, wanted: &str) -> bool {
    index(&w.pool).await;
    let res = get(&w.r, &format!("/api/v1/search?q={q}"), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body.to_string().contains(wanted)
}

// ---------- who may ----------

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn staff_tools_are_refused_to_members(pool: PgPool) {
    let w = world(&pool).await;
    let ghost = Uuid::new_v4();
    let calls = [
        (Method::GET, "/api/v1/moderation/removals".to_owned(), None),
        (
            Method::POST,
            "/api/v1/moderation/removals".to_owned(),
            Some(json!({ "kind": "song", "target_id": ghost, "reason": "x" })),
        ),
        (
            Method::POST,
            format!("/api/v1/moderation/removals/{ghost}/restore"),
            None,
        ),
        (Method::GET, "/api/v1/moderation/summary".to_owned(), None),
        (Method::GET, "/api/v1/moderation/terms/raga".to_owned(), None),
        (Method::GET, "/api/v1/moderation/aliases".to_owned(), None),
        (
            Method::POST,
            "/api/v1/moderation/song-merges".to_owned(),
            Some(json!({ "from_id": ghost, "into_id": ghost })),
        ),
        (
            Method::GET,
            format!("/api/v1/admin/users/{}/activity", w.other_id),
            None,
        ),
        (
            Method::POST,
            format!("/api/v1/admin/users/{}/verify-email", w.other_id),
            None,
        ),
        (
            Method::POST,
            format!("/api/v1/admin/users/{}/password-reset", w.other_id),
            None,
        ),
    ];
    for (method, uri, body) in calls {
        assert_eq!(
            send(&w.r, method.clone(), &uri, body.clone(), None).await.status,
            StatusCode::UNAUTHORIZED,
            "{method} {uri}"
        );
        assert_eq!(
            send(&w.r, method.clone(), &uri, body, Some(&w.member)).await.status,
            StatusCode::FORBIDDEN,
            "{method} {uri}"
        );
    }
    // Merging songs and looking into an account are for administrators only.
    for (method, uri, body) in [
        (
            Method::POST,
            "/api/v1/moderation/song-merges".to_owned(),
            Some(json!({ "from_id": ghost, "into_id": ghost })),
        ),
        (
            Method::GET,
            format!("/api/v1/admin/users/{}/activity", w.other_id),
            None,
        ),
    ] {
        assert_eq!(
            send(&w.r, method, &uri, body, Some(&w.moderator)).await.status,
            StatusCode::FORBIDDEN,
            "{uri}"
        );
    }
    take_down(&w, "playlist", &ghost.to_string())
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
    take_down(&w, "song", &ghost.to_string())
        .await
        .assert_problem(StatusCode::NOT_FOUND, "not_found");
    post(
        &w.r,
        "/api/v1/moderation/removals",
        json!({ "kind": "song", "target_id": ghost, "reason": "  " }),
        Some(&w.moderator),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
}

// ---------- removing and restoring ----------

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn removed_lyrics_leave_the_public_and_come_back_as_they_were(pool: PgPool) {
    let w = world(&pool).await;
    let s = id(&song(&w, &w.member, "Monsoon", json!({})).await);
    let c = lyric(&w, &w.member, &s, "en", "zebra crossing").await;
    let public = format!("/api/v1/contributions/{c}");
    let song_uri = format!("/api/v1/songs/{s}");
    assert_eq!(status(&w, &song_uri, None).await, StatusCode::OK);
    assert!(found(&w, "zebra", &s).await);

    let r = removed(&w, "lyric", &c).await;
    take_down(&w, "lyric", &c)
        .await
        .assert_problem(StatusCode::CONFLICT, "already_removed");
    assert_ne!(status(&w, &public, None).await, StatusCode::OK);
    assert_eq!(status(&w, &song_uri, None).await, StatusCode::NOT_FOUND);
    assert!(!found(&w, "zebra", &s).await);
    // Nothing was deleted.
    assert_eq!(count(&pool, "SELECT count(*) FROM lyric_revisions").await, 1);

    let list = read(&w, "/api/v1/moderation/removals", &w.moderator).await;
    let entry = &items(&list)[0];
    assert_eq!(
        (&entry["kind"], &entry["context"], &entry["reason"]),
        (&json!("lyric"), &json!("Monsoon"), &json!("spam"))
    );
    assert_eq!(entry["subject_user"], w.member_id.to_string());

    restored(&w, &r).await;
    restore(&w, &r)
        .await
        .assert_problem(StatusCode::CONFLICT, "already_restored");
    assert_eq!(status(&w, &public, None).await, StatusCode::OK);
    assert!(found(&w, "zebra", &s).await);
    assert!(items(&read(&w, "/api/v1/moderation/removals", &w.moderator).await).is_empty());
    let done = read(&w, "/api/v1/moderation/removals?state=restored", &w.moderator).await;
    assert_eq!(items(&done).len(), 1);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_log WHERE action IN ('contribution.removed', 'contribution.removal_undone')"
        )
        .await,
        2
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_removed_song_takes_its_lyrics_with_it_and_brings_them_back(pool: PgPool) {
    let w = world(&pool).await;
    let s = id(&song(&w, &w.member, "Spam Song", json!({})).await);
    let c = lyric(&w, &w.member, &s, "en", "buy things").await;
    let uri = format!("/api/v1/songs/{s}");

    let r = removed(&w, "song", &s).await;
    assert_eq!(status(&w, &uri, None).await, StatusCode::NOT_FOUND);
    assert_eq!(status(&w, &uri, Some(&w.member)).await, StatusCode::NOT_FOUND);
    assert_eq!(status(&w, &uri, Some(&w.moderator)).await, StatusCode::OK);
    assert!(!has(&read(&w, "/api/v1/songs", &w.member).await, &s));
    assert!(!found(&w, "spam%20song", &s).await);
    // No one can add to it while it is down.
    post(
        &w.r,
        &format!("/api/v1/songs/{s}/contributions"),
        json!({ "type": "original", "language": "fr", "script": "Latn", "body": "encore" }),
        Some(&w.member),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "song_hidden");
    // The list shows the song only; its lyrics are part of that entry.
    let list = read(&w, "/api/v1/moderation/removals", &w.moderator).await;
    assert_eq!(items(&list).len(), 1);
    assert_eq!(items(&list)[0]["kind"], "song");
    let child: String = sqlx::query_scalar("SELECT id::text FROM content_removals WHERE kind = 'lyric'")
        .fetch_one(&pool)
        .await
        .unwrap();
    restore(&w, &child)
        .await
        .assert_problem(StatusCode::CONFLICT, "song_hidden");

    restored(&w, &r).await;
    assert_eq!(status(&w, &uri, None).await, StatusCode::OK);
    assert_eq!(
        status(&w, &format!("/api/v1/contributions/{c}"), None).await,
        StatusCode::OK
    );
    assert!(found(&w, "spam%20song", &s).await);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM content_removals WHERE restored_at IS NULL").await,
        0
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn unreviewed_songs_are_listed_only_for_their_creator_and_moderators(pool: PgPool) {
    let w = world(&pool).await;
    let s = id(&song(&w, &w.member, "Not Yet", json!({})).await);
    let uri = format!("/api/v1/songs/{s}");
    assert_eq!(status(&w, &uri, None).await, StatusCode::NOT_FOUND);
    assert_eq!(status(&w, &uri, Some(&w.other)).await, StatusCode::OK);
    assert!(!has(&get(&w.r, "/api/v1/songs", None).await.body, &s));
    assert!(!has(&read(&w, "/api/v1/songs", &w.other).await, &s));
    assert!(has(&read(&w, "/api/v1/songs", &w.member).await, &s));
    assert!(has(&read(&w, "/api/v1/songs", &w.moderator).await, &s));
    assert!(!found(&w, "not%20yet", &s).await);

    lyric(&w, &w.member, &s, "en", "now").await;
    assert!(has(&get(&w.r, "/api/v1/songs", None).await.body, &s));
    assert!(found(&w, "not%20yet", &s).await);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn removed_artists_and_albums_leave_their_songs_and_return_to_them(pool: PgPool) {
    let w = world(&pool).await;
    let a = artist(&w, &w.member, "Spam Artist").await;
    let made = song(
        &w,
        &w.member,
        "Kept",
        json!({ "singers": [{ "id": a["id"] }], "album": { "name": "Spam Album" }, "album_kind": "album" }),
    )
    .await;
    let s = id(&made);
    lyric(&w, &w.member, &s, "en", "words").await;
    let (aid, album) = (id(&a), made["album_id"].as_str().unwrap().to_owned());
    let song_uri = format!("/api/v1/songs/{s}");

    let ra = removed(&w, "artist", &aid).await;
    let rb = removed(&w, "album", &album).await;
    let now = get(&w.r, &song_uri, None).await.body;
    assert_eq!(now["credits"], json!([]), "{now}");
    assert!(now["album_id"].is_null(), "{now}");
    for uri in [format!("/api/v1/artists/{aid}"), format!("/api/v1/albums/{album}")] {
        assert_eq!(status(&w, &uri, None).await, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(status(&w, &uri, Some(&w.moderator)).await, StatusCode::OK, "{uri}");
    }
    assert!(!has(&get(&w.r, "/api/v1/artists", None).await.body, &aid));
    assert!(!has(&get(&w.r, "/api/v1/albums", None).await.body, &album));
    assert!(!found(&w, "spam%20artist", &aid).await);

    restored(&w, &ra).await;
    restored(&w, &rb).await;
    let now = get(&w.r, &song_uri, None).await.body;
    assert_eq!(now["credits"][0]["artist_id"], aid.as_str(), "{now}");
    assert_eq!(now["album_id"], album.as_str(), "{now}");
    assert!(found(&w, "spam%20artist", &aid).await);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn translated_and_alternative_names_are_removed_queued_and_restored(pool: PgPool) {
    let w = world(&pool).await;
    let a = id(&artist(&w, &w.member, "Chitra").await);
    let alias = id(&make(
        &w,
        &format!("/api/v1/entities/artist/{a}/aliases"),
        json!({ "alias": "Chithra", "source": "liner notes" }),
        &w.member,
    )
    .await);
    let queue = read(&w, "/api/v1/moderation/aliases", &w.moderator).await;
    assert_eq!(items(&queue)[0]["id"], alias.as_str());
    assert_eq!(items(&queue)[0]["entity_label"], "Chitra", "{queue}");
    make(&w, &format!("/api/v1/aliases/{alias}/verify"), json!({}), &w.moderator).await;
    assert!(items(&read(&w, "/api/v1/moderation/aliases", &w.moderator).await).is_empty());
    let translation = id(&make(
        &w,
        &format!("/api/v1/entities/artist/{a}/localizations"),
        json!({ "language": "ml", "script": "Mlym", "name": "ചിത്ര", "provenance": "original",
                "source": "liner notes" }),
        &w.moderator,
    )
    .await);

    for (kind, target, table) in [
        ("alias", &alias, "entity_aliases"),
        ("translation", &translation, "entity_localizations"),
    ] {
        let before: String =
            sqlx::query_scalar(&format!("SELECT verification_state FROM {table} WHERE id = '{target}'"))
                .fetch_one(&pool)
                .await
                .unwrap();
        let r = removed(&w, kind, target).await;
        let state = format!("SELECT count(*) FROM {table} WHERE id = '{target}' AND verification_state = 'rejected'");
        assert_eq!(count(&pool, &state).await, 1, "{kind}");
        restored(&w, &r).await;
        let back: String = sqlx::query_scalar(&format!("SELECT verification_state FROM {table} WHERE id = '{target}'"))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(back, before, "{kind}");
    }
}

async fn upload(w: &World, who: &str, artist: &str, seed: u8) -> String {
    let img = DynamicImage::ImageRgb8(RgbImage::from_fn(200, 200, |x, y| {
        image::Rgb([(x as u8).wrapping_add(seed), y as u8, seed])
    }));
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png).unwrap();
    let mut body = Vec::new();
    for (name, text) in [("rights", "true"), ("entity_type", "artist"), ("entity_id", artist)] {
        body.extend(format!("--B\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{text}\r\n").as_bytes());
    }
    body.extend(
        b"--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"x.png\"\r\nContent-Type: image/png\r\n\r\n",
    );
    body.extend(png.into_inner());
    body.extend(b"\r\n--B--\r\n");
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/images")
        .header("x-requested-with", "test")
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=B")
        .header(header::COOKIE, who)
        .body(Body::from(body))
        .unwrap();
    let res = raw(&w.r, request).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    id(&res.body)
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn an_approved_picture_can_be_removed_and_restored_unless_replaced(pool: PgPool) {
    // One router for the whole test: it owns the folder the pictures are stored in.
    let w = world(&pool).await;
    let a = id(&artist(&w, &w.member, "Yesudas").await);
    let state = format!("/api/v1/entities/artist/{a}/images");
    let first = upload(&w, &w.moderator, &a, 1).await;
    let media = format!("/api/v1/media/{first}/64");
    assert_eq!(status(&w, &media, None).await, StatusCode::OK);

    let r = removed(&w, "image", &first).await;
    assert_eq!(status(&w, &media, None).await, StatusCode::NOT_FOUND);
    assert!(get(&w.r, &state, None).await.body["current"].is_null());
    restored(&w, &r).await;
    assert_eq!(status(&w, &media, None).await, StatusCode::OK);
    assert_eq!(get(&w.r, &state, None).await.body["current"], first.as_str());

    // Rejecting an approved picture is a removal too, so it can still come back.
    make(
        &w,
        &format!("/api/v1/images/{first}/reject"),
        json!({ "note": "wrong person" }),
        &w.moderator,
    )
    .await;
    let r: String =
        sqlx::query_scalar("SELECT id::text FROM content_removals WHERE kind = 'image' AND restored_at IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    upload(&w, &w.moderator, &a, 2).await;
    restore(&w, &r).await.assert_problem(StatusCode::CONFLICT, "replaced");
}

// ---------- comments, reports and appeals ----------

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn queues_show_what_was_reported_and_a_report_can_remove_the_lyrics(pool: PgPool) {
    let w = world(&pool).await;
    let s = id(&song(&w, &w.member, "Reported", json!({})).await);
    let c = lyric(&w, &w.member, &s, "en", "copied words").await;
    let cm = comment(&w, &w.member, &c, "rude remark").await;

    let report = |kind: &str, target: &str| json!({ "target_type": kind, "target_id": target, "reason": "abuse" });
    let on_lyric = id(&make(&w, "/api/v1/reports", report("contribution", &c), &w.other).await);
    make(&w, "/api/v1/reports", report("comment", &cm), &w.other).await;
    let queue = read(&w, "/api/v1/moderation/reports", &w.moderator).await;
    for item in items(&queue) {
        let target = &item["target"];
        assert_eq!(target["song_title"], "Reported", "{item}");
        assert_eq!(target["contribution_id"], c.as_str());
        assert_eq!(target["author_id"], w.member_id.to_string());
        let want = if item["target_type"] == "comment" {
            "rude remark"
        } else {
            "copied words"
        };
        assert_eq!(target["text"], want);
    }
    let summary = read(&w, "/api/v1/moderation/summary", &w.moderator).await;
    assert_eq!(summary["reports"], 2);

    // The comment action does not fit a lyric report.
    post(
        &w.r,
        &format!("/api/v1/moderation/reports/{on_lyric}/resolve"),
        json!({ "resolution": "upheld", "action": "hide_comment" }),
        Some(&w.moderator),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
    make(
        &w,
        &format!("/api/v1/moderation/reports/{on_lyric}/resolve"),
        json!({ "resolution": "upheld", "action": "remove_lyric", "note": "copied" }),
        &w.moderator,
    )
    .await;
    assert_eq!(
        status(&w, &format!("/api/v1/songs/{s}"), None).await,
        StatusCode::NOT_FOUND
    );
    let list = read(&w, "/api/v1/moderation/removals?kind=lyric", &w.moderator).await;
    assert_eq!(items(&list)[0]["target_id"], c.as_str());
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_comment_removed_without_a_report_can_be_appealed_and_comes_back(pool: PgPool) {
    let w = world(&pool).await;
    let (_, second) = signed_in(&pool, &w.r, "mod2@example.com", Some(Role::Moderator)).await;
    let s = id(&song(&w, &w.member, "Talk", json!({})).await);
    let c = lyric(&w, &w.member, &s, "en", "words").await;
    let cm = comment(&w, &w.other, &c, "fair point").await;
    let score = format!(
        "SELECT coalesce(sum(points), 0)::bigint FROM reputation_events WHERE user_id = '{}'",
        w.other_id
    );
    let before = count(&pool, &score).await;

    removed(&w, "comment", &cm).await;
    assert!(count(&pool, &score).await < before);
    let appeal = id(&make(
        &w,
        "/api/v1/appeals",
        json!({ "comment_id": cm, "message": "this was fine" }),
        &w.other,
    )
    .await);
    let queue = read(&w, "/api/v1/moderation/appeals", &second).await;
    assert_eq!(items(&queue)[0]["target"]["text"], "fair point", "{queue}");
    make(
        &w,
        &format!("/api/v1/moderation/appeals/{appeal}/decide"),
        json!({ "decision": "upheld", "note": "agreed" }),
        &second,
    )
    .await;
    assert_eq!(count(&pool, &score).await, before);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM content_removals WHERE restored_at IS NULL").await,
        0
    );
    let shown = read(&w, &format!("/api/v1/contributions/{c}/comments"), &w.other).await;
    assert_eq!(items(&shown).len(), 1);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_contributor_sees_takedowns_of_their_own_lyrics(pool: PgPool) {
    let w = world(&pool).await;
    let s = id(&song(&w, &w.member, "Claimed", json!({})).await);
    let c = lyric(&w, &w.member, &s, "en", "words").await;
    let filed = post(
        &w.r,
        "/api/v1/legal/notices",
        json!({ "kind": "copyright", "contribution_id": c, "contact_name": "Rights Holder",
                "contact_email": "owner@example.org", "statement": "These lyrics are my copyrighted work.",
                "good_faith": true }),
        None,
    )
    .await;
    assert_eq!(filed.status, StatusCode::CREATED, "{}", filed.body);
    let notice: String = sqlx::query_scalar("SELECT id::text FROM legal_notices")
        .fetch_one(&pool)
        .await
        .unwrap();
    // Open notices are not shown to the contributor.
    assert!(items(&read(&w, "/api/v1/me/legal-notices", &w.member).await).is_empty());
    make(
        &w,
        &format!("/api/v1/moderation/legal/notices/{notice}/decide"),
        json!({ "action": "takedown", "note": "claim accepted" }),
        &w.moderator,
    )
    .await;
    let mine = read(&w, "/api/v1/me/legal-notices", &w.member).await;
    let entry = &items(&mine)[0];
    assert_eq!(entry["notice_id"], notice.as_str(), "{mine}");
    assert_eq!(entry["song_title"], "Claimed");
    assert_eq!(entry["statement"], "", "the complainant's words stay private");
    assert!(!mine.to_string().contains("owner@example.org"));
    assert!(items(&read(&w, "/api/v1/me/legal-notices", &w.other).await).is_empty());
}

// ---------- accounts ----------

struct Added {
    /// Their song that only they worked on.
    own: String,
    own_lyric: String,
    /// Their song that someone else added lyrics to.
    shared: String,
    shared_lyric: String,
    /// Their lyrics on someone else's song.
    guest_lyric: String,
    guest_comment: String,
    host: String,
}

async fn contributions(w: &World) -> Added {
    let own = id(&song(w, &w.member, "Own Song", json!({})).await);
    let own_lyric = lyric(w, &w.member, &own, "en", "mine alone").await;
    let shared = id(&song(w, &w.member, "Shared Song", json!({})).await);
    let shared_lyric = lyric(w, &w.member, &shared, "en", "my half").await;
    lyric(w, &w.other, &shared, "fr", "leur moitie").await;
    let host = id(&song(w, &w.other, "Host Song", json!({})).await);
    let hosted = lyric(w, &w.other, &host, "en", "hosting").await;
    let guest_lyric = lyric(w, &w.member, &host, "fr", "invite").await;
    let guest_comment = comment(w, &w.member, &hosted, "hello").await;
    Added {
        own,
        own_lyric,
        shared,
        shared_lyric,
        guest_lyric,
        guest_comment,
        host,
    }
}

async fn disable(w: &World, body: Value) -> Res {
    post(
        &w.r,
        &format!("/api/v1/admin/users/{}/disable", w.member_id),
        body,
        Some(&w.admin),
    )
    .await
}

async fn enable(w: &World, restore: Vec<Value>) -> Value {
    make(
        w,
        &format!("/api/v1/admin/users/{}/enable", w.member_id),
        json!({ "restore": restore }),
        &w.admin,
    )
    .await
}

async fn lyric_status(w: &World, c: &str) -> String {
    sqlx::query_scalar(&format!("SELECT status FROM contributions WHERE id = '{c}'"))
        .fetch_one(&w.pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn disabling_asks_what_happens_to_the_contributions(pool: PgPool) {
    let w = world(&pool).await;
    let added = contributions(&w).await;
    for (body, field) in [
        (json!({ "content": "" }), "content"),
        (json!({ "content": "some" }), "content"),
        (json!({ "content": "selected" }), "items"),
        (
            json!({ "content": "keep", "items": [{ "kind": "lyric", "id": added.own_lyric }] }),
            "items",
        ),
        // Someone else's work cannot be removed this way.
        (
            json!({ "content": "selected", "items": [{ "kind": "song", "id": added.host }] }),
            "items",
        ),
    ] {
        let res = disable(&w, body.clone()).await;
        res.assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
        assert_eq!(res.body["errors"][0]["field"], field, "{body}");
    }
    // A refused request changes nothing.
    assert_eq!(status(&w, "/api/v1/me", Some(&w.member)).await, StatusCode::OK);

    let activity = read(&w, &format!("/api/v1/admin/users/{}/activity", w.member_id), &w.admin).await;
    let item = |wanted: &str| {
        items(&activity)
            .iter()
            .find(|i| i["id"] == wanted)
            .unwrap_or_else(|| panic!("{wanted} not in {activity}"))
            .clone()
    };
    assert_eq!(item(&added.own)["shared"], false);
    assert_eq!(item(&added.shared)["shared"], true);
    assert_eq!(item(&added.guest_comment)["removable"], true);
    assert_eq!(item(&added.guest_lyric)["context"], "Host Song");

    let kept = disable(&w, json!({ "content": "keep", "reason": "cooling off" })).await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    assert_eq!(
        (&kept.body["removed"], &kept.body["user"]["status"]),
        (&json!(0), &json!("disabled"))
    );
    assert_eq!(
        status(&w, "/api/v1/me", Some(&w.member)).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        status(&w, &format!("/api/v1/songs/{}", added.own), None).await,
        StatusCode::OK
    );
    // The account still exists.
    assert_eq!(count(&pool, "SELECT count(*) FROM users").await, 4);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn selected_contributions_are_removed_and_offered_back(pool: PgPool) {
    let w = world(&pool).await;
    let added = contributions(&w).await;
    let res = disable(
        &w,
        json!({ "content": "selected", "reason": "spam", "items": [
            { "kind": "lyric", "id": added.guest_lyric },
            { "kind": "comment", "id": added.guest_comment } ] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["removed"], 2);
    assert_eq!(lyric_status(&w, &added.guest_lyric).await, "removed");
    assert_eq!(lyric_status(&w, &added.own_lyric).await, "published");

    let list = read(
        &w,
        &format!("/api/v1/moderation/removals?user_id={}", w.member_id),
        &w.admin,
    )
    .await;
    let ids: Vec<Value> = items(&list).iter().map(|i| i["id"].clone()).collect();
    assert_eq!(ids.len(), 2);
    assert!(items(&list)
        .iter()
        .all(|i| i["batch_id"].is_string() && i["reason"] == "spam"));

    // Someone else's removal, or an unknown one, cannot be undone through this account.
    post(
        &w.r,
        &format!("/api/v1/admin/users/{}/enable", w.member_id),
        json!({ "restore": [Uuid::new_v4()] }),
        Some(&w.admin),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
    assert_eq!(
        count(&pool, "SELECT count(*) FROM users WHERE status = 'disabled'").await,
        1
    );

    // The song the guest lyrics were on has been taken down since: that one cannot come back yet.
    removed(&w, "song", &added.host).await;
    let back = enable(&w, ids).await;
    assert_eq!(back["user"]["status"], "active");
    // The comment comes back; the lyrics stay down until their song is restored.
    assert_eq!(back["restored"], 1, "{back}");
    assert_eq!(back["not_restored"].as_array().unwrap().len(), 1);
    assert_eq!(lyric_status(&w, &added.guest_lyric).await, "removed");
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn removing_everything_leaves_what_others_depend_on(pool: PgPool) {
    let w = world(&pool).await;
    let added = contributions(&w).await;
    let res = disable(&w, json!({ "content": "all" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.body["removed"].as_i64().unwrap() >= 5, "{}", res.body);
    for c in [&added.own_lyric, &added.shared_lyric, &added.guest_lyric] {
        assert_eq!(lyric_status(&w, c).await, "removed");
    }
    // Their own song is gone; the one with another person's lyrics and that person's work stay.
    assert_eq!(
        status(&w, &format!("/api/v1/songs/{}", added.own), None).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status(&w, &format!("/api/v1/songs/{}", added.shared), None).await,
        StatusCode::OK
    );
    assert_eq!(
        status(&w, &format!("/api/v1/songs/{}", added.host), None).await,
        StatusCode::OK
    );

    let list = read(
        &w,
        &format!("/api/v1/moderation/removals?user_id={}&limit=100", w.member_id),
        &w.admin,
    )
    .await;
    let ids = items(&list).iter().map(|i| i["id"].clone()).collect::<Vec<_>>();
    let wanted = ids.len();
    let back = enable(&w, ids).await;
    assert_eq!(back["restored"].as_u64().unwrap() as usize, wanted, "{back}");
    assert_eq!(back["not_restored"], json!([]));
    for c in [&added.own_lyric, &added.shared_lyric, &added.guest_lyric] {
        assert_eq!(lyric_status(&w, c).await, "published");
    }
    assert_eq!(
        status(&w, &format!("/api/v1/songs/{}", added.own), None).await,
        StatusCode::OK
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn admins_find_accounts_help_with_sign_in_and_read_the_trail(pool: PgPool) {
    let w = world(&pool).await;
    let register_res = register(&w.r, "new@example.com").await;
    assert_eq!(register_res.status, StatusCode::ACCEPTED);
    let unverified = read(&w, "/api/v1/admin/users?status=unverified", &w.admin).await;
    assert_eq!(items(&unverified).len(), 1);
    let new = id(&items(&unverified)[0]);
    let mods = read(&w, "/api/v1/admin/users?role=moderator", &w.admin).await;
    assert_eq!(items(&mods).len(), 1);
    assert_eq!(
        status(&w, "/api/v1/admin/users?status=deleted", Some(&w.admin)).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let verified = make(
        &w,
        &format!("/api/v1/admin/users/{new}/verify-email"),
        json!({}),
        &w.admin,
    )
    .await;
    assert_eq!(verified["status"], "active");
    let login = post(
        &w.r,
        "/api/v1/auth/login",
        json!({ "email": "new@example.com", "password": PASSWORD }),
        None,
    )
    .await;
    assert_eq!(login.status, StatusCode::OK, "{}", login.body);

    let reset = format!("/api/v1/admin/users/{new}/password-reset");
    assert_eq!(
        send(&w.r, Method::POST, &reset, None, Some(&w.admin)).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(
        !token_from_outbox(&pool, "email.password_reset_requested", "new@example.com")
            .await
            .is_empty()
    );
    make(
        &w,
        &format!("/api/v1/admin/users/{new}/disable"),
        json!({ "content": "keep" }),
        &w.admin,
    )
    .await;
    send(&w.r, Method::POST, &reset, None, Some(&w.admin))
        .await
        .assert_problem(StatusCode::CONFLICT, "account_disabled");

    // There is no way to delete an account.
    assert_eq!(
        send(
            &w.r,
            Method::DELETE,
            &format!("/api/v1/admin/users/{new}"),
            None,
            Some(&w.admin)
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );

    let trail = read(
        &w,
        &format!(
            "/api/v1/admin/audit-events?target_type=user&target_id={new}&actor_id={}",
            w.admin_id
        ),
        &w.admin,
    )
    .await;
    assert_eq!(items(&trail).len(), 3, "{trail}");
    assert!(items(&trail).iter().all(|e| e["actor_name"] == "Test User"));
    let one = read(
        &w,
        "/api/v1/admin/audit-events?action=admin.password_reset_sent",
        &w.admin,
    )
    .await;
    assert_eq!(items(&one).len(), 1);
}

// ---------- duplicates and names ----------

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn merging_a_duplicate_song_moves_its_lyrics_and_sends_readers_on(pool: PgPool) {
    let w = world(&pool).await;
    let keep = song(&w, &w.member, "Kaatrin Mozhi", json!({})).await;
    let dup = song(
        &w,
        &w.other,
        "Katrin Mozhi",
        json!({ "year": 1999, "tags": ["rain"], "raga": "Mohanam" }),
    )
    .await;
    let (k, d) = (id(&keep), id(&dup));
    let first = lyric(&w, &w.member, &k, "en", "first text").await;
    let second = lyric(&w, &w.other, &d, "en", "second text").await;
    index(&pool).await;

    post(
        &w.r,
        "/api/v1/moderation/song-merges",
        json!({ "from_id": k, "into_id": k }),
        Some(&w.admin),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed");
    post(
        &w.r,
        "/api/v1/moderation/song-merges",
        json!({ "from_id": d, "into_id": k, "expected_from_version": dup["version"], "expected_into_version": 99 }),
        Some(&w.admin),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "version_conflict");
    let versions = json!({ "from_id": d, "into_id": k, "expected_from_version": dup["version"],
                           "expected_into_version": keep["version"] });
    let done = make(&w, "/api/v1/moderation/song-merges", versions.clone(), &w.admin).await;
    assert_eq!(done["lyrics"], 1);

    let now = get(&w.r, &format!("/api/v1/songs/{k}"), None).await.body;
    assert_eq!(
        (&now["year"], &now["raga"], &now["tags"]),
        (&json!(1999), &json!("Mohanam"), &json!(["rain"]))
    );
    // The old address answers with the song that stayed.
    let old = get(&w.r, &format!("/api/v1/songs/{d}"), None).await;
    assert_eq!(old.status, StatusCode::OK, "{}", old.body);
    assert_eq!(old.body["id"], k.as_str());
    for c in [&first, &second] {
        let moved: Uuid = sqlx::query_scalar(&format!("SELECT song_id FROM contributions WHERE id = '{c}'"))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(moved.to_string(), k);
    }
    assert_eq!(
        count(
            &pool,
            &format!("SELECT count(*) FROM contributions WHERE song_id = '{k}' AND is_primary AND type = 'original'")
        )
        .await,
        1
    );
    index(&pool).await;
    let results = get(&w.r, "/api/v1/search?q=katrin%20mozhi", None)
        .await
        .body
        .to_string();
    assert!(results.contains(&k) && !results.contains(&d), "{results}");
    let moved = get(&w.r, "/api/v1/pages/song/katrin-mozhi?locale=en", None).await;
    assert_eq!(moved.status, StatusCode::MOVED_PERMANENTLY, "{}", moved.body);
    assert_eq!(moved.body["slug"], "kaatrin-mozhi");
    // It cannot be merged again or brought back.
    post(&w.r, "/api/v1/moderation/song-merges", versions, Some(&w.admin))
        .await
        .assert_problem(StatusCode::CONFLICT, "removed");
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn ragas_deities_and_tags_can_be_renamed_but_not_onto_each_other(pool: PgPool) {
    let w = world(&pool).await;
    let a = id(&song(&w, &w.member, "A", json!({ "raga": "Mohnam", "tags": ["night"] })).await);
    song(&w, &w.member, "B", json!({ "raga": "Kalyani" })).await;
    let list = read(&w, "/api/v1/moderation/terms/raga", &w.moderator).await;
    assert_eq!(items(&list).len(), 2);
    let wrong = read(&w, "/api/v1/moderation/terms/raga?q=mohn", &w.moderator).await;
    let term = items(&wrong)[0].clone();
    assert_eq!(term["songs"], 1);
    let uri = format!("/api/v1/moderation/terms/raga/{}", id(&term));
    let rename = |name: &str, version: &Value| Some(json!({ "name": name, "expected_version": version }));

    let taken = send(
        &w.r,
        Method::PATCH,
        &uri,
        rename("kalyani", &term["version"]),
        Some(&w.moderator),
    )
    .await;
    taken.assert_problem(StatusCode::CONFLICT, "name_taken");
    assert!(taken.body["existing_id"].is_string(), "{}", taken.body);
    let done = ok(
        &w,
        Method::PATCH,
        &uri,
        rename("Mohanam", &term["version"]),
        &w.moderator,
    )
    .await;
    assert_eq!(done["name"], "Mohanam");
    send(
        &w.r,
        Method::PATCH,
        &uri,
        rename("Other", &term["version"]),
        Some(&w.moderator),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "version_conflict");
    assert_eq!(
        read(&w, &format!("/api/v1/songs/{a}"), &w.member).await["raga"],
        "Mohanam"
    );
    assert_eq!(
        status(&w, "/api/v1/moderation/terms/mood", Some(&w.moderator)).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        items(&read(&w, "/api/v1/moderation/terms/tag", &w.moderator).await)[0]["name"],
        "night"
    );
}
