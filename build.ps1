# Builds the release files into dist\:
#   AnimationSpoofer.exe          the desktop app
#   AnimationSpoofer.rbxm         the Studio plugin
#   AnimationSpoofer-source.zip   the full source (GPL-3.0: ship it with every release)
#   LICENSE, README.md, SHA256SUMS.txt
# Runs every test first. Use -SkipTests to skip them.
#
# Needs: Rust (cargo, MSVC toolchain), and Rojo + Lune through Rokit (rokit.toml).

param([switch]$SkipTests)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

# Prefer the Rokit and Cargo shims in the user's home folder.
$env:PATH = "$HOME\.rokit\bin;$HOME\.cargo\bin;$env:PATH"

function Invoke-Step([string]$Label, [scriptblock]$Block) {
    Write-Host "==> $Label" -ForegroundColor Cyan
    # Native tools write progress to stderr; judge them by exit code only.
    $old = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try { & $Block } finally { $ErrorActionPreference = $old }
    if ($LASTEXITCODE -ne 0) { throw "$Label failed (exit $LASTEXITCODE)" }
}

if (-not $SkipTests) {
    Invoke-Step "App tests (cargo test)" { cargo test --manifest-path app/Cargo.toml }
    Invoke-Step "Plugin tests (lune)" { lune run plugin/tests/run }
}

# Rust bakes the source paths of every library into the exe (for panic messages). Those paths contain the builder's
# Windows user name and PC name, so swap them for neutral ones before anything is shared. With several matches the
# last rule wins, so the broad home-folder rule comes first.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE ".rustup" }
# CARGO_ENCODED_RUSTFLAGS separates flags with 0x1f, so a folder name with spaces stays one flag.
$env:CARGO_ENCODED_RUSTFLAGS = (@(
    "--remap-path-prefix=$env:USERPROFILE=~",
    "--remap-path-prefix=$cargoHome=cargo",
    "--remap-path-prefix=$rustupHome=rustup",
    "--remap-path-prefix=$PSScriptRoot=animation-spoofer"
) -join [char]0x1f)
try {
    Invoke-Step "Build app (release)" { cargo build --release --manifest-path app/Cargo.toml }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $null
}
# Fail the build if the exe still names this PC's user folder or the PC itself.
$exeBytes = [System.IO.File]::ReadAllBytes((Join-Path $PSScriptRoot "app/target/release/AnimationSpoofer.exe"))
$exeText = [System.Text.Encoding]::ASCII.GetString($exeBytes)
foreach ($personal in @($env:USERPROFILE, (Split-Path -Leaf $env:USERPROFILE), $env:COMPUTERNAME)) {
    if ($personal -and $exeText.IndexOf($personal, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
        throw "The built exe still contains '$personal' (this PC's user folder or name). Not shipping it."
    }
}

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item app/target/release/AnimationSpoofer.exe dist/AnimationSpoofer.exe -Force

Invoke-Step "Build plugin (rojo)" { rojo build plugin -o dist/AnimationSpoofer.rbxm }

Copy-Item LICENSE, README.md dist/ -Force

Invoke-Step "Source archive (git archive HEAD)" { git archive --format=zip -o dist/AnimationSpoofer-source.zip HEAD }
$dirty = git status --porcelain 2>$null
if ($dirty) { Write-Warning "Uncommitted changes are NOT in the source zip. Commit first for a release." }

$sums = Get-ChildItem dist -File | Where-Object Name -ne "SHA256SUMS.txt" | ForEach-Object {
    "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name
}
# Plain ASCII with LF endings and no byte-order mark, so `sha256sum -c` on Linux and macOS reads it too.
[System.IO.File]::WriteAllText((Join-Path $PSScriptRoot "dist/SHA256SUMS.txt"), (($sums -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding $false))

Write-Host ""
Write-Host "Done:" -ForegroundColor Green
Get-ChildItem dist -File | Format-Table Name, Length -AutoSize
