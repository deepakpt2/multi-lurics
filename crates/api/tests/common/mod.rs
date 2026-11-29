#![allow(dead_code)]

use application::App;
use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use domain::Role;
use http_body_util::BodyExt;
use image::{DynamicImage, ImageFormat, RgbImage};
use infrastructure::{repo, Config};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::io::Cursor;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

pub const PASSWORD: &str = "correct horse battery staple";

pub fn app(pool: PgPool) -> App {
    app_with(pool, |_| {})
}

pub fn router_with(pool: &PgPool, tweak: impl FnOnce(&mut Config)) -> Router {
    api::router(app_with(pool.clone(), tweak))
}

pub fn app_with(pool: PgPool, tweak: impl FnOnce(&mut Config)) -> App {
    let mut config = Config {
        database_url: "postgres://unused/lyrics_test".into(),
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        app_base_url: "http://localhost:3000/".parse().unwrap(),
        session_ttl_hours: 1,
        cookie_secure: true,
        db_max_connections: 5,
        worker_db_max_connections: 2,
        db_min_connections: 0,
        db_acquire_timeout_secs: 5,
        db_idle_timeout_secs: 600,
        db_max_lifetime_secs: 1800,
        dev_mailbox_dir: None,
        search_rate_per_min: 600,
        auth_rate_per_min: 100_000,
        metrics_token: Some("test-metrics-token-0123".into()),
        smtp_url: None,
        mail_from: None,
        revalidate_url: None,
        revalidate_secret: None,
        admin_email: None,
        admin_password: None,
        admin_display_name: "Administrator".into(),
        google_client_id: None,
        google_client_secret: None,
        turnstile_site_key: None,
        turnstile_secret_key: None,
        media_dir: std::env::temp_dir()
            .join(format!("lyrics-media-{}", Uuid::new_v4()))
            .to_string_lossy()
            .into_owned(),
        media_max_bytes: 1024 * 1024,
        media_max_side: 4000,
        media_sizes: vec![32, 64, 128],
        home_refresh_secs: 3600,
    };
    tweak(&mut config);
    App::new(one_connection(&pool), Arc::new(config))
}

/// The app under test gets a single database connection. A request that held one while waiting for another
/// would time out here, instead of using up the real pool only once enough requests arrive together.
fn one_connection(pool: &PgPool) -> PgPool {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(10))
        .connect_lazy_with((*pool.connect_options()).clone())
}

pub fn router(pool: &PgPool) -> Router {
    api::router(app(pool.clone()))
}

pub struct Res {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
}

impl Res {
    pub fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or("")
    }

    pub fn session_cookie(&self) -> Option<String> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|c| c.starts_with("lyrics_session="))
            .map(|c| c.split(';').next().unwrap().to_owned())
    }

    pub fn assert_problem(&self, status: StatusCode, code: &str) {
        assert_eq!(self.status, status, "body: {}", self.body);
        assert_eq!(self.code(), code, "body: {}", self.body);
        assert_eq!(self.headers[header::CONTENT_TYPE], "application/problem+json");
        assert_eq!(self.body["status"], status.as_u16());
        assert_eq!(self.body["type"], format!("/problems/{code}"));
        assert!(self.body["request_id"].is_string(), "problem carries request id");
    }
}

pub async fn send(r: &Router, method: Method, uri: &str, body: Option<Value>, cookie: Option<&str>) -> Res {
    let mut b = Request::builder().method(method.clone()).uri(uri);
    if method != Method::GET {
        b = b.header("x-requested-with", "test");
    }
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    let req = match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string())),
        None => b.body(Body::empty()),
    }
    .unwrap();
    raw(r, req).await
}

pub async fn raw(r: &Router, req: Request<Body>) -> Res {
    let res = r.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    Res { status, headers, body }
}

pub async fn get(r: &Router, uri: &str, cookie: Option<&str>) -> Res {
    send(r, Method::GET, uri, None, cookie).await
}

pub async fn post(r: &Router, uri: &str, body: Value, cookie: Option<&str>) -> Res {
    send(r, Method::POST, uri, Some(body), cookie).await
}

/// Latest single-use token for `email` delivered through the outbox (what the email would contain).
pub async fn token_from_outbox(pool: &PgPool, topic: &str, email: &str) -> String {
    let link: String = sqlx::query_scalar(
        "SELECT payload->>'link' FROM outbox WHERE topic = $1 AND payload->>'to' = $2 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(topic)
    .bind(email)
    .fetch_one(pool)
    .await
    .unwrap();
    link.split_once("#token=").unwrap().1.to_owned()
}

pub async fn register(r: &Router, email: &str) -> Res {
    post(
        r,
        "/api/v1/auth/register",
        json!({ "email": email, "display_name": "Test User", "password": PASSWORD }),
        None,
    )
    .await
}

/// Registers, verifies and optionally grants a role. Returns (user id, session cookie).
pub async fn signed_in(pool: &PgPool, r: &Router, email: &str, role: Option<Role>) -> (Uuid, String) {
    assert_eq!(register(r, email).await.status, StatusCode::ACCEPTED);
    let token = token_from_outbox(pool, "email.verify_requested", email).await;
    assert_eq!(
        post(r, "/api/v1/auth/verify-email", json!({ "token": token }), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let user_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap();
    if let Some(role) = role {
        let mut conn = pool.acquire().await.unwrap();
        repo::grant_role(&mut conn, user_id, role, None).await.unwrap();
    }
    let res = post(
        r,
        "/api/v1/auth/login",
        json!({ "email": email, "password": PASSWORD }),
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    (user_id, res.session_cookie().expect("session cookie"))
}

/// A song made directly through the shared save path, so a test can have one without lyrics (the form
/// itself asks for them). `body` takes the fields of `POST /api/v1/songs`; `category` defaults to
/// `non_film` and `language` to English. Returns the song as the API shows it.
pub async fn new_song(pool: &PgPool, cookie: &str, mut body: Value) -> Value {
    let app = app(pool.clone());
    let fields = body.as_object_mut().expect("a song is an object");
    fields.entry("category").or_insert_with(|| json!("non_film"));
    fields.entry("language").or_insert_with(|| json!("en"));
    let token = cookie.split_once('=').expect("session cookie").1;
    let who = application::auth::authenticate(&app, token)
        .await
        .unwrap()
        .expect("signed in");
    let parsed: api::songs::SongCreate = serde_json::from_value(body.clone()).expect("song fields");
    let (input, blocks, allow_duplicate) = parsed.into_parts();
    let meta = application::RequestMeta {
        request_id: None,
        user_agent: None,
    };
    let saved = application::songs::save_new(&app, &who, &meta, input, &blocks, allow_duplicate)
        .await
        .unwrap_or_else(|e| panic!("song {body}: {e:?}"));
    let res = get(&api::router(app), &format!("/api/v1/songs/{}", saved.id), Some(cookie)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

/// Publishes lyrics on a song, which is what makes it public. The text is made of nothing a search test
/// looks for.
pub async fn publish_lyrics(r: &Router, moderator: &str, song: &str) -> Value {
    let res = post(
        r,
        &format!("/api/v1/songs/{song}/contributions"),
        json!({ "type": "translation", "language": "fr", "script": "Latn", "body": "qqxv jjkw" }),
        Some(moderator),
    )
    .await;
    assert_eq!(res.body["status"], "published", "{}", res.body);
    res.body
}

/// A complete `POST /api/v1/songs` request (the required fields and one set of lyrics) with `extra` on top.
pub fn song_form(extra: Value) -> Value {
    let mut body = json!({ "title": "Song", "category": "non_film", "language": "en",
                           "lyrics": [{ "type": "original", "body": "words" }] });
    for (k, v) in extra.as_object().expect("song fields") {
        body[k] = v.clone();
    }
    body
}

/// Edits a song. On success the answer is the song as it now reads, otherwise the refusal.
pub async fn patch_song(r: &Router, id: &str, body: Value, cookie: Option<&str>) -> Res {
    let uri = format!("/api/v1/songs/{id}");
    let res = send(r, Method::PATCH, &uri, Some(body), cookie).await;
    if res.status == StatusCode::OK {
        get(r, &uri, cookie).await
    } else {
        res
    }
}

// ---------- pictures ----------

pub fn png(w: u32, h: u32, seed: u8) -> Vec<u8> {
    let img = DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x as u8).wrapping_add(seed), y as u8, seed])
    }));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

pub struct Part<'a> {
    pub name: &'a str,
    pub file: Option<&'a [u8]>,
    pub text: &'a str,
}

pub async fn upload(r: &Router, cookie: Option<&str>, parts: &[Part<'_>]) -> Res {
    let boundary = "XBOUNDARYX";
    let mut body: Vec<u8> = Vec::new();
    for p in parts {
        body.extend(format!("--{boundary}\r\n").as_bytes());
        match p.file {
            Some(bytes) => {
                body.extend(
                    format!("Content-Disposition: form-data; name=\"{}\"; filename=\"x.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n", p.name)
                        .as_bytes(),
                );
                body.extend(bytes);
            }
            None => {
                body.extend(format!("Content-Disposition: form-data; name=\"{}\"\r\n\r\n{}", p.name, p.text).as_bytes())
            }
        }
        body.extend(b"\r\n");
    }
    body.extend(format!("--{boundary}--\r\n").as_bytes());
    let mut b = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/images")
        .header("x-requested-with", "test")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        );
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    raw(r, b.body(Body::from(body)).unwrap()).await
}

pub fn form<'a>(file: &'a [u8], entity_type: &'a str, entity_id: &'a str) -> Vec<Part<'a>> {
    vec![
        Part {
            name: "file",
            file: Some(file),
            text: "",
        },
        Part {
            name: "rights",
            file: None,
            text: "true",
        },
        Part {
            name: "credit",
            file: None,
            text: "Photo by the artist",
        },
        Part {
            name: "entity_type",
            file: None,
            text: entity_type,
        },
        Part {
            name: "entity_id",
            file: None,
            text: entity_id,
        },
    ]
}

/// (status, content-type, cache-control, bytes)
pub async fn media(r: &Router, id: &str, width: u32, cookie: Option<&str>) -> (StatusCode, String, String, Vec<u8>) {
    let mut b = Request::builder().uri(format!("/api/v1/media/{id}/{width}"));
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    let res = r.clone().oneshot(b.body(Body::empty()).unwrap()).await.unwrap();
    let h = |n| {
        res.headers()
            .get(n)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned()
    };
    let (status, ct, cc) = (res.status(), h(header::CONTENT_TYPE), h(header::CACHE_CONTROL));
    (
        status,
        ct,
        cc,
        res.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
}
