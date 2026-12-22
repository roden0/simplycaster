//! Signed session cookies (ADR-0009). The backoffice token and the Invitation tokens are typed or opened
//! once and exchanged for a cookie, so they no longer travel in the URLs that proxies log.
//! A cookie holds a JWT (HS256) whose subject says who it is: `account:<id>`, or `<room id>/<name>`.

use std::path::Path;

use axum::http::{HeaderMap, HeaderValue, header};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};

pub const ACCOUNT_COOKIE: &str = "sc_account";
/// `:` cannot appear in a Room id, so an Account's subject never reads as a Participant's.
pub const ACCOUNT_PREFIX: &str = "account:";
/// Signing in again is one touch, and every request checks that the Account still exists (ADR-0011).
pub const ACCOUNT_SECONDS: u64 = 7 * 24 * 3600;
/// A Room may span days; reopening the Invitation link renews it anyway.
pub const PARTICIPANT_SECONDS: u64 = 7 * 24 * 3600;
const KEY_FILE: &str = "session.key";

#[derive(Serialize, Deserialize)]
struct Claims {
    sub: String,
    exp: u64,
}

pub struct Keys {
    encoding: EncodingKey,
    decoding: DecodingKey,
}

/// A 256-bit secret kept in `data/<name>` (`0600`), created on first start.
pub fn secret_file(data: &Path, name: &str) -> std::io::Result<String> {
    let path = data.join(name);
    match std::fs::read_to_string(&path) {
        Ok(s) => Ok(s.trim().into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let s = format!("{}{}", crate::random_token(), crate::random_token());
            std::fs::write(&path, &s)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            }
            Ok(s)
        }
        Err(e) => Err(e),
    }
}

impl Keys {
    pub fn new(secret: &[u8]) -> Keys {
        Keys {
            encoding: EncodingKey::from_secret(secret).expect("the session secret is not empty"),
            decoding: DecodingKey::from_secret(secret).expect("the session secret is not empty"),
        }
    }

    /// The signing key in `data/session.key`, created on first start. Kept on disk so sessions
    /// survive a restart (ADR-0007); delete the file to sign everyone out. Never in a download.
    pub fn load_or_create(data: &Path) -> std::io::Result<Keys> {
        let secret = secret_file(data, KEY_FILE)?;
        if secret.is_empty() {
            let msg = format!("{KEY_FILE} is empty: delete it to create a new one (signs everyone out)");
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, msg));
        }
        Ok(Keys::new(secret.as_bytes()))
    }

    pub fn sign(&self, subject: &str, seconds: u64) -> String {
        let exp = (crate::now_ms() / 1000.0) as u64 + seconds;
        let claims = Claims {
            sub: subject.into(),
            exp,
        };
        jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &self.encoding).expect("HS256 always signs")
    }

    /// The subject of a valid, unexpired token signed with this key.
    pub fn verify(&self, token: &str) -> Option<String> {
        let validation = Validation::new(Algorithm::HS256);
        jsonwebtoken::decode::<Claims>(token, &self.decoding, &validation)
            .ok()
            .map(|d| d.claims.sub)
    }
}

/// The cookie of one Participant: one per Room and name, so two Invitations open in the same
/// browser (tabs while testing) do not overwrite each other.
pub fn participant_cookie(room: &str, name: &str) -> String {
    format!("sc_{room}.{name}")
}

/// `Set-Cookie` for a session. `Secure` is accepted on http://localhost too; recording needs a
/// secure context anyway. `SameSite=Strict` keeps other sites from sending it (no CSRF).
pub fn set_cookie(name: &str, value: &str, seconds: u64) -> HeaderValue {
    let cookie = format!("{name}={value}; Path=/; Max-Age={seconds}; HttpOnly; Secure; SameSite=Strict");
    HeaderValue::from_str(&cookie).expect("names and JWTs are header-safe")
}

/// The value of cookie `name` in the request, if sent.
pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

/// Compares secrets in time independent of where they differ.
pub fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_valid_only_with_its_key_and_before_it_expires() {
        let keys = Keys::new(b"one key");
        let token = keys.sign("r_2026-11-06/ana", 60);
        assert_eq!(keys.verify(&token).as_deref(), Some("r_2026-11-06/ana"));
        assert_eq!(Keys::new(b"another key").verify(&token), None);
        let tampered = format!("{}x", &token[..token.len() - 1]);
        assert_eq!(keys.verify(&tampered), None);
        let expired = jsonwebtoken::encode(
            &Header::new(Algorithm::HS256),
            &Claims {
                sub: "backoffice".into(),
                exp: 1,
            },
            &keys.encoding,
        )
        .unwrap();
        assert_eq!(keys.verify(&expired), None);
    }

    #[test]
    fn cookies_are_read_from_any_cookie_header() {
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, "a=1; sc_account=xyz".parse().unwrap());
        headers.append(header::COOKIE, "sc_r.ana=abc".parse().unwrap());
        assert_eq!(cookie(&headers, ACCOUNT_COOKIE), Some("xyz"));
        assert_eq!(cookie(&headers, &participant_cookie("r", "ana")), Some("abc"));
        assert_eq!(cookie(&headers, "sc_r.bea"), None);
    }

    #[test]
    fn secrets_compare_whole() {
        assert!(same_secret("abc", "abc"));
        assert!(!same_secret("abc", "abd"));
        assert!(!same_secret("abc", "abcd"));
    }

    #[test]
    fn the_key_is_kept_across_restarts() {
        let dir = std::env::temp_dir().join(crate::random_token());
        std::fs::create_dir_all(&dir).unwrap();
        let token = Keys::load_or_create(&dir).unwrap().sign("backoffice", 60);
        assert!(Keys::load_or_create(&dir).unwrap().verify(&token).is_some());
        std::fs::write(dir.join(KEY_FILE), "\n").unwrap();
        assert!(Keys::load_or_create(&dir).is_err(), "an empty key is refused, not used");
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn forged(keys: &Keys, alg: Algorithm, claims: serde_json::Value) -> String {
        jsonwebtoken::encode(&Header::new(alg), &claims, &keys.encoding).unwrap()
    }

    fn now_s() -> u64 {
        (crate::now_ms() / 1000.0) as u64
    }

    #[test]
    fn a_token_far_past_its_expiry_is_refused() {
        let keys = Keys::new(b"k");
        let old = forged(
            &keys,
            Algorithm::HS256,
            serde_json::json!({"sub": "x", "exp": now_s() - 3600}),
        );
        assert_eq!(keys.verify(&old), None);
    }

    #[test]
    fn a_token_valid_for_a_while_is_accepted_and_one_without_exp_is_refused() {
        let keys = Keys::new(b"k");
        let ahead = forged(
            &keys,
            Algorithm::HS256,
            serde_json::json!({"sub": "x", "exp": now_s() + 3600}),
        );
        assert_eq!(keys.verify(&ahead).as_deref(), Some("x"));
        let no_exp = forged(&keys, Algorithm::HS256, serde_json::json!({"sub": "x"}));
        assert_eq!(keys.verify(&no_exp), None);
        let no_sub = forged(&keys, Algorithm::HS256, serde_json::json!({"exp": now_s() + 60}));
        assert_eq!(keys.verify(&no_sub), None);
    }

    #[test]
    fn a_token_just_expired_is_still_accepted_within_the_default_leeway() {
        // Documents jsonwebtoken's default 60 s leeway: a cookie lives up to a minute past its exp.
        let keys = Keys::new(b"k");
        let t = forged(
            &keys,
            Algorithm::HS256,
            serde_json::json!({"sub": "x", "exp": now_s() - 30}),
        );
        assert_eq!(keys.verify(&t).as_deref(), Some("x"));
        let t = forged(
            &keys,
            Algorithm::HS256,
            serde_json::json!({"sub": "x", "exp": now_s() - 120}),
        );
        assert_eq!(keys.verify(&t), None);
    }

    #[test]
    fn a_token_signed_with_another_algorithm_is_refused() {
        let keys = Keys::new(b"k");
        let claims = serde_json::json!({"sub": "x", "exp": now_s() + 60});
        assert_eq!(keys.verify(&forged(&keys, Algorithm::HS384, claims.clone())), None);
        assert_eq!(keys.verify(&forged(&keys, Algorithm::HS512, claims)), None);
    }

    #[test]
    fn garbage_is_never_a_valid_token() {
        let keys = Keys::new(b"k");
        let good = keys.sign("x", 60);
        let (head, rest) = good.split_once('.').unwrap();
        let payload_swapped = format!("{head}.e30.{}", rest.rsplit_once('.').unwrap().1);
        let unsigned = format!("{}.", &good[..good.rfind('.').unwrap()]);
        for bad in [
            "",
            ".",
            "..",
            "a.b.c",
            "null",
            "Bearer x",
            &payload_swapped,
            &unsigned,
            "é.é.é",
        ] {
            assert_eq!(keys.verify(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_subject_round_trips_whatever_it_holds() {
        let keys = Keys::new(b"k");
        for sub in ["", "account:42", "r_2026-11-06/ana", "ñ \"quoted\" ✓"] {
            assert_eq!(keys.verify(&keys.sign(sub, 60)).as_deref(), Some(sub));
        }
    }

    #[test]
    fn a_secret_file_is_created_once_private_and_long_enough() {
        let dir = std::env::temp_dir().join(crate::random_token());
        std::fs::create_dir_all(&dir).unwrap();
        let first = secret_file(&dir, "s").unwrap();
        assert_eq!(first.len(), 64);
        assert_eq!(secret_file(&dir, "s").unwrap(), first);
        assert_ne!(secret_file(&dir, "other").unwrap(), first);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("s")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_secret_file_is_read_trimmed_and_a_missing_folder_is_an_error() {
        let dir = std::env::temp_dir().join(crate::random_token());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("s"), "  abc \r\n").unwrap();
        assert_eq!(secret_file(&dir, "s").unwrap(), "abc");
        assert!(secret_file(&dir.join("nope"), "s").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_blank_key_file_of_any_whitespace_is_refused() {
        let dir = std::env::temp_dir().join(crate::random_token());
        std::fs::create_dir_all(&dir).unwrap();
        for blank in ["", " ", "\t\r\n", "\u{a0}"] {
            std::fs::write(dir.join(KEY_FILE), blank).unwrap();
            let err = Keys::load_or_create(&dir).err();
            assert_eq!(
                err.map(|e| e.kind()),
                Some(std::io::ErrorKind::InvalidData),
                "{blank:?}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_key_with_a_trailing_newline_is_the_same_key() {
        let dir = std::env::temp_dir().join(crate::random_token());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(KEY_FILE), "secret").unwrap();
        let token = Keys::load_or_create(&dir).unwrap().sign("x", 60);
        std::fs::write(dir.join(KEY_FILE), "secret\n").unwrap();
        assert!(Keys::load_or_create(&dir).unwrap().verify(&token).is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn secrets_compare_edge_lengths_and_bytes() {
        assert!(same_secret("", ""));
        assert!(!same_secret("", "a"));
        assert!(!same_secret("a", ""));
        assert!(same_secret("ñ", "ñ"));
        assert!(!same_secret("ñ", "n\u{303}"));
        assert!(!same_secret("abc", "ABC"));
        assert!(!same_secret("\0", "\0\0"));
    }

    #[test]
    fn a_cookie_is_found_only_by_its_exact_name() {
        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            "sc_account2=no; xsc_account=no; sc_account=yes; sc_account=second"
                .parse()
                .unwrap(),
        );
        assert_eq!(cookie(&headers, "sc_account"), Some("yes"));
        let mut empty = HeaderMap::new();
        empty.append(header::COOKIE, "flag; sc_account=; =x; a=b=c".parse().unwrap());
        assert_eq!(cookie(&empty, "sc_account"), Some(""));
        assert_eq!(cookie(&empty, "a"), Some("b=c"));
        assert_eq!(cookie(&empty, "flag"), None);
        assert_eq!(cookie(&HeaderMap::new(), "sc_account"), None);
    }

    #[test]
    fn a_cookie_header_that_is_not_text_is_skipped_not_fatal() {
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, HeaderValue::from_bytes(b"sc_account=\xff\xfe").unwrap());
        headers.append(header::COOKIE, "sc_account=ok".parse().unwrap());
        assert_eq!(cookie(&headers, "sc_account"), Some("ok"));
    }

    #[test]
    fn the_session_cookie_is_locked_down() {
        let c = set_cookie("sc_x", "jwt", 60);
        let c = c.to_str().unwrap();
        for flag in [
            "sc_x=jwt",
            "Path=/",
            "Max-Age=60",
            "HttpOnly",
            "Secure",
            "SameSite=Strict",
        ] {
            assert!(c.contains(flag), "{c}");
        }
        assert_eq!(participant_cookie("r_2026-11-06", "ana"), "sc_r_2026-11-06.ana");
    }
}
