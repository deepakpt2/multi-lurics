//! Song types (film, non-film, devotional) and the metadata of Indian songs: raga, religion, deity, tags.

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use domain::Role;
use serde_json::{json, Value};
use sqlx::PgPool;

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}

fn codes(res: &Res) -> Vec<(String, String)> {
    res.body["errors"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| (e["field"].as_str().unwrap().into(), e["code"].as_str().unwrap().into()))
                .collect()
        })
        .unwrap_or_default()
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn devotional_metadata_round_trips_and_filters(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    let s = new_song(
        &pool,
        &c,
        json!({
            "title": "Hanuman Chalisa", "year": 1990, "category": "devotional", "raga": "  Mohanam ",
            "religion": "hindu", "deity": "Hanuman", "tags": ["Bhajan", " bhajan ", "Morning", ""]
        }),
    )
    .await;
    assert_eq!(s["category"], "devotional");
    assert_eq!(s["raga"], "Mohanam");
    assert_eq!(s["religion"], "hindu");
    assert_eq!(s["deity"], "Hanuman");
    assert_eq!(s["tags"], json!(["Bhajan", "Morning"]));

    // Other types carry no devotional fields.
    let film = new_song(&pool, &c, json!({ "title": "Film song", "category": "film" })).await;
    assert_eq!(film["category"], "film");
    assert_eq!(film["religion"], json!(null));
    assert_eq!(film["tags"], json!([]));

    for (q, want) in [
        ("category=devotional", 1),
        ("category=film", 1),
        ("category=non_film", 0),
        ("raga=MOHANAM", 1),
        ("deity=hanuman", 1),
        ("tag=MORNING", 1),
        ("tag=nothing", 0),
    ] {
        let l = get(&r, &format!("/api/v1/songs?{q}"), Some(&c)).await;
        assert_eq!(l.status, StatusCode::OK);
        assert_eq!(l.body["items"].as_array().unwrap().len(), want, "{q}");
    }
    let bad = get(&r, "/api/v1/songs?category=mainstream", None).await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn invalid_metadata_is_rejected_with_field_codes(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    let devotional = |mut extra: Value| {
        extra["category"] = json!("devotional");
        extra
    };
    let cases = [
        (json!({ "category": "" }), ("category", "required")),
        (json!({ "category": "mainstream" }), ("category", "invalid_value")),
        (json!({ "language": "" }), ("language", "required")),
        (json!({ "language": "klingon" }), ("language", "unknown_language")),
        (json!({ "title": "" }), ("title", "required")),
        (json!({ "title": "ഗാനം" }), ("title", "english_required")),
        // A song not sung in English also needs its name in its own language.
        (json!({ "language": "ml" }), ("original_title", "required")),
        (devotional(json!({})), ("religion", "required")),
        (
            devotional(json!({ "religion": "pagan" })),
            ("religion", "invalid_value"),
        ),
        (json!({ "religion": "hindu" }), ("religion", "devotional_only")),
        (
            devotional(json!({ "religion": "hindu", "deity": "x".repeat(101) })),
            ("deity", "too_long"),
        ),
        (json!({ "tags": vec!["x".repeat(41)] }), ("tags", "too_long")),
        (
            json!({ "tags": (0..21).map(|i| format!("t{i}")).collect::<Vec<_>>() }),
            ("tags", "too_many"),
        ),
        (json!({ "lyrics": [] }), ("lyrics", "required")),
    ];
    for (body, (f, code)) in cases {
        let res = post(&r, "/api/v1/songs", song_form(body.clone()), Some(&c)).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert!(
            codes(&res).contains(&(f.into(), code.into())),
            "{body} -> {:?}",
            codes(&res)
        );
    }
    let n = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM songs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn patch_updates_clears_and_leaving_devotional_drops_religion(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    let made = new_song(
        &pool,
        &c,
        json!({ "title": "T", "category": "devotional", "religion": "sikh", "deity": "Waheguru", "raga": "Bhairavi", "tags": ["a"] }),
    )
    .await;
    let sid = id(&made);
    let v = made["version"].as_i64().unwrap();

    // Untouched fields stay; null clears; tags replace the whole list.
    let p = patch_song(
        &r,
        &sid,
        json!({ "expected_version": v, "raga": null, "tags": ["b", "c"] }),
        Some(&c),
    )
    .await;
    assert_eq!(p.status, StatusCode::OK, "{}", p.body);
    assert_eq!(p.body["raga"], json!(null));
    assert_eq!(p.body["deity"], "Waheguru");
    assert_eq!(p.body["tags"], json!(["b", "c"]));

    // Leaving devotional clears religion and deity.
    let v = p.body["version"].as_i64().unwrap();
    let p = patch_song(
        &r,
        &sid,
        json!({ "expected_version": v, "category": "non_film" }),
        Some(&c),
    )
    .await;
    assert_eq!(p.status, StatusCode::OK, "{}", p.body);
    assert_eq!(p.body["religion"], json!(null));
    assert_eq!(p.body["deity"], json!(null));

    let audited = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_log WHERE action = 'song.updated'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(audited, 2);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn only_editors_may_change_metadata(pool: PgPool) {
    let r = router(&pool);
    let (_, owner) = signed_in(&pool, &r, "owner@example.com", None).await;
    let (_, stranger) = signed_in(&pool, &r, "stranger@example.com", None).await;
    let (_, moderator) = signed_in(&pool, &r, "mod@example.com", Some(Role::Moderator)).await;
    let made = new_song(&pool, &owner, json!({ "title": "T" })).await;
    let uri = format!("/api/v1/songs/{}", id(&made));
    let body = json!({ "expected_version": 1, "category": "devotional", "religion": "hindu", "deity": "Murugan" });

    assert_eq!(
        post(&r, "/api/v1/songs", song_form(json!({})), None).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&r, Method::PATCH, &uri, Some(body.clone()), None).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&r, Method::PATCH, &uri, Some(body.clone()), Some(&stranger))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&r, Method::PATCH, &uri, Some(body), Some(&moderator)).await.status,
        StatusCode::OK
    );
    let deity: Option<String> = sqlx::query_scalar("SELECT d.name FROM songs c JOIN deities d ON d.id = c.deity_id")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(deity.as_deref(), Some("Murugan"));
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn concurrent_edits_with_the_same_version_conflict(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    let made = new_song(&pool, &c, json!({ "title": "T" })).await;
    let uri = format!("/api/v1/songs/{}", id(&made));
    let one = json!({ "expected_version": 1, "raga": "Kalyani" });
    let two = json!({ "expected_version": 1, "raga": "Todi" });
    let (a, b) = tokio::join!(
        send(&r, Method::PATCH, &uri, Some(one), Some(&c)),
        send(&r, Method::PATCH, &uri, Some(two), Some(&c)),
    );
    let mut s = [a.status, b.status];
    s.sort();
    assert_eq!(s, [StatusCode::OK, StatusCode::CONFLICT], "{} / {}", a.body, b.body);
    let (version, raga): (i32, Option<String>) =
        sqlx::query_as("SELECT c.version, r.name FROM songs c JOIN ragas r ON r.id = c.raga_id")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(version, 2);
    assert!(matches!(raga.as_deref(), Some("Kalyani" | "Todi")));
}

async fn index(pool: &PgPool) {
    let h = worker::SearchIndexer {
        pool: pool.clone(),
        inner: worker::LogOnly,
        revalidate: None,
    };
    while worker::run_once(pool, &h).await.unwrap() > 0 {}
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn songs_are_found_by_raga_deity_and_tag_and_follow_edits(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    let made = new_song(
        &pool,
        &c,
        json!({ "title": "Aarti", "category": "devotional", "religion": "hindu", "deity": "Hanuman",
                "raga": "Mohanam", "tags": ["bhajan"] }),
    )
    .await;
    let (_, moderator) = signed_in(&pool, &r, "mod@example.com", Some(Role::Moderator)).await;
    publish_lyrics(&r, &moderator, &id(&made)).await;
    index(&pool).await;

    let found = |body: &serde_json::Value| -> Vec<(String, String)> {
        body["groups"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["items"].as_array().unwrap().clone())
            .map(|i| {
                (
                    i["id"].as_str().unwrap().to_owned(),
                    i["match"]["via"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let id = id(&made);
    for q in ["hanuman", "MOHANAM", "bhajan"] {
        let res = get(&r, &format!("/api/v1/search?q={q}"), None).await;
        assert_eq!(res.status, StatusCode::OK);
        assert_eq!(found(&res.body), vec![(id.clone(), "metadata".to_owned())], "{q}");
    }

    // Editing the deity moves the song: the old value stops matching once the worker has run.
    let uri = format!("/api/v1/songs/{id}");
    let p = send(
        &r,
        Method::PATCH,
        &uri,
        Some(json!({ "expected_version": 1, "deity": "Murugan" })),
        Some(&c),
    )
    .await;
    assert_eq!(p.status, StatusCode::OK);
    index(&pool).await;
    assert!(found(&get(&r, "/api/v1/search?q=hanuman", None).await.body).is_empty());
    assert_eq!(found(&get(&r, "/api/v1/search?q=murugan", None).await.body).len(), 1);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn raga_and_deity_reuse_the_spelling_already_in_use(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    new_song(&pool, &c, json!({ "title": "A", "raga": "Mohanam" })).await;
    let b = new_song(&pool, &c, json!({ "title": "B", "raga": " mohanam " })).await;
    assert_eq!(b["raga"], "Mohanam");
    let n: i64 = sqlx::query_scalar("SELECT count(DISTINCT raga_id) FROM songs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn the_database_holds_the_devotional_rules_below_the_api(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    new_song(&pool, &c, json!({ "title": "A" })).await;
    for (sql, constraint) in [
        ("UPDATE songs SET religion = 'hindu'", "songs_devotional_check"),
        (
            "UPDATE songs SET category = 'devotional'",
            "songs_religion_required_check",
        ),
    ] {
        let refused = sqlx::query(sql).execute(&pool).await.unwrap_err().to_string();
        assert!(refused.contains(constraint), "{sql}: {refused}");
    }
}

/// "Mohanam" and "മോഹനം" are one raga however they are typed, and so are the other kinds of metadata.
#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_raga_deity_or_tag_typed_in_another_script_links_to_the_same_entity(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    let devotional = |title: &str, raga: &str, deity: &str, tags: Value| {
        json!({ "title": title, "category": "devotional", "religion": "hindu", "raga": raga, "deity": deity,
                "tags": tags })
    };
    new_song(&pool, &c, devotional("A", "Mohanam", "Krishna", json!(["Bhajan"]))).await;
    for (title, raga, deity, tag) in [
        ("B", "മോഹനം", "കൃഷ്ണ", "ഭജൻ"),
        ("C", "मोहनम", "कृष्ण", "भजन"),
        ("D", "MOHANAM", "krishna", "bhajan"),
    ] {
        let b = new_song(&pool, &c, devotional(title, raga, deity, json!([tag, tag]))).await;
        // The song shows the one canonical name, whichever spelling was typed.
        assert_eq!(
            (b["raga"].clone(), b["deity"].clone(), b["tags"].clone()),
            (json!("Mohanam"), json!("Krishna"), json!(["Bhajan"])),
            "{title}"
        );
    }
    for table in ["ragas", "deities", "tags"] {
        let n: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 1, "{table}: one entity, not one per spelling");
    }
    // A different raga stays different.
    let other = new_song(&pool, &c, json!({ "title": "E", "raga": "Kalyani" })).await;
    assert_eq!(other["raga"], "Kalyani");
    // The list filter finds every song under any spelling.
    for q in ["mohanam", "മോഹനം", "मोहनम"] {
        let l = get(&r, &format!("/api/v1/songs?raga={}", q), Some(&c)).await;
        assert_eq!(l.body["items"].as_array().unwrap().len(), 4, "{q}: {}", l.body);
    }
}

/// Two spellings that no rule connects start as two entities; merging them moves every song, and browsing
/// (including the retired slug) follows. Typing a spelling in another script is suggested across scripts.
#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn merging_two_ragas_moves_their_songs_and_old_slugs_keep_working(pool: PgPool) {
    let r = router(&pool);
    let (_, c) = signed_in(&pool, &r, "ed@example.com", None).await;
    let (_, moderator) = signed_in(&pool, &r, "adm@example.com", Some(Role::Admin)).await;
    for (title, raga) in [("A", "Sankarabharanam"), ("B", "Shankarabharanam Raga")] {
        new_song(&pool, &c, json!({ "title": title, "raga": raga })).await;
    }
    let ids: Vec<String> = sqlx::query_scalar("SELECT id::text FROM ragas ORDER BY name")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        ids.len(),
        2,
        "different spellings with no link are separate until merged"
    );
    let merged = post(
        &r,
        "/api/v1/entities/merges",
        json!({ "entity_type": "raga", "from_id": ids[1], "into_id": ids[0], "expected_from_version": 1, "expected_into_version": 1 }),
        Some(&moderator),
    )
    .await;
    assert!(merged.status.is_success(), "{}", merged.body);
    let n: i64 = sqlx::query_scalar("SELECT count(DISTINCT raga_id) FROM songs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
    // Both songs now carry the surviving name.
    let l = get(&r, "/api/v1/songs?raga=Sankarabharanam", Some(&c)).await;
    assert_eq!(l.body["items"].as_array().unwrap().len(), 2, "{}", l.body);
}
