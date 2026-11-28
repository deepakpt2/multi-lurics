use std::net::SocketAddr;
use url::Url;

/// Validated process configuration. Built once at startup; any problem aborts boot.
#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: SocketAddr,
    pub app_base_url: Url,
    pub session_ttl_hours: i64,
    pub cookie_secure: bool,
    /// Most database connections this process opens (the API pool).
    pub db_max_connections: u32,
    /// The worker's own limit: it handles one event at a time, so it needs few.
    pub worker_db_max_connections: u32,
    /// Connections kept open while idle, so a quiet service answers without reconnecting.
    pub db_min_connections: u32,
    /// How long a request waits for a free connection before failing, in seconds.
    pub db_acquire_timeout_secs: u64,
    /// An idle connection beyond the minimum is closed after this many seconds.
    pub db_idle_timeout_secs: u64,
    /// Every connection is replaced after this many seconds (follows failovers, bounds server-side memory).
    pub db_max_lifetime_secs: u64,
    pub dev_mailbox_dir: Option<String>,
    /// Requests per minute per client for typeahead endpoints.
    pub search_rate_per_min: u32,
    /// Requests per minute per client for login, registration and password reset.
    pub auth_rate_per_min: u32,
    /// Bearer token for `/metrics`; the endpoint answers 404 when unset.
    pub metrics_token: Option<String>,
    /// Outbound mail for the worker: `smtp://host:25` or `smtps://user:pass@host:465`, and the From address.
    pub smtp_url: Option<String>,
    pub mail_from: Option<String>,
    /// Where the worker tells the web app to drop cached pages (`http://web:3000/api/revalidate`), and the shared secret.
    pub revalidate_url: Option<String>,
    pub revalidate_secret: Option<String>,
    /// First administrator, created (or promoted) at API start-up. Both or neither.
    pub admin_email: Option<String>,
    pub admin_password: Option<String>,
    pub admin_display_name: String,
    /// Google sign-in (OpenID Connect). Both or neither; the feature is off when unset.
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
    /// Cloudflare Turnstile. Both or neither; the check is off when unset. The site key is public
    /// (the browser needs it); the secret key stays on the server.
    pub turnstile_site_key: Option<String>,
    pub turnstile_secret_key: Option<String>,
    /// Where uploaded images are stored (local disk). Must be on a persistent volume.
    pub media_dir: String,
    /// Largest accepted upload, in bytes.
    pub media_max_bytes: u64,
    /// Largest accepted width or height of an uploaded image, in pixels (guards against decompression bombs).
    pub media_max_side: u32,
    /// Square sizes (pixels) generated for every image, ascending. Requests are served the smallest one that fits.
    pub media_sizes: Vec<u32>,
    /// How often the worker rebuilds the home page lists, in seconds.
    pub home_refresh_secs: u64,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("invalid configuration:\n  - {}", .0.join("\n  - "))]
pub struct ConfigError(pub Vec<String>);

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// All problems are collected and reported together so an operator can fix them in one pass.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let mut errs = Vec::new();
        let get = |k: &str| get(k).filter(|v| !v.trim().is_empty());

        let database_url = match get("LYRICS_DATABASE_URL") {
            None => {
                errs.push("LYRICS_DATABASE_URL is required".into());
                String::new()
            }
            Some(raw) => {
                match Url::parse(&raw) {
                    Ok(u) if matches!(u.scheme(), "postgres" | "postgresql") => {
                        let db = u.path().trim_start_matches('/');
                        // Guard: this host also serves other projects' databases.
                        if !db.starts_with("lyrics_") {
                            errs.push(format!(
                                "LYRICS_DATABASE_URL must name a database starting with 'lyrics_' (got '{db}')"
                            ));
                        }
                    }
                    Ok(_) => errs.push("LYRICS_DATABASE_URL must use the postgres:// scheme".into()),
                    Err(e) => errs.push(format!(
                        "LYRICS_DATABASE_URL is not a valid URL ({e}); percent-encode special characters in the password"
                    )),
                }
                raw
            }
        };

        let bind_addr = parse_or(&mut errs, get("LYRICS_BIND_ADDR"), "LYRICS_BIND_ADDR", "127.0.0.1:8787")
            .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 8787)));

        let app_base_url = match get("LYRICS_APP_BASE_URL").map(|s| Url::parse(&s)) {
            None => {
                errs.push("LYRICS_APP_BASE_URL is required".into());
                None
            }
            Some(Ok(u)) if matches!(u.scheme(), "http" | "https") => Some(u),
            Some(_) => {
                errs.push("LYRICS_APP_BASE_URL must be an absolute http(s) URL".into());
                None
            }
        };

        let session_ttl_hours: i64 = parse_or(
            &mut errs,
            get("LYRICS_SESSION_TTL_HOURS"),
            "LYRICS_SESSION_TTL_HOURS",
            "336",
        )
        .unwrap_or(0);
        if !(1..=8760).contains(&session_ttl_hours) {
            errs.push("LYRICS_SESSION_TTL_HOURS must be between 1 and 8760".into());
        }
        let cookie_secure =
            parse_or(&mut errs, get("LYRICS_COOKIE_SECURE"), "LYRICS_COOKIE_SECURE", "true").unwrap_or(true);
        let db_max_connections: u32 = parse_or(
            &mut errs,
            get("LYRICS_DB_MAX_CONNECTIONS"),
            "LYRICS_DB_MAX_CONNECTIONS",
            "10",
        )
        .unwrap_or(0);
        if db_max_connections == 0 {
            errs.push("LYRICS_DB_MAX_CONNECTIONS must be at least 1".into());
        }
        let mut within = |key: &str, default: &str, range: std::ops::RangeInclusive<u64>| -> u64 {
            let value: Option<u64> = parse_or(&mut errs, get(key), key, default);
            if value.is_some_and(|v| !range.contains(&v)) {
                errs.push(format!("{key} must be between {} and {}", range.start(), range.end()));
            }
            value.unwrap_or(*range.start())
        };
        let worker_db_max_connections = within("LYRICS_WORKER_DB_MAX_CONNECTIONS", "2", 1..=100) as u32;
        let db_min_connections = within("LYRICS_DB_MIN_CONNECTIONS", "1", 0..=1000) as u32;
        let db_acquire_timeout_secs = within("LYRICS_DB_ACQUIRE_TIMEOUT_SECS", "5", 1..=60);
        let db_idle_timeout_secs = within("LYRICS_DB_IDLE_TIMEOUT_SECS", "600", 10..=86_400);
        let db_max_lifetime_secs = within("LYRICS_DB_MAX_LIFETIME_SECS", "1800", 30..=86_400);
        if db_max_connections > 0 && db_min_connections > db_max_connections {
            errs.push("LYRICS_DB_MIN_CONNECTIONS must not exceed LYRICS_DB_MAX_CONNECTIONS".into());
        }

        let search_rate_per_min: u32 = parse_or(
            &mut errs,
            get("LYRICS_SEARCH_RATE_PER_MIN"),
            "LYRICS_SEARCH_RATE_PER_MIN",
            "120",
        )
        .unwrap_or(0);
        if search_rate_per_min == 0 {
            errs.push("LYRICS_SEARCH_RATE_PER_MIN must be at least 1".into());
        }

        let auth_rate_per_min: u32 = parse_or(
            &mut errs,
            get("LYRICS_AUTH_RATE_PER_MIN"),
            "LYRICS_AUTH_RATE_PER_MIN",
            "20",
        )
        .unwrap_or(0);
        if auth_rate_per_min == 0 {
            errs.push("LYRICS_AUTH_RATE_PER_MIN must be at least 1".into());
        }
        let metrics_token = get("LYRICS_METRICS_TOKEN").filter(|t| !t.is_empty());
        if metrics_token.as_ref().is_some_and(|t| t.len() < 16) {
            errs.push("LYRICS_METRICS_TOKEN must be at least 16 characters".into());
        }

        let smtp_url = get("LYRICS_SMTP_URL").filter(|v| !v.is_empty());
        let mail_from = get("LYRICS_MAIL_FROM").filter(|v| !v.is_empty());
        match (&smtp_url, &mail_from) {
            (Some(u), Some(_)) if !(u.starts_with("smtp://") || u.starts_with("smtps://")) => {
                errs.push("LYRICS_SMTP_URL must start with smtp:// or smtps://".into());
            }
            (Some(_), None) | (None, Some(_)) => {
                errs.push("LYRICS_SMTP_URL and LYRICS_MAIL_FROM must be set together".into());
            }
            _ => {}
        }

        let revalidate_url = get("LYRICS_REVALIDATE_URL");
        let revalidate_secret = get("LYRICS_REVALIDATE_SECRET");
        match (&revalidate_url, &revalidate_secret) {
            (None, None) => {}
            (Some(u), Some(sec)) => {
                if !u.starts_with("http://") {
                    errs.push("LYRICS_REVALIDATE_URL must be an http:// URL on the internal network".into());
                }
                if sec.len() < 16 {
                    errs.push("LYRICS_REVALIDATE_SECRET must be at least 16 characters".into());
                }
            }
            _ => errs.push("LYRICS_REVALIDATE_URL and LYRICS_REVALIDATE_SECRET must be set together".into()),
        }

        let admin_email = get("LYRICS_ADMIN_EMAIL").filter(|v| !v.trim().is_empty());
        let admin_password = get("LYRICS_ADMIN_PASSWORD").filter(|v| !v.is_empty());
        if admin_email.is_some() != admin_password.is_some() {
            errs.push("LYRICS_ADMIN_EMAIL and LYRICS_ADMIN_PASSWORD must be set together".into());
        }
        let admin_display_name = get("LYRICS_ADMIN_NAME")
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "Administrator".into());
        let google_client_id = get("LYRICS_GOOGLE_CLIENT_ID").filter(|v| !v.trim().is_empty());
        let google_client_secret = get("LYRICS_GOOGLE_CLIENT_SECRET").filter(|v| !v.trim().is_empty());
        if google_client_id.is_some() != google_client_secret.is_some() {
            errs.push("LYRICS_GOOGLE_CLIENT_ID and LYRICS_GOOGLE_CLIENT_SECRET must be set together".into());
        }
        let turnstile_site_key = get("LYRICS_TURNSTILE_SITE_KEY").filter(|v| !v.trim().is_empty());
        let turnstile_secret_key = get("LYRICS_TURNSTILE_SECRET_KEY").filter(|v| !v.trim().is_empty());
        if turnstile_site_key.is_some() != turnstile_secret_key.is_some() {
            errs.push("LYRICS_TURNSTILE_SITE_KEY and LYRICS_TURNSTILE_SECRET_KEY must be set together".into());
        }

        let media_dir = get("LYRICS_MEDIA_DIR").unwrap_or_else(|| "./media-data".into());
        let media_max_bytes: u64 = parse_or(
            &mut errs,
            get("LYRICS_MEDIA_MAX_BYTES"),
            "LYRICS_MEDIA_MAX_BYTES",
            "5242880",
        )
        .unwrap_or(0);
        if !(10_240..=50 * 1024 * 1024).contains(&media_max_bytes) {
            errs.push("LYRICS_MEDIA_MAX_BYTES must be between 10240 (10 KB) and 52428800 (50 MB)".into());
        }
        let media_max_side: u32 =
            parse_or(&mut errs, get("LYRICS_MEDIA_MAX_SIDE"), "LYRICS_MEDIA_MAX_SIDE", "8000").unwrap_or(0);
        if !(64..=20_000).contains(&media_max_side) {
            errs.push("LYRICS_MEDIA_MAX_SIDE must be between 64 and 20000".into());
        }
        let home_refresh_secs: u64 = parse_or(
            &mut errs,
            get("LYRICS_HOME_REFRESH_SECS"),
            "LYRICS_HOME_REFRESH_SECS",
            "3600",
        )
        .unwrap_or(0);
        if !(60..=86_400).contains(&home_refresh_secs) {
            errs.push("LYRICS_HOME_REFRESH_SECS must be between 60 and 86400".into());
        }
        let media_sizes = parse_sizes(&mut errs, get("LYRICS_MEDIA_SIZES").as_deref().unwrap_or("96,240,640"));

        if !errs.is_empty() {
            return Err(ConfigError(errs));
        }
        Ok(Self {
            database_url,
            bind_addr,
            app_base_url: app_base_url.expect("checked above"),
            session_ttl_hours,
            cookie_secure,
            db_max_connections,
            worker_db_max_connections,
            db_min_connections,
            db_acquire_timeout_secs,
            db_idle_timeout_secs,
            db_max_lifetime_secs,
            dev_mailbox_dir: get("LYRICS_DEV_MAILBOX_DIR"),
            search_rate_per_min,
            auth_rate_per_min,
            metrics_token,
            smtp_url,
            mail_from,
            revalidate_url,
            revalidate_secret,
            admin_email,
            admin_password,
            admin_display_name,
            google_client_id,
            google_client_secret,
            turnstile_site_key,
            turnstile_secret_key,
            media_dir,
            media_max_bytes,
            media_max_side,
            media_sizes,
            home_refresh_secs,
        })
    }
}

fn parse_sizes(errs: &mut Vec<String>, raw: &str) -> Vec<u32> {
    let parsed: Result<Vec<u32>, _> = raw.split(',').map(|p| p.trim().parse::<u32>()).collect();
    match parsed {
        Ok(mut v) if !v.is_empty() && v.len() <= 8 && v.iter().all(|s| (16..=4096).contains(s)) => {
            v.sort_unstable();
            v.dedup();
            v
        }
        _ => {
            errs.push(format!(
                "LYRICS_MEDIA_SIZES must be 1-8 comma-separated pixel sizes between 16 and 4096 (got '{raw}')"
            ));
            Vec::new()
        }
    }
}

fn parse_or<T: std::str::FromStr>(
    errs: &mut Vec<String>,
    value: Option<String>,
    key: &str,
    default: &str,
) -> Option<T> {
    let raw = value.unwrap_or_else(|| default.to_owned());
    let parsed = raw.trim().parse().ok();
    if parsed.is_none() {
        errs.push(format!("{key} has an invalid value '{raw}'"));
    }
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Config::from_lookup(|k| m.get(k).cloned())
    }

    const OK: &[(&str, &str)] = &[
        ("LYRICS_DATABASE_URL", "postgres://u:p%40ss@localhost:5432/lyrics_dev"),
        ("LYRICS_APP_BASE_URL", "http://localhost:3000"),
    ];

    #[test]
    fn minimal_valid_config_uses_secure_defaults() {
        let c = cfg(OK).unwrap();
        assert_eq!(c.bind_addr.to_string(), "127.0.0.1:8787");
        assert_eq!(c.session_ttl_hours, 336);
        assert!(c.cookie_secure);
    }

    #[test]
    fn media_defaults_and_validation() {
        let c = cfg(OK).unwrap();
        assert_eq!(c.media_max_bytes, 5 * 1024 * 1024);
        assert_eq!(c.media_sizes, vec![96, 240, 640]);
        let mut bad = OK.to_vec();
        bad.extend([("LYRICS_MEDIA_SIZES", "640, 96,96"), ("LYRICS_MEDIA_MAX_BYTES", "10")]);
        let ConfigError(errs) = cfg(&bad).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("LYRICS_MEDIA_MAX_BYTES")));
        assert!(
            !errs.iter().any(|e| e.contains("LYRICS_MEDIA_SIZES")),
            "unsorted/duplicate sizes are tidied: {errs:?}"
        );
    }

    #[test]
    fn missing_required_values_are_all_reported() {
        let ConfigError(errs) = cfg(&[]).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("LYRICS_DATABASE_URL is required")));
        assert!(errs.iter().any(|e| e.contains("LYRICS_APP_BASE_URL is required")));
    }

    #[test]
    fn refuses_foreign_database() {
        let ConfigError(errs) = cfg(&[
            ("LYRICS_DATABASE_URL", "postgres://u:p@localhost/erp_dev"),
            ("LYRICS_APP_BASE_URL", "http://localhost:3000"),
        ])
        .unwrap_err();
        assert!(errs[0].contains("'lyrics_'"), "{errs:?}");
    }

    #[test]
    fn rejects_malformed_values() {
        let mut pairs = OK.to_vec();
        pairs.extend([
            ("LYRICS_BIND_ADDR", "not-an-addr"),
            ("LYRICS_SESSION_TTL_HOURS", "0"),
            ("LYRICS_COOKIE_SECURE", "maybe"),
            ("LYRICS_DB_MAX_CONNECTIONS", "0"),
        ]);
        let ConfigError(errs) = cfg(&pairs).unwrap_err();
        assert_eq!(errs.len(), 4, "{errs:?}");
    }

    #[test]
    fn pool_settings_have_defaults_and_limits() {
        let c = cfg(OK).unwrap();
        assert_eq!(
            (c.db_max_connections, c.worker_db_max_connections, c.db_min_connections),
            (10, 2, 1)
        );
        assert_eq!(
            (
                c.db_acquire_timeout_secs,
                c.db_idle_timeout_secs,
                c.db_max_lifetime_secs
            ),
            (5, 600, 1800)
        );
        let mut bad = OK.to_vec();
        bad.extend([
            ("LYRICS_DB_MIN_CONNECTIONS", "11"),
            ("LYRICS_DB_ACQUIRE_TIMEOUT_SECS", "0"),
            ("LYRICS_DB_MAX_LIFETIME_SECS", "soon"),
            ("LYRICS_WORKER_DB_MAX_CONNECTIONS", "0"),
        ]);
        let ConfigError(errs) = cfg(&bad).unwrap_err();
        assert_eq!(errs.len(), 4, "{errs:?}");
    }

    #[test]
    fn rejects_non_http_base_url_and_non_postgres_scheme() {
        let ConfigError(errs) = cfg(&[
            ("LYRICS_DATABASE_URL", "mysql://localhost/lyrics_dev"),
            ("LYRICS_APP_BASE_URL", "ftp://x"),
        ])
        .unwrap_err();
        assert_eq!(errs.len(), 2, "{errs:?}");
    }

    #[test]
    fn admin_and_google_settings_must_be_complete_pairs() {
        let mut base = vec![
            ("LYRICS_DATABASE_URL", "postgres://u:p@localhost/lyrics_dev"),
            ("LYRICS_APP_BASE_URL", "http://localhost:3000"),
        ];
        assert!(cfg(&base).unwrap().admin_email.is_none());
        base.push(("LYRICS_ADMIN_EMAIL", "a@b.co"));
        assert!(cfg(&base)
            .unwrap_err()
            .0
            .iter()
            .any(|e| e.contains("LYRICS_ADMIN_EMAIL and LYRICS_ADMIN_PASSWORD")));
        base.push(("LYRICS_ADMIN_PASSWORD", "x"));
        assert_eq!(cfg(&base).unwrap().admin_display_name, "Administrator");
        base.push(("LYRICS_GOOGLE_CLIENT_ID", "id"));
        assert!(cfg(&base)
            .unwrap_err()
            .0
            .iter()
            .any(|e| e.contains("LYRICS_GOOGLE_CLIENT_ID and")));
        base.push(("LYRICS_GOOGLE_CLIENT_SECRET", "s"));
        assert!(cfg(&base).unwrap().google_client_id.is_some());
    }

    #[test]
    fn turnstile_keys_must_be_a_pair() {
        let mut base = vec![
            ("LYRICS_DATABASE_URL", "postgres://u:p@localhost/lyrics_dev"),
            ("LYRICS_APP_BASE_URL", "http://localhost:3000"),
        ];
        assert!(cfg(&base).unwrap().turnstile_site_key.is_none());
        base.push(("LYRICS_TURNSTILE_SITE_KEY", "site"));
        assert!(cfg(&base)
            .unwrap_err()
            .0
            .iter()
            .any(|e| e.contains("LYRICS_TURNSTILE_SITE_KEY and")));
        base.push(("LYRICS_TURNSTILE_SECRET_KEY", "secret"));
        assert!(cfg(&base).unwrap().turnstile_secret_key.is_some());
    }
}
