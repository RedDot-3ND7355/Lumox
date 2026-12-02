//! What setup does: unpack lumox.exe, make sure the Visual C++ runtime is
//! there, add shortcuts, and register Lumox with Windows (Apps list, and as a
//! browser you can make the default). And the reverse, for uninstalling.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

/// lumox.exe and its GStreamer DLLs, deflate-compressed by build.rs (see its
/// header for the layout).
static PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.deflate"));
const PAYLOAD_SIZE: &str = env!("LUMOX_PAYLOAD_SIZE");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
pub struct Progress {
    /// 0..=100.
    pub pct: f32,
    /// Which of the four steps is running.
    pub step: usize,
    pub done: bool,
    pub error: Option<String>,
    /// Something worth mentioning that didn't stop setup.
    pub note: Option<String>,
    /// The Visual C++ runtime: "present", "installed" or "failed".
    pub vc: Option<String>,
}

pub type Shared = Arc<Mutex<Progress>>;

#[derive(Clone)]
pub struct Options {
    pub dir: PathBuf,
    pub desktop: bool,
    pub default_browser: bool,
    pub launch: bool,
}

pub fn default_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\"))
        .join("Programs")
        .join("Lumox")
}

fn set(p: &Shared, pct: f32, step: usize) {
    if let Ok(mut g) = p.lock() {
        g.pct = pct;
        g.step = step;
    }
}

/// Run a program without a console window flashing up.
fn quiet(program: &str) -> Command {
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn reg_add(key: &str, name: Option<&str>, value: &str, kind: &str) {
    let mut c = quiet("reg");
    c.args(["add", key]);
    match name {
        Some(n) => c.args(["/v", n]),
        None => c.arg("/ve"),
    };
    let _ = c.args(["/t", kind, "/d", value, "/f"]).status();
}

fn reg_delete(key: &str) {
    let _ = quiet("reg").args(["delete", key, "/f"]).status();
}

fn powershell(script: &str) -> bool {
    quiet("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn start_menu() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join("Microsoft\\Windows\\Start Menu\\Programs"))
}

fn desktop() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Desktop"))
}

fn shortcut(link: &Path, target: &Path, dir: &Path) -> bool {
    powershell(&format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut({}); $s.TargetPath={}; $s.WorkingDirectory={}; $s.IconLocation={}; $s.Description='Lumox browser'; $s.Save()",
        ps_quote(&link.to_string_lossy()),
        ps_quote(&target.to_string_lossy()),
        ps_quote(&dir.to_string_lossy()),
        ps_quote(&format!("{},0", target.to_string_lossy())),
    ))
}

fn vc_runtime_present() -> bool {
    let sys = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"]
        .iter()
        .all(|f| sys.join("System32").join(f).exists())
}

/// Download Microsoft's Visual C++ runtime installer and run it (it asks
/// Windows for permission itself).
fn install_vc_runtime() -> Result<(), String> {
    let url = "https://aka.ms/vs/17/release/vc_redist.x64.exe";
    let path = std::env::temp_dir().join("lumox_vc_redist.x64.exe");
    let resp = ureq::get(url).call().map_err(|e| e.to_string())?;
    let mut body = Vec::new();
    resp.into_body()
        .into_reader()
        .read_to_end(&mut body)
        .map_err(|e| e.to_string())?;
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    let ok = powershell(&format!(
        "Start-Process -FilePath {} -ArgumentList '/install','/quiet','/norestart' -Verb RunAs -Wait",
        ps_quote(&path.to_string_lossy())
    ));
    let _ = std::fs::remove_file(&path);
    if ok && vc_runtime_present() {
        Ok(())
    } else {
        Err("The Visual C++ runtime wasn't installed".into())
    }
}

pub fn install(opts: Options, p: Shared) {
    let result = run_install(&opts, &p);
    if let Ok(mut g) = p.lock() {
        match result {
            Ok(()) => {
                g.pct = 100.0;
                g.done = true;
            }
            Err(e) => g.error = Some(e),
        }
    }
}

/// Files older Lumox versions installed that are no longer shipped.
/// OpenH264: Cisco's patent licence only covers copies downloaded from
/// Cisco, so Lumox no longer bundles it (H.264 plays through Windows).
const OBSOLETE: &[&str] = &["gstopenh264.dll"];
/// Name starts of obsolete files whose exact names vary by version.
const OBSOLETE_PREFIXES: &[&str] = &["openh264"];

fn run_install(opts: &Options, p: &Shared) -> Result<(), String> {
    // Files in use can't be replaced: ask open Lumox windows to close (they
    // save on the way out), then make sure they're gone.
    if opts.dir.join("lumox.exe").exists() {
        let _ = quiet("taskkill").args(["/IM", "lumox.exe"]).status();
        std::thread::sleep(std::time::Duration::from_millis(2500));
        let _ = quiet("taskkill").args(["/IM", "lumox.exe", "/F"]).status();
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let size: u64 = PAYLOAD_SIZE.parse().unwrap_or(0);
    if PAYLOAD.is_empty() || size == 0 {
        return Err(
            "This setup was built without Lumox inside. Download LumoxSetup from the latest build."
                .into(),
        );
    }
    // 1. Copy Lumox (lumox.exe and the media DLLs beside it).
    set(p, 0.0, 0);
    std::fs::create_dir_all(&opts.dir)
        .map_err(|e| format!("Couldn't create {}: {e}", opts.dir.display()))?;
    let exe = opts.dir.join("lumox.exe");
    let mut dec = flate2::read::DeflateDecoder::new(PAYLOAD);
    let mut buf = vec![0u8; 1 << 20];
    let mut written = 0u64;
    let mut names: Vec<String> = Vec::new();
    loop {
        let mut len = [0u8; 2];
        match dec.read_exact(&mut len) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.to_string()),
        }
        let mut name = vec![0u8; u16::from_le_bytes(len) as usize];
        dec.read_exact(&mut name).map_err(|e| e.to_string())?;
        let name = String::from_utf8_lossy(&name).to_string();
        if name.contains(['/', '\\']) || name.contains("..") {
            return Err("This setup is damaged. Download LumoxSetup again.".into());
        }
        let mut size_bytes = [0u8; 8];
        dec.read_exact(&mut size_bytes).map_err(|e| e.to_string())?;
        let mut left = u64::from_le_bytes(size_bytes);
        let target = opts.dir.join(&name);
        let mut out = std::fs::File::create(&target).map_err(|e| {
            format!("Couldn't write {name} ({e}). If Lumox is open, close it and try again.")
        })?;
        while left > 0 {
            let want = (left as usize).min(buf.len());
            let n = dec.read(&mut buf[..want]).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("This setup is damaged. Download LumoxSetup again.".into());
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            left -= n as u64;
            written += n as u64;
            set(p, 60.0 * written as f32 / size as f32, 0);
        }
        names.push(name);
    }
    // Files an older version installed that this one no longer ships (such as
    // a dropped GStreamer plugin): remove them, or they'd still be loaded.
    if let Ok(old) = std::fs::read_to_string(opts.dir.join("files.txt")) {
        for name in old.lines().map(str::trim).filter(|n| !n.is_empty()) {
            if !name.contains(['/', '\\'])
                && !name.contains("..")
                && !names.iter().any(|n| n.eq_ignore_ascii_case(name))
            {
                let _ = std::fs::remove_file(opts.dir.join(name));
            }
        }
    }
    // Left by versions from before files.txt tracked them.
    for name in OBSOLETE {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            let _ = std::fs::remove_file(opts.dir.join(name));
        }
    }
    if let Ok(entries) = std::fs::read_dir(&opts.dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if OBSOLETE_PREFIXES.iter().any(|p| lower.starts_with(p))
                && lower.ends_with(".dll")
                && !names.iter().any(|n| n.eq_ignore_ascii_case(&name))
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    // What uninstall removes.
    let _ = std::fs::write(opts.dir.join("files.txt"), names.join("\r\n"));

    // 2. Visual C++ runtime.
    set(p, 62.0, 1);
    let vc = if vc_runtime_present() {
        "present"
    } else {
        match install_vc_runtime() {
            Ok(()) => "installed",
            Err(e) => {
                if let Ok(mut g) = p.lock() {
                    g.note = Some(format!(
                        "{e}. If Lumox doesn't start, install \"Microsoft Visual C++ Redistributable (x64)\" from Microsoft."
                    ));
                }
                "failed"
            }
        }
    };
    if let Ok(mut g) = p.lock() {
        g.vc = Some(vc.into());
    }

    // 3. Shortcuts, and the uninstaller.
    set(p, 80.0, 2);
    let uninstaller = opts.dir.join("Uninstall Lumox.exe");
    if let Ok(me) = std::env::current_exe() {
        if me != uninstaller {
            let _ = std::fs::copy(&me, &uninstaller);
        }
    }
    if let Some(menu) = start_menu() {
        shortcut(&menu.join("Lumox.lnk"), &exe, &opts.dir);
    }
    if opts.desktop {
        if let Some(d) = desktop() {
            shortcut(&d.join("Lumox.lnk"), &exe, &opts.dir);
        }
    }

    // 4. Register with Windows.
    set(p, 90.0, 3);
    let e = exe.to_string_lossy().to_string();
    let un = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Lumox";
    reg_add(un, Some("DisplayName"), "Lumox", "REG_SZ");
    reg_add(un, Some("DisplayVersion"), VERSION, "REG_SZ");
    reg_add(un, Some("Publisher"), "Lumox", "REG_SZ");
    reg_add(un, Some("DisplayIcon"), &format!("{e},0"), "REG_SZ");
    reg_add(
        un,
        Some("InstallLocation"),
        &opts.dir.to_string_lossy(),
        "REG_SZ",
    );
    reg_add(
        un,
        Some("UninstallString"),
        &format!("\"{}\" --uninstall", uninstaller.to_string_lossy()),
        "REG_SZ",
    );
    reg_add(un, Some("NoModify"), "1", "REG_DWORD");
    reg_add(un, Some("NoRepair"), "1", "REG_DWORD");
    reg_add(
        un,
        Some("EstimatedSize"),
        &(size / 1024).to_string(),
        "REG_DWORD",
    );

    let cls = "HKCU\\Software\\Classes\\LumoxHTML";
    reg_add(cls, None, "Lumox HTML Document", "REG_SZ");
    reg_add(
        &format!("{cls}\\DefaultIcon"),
        None,
        &format!("{e},0"),
        "REG_SZ",
    );
    reg_add(
        &format!("{cls}\\shell\\open\\command"),
        None,
        &format!("\"{e}\" \"%1\""),
        "REG_SZ",
    );
    let cl = "HKCU\\Software\\Clients\\StartMenuInternet\\Lumox";
    reg_add(cl, None, "Lumox", "REG_SZ");
    reg_add(
        &format!("{cl}\\DefaultIcon"),
        None,
        &format!("{e},0"),
        "REG_SZ",
    );
    reg_add(
        &format!("{cl}\\shell\\open\\command"),
        None,
        &format!("\"{e}\""),
        "REG_SZ",
    );
    let cap = format!("{cl}\\Capabilities");
    reg_add(&cap, Some("ApplicationName"), "Lumox", "REG_SZ");
    reg_add(
        &cap,
        Some("ApplicationDescription"),
        "A fast, private browser in neon liquid glass",
        "REG_SZ",
    );
    reg_add(&cap, Some("ApplicationIcon"), &format!("{e},0"), "REG_SZ");
    for proto in ["http", "https"] {
        reg_add(
            &format!("{cap}\\URLAssociations"),
            Some(proto),
            "LumoxHTML",
            "REG_SZ",
        );
    }
    for ext in [".htm", ".html", ".pdf"] {
        reg_add(
            &format!("{cap}\\FileAssociations"),
            Some(ext),
            "LumoxHTML",
            "REG_SZ",
        );
    }
    reg_add(
        &format!("{cap}\\StartMenu"),
        Some("StartMenuInternet"),
        "Lumox",
        "REG_SZ",
    );
    reg_add(
        "HKCU\\Software\\RegisteredApplications",
        Some("Lumox"),
        "Software\\Clients\\StartMenuInternet\\Lumox\\Capabilities",
        "REG_SZ",
    );
    set(p, 100.0, 3);
    Ok(())
}

/// After setup: open Windows' default-apps page for Lumox (Windows asks the
/// user to confirm a new default browser) and/or start Lumox.
pub fn finish(opts: &Options) {
    if opts.default_browser {
        // `start` hands the settings link to Windows (explorer.exe opened a
        // folder instead).
        let _ = quiet("cmd")
            .args([
                "/C",
                "start",
                "",
                "ms-settings:defaultapps?registeredAppUser=Lumox",
            ])
            .spawn();
    }
    if opts.launch {
        let _ = Command::new(opts.dir.join("lumox.exe"))
            .current_dir(&opts.dir)
            .spawn();
    }
}

/// Where Lumox is installed (from its Apps entry), else the default folder.
/// Where Lumox is already installed (from its Apps & features entry), so an
/// update goes to the same folder.
pub fn existing_install() -> Option<PathBuf> {
    let out = quiet("reg")
        .args([
            "query",
            "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Lumox",
            "/v",
            "InstallLocation",
        ])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.contains("InstallLocation"))?;
    let value = line.split("REG_SZ").nth(1)?.trim().trim_matches('"');
    let dir = PathBuf::from(value);
    dir.join("lumox.exe").exists().then_some(dir)
}

pub fn installed_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .filter(|d| d.join("lumox.exe").exists())
        .unwrap_or_else(default_dir)
}

pub fn uninstall(dir: PathBuf, remove_data: bool, p: Shared) {
    set(&p, 10.0, 0);
    let _ = quiet("taskkill").args(["/IM", "lumox.exe", "/F"]).status();
    for link in [
        start_menu().map(|m| m.join("Lumox.lnk")),
        desktop().map(|d| d.join("Lumox.lnk")),
    ]
    .into_iter()
    .flatten()
    {
        let _ = std::fs::remove_file(link);
    }
    set(&p, 40.0, 1);
    reg_delete("HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Lumox");
    reg_delete("HKCU\\Software\\Classes\\LumoxHTML");
    reg_delete("HKCU\\Software\\Clients\\StartMenuInternet\\Lumox");
    let _ = quiet("reg")
        .args([
            "delete",
            "HKCU\\Software\\RegisteredApplications",
            "/v",
            "Lumox",
            "/f",
        ])
        .status();
    set(&p, 70.0, 2);
    let _ = std::fs::remove_file(dir.join("lumox.exe"));
    // The media DLLs installed beside lumox.exe (listed by setup).
    if let Ok(list) = std::fs::read_to_string(dir.join("files.txt")) {
        for name in list.lines().map(str::trim).filter(|n| !n.is_empty()) {
            if !name.contains(['/', '\\']) && !name.contains("..") {
                let _ = std::fs::remove_file(dir.join(name));
            }
        }
    }
    let _ = std::fs::remove_file(dir.join("files.txt"));
    if remove_data {
        if let Some(data) = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Lumox"))
        {
            let _ = std::fs::remove_dir_all(data);
        }
    }
    if let Ok(mut g) = p.lock() {
        g.pct = 100.0;
        g.step = 3;
        g.done = true;
    }
}

/// The uninstaller runs from the folder it removes: delete it (and the
/// folder) a moment after it closes.
pub fn remove_self(dir: &Path) {
    let me = std::env::current_exe().unwrap_or_default();
    let mut cmd = quiet("cmd");
    // Raw: cmd doesn't understand the \" escaping Rust adds around quotes.
    let line = format!(
        "/C ping 127.0.0.1 -n 3 > nul & del /f /q \"{}\" & rmdir /q \"{}\"",
        me.to_string_lossy(),
        dir.to_string_lossy()
    );
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(&mut cmd, line);
    #[cfg(not(windows))]
    cmd.arg(line);
    let _ = cmd.spawn();
}
