//! The Library: who may build and fill a work, verses and reading order, what the public sees, review of
//! text (also once members may send it), import, and taking things down.

mod common;

use axum::http::Method;
use axum::Router;
use common::*;
use domain::Role;
use serde_json::{json, Value};
use sqlx::PgPool;

struct World {
    pool: PgPool,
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
        pool: pool.clone(),
        r,
        member,
        other,
        moderator,
    }
}

fn s(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

async fn call(w: &World, method: Method, uri: &str, body: Option<Value>, cookie: Option<&str>, want: u16) -> Value {
    let res = send(&w.r, method, uri, body, cookie).await;
    assert_eq!(res.status.as_u16(), want, "{uri}: {}", res.body);
    res.body
}

async fn read(w: &World, uri: &str, cookie: Option<&str>) -> Value {
    call(w, Method::GET, uri, None, cookie, 200).await
}

async fn make_work(w: &World, title: &str, levels: &[&str]) -> String {
    let body =
        json!({ "title": title, "original_title": "ग्रन्थ", "language": "sa", "religion": "hindu", "levels": levels });
    let made = call(
        w,
        Method::POST,
        "/api/v1/library/works",
        Some(body),
        Some(&w.moderator),
        201,
    )
    .await;
    s(&made["id"])
}

async fn make_edition(w: &World, work: &str) {
    let body = json!({ "type": "original", "language": "sa", "name": "Sanskrit text",
                       "source": "A printed edition", "licence": "Public domain" });
    let saved = call(
        w,
        Method::POST,
        &format!("/api/v1/library/works/{work}/editions"),
        Some(body),
        Some(&w.moderator),
        201,
    )
    .await;
    assert_eq!(saved["script"], "Deva", "the language's usual script");
}

async fn make_section(w: &World, work: &str, body: Value) -> String {
    let made = call(
        w,
        Method::POST,
        &format!("/api/v1/library/works/{work}/sections"),
        Some(body),
        Some(&w.moderator),
        201,
    )
    .await;
    s(&made["id"])
}

fn text_uri(section: &str) -> String {
    format!("/api/v1/library/sections/{section}/text")
}

async fn send_text(w: &World, section: &str, body: &str, base: Value, cookie: &str, want: u16) -> Value {
    call(
        w,
        Method::POST,
        &text_uri(section),
        Some(json!({ "body": body, "base_revision_id": base })),
        Some(cookie),
        want,
    )
    .await
}

async fn open_to_members(w: &World) {
    sqlx::query("UPDATE settings SET value = jsonb_set(value, '{submit}', '\"members\"') WHERE key = 'library_policy'")
        .execute(&w.pool)
        .await
        .unwrap();
}

fn paths(sections: &Value) -> Vec<String> {
    sections.as_array().unwrap().iter().map(|x| s(&x["path"])).collect()
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn only_moderators_build_works_and_the_fields_are_checked(pool: PgPool) {
    let w = world(&pool).await;
    let body = json!({ "title": "Bhagavad Gita", "language": "sa", "levels": ["Chapter"] });
    call(&w, Method::POST, "/api/v1/library/works", Some(body.clone()), None, 401).await;
    call(
        &w,
        Method::POST,
        "/api/v1/library/works",
        Some(body.clone()),
        Some(&w.member),
        403,
    )
    .await;
    let bad = call(
        &w,
        Method::POST,
        "/api/v1/library/works",
        Some(json!({ "title": " ", "language": "zz", "levels": [] })),
        Some(&w.moderator),
        422,
    )
    .await;
    let fields: Vec<String> = bad["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| s(&e["field"]))
        .collect();
    assert_eq!(fields, ["title", "language", "levels"]);
    // The address comes from the English name, so it needs Latin letters; a second work of a name gets a number.
    let native = call(
        &w,
        Method::POST,
        "/api/v1/library/works",
        Some(json!({ "title": "गीता", "language": "sa", "levels": ["Chapter"] })),
        Some(&w.moderator),
        422,
    )
    .await;
    assert_eq!(native["errors"][0]["code"], "needs_latin");
    let first = call(
        &w,
        Method::POST,
        "/api/v1/library/works",
        Some(body.clone()),
        Some(&w.moderator),
        201,
    )
    .await;
    assert_eq!(first["slug"], "bhagavad-gita");
    let second = call(
        &w,
        Method::POST,
        "/api/v1/library/works",
        Some(body),
        Some(&w.moderator),
        201,
    )
    .await;
    assert_eq!(second["slug"], "bhagavad-gita-2");

    // An empty work is nobody's reading: only those who may add to it see it.
    assert_eq!(read(&w, "/api/v1/library", None).await["items"], json!([]));
    assert_eq!(read(&w, "/api/v1/library", Some(&w.member)).await["items"], json!([]));
    let staff = read(&w, "/api/v1/library", Some(&w.moderator)).await;
    assert_eq!(staff["items"].as_array().unwrap().len(), 2);
    assert_eq!(staff["access"], json!({ "can_manage": true, "can_submit": true }));
    call(&w, Method::GET, "/api/v1/library/works/bhagavad-gita", None, None, 404).await;

    // Renaming keeps the address; a stale form is refused.
    let uri = format!("/api/v1/library/works/{}", s(&first["id"]));
    let renamed = call(
        &w,
        Method::PATCH,
        &uri,
        Some(json!({ "expected_version": 1, "title": "Srimad Bhagavad Gita", "description": "Two lines\nof text" })),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(
        (s(&renamed["slug"]), renamed["version"].as_i64()),
        ("bhagavad-gita".into(), Some(2))
    );
    call(
        &w,
        Method::PATCH,
        &uri,
        Some(json!({ "expected_version": 1, "title": "x" })),
        Some(&w.moderator),
        409,
    )
    .await;
    // A work without any text can be removed.
    let gone = format!("/api/v1/library/works/{}", s(&second["id"]));
    call(&w, Method::DELETE, &gone, None, Some(&w.member), 403).await;
    call(&w, Method::DELETE, &gone, None, Some(&w.moderator), 204).await;
    call(
        &w,
        Method::GET,
        "/api/v1/library/works/bhagavad-gita-2",
        None,
        Some(&w.moderator),
        404,
    )
    .await;
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn chapters_are_read_verse_by_verse_in_order_across_sections(pool: PgPool) {
    let w = world(&pool).await;
    let work = make_work(&w, "Ramayana", &["Kanda", "Sarga"]).await;
    // Made out of order: reading order is by number.
    let ayodhya = make_section(&w, &work, json!({ "number": 2, "title": "Ayodhya Kanda" })).await;
    let bala = make_section(&w, &work, json!({ "number": 1, "title": "Bāla Kanda" })).await;
    let b2 = make_section(&w, &work, json!({ "parent_id": bala, "number": 2 })).await;
    let b1 = make_section(&w, &work, json!({ "parent_id": bala, "number": 1, "title": "Narada" })).await;
    let a1 = make_section(&w, &work, json!({ "parent_id": ayodhya })).await;

    // A chapter is the deepest level; nothing goes under it, and numbers are not shared.
    let uri = format!("/api/v1/library/works/{work}/sections");
    let under = call(
        &w,
        Method::POST,
        &uri,
        Some(json!({ "parent_id": b1 })),
        Some(&w.moderator),
        422,
    )
    .await;
    assert_eq!(under["errors"][0]["code"], "is_chapter");
    let taken = call(
        &w,
        Method::POST,
        &uri,
        Some(json!({ "number": 1 })),
        Some(&w.moderator),
        422,
    )
    .await;
    assert_eq!(taken["errors"][0]["code"], "taken");

    // Text needs an edition that says where it came from.
    let none = send_text(&w, &b1, "[1]\na", Value::Null, &w.moderator, 422).await;
    assert_eq!(none["errors"][0]["field"], "edition");
    let unsourced = call(
        &w,
        Method::POST,
        &format!("/api/v1/library/works/{work}/editions"),
        Some(json!({ "type": "original", "language": "sa", "name": "Text" })),
        Some(&w.moderator),
        422,
    )
    .await;
    let fields: Vec<String> = unsourced["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| s(&e["field"]))
        .collect();
    assert_eq!(fields, ["source", "licence"]);
    make_edition(&w, &work).await;

    // Text goes to chapters only, and its verses must make sense.
    let kanda = send_text(&w, &bala, "[1]\na", Value::Null, &w.moderator, 422).await;
    assert_eq!(kanda["errors"][0]["code"], "not_a_chapter");
    for (body, code) in [
        ("plain words", "no_verses"),
        ("[2]\nb\n[1]\na", "verse_order"),
        ("[1]\n", "empty_verse"),
    ] {
        let bad = send_text(&w, &b1, body, Value::Null, &w.moderator, 422).await;
        assert_eq!(bad["errors"][0], json!({ "field": "body", "code": code }), "{body}");
    }
    let first = send_text(
        &w,
        &b1,
        "अथ\r\n\r\n[1]\r\nतपः\r\n[2-3]\r\nनारदं",
        Value::Null,
        &w.moderator,
        201,
    )
    .await;
    assert_eq!(first["published"], true);
    send_text(&w, &a1, "[1]\nक", Value::Null, &w.moderator, 201).await;

    // The public sees only what can be read: the empty sarga is not there.
    let contents = read(&w, "/api/v1/library/works/ramayana", None).await;
    assert_eq!(
        paths(&contents["sections"]),
        ["bala-kanda", "bala-kanda/1", "ayodhya-kanda", "ayodhya-kanda/1"]
    );
    assert_eq!(contents["work"]["chapters"], 2);
    assert_eq!(contents["editions"][0]["licence"], "Public domain");
    let staff = read(&w, "/api/v1/library/works/ramayana", Some(&w.moderator)).await;
    assert_eq!(
        paths(&staff["sections"]),
        [
            "bala-kanda",
            "bala-kanda/1",
            "bala-kanda/2",
            "ayodhya-kanda",
            "ayodhya-kanda/1"
        ]
    );

    let page = read(&w, "/api/v1/library/works/ramayana/section?path=bala-kanda/1", None).await;
    assert_eq!(page["texts"][0]["preamble"], "अथ");
    assert_eq!(
        page["texts"][0]["verses"],
        json!([{ "from": 1, "to": 1, "text": "तपः" }, { "from": 2, "to": 3, "text": "नारदं" }])
    );
    assert_eq!(paths(&page["trail"]), ["bala-kanda", "bala-kanda/1"]);
    assert_eq!(page["trail"][1]["title"], "Narada");
    assert_eq!(page["previous"], Value::Null);
    // The next chapter with text is in the next section.
    assert_eq!(paths(&page["next"]), ["ayodhya-kanda", "ayodhya-kanda/1"]);
    let last = read(&w, "/api/v1/library/works/ramayana/section?path=ayodhya-kanda/1", None).await;
    assert_eq!(paths(&last["previous"]), ["bala-kanda", "bala-kanda/1"]);
    assert_eq!(last["next"], Value::Null);
    let section = read(&w, "/api/v1/library/works/ramayana/section?path=bala-kanda", None).await;
    assert_eq!(paths(&section["children"]), ["bala-kanda/1"]);
    assert_eq!(section["texts"], json!([]));
    call(
        &w,
        Method::GET,
        "/api/v1/library/works/ramayana/section?path=bala-kanda/2",
        None,
        None,
        404,
    )
    .await;
    call(
        &w,
        Method::GET,
        "/api/v1/library/works/ramayana/section?path=nowhere",
        None,
        None,
        404,
    )
    .await;

    // Renaming and renumbering keep the address.
    let moved = call(
        &w,
        Method::PATCH,
        &format!("/api/v1/library/sections/{b2}"),
        Some(json!({ "number": 5, "title": "Later" })),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!((s(&moved["path"]), moved["number"].as_i64()), ("2".into(), Some(5)));
    // Only an empty section can be removed.
    for (section, want) in [(&bala, 409), (&b1, 409), (&b2, 204)] {
        let uri = format!("/api/v1/library/sections/{section}");
        call(&w, Method::DELETE, &uri, None, Some(&w.moderator), want).await;
    }

    let map = read(&w, "/api/v1/library/sitemap", None).await;
    assert_eq!(
        paths(&map["items"]),
        [
            "ramayana",
            "ramayana/bala-kanda",
            "ramayana/bala-kanda/1",
            "ramayana/ayodhya-kanda",
            "ramayana/ayodhya-kanda/1"
        ]
    );

    // Taking a chapter down removes its page; hiding the work removes everything.
    let down = format!("/api/v1/library/sections/{a1}/unpublish");
    call(&w, Method::POST, &down, None, Some(&w.member), 403).await;
    call(&w, Method::POST, &down, None, Some(&w.moderator), 204).await;
    call(&w, Method::POST, &down, None, Some(&w.moderator), 409).await;
    call(
        &w,
        Method::GET,
        "/api/v1/library/works/ramayana/section?path=ayodhya-kanda/1",
        None,
        None,
        404,
    )
    .await;
    call(
        &w,
        Method::DELETE,
        &format!("/api/v1/library/works/{work}"),
        None,
        Some(&w.moderator),
        409,
    )
    .await;
    call(
        &w,
        Method::PATCH,
        &format!("/api/v1/library/works/{work}"),
        Some(json!({ "expected_version": 1, "hidden": true })),
        Some(&w.moderator),
        200,
    )
    .await;
    call(&w, Method::GET, "/api/v1/library/works/ramayana", None, None, 404).await;
    assert_eq!(read(&w, "/api/v1/library", None).await["items"], json!([]));
    assert_eq!(read(&w, "/api/v1/library/sitemap", None).await["items"], json!([]));
    read(&w, "/api/v1/library/works/ramayana", Some(&w.moderator)).await;
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn once_members_may_send_text_it_waits_for_a_moderator(pool: PgPool) {
    let w = world(&pool).await;
    let work = make_work(&w, "Gita", &["Chapter"]).await;
    make_edition(&w, &work).await;
    let one = make_section(&w, &work, json!({ "number": 1 })).await;

    // As shipped: moderators only.
    send_text(&w, &one, "[1]\na", Value::Null, &w.member, 403).await;
    call(&w, Method::GET, &text_uri(&one), None, Some(&w.member), 403).await;
    assert_eq!(
        read(&w, "/api/v1/library/access", Some(&w.member)).await["can_submit"],
        false
    );

    // The setting alone opens it.
    open_to_members(&w).await;
    assert_eq!(
        read(&w, "/api/v1/library/access", Some(&w.member)).await,
        json!({ "can_manage": false, "can_submit": true })
    );
    let sent = send_text(&w, &one, "[1]\nfrom a member", Value::Null, &w.member, 201).await;
    assert_eq!(sent["published"], false);
    call(
        &w,
        Method::GET,
        "/api/v1/library/works/gita/section?path=1",
        None,
        None,
        404,
    )
    .await;
    // Their newer text replaces the one waiting.
    let newer = send_text(&w, &one, "[1]\nsecond try", Value::Null, &w.member, 201).await;
    let rival = send_text(&w, &one, "[1]\nsomeone else", Value::Null, &w.other, 201).await;
    // Building the work stays with moderators.
    call(
        &w,
        Method::POST,
        &format!("/api/v1/library/works/{work}/sections"),
        Some(json!({})),
        Some(&w.member),
        403,
    )
    .await;
    call(&w, Method::GET, "/api/v1/library/review", None, Some(&w.member), 403).await;

    // Each sees their own waiting text, not each other's.
    let mine = read(&w, &text_uri(&one), Some(&w.member)).await;
    assert_eq!(mine["mine_pending"]["body"], "[1]\nsecond try");
    let statuses: Vec<String> = mine["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| s(&r["status"]))
        .collect();
    assert_eq!(statuses, ["pending", "superseded"]);
    let rival_id = s(&rival["revision_id"]);
    let view = format!("/api/v1/library/revisions/{rival_id}");
    call(&w, Method::GET, &view, None, Some(&w.member), 404).await;
    read(&w, &view, Some(&w.other)).await;

    let queue = read(&w, "/api/v1/library/review", Some(&w.moderator)).await;
    assert_eq!(queue["total"], 2);
    assert_eq!(queue["items"][0]["revision_id"], newer["revision_id"]);
    assert_eq!(queue["items"][0]["replaces"], false);
    assert_eq!(
        read(&w, "/api/v1/moderation/summary", Some(&w.moderator)).await["library"],
        2
    );

    // Publishing one makes the other out of date: it is not allowed to overwrite.
    let decide = |ids: Vec<Value>, action: &str| json!({ "revision_ids": ids, "action": action });
    let done = call(
        &w,
        Method::POST,
        "/api/v1/library/review",
        Some(decide(
            vec![newer["revision_id"].clone(), rival["revision_id"].clone()],
            "publish",
        )),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(done["results"][0]["outcome"], "done");
    assert_eq!(done["results"][1]["outcome"], "stale");
    let page = read(&w, "/api/v1/library/works/gita/section?path=1", None).await;
    assert_eq!(page["texts"][0]["verses"][0]["text"], "second try");
    let compared = read(&w, &view, Some(&w.moderator)).await;
    assert_eq!(compared["current"]["body"], "[1]\nsecond try");
    assert!(compared["changes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["op"] == "insert"));
    let queue = read(&w, "/api/v1/library/review", Some(&w.moderator)).await;
    assert_eq!(queue["items"][0]["stale"], true);
    let refused = call(
        &w,
        Method::POST,
        "/api/v1/library/review",
        Some(json!({ "revision_ids": [rival_id, newer["revision_id"]], "action": "reject", "note": "Out of date" })),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(refused["results"][0]["outcome"], "done");
    assert_eq!(refused["results"][1]["outcome"], "not_pending");
    let theirs = read(&w, &text_uri(&one), Some(&w.other)).await;
    assert_eq!(theirs["history"][0]["decision_note"], "Out of date");

    // A change must be made against what is published now, and must change something.
    let stale = send_text(&w, &one, "[1]\nold base", Value::Null, &w.member, 409).await;
    assert_eq!(stale["code"], "stale_revision");
    assert_eq!(stale["current_revision_id"], newer["revision_id"]);
    let same = send_text(
        &w,
        &one,
        "[1]\nsecond try",
        newer["revision_id"].clone(),
        &w.member,
        422,
    )
    .await;
    assert_eq!(same["errors"][0]["code"], "unchanged");

    // History cannot be rewritten.
    let err = sqlx::query("UPDATE library_revisions SET body = 'x'")
        .execute(&w.pool)
        .await;
    assert!(err.is_err());
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_file_is_checked_then_imported_and_running_it_again_changes_nothing(pool: PgPool) {
    let w = world(&pool).await;
    let work = make_work(&w, "Mahabharata", &["Parva", "Chapter"]).await;
    let uri = format!("/api/v1/library/works/{work}/import");
    let verse = |n: &str, t: &str| json!({ "number": n, "text": t });
    let file = json!([
        { "path": [1], "title": "Adi Parva", "original_title": "आदिपर्व" },
        { "path": [1, 1], "title": "Opening", "preamble": "ॐ", "verses": [verse("1", "a"), verse("2-3", "b")] },
        { "path": [1, 2], "verses": [verse("1", "c")] },
        { "path": [1, 3], "verses": [verse("2", "d"), verse("1", "e")] },
        { "path": [2], "verses": [verse("1", "f")] },
        { "path": [1, 2], "verses": [verse("1", "again")] },
        { "path": [1, 4], "verses": [verse("one", "g")] },
    ]);
    let send = |dry_run: bool, publish: bool, chapters: Value| json!({ "chapters": chapters, "dry_run": dry_run, "publish": publish });
    call(
        &w,
        Method::POST,
        &uri,
        Some(send(true, true, file.clone())),
        Some(&w.member),
        403,
    )
    .await;
    let early = call(
        &w,
        Method::POST,
        &uri,
        Some(send(true, true, file.clone())),
        Some(&w.moderator),
        422,
    )
    .await;
    assert_eq!(early["errors"][0]["field"], "edition");
    make_edition(&w, &work).await;

    let statuses = |v: &Value| -> Vec<String> {
        v["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| s(&r["status"]))
            .collect()
    };
    let checked = call(
        &w,
        Method::POST,
        &uri,
        Some(send(true, true, file.clone())),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(
        statuses(&checked),
        [
            "named",
            "would_create",
            "would_create",
            "failed",
            "failed",
            "failed",
            "failed"
        ]
    );
    let problems: Vec<Value> = checked["results"].as_array().unwrap()[3..]
        .iter()
        .map(|r| r["problems"][0].clone())
        .collect();
    assert_eq!(
        problems,
        [
            json!({ "code": "verse_order", "verse": "1" }),
            json!({ "code": "not_a_chapter", "verse": null }),
            json!({ "code": "duplicate_chapter", "verse": null }),
            json!({ "code": "bad_verse_number", "verse": "one" }),
        ]
    );
    // Checking wrote nothing.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM library_sections")
        .fetch_one(&w.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);

    // Left for review first.
    let saved = call(
        &w,
        Method::POST,
        &uri,
        Some(send(false, false, file.clone())),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(
        statuses(&saved),
        ["named", "pending", "pending", "failed", "failed", "failed", "failed"]
    );
    assert_eq!(read(&w, "/api/v1/library", None).await["items"], json!([]));
    let again = call(
        &w,
        Method::POST,
        &uri,
        Some(send(false, true, file.clone())),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(statuses(&again)[1..3], ["unchanged", "unchanged"]);

    // The whole section is published at once.
    let queue = read(&w, &format!("/api/v1/library/review?work={work}"), Some(&w.moderator)).await;
    let ids: Vec<Value> = queue["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["revision_id"].clone())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_eq!(paths(&queue["items"][0]["trail"]), ["adi-parva", "adi-parva/1"]);
    call(
        &w,
        Method::POST,
        "/api/v1/library/review",
        Some(json!({ "revision_ids": ids, "action": "publish" })),
        Some(&w.moderator),
        200,
    )
    .await;
    let page = read(&w, "/api/v1/library/works/mahabharata/section?path=adi-parva/1", None).await;
    assert_eq!(page["trail"][0]["original_title"], "आदिपर्व");
    assert_eq!(page["trail"][1]["title"], "Opening");
    assert_eq!(
        page["texts"][0]["verses"][1],
        json!({ "from": 2, "to": 3, "text": "b" })
    );

    // A corrected file updates just what differs, and can publish directly.
    let fixed = json!([
        { "path": [1, 1], "title": "The opening", "preamble": "ॐ", "verses": [verse("1", "a"), verse("2-3", "b")] },
        { "path": [1, 2], "verses": [verse("1", "c corrected")] },
    ]);
    let preview = call(
        &w,
        Method::POST,
        &uri,
        Some(send(true, true, fixed.clone())),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(statuses(&preview), ["unchanged", "would_update"]);
    let done = call(
        &w,
        Method::POST,
        &uri,
        Some(send(false, true, fixed)),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(statuses(&done), ["unchanged", "published"]);
    let one = read(&w, "/api/v1/library/works/mahabharata/section?path=adi-parva/1", None).await;
    assert_eq!(one["trail"][1]["title"], "The opening");
    let two = read(&w, "/api/v1/library/works/mahabharata/section?path=adi-parva/2", None).await;
    assert_eq!(two["texts"][0]["verses"][0]["text"], "c corrected");
    // The number of levels is fixed once there are sections.
    let fixed = call(
        &w,
        Method::PATCH,
        &format!("/api/v1/library/works/{work}"),
        Some(json!({ "expected_version": 1, "levels": ["Chapter"] })),
        Some(&w.moderator),
        422,
    )
    .await;
    assert_eq!(fixed["errors"][0]["code"], "has_sections");
}

// ---------- links from songs ----------

/// A work with two chapters; the first is published with verses 1, 2–3 and 4.
async fn linkable(w: &World) -> (String, String, String) {
    let work = make_work(w, "Bhagavad Gita", &["Chapter"]).await;
    make_edition(w, &work).await;
    let one = make_section(w, &work, json!({ "number": 1 })).await;
    let two = make_section(w, &work, json!({ "number": 2 })).await;
    send_text(w, &one, "[1] a\n\n[2-3] b\n\n[4] c", Value::Null, &w.moderator, 201).await;
    (work, one, two)
}

fn link(section: &str, from: Value, to: Value) -> Value {
    json!({ "section_id": section, "verse_from": from, "verse_to": to, "relation": "uses" })
}

/// Edits a song as it stands now.
async fn edit(w: &World, song: &str, mut body: Value, cookie: &str) -> common::Res {
    let uri = format!("/api/v1/songs/{song}");
    let current = read(w, &uri, Some(&w.moderator)).await;
    body["expected_version"] = current["version"].clone();
    patch_song(&w.r, song, body, Some(cookie)).await
}

/// Whether the song's page is waiting to be drawn again; the answer is then forgotten.
async fn redraw_asked(w: &World, song: &str) -> bool {
    let done = sqlx::query(
        "UPDATE outbox SET processed_at = now()
         WHERE topic = 'search.reindex' AND aggregate_id = $1::uuid AND processed_at IS NULL",
    )
    .bind(song)
    .execute(&w.pool)
    .await
    .unwrap();
    done.rows_affected() > 0
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_song_links_to_passages_that_can_be_read(pool: PgPool) {
    let w = world(&pool).await;
    let (_, one, two) = linkable(&w).await;

    let refused = [
        (link(&two, Value::Null, Value::Null), "unknown_chapter"),
        (link(&w_nil(), Value::Null, Value::Null), "unknown_chapter"),
        (link(&one, json!(9), Value::Null), "unknown_verse"),
        (link(&one, json!(4), json!(2)), "unknown_verse"),
        (link(&one, Value::Null, json!(2)), "unknown_verse"),
        (json!({ "section_id": one, "relation": "copies" }), "invalid_choice"),
    ];
    for (bad, code) in refused {
        let res = post(
            &w.r,
            "/api/v1/songs",
            song_form(json!({ "passages": [bad] })),
            Some(&w.member),
        )
        .await;
        assert_eq!(res.status.as_u16(), 422, "{code}: {}", res.body);
        assert_eq!(res.body["errors"][0]["field"], "passages");
        assert_eq!(res.body["errors"][0]["code"], code, "{}", res.body);
    }
    let twice = [link(&one, json!(2), Value::Null), link(&one, json!(2), json!(2))];
    let res = post(
        &w.r,
        "/api/v1/songs",
        song_form(json!({ "passages": twice })),
        Some(&w.member),
    )
    .await;
    assert_eq!(res.body["errors"][0]["code"], "duplicate_passage", "{}", res.body);
    let many: Vec<Value> = (0..21).map(|_| link(&one, Value::Null, Value::Null)).collect();
    let res = post(
        &w.r,
        "/api/v1/songs",
        song_form(json!({ "passages": many })),
        Some(&w.member),
    )
    .await;
    assert_eq!(res.body["errors"][0]["code"], "too_many", "{}", res.body);

    // A number inside verses printed together is a verse; no end means one verse.
    let links = [link(&one, json!(2), Value::Null), link(&one, Value::Null, Value::Null)];
    let made = call(
        &w,
        Method::POST,
        "/api/v1/songs",
        Some(song_form(json!({ "title": "Verse Song", "passages": links }))),
        Some(&w.member),
        201,
    )
    .await;
    let song = s(&made["id"]);
    let uri = format!("/api/v1/songs/{song}");
    let shown = read(&w, &uri, Some(&w.member)).await;
    assert_eq!(shown["passages_open"], true);
    let first = &shown["passages"][0];
    assert_eq!(
        (
            &first["verse_from"],
            &first["verse_to"],
            &first["status"],
            &first["relation"]
        ),
        (&json!(2), &json!(2), &json!("ok"), &json!("uses"))
    );
    assert_eq!(first["work"]["slug"], "bhagavad-gita");
    assert_eq!(first["trail"][0]["path"], "1");
    assert_eq!(shown["passages"][1]["verse_from"], Value::Null);
    assert_eq!(read(&w, &uri, Some(&w.other)).await["passages_open"], false);

    // Readers see it on the song's page and the chapter once the song is public.
    let chapter = "/api/v1/library/works/bhagavad-gita/section?path=1";
    assert_eq!(read(&w, chapter, None).await["used_in"], json!([]));
    publish_lyrics(&w.r, &w.moderator, &song).await;
    let used = read(&w, chapter, None).await["used_in"].clone();
    assert_eq!(used.as_array().unwrap().len(), 2);
    // The whole chapter comes before single verses.
    assert_eq!(
        (&used[0]["verse_from"], &used[1]["verse_from"], &used[0]["slug"]),
        (&Value::Null, &json!(2), &json!("verse-song"))
    );
    let page = read(&w, "/api/v1/pages/song/verse-song?locale=en", None).await;
    assert_eq!(page["passages"].as_array().unwrap().len(), 2);
    assert_eq!(read(&w, &uri, None).await["passages_open"], false);
}

fn w_nil() -> String {
    uuid::Uuid::nil().to_string()
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn only_the_creator_and_moderators_change_a_songs_links(pool: PgPool) {
    let w = world(&pool).await;
    let (_, one, _) = linkable(&w).await;
    let song = new_song(&w.pool, &w.member, json!({ "title": "Plain" })).await;
    let id = s(&song["id"]);

    // Anyone may give a song its first links; the version moves, so an older form is refused.
    let body = json!({ "expected_version": song["version"], "passages": [link(&one, json!(1), json!(3))] });
    let filled = patch_song(&w.r, &id, body.clone(), Some(&w.other)).await;
    assert_eq!(filled.status.as_u16(), 200, "{}", filled.body);
    assert_eq!(filled.body["version"], song["version"].as_i64().unwrap() + 1);
    assert_eq!(filled.body["passages_open"], false);
    let stale = patch_song(&w.r, &id, body, Some(&w.member)).await;
    assert_eq!(stale.status.as_u16(), 409);

    // After that they are for the creator and moderators.
    let refused = edit(&w, &id, json!({ "passages": [] }), &w.other).await;
    assert_eq!(refused.status.as_u16(), 403, "{}", refused.body);
    // Sending what is there already changes nothing, and so is anyone's to send.
    let unchanged = json!({ "passages": [link(&one, json!(1), json!(3))] });
    let same = edit(&w, &id, unchanged, &w.other).await;
    assert_eq!(same.body["version"], filled.body["version"]);
    // Leaving the list out keeps the links.
    let renamed = edit(&w, &id, json!({ "title": "Renamed" }), &w.member).await;
    assert_eq!(renamed.body["passages"].as_array().unwrap().len(), 1);
    let cleared = edit(&w, &id, json!({ "passages": [] }), &w.member).await;
    assert_eq!(cleared.body["passages"], json!([]));
    let logged: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'song.passages_changed'")
        .fetch_one(&w.pool)
        .await
        .unwrap();
    assert_eq!(logged, 2);
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_link_whose_verses_go_falls_back_to_the_chapter_and_is_reported(pool: PgPool) {
    let w = world(&pool).await;
    let (_, one, _) = linkable(&w).await;
    let made = call(
        &w,
        Method::POST,
        "/api/v1/songs",
        Some(song_form(
            json!({ "title": "Verse Song", "passages": [link(&one, json!(4), Value::Null)] }),
        )),
        Some(&w.member),
        201,
    )
    .await;
    let song = s(&made["id"]);
    let uri = format!("/api/v1/songs/{song}");
    publish_lyrics(&w.r, &w.moderator, &song).await;
    let links = "/api/v1/library/links";
    call(&w, Method::GET, links, None, Some(&w.member), 403).await;
    assert_eq!(read(&w, links, Some(&w.moderator)).await["total"], 0);
    redraw_asked(&w, &song).await;

    // Verse 4 leaves the chapter.
    let now = read(&w, &text_uri(&one), Some(&w.moderator)).await;
    send_text(
        &w,
        &one,
        "[1] a\n\n[2-3] b",
        now["published"]["id"].clone(),
        &w.moderator,
        201,
    )
    .await;
    assert!(redraw_asked(&w, &song).await);
    let page = read(&w, "/api/v1/pages/song/verse-song?locale=en", None).await;
    assert_eq!(page["passages"][0]["status"], "verses_missing");
    let broken = read(&w, links, Some(&w.moderator)).await;
    assert_eq!(
        (
            &broken["total"],
            &broken["items"][0]["slug"],
            &broken["items"][0]["passage"]["verse_from"]
        ),
        (&json!(1), &json!("verse-song"), &json!(4))
    );
    let summary = read(&w, "/api/v1/moderation/summary", Some(&w.moderator)).await;
    assert_eq!(summary["library_links"], 1);
    // The link the song has already does not stop the song being saved.
    let same = json!({ "year": 2001, "passages": [link(&one, json!(4), Value::Null)] });
    let kept = edit(&w, &song, same, &w.member).await;
    assert_eq!(kept.status.as_u16(), 200, "{}", kept.body);
    redraw_asked(&w, &song).await;

    // The chapter is taken down: readers lose the link, those who may edit the song still see it.
    call(
        &w,
        Method::POST,
        &format!("/api/v1/library/sections/{one}/unpublish"),
        None,
        Some(&w.moderator),
        204,
    )
    .await;
    assert!(redraw_asked(&w, &song).await);
    assert_eq!(read(&w, &uri, None).await["passages"], json!([]));
    assert_eq!(read(&w, &uri, Some(&w.other)).await["passages"], json!([]));
    assert_eq!(read(&w, &uri, Some(&w.other)).await["passages_open"], false);
    let own = read(&w, &uri, Some(&w.member)).await;
    assert_eq!(own["passages"][0]["status"], "unavailable");
    let page = read(&w, "/api/v1/pages/song/verse-song?locale=en", None).await;
    assert_eq!(page["passages"], json!([]));
    // A chapter songs link to is never removed.
    call(
        &w,
        Method::DELETE,
        &format!("/api/v1/library/sections/{one}"),
        None,
        Some(&w.moderator),
        409,
    )
    .await;
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn merging_duplicate_songs_keeps_the_links_of_both(pool: PgPool) {
    let w = world(&pool).await;
    let (_, one, _) = linkable(&w).await;
    let (_, admin) = signed_in(&w.pool, &w.r, "boss@example.com", Some(Role::Admin)).await;
    let song = |title: &'static str, links: Vec<Value>| {
        new_song(&w.pool, &w.member, json!({ "title": title, "passages": links }))
    };
    let whole = link(&one, Value::Null, Value::Null);
    let keep = song("Keep", vec![whole.clone()]).await;
    let dup = song("Duplicate", vec![whole, link(&one, json!(1), Value::Null)]).await;
    call(
        &w,
        Method::POST,
        "/api/v1/moderation/song-merges",
        Some(json!({ "from_id": dup["id"], "into_id": keep["id"],
                     "expected_from_version": dup["version"], "expected_into_version": keep["version"] })),
        Some(&admin),
        200,
    )
    .await;
    let now = read(&w, &format!("/api/v1/songs/{}", s(&keep["id"])), Some(&w.member)).await;
    let verses: Vec<&Value> = now["passages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["verse_from"])
        .collect();
    assert_eq!(verses, [&Value::Null, &json!(1)]);
}

// ---------- translations and transliterations ----------

async fn add_edition(w: &World, work: &str, kind: &str, language: &str, name: &str, cookie: &str, want: u16) -> Value {
    let script = if kind == "transliteration" { "Latn" } else { "" };
    let body = json!({ "type": kind, "language": language, "script": script, "name": name,
                       "source": "A printed edition", "licence": "Public domain" });
    call(
        w,
        Method::POST,
        &format!("/api/v1/library/works/{work}/editions"),
        Some(body),
        Some(cookie),
        want,
    )
    .await
}

async fn send_in(w: &World, section: &str, edition: &str, body: &str, cookie: &str, want: u16) -> Value {
    let body = json!({ "edition_id": edition, "body": body, "base_revision_id": null });
    call(w, Method::POST, &text_uri(section), Some(body), Some(cookie), want).await
}

fn ids(editions: &Value) -> Vec<String> {
    editions.as_array().unwrap().iter().map(|e| s(&e["id"])).collect()
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_chapter_is_read_in_several_texts_side_by_side(pool: PgPool) {
    let w = world(&pool).await;
    let (work, one, two) = linkable(&w).await;
    let original = s(&read(&w, "/api/v1/library/works/bhagavad-gita", None).await["editions"][0]["id"]);

    add_edition(&w, &work, "translation", "en", "A translation", &w.member, 403).await;
    let english = add_edition(&w, &work, "translation", "en", "A translation", &w.moderator, 201).await;
    // The same one again is refused; another translation into the same language is not.
    let again = add_edition(&w, &work, "translation", "en", "a TRANSLATION", &w.moderator, 422).await;
    assert_eq!(again["errors"][0], json!({ "field": "name", "code": "taken" }));
    let second = add_edition(&w, &work, "translation", "en", "Another translation", &w.moderator, 201).await;
    let latin = add_edition(
        &w,
        &work,
        "transliteration",
        "sa",
        "In Latin letters",
        &w.moderator,
        201,
    )
    .await;
    let (english, second, latin) = (s(&english["id"]), s(&second["id"]), s(&latin["id"]));

    // Until something is published in them, readers do not hear of the new editions.
    let public = read(&w, "/api/v1/library/works/bhagavad-gita", None).await;
    assert_eq!(ids(&public["editions"]), std::slice::from_ref(&original));
    let staff = read(&w, "/api/v1/library/works/bhagavad-gita", Some(&w.moderator)).await;
    assert_eq!(
        ids(&staff["editions"]),
        [original.clone(), english.clone(), second.clone(), latin.clone()]
    );

    send_in(&w, &one, &english, "[1] A\n\n[2] B\n\n[3] C", &w.moderator, 201).await;
    send_in(&w, &two, &english, "[1] Only translated", &w.moderator, 201).await;
    let uri = |chapter: &str, editions: &[&str]| {
        format!(
            "/api/v1/library/works/bhagavad-gita/section?path={chapter}&editions={}",
            editions.join(",")
        )
    };
    // With none asked for, the original; asked for, in that order, leaving out those without text.
    let usual = read(&w, "/api/v1/library/works/bhagavad-gita/section?path=1", None).await;
    assert_eq!(usual["texts"].as_array().unwrap().len(), 1);
    assert_eq!(usual["texts"][0]["edition_id"], json!(original));
    assert_eq!(ids(&usual["editions"]), [original.clone(), english.clone()]);
    assert_eq!(usual["published_editions"], json!([original, english]));
    let both = read(&w, &uri("1", &[&english, &latin, &original, "nonsense"]), None).await;
    assert_eq!(
        (&both["texts"][0]["edition_id"], &both["texts"][1]["edition_id"]),
        (&json!(english), &json!(original))
    );
    assert_eq!(both["texts"].as_array().unwrap().len(), 2);
    // A chapter with no original yet is read in what it has, and counts as readable.
    let only = read(&w, "/api/v1/library/works/bhagavad-gita/section?path=2", None).await;
    assert_eq!(only["texts"][0]["verses"][0]["text"], "Only translated");
    assert_eq!(read(&w, "/api/v1/library", None).await["items"][0]["chapters"], 2);
    // Asking only for a text the chapter lacks shows none of another in its place.
    let lacking = read(&w, &uri("2", &[&original]), None).await;
    assert_eq!(lacking["texts"], json!([]));
    let many: Vec<String> = (0..7).map(|_| original.clone()).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    call(&w, Method::GET, &uri("1", &many), None, None, 422).await;

    // The editor writes one edition, with the original to work from.
    let editor = read(&w, &format!("{}?edition={english}", text_uri(&one)), Some(&w.moderator)).await;
    assert_eq!(editor["edition"]["id"], json!(english));
    assert_eq!(editor["reference"]["edition_id"], json!(original));
    assert_eq!(editor["published"]["body"], "[1] A\n\n[2] B\n\n[3] C");
    let plain = read(&w, &text_uri(&one), Some(&w.moderator)).await;
    assert_eq!(plain["edition"]["id"], json!(original));
    assert_eq!(plain["reference"]["edition_id"], json!(english));
    // Another work's edition is not one of this one's.
    let other = make_work(&w, "Other", &["Chapter"]).await;
    let foreign = s(&add_edition(&w, &other, "original", "sa", "Text", &w.moderator, 201).await["id"]);
    send_in(&w, &one, &foreign, "[1] x", &w.moderator, 404).await;

    // One edition is taken down; the chapter stays readable in the other.
    let down = format!("/api/v1/library/sections/{one}/unpublish?edition={original}");
    call(&w, Method::POST, &down, None, Some(&w.moderator), 204).await;
    let left = read(&w, "/api/v1/library/works/bhagavad-gita/section?path=1", None).await;
    assert_eq!(left["texts"][0]["edition_id"], json!(english));
    call(&w, Method::POST, &down, None, Some(&w.moderator), 409).await;
    // Without naming one, all of them go.
    let all = format!("/api/v1/library/sections/{one}/unpublish");
    call(&w, Method::POST, &all, None, Some(&w.moderator), 204).await;
    call(
        &w,
        Method::GET,
        "/api/v1/library/works/bhagavad-gita/section?path=1",
        None,
        None,
        404,
    )
    .await;

    // Details can be corrected; an edition that never had text can go, others stay.
    let patch = json!({ "type": "translation", "language": "en", "name": "Renamed",
                        "source": "Elsewhere", "licence": "CC BY" });
    let edition_uri = |id: &str| format!("/api/v1/library/editions/{id}");
    call(
        &w,
        Method::PATCH,
        &edition_uri(&second),
        Some(patch.clone()),
        Some(&w.member),
        403,
    )
    .await;
    let renamed = call(
        &w,
        Method::PATCH,
        &edition_uri(&second),
        Some(patch),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(
        (&renamed["name"], &renamed["licence"]),
        (&json!("Renamed"), &json!("CC BY"))
    );
    call(&w, Method::DELETE, &edition_uri(&second), None, Some(&w.moderator), 204).await;
    let kept = call(
        &w,
        Method::DELETE,
        &edition_uri(&english),
        None,
        Some(&w.moderator),
        409,
    )
    .await;
    assert_eq!(kept["code"], "edition_in_use");
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn members_send_translations_for_review_once_the_library_is_open(pool: PgPool) {
    let w = world(&pool).await;
    let (work, one, _) = linkable(&w).await;
    open_to_members(&w).await;
    let made = add_edition(&w, &work, "translation", "ml", "പരിഭാഷ", &w.member, 201).await;
    let edition = s(&made["id"]);
    let sent = send_in(&w, &one, &edition, "[1] ഒന്ന്", &w.member, 201).await;
    assert_eq!(sent["published"], false);
    let public = read(&w, "/api/v1/library/works/bhagavad-gita", None).await;
    assert_eq!(public["editions"].as_array().unwrap().len(), 1);

    let queue = read(&w, "/api/v1/library/review", Some(&w.moderator)).await;
    assert_eq!(queue["items"][0]["edition"]["id"], json!(edition));
    assert_eq!(queue["items"][0]["replaces"], false, "the original is another text");
    let decide = json!({ "revision_ids": [sent["revision_id"]], "action": "publish" });
    call(
        &w,
        Method::POST,
        "/api/v1/library/review",
        Some(decide),
        Some(&w.moderator),
        200,
    )
    .await;
    let page = read(
        &w,
        &format!("/api/v1/library/works/bhagavad-gita/section?path=1&editions={edition}"),
        None,
    )
    .await;
    assert_eq!(page["texts"][0]["verses"][0]["text"], "ഒന്ന്");
    // Members add editions; only moderators change or remove them.
    call(
        &w,
        Method::DELETE,
        &format!("/api/v1/library/editions/{edition}"),
        None,
        Some(&w.member),
        403,
    )
    .await;
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_song_link_holds_while_any_text_has_its_verses_and_import_fills_an_edition(pool: PgPool) {
    let w = world(&pool).await;
    let (work, one, _) = linkable(&w).await;
    let english = s(&add_edition(&w, &work, "translation", "en", "A translation", &w.moderator, 201).await["id"]);
    let chapters =
        json!([{ "path": [1], "verses": [{ "number": "4", "text": "fourth" }, { "number": "5", "text": "fifth" }] }]);
    let done = call(
        &w,
        Method::POST,
        &format!("/api/v1/library/works/{work}/import"),
        Some(json!({ "edition_id": english, "chapters": chapters, "dry_run": false, "publish": true })),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(done["results"][0]["status"], "published");

    // Verse 5 is only in the translation: it can be linked all the same.
    let made = call(
        &w,
        Method::POST,
        "/api/v1/songs",
        Some(song_form(
            json!({ "title": "Fifth", "passages": [link(&one, json!(5), Value::Null)] }),
        )),
        Some(&w.member),
        201,
    )
    .await;
    let uri = format!("/api/v1/songs/{}", s(&made["id"]));
    assert_eq!(read(&w, &uri, Some(&w.member)).await["passages"][0]["status"], "ok");
    let down = format!("/api/v1/library/sections/{one}/unpublish?edition={english}");
    call(&w, Method::POST, &down, None, Some(&w.moderator), 204).await;
    assert_eq!(
        read(&w, &uri, Some(&w.member)).await["passages"][0]["status"],
        "verses_missing"
    );
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_work_says_what_it_is_and_who_it_comes_from(pool: PgPool) {
    let w = world(&pool).await;
    let made = call(
        &w,
        Method::POST,
        "/api/v1/library/works",
        Some(json!({
            "title": "Ramayana", "language": "sa", "levels": ["Kanda", "Sarga"], "religion": "hindu",
            "author": " Valmiki ", "category": "epic", "deity": "Rama", "tags": ["Itihasa", "itihasa", "Poetry"],
            "names": [{ "language": "ml", "name": "രാമായണം" }, { "language": "", "name": " " }],
        })),
        Some(&w.moderator),
        201,
    )
    .await;
    assert_eq!(made["author"], "Valmiki");
    assert_eq!(made["category"], "epic");
    assert_eq!(made["deity"], json!({ "name": "Rama", "slug": "rama" }));
    assert_eq!(
        made["tags"],
        json!([{ "name": "Itihasa", "slug": "itihasa" }, { "name": "Poetry", "slug": "poetry" }])
    );
    assert_eq!(made["names"], json!([{ "language": "ml", "name": "രാമായണം" }]));
    assert!(made["cover"].is_null());
    let uri = format!("/api/v1/library/works/{}", s(&made["id"]));

    // What is left out stays; null and empty lists clear.
    let patched = call(
        &w,
        Method::PATCH,
        &uri,
        Some(json!({ "expected_version": 1, "title": "Valmiki Ramayana" })),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(patched["deity"]["name"], "Rama");
    assert_eq!(patched["tags"].as_array().unwrap().len(), 2);
    assert_eq!(patched["names"].as_array().unwrap().len(), 1);
    let bad = call(
        &w,
        Method::PATCH,
        &uri,
        Some(json!({
            "expected_version": 2, "category": "novel", "author": "a".repeat(201),
            "names": [{ "language": "ml", "name": "ഒന്ന്" }, { "language": "mal", "name": "രണ്ട്" }, { "language": "zz", "name": "x" }, { "language": "en", "name": "" }],
        })),
        Some(&w.moderator),
        422,
    )
    .await;
    let found: Vec<(String, String)> = bad["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (s(&e["field"]), s(&e["code"])))
        .collect();
    for want in [
        ("author", "too_long"),
        ("category", "invalid_value"),
        ("names", "taken"),
        ("names", "unknown_language"),
        ("names", "required"),
    ] {
        assert!(found.contains(&(want.0.into(), want.1.into())), "{want:?} in {found:?}");
    }

    // A deity or tag that is merged away takes the work with it.
    let (_, admin) = signed_in(&w.pool, &w.r, "admin@example.com", Some(Role::Admin)).await;
    let shiva = call(
        &w,
        Method::POST,
        "/api/v1/library/works",
        Some(json!({ "title": "Other", "language": "sa", "levels": ["Chapter"], "deity": "Raghava", "tags": ["Kavya", "Poetry"] })),
        Some(&w.moderator),
        201,
    )
    .await;
    for (kind, table, from, into) in [
        ("deity", "deities", "Raghava", "Rama"),
        ("tag", "tags", "Kavya", "Poetry"),
    ] {
        let id = |name: &'static str| {
            let pool = w.pool.clone();
            async move {
                sqlx::query_as::<_, (uuid::Uuid, i32)>(&format!("SELECT id, version FROM {table} WHERE name = $1"))
                    .bind(name)
                    .fetch_one(&pool)
                    .await
                    .unwrap()
            }
        };
        let (from, into) = (id(from).await, id(into).await);
        call(
            &w,
            Method::POST,
            "/api/v1/entities/merges",
            Some(json!({ "entity_type": kind, "from_id": from.0, "into_id": into.0,
                         "expected_from_version": from.1, "expected_into_version": into.1 })),
            Some(&admin),
            200,
        )
        .await;
    }
    let all = read(&w, "/api/v1/library", Some(&w.moderator)).await;
    let other = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == shiva["id"])
        .unwrap();
    assert_eq!(other["deity"]["name"], "Rama");
    assert_eq!(other["tags"], json!([{ "name": "Poetry", "slug": "poetry" }]));

    // A text credits its translator and year.
    let edition = |year: i32| {
        json!({ "type": "translation", "language": "en", "name": "In English", "source": "A book", "licence": "Public domain",
                "translator": "A Translator", "year": year })
    };
    let editions = format!("{uri}/editions");
    let refused = call(&w, Method::POST, &editions, Some(edition(900)), Some(&w.moderator), 422).await;
    assert_eq!(refused["errors"][0]["field"], "year");
    let saved = call(
        &w,
        Method::POST,
        &editions,
        Some(edition(1893)),
        Some(&w.moderator),
        201,
    )
    .await;
    assert_eq!(
        (saved["translator"].as_str(), saved["year"].as_i64()),
        (Some("A Translator"), Some(1893))
    );

    let cleared = call(
        &w,
        Method::PATCH,
        &uri,
        Some(
            json!({ "expected_version": 2, "author": null, "category": null, "deity": null, "tags": [], "names": [] }),
        ),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(
        (
            &cleared["author"],
            &cleared["category"],
            &cleared["deity"],
            &cleared["tags"],
            &cleared["names"]
        ),
        (&Value::Null, &Value::Null, &Value::Null, &json!([]), &json!([]))
    );
    // A work that goes takes its tags with it.
    call(
        &w,
        Method::DELETE,
        &format!("/api/v1/library/works/{}", s(&shiva["id"])),
        None,
        Some(&w.moderator),
        204,
    )
    .await;
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn a_cover_keeps_its_shape_and_follows_who_may_add_to_the_library(pool: PgPool) {
    let w = world(&pool).await;
    let work = make_work(&w, "Bhagavad Gita", &["Chapter"]).await;
    let picture = png(300, 450, 1);
    let refused = upload(&w.r, Some(&w.member), &form(&picture, "library_work", &work)).await;
    assert_eq!(refused.status.as_u16(), 403, "{}", refused.body);

    let up = upload(&w.r, Some(&w.moderator), &form(&picture, "library_work", &work)).await;
    assert_eq!(up.status.as_u16(), 201, "{}", up.body);
    assert_eq!(up.body["status"], "approved");
    let first = s(&up.body["id"]);
    let list = read(&w, "/api/v1/library", Some(&w.moderator)).await;
    assert_eq!(list["items"][0]["cover"], first.as_str());
    let (status, _, _, bytes) = media(&w.r, &first, 240, None).await;
    assert_eq!(status.as_u16(), 200);
    let shown = image::load_from_memory(&bytes).unwrap();
    // Not cut to a square, as other pictures are.
    assert_eq!(shown.height() * 2, shown.width() * 3);

    // Once members may add to the Library, their cover waits for a moderator.
    open_to_members(&w).await;
    let waiting = upload(&w.r, Some(&w.member), &form(&png(300, 450, 2), "library_work", &work)).await;
    assert_eq!(waiting.status.as_u16(), 201, "{}", waiting.body);
    assert_eq!(waiting.body["status"], "pending");
    let queue = read(&w, "/api/v1/moderation/images", Some(&w.moderator)).await;
    assert_eq!(queue["items"][0]["subject"], "Bhagavad Gita");
    call(
        &w,
        Method::POST,
        &format!("/api/v1/images/{}/approve", s(&waiting.body["id"])),
        Some(json!({})),
        Some(&w.moderator),
        200,
    )
    .await;
    let list = read(&w, "/api/v1/library", Some(&w.moderator)).await;
    assert_eq!(list["items"][0]["cover"], waiting.body["id"]);

    // Taken down like any other picture; and it goes with a work that is deleted.
    let removals = call(
        &w,
        Method::POST,
        &format!("/api/v1/images/{}/reject", s(&waiting.body["id"])),
        Some(json!({ "note": "Not ours to show" })),
        Some(&w.moderator),
        200,
    )
    .await;
    assert_eq!(removals["status"], "removed");
    call(
        &w,
        Method::DELETE,
        &format!("/api/v1/library/works/{work}"),
        None,
        Some(&w.moderator),
        204,
    )
    .await;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM entity_images WHERE entity_type = 'library_work'")
        .fetch_one(&w.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

// ---------- search ----------

fn encoded(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b if b.is_ascii_alphanumeric() => (b as char).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// The `works` or `passages` group for a query.
async fn found(w: &World, group: &str, q: &str, extra: &str) -> Vec<Value> {
    let uri = format!("/api/v1/search?type={group}&q={}{extra}", encoded(q));
    read(w, &uri, None).await["groups"][0]["items"]
        .as_array()
        .unwrap()
        .clone()
}

fn places(items: &[Value]) -> Vec<String> {
    items.iter().map(|i| s(&i["path"])).collect()
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn search_finds_works_and_chapters_by_what_they_are_called(pool: PgPool) {
    let w = world(&pool).await;
    let made = call(
        &w,
        Method::POST,
        "/api/v1/library/works",
        Some(json!({
            "title": "Bhagavad Gita", "original_title": "भगवद्गीता", "language": "sa", "levels": ["Chapter"],
            "author": "Veda Vyasa", "category": "scripture", "deity": "Krishna", "tags": ["Upadesha"],
            "names": [{ "language": "ml", "name": "ഭഗവദ്ഗീത" }],
        })),
        Some(&w.moderator),
        201,
    )
    .await;
    let work = s(&made["id"]);
    make_edition(&w, &work).await;
    let one = make_section(&w, &work, json!({ "number": 1, "title": "Arjuna Vishada Yoga" })).await;
    make_section(&w, &work, json!({ "number": 2, "title": "Sankhya Yoga" })).await;
    // Nothing to read yet, nothing to find.
    assert!(found(&w, "works", "Bhagavad Gita", "").await.is_empty());
    assert!(found(&w, "passages", "Arjuna", "").await.is_empty());

    send_text(&w, &one, "[1] a", Value::Null, &w.moderator, 201).await;
    for (q, via) in [
        ("Bhagavad Gita", "name"),
        ("bhagavad", "name"),
        ("gita", "name"),
        ("भगवद्गीता", "name"),
        ("Vyasa", "metadata"),
        ("Krishna", "metadata"),
        ("Upadesha", "metadata"),
        ("ഭഗവദ്ഗീത", "localization"),
    ] {
        let hits = found(&w, "works", q, "").await;
        assert_eq!(hits.len(), 1, "{q}: {hits:?}");
        assert_eq!(hits[0]["id"], json!(work), "{q}");
        assert_eq!(hits[0]["match"]["via"], via, "{q}: {hits:?}");
    }
    let hit = found(&w, "works", "gita", "").await.remove(0);
    assert_eq!(
        (&hit["type"], &hit["slug"], &hit["detail"], &hit["sub_kind"]),
        (
            &json!("work"),
            &json!("bhagavad-gita"),
            &json!("Veda Vyasa"),
            &json!("scripture")
        )
    );
    assert_eq!(hit["display"]["text"], "Bhagavad Gita");
    assert!(hit["path"].is_null() && hit["verses"].is_null() && hit["edition"].is_null());
    // Readers of a language the work has a name in see that name.
    let ml = found(&w, "works", "Bhagavad", "&lang=ml").await.remove(0);
    assert_eq!(
        (&ml["display"]["text"], &ml["display"]["language"]),
        (&json!("ഭഗവദ്ഗീത"), &json!("ml"))
    );

    // A chapter by its title, once it has something to read.
    let chapters = found(&w, "passages", "Arjuna", "").await;
    assert_eq!(chapters.len(), 1);
    assert_eq!(
        (&chapters[0]["type"], &chapters[0]["slug"], &chapters[0]["path"]),
        (&json!("chapter"), &json!("bhagavad-gita"), &json!("1"))
    );
    assert_eq!(chapters[0]["detail"], "Chapter 1: Arjuna Vishada Yoga");
    assert_eq!(chapters[0]["display"]["text"], "Bhagavad Gita");
    assert!(found(&w, "passages", "Sankhya", "").await.is_empty());

    // Typeahead carries them too.
    let suggested = read(&w, "/api/v1/search/suggest?q=Bhagavad", None).await;
    assert_eq!(suggested["items"][0]["type"], "work");

    // Corrections show at once.
    call(
        &w,
        Method::PATCH,
        &format!("/api/v1/library/works/{work}"),
        Some(json!({ "expected_version": 1, "title": "Gitopanishad", "author": null, "names": [], "tags": [] })),
        Some(&w.moderator),
        200,
    )
    .await;
    call(
        &w,
        Method::PATCH,
        &format!("/api/v1/library/sections/{one}"),
        Some(json!({ "title": "The Despondency" })),
        Some(&w.moderator),
        200,
    )
    .await;
    for gone in ["Vyasa", "Upadesha"] {
        assert!(found(&w, "works", gone, "").await.is_empty(), "{gone}");
    }
    // Without a Malayalam name the original title still answers, by how it sounds.
    assert_eq!(
        found(&w, "works", "ഭഗവദ്ഗീത", "").await[0]["match"],
        json!({ "text": "भगवद्गीता", "kind": "fuzzy", "via": "name" })
    );
    assert_eq!(found(&w, "works", "Gitopanishad", "").await.len(), 1);
    assert!(found(&w, "passages", "Arjuna", "").await.is_empty());
    assert_eq!(found(&w, "passages", "Despondency", "").await.len(), 1);

    // A hidden work is not found by anything.
    call(
        &w,
        Method::PATCH,
        &format!("/api/v1/library/works/{work}"),
        Some(json!({ "expected_version": 2, "hidden": true })),
        Some(&w.moderator),
        200,
    )
    .await;
    assert!(found(&w, "works", "Gitopanishad", "").await.is_empty());
    assert!(found(&w, "passages", "Despondency", "").await.is_empty());
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn search_finds_the_words_of_published_chapters(pool: PgPool) {
    let w = world(&pool).await;
    let work = make_work(&w, "Ramayana", &["Kanda", "Sarga"]).await;
    make_edition(&w, &work).await;
    let kanda = make_section(&w, &work, json!({ "number": 1, "title": "Bala Kanda" })).await;
    let mut sargas = Vec::new();
    for n in 1..=3 {
        sargas.push(make_section(&w, &work, json!({ "number": n, "parent_id": kanda })).await);
    }
    let text = "अथ प्रथमः सर्गः\n\n[1]\nतपःस्वाध्यायनिरतं\nवाल्मीकिर्मुनिपुङ्गवम् ।\n\n[2-3] को न्वस्मिन्साम्प्रतं लोके\n\n  [4]\nधर्मज्ञश्च कृतज्ञश्च";
    let first = send_text(&w, &sargas[0], text, Value::Null, &w.moderator, 201).await;
    send_text(&w, &sargas[1], "[1] लोके विख्यातः", Value::Null, &w.moderator, 201).await;

    // The outer section is found by its title because something under it can be read.
    let outer = found(&w, "passages", "Bala", "").await;
    assert_eq!(places(&outer), ["bala-kanda"]);
    assert_eq!(outer[0]["detail"], "Kanda 1: Bala Kanda");

    // A word at the start of a line: the line as written, its verse, and the text it is in.
    let hit = found(&w, "passages", "वाल्मीकि", "").await;
    assert_eq!(places(&hit), ["bala-kanda/1"]);
    assert_eq!(hit[0]["detail"], "Kanda 1: Bala Kanda, Sarga 1");
    assert_eq!(hit[0]["match"]["via"], "text");
    assert_eq!(hit[0]["match"]["kind"], "prefix");
    assert_eq!(hit[0]["match"]["text"], "वाल्मीकिर्मुनिपुङ्गवम् ।");
    assert_eq!(hit[0]["verses"], json!({ "from": 1, "to": 1 }));
    let edition = s(&read(&w, "/api/v1/library/works/ramayana", None).await["editions"][0]["id"]);
    assert_eq!(hit[0]["edition"], json!(edition));
    // Inside a line, over a line break, and in verses printed together (the marker is not text).
    let inside = found(&w, "passages", "स्वाध्याय", "").await;
    assert_eq!(inside[0]["match"]["kind"], "fuzzy");
    let across = found(&w, "passages", "निरतं वाल्मीकि", "").await;
    assert_eq!(across[0]["verses"], json!({ "from": 1, "to": 1 }));
    let together = found(&w, "passages", "को न्वस्मिन्", "").await;
    assert_eq!(together[0]["verses"], json!({ "from": 2, "to": 3 }));
    assert_eq!(together[0]["match"]["text"], "को न्वस्मिन्साम्प्रतं लोके");
    assert_eq!(
        found(&w, "passages", "धर्मज्ञ", "").await[0]["verses"],
        json!({ "from": 4, "to": 4 })
    );
    // The lines before the first verse have no verse number.
    let opening = found(&w, "passages", "प्रथमः", "").await;
    assert_eq!(places(&opening), ["bala-kanda/1"]);
    assert!(opening[0]["verses"].is_null());
    // Two characters are too few to look through text.
    assert!(found(&w, "passages", "को", "").await.is_empty());
    // Works are not found by their words; chapters are.
    assert!(found(&w, "works", "वाल्मीकि", "").await.is_empty());

    // One result a chapter, a line that starts with the words first, then in pages.
    let both = found(&w, "passages", "लोके", "").await;
    assert_eq!(places(&both), ["bala-kanda/2", "bala-kanda/1"]);
    let page = read(
        &w,
        &format!("/api/v1/search?type=passages&limit=1&q={}", encoded("लोके")),
        None,
    )
    .await;
    let cursor = s(&page["groups"][0]["next_cursor"]);
    let next = found(&w, "passages", "लोके", &format!("&limit=1&cursor={cursor}")).await;
    assert_eq!(places(&next), ["bala-kanda/1"]);
    // Chapters that match equally well keep their reading order.
    send_text(&w, &sargas[2], "[1] लोके पूजितः", Value::Null, &w.moderator, 201).await;
    assert_eq!(
        places(&found(&w, "passages", "लोके", "").await),
        ["bala-kanda/2", "bala-kanda/3", "bala-kanda/1"]
    );

    // A new text replaces the old words.
    send_text(
        &w,
        &sargas[0],
        "[1] नारदं परिपप्रच्छ",
        first["revision_id"].clone(),
        &w.moderator,
        201,
    )
    .await;
    assert!(found(&w, "passages", "वाल्मीकि", "").await.is_empty());
    assert_eq!(places(&found(&w, "passages", "परिपप्रच्छ", "").await), ["bala-kanda/1"]);
    // Taken down, the words are gone.
    let down = format!("/api/v1/library/sections/{}/unpublish", sargas[0]);
    call(&w, Method::POST, &down, None, Some(&w.moderator), 204).await;
    assert!(found(&w, "passages", "परिपप्रच्छ", "").await.is_empty());

    // Text waiting for review is not found.
    open_to_members(&w).await;
    let four = make_section(&w, &work, json!({ "number": 4, "parent_id": kanda })).await;
    let sent = send_text(&w, &four, "[1] गोप्यं वचनम्", Value::Null, &w.member, 201).await;
    assert_eq!(sent["published"], false);
    assert!(found(&w, "passages", "गोप्यं", "").await.is_empty());
}

#[sqlx::test(migrator = "infrastructure::MIGRATOR")]
async fn the_header_search_offers_readable_works_while_nothing_is_filtered(pool: PgPool) {
    let w = world(&pool).await;
    let (_, one, _) = linkable(&w).await;
    let offered = read(&w, "/api/v1/browse/suggest?q=bhaga", None).await;
    let work = &offered["items"][0];
    assert_eq!(
        (&work["kind"], &work["slug"], &work["label"]["text"]),
        (&json!("work"), &json!("bhagavad-gita"), &json!("Bhagavad Gita"))
    );
    // With a filter chosen, only what narrows the songs is offered.
    let narrowed = read(&w, "/api/v1/browse/suggest?q=bhaga&religion=hindu", None).await;
    assert_eq!(narrowed["items"], json!([]));
    let down = format!("/api/v1/library/sections/{one}/unpublish");
    call(&w, Method::POST, &down, None, Some(&w.moderator), 204).await;
    assert_eq!(
        read(&w, "/api/v1/browse/suggest?q=bhaga", None).await["items"],
        json!([])
    );
}
