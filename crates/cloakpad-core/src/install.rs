//! «Instalar por mí»: descarga el instalador oficial de HidHide o ViGEmBus, comprueba su firma y lo ejecuta.
//!
//! Es la ÚNICA conexión de red de Cloakpad y solo ocurre cuando el usuario pulsa el botón del asistente.
//! No hay bibliotecas de red: se lanza `curl.exe` (System32, Windows 10 1803+) con una lista cerrada de
//! direcciones. Cada salto de redirección se vuelve a comprobar contra la lista.
//!
//! Flujo: API de GitHub (`releases/latest` del repositorio oficial) → descarga a una carpeta temporal
//! propia → firma Authenticode válida **y** editor «Nefarius Software Solutions e.U.» (+ hash si la
//! API lo informa) → ejecución silenciosa con elevación UAC → comprobación de que el componente
//! responde. Si la firma falla NO se ejecuta nada: `run` solo es alcanzable tras `verify`.
//!
//! Los dos instaladores son «Advanced Installer» (envoltorio .exe de un MSI): admiten
//! `/exenoui /quiet /norestart`. Salidas: 0 = bien, 3010/1641 = bien pero hay que reiniciar,
//! 1223 = el usuario canceló el UAC.
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Editor esperado en la firma (CN del certificado), comprobado con un instalador real de ambos proyectos.
pub const PUBLISHER: &str = "Nefarius Software Solutions e.U.";
/// Tamaño máximo de la respuesta de la API (los JSON reales rondan 5–10 KB).
pub const MAX_API_BYTES: u64 = 1 << 20;
/// Tamaño máximo del instalador (los reales: 6–8 MB).
pub const MAX_INSTALLER_BYTES: u64 = 32 << 20;
pub const API_TIMEOUT: Duration = Duration::from_secs(20);
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);
pub const RUN_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_HOPS: usize = 3;
/// Argumentos silenciosos del instalador (Advanced Installer).
pub const SILENT_ARGS: &[&str] = &["/exenoui", "/quiet", "/norestart"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    HidHide,
    ViGEmBus,
}

impl Component {
    pub fn from_id(id: &str) -> Option<Self> {
        match id { "hidhide" => Some(Self::HidHide), "vigem" => Some(Self::ViGEmBus), _ => None }
    }
    pub fn id(self) -> &'static str { match self { Self::HidHide => "hidhide", Self::ViGEmBus => "vigem" } }
    /// Repositorio oficial (propietario fijo: `nefarius`).
    pub fn repo(self) -> &'static str { match self { Self::HidHide => "HidHide", Self::ViGEmBus => "ViGEmBus" } }
    fn asset_prefix(self) -> &'static str { match self { Self::HidHide => "HidHide_", Self::ViGEmBus => "ViGEmBus_" } }
    pub fn api_url(self) -> String { format!("https://api.github.com/repos/nefarius/{}/releases/latest", self.repo()) }
    fn download_prefix(self) -> String { format!("/nefarius/{}/releases/download/", self.repo()) }
}

/// Motivo de fallo; `code()` es estable (la interfaz lo traduce) y `detail()` es solo para diagnóstico.
#[derive(Debug, PartialEq, Eq)]
pub enum InstallError {
    Unsupported,
    Busy,
    Network(String),
    Timeout,
    NoAsset(String),
    TooBig,
    BadSignature(String),
    BadHash,
    UacCancelled,
    Cancelled,
    InProgress,
    Failed(i32),
    Io(String),
}

impl InstallError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::Busy => "busy",
            Self::Network(_) => "network",
            Self::Timeout => "timeout",
            Self::NoAsset(_) => "no_asset",
            Self::TooBig => "too_big",
            Self::BadSignature(_) => "bad_signature",
            Self::BadHash => "bad_hash",
            Self::UacCancelled => "uac_cancelled",
            Self::Cancelled => "cancelled",
            Self::InProgress => "in_progress",
            Self::Failed(_) => "failed",
            Self::Io(_) => "io",
        }
    }
    pub fn detail(&self) -> String {
        match self {
            Self::Network(s) | Self::NoAsset(s) | Self::BadSignature(s) | Self::Io(s) => s.clone(),
            Self::Failed(c) => c.to_string(),
            _ => String::new(),
        }
    }
}

// ───────────────────────── lista cerrada de direcciones ─────────────────────────

/// Separa `https://host/ruta` (sin puerto, usuario ni caracteres raros). Devuelve (host en minúsculas, ruta).
fn split_https(url: &str) -> Option<(String, &str)> {
    let rest = url.strip_prefix("https://")?;
    if url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') { return None; }
    let i = rest.find('/')?;
    let (host, path) = rest.split_at(i);
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') { return None; }
    Some((host.to_ascii_lowercase(), path))
}

/// ¿Puede Cloakpad pedir esta dirección? Solo: la API `releases/latest` de los dos repositorios oficiales,
/// los activos `releases/download` de esos repositorios en github.com y los hosts de descarga de GitHub
/// a los que redirige (`objects.githubusercontent.com`, `release-assets.githubusercontent.com`).
pub fn url_allowed(url: &str) -> bool {
    let Some((host, path)) = split_https(url) else { return false };
    let comps = [Component::HidHide, Component::ViGEmBus];
    match host.as_str() {
        "api.github.com" => comps.iter().any(|c| url == c.api_url()),
        "github.com" => comps.iter().any(|c| {
            path.strip_prefix(c.download_prefix().as_str())
                .is_some_and(|rest| !rest.is_empty() && !rest.contains("..") && !rest.contains('?') && !rest.contains('#') && rest.split('/').count() == 2)
        }),
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => path.len() > 1 && !path.contains(".."),
        _ => false,
    }
}

// ───────────────────────── JSON de la release ─────────────────────────

#[derive(Debug, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub tag: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    /// SHA-256 en minúsculas, si la API lo informa (`digest: "sha256:…"`).
    pub sha256: Option<String>,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<RawAsset>,
}
#[derive(Deserialize)]
struct RawAsset {
    name: String,
    #[serde(default)]
    size: u64,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

fn safe_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 100 && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn parse_digest(d: &str) -> Option<String> {
    let h = d.strip_prefix("sha256:")?;
    (h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
}

/// Elige el instalador `.exe` de la release. Rechaza borradores y preversiones, nombres raros,
/// direcciones fuera de la lista y tamaños absurdos.
pub fn parse_release(json: &str, c: Component) -> Result<ReleaseAsset, InstallError> {
    let r: RawRelease = serde_json::from_str(json).map_err(|e| InstallError::NoAsset(format!("JSON no válido: {e}")))?;
    if r.draft || r.prerelease { return Err(InstallError::NoAsset("la última versión es un borrador o una preversión".into())); }
    if !safe_name(&r.tag_name.replace('+', "_")) { return Err(InstallError::NoAsset("etiqueta de versión rara".into())); }
    let mut best: Option<&RawAsset> = None;
    for a in &r.assets {
        let lower = a.name.to_ascii_lowercase();
        let ok = safe_name(&a.name) && lower.ends_with(".exe") && a.name.starts_with(c.asset_prefix())
            && url_allowed(&a.browser_download_url) && split_https(&a.browser_download_url).is_some_and(|(h, p)| h == "github.com" && p.starts_with(c.download_prefix().as_str()))
            && a.size > 0;
        if !ok { continue; }
        if lower.contains("x64") || best.is_none() { best = Some(a); if lower.contains("x64") { break; } }
    }
    let a = best.ok_or_else(|| InstallError::NoAsset(format!("no hay instalador .exe de {} en la última versión", c.repo())))?;
    if a.size > MAX_INSTALLER_BYTES { return Err(InstallError::TooBig); }
    Ok(ReleaseAsset {
        tag: r.tag_name.clone(), name: a.name.clone(), url: a.browser_download_url.clone(), size: a.size,
        sha256: a.digest.as_deref().and_then(parse_digest),
    })
}

// ───────────────────────── firma ─────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureInfo {
    /// `Valid`, `NotSigned`, `HashMismatch`, `NotTrusted`…
    pub status: String,
    pub subject: String,
    pub sha256: String,
}

/// CN de un sujeto X.500 como lo imprime .NET (`CN=…, O=…, L=…`; los valores con comas van entre comillas).
pub fn subject_cn(subject: &str) -> Option<String> {
    let (mut parts, mut cur, mut quoted) = (Vec::new(), String::new(), false);
    for ch in subject.chars() {
        match ch {
            '"' => { quoted = !quoted; cur.push(ch); }
            ',' if !quoted => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    parts.push(cur);
    parts.iter().find_map(|p| p.trim().strip_prefix("CN=").map(|v| v.trim().trim_matches('"').to_string()))
}

/// Decide si la firma es aceptable: estado `Valid` y editor exacto.
pub fn check_signature(sig: &SignatureInfo, expected_publisher: &str) -> Result<(), InstallError> {
    if sig.status != "Valid" {
        return Err(InstallError::BadSignature(format!("estado de la firma: {}", sig.status)));
    }
    match subject_cn(&sig.subject) {
        Some(cn) if cn == expected_publisher => Ok(()),
        Some(cn) => Err(InstallError::BadSignature(format!("editor inesperado: {cn}"))),
        None => Err(InstallError::BadSignature("la firma no indica editor".into())),
    }
}

/// Qué hacer con el código de salida del instalador. `Ok(true)` = hay que reiniciar.
pub fn interpret_exit(code: i32) -> Result<bool, InstallError> {
    match code {
        0 => Ok(false),
        3010 | 1641 => Ok(true),
        1223 => Err(InstallError::UacCancelled),
        1602 => Err(InstallError::Cancelled),
        1618 => Err(InstallError::InProgress),
        c => Err(InstallError::Failed(c)),
    }
}

// ───────────────────────── tubería (con un «backend» sustituible en las pruebas) ─────────────────────────

pub trait Backend {
    /// Descarga una dirección permitida (siguiendo, con comprobación, las redirecciones) a `dest`.
    fn fetch(&self, url: &str, dest: &Path, max_bytes: u64, timeout: Duration) -> Result<(), InstallError>;
    fn verify(&self, file: &Path) -> Result<SignatureInfo, InstallError>;
    /// Ejecuta el instalador (silencioso y elevado). Devuelve su código de salida.
    fn run(&self, file: &Path) -> Result<i32, InstallError>;
    fn ready(&self, c: Component) -> bool;
}

#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    /// `ok` | `reboot` | `dry_run`
    pub status: &'static str,
    pub tag: String,
    pub sha256: String,
    pub signer: String,
    pub ready: bool,
}

/// Etapas, para que la interfaz muestre el progreso.
pub const STAGES: [&str; 5] = ["query", "download", "verify", "install", "check"];

pub fn run_pipeline(c: Component, dry_run: bool, be: &dyn Backend, dir: &Path, progress: &dyn Fn(&'static str)) -> Result<Outcome, InstallError> {
    progress("query");
    let api_file = dir.join("release.json");
    be.fetch(&c.api_url(), &api_file, MAX_API_BYTES, API_TIMEOUT)?;
    let json = std::fs::read(&api_file).map_err(|e| InstallError::Io(e.to_string()))?;
    let _ = std::fs::remove_file(&api_file);
    let asset = parse_release(&String::from_utf8_lossy(&json), c)?;

    progress("download");
    let exe = dir.join(&asset.name);
    be.fetch(&asset.url, &exe, MAX_INSTALLER_BYTES, DOWNLOAD_TIMEOUT)?;
    let len = std::fs::metadata(&exe).map_err(|e| InstallError::Io(e.to_string()))?.len();
    if len == 0 || len > MAX_INSTALLER_BYTES { return Err(InstallError::TooBig); }

    // Mientras dura la comprobación y la ejecución nadie puede reescribir el archivo (Windows: sin compartir escritura).
    let _hold = open_locked(&exe).map_err(|e| InstallError::Io(e.to_string()))?;

    progress("verify");
    let sig = be.verify(&exe)?;
    check_signature(&sig, PUBLISHER)?;
    if let Some(want) = &asset.sha256 {
        if !want.eq_ignore_ascii_case(&sig.sha256) { return Err(InstallError::BadHash); }
    }
    let signer = subject_cn(&sig.subject).unwrap_or_default();

    if dry_run {
        return Ok(Outcome { status: "dry_run", tag: asset.tag, sha256: sig.sha256, signer, ready: be.ready(c) });
    }

    progress("install");
    let reboot = interpret_exit(be.run(&exe)?)?;

    progress("check");
    let mut ready = false;
    for i in 0..8 {
        if i > 0 { std::thread::sleep(Duration::from_millis(750)); }
        if be.ready(c) { ready = true; break; }
        if reboot { break; }
    }
    Ok(Outcome { status: if ready && !reboot { "ok" } else { "reboot" }, tag: asset.tag, sha256: sig.sha256, signer, ready })
}

#[cfg(windows)]
fn open_locked(p: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(1 /* FILE_SHARE_READ */).open(p)
}
#[cfg(not(windows))]
fn open_locked(p: &Path) -> std::io::Result<std::fs::File> { std::fs::File::open(p) }

// ───────────────────────── backend real (Windows) ─────────────────────────

fn sys32(exe: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    if exe == "powershell.exe" { root.join("System32").join("WindowsPowerShell").join("v1.0").join(exe) } else { root.join("System32").join(exe) }
}

/// Módulos de Windows PowerShell 5.1 del sistema. El PowerShell hijo NO debe heredar `PSModulePath` del entorno
/// (otras versiones de PowerShell, rutas de usuario…): puede impedir cargar `Microsoft.PowerShell.Security`
/// (`Get-AuthenticodeSignature`) y, además, es una vía para que un módulo ajeno se cargue dentro de la comprobación
/// de la firma.
fn ps_modules() -> PathBuf { sys32("powershell.exe").parent().map(|p| p.join("Modules")).unwrap_or_default() }

fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); } // CREATE_NO_WINDOW
    c
}

/// Espera al proceso con límite de tiempo; si se pasa, lo mata. Devuelve (código, stdout, stderr).
fn wait_limited(mut child: std::process::Child, timeout: Duration) -> Result<(i32, String, String), InstallError> {
    let t0 = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                let out = child.wait_with_output().map_err(|e| InstallError::Io(e.to_string()))?;
                return Ok((st.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned()));
            }
            Ok(None) if t0.elapsed() > timeout => { let _ = child.kill(); let _ = child.wait(); return Err(InstallError::Timeout); }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(InstallError::Io(e.to_string())),
        }
    }
}

pub struct System;

impl System {
    /// Una petición `curl.exe` sin seguir redirecciones. Devuelve (código HTTP, destino de la redirección).
    fn curl_once(&self, url: &str, dest: &Path, max_bytes: u64, timeout: Duration) -> Result<(u32, String), InstallError> {
        let child = quiet(Command::new(sys32("curl.exe"))
            .args(["--silent", "--show-error", "--proto", "=https", "--proto-redir", "=https", "--tlsv1.2", "--max-redirs", "0",
                   "--connect-timeout", "15", "--max-time", &timeout.as_secs().to_string(), "--max-filesize", &max_bytes.to_string(),
                   "-H", "User-Agent: Cloakpad", "-H", "Accept: application/vnd.github+json, application/octet-stream",
                   "-o"])
            .arg(dest)
            .args(["-w", "%{http_code}|%{redirect_url}", "--"])
            .arg(url)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))
            .spawn().map_err(|e| InstallError::Network(format!("no se pudo lanzar curl.exe: {e}")))?;
        let (code, out, err) = wait_limited(child, timeout + Duration::from_secs(10))?;
        match code {
            0 => {}
            28 => return Err(InstallError::Timeout),
            63 => return Err(InstallError::TooBig),
            c => return Err(InstallError::Network(format!("curl {c}: {}", err.lines().next().unwrap_or("")))),
        }
        let (http, redirect) = out.trim().split_once('|').unwrap_or((out.trim(), ""));
        Ok((http.parse().unwrap_or(0), redirect.to_string()))
    }
}

impl Backend for System {
    fn fetch(&self, url: &str, dest: &Path, max_bytes: u64, timeout: Duration) -> Result<(), InstallError> {
        let mut url = url.to_string();
        for _ in 0..=MAX_HOPS {
            if !url_allowed(&url) { return Err(InstallError::Network("dirección fuera de la lista permitida".into())); }
            let (http, redirect) = self.curl_once(&url, dest, max_bytes, timeout)?;
            match http {
                200 => {
                    let len = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                    if len > max_bytes { let _ = std::fs::remove_file(dest); return Err(InstallError::TooBig); }
                    return Ok(());
                }
                301 | 302 | 303 | 307 | 308 if !redirect.is_empty() => { let _ = std::fs::remove_file(dest); url = redirect; }
                h => { let _ = std::fs::remove_file(dest); return Err(InstallError::Network(format!("HTTP {h}"))); }
            }
        }
        Err(InstallError::Network("demasiadas redirecciones".into()))
    }

    fn verify(&self, file: &Path) -> Result<SignatureInfo, InstallError> {
        const SCRIPT: &str = "$ErrorActionPreference='Stop'; $f=$env:CLOAKPAD_FILE; $s=Get-AuthenticodeSignature -LiteralPath $f; \
            $h=(Get-FileHash -LiteralPath $f -Algorithm SHA256).Hash; $subj=''; if($s.SignerCertificate){$subj=$s.SignerCertificate.Subject}; \
            [pscustomobject]@{status=[string]$s.Status;subject=$subj;sha256=$h}|ConvertTo-Json -Compress";
        let child = quiet(Command::new(sys32("powershell.exe"))
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", SCRIPT])
            .env("CLOAKPAD_FILE", file).env("PSModulePath", ps_modules())
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))
            .spawn().map_err(|e| InstallError::BadSignature(format!("no se pudo comprobar la firma: {e}")))?;
        let (code, out, err) = wait_limited(child, Duration::from_secs(60))?;
        if code != 0 { return Err(InstallError::BadSignature(format!("la comprobación falló ({code}): {}", err.lines().next().unwrap_or("")))); }
        #[derive(Deserialize)]
        struct R { status: String, subject: String, sha256: String }
        let r: R = serde_json::from_str(out.trim()).map_err(|e| InstallError::BadSignature(format!("respuesta ilegible: {e}")))?;
        Ok(SignatureInfo { status: r.status, subject: r.subject, sha256: r.sha256 })
    }

    fn run(&self, file: &Path) -> Result<i32, InstallError> { run_elevated(file, SILENT_ARGS, true) }

    fn ready(&self, c: Component) -> bool {
        match c { Component::HidHide => crate::platform::hider_ready(), Component::ViGEmBus => crate::platform::virtual_ready() }
    }
}

/// Lanza `file args…` con `Start-Process -Verb RunAs -Wait` (el UAC muestra el editor firmado del instalador).
/// `elevate = false` solo existe para probar la tubería de códigos de salida con un programa inofensivo.
pub fn run_elevated(file: &Path, args: &[&str], elevate: bool) -> Result<i32, InstallError> {
    let script = format!(
        "$ErrorActionPreference='Stop'; try {{ $a=@{{FilePath=$env:CLOAKPAD_FILE;ArgumentList=@({});Wait=$true;PassThru=$true}}; {} \
         $p=Start-Process @a; exit $p.ExitCode }} catch {{ if($_.Exception.NativeErrorCode -eq 1223){{exit 1223}}; [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}",
        args.iter().map(|a| format!("'{}'", a.replace('\'', "''"))).collect::<Vec<_>>().join(","),
        if elevate { "$a.Verb='RunAs';" } else { "" },
    );
    let child = quiet(Command::new(sys32("powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .env("CLOAKPAD_FILE", file).env("PSModulePath", ps_modules())
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))
        .spawn().map_err(|e| InstallError::Io(format!("no se pudo lanzar el instalador: {e}")))?;
    let (code, _, _) = wait_limited(child, RUN_TIMEOUT)?;
    Ok(code)
}

// ───────────────────────── punto de entrada ─────────────────────────

static BUSY: AtomicBool = AtomicBool::new(false);

struct TempDir(PathBuf);
impl TempDir {
    /// `%TEMP%\cloakpad-install-<pid>-<n>`; borra de paso restos de ejecuciones anteriores con más de un día.
    fn create() -> std::io::Result<Self> {
        let base = std::env::temp_dir();
        if let Ok(rd) = std::fs::read_dir(&base) {
            for e in rd.flatten() {
                let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).is_some_and(|d| d > Duration::from_secs(86_400));
                if old && e.file_name().to_string_lossy().starts_with("cloakpad-install-") { let _ = std::fs::remove_dir_all(e.path()); }
            }
        }
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let p = base.join(format!("cloakpad-install-{}-{n}", std::process::id()));
        std::fs::create_dir(&p)?;
        Ok(Self(p))
    }
}
impl Drop for TempDir {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// Instala (o, con `dry_run`, hace todo menos ejecutar) el componente. Bloqueante: llamar desde un hilo.
pub fn install(c: Component, dry_run: bool, progress: &dyn Fn(&'static str)) -> Result<Outcome, InstallError> {
    if !cfg!(windows) { return Err(InstallError::Unsupported); }
    if BUSY.swap(true, Ordering::SeqCst) { return Err(InstallError::Busy); }
    struct Free;
    impl Drop for Free { fn drop(&mut self) { BUSY.store(false, Ordering::SeqCst); } }
    let _free = Free;
    let dir = TempDir::create().map_err(|e| InstallError::Io(e.to_string()))?;
    run_pipeline(c, dry_run, &System, &dir.0, progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const HH_JSON: &str = r#"{"tag_name":"v1.5.230.0","draft":false,"prerelease":false,"assets":[
        {"name":"HidHide_1.5.230_x64.exe","size":8078016,"browser_download_url":"https://github.com/nefarius/HidHide/releases/download/v1.5.230.0/HidHide_1.5.230_x64.exe",
         "digest":"sha256:F4BBBCB82E6258641B887C74BC81C4C5F66E4AA811808DFC304347687B7605F6"}]}"#;
    const VG_JSON: &str = r#"{"tag_name":"v1.22.0","assets":[{"name":"ViGEmBus_1.22.0_x64_x86_arm64.exe","size":6278576,
        "browser_download_url":"https://github.com/nefarius/ViGEmBus/releases/download/v1.22.0/ViGEmBus_1.22.0_x64_x86_arm64.exe"}]}"#;

    #[test]
    fn lista_cerrada_de_urls() {
        for c in [Component::HidHide, Component::ViGEmBus] { assert!(url_allowed(&c.api_url())); }
        assert!(url_allowed("https://github.com/nefarius/HidHide/releases/download/v1.5.230.0/HidHide_1.5.230_x64.exe"));
        assert!(url_allowed("https://release-assets.githubusercontent.com/github-production-release-asset/1/abc?sp=r&sig=x"));
        assert!(url_allowed("https://objects.githubusercontent.com/github-production-release-asset-2e65be/1/abc?X=1"));
        for bad in [
            "", "http://api.github.com/repos/nefarius/HidHide/releases/latest",
            "https://api.github.com/repos/nefarius/HidHide/releases",
            "https://api.github.com/repos/nefarius/HidHide/releases/latest?x=1",
            "https://api.github.com/repos/otro/HidHide/releases/latest",
            "https://api.github.com/repos/nefarius/DS4Windows/releases/latest",
            "https://github.com/nefarius/HidHide/releases/latest",
            "https://github.com/nefarius/HidHide/archive/refs/heads/master.zip",
            "https://github.com/otro/HidHide/releases/download/v1/x.exe",
            "https://github.com/nefarius/HidHide/releases/download/../../x/x.exe",
            "https://github.com/nefarius/HidHide/releases/download/v1/a/b.exe",
            "https://github.com@evil.example/nefarius/HidHide/releases/download/v1/x.exe",
            "https://github.com:444/nefarius/HidHide/releases/download/v1/x.exe",
            "https://evilgithub.com/nefarius/HidHide/releases/download/v1/x.exe",
            "https://github.com.evil.example/nefarius/HidHide/releases/download/v1/x.exe",
            "https://evil.example/release-assets.githubusercontent.com/x",
            "https://githubusercontent.com/x", "https://raw.githubusercontent.com/nefarius/HidHide/master/x.exe",
            "https://release-assets.githubusercontent.com", "https://release-assets.githubusercontent.com/../x",
            "https://github.com/nefarius/HidHide/releases/download/v1/x.exe bad", "file:///C:/Windows/System32/calc.exe",
            "https://github.com\\@evil/x",
        ] { assert!(!url_allowed(bad), "{bad}"); }
    }

    #[test]
    fn parsea_la_release() {
        let a = parse_release(HH_JSON, Component::HidHide).unwrap();
        assert_eq!((a.tag.as_str(), a.name.as_str(), a.size), ("v1.5.230.0", "HidHide_1.5.230_x64.exe", 8_078_016));
        assert_eq!(a.sha256.as_deref(), Some("f4bbbcb82e6258641b887c74bc81c4c5f66e4aa811808dfc304347687b7605f6"));
        let v = parse_release(VG_JSON, Component::ViGEmBus).unwrap();
        assert_eq!(v.name, "ViGEmBus_1.22.0_x64_x86_arm64.exe");
        assert_eq!(v.sha256, None);
        // el activo de un repositorio no vale para el otro
        assert!(matches!(parse_release(HH_JSON, Component::ViGEmBus), Err(InstallError::NoAsset(_))));
    }

    #[test]
    fn rechaza_releases_malas() {
        let mk = |tail: &str| format!(r#"{{"tag_name":"v1"{tail}}}"#);
        for bad in [
            "no es json".to_string(), "{}".into(), mk(r#","assets":[]"#), mk(r#","draft":true,"assets":[]"#),
            mk(r#","prerelease":true,"assets":[{"name":"HidHide_1_x64.exe","size":5,"browser_download_url":"https://github.com/nefarius/HidHide/releases/download/v1/HidHide_1_x64.exe"}]"#),
            // host ajeno
            mk(r#","assets":[{"name":"HidHide_1_x64.exe","size":5,"browser_download_url":"https://evil.example/nefarius/HidHide/releases/download/v1/HidHide_1_x64.exe"}]"#),
            // activo de otro repositorio
            mk(r#","assets":[{"name":"HidHide_1_x64.exe","size":5,"browser_download_url":"https://github.com/nefarius/ViGEmBus/releases/download/v1/HidHide_1_x64.exe"}]"#),
            // no es .exe / nombre con ruta / tamaño 0
            mk(r#","assets":[{"name":"HidHide_1_x64.zip","size":5,"browser_download_url":"https://github.com/nefarius/HidHide/releases/download/v1/HidHide_1_x64.zip"}]"#),
            mk(r#","assets":[{"name":"..\\HidHide_1.exe","size":5,"browser_download_url":"https://github.com/nefarius/HidHide/releases/download/v1/x.exe"}]"#),
            mk(r#","assets":[{"name":"HidHide_1_x64.exe","size":0,"browser_download_url":"https://github.com/nefarius/HidHide/releases/download/v1/HidHide_1_x64.exe"}]"#),
        ] { assert!(parse_release(&bad, Component::HidHide).is_err(), "{bad}"); }
        // límite de tamaño
        let big = mk(&format!(r#","assets":[{{"name":"HidHide_1_x64.exe","size":{},"browser_download_url":"https://github.com/nefarius/HidHide/releases/download/v1/HidHide_1_x64.exe"}}]"#, MAX_INSTALLER_BYTES + 1));
        assert_eq!(parse_release(&big, Component::HidHide), Err(InstallError::TooBig));
        // digest mal formado = se ignora (no se inventa un hash)
        let d = mk(r#","assets":[{"name":"HidHide_1_x64.exe","size":5,"digest":"md5:abc","browser_download_url":"https://github.com/nefarius/HidHide/releases/download/v1/HidHide_1_x64.exe"}]"#);
        assert_eq!(parse_release(&d, Component::HidHide).unwrap().sha256, None);
    }

    #[test]
    fn cn_y_firma() {
        let real = "CN=Nefarius Software Solutions e.U., O=Nefarius Software Solutions e.U., L=Wels, C=AT, SERIALNUMBER=505039f, OID.2.5.4.15=Private Organization";
        assert_eq!(subject_cn(real).as_deref(), Some(PUBLISHER));
        assert_eq!(subject_cn("O=x, CN=\"Foo, Inc.\"").as_deref(), Some("Foo, Inc."));
        assert_eq!(subject_cn("O=Nefarius Software Solutions e.U."), None);
        let sig = |s: &str, subj: &str| SignatureInfo { status: s.into(), subject: subj.into(), sha256: String::new() };
        assert!(check_signature(&sig("Valid", real), PUBLISHER).is_ok());
        for (s, subj) in [("NotSigned", ""), ("HashMismatch", real), ("NotTrusted", real), ("UnknownError", real),
                          ("Valid", "CN=Microsoft Windows, O=Microsoft Corporation"), ("Valid", "CN=Nefarius Software Solutions e.U. Evil"),
                          ("Valid", "O=Nefarius Software Solutions e.U."), ("valid", real)] {
            assert!(matches!(check_signature(&sig(s, subj), PUBLISHER), Err(InstallError::BadSignature(_))), "{s} {subj}");
        }
    }

    #[test]
    fn codigos_de_salida() {
        assert_eq!(interpret_exit(0), Ok(false));
        assert_eq!(interpret_exit(3010), Ok(true));
        assert_eq!(interpret_exit(1641), Ok(true));
        assert_eq!(interpret_exit(1223), Err(InstallError::UacCancelled));
        assert_eq!(interpret_exit(1602), Err(InstallError::Cancelled));
        assert_eq!(interpret_exit(1603), Err(InstallError::Failed(1603)));
    }

    // ── tubería con backend falso ──
    struct Fake { sig: SignatureInfo, exit: i32, runs: Cell<u32>, fetched: RefCell<Vec<String>>, json: String, ready_after_run: bool }
    impl Fake {
        fn new(sig_status: &str, json: &str) -> Self {
            let real = "CN=Nefarius Software Solutions e.U., O=Nefarius Software Solutions e.U.";
            Fake { sig: SignatureInfo { status: sig_status.into(), subject: real.into(), sha256: "AB".repeat(32) }, exit: 0, runs: Cell::new(0),
                   fetched: RefCell::new(vec![]), json: json.into(), ready_after_run: true }
        }
    }
    impl Backend for Fake {
        fn fetch(&self, url: &str, dest: &Path, _m: u64, _t: Duration) -> Result<(), InstallError> {
            self.fetched.borrow_mut().push(url.into());
            let body = if url.contains("/releases/latest") { self.json.clone() } else { "MZ-instalador-falso".into() };
            std::fs::write(dest, body).map_err(|e| InstallError::Io(e.to_string()))
        }
        fn verify(&self, _f: &Path) -> Result<SignatureInfo, InstallError> { Ok(self.sig.clone()) }
        fn run(&self, _f: &Path) -> Result<i32, InstallError> { self.runs.set(self.runs.get() + 1); Ok(self.exit) }
        fn ready(&self, _c: Component) -> bool { self.ready_after_run && self.runs.get() > 0 }
    }
    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("cloakpad-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    fn digest_json(hex: &str) -> String { HH_JSON.replace("F4BBBCB82E6258641B887C74BC81C4C5F66E4AA811808DFC304347687B7605F6", hex) }

    #[test]
    fn tuberia_feliz_y_dry_run() {
        let d = tmp("ok");
        let ab = "ab".repeat(32);
        let f = Fake::new("Valid", &digest_json(&ab));
        let stages = RefCell::new(vec![]);
        let o = run_pipeline(Component::HidHide, false, &f, &d, &|s| stages.borrow_mut().push(s)).unwrap();
        assert_eq!((o.status, o.ready, f.runs.get()), ("ok", true, 1));
        assert_eq!(*stages.borrow(), STAGES.to_vec());
        assert_eq!(o.signer, PUBLISHER);
        // dry-run: todo menos ejecutar
        let f = Fake::new("Valid", &digest_json(&ab));
        let o = run_pipeline(Component::HidHide, true, &f, &d, &|_| {}).unwrap();
        assert_eq!((o.status, f.runs.get()), ("dry_run", 0));
        assert_eq!(f.fetched.borrow().len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn nunca_ejecuta_si_la_firma_o_el_hash_fallan() {
        let d = tmp("bad");
        let ab = "ab".repeat(32);
        for st in ["NotSigned", "HashMismatch", "NotTrusted", "UnknownError"] {
            let f = Fake::new(st, &digest_json(&ab));
            assert!(matches!(run_pipeline(Component::HidHide, false, &f, &d, &|_| {}), Err(InstallError::BadSignature(_))), "{st}");
            assert_eq!(f.runs.get(), 0, "{st}");
        }
        let mut f = Fake::new("Valid", &digest_json(&ab));
        f.sig.subject = "CN=Microsoft Windows".into();
        assert!(matches!(run_pipeline(Component::HidHide, false, &f, &d, &|_| {}), Err(InstallError::BadSignature(_))));
        assert_eq!(f.runs.get(), 0);
        // hash distinto del que informa la API
        let f = Fake::new("Valid", &digest_json(&"cd".repeat(32)));
        assert_eq!(run_pipeline(Component::HidHide, false, &f, &d, &|_| {}), Err(InstallError::BadHash));
        assert_eq!(f.runs.get(), 0);
        // la API devuelve algo que no es una release → no se descarga nada más
        let f = Fake::new("Valid", "<html>");
        assert!(run_pipeline(Component::HidHide, false, &f, &d, &|_| {}).is_err());
        assert_eq!(f.fetched.borrow().len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reinicio_uac_y_errores() {
        let d = tmp("exit");
        let ab = "ab".repeat(32);
        let mut f = Fake::new("Valid", &digest_json(&ab));
        f.exit = 3010; f.ready_after_run = false;
        let o = run_pipeline(Component::HidHide, false, &f, &d, &|_| {}).unwrap();
        assert_eq!((o.status, o.ready), ("reboot", false));
        let mut f = Fake::new("Valid", &digest_json(&ab));
        f.exit = 0; f.ready_after_run = false; // salió bien pero Windows aún no lo ve → mensaje de reinicio
        assert_eq!(run_pipeline(Component::HidHide, false, &f, &d, &|_| {}).unwrap().status, "reboot");
        let mut f = Fake::new("Valid", &digest_json(&ab));
        f.exit = 1223;
        assert_eq!(run_pipeline(Component::HidHide, false, &f, &d, &|_| {}), Err(InstallError::UacCancelled));
        f.exit = 1603;
        assert_eq!(run_pipeline(Component::HidHide, false, &f, &d, &|_| {}), Err(InstallError::Failed(1603)));
        let _ = std::fs::remove_dir_all(&d);
    }

    // ── pruebas reales de Windows (sin red, sin ejecutar ningún instalador) ──
    #[cfg(windows)]
    #[test]
    fn firma_real_de_un_ejecutable_sin_firmar_se_rechaza() {
        let d = tmp("unsigned");
        let me = std::env::current_exe().unwrap();
        let copy = d.join("falso-instalador.exe");
        std::fs::copy(&me, &copy).unwrap(); // el binario de pruebas: sin firma Authenticode
        let sig = System.verify(&copy).unwrap();
        assert_eq!(sig.status, "NotSigned");
        assert_eq!(sig.sha256.len(), 64);
        assert!(matches!(check_signature(&sig, PUBLISHER), Err(InstallError::BadSignature(_))));
        // y la tubería completa con ese archivo no llega a ejecutar nada
        struct Real<'a>(&'a Path, Cell<u32>);
        impl Backend for Real<'_> {
            fn fetch(&self, url: &str, dest: &Path, _: u64, _: Duration) -> Result<(), InstallError> {
                if url.contains("/releases/latest") { std::fs::write(dest, HH_JSON).unwrap(); } else { std::fs::copy(self.0, dest).unwrap(); }
                Ok(())
            }
            fn verify(&self, f: &Path) -> Result<SignatureInfo, InstallError> { System.verify(f) }
            fn run(&self, _: &Path) -> Result<i32, InstallError> { self.1.set(self.1.get() + 1); Ok(0) }
            fn ready(&self, _: Component) -> bool { false }
        }
        let be = Real(&copy, Cell::new(0));
        let w = tmp("unsigned-work");
        assert!(matches!(run_pipeline(Component::HidHide, false, &be, &w, &|_| {}), Err(InstallError::BadSignature(_))));
        assert_eq!(be.1.get(), 0);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&w);
    }

    #[cfg(windows)]
    #[test]
    fn firma_valida_de_otro_editor_se_rechaza() {
        let cmd = sys32("cmd.exe"); // firmado por Microsoft (catálogo del sistema): «Valid» pero no es Nefarius
        let sig = System.verify(&cmd).unwrap();
        assert_eq!(sig.status, "Valid", "{sig:?}");
        assert!(matches!(check_signature(&sig, PUBLISHER), Err(InstallError::BadSignature(m)) if m.contains("editor inesperado")));
    }

    #[cfg(windows)]
    #[test]
    fn codigos_de_salida_reales_sin_elevar() {
        // Solo la tubería PowerShell → Start-Process → código de salida; sin UAC y con cmd.exe, no con un instalador.
        let cmd = sys32("cmd.exe");
        assert_eq!(run_elevated(&cmd, &["/c", "exit", "0"], false), Ok(0));
        assert_eq!(run_elevated(&cmd, &["/c", "exit", "3010"], false), Ok(3010));
        assert_eq!(run_elevated(&cmd, &["/c", "exit", "7"], false), Ok(7));
        assert_eq!(run_elevated(Path::new("C:/no/existe.exe"), &[], false), Ok(1));
    }

    #[cfg(windows)]
    #[test]
    fn el_archivo_bloqueado_no_se_puede_reescribir() {
        let d = tmp("lock");
        let f = d.join("a.exe");
        std::fs::write(&f, b"x").unwrap();
        let _h = open_locked(&f).unwrap();
        assert!(std::fs::OpenOptions::new().write(true).open(&f).is_err());
        assert!(System.verify(&f).is_ok()); // la comprobación sí puede leerlo
        drop(_h);
        let _ = std::fs::remove_dir_all(&d);
    }
}
