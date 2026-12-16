# Builds Lumox on your own PC, the same way .github/workflows/windows.yml does.
# Keep this file in the Lumox folder, next to Cargo.toml.
#
#   .\build-local.ps1 -Setup     install the build tools (one time)
#   .\build-local.ps1 -Run       build, then start Lumox
#   .\build-local.ps1 -Check     only look for compile errors (fastest)
#   .\build-local.ps1 -Release   the fully optimised build CI makes (slow)
#
# Result: target\local\<quick|release>\lumox.exe   Log: target\build.log
param([switch]$Setup, [switch]$Run, [switch]$Check, [switch]$Release)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"   # downloads are very slow with it on
Set-Location $PSScriptRoot
if (-not (Test-Path "Cargo.toml")) { throw "Put this script in the Lumox folder, next to Cargo.toml." }

$gstVersion = "1.22.8"
$gstDir = Join-Path $env:LOCALAPPDATA "LumoxBuild\gstreamer-$gstVersion"
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Step([string]$text) { Write-Host "`n== $text" -ForegroundColor Magenta }

function Update-Path {
    $env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" +
        [Environment]::GetEnvironmentVariable("Path", "User") + ";" + $env:Path
    # winget doesn't always put these on PATH.
    $extra = "$env:USERPROFILE\.cargo\bin", "$env:ProgramFiles\LLVM\bin", "$env:ProgramFiles\NASM", "$env:LOCALAPPDATA\bin\NASM"
    foreach ($dir in $extra) { if (Test-Path $dir) { $env:Path = "$dir;$env:Path" } }
}

function Find-VS {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (-not (Test-Path $vswhere)) { return $null }
    & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find "VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe" |
        Select-Object -First 1
}

# ---------------------------------------------------------------- tools
Update-Path
if ($Setup) {
    Step "Installing build tools (Windows will ask for permission)"
    if (-not (Find-VS)) {
        winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-source-agreements --accept-package-agreements --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --add Microsoft.VisualStudio.Component.VC.ATL --includeRecommended"
    }
    $tools = [ordered]@{ rustup = "Rustlang.Rustup"; uv = "astral-sh.uv"; clang = "LLVM.LLVM"; nasm = "NASM.NASM" }
    foreach ($cmd in $tools.Keys) {
        if (-not (Get-Command $cmd -ErrorAction SilentlyContinue)) {
            winget install --id $tools[$cmd] -e --accept-source-agreements --accept-package-agreements
        }
    }
    Update-Path
    rustup toolchain install stable-x86_64-pc-windows-msvc --profile minimal
    if ($LASTEXITCODE) { throw "rustup couldn't install Rust" }
    Write-Host "`nIf anything above failed, fix that first, then run: .\build-local.ps1 -Run"
}

$missing = @()
foreach ($cmd in "rustup", "cargo", "uv", "clang", "nasm") {
    if (-not (Get-Command $cmd -ErrorAction SilentlyContinue)) { $missing += $cmd }
}
$dumpbin = Find-VS
if (-not $dumpbin) { $missing += "Visual Studio C++ tools" }
if ($missing) { throw "Missing: $($missing -join ', '). Run .\build-local.ps1 -Setup, then open a new terminal." }
if ($Setup -and -not ($Run -or $Check -or $Release)) { return }

$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
$clangDir = Split-Path (Get-Command clang).Source
if (Test-Path "$clangDir\libclang.dll") { $env:LIBCLANG_PATH = $clangDir }
# Same as CI: lets a slightly older Clang work with a newer Visual Studio.
$env:BINDGEN_EXTRA_CLANG_ARGS = "-D_ALLOW_COMPILER_AND_STL_VERSION_MISMATCH"
$env:CXXFLAGS = "-D_ALLOW_COMPILER_AND_STL_VERSION_MISMATCH"

# ---------------------------------------------------------------- GStreamer
$gstDone = Join-Path $gstDir "unpacked.txt"
if (-not (Test-Path $gstDone)) {
    Step "Downloading GStreamer $gstVersion (one time)"
    New-Item -ItemType Directory -Force $gstDir | Out-Null
    $base = "https://github.com/servo/servo-build-deps/releases/download/msvc-deps"
    foreach ($m in "gstreamer-1.0-msvc-x86_64-$gstVersion.msi", "gstreamer-1.0-devel-msvc-x86_64-$gstVersion.msi") {
        $msi = Join-Path $env:TEMP $m
        Invoke-WebRequest "$base/$m" -OutFile $msi -UseBasicParsing
        # /a only unpacks the files; nothing is installed on the system.
        $p = Start-Process msiexec -ArgumentList "/a `"$msi`" /qn TARGETDIR=`"$gstDir`"" -Wait -PassThru
        if ($p.ExitCode -ne 0) { throw "Couldn't unpack $m (msiexec error $($p.ExitCode))" }
    }
    [IO.File]::WriteAllText($gstDone, $gstVersion)
}
$ffi = Get-ChildItem $gstDir -Recurse -Filter ffi-7.dll | Select-Object -First 1
if (-not $ffi) { throw "GStreamer looks broken. Delete $gstDir and run this again." }
$gst = $ffi.Directory.Parent.FullName
$env:GSTREAMER_1_0_ROOT_MSVC_X86_64 = "$gst\"
$env:PKG_CONFIG_PATH = "$gst\lib\pkgconfig"
$env:Path = "$gst\bin;$env:Path"
if (-not (Get-Command pkg-config -ErrorAction SilentlyContinue)) {
    throw "pkg-config is missing. Run: winget install --id bloodrock.pkg-config-lite -e   then open a new terminal."
}

# ---------------------------------------------------------------- patched crates
# The two fixes CI makes to Servo's crates. They're only redone when the
# crate's version changes, so later builds don't recompile them.
$patchDir = Join-Path $PSScriptRoot "patched"
$config = "patched\lumox-local.toml"   # relative: no spaces to quote
$crates = "servo-net", "servo-media-gstreamer"

function Get-LockVersion([string]$name) {
    $lock = [IO.File]::ReadAllText((Join-Path $PSScriptRoot "Cargo.lock"))
    $m = [regex]::Match($lock, "name = `"$([regex]::Escape($name))`"\r?\nversion = `"([^`"]+)`"")
    if (-not $m.Success) { throw "$name isn't in Cargo.lock" }
    $m.Groups[1].Value
}

function Copy-Patched([string]$name, [string]$version) {
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
    $src = Get-ChildItem "$cargoHome\registry\src" -Directory |
        ForEach-Object { Join-Path $_.FullName "$name-$version" } |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $src) { throw "Couldn't find the source of $name $version" }
    $dest = Join-Path $patchDir $name
    if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
    Copy-Item -Recurse $src $dest

    $changed = $false
    foreach ($f in Get-ChildItem -Recurse $dest -Filter *.rs) {
        $code = [IO.File]::ReadAllText($f.FullName)
        $new = $code
        if ($name -eq "servo-net") {
            # YouTube sends HTTP/2 headers larger than Servo accepts.
            if ($code -match 'http2_max_header_list_size\s*\(') {
                $new = [regex]::Replace($code, 'http2_max_header_list_size\s*\([^)]*\)', 'http2_max_header_list_size(65536)')
            } else {
                $new = [regex]::Replace($code, 'http1_title_case_headers\s*\(\s*true\s*\)', 'http1_title_case_headers(true).http2_max_header_list_size(65536)')
            }
        } else {
            # Choosing a camera for WebRTC crashes the page without this.
            $new = [regex]::Replace($new, '\.set_property\(\s*("[^"]+")\s*,\s*("[^"]*")\s*\)', '.set_property_from_str($1, $2)')
            $new = [regex]::Replace($new, '\.property\(\s*("[^"]+")\s*,\s*("[^"]*")\s*\)', '.property_from_str($1, $2)')
        }
        if ($new -cne $code) {
            [IO.File]::WriteAllText($f.FullName, $new, $utf8)
            $changed = $true
        }
    }
    if (-not $changed) { throw "The fix for $name $version no longer applies. Ask Claude to update it." }
}

$marker = Join-Path $patchDir "versions.txt"
$ready = (Test-Path $config) -and (Test-Path $marker)
foreach ($c in $crates) { if (-not (Test-Path "$patchDir\$c\Cargo.toml")) { $ready = $false } }

Step "Fetching crates"
if ($ready) { cargo fetch --config $config } else { cargo fetch }
if ($LASTEXITCODE) { throw "cargo fetch failed" }
$want = ($crates | ForEach-Object { "$_ $(Get-LockVersion $_)" }) -join "`n"
if (-not $ready -or [IO.File]::ReadAllText($marker) -ne $want) {
    if ($ready) {
        # Versions moved: fetch the originals again, without the old copies.
        cargo fetch
        if ($LASTEXITCODE) { throw "cargo fetch failed" }
        $want = ($crates | ForEach-Object { "$_ $(Get-LockVersion $_)" }) -join "`n"
    }
    Step "Patching Servo's crates"
    New-Item -ItemType Directory -Force $patchDir | Out-Null
    if (Test-Path $marker) { Remove-Item $marker }
    $toml = "[patch.crates-io]`n"
    foreach ($c in $crates) {
        Copy-Patched $c (Get-LockVersion $c)
        $toml += "$c = { path = '$(Join-Path $patchDir $c)' }`n"
    }
    # "quick" skips the slow whole-program optimisation.
    $toml += "`n[profile.quick]`ninherits = `"release`"`nlto = `"off`"`ncodegen-units = 16`nincremental = true`n"
    [IO.File]::WriteAllText((Join-Path $PSScriptRoot $config), $toml, $utf8)
    [IO.File]::WriteAllText($marker, $want, $utf8)
}

# ---------------------------------------------------------------- build
$buildProfile = if ($Release) { "release" } else { "quick" }
$verb = if ($Check) { "check" } else { "build" }
$out = "target\local\$buildProfile"
if (-not $Check -and (Test-Path "$out\lumox.exe")) {
    $exe = (Resolve-Path "$out\lumox.exe").Path
    if (Get-Process lumox -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) {
        throw "This build of Lumox is still open. Close it and run this again."
    }
}

Step "cargo $verb ($buildProfile)"
New-Item -ItemType Directory -Force target | Out-Null
$log = New-Object System.IO.StreamWriter((Join-Path $PSScriptRoot "target\build.log"), $false, $utf8)
$log.AutoFlush = $true
$clock = [Diagnostics.Stopwatch]::StartNew()
try {
    # Through cmd, so Windows PowerShell doesn't treat cargo's output as errors.
    cmd /c "cargo $verb --profile $buildProfile --target-dir target --config $config 2>&1" |
        ForEach-Object { Write-Host $_; $log.WriteLine($_) }
    $code = $LASTEXITCODE
} finally { $log.Close() }
if ($code) { throw "The build failed. The errors are in target\build.log: send that file to Claude." }
Write-Host ("Done in {0:n1} minutes" -f $clock.Elapsed.TotalMinutes) -ForegroundColor Green
if ($Check) { return }

# ---------------------------------------------------------------- DLLs beside lumox.exe
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item "target\$buildProfile\lumox.exe" $out -Force
foreach ($angle in "libEGL.dll", "libGLESv2.dll") {
    $f = Get-ChildItem "target\$buildProfile\build" -Recurse -Filter $angle |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $f) { throw "$angle wasn't built" }
    Copy-Item $f.FullName $out -Force
}

# The media plugins come from CI's own list, so the two can't drift apart.
$workflow = [IO.File]::ReadAllText((Join-Path $PSScriptRoot ".github\workflows\windows.yml"))
$list = [regex]::Match($workflow, '(?m)^\s*\$plugins = (.+)$').Groups[1].Value
$plugins = [regex]::Matches($list, '"(gst[^"]+)"') | ForEach-Object { $_.Groups[1].Value }
if (-not $plugins) { throw "Couldn't read the media plugin list from windows.yml" }
$dllMarker = "target\local\$buildProfile-dlls.txt"
$dllKey = "$gstVersion $($plugins -join ' ')"
if (-not (Test-Path $dllMarker) -or [IO.File]::ReadAllText((Resolve-Path $dllMarker).Path) -ne $dllKey) {
    Step "Gathering media DLLs (one time)"
    $sources = @($plugins | ForEach-Object { "$gst\lib\gstreamer-1.0\$_.dll" })
    $sources += "$gst\bin\libsoup-3.0-0.dll", "$gst\bin\libsoup-2.4-1.dll", "$gst\lib\gio\modules\gioopenssl.dll"
    foreach ($s in $sources) { if (Test-Path $s) { Copy-Item $s $out -Force } else { Write-Host "  not in GStreamer: $s" } }
    # Then every DLL those need, and the ones those need in turn.
    $queue = New-Object System.Collections.Queue
    Get-ChildItem $out | Where-Object { $_.Extension -in ".exe", ".dll" } | ForEach-Object { $queue.Enqueue($_.FullName) }
    $seen = @{}
    while ($queue.Count -gt 0) {
        foreach ($line in (& $dumpbin /nologo /dependents $queue.Dequeue())) {
            $name = $line.Trim()
            if ($name -notmatch '\.dll$' -or $seen.ContainsKey($name)) { continue }
            $seen[$name] = $true
            if ((Test-Path "$gst\bin\$name") -and -not (Test-Path "$out\$name")) {
                Copy-Item "$gst\bin\$name" $out
                $queue.Enqueue("$out\$name")
            }
        }
    }
    [IO.File]::WriteAllText((Join-Path $PSScriptRoot $dllMarker), $dllKey, $utf8)
}

Write-Host "`nLumox is ready: $out\lumox.exe" -ForegroundColor Green
if ($Run) { Start-Process (Resolve-Path "$out\lumox.exe").Path -WorkingDirectory (Resolve-Path $out).Path }
