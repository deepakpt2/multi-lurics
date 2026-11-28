//! The song as one record: the form saves details, people, album and lyrics together or not at all, asks
//! when a typed name is ambiguous, and the edit page changes the same fields.

mod common;

use axum::http::{Method, StatusCode};
use axum::Router;
use common::*;
use domain::Role;
use serde_json::{json, Value};
use sqlx::PgPool;

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

fn problems(res: &Res) -> Vec<(String, String)> {
    res.body["errors"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| (e["field"].as_str().unwrap().into(), e["code"].as_str().unwrap().into()))
                .collect()
        })
        .unwrap_or_default()
}

struct World {
    r: Router,
    member: String,
    other: String,
    moderator: String,
}

async fn world(pool: &PgPool) -> World {
    let r = router(pool);
    let (_, member) = signed_in(pool, &r, "m1@example.com", None).await;
    let (_, other) = signed_in(pool, &r, "m2@example.com", None).await;
    let (_, moderator) = signed_in(pool, &r, "mod@example.com", Some(Role::Moderator)).await;
    World {
        r,
        member,
        other,
        moderator,
    }
}

async fn create(w: &World, who: &str, body: Value) -> Res {
    post(&w.r, "/api/v1/songs", body, Some(who)).await
}

async fn read(w: &World, song: &str, who: Option<&str>) -> Value {
    let res = get(&w.r, &format!("/api/v1/songs/{song}"), who).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn artist(w: &World, name: &str) -> String {
    let res = post(
        &w.r,
        "/api/v1/artists",
        json!({ "name": name, "kind": "person" }),
        Some(&w.member),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    id(&res.body)
}

fn names<'a>(song: &'a Value, role: &str) -> Vec<&'a str> {
    song["credits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["role"] == role)
        .map(|c| c["artist_name"].as_str().unwrap())
        .collect()
}

fn film_song() -> Value {
    json!({
        "category": "film", "language": "ml", "title": "Kannum Kannum", "original_title": "കണ്ണും കണ്ണും",
        "singers": [{ "name": "K. S. Chithra" }, { "name": "M. G. Sreekumar" }],
        "composers": [{ "name": "Johnson" }], "lyricists": [{ "name": "Kaithapram" }],
        "album": { "name": "Kireedam" }, "year": 1989, "tags": ["melody"],
        "lyrics": [
            { "type": "original", "body": "വരികൾ" },
            { "type": "transliteration", "language": "ml", "script": "Latn", "body": "varikal" },
            { "type": "translation", "language": "hi", "body": "पंक्तियाँ", "title": "आँखें" },
            { "type": "translation", "language": "en", "body": "   " }
        ]
    })
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_verified_native_name_never_replaces_the_english_name_for_english_readers(pool: PgPool) {
    let w = world(&pool).await;
    let made = create(&w, &w.moderator, film_song()).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let shown = |lang: &'static str| {
        let uri = format!("/api/v1/songs/{}{lang}", id(&made.body));
        let r = w.r.clone();
        async move { get(&r, &uri, None).await.body["display"].clone() }
    };
    for lang in ["", "?lang=en"] {
        let d = shown(lang).await;
        assert_eq!(
            (&d["text"], &d["language"]),
            (&json!("Kannum Kannum"), &json!("en")),
            "{lang}"
        );
    }
    assert_eq!(shown("?lang=en").await["fallback"], false);
    assert_eq!(shown("?lang=ml").await["text"], "കണ്ണും കണ്ണും");
    // A reader of a third language gets the English name, labelled, not whichever other one is first.
    let d = shown("?lang=ar").await;
    assert_eq!(
        (&d["text"], &d["language"], &d["fallback"]),
        (&json!("Kannum Kannum"), &json!("en"), &json!(true))
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_member_adds_a_whole_song_in_one_form_and_reads_it_back(pool: PgPool) {
    let w = world(&pool).await;
    post(&w.r, "/api/v1/songs", film_song(), None)
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "unauthenticated");
    let made = create(&w, &w.member, film_song()).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    assert_eq!(
        made.body["statuses"],
        json!(["pending", "pending", "pending"]),
        "blank blocks are ignored; members wait for review"
    );
    assert_eq!(made.headers["location"], format!("/api/v1/songs/{}", id(&made.body)));

    let song = read(&w, &id(&made.body), Some(&w.member)).await;
    assert_eq!(song["category"], "film");
    assert_eq!(song["language"], "ml");
    assert_eq!(song["title"], "Kannum Kannum");
    assert_eq!(song["original_title"], "കണ്ണും കണ്ണും");
    assert_eq!(names(&song, "singer"), ["K. S. Chithra", "M. G. Sreekumar"]);
    assert_eq!(names(&song, "composer"), ["Johnson"]);
    assert_eq!(names(&song, "lyricist"), ["Kaithapram"]);
    assert_eq!(song["album"]["title"], "Kireedam");
    assert_eq!(song["year"], 1989);
    assert_eq!(song["can_edit"], true);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM albums WHERE kind = 'soundtrack' AND release_year = 1989"
        )
        .await,
        1,
        "a film song's new album is its soundtrack"
    );
    // The name typed with the Hindi lyric is a name of the song in Hindi; the song's own and English
    // names are on the song itself.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM entity_localizations WHERE entity_type = 'song' AND name = 'आँखें'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM entity_localizations WHERE entity_type = 'song'"
        )
        .await,
        1
    );

    // A moderator's lyrics publish at once.
    let mut second = film_song();
    second["title"] = json!("Another");
    let made = create(&w, &w.moderator, second).await;
    assert_eq!(
        made.body["statuses"],
        json!(["published", "published", "published"]),
        "{}",
        made.body
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM artists").await,
        4,
        "people are reused by name"
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM albums").await,
        1,
        "and so is the album"
    );
    get(&w.r, &format!("/api/v1/songs/{}", uuid::Uuid::nil()), None)
        .await
        .assert_problem(StatusCode::NOT_FOUND, "not_found");
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn bad_lyrics_are_refused_with_field_codes(pool: PgPool) {
    let w = world(&pool).await;
    for (lyrics, code) in [
        (json!([]), "required"),
        (
            json!([{ "type": "original", "language": "klingon", "body": "x" }]),
            "unknown_language",
        ),
        (json!([{ "type": "poem", "body": "x" }]), "invalid_choice"),
    ] {
        let res = create(&w, &w.member, song_form(json!({ "lyrics": lyrics }))).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{code}: {}", res.body);
        assert!(problems(&res).contains(&("lyrics".into(), code.into())), "{}", res.body);
    }
    assert_eq!(count(&pool, "SELECT count(*) FROM songs").await, 0);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn an_ambiguous_name_is_asked_about_and_nothing_is_saved_meanwhile(pool: PgPool) {
    let w = world(&pool).await;
    let first = artist(&w, "Ravi").await;
    let second = artist(&w, "Ravi").await;
    let form = |lyricist: Value| {
        song_form(
            json!({ "singers": [{ "name": "New Singer" }], "album": { "name": "New Album" },
                          "lyricists": [lyricist] }),
        )
    };
    // The singer and album come first, so they would be left behind if the save were not one transaction.
    let asked = create(&w, &w.member, form(json!({ "name": "Ravi" }))).await;
    asked.assert_problem(StatusCode::CONFLICT, "ambiguous_name");
    assert_eq!(problems(&asked), [("lyricists".to_owned(), "ambiguous".to_owned())]);
    assert_eq!(asked.body["detail"], "Ravi");
    assert_eq!(asked.body["candidate_ids"], json!([first, second]));
    for (table, n) in [("songs", 0), ("albums", 0), ("artists", 2), ("contributions", 0)] {
        assert_eq!(
            count(&pool, &format!("SELECT count(*) FROM {table}")).await,
            n,
            "{table}"
        );
    }

    // Answered with the chosen record…
    let chosen = create(&w, &w.member, form(json!({ "id": second }))).await;
    assert_eq!(chosen.status, StatusCode::CREATED, "{}", chosen.body);
    let song = read(&w, &id(&chosen.body), Some(&w.member)).await;
    assert_eq!(song["credits"][1]["artist_id"], second.as_str(), "{song}");
    // …or with "this is someone else".
    let mut other = form(json!({ "name": "Ravi", "create_new": true }));
    other["title"] = json!("Another");
    assert_eq!(create(&w, &w.member, other).await.status, StatusCode::CREATED);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM artists WHERE name = 'Ravi'").await,
        3
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn albums_are_told_apart_by_year_and_a_repeated_song_is_asked_about(pool: PgPool) {
    let w = world(&pool).await;
    let on = |title: &str, year: i32| {
        song_form(json!({ "title": title, "category": "film", "year": year, "album": { "name": "Devadas" } }))
    };
    for (title, year) in [("One", 1989), ("Two", 1989), ("Three", 2002)] {
        let res = create(&w, &w.member, on(title, year)).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM albums").await,
        2,
        "two films, one name"
    );

    let dup = create(&w, &w.member, on("one", 1989)).await;
    dup.assert_problem(StatusCode::CONFLICT, "possible_duplicate");
    assert_eq!(dup.body["candidate_ids"].as_array().unwrap().len(), 1);
    let mut meant = on("one", 1989);
    meant["allow_duplicate"] = json!(true);
    assert_eq!(create(&w, &w.member, meant).await.status, StatusCode::CREATED);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn the_edit_page_changes_details_and_lyrics_together(pool: PgPool) {
    let w = world(&pool).await;
    let made = create(&w, &w.member, film_song()).await;
    let song = id(&made.body);
    let lyrics_uri = format!("/api/v1/songs/{song}/lyrics");
    get(&w.r, &lyrics_uri, None)
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "unauthenticated");

    // The author sees their pending lyrics and may revise them; another member sees none yet.
    let mine = get(&w.r, &lyrics_uri, Some(&w.member)).await;
    let items = mine.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{}", mine.body);
    let original = items.iter().find(|i| i["contribution"]["type"] == "original").unwrap();
    assert_eq!(original["body"], "വരികൾ");
    assert_eq!(original["contribution"]["status"], "pending");
    let theirs = get(&w.r, &lyrics_uri, Some(&w.other)).await;
    assert_eq!(theirs.body["items"], json!([]), "pending lyrics are private");

    let edit = |version: i64, title: &str, parent: Value| {
        json!({
            "expected_version": version, "title": title, "original_title": "കണ്ണുകൾ",
            "singers": [{ "name": "Sujatha" }], "composers": [], "album": null,
            "lyrics": [
                { "contribution_id": original["contribution"]["id"], "expected_parent_revision_id": parent,
                  "body": "പുതിയ വരികൾ" },
                { "type": "translation", "language": "en", "body": "new words" }
            ]
        })
    };
    // A stale lyric revision refuses the whole save, details included.
    let stale = patch_song(
        &w.r,
        &song,
        edit(1, "Changed", json!(uuid::Uuid::nil())),
        Some(&w.member),
    )
    .await;
    stale.assert_problem(StatusCode::CONFLICT, "stale_revision");
    let unchanged = read(&w, &song, Some(&w.member)).await;
    assert_eq!(
        (unchanged["title"].clone(), unchanged["version"].clone()),
        (json!("Kannum Kannum"), json!(1))
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM artists WHERE name = 'Sujatha'").await,
        0
    );

    let saved = send(
        &w.r,
        Method::PATCH,
        &format!("/api/v1/songs/{song}"),
        Some(edit(1, "Changed", original["revision_id"].clone())),
        Some(&w.member),
    )
    .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
    assert_eq!(saved.body["statuses"], json!(["pending", "pending"]));
    let now = read(&w, &song, Some(&w.member)).await;
    assert_eq!(now["title"], "Changed");
    assert_eq!(now["original_title"], "കണ്ണുകൾ");
    assert_eq!(names(&now, "singer"), ["Sujatha"]);
    assert_eq!(
        names(&now, "composer"),
        Vec::<&str>::new(),
        "an empty list clears the role"
    );
    assert_eq!(
        names(&now, "lyricist"),
        ["Kaithapram"],
        "a role that was not sent is kept"
    );
    assert_eq!(now["album"], json!(null));
    assert_eq!(now["year"], 1989);
    assert_eq!(now["version"], 2);
    let mine = get(&w.r, &lyrics_uri, Some(&w.member)).await;
    assert!(mine.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["body"] == "പുതിയ വരികൾ"));

    // The version guards the details; a required field cannot be cleared.
    patch_song(
        &w.r,
        &song,
        json!({ "expected_version": 1, "year": 1990 }),
        Some(&w.member),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "version_conflict");
    let cleared = patch_song(
        &w.r,
        &song,
        json!({ "expected_version": 2, "original_title": null }),
        Some(&w.member),
    )
    .await;
    assert_eq!(
        problems(&cleared),
        [("original_title".to_owned(), "required".to_owned())],
        "{}",
        cleared.body
    );

    // Sending the same lyric text again is not a new revision.
    let head = get(&w.r, &lyrics_uri, Some(&w.member)).await;
    let head = head.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["contribution"]["type"] == "original")
        .unwrap()
        .clone();
    let before = count(&pool, "SELECT count(*) FROM lyric_revisions").await;
    let same = send(
        &w.r,
        Method::PATCH,
        &format!("/api/v1/songs/{song}"),
        Some(
            json!({ "expected_version": 2, "lyrics": [{ "contribution_id": head["contribution"]["id"],
                     "expected_parent_revision_id": head["revision_id"], "body": head["body"] }] }),
        ),
        Some(&w.member),
    )
    .await;
    assert_eq!(same.status, StatusCode::OK, "{}", same.body);
    assert_eq!(same.body["statuses"], json!([]));
    assert_eq!(count(&pool, "SELECT count(*) FROM lyric_revisions").await, before);

    // Another member may add lyrics from the edit page, but not rewrite someone else's.
    let added = patch_song(
        &w.r,
        &song,
        json!({ "expected_version": 2, "lyrics": [{ "type": "translation", "language": "ta", "body": "வரிகள்" }] }),
        Some(&w.other),
    )
    .await;
    assert_eq!(added.status, StatusCode::OK, "{}", added.body);
    let rewrite = patch_song(
        &w.r,
        &song,
        json!({ "expected_version": 2, "lyrics": [{ "contribution_id": head["contribution"]["id"],
                "expected_parent_revision_id": head["revision_id"], "body": "mine now" }] }),
        Some(&w.other),
    )
    .await;
    rewrite.assert_problem(StatusCode::NOT_FOUND, "not_found");
}
