//! Optional "new version available" notice. OFF by default (`updates.check_enabled`).
//!
//! The second (and last) network use of Cloakpad besides `install.rs`. It never downloads or runs anything: it only
//! asks GitHub which release is the newest and, if it is newer than the running version, the UI offers a button that
//! opens the release page in the browser. Nothing about the user is sent: no identifier, no version, a generic
//! `User-Agent: Cloakpad`, no cookies. Same hardened mechanism as `install.rs`: `curl.exe` from System32, one exact
//! allow-listed URL, https only, no redirects, short timeout, size cap, defensive parsing.
//!
//! Release tags are strict `vX.Y.Z`; anything else (`v1.0.0-rc1`, `nightly`, garbage) is ignored, as are drafts.
//! Pre-releases are considered (the project may publish only pre-releases while it is 0.x) and flagged.
use crate::settings::UpdateSettings;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// The only URL asked (exact match). The release page opened by the button is built from a validated tag.
pub const RELEASES_URL: &str = "https://api.github.com/repos/Braveras/cloakpad/releases";
const RELEASE_PAGE_PREFIX: &str = "https://github.com/Braveras/cloakpad/releases/tag/";
pub const MAX_BYTES: u64 = 4 << 20;
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// Minimum time between two automatic checks.
pub const INTERVAL_SECS: u64 = 24 * 3600;
const MAX_ITEMS: usize = 100;

// ───────────────────────── versions ─────────────────────────

/// `major.minor.patch`; the derived order is the semver order for plain versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{}.{}.{}", self.0, self.1, self.2) }
}

fn parse_triplet(s: &str) -> Option<Version> {
    let mut it = s.split('.');
    let mut n = || { let p = it.next()?; (!p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse::<u32>().ok()).flatten() };
    let v = Version(n()?, n()?, n()?);
    it.next().is_none().then_some(v)
}

/// A release tag: exactly `vX.Y.Z`.
pub fn parse_tag(tag: &str) -> Option<Version> { parse_triplet(tag.strip_prefix('v')?) }
/// A bare version (`X.Y.Z`), as stored in settings and in `CARGO_PKG_VERSION`.
pub fn parse_version(s: &str) -> Option<Version> { parse_triplet(s) }

/// Release page for a version. Built here from a validated tag, never taken from the API response.
pub fn release_page(v: Version) -> String { format!("{RELEASE_PAGE_PREFIX}v{v}") }

/// May the UI open this URL? Only a release page of the official repository with a strict tag.
pub fn is_release_page(url: &str) -> bool { url.strip_prefix(RELEASE_PAGE_PREFIX).is_some_and(|t| parse_tag(t).is_some()) }

// ───────────────────────── errors ─────────────────────────

/// Failure reason; `code()` is stable (UI and CLI) and `detail()` is for diagnostics only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    Unsupported,
    Network(String),
    Timeout,
    TooBig,
    Parse(String),
}

impl UpdateError {
    pub fn code(&self) -> &'static str {
        match self { Self::Unsupported => "unsupported", Self::Network(_) => "network", Self::Timeout => "timeout", Self::TooBig => "too_big", Self::Parse(_) => "parse" }
    }
    pub fn detail(&self) -> String {
        match self { Self::Network(s) | Self::Parse(s) => s.clone(), _ => String::new() }
    }
}

// ───────────────────────── parsing ─────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Latest {
    pub version: Version,
    pub prerelease: bool,
}

/// Highest `vX.Y.Z` among the non-draft releases of the API payload. `Ok(None)` if there is none. Items that are not
/// objects, lack a string `tag_name` or have another tag shape are skipped; a payload that is not a JSON array is an error.
pub fn newest(json: &[u8]) -> Result<Option<Latest>, UpdateError> {
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|e| UpdateError::Parse(format!("invalid JSON: {e}")))?;
    let items = v.as_array().ok_or_else(|| UpdateError::Parse("the response is not a list".into()))?;
    let mut best: Option<Latest> = None;
    for it in items.iter().take(MAX_ITEMS) {
        if it.get("draft").and_then(|d| d.as_bool()).unwrap_or(false) { continue; }
        let Some(version) = it.get("tag_name").and_then(|t| t.as_str()).and_then(parse_tag) else { continue };
        let prerelease = it.get("prerelease").and_then(|d| d.as_bool()).unwrap_or(false);
        if best.as_ref().is_none_or(|b| version > b.version) { best = Some(Latest { version, prerelease }); }
    }
    Ok(best)
}

/// Result of one check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub current: String,
    /// Newest published version (bare `X.Y.Z`), if any release was found.
    pub latest: Option<String>,
    pub prerelease: bool,
    pub update_available: bool,
    /// Release page of `latest` (only when an update is available).
    pub url: Option<String>,
}

pub trait Fetch {
    /// The body of [`RELEASES_URL`] (at most [`MAX_BYTES`]).
    fn releases(&self) -> Result<Vec<u8>, UpdateError>;
}

/// Asks the fetcher and compares with `current` (a bare version; an unparsable one never reports an update).
pub fn check(f: &dyn Fetch, current: &str) -> Result<Report, UpdateError> {
    let latest = newest(&f.releases()?)?;
    let cur = parse_version(current);
    let newer = matches!((&latest, cur), (Some(l), Some(c)) if l.version > c);
    Ok(Report {
        current: current.to_string(),
        latest: latest.as_ref().map(|l| l.version.to_string()),
        prerelease: latest.as_ref().is_some_and(|l| l.prerelease),
        update_available: newer,
        url: latest.as_ref().filter(|_| newer).map(|l| release_page(l.version)),
    })
}

// ───────────────────────── persisted state ─────────────────────────

/// Is an automatic check due? Only when enabled and the last attempt is 24 h old (or never, or in the future
/// because the clock moved).
pub fn due(s: &UpdateSettings, now: u64) -> bool {
    s.check_enabled && (s.last_check == 0 || now < s.last_check || now - s.last_check >= INTERVAL_SECS)
}

/// Stores the outcome of a check. The attempt time is recorded even when it failed (at most one request per 24 h
/// automatically); a failure keeps what was known before.
pub fn record(s: &mut UpdateSettings, now: u64, r: &Result<Report, UpdateError>) {
    s.last_check = now;
    if let Ok(rep) = r {
        s.latest = rep.latest.clone().unwrap_or_default();
        s.latest_prerelease = rep.prerelease;
    }
}

/// What the banner shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub version: String,
    pub prerelease: bool,
    pub url: String,
}

/// The pending notice: a stored version newer than the running one that the user has not dismissed.
pub fn notice(s: &UpdateSettings, current: &str) -> Option<Notice> {
    if !s.check_enabled { return None; }
    let (l, c) = (parse_version(&s.latest)?, parse_version(current)?);
    (l > c && s.dismissed != s.latest).then(|| Notice { version: l.to_string(), prerelease: s.latest_prerelease, url: release_page(l) })
}

/// Seconds since the Unix epoch (0 if the clock is broken).
pub fn now_secs() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

// ───────────────────────── real fetcher ─────────────────────────

/// `curl.exe` from System32. In debug builds only, `CLOAKPAD_UPDATE_URL` may point to a loopback `http://` server
/// (for tests); release builds ignore it and ask [`RELEASES_URL`] only.
pub struct System;

fn test_override() -> Option<String> {
    if !cfg!(debug_assertions) { return None; }
    let u = std::env::var("CLOAKPAD_UPDATE_URL").ok()?;
    let rest = u.strip_prefix("http://")?;
    let host = rest.split(['/', ':']).next()?;
    (matches!(host, "127.0.0.1" | "localhost") && !u.chars().any(|c| c.is_whitespace() || c.is_control())).then_some(u)
}

impl Fetch for System {
    fn releases(&self) -> Result<Vec<u8>, UpdateError> {
        if !cfg!(windows) { return Err(UpdateError::Unsupported); }
        let over = test_override();
        let url = over.clone().unwrap_or_else(|| RELEASES_URL.to_string());
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let tmp: PathBuf = std::env::temp_dir().join(format!("cloakpad-update-{}-{n}.json", std::process::id()));
        let r = Self::run_curl(&url, &tmp, over.is_some());
        let body = r.and_then(|()| {
            use std::io::Read;
            let mut buf = Vec::new();
            std::fs::File::open(&tmp).and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut buf)).map_err(|e| UpdateError::Network(e.to_string()))?;
            if buf.len() as u64 > MAX_BYTES { Err(UpdateError::TooBig) } else { Ok(buf) }
        });
        let _ = std::fs::remove_file(&tmp);
        body
    }
}

impl System {
    /// One `curl.exe` request, redirects NOT followed. Returns (HTTP status, redirect target).
    pub(crate) fn curl_once_pub(url: &str, dest: &std::path::Path, max_bytes: u64, timeout: Duration, plain_http: bool) -> Result<(u32, String), UpdateError> { Self::curl_once(url, dest, max_bytes, timeout, plain_http) }
    fn curl_once(url: &str, dest: &std::path::Path, max_bytes: u64, timeout: Duration, plain_http: bool) -> Result<(u32, String), UpdateError> {
        let proto = if plain_http { "=http,https" } else { "=https" };
        let child = crate::install::quiet(Command::new(crate::install::sys32("curl.exe"))
            // `-q` first: ignore any curlrc. No cookies are sent or stored; redirects are not followed.
            .args(["-q", "--silent", "--show-error", "--proto", proto, "--proto-redir", "=https", "--tlsv1.2", "--max-redirs", "0",
                   "--connect-timeout", "8", "--max-time", &timeout.as_secs().to_string(), "--max-filesize", &max_bytes.to_string(),
                   "-H", "User-Agent: Cloakpad", "-H", "Accept: application/vnd.github+json, application/octet-stream", "-o"])
            .arg(dest)
            .args(["-w", "%{http_code}|%{redirect_url}", "--"])
            .arg(url)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))
            .spawn().map_err(|e| UpdateError::Network(format!("could not launch curl.exe:{e}")))?;
        let (code, out, err) = crate::install::wait_limited(child, timeout + Duration::from_secs(10)).map_err(|e| match e {
            crate::install::InstallError::Timeout => UpdateError::Timeout,
            other => UpdateError::Network(other.detail()),
        })?;
        match code {
            0 => {}
            28 => return Err(UpdateError::Timeout),
            63 => return Err(UpdateError::TooBig),
            c => return Err(UpdateError::Network(format!("curl {c}: {}", err.lines().next().unwrap_or("")))),
        }
        let (http, redirect) = out.trim().split_once('|').unwrap_or((out.trim(), ""));
        Ok((http.parse().unwrap_or(0), redirect.to_string()))
    }

    fn run_curl(url: &str, dest: &std::path::Path, plain_http: bool) -> Result<(), UpdateError> {
        match Self::curl_once(url, dest, MAX_BYTES, TIMEOUT, plain_http)? {
            (200, _) => Ok(()),
            (h, _) => Err(UpdateError::Network(format!("HTTP {h}"))),
        }
    }
}

/// Convenience for the app and the CLI: a real check of the running version.
pub fn check_now() -> Result<Report, UpdateError> { check(&System, env!("CARGO_PKG_VERSION")) }

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
        {"tag_name":"v0.1.1","draft":false,"prerelease":true,"html_url":"https://evil.example/"},
        {"tag_name":"v0.10.0","draft":false,"prerelease":false},
        {"tag_name":"v0.9.0","draft":false,"prerelease":false},
        {"tag_name":"v9.9.9","draft":true,"prerelease":false},
        {"tag_name":"v1.0.0-rc1","draft":false,"prerelease":true},
        {"tag_name":"nightly"}, {"tag_name":7}, 42, null, "x", {"draft":false}
    ]"#;

    struct Fake(Result<Vec<u8>, UpdateError>);
    impl Fetch for Fake {
        fn releases(&self) -> Result<Vec<u8>, UpdateError> {
            match &self.0 { Ok(b) => Ok(b.clone()), Err(UpdateError::Timeout) => Err(UpdateError::Timeout), Err(_) => Err(UpdateError::Network("offline".into())) }
        }
    }

    #[test]
    fn tags_and_versions() {
        assert_eq!(parse_tag("v0.1.1"), Some(Version(0, 1, 1)));
        assert_eq!(parse_version("0.10.0"), Some(Version(0, 10, 0)));
        for bad in ["", "v", "0.1.1", "v1", "v1.2", "v1.2.3.4", "v1.2.x", "v1.2.3-rc1", "v1.2.3+b", "v-1.2.3", "v1..3", "V1.2.3", " v1.2.3", "v1.2.3\n", "v9999999.0.0", "v+1.2.3"] {
            assert_eq!(parse_tag(bad), None, "{bad:?}");
        }
        assert!(parse_tag("v0.10.0") > parse_tag("v0.9.0"), "numeric, not lexical");
        assert!(parse_tag("v0.1.1") > parse_tag("v0.1.0"));
        assert!(parse_tag("v1.0.0") > parse_tag("v0.99.99"));
        assert_eq!(release_page(Version(0, 2, 0)), "https://github.com/Braveras/cloakpad/releases/tag/v0.2.0");
    }

    #[test]
    fn release_page_is_closed() {
        assert!(is_release_page("https://github.com/Braveras/cloakpad/releases/tag/v0.2.0"));
        for bad in ["", "https://github.com/Braveras/cloakpad/releases/tag/", "https://github.com/Braveras/cloakpad/releases/tag/v0.2.0?x=1",
                    "https://github.com/Braveras/cloakpad/releases/tag/v0.2.0/../../x", "https://github.com/Braveras/cloakpad/releases/tag/main",
                    "https://github.com/other/cloakpad/releases/tag/v0.2.0", "http://github.com/Braveras/cloakpad/releases/tag/v0.2.0"] {
            assert!(!is_release_page(bad), "{bad}");
        }
        assert!(crate::launch::url_allowed("https://github.com/Braveras/cloakpad/releases/tag/v1.2.3"));
        assert!(!crate::launch::url_allowed("https://github.com/Braveras/cloakpad/releases/tag/evil"));
    }

    #[test]
    fn picks_the_highest_tag_ignoring_drafts_and_garbage() {
        let l = newest(SAMPLE.as_bytes()).unwrap().unwrap();
        assert_eq!(l, Latest { version: Version(0, 10, 0), prerelease: false });
        // pre-releases count and are flagged
        let l = newest(br#"[{"tag_name":"v0.2.0","prerelease":true},{"tag_name":"v0.1.1"}]"#).unwrap().unwrap();
        assert_eq!(l, Latest { version: Version(0, 2, 0), prerelease: true });
        assert_eq!(newest(b"[]").unwrap(), None);
        assert_eq!(newest(br#"[{"tag_name":"v1.0.0","draft":true}]"#).unwrap(), None);
        for bad in [&b""[..], b"not json", b"{}", b"null", b"\xff\xfe", br#"{"tag_name":"v1.0.0"}"#] {
            assert!(matches!(newest(bad), Err(UpdateError::Parse(_))), "{:?}", String::from_utf8_lossy(bad));
        }
        // a huge list is bounded
        let big = format!("[{}]", vec![r#"{"tag_name":"v0.0.1"}"#; 5000].join(","));
        assert!(newest(big.as_bytes()).unwrap().is_some());
    }

    #[test]
    fn check_compares_with_the_running_version() {
        let f = Fake(Ok(SAMPLE.as_bytes().to_vec()));
        let r = check(&f, "0.9.0").unwrap();
        assert!(r.update_available);
        assert_eq!((r.latest.as_deref(), r.url.as_deref()), (Some("0.10.0"), Some("https://github.com/Braveras/cloakpad/releases/tag/v0.10.0")));
        let r = check(&f, "0.10.0").unwrap();
        assert!(!r.update_available && r.url.is_none() && r.latest.as_deref() == Some("0.10.0"));
        assert!(!check(&f, "1.0.0").unwrap().update_available);
        assert!(!check(&f, "garbage").unwrap().update_available);
        assert!(check(&Fake(Ok(br#"[{"tag_name":"v0.1.1","prerelease":true}]"#.to_vec())), "0.1.0").unwrap().prerelease);
        assert!(!check(&Fake(Ok(br#"[{"tag_name":"v0.1.1"}]"#.to_vec())), "0.1.1").unwrap().update_available);
        assert_eq!(check(&Fake(Err(UpdateError::Timeout)), "0.1.1"), Err(UpdateError::Timeout));
        assert_eq!(check(&Fake(Err(UpdateError::TooBig)), "0.1.1").unwrap_err().code(), "network"); // fake maps others to network
    }

    #[test]
    fn once_per_24_hours() {
        let mut s = UpdateSettings::default();
        assert!(!due(&s, 1_000_000), "off by default: never due");
        s.check_enabled = true;
        assert!(due(&s, 1_000_000), "never checked");
        record(&mut s, 1_000_000, &Err(UpdateError::Network("x".into())));
        assert_eq!(s.last_check, 1_000_000, "a failed attempt also counts");
        assert!(!due(&s, 1_000_000 + INTERVAL_SECS - 1));
        assert!(due(&s, 1_000_000 + INTERVAL_SECS));
        assert!(due(&s, 999_000), "clock went back");
        s.check_enabled = false;
        assert!(!due(&s, 1_000_000 + 10 * INTERVAL_SECS));
    }

    #[test]
    fn record_and_notice() {
        let mut s = UpdateSettings { check_enabled: true, ..Default::default() };
        assert_eq!(notice(&s, "0.1.1"), None);
        let rep = check(&Fake(Ok(SAMPLE.as_bytes().to_vec())), "0.1.1");
        record(&mut s, 5, &rep);
        assert_eq!(s.latest, "0.10.0");
        let n = notice(&s, "0.1.1").unwrap();
        assert_eq!((n.version.as_str(), n.url.as_str()), ("0.10.0", "https://github.com/Braveras/cloakpad/releases/tag/v0.10.0"));
        // already running that version, or dismissed, or the feature turned off: nothing
        assert_eq!(notice(&s, "0.10.0"), None);
        s.dismissed = "0.10.0".into();
        assert_eq!(notice(&s, "0.1.1"), None);
        // a newer release comes out later: the notice returns
        s.latest = "0.11.0".into();
        assert!(notice(&s, "0.1.1").is_some());
        s.check_enabled = false;
        assert_eq!(notice(&s, "0.1.1"), None);
        // a failure keeps the known state
        s.check_enabled = true;
        record(&mut s, 9, &Err(UpdateError::Timeout));
        assert_eq!((s.latest.as_str(), s.last_check), ("0.11.0", 9));
    }

    #[test]
    fn override_is_ignored_for_non_loopback() {
        // (only checks the parser: debug builds accept loopback http, never other hosts)
        std::env::set_var("CLOAKPAD_UPDATE_URL", "http://evil.example/x");
        assert_eq!(test_override(), None);
        std::env::set_var("CLOAKPAD_UPDATE_URL", "https://127.0.0.1/x");
        assert_eq!(test_override(), None);
        std::env::remove_var("CLOAKPAD_UPDATE_URL");
    }
}
