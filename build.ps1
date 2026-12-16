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

Invoke-Step "Build app (release)" { cargo build --release --manifest-path app/Cargo.toml }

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
$sums | Set-Content -Encoding utf8 dist/SHA256SUMS.txt

Write-Host ""
Write-Host "Done:" -ForegroundColor Green
Get-ChildItem dist -File | Format-Table Name, Length -AutoSize
