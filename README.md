# Lumox

A Chromium-class browser built in Rust, rendered by [Servo](https://servo.org).

**Status: step 5.** A native window with:

- **Tabs** – a pill tab strip; the active tab glows and has a beam of light
  running around its edge. `+` opens a new tab, `×` closes one, and links that
  open a new window (`target="_blank"`) open as tabs.
- **Neon address bar** – a capsule with a travelling spectrum beam (it speeds
  up while a page loads) and a glow when focused. Type a URL, a bare domain
  (`example.com`) or search words (DuckDuckGo).
- **Back / forward / reload**, mouse and keyboard input to pages, scrolling.
- **Lumox new-tab page** built in.
- **Liquid sidebar** (left edge, auto-hides; pin to keep it open):
  - **Control** – RAM saver (cap on loaded tabs) and CPU limiter (lower priority)
  - **Cleaner** – clear cache, cookies, site storage
  - **Tab freezer** – unloads idle background tabs; they reload when opened
  - **Shields** – ad/tracker blocking and crypto-mining protection, with counters
- **Password manager** (sidebar key icon or the ⋮ menu): glass window with liquid
  tabs (All / Weak / Reused), add / edit / delete, show & copy, strong password
  generator and a weak/reused checkup. Saved to
  `%LOCALAPPDATA%\Lumox\passwords.vault`, encrypted with Windows DPAPI.
- **History** (sidebar clock icon, ⋮ menu or `Ctrl+H`): glass window grouped by
  time, search, click to reopen, remove entries, clear all; saved as `history.json`
- **Settings are remembered** between launches (`settings.json`)
- **⋮ menu** – new tab, password manager, history, cleaner, tab freezer, shields, sidebar pin

Shortcuts: `Ctrl+T` new tab · `Ctrl+W` close tab · `Ctrl+L` / `Alt+D` address bar ·
`Ctrl+R` reload · mouse back/forward buttons.

## Windows setup (one time)

### Visual Studio 2026 (or 2022)
In the **Visual Studio Installer → Modify**:
1. Workload: **Desktop development with C++** (brings the MSVC compiler and a Windows SDK).
2. Individual components:
   - **Windows 11 SDK** (or Windows 10 SDK 10.0.19041.0 or newer)
   - **C++ ATL** for the installed build tools
   - If the build complains about missing v143 tools: **MSVC v143 – VS 2022 C++ x64/x86 build tools**
     (VS 2026 can install these side by side).

### Rust
Install with [rustup](https://rustup.rs) and make sure the 64-bit MSVC host is the default:
```powershell
rustup set default-host x86_64-pc-windows-msvc
rustup default stable
```

### Helpers
```powershell
winget install --id=astral-sh.uv -e
winget install --id=LLVM.LLVM -e
winget install --id=NASM.NASM -e
```
(LLVM and NASM are needed by some of Servo's native dependencies. Restart the
terminal afterwards so they're on `PATH`.)

## Build and run

`build-local.ps1` follows the same steps as CI: it downloads GStreamer, applies the
fixes to Servo's crates and puts the media DLLs beside `lumox.exe`. A plain
`cargo build` skips all of that.

```powershell
powershell -ExecutionPolicy Bypass -File .\build-local.ps1 -Setup    # install missing tools (one time)
powershell -ExecutionPolicy Bypass -File .\build-local.ps1 -Run      # build and start Lumox
powershell -ExecutionPolicy Bypass -File .\build-local.ps1 -Check    # only look for compile errors
powershell -ExecutionPolicy Bypass -File .\build-local.ps1 -Release  # fully optimised build, like CI
```

Lumox ends up in `target\local\quick` (or `release`); the log is `target\build.log`.

The first build compiles all of Servo: expect a long wait. Later builds are fast.

## Continuous build

`.github/workflows/windows.yml` builds Lumox on GitHub's Windows machines on every
push and uploads `lumox.exe` as a downloadable artifact.

## Project layout

```
lumox/
├─ Cargo.toml
├─ src/main.rs       window, tabs, input routing, Servo delegate
├─ src/ui.rs         Lumox chrome (egui): tab pills, address bar, glow + beam effects
├─ src/newtab.rs     built-in new-tab page, address-bar input → URL
├─ src/sidebar.rs    liquid sidebar: rail, panels, neon widgets
├─ src/shields.rs    ad blocker + crypto-mining protection (adblock-rust)
├─ src/passwords.rs  password manager window
├─ src/vault.rs      encrypted password storage (DPAPI)
├─ src/history.rs    browsing history store
├─ src/history_window.rs  history window
├─ src/storage.rs    data folder + JSON load/save
├─ src/settings.rs   feature switches (saved) and live counters
├─ src/system.rs     OS helpers (process priority)
├─ src/keyutils.rs   winit → Servo keyboard events (from servoshell, MPL-2.0)
└─ filters/          bundled filter lists
```

## Credits

Lumox's rendering setup and keyboard handling are adapted from Servo's
`servoshell` (MPL-2.0).

## Filter lists

`filters/` bundles snapshots of [EasyList and EasyPrivacy](https://easylist.to)
(dual-licensed GPL-3.0-or-later / CC BY-SA 3.0) and the
[NoCoin list](https://github.com/hoshsadiq/adblock-nocoin-list) (MIT), used by the
built-in ad blocker and crypto-mining protection.

## Fonts

`assets/fonts/` bundles [Inter](https://github.com/rsms/inter) and
[JetBrains Mono](https://github.com/JetBrains/JetBrainsMono), both under the
SIL Open Font License 1.1 (license files alongside).

## License

Lumox's source code is licensed under the [Mozilla Public License 2.0](LICENSE).
The Lumox name, logo and artwork are not covered by that license: see
[BRAND.md](BRAND.md). Bundled third-party software keeps its own licenses;
every build ships them in `THIRD-PARTY-NOTICES.txt` (Settings › About ›
Open-source licenses).

Privacy: Lumox has no accounts, analytics or telemetry. See [PRIVACY.md](PRIVACY.md).
