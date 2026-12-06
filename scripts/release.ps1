<#
.SYNOPSIS
  Build a signed Scaler desktop release and the latest.json the in-app updater reads.

.DESCRIPTION
  1. Optionally sets a new version (Cargo workspace + tauri.conf.json + frontend package.json).
  2. Builds the installer with `cargo tauri build`, signed with the updater key
     (default: %USERPROFILE%\.tauri\scaler.key, made with `cargo tauri signer generate`).
  3. Writes dist-release\<version>\ with the installer and latest.json.

  Then create a GitHub release tagged v<version> in the repo set in
  apps\desktop\tauri.conf.json (plugins.updater.endpoints) and attach BOTH files.
  Installed apps look at .../releases/latest/download/latest.json, so the newest
  non-draft, non-prerelease release is the one they offer.

.EXAMPLE
  .\scripts\release.ps1 -Version 0.2.0 -Notes "Web UI in shadcn; update checks"
#>
param(
  [string]$Version,
  [string]$Notes = "",
  [string]$KeyPath = (Join-Path $env:USERPROFILE ".tauri\scaler.key")
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$desktop = Join-Path $root "apps\desktop"
$confPath = Join-Path $desktop "tauri.conf.json"
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Set-Text($path, $text) { [IO.File]::WriteAllText($path, $text, $utf8) }

# ---- version -------------------------------------------------------------------
if ($Version) {
  if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must look like 1.2.3" }
  $cargo = Join-Path $root "Cargo.toml"
  $text = [IO.File]::ReadAllText($cargo)
  $text = [regex]::Replace($text, '(?ms)(\[workspace\.package\].*?^version\s*=\s*")[^"]+(")', "`${1}$Version`${2}", 1)
  Set-Text $cargo $text
  foreach ($json in @($confPath, (Join-Path $desktop "frontend\package.json"))) {
    $t = [IO.File]::ReadAllText($json)
    $t = [regex]::Replace($t, '("version"\s*:\s*")[^"]+(")', "`${1}$Version`${2}", 1)
    Set-Text $json $t
  }
  Write-Host "Version set to $Version"
}
$conf = Get-Content $confPath -Raw | ConvertFrom-Json
$Version = $conf.version
$endpoint = $conf.plugins.updater.endpoints[0]
if ($endpoint -notmatch 'github\.com/([^/]+)/([^/]+)/releases') { throw "plugins.updater.endpoints[0] in tauri.conf.json is not a GitHub releases URL: $endpoint" }
$repo = "$($Matches[1])/$($Matches[2])"
if ($repo -like "YOUR_GITHUB_USER/*") { Write-Warning "tauri.conf.json still points at the placeholder repo ($repo). Set your GitHub user/repo there first, or installed apps will not find this release." }

# ---- build -----------------------------------------------------------------------
if (-not (Test-Path $KeyPath)) { throw "No signing key at $KeyPath. Create one with: cargo tauri signer generate -w `"$KeyPath`"" }
$env:TAURI_SIGNING_PRIVATE_KEY = [IO.File]::ReadAllText($KeyPath).Trim()
if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "" }

if (Get-Process obs64 -ErrorAction SilentlyContinue) { Write-Warning "OBS is running: the release build is CPU-heavy for a couple of minutes." }
Push-Location $desktop
try {
  # cargo reports progress on stderr; Windows PowerShell 5.1 would treat that as an error under "Stop".
  $ErrorActionPreference = "Continue"
  cargo tauri build
  $code = $LASTEXITCODE
  $ErrorActionPreference = "Stop"
  if ($code -ne 0) { throw "cargo tauri build failed (exit $code)" }
} finally {
  Pop-Location
  Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
}

# ---- latest.json -------------------------------------------------------------------
$nsis = Join-Path $root "target\release\bundle\nsis"
$exe = Get-ChildItem $nsis -Filter "*_${Version}_x64-setup.exe" | Select-Object -First 1
if (-not $exe) { throw "Installer for $Version not found in $nsis" }
$sig = "$($exe.FullName).sig"
if (-not (Test-Path $sig)) { throw "No signature next to the installer ($sig). Is bundle.createUpdaterArtifacts on?" }

$out = Join-Path $root "dist-release\$Version"
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item $exe.FullName $out -Force
$assetName = $exe.Name -replace ' ', '.'   # GitHub turns spaces in asset names into dots
$latest = [ordered]@{
  version  = $Version
  notes    = $Notes
  pub_date = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
  platforms = [ordered]@{
    "windows-x86_64" = [ordered]@{
      signature = [IO.File]::ReadAllText($sig).Trim()
      url       = "https://github.com/$repo/releases/download/v$Version/$assetName"
    }
  }
}
Set-Text (Join-Path $out "latest.json") ($latest | ConvertTo-Json -Depth 5)

Write-Host ""
Write-Host "Release $Version is ready in $out" -ForegroundColor Green
Write-Host "  1. On GitHub ($repo): Releases > Draft a new release > tag v$Version"
Write-Host "  2. Attach $($exe.Name) and latest.json from that folder, then Publish."
Write-Host "Installed copies of Scaler will offer the update the next time they check."
