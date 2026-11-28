//! One person, album or raga under names in several languages: typing any of them finds it, and each reader
//! sees the name in their own language, else the English name, else the name on the record.

mod common;

use axum::http::StatusCode;
use axum::Router;
use common::*;
use domain::Role;
use serde_json::{json, Value};
use sqlx::PgPool;
use worker::{run_once, LogOnly, SearchIndexer};

const MALAYALAM: &str = "യേശുദാസ്";

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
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
    r: Router,
    member: String,
    moderator: String,
}

async fn world(pool: &PgPool) -> World {
    let r = router(pool);
    let (_, member) = signed_in(pool, &r, "m@example.com", None).await;
    let (_, moderator) = signed_in(pool, &r, "mod@example.com", Some(Role::Moderator)).await;
    World { r, member, moderator }
}

/// A published song sung by a new artist of this name; returns the artist's id.
async fn sung_by(pool: &PgPool, w: &World, singer: &str, title: &str) -> String {
    let a = post(
        &w.r,
        "/api/v1/artists",
        json!({ "name": singer, "kind": "person" }),
        Some(&w.member),
    )
    .await;
    assert_eq!(a.status, StatusCode::CREATED, "{}", a.body);
    let artist = a.body["id"].as_str().unwrap().to_owned();
    let s = new_song(
        pool,
        &w.member,
        json!({ "title": title, "singers": [{ "id": artist }] }),
    )
    .await;
    publish_lyrics(&w.r, &w.moderator, s["id"].as_str().unwrap()).await;
    artist
}

async fn ok(w: &World, uri: &str) -> Value {
    let res = get(&w.r, uri, None).await;
    assert_eq!(res.status, StatusCode::OK, "{uri}: {}", res.body);
    res.body
}

/// What each way of searching finds for `q`: the singer suggested, songs matching the words, singers listed,
/// and artists in the full search.
async fn found(w: &World, q: &str) -> (Vec<String>, i64, i64, usize) {
    let q = enc(q);
    let suggest = ok(w, &format!("/api/v1/browse/suggest?q={q}")).await;
    let singers = suggest["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["kind"] == "singer")
        .map(|x| x["slug"].as_str().unwrap().to_owned())
        .collect();
    let songs = ok(w, &format!("/api/v1/browse/songs?text={q}")).await["total"]
        .as_i64()
        .unwrap();
    let listed = ok(w, &format!("/api/v1/browse/facets/singer?q={q}")).await["total"]
        .as_i64()
        .unwrap();
    let full = ok(w, &format!("/api/v1/search?q={q}")).await;
    let artists = full["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["type"] == "artists")
        .map_or(0, |g| g["items"].as_array().unwrap().len());
    (singers, songs, listed, artists)
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn typing_one_script_finds_a_name_recorded_in_another_before_they_are_linked(pool: PgPool) {
    let w = world(&pool).await;
    sung_by(&pool, &w, "Yesudas", "First Song").await;
    sung_by(&pool, &w, "ചിത്ര", "Second Song").await;
    index(&pool).await;
    let one = |slug: &str| (vec![slug.to_owned()], 1, 1, 1);
    // Whole names and the start of one, from Malayalam to Latin…
    assert_eq!(found(&w, MALAYALAM).await, one("yesudas"));
    assert_eq!(found(&w, "യേശു").await, one("yesudas"));
    // …and from Latin to Malayalam.
    let (singers, songs, listed, artists) = found(&w, "Chithra").await;
    assert_eq!((singers.len(), songs, listed, artists), (1, 1, 1, 1));
    // Between two Latin spellings, sounding alike is not enough to filter by.
    assert_eq!(found(&w, "Yeshudhaas").await.1, 0);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_linked_name_finds_the_same_person_and_each_reader_sees_their_language(pool: PgPool) {
    let w = world(&pool).await;
    let artist = sung_by(&pool, &w, "Yesudas", "First Song").await;
    // A name that sounds nothing like the record's, so only the link can connect them.
    let epithet = "ഗാനഗന്ധർവൻ";
    index(&pool).await;
    assert_eq!(found(&w, epithet).await, (vec![], 0, 0, 0));

    let link = |name: &str| json!({ "language": "ml", "script": "Mlym", "name": name, "provenance": "community", "source": "test" });
    let uri = format!("/api/v1/entities/artist/{artist}/localizations");
    // A member's link waits for review and changes nothing until then.
    let pending = post(&w.r, &uri, link(epithet), Some(&w.member)).await;
    assert_eq!(pending.status, StatusCode::CREATED, "{}", pending.body);
    index(&pool).await;
    assert_eq!(found(&w, epithet).await.1, 0);
    let verified = post(
        &w.r,
        &format!("/api/v1/localizations/{}/verify", pending.body["id"].as_str().unwrap()),
        json!({ "expected_parent_revision_id": pending.body["current_revision_id"] }),
        Some(&w.moderator),
    )
    .await;
    assert_eq!(verified.status, StatusCode::OK, "{}", verified.body);
    index(&pool).await;

    for q in [epithet, "Yesudas"] {
        assert_eq!(found(&w, q).await, (vec!["yesudas".to_owned()], 1, 1, 1), "{q}");
    }
    for (lang, shown) in [("ml", epithet), ("en", "Yesudas"), ("hi", "Yesudas")] {
        let b = ok(&w, &format!("/api/v1/browse/songs?singer=yesudas&lang={lang}")).await;
        assert_eq!(b["total"], 1);
        assert_eq!(b["filters"][0]["label"]["text"], shown, "chip for {lang}");
        assert_eq!(b["items"][0]["singers"][0]["name"]["text"], shown, "card for {lang}");
        // Typing the Malayalam name, the suggestion is labelled in the reader's language.
        let s = ok(&w, &format!("/api/v1/browse/suggest?q={}&lang={lang}", enc(epithet))).await;
        assert_eq!(s["items"][0]["label"]["text"], shown, "suggestion for {lang}");
    }
}
