# Lumox

A Chromium-class browser built in Rust, rendered by [Servo](https://servo.org).

**Status: step 2.** A native window with:

- **Tabs** – a pill tab strip; the active tab glows and has a beam of light
  running around its edge. `+` opens a new tab, `×` closes one, and links that
  open a new window (`target="_blank"`) open as tabs.
- **Neon address bar** – a capsule with a travelling spectrum beam (it speeds
  up while a page loads) and a glow when focused. Type a URL, a bare domain
  (`example.com`) or search words (DuckDuckGo).
- **Back / forward / reload**, mouse and keyboard input to pages, scrolling.
- **Lumox new-tab page** built in.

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

```powershell
cargo run --release
cargo run --release -- example.com
```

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
└─ src/keyutils.rs   winit → Servo keyboard events (from servoshell, MPL-2.0)
```

## Credits

Lumox's rendering setup and keyboard handling are adapted from Servo's
`servoshell` (MPL-2.0).
