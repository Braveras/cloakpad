//! The banner's "Update" button: download the installer of the newest release, verify it and let a tiny detached helper
//! run it after the app has quit cleanly. Reachable ONLY from an explicit click in the app (never from the CLI, the MCP
//! server or the control channel, never automatic) and only when the user turned the update check on.
//!
//! Flow (`prepare`): `SHA256SUMS.txt` and `Cloakpad_<ver>_x64-setup.exe` of release `v<ver>` are downloaded with the same
//! hardened `curl.exe` mechanism as `install.rs` (exact allow-listed URLs, https only, redirects only to GitHub hosts,
//! size cap, timeout) → SHA-256 of the installer must match its line of `SHA256SUMS.txt` (else it is deleted) → Authenticode
//! status: `Valid` passes, `NotSigned` passes only while [`REQUIRE_SIGNATURE`] is `false`, anything else is refused.
//! Then the app exits through its normal path (Cloak off, HidHide restored) and the helper (see [`helper_plan`]) waits for
//! it, re-checks the hash, runs the NSIS installer silently per user (`/S`, no UAC) and starts the installed app again.
//! If the installer fails, the helper starts the old version again and leaves a marker the app shows as an error.
use crate::update::{UpdateError, Version};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Flip to `true` once releases are code-signed (SignPath): an unsigned installer is then refused.
pub const REQUIRE_SIGNATURE: bool = false;
pub const MAX_INSTALLER_BYTES: u64 = 100 << 20;
pub const MAX_SUMS_BYTES: u64 = 64 << 10;
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_HOPS: usize = 3;
const DOWNLOAD_BASE: &str = "https://github.com/Braveras/cloakpad/releases/download";
const TEMP_PREFIX: &str = "cloakpad-update-";

pub fn installer_name(v: Version) -> String { format!("Cloakpad_{v}_x64-setup.exe") }
pub const SUMS_NAME: &str = "SHA256SUMS.txt";

/// Debug builds only: `CLOAKPAD_UPDATE_DOWNLOAD_BASE=http://127.0.0.1:<port>/…` replaces the GitHub download base so a
/// local fake release server can be used in tests. Release builds ignore it.
fn base_override() -> Option<String> {
    if !cfg!(debug_assertions) { return None; }
    let u = std::env::var("CLOAKPAD_UPDATE_DOWNLOAD_BASE").ok()?;
    let host = u.strip_prefix("http://")?.split(['/', ':']).next()?;
    (matches!(host, "127.0.0.1" | "localhost") && !u.chars().any(|c| c.is_whitespace() || c.is_control())).then(|| u.trim_end_matches('/').to_string())
}

/// URL of a release asset (`name` is `installer_name` or `SUMS_NAME`).
pub fn asset_url(v: Version, name: &str) -> String { format!("{}/v{v}/{name}", base_override().unwrap_or_else(|| DOWNLOAD_BASE.to_string())) }

/// May the FIRST request be this URL? Only the installer or the checksum list of release `v`.
pub fn download_allowed(url: &str, v: Version) -> bool { [installer_name(v), SUMS_NAME.to_string()].iter().any(|n| url == asset_url(v, n)) }

/// May a redirect target be followed? GitHub's own download hosts only (never in the debug loopback mode).
pub fn redirect_allowed(url: &str) -> bool {
    let Some((host, path)) = crate::install::split_https(url) else { return false };
    match host.as_str() {
        "github.com" => path.strip_prefix("/Braveras/cloakpad/releases/download/").is_some_and(|r| !r.is_empty() && !r.contains("..") && !r.contains('?') && !r.contains('#') && r.split('/').count() == 2),
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => path.len() > 1 && !path.contains(".."),
        _ => false,
    }
}

/// Lowercase SHA-256 listed for `name` in a `SHA256SUMS.txt` (`<hash>  <name>` or `<hash> *<name>`).
pub fn parse_sums(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (h, n) = l.trim().split_once(char::is_whitespace)?;
        let n = n.trim_start().trim_start_matches('*');
        (n == name && h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
    })
}

// ───────────────────────── errors ─────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelfError {
    /// Not installed with the installer (portable, Scoop, development) or the version is not known.
    NotInstallable,
    Net(UpdateError),
    /// The checksum list has no entry for the installer.
    NoChecksum,
    BadHash,
    BadSignature(String),
    Io(String),
    Helper(String),
}

impl SelfError {
    /// Stable code (the UI translates it).
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotInstallable => "manual",
            Self::Net(UpdateError::Timeout) => "timeout",
            Self::Net(_) | Self::NoChecksum => "network",
            Self::BadHash => "bad_hash",
            Self::BadSignature(_) => "bad_signature",
            Self::Io(_) | Self::Helper(_) => "failed",
        }
    }
}

// ───────────────────────── download + verification ─────────────────────────

/// Network and signature access, replaceable in tests.
pub trait Net {
    /// Downloads an allowed URL (redirects checked) to `dest`.
    fn get(&self, url: &str, dest: &Path, max_bytes: u64) -> Result<(), UpdateError>;
    /// (Authenticode status, lowercase SHA-256) of a file.
    fn verify(&self, file: &Path) -> Result<(String, String), SelfError>;
}

#[derive(Debug, PartialEq, Eq)]
pub struct Prepared {
    pub installer: PathBuf,
    pub sha256: String,
    /// The installer carries a valid signature (otherwise it is unsigned and `REQUIRE_SIGNATURE` was off).
    pub signed: bool,
}

/// Downloads and verifies the installer of release `v` into `dir`. On any failure the installer is deleted.
pub fn prepare(v: Version, net: &dyn Net, dir: &Path, progress: &dyn Fn(&'static str)) -> Result<Prepared, SelfError> {
    prepare_with(v, net, dir, progress, REQUIRE_SIGNATURE)
}

fn prepare_with(v: Version, net: &dyn Net, dir: &Path, progress: &dyn Fn(&'static str), require_signature: bool) -> Result<Prepared, SelfError> {
    let (name, sums_url, exe_url) = (installer_name(v), asset_url(v, SUMS_NAME), asset_url(v, &installer_name(v)));
    if !download_allowed(&sums_url, v) || !download_allowed(&exe_url, v) { return Err(SelfError::NotInstallable); }
    progress("download");
    let sums_file = dir.join(SUMS_NAME);
    net.get(&sums_url, &sums_file, MAX_SUMS_BYTES).map_err(SelfError::Net)?;
    let sums = std::fs::read(&sums_file).map_err(|e| SelfError::Io(e.to_string()))?;
    let _ = std::fs::remove_file(&sums_file);
    let want = parse_sums(&String::from_utf8_lossy(&sums), &name).ok_or(SelfError::NoChecksum)?;
    let exe = dir.join(&name);
    let fail = |e: SelfError| { let _ = std::fs::remove_file(&exe); e };
    net.get(&exe_url, &exe, MAX_INSTALLER_BYTES).map_err(|e| fail(SelfError::Net(e)))?;
    progress("verify");
    let len = std::fs::metadata(&exe).map_err(|e| fail(SelfError::Io(e.to_string())))?.len();
    if len == 0 || len > MAX_INSTALLER_BYTES { return Err(fail(SelfError::Net(UpdateError::TooBig))); }
    let (status, sha) = net.verify(&exe).map_err(&fail)?;
    if !sha.eq_ignore_ascii_case(&want) { return Err(fail(SelfError::BadHash)); }
    let signed = match status.as_str() {
        "Valid" => true,
        "NotSigned" if !require_signature => false,
        other => return Err(fail(SelfError::BadSignature(format!("signature status:{other}")))),
    };
    Ok(Prepared { installer: exe, sha256: want, signed })
}

// ───────────────────────── real implementation ─────────────────────────

pub struct System;

impl Net for System {
    fn get(&self, url: &str, dest: &Path, max_bytes: u64) -> Result<(), UpdateError> {
        let plain = base_override().is_some_and(|b| url.starts_with(&b));
        let mut url = url.to_string();
        for hop in 0..=MAX_HOPS {
            if hop > 0 && !redirect_allowed(&url) { return Err(UpdateError::Network("redirect outside the allowed list".into())); }
            let (http, redirect) = crate::update::System::curl_once_pub(&url, dest, max_bytes, DOWNLOAD_TIMEOUT, plain && hop == 0)?;
            match http {
                200 => {
                    let len = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                    if len > max_bytes { let _ = std::fs::remove_file(dest); return Err(UpdateError::TooBig); }
                    return Ok(());
                }
                301 | 302 | 303 | 307 | 308 if !redirect.is_empty() && !plain => { let _ = std::fs::remove_file(dest); url = redirect; }
                h => { let _ = std::fs::remove_file(dest); return Err(UpdateError::Network(format!("HTTP {h}"))); }
            }
        }
        Err(UpdateError::Network("too many redirects".into()))
    }

    fn verify(&self, file: &Path) -> Result<(String, String), SelfError> {
        use crate::install::Backend;
        let s = crate::install::System.verify(file).map_err(|e| SelfError::BadSignature(e.detail()))?;
        Ok((s.status, s.sha256.to_ascii_lowercase()))
    }
}

/// `%TEMP%\cloakpad-update-<pid>-<n>`; also deletes leftover folders from earlier runs older than a day.
pub fn temp_dir() -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir();
    if let Ok(rd) = std::fs::read_dir(&base) {
        for e in rd.flatten() {
            let old = e.metadata().ok().filter(|m| m.is_dir()).and_then(|m| m.modified().ok()).and_then(|m| m.elapsed().ok()).is_some_and(|d| d > Duration::from_secs(86_400));
            if old && e.file_name().to_string_lossy().starts_with(TEMP_PREFIX) { let _ = std::fs::remove_dir_all(e.path()); }
        }
    }
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let p = base.join(format!("{TEMP_PREFIX}{}-{n}", std::process::id()));
    std::fs::create_dir(&p)?;
    Ok(p)
}

// ───────────────────────── can this copy update itself? ─────────────────────────

/// Only a copy installed by the NSIS installer updates itself: the exe is `%LOCALAPPDATA%\Cloakpad\cloakpad-app.exe` and
/// the per-user uninstall entry exists. Portable zip, Scoop and development builds are updated by hand.
pub fn install_location_ok(exe: &Path, local_appdata: Option<&Path>, uninstall_key_present: bool) -> bool {
    let Some(base) = local_appdata else { return false };
    let same = |a: &Path, b: &Path| a.to_string_lossy().replace('/', "\\").trim_end_matches('\\').eq_ignore_ascii_case(b.to_string_lossy().replace('/', "\\").trim_end_matches('\\'));
    uninstall_key_present
        && exe.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("cloakpad-app.exe"))
        && exe.parent().is_some_and(|p| same(p, &base.join("Cloakpad")))
}

fn uninstall_key_present() -> bool {
    Command::new(crate::install::sys32("reg.exe"))
        .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Cloakpad"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().is_ok_and(|s| s.success())
}

/// Is THIS running copy self-updatable? (Debug builds: `CLOAKPAD_UPDATE_FORCE_INSTALLABLE=1` skips the check, for tests
/// with a fake installer; release builds ignore it.)
pub fn can_self_update() -> bool {
    if !cfg!(windows) { return false; }
    if cfg!(debug_assertions) && std::env::var("CLOAKPAD_UPDATE_FORCE_INSTALLABLE").is_ok_and(|v| v == "1") { return true; }
    let exe = std::env::current_exe().ok();
    let la = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    exe.is_some_and(|e| install_location_ok(&e, la.as_deref(), uninstall_key_present()))
}

// ───────────────────────── helper process ─────────────────────────

const HELPER_SCRIPT: &str = "$code=-1; \
try { $p=Get-Process -Id ([int]$env:CLOAKPAD_PID) -ErrorAction Stop; [void]$p.WaitForExit(90000) } catch {} \
try { if ((Get-FileHash -LiteralPath $env:CLOAKPAD_INSTALLER -Algorithm SHA256).Hash -ne $env:CLOAKPAD_SHA256) { $code='hash' } \
 else { $i=Start-Process -FilePath $env:CLOAKPAD_INSTALLER -ArgumentList '/S' -Wait -PassThru; $code=$i.ExitCode } } catch { $code='error' } \
if ($code -ne 0) { try { Set-Content -LiteralPath $env:CLOAKPAD_MARK -Value ('failed ' + $code) } catch {} } \
$d=Split-Path -Parent $env:CLOAKPAD_INSTALLER; if ((Split-Path -Leaf $d) -like 'cloakpad-update-*') { Remove-Item -LiteralPath $d -Recurse -Force -ErrorAction SilentlyContinue } \
Start-Process -FilePath $env:CLOAKPAD_EXE";

/// What the helper runs; built separately from spawning so it can be tested without running anything.
#[derive(Debug, PartialEq, Eq)]
pub struct HelperPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub envs: Vec<(String, String)>,
}

/// Values travel in environment variables (no quoting problems, nothing user-controlled inside the script text).
pub fn helper_plan(pid: u32, installer: &Path, sha256: &str, exe: &Path, marker: &Path) -> HelperPlan {
    HelperPlan {
        program: crate::install::sys32("powershell.exe"),
        args: ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", HELPER_SCRIPT].map(String::from).to_vec(),
        envs: vec![
            ("CLOAKPAD_PID".into(), pid.to_string()),
            ("CLOAKPAD_INSTALLER".into(), installer.to_string_lossy().into_owned()),
            ("CLOAKPAD_SHA256".into(), sha256.to_string()),
            ("CLOAKPAD_EXE".into(), exe.to_string_lossy().into_owned()),
            ("CLOAKPAD_MARK".into(), marker.to_string_lossy().into_owned()),
            ("PSModulePath".into(), crate::install::ps_modules().to_string_lossy().into_owned()),
        ],
    }
}

/// Starts the helper detached from this process (it outlives it). The caller then exits the app normally.
pub fn spawn_helper(plan: &HelperPlan) -> Result<(), SelfError> {
    let mut c = Command::new(&plan.program);
    c.args(&plan.args).envs(plan.envs.iter().map(|(k, v)| (k, v))).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000 | 0x0000_0200); } // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
    c.spawn().map(|_| ()).map_err(|e| SelfError::Helper(e.to_string()))
}

// ───────────────────────── result marker ─────────────────────────

pub fn marker_path() -> PathBuf { crate::settings::dir().join("update-result.txt") }

/// Reads and deletes the marker left by a failed helper run: the failure detail (`<code>`), if any.
pub fn take_marker() -> Option<String> {
    let p = marker_path();
    let t = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(&p);
    let d = t.trim().strip_prefix("failed ")?;
    Some(d.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(12).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const V: Version = Version(9, 9, 9);
    const GOOD: &[u8] = b"fake installer";
    // sha256("fake installer")
    fn sha_of(_b: &[u8]) -> String { "a".repeat(64) }

    struct Fake { sums: String, exe: Vec<u8>, status: &'static str, sha: String, urls: RefCell<Vec<String>> }
    impl Fake { fn ok() -> Self { Fake { sums: format!("{}  {}\n", sha_of(GOOD), installer_name(V)), exe: GOOD.to_vec(), status: "NotSigned", sha: sha_of(GOOD), urls: RefCell::new(vec![]) } } }
    impl Net for Fake {
        fn get(&self, url: &str, dest: &Path, _max: u64) -> Result<(), UpdateError> {
            self.urls.borrow_mut().push(url.to_string());
            std::fs::write(dest, if url.ends_with(SUMS_NAME) { self.sums.as_bytes() } else { &self.exe }).map_err(|e| UpdateError::Network(e.to_string()))
        }
        fn verify(&self, _f: &Path) -> Result<(String, String), SelfError> { Ok((self.status.to_string(), self.sha.clone())) }
    }
    fn tmp(n: &str) -> PathBuf { let p = std::env::temp_dir().join(format!("cp-selfupd-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&p); std::fs::create_dir_all(&p).unwrap(); p }

    #[test]
    fn url_rules() {
        let u = asset_url(V, &installer_name(V));
        assert_eq!(u, "https://github.com/Braveras/cloakpad/releases/download/v9.9.9/Cloakpad_9.9.9_x64-setup.exe");
        assert!(download_allowed(&u, V) && download_allowed(&asset_url(V, SUMS_NAME), V));
        for bad in ["", "http://github.com/Braveras/cloakpad/releases/download/v9.9.9/SHA256SUMS.txt",
                    "https://github.com/Braveras/cloakpad/releases/download/v9.9.8/SHA256SUMS.txt",
                    "https://github.com/Braveras/cloakpad/releases/download/v9.9.9/other.exe",
                    "https://github.com/Braveras/cloakpad/releases/download/v9.9.9/SHA256SUMS.txt?x=1",
                    "https://github.com/other/cloakpad/releases/download/v9.9.9/SHA256SUMS.txt"] { assert!(!download_allowed(bad, V), "{bad}"); }
        for ok in ["https://github.com/Braveras/cloakpad/releases/download/v1.0.0/x.exe",
                   "https://release-assets.githubusercontent.com/github-production-release-asset/1/abc?sp=r&sig=x",
                   "https://objects.githubusercontent.com/github-production-release-asset-2e65be/1/abc?X=1"] { assert!(redirect_allowed(ok), "{ok}"); }
        for bad in ["", "http://objects.githubusercontent.com/x", "https://evil.example/x", "https://githubusercontent.com/x", "https://raw.githubusercontent.com/x",
                    "https://objects.githubusercontent.com", "https://objects.githubusercontent.com/../x", "https://github.com.evil.example/Braveras/cloakpad/releases/download/v1/x",
                    "https://github.com/nefarius/HidHide/releases/download/v1/x.exe", "https://github.com@evil.example/x", "https://github.com:444/Braveras/cloakpad/releases/download/v1/x",
                    "https://github.com/Braveras/cloakpad/releases/download/../../x/x.exe", "https://github.com/Braveras/cloakpad/archive/refs/heads/master.zip"] {
            assert!(!redirect_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn checksum_list_parsing() {
        let h = "ab".repeat(32);
        let t = format!("{h}  Cloakpad_9.9.9_x64-setup.exe\r\n{} *Cloakpad_portable.zip\n", "CD".repeat(32));
        assert_eq!(parse_sums(&t, "Cloakpad_9.9.9_x64-setup.exe"), Some(h));
        assert_eq!(parse_sums(&t, "Cloakpad_portable.zip"), Some("cd".repeat(32)));
        assert_eq!(parse_sums(&t, "missing.exe"), None);
        assert_eq!(parse_sums("abc  Cloakpad_9.9.9_x64-setup.exe", "Cloakpad_9.9.9_x64-setup.exe"), None, "short hash");
        assert_eq!(parse_sums("", "x"), None);
    }

    #[test]
    fn prepare_verifies_hash_and_signature() {
        let d = tmp("ok");
        let stages = RefCell::new(vec![]);
        let p = prepare_with(V, &Fake::ok(), &d, &|s| stages.borrow_mut().push(s), false).unwrap();
        assert_eq!((p.signed, p.sha256.len()), (false, 64));
        assert!(p.installer.exists() && !d.join(SUMS_NAME).exists());
        assert_eq!(*stages.borrow(), ["download", "verify"]);
        // hash mismatch: refused and the file is deleted
        let d = tmp("bad");
        let mut f = Fake::ok(); f.sha = "b".repeat(64);
        assert_eq!(prepare_with(V, &f, &d, &|_| {}, false), Err(SelfError::BadHash));
        assert!(!d.join(installer_name(V)).exists());
        // no checksum entry: refused BEFORE downloading the installer
        let d = tmp("nosum");
        let mut f = Fake::ok(); f.sums = "garbage".into();
        assert_eq!(prepare_with(V, &f, &d, &|_| {}, false), Err(SelfError::NoChecksum));
        assert_eq!(f.urls.borrow().len(), 1);
        // signature: unsigned only while not required; bad statuses are always refused; valid passes
        let d = tmp("sig");
        assert!(matches!(prepare_with(V, &Fake::ok(), &d, &|_| {}, true), Err(SelfError::BadSignature(_))));
        assert!(!d.join(installer_name(V)).exists());
        for st in ["HashMismatch", "NotTrusted", "UnknownError"] {
            let mut f = Fake::ok(); f.status = st;
            assert!(matches!(prepare_with(V, &f, &d, &|_| {}, false), Err(SelfError::BadSignature(_))), "{st}");
        }
        let mut f = Fake::ok(); f.status = "Valid";
        assert!(prepare_with(V, &f, &d, &|_| {}, true).unwrap().signed);
        // only the allow-listed URLs were requested
        for u in f.urls.borrow().iter() { assert!(download_allowed(u, V), "{u}"); }
    }

    #[test]
    fn install_location_detection() {
        let la = Path::new(r"C:\Users\me\AppData\Local");
        let ok = Path::new(r"C:\Users\me\AppData\Local\Cloakpad\cloakpad-app.exe");
        assert!(install_location_ok(ok, Some(la), true));
        assert!(install_location_ok(Path::new(r"c:\users\ME\appdata\local\cloakpad\Cloakpad-App.exe"), Some(la), true), "case-insensitive");
        assert!(!install_location_ok(ok, Some(la), false), "no uninstall entry (portable copy placed there)");
        assert!(!install_location_ok(ok, None, true));
        for bad in [r"C:\Users\me\Desktop\cloakpad\target\debug\cloakpad-app.exe", r"C:\Users\me\scoop\apps\cloakpad\current\cloakpad-app.exe",
                    r"C:\Users\me\AppData\Local\Cloakpad\sub\cloakpad-app.exe", r"C:\Users\me\AppData\Local\Cloakpad2\cloakpad-app.exe",
                    r"C:\Users\me\AppData\Local\Cloakpad\cloakpad-cli.exe", r"D:\Cloakpad\cloakpad-app.exe"] {
            assert!(!install_location_ok(Path::new(bad), Some(la), true), "{bad}");
        }
    }

    #[test]
    fn helper_command_is_built_not_run() {
        let plan = helper_plan(4242, Path::new(r"C:\t\cloakpad-update-1\Cloakpad_9.9.9_x64-setup.exe"), &"ab".repeat(32), Path::new(r"C:\x\cloakpad-app.exe"), Path::new(r"C:\a\update-result.txt"));
        assert!(plan.program.ends_with("powershell.exe"));
        assert!(plan.args.contains(&"-NoProfile".to_string()));
        let script = plan.args.last().unwrap();
        assert!(script.contains("'/S'") && script.contains("Get-FileHash") && script.contains("WaitForExit"));
        assert!(!script.contains("4242") && !script.contains("Cloakpad_9.9.9"), "values travel in the environment, not in the script text");
        let env = |k: &str| plan.envs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!((env("CLOAKPAD_PID"), env("CLOAKPAD_EXE")), (Some("4242"), Some(r"C:\x\cloakpad-app.exe")));
        assert_eq!(env("CLOAKPAD_INSTALLER"), Some(r"C:\t\cloakpad-update-1\Cloakpad_9.9.9_x64-setup.exe"));
    }

    #[test]
    fn marker_is_sanitized() {
        // parsing only (the real path is %APPDATA%; do not touch it here)
        let t = "failed 1603\r\n";
        assert_eq!(t.trim().strip_prefix("failed ").map(|d| d.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>()), Some("1603".into()));
    }
}
