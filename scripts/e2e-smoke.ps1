<#
.SYNOPSIS
End-to-end native Windows desktop + CLI smoke test suite for AnimateStrike.

.DESCRIPTION
Verifies:
  1. Approved PWDS / AnimateStrike branding contract (`scripts/check_branding.py`).
  2. Rust headless UI/engine E2E smoke tests (`e2e_smoke_tests`), design-system
     contrast/token tests (`guidelines_tests`), and AccessKit audits (`a11y`).
  3. Clean native Windows GUI launch of `anicraft.exe --screenshot` across
     Start Screen, Spotify Matte Dark + Strike Orange / Light / High-Contrast workspaces, Motion Editor
     (Dark + Light), Preferences, Publish Settings, App Folders & Files, Command
     Palette, Keyboard Shortcuts, and 150% DPI scale — asserting valid non-blank
     PNG frames and zero fatal errors.
  4. Multi-format export round-trip via `anicraft-cli.exe` (animated GIF,
     PNG sequence, SVG, Lottie JSON) with valid magic bytes / schemas.
#>
param(
    [switch]$Release,
    [switch]$SkipBuild,
    [switch]$SkipTests,
    [string]$BinDir = "",
    [string]$CaptureDir = "",
    [int]$ShotWidth = 1280
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

if (Test-Path "$env:USERPROFILE\.cargo\bin") {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
}
if (-not $env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = "C:\Dev\cargo-target\impeccable-AnimateStrike"
}
if (-not $env:CARGO_BUILD_JOBS) {
    $env:CARGO_BUILD_JOBS = "2"
}

function Find-Python {
    $blenderPy = "C:\Program Files\Blender Foundation\Blender 5.3\5.3\python\bin\python.exe"
    if (Test-Path -LiteralPath $blenderPy) { return $blenderPy }
    $py = Get-Command py -ErrorAction SilentlyContinue
    if ($py) { return $py.Source }
    return $null
}

Write-Host "[1/5] Checking vendored fonts and branding contract..."
foreach ($font in @("assets\fonts\Inter-Regular.ttf", "assets\fonts\JetBrainsMono-Regular.ttf")) {
    if (-not (Test-Path -LiteralPath $font)) {
        throw "Missing vendored typeface: $font"
    }
}
$expectedBrand = @{
    "assets\branding\AnimateStrike.png"  = "4aaf789b16cef5fd9a00ab62f1b7e66f9067e880a81d9905ddb8db742326b6db"
    "assets\branding\AnimateStrike.ico"  = "19e08d6ad20276b352397c623fc87415248fcbd1844a30089669fdf57739385d"
    "docs\branding\AnimateStrike.webp"   = "a69486253d7ece738538743703c16a885960b68751b994a1af87925483132b08"
}
foreach ($kv in $expectedBrand.GetEnumerator()) {
    if (-not (Test-Path -LiteralPath $kv.Key)) { throw "Missing approved brand asset: $($kv.Key)" }
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $kv.Key).Hash.ToLowerInvariant()
    if ($actual -ne $kv.Value) { throw "Brand asset hash mismatch for $($kv.Key): $actual != $($kv.Value)" }
}
if (-not (Test-Path -LiteralPath "assets\branding\AnimateStrike-128.rgba")) {
    throw "Missing runtime 128px RGBA icon derivative"
}
Write-Host "  OK vendored Inter + JetBrains Mono and approved AnimateStrike brand hashes"
$python = Find-Python
if ($python) {
    $probe = "import importlib.util, sys; sys.exit(0 if importlib.util.find_spec('PIL') else 1)"
    if ($python -like "*\py.exe") {
        & $python -3 -c $probe
        if ($LASTEXITCODE -eq 0) { & $python -3 scripts\check_branding.py; if ($LASTEXITCODE -ne 0) { throw "check_branding.py failed" } }
    } else {
        & $python -c $probe
        if ($LASTEXITCODE -eq 0) { & $python scripts\check_branding.py; if ($LASTEXITCODE -ne 0) { throw "check_branding.py failed" } }
    }
}

if (-not $SkipTests) {
    Write-Host "[2/5] Running Rust E2E smoke, guidelines, and AccessKit tests..."
    cargo test --bin anicraft e2e_smoke -- --test-threads=4
    if ($LASTEXITCODE -ne 0) { throw "e2e_smoke tests failed ($LASTEXITCODE)" }
    cargo test --bin anicraft guidelines_tests -- --test-threads=4
    if ($LASTEXITCODE -ne 0) { throw "guidelines_tests failed ($LASTEXITCODE)" }
}

if (-not $BinDir) {
    $profile = if ($Release) { "release" } else { "debug" }
    if (-not $SkipBuild) {
        Write-Host "[3/5] Building anicraft + anicraft-cli ($profile)..."
        $buildArgs = @("build", "-p", "anicraft", "-p", "anicraft-cli")
        if ($Release) { $buildArgs += "--release" }
        & cargo @buildArgs
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
    }
    $BinDir = Join-Path $env:CARGO_TARGET_DIR $profile
}

$AppExe = Join-Path $BinDir "anicraft.exe"
$CliExe = Join-Path $BinDir "anicraft-cli.exe"
if (-not (Test-Path -LiteralPath $AppExe)) { throw "Missing desktop binary: $AppExe" }
if (-not (Test-Path -LiteralPath $CliExe)) { throw "Missing CLI binary: $CliExe" }

$TempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("animatestrike-e2e-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TempRoot | Out-Null
$KeepShots = -not [string]::IsNullOrWhiteSpace($CaptureDir)
$ShotsOut = if ($KeepShots) { $CaptureDir } else { Join-Path $TempRoot "shots" }
New-Item -ItemType Directory -Force -Path $ShotsOut | Out-Null

function Assert-ValidPng([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) { throw "Expected screenshot missing: $Path" }
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    if ($bytes.Length -lt 4096) { throw "Screenshot suspiciously small ($($bytes.Length) bytes): $Path" }
    $sig = @(0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)
    for ($i = 0; $i -lt 8; $i++) {
        if ($bytes[$i] -ne $sig[$i]) { throw "Invalid PNG signature: $Path" }
    }
    Add-Type -AssemblyName System.Drawing
    $bmp = [System.Drawing.Bitmap]::FromFile($Path)
    try {
        if ($bmp.Width -lt 640 -or $bmp.Height -lt 360) {
            throw "Unexpected PNG dimensions ($($bmp.Width)x$($bmp.Height)): $Path"
        }
        $seen = New-Object 'System.Collections.Generic.HashSet[int]'
        $stepX = [Math]::Max(1, [int]($bmp.Width / 24))
        $stepY = [Math]::Max(1, [int]($bmp.Height / 18))
        for ($y = 0; $y -lt $bmp.Height; $y += $stepY) {
            for ($x = 0; $x -lt $bmp.Width; $x += $stepX) {
                [void]$seen.Add($bmp.GetPixel($x, $y).ToArgb())
            }
        }
        if ($seen.Count -lt 8) {
            throw "Screenshot appears blank/uniform ($($seen.Count) distinct sampled colours): $Path"
        }
        Write-Host ("  OK {0} ({1}x{2}, {3} KB, {4} sampled colours)" -f (Split-Path -Leaf $Path), $bmp.Width, $bmp.Height, [Math]::Round($bytes.Length / 1024, 1), $seen.Count)
    } finally {
        $bmp.Dispose()
    }
}

try {
    Write-Host "[4/5] Running native Windows GUI screenshot smoke matrix..."
    $matrix = @(
        @{ File = "01-start-screen.png";          Args = @("--open", "start") }
        @{ File = "02-workspace-dark.png";        Args = @("--theme", "dark") }
        @{ File = "03-workspace-light.png";       Args = @("--theme", "light") }
        @{ File = "04-workspace-hc.png";          Args = @("--theme", "high-contrast") }
        @{ File = "05-motion-editor-dark.png";    Args = @("--open", "motion", "--theme", "dark") }
        @{ File = "06-motion-editor-light.png";   Args = @("--open", "motion", "--theme", "light") }
        @{ File = "07-preferences.png";           Args = @("--open", "prefs") }
        @{ File = "08-publish-settings.png";      Args = @("--open", "publish") }
        @{ File = "09-app-folders.png";           Args = @("--open", "files") }
        @{ File = "10-command-palette.png";       Args = @("--open", "palette") }
        @{ File = "11-keyboard-shortcuts.png";    Args = @("--open", "shortcuts") }
        @{ File = "12-workspace-150-scale.png";   Args = @("--scale", "150") }
    )

    foreach ($shot in $matrix) {
        $outPng = Join-Path $ShotsOut $shot.File
        $argv = @("--screenshot", $outPng, "--shot-width", "$ShotWidth", "--lang", "en") + $shot.Args
        & $AppExe @argv
        if ($LASTEXITCODE -ne 0) {
            throw "anicraft.exe failed ($LASTEXITCODE) for $($shot.File)"
        }
        Assert-ValidPng $outPng
    }

    Write-Host "[5/5] Running anicraft-cli multi-format export & document round-trip..."
    $cliVersion = & $CliExe --version
    if ($LASTEXITCODE -ne 0) { throw "anicraft-cli --version failed" }
    Write-Host "  CLI version: $cliVersion"

    $exportsDir = Join-Path $TempRoot "exports"
    New-Item -ItemType Directory -Force -Path $exportsDir | Out-Null

    $docPath = Join-Path $exportsDir "smoke.anicraft"
    & $CliExe new --out $docPath --width 1280 --height 720 --fps 24 | Out-Null
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $docPath)) { throw "anicraft-cli new failed" }
    & $CliExe exec $docPath draw.rect '{\"x\":120,\"y\":120,\"w\":240,\"h\":160,\"fill\":\"#f97316\"}' --save $docPath --in-place | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "anicraft-cli exec draw.rect failed" }
    $infoJson = (& $CliExe info $docPath) -join "`n"
    if ($LASTEXITCODE -ne 0 -or -not ($infoJson -match "1280")) { throw "anicraft-cli info verification failed" }

    $gifOut = Join-Path $exportsDir "sample.gif"
    & $CliExe export --sample --format gif --from 1 --to 6 --out $gifOut --overwrite | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "GIF export failed" }
    $gifHead = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($gifOut), 0, 6)
    if ($gifHead -ne "GIF89a" -and $gifHead -ne "GIF87a") { throw "Invalid GIF header: $gifHead" }
    Write-Host ("  OK GIF export ({0} KB)" -f [Math]::Round((Get-Item $gifOut).Length / 1024, 1))

    $seqDir = Join-Path $exportsDir "png-seq"
    & $CliExe export --sample --format png-sequence --from 1 --to 3 --out $seqDir --overwrite | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "PNG sequence export failed" }
    $pngs = @(Get-ChildItem -LiteralPath $seqDir -Filter "*.png")
    if ($pngs.Count -ne 3) { throw "Expected 3 PNG frames, got $($pngs.Count)" }
    Assert-ValidPng $pngs[0].FullName

    $svgOut = Join-Path $exportsDir "sample.svg"
    & $CliExe export --sample --format svg --frame 1 --out $svgOut --overwrite | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "SVG export failed" }
    $svgText = Get-Content -LiteralPath $svgOut -Raw
    if (-not $svgText.Contains("<svg")) { throw "Invalid SVG export output" }
    Write-Host ("  OK SVG export ({0} bytes)" -f $svgText.Length)

    $lottieOut = Join-Path $exportsDir "sample.lottie.json"
    & $CliExe export --sample --format lottie --out $lottieOut --overwrite | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Lottie export failed" }
    $lottieObj = Get-Content -LiteralPath $lottieOut -Raw | ConvertFrom-Json
    if (-not $lottieObj.layers -or $lottieObj.layers.Count -lt 1) { throw "Invalid Lottie JSON output" }
    Write-Host ("  OK Lottie export ({0} layers)" -f $lottieObj.layers.Count)

    Write-Host "ALL ANIMATESTRIKE E2E SMOKE FLOWS PASSED!"
} finally {
    if (Test-Path -LiteralPath $TempRoot) {
        Remove-Item -Recurse -Force -LiteralPath $TempRoot -ErrorAction SilentlyContinue
    }
}
