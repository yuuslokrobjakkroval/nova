<#
.SYNOPSIS
  Release a new NovaScreen desktop version in one command: version bump, signed build,
  git commit + tag + push, GitHub release with the installer and latest.json.

.DESCRIPTION
  Checks first (so nothing is left half done): on main, no uncommitted changes, up to date
  with GitHub, the GitHub CLI is logged in, the version is newer and its tag is unused, the
  signing key exists. Then:
    1. sets the version in Cargo.toml, tauri.conf.json and the frontend package files;
    2. builds the installer with `cargo tauri build`, signed with the updater key
       (default %USERPROFILE%\.tauri\scaler.key); on failure the version change is undone;
    3. writes dist-release\<version>\ with the installer and latest.json;
    4. commits "Release v<version>" (unless the version files were already committed),
       tags v<version>, pushes both;
    5. creates the GitHub release with both files in the repo named by the update address
       in tauri.conf.json, and checks that the address
       (.../releases/latest/download/latest.json) now offers the new version.

  While that repo is private, GitHub answers 404 to anyone not logged in, so installed
  apps cannot see updates: install each version from the release page instead.

  Installed copies of NovaScreen offer the update the next time they check.

  -BuildOnly does steps 1-3 only (no git, no GitHub), for a local test build.

.EXAMPLE
  .\scripts\release.ps1 0.1.1 "Fixes the zoom on ultrawide screens"

.EXAMPLE
  .\scripts\release.ps1 -Version 0.2.0 -BuildOnly
#>
param(
  [Parameter(Position = 0)][string]$Version,
  [Parameter(Position = 1)][string]$Notes = "",
  [switch]$BuildOnly,
  [switch]$Yes,   # don't ask before building while OBS is running
  [string]$KeyPath = (Join-Path $env:USERPROFILE ".tauri\scaler.key")
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$desktop = Join-Path $root "apps\desktop"
$frontend = Join-Path $desktop "frontend"
$confPath = Join-Path $desktop "tauri.conf.json"
$cargoPath = Join-Path $root "Cargo.toml"
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Set-Text($path, $text) { [IO.File]::WriteAllText($path, $text, $utf8) }
function Step($text) { Write-Host "`n==> $text" -ForegroundColor Cyan }
function Fail($text) { Write-Host "`nRelease stopped: $text" -ForegroundColor Red; exit 1 }

# Native tools write progress to stderr; Windows PowerShell 5.1 would stop on that under "Stop".
function Invoke-Native([scriptblock]$cmd) {
  $ErrorActionPreference = "Continue"
  & $cmd | Out-Host   # show the output; return only the exit code
  $code = $LASTEXITCODE
  $ErrorActionPreference = "Stop"
  return $code
}
function Git {
  $ErrorActionPreference = "Continue"   # git prints warnings (e.g. line endings) on stderr
  $out = & git.exe -C $root @args 2>&1
  if ($LASTEXITCODE -ne 0) { throw "git $($args -join ' '): $out" }
  $out | ForEach-Object { "$_" } | Where-Object { $_ -notmatch '^warning: ' }
}

$conf = Get-Content $confPath -Raw | ConvertFrom-Json
$current = $conf.version
$endpoint = $conf.plugins.updater.endpoints[0]
if ($endpoint -notmatch 'github\.com/([^/]+)/([^/]+)/releases') { Fail "plugins.updater.endpoints[0] in tauri.conf.json is not a GitHub releases URL: $endpoint" }
$repo = "$($Matches[1])/$($Matches[2])"

# ---- checks ------------------------------------------------------------------------
Step "Checking"
if (-not $Version) {
  if ($BuildOnly) { $Version = $current } else { Fail "give the new version, e.g.  .\scripts\release.ps1 0.1.1 `"what changed`"  (current: $current)" }
}
if ($Version -notmatch '^\d+\.\d+\.\d+$') { Fail "the version must look like 1.2.3 (got '$Version')" }
if (-not (Test-Path $KeyPath)) { Fail "no signing key at $KeyPath. Restore it from your backup (a new key cannot update existing installs)." }

$gh = $null
if (-not $BuildOnly) {
  # Equal is fine when the version files were already set and committed (the tag checks below catch a real repeat).
  if ([version]$Version -lt [version]$current) { Fail "$Version is older than the current version $current" }
  if (-not $Notes.Trim()) { Fail "add release notes (shown in the app's update card), e.g.  .\scripts\release.ps1 $Version `"Fixes the zoom on ultrawide screens`"" }

  $gh = (Get-Command gh -ErrorAction SilentlyContinue).Source
  if (-not $gh) { $gh = "C:\Program Files\GitHub CLI\gh.exe" }
  if (-not (Test-Path $gh)) { Fail "the GitHub CLI is not installed (winget install GitHub.cli)" }
  if ((Invoke-Native { & $gh auth status *> $null }) -ne 0) { Fail "the GitHub CLI is not logged in. Run:  & `"$gh`" auth login --web" }

  $branch = (Git rev-parse --abbrev-ref HEAD) | Select-Object -First 1
  if ($branch -ne "main") { Fail "you are on branch '$branch'; releases are made from main" }
  $dirty = Git status --porcelain
  if ($dirty) { Fail "there are uncommitted changes. Commit or stash them first:`n$($dirty -join "`n")" }
  if ((Invoke-Native { git.exe -C $root fetch -q origin main 2>&1 | Out-Null }) -ne 0) { Fail "could not reach GitHub (git fetch failed)" }
  $behind = (Git rev-list --count "HEAD..origin/main") | Select-Object -First 1
  if ([int]$behind -gt 0) { Fail "GitHub has $behind commit(s) you don't have. Run  git pull  first." }
  if (Git tag --list "v$Version") { Fail "tag v$Version already exists locally" }
  if (Git ls-remote --tags origin "refs/tags/v$Version") { Fail "tag v$Version already exists on GitHub" }
  # gh writes to stderr when something is missing; Windows PowerShell 5.1 would stop on that under "Stop".
  $ErrorActionPreference = "Continue"
  $vis = & $gh repo view $repo --json visibility -q .visibility 2>$null
  $repoCode = $LASTEXITCODE
  & $gh release view "v$Version" --repo $repo *> $null
  $releaseCode = $LASTEXITCODE
  $ErrorActionPreference = "Stop"
  if ($repoCode -ne 0) { Fail "github.com/$repo (from the update address in tauri.conf.json) was not found" }
  $private = $vis -ne "PUBLIC"
  if ($private) { Write-Warning "github.com/$repo is private: installed apps cannot see this update; install it from the release page." }
  if ($releaseCode -eq 0) { Fail "github.com/$repo already has a release v$Version" }
  Write-Host "Releasing $current -> $Version to github.com/$repo"
}

if ((Get-Process obs64 -ErrorAction SilentlyContinue) -and -not $Yes) {
  $answer = Read-Host "OBS is running. The build uses a lot of CPU for 2-3 minutes and can disturb a recording. Continue? (y/N)"
  if ($answer -notmatch '^(y|yes)$') { Fail "cancelled (run again when OBS is idle, or add -Yes)" }
}

# ---- version -----------------------------------------------------------------------
$versionFiles = @("Cargo.toml", "Cargo.lock", "apps/desktop/tauri.conf.json", "apps/desktop/frontend/package.json", "apps/desktop/frontend/package-lock.json")
function Undo-Version {
  if (-not $BuildOnly -and $Version -ne $current) {
    Write-Host "Undoing the version change..." -ForegroundColor Yellow
    & git.exe -C $root checkout -- @versionFiles 2>&1 | Out-Null
  }
}

if ($Version -ne $current) {
  Step "Setting version $Version"
  $text = [IO.File]::ReadAllText($cargoPath)
  $text = [regex]::Replace($text, '(?ms)(\[workspace\.package\].*?^version\s*=\s*")[^"]+(")', "`${1}$Version`${2}", 1)
  Set-Text $cargoPath $text
  $t = [IO.File]::ReadAllText($confPath)
  Set-Text $confPath ([regex]::Replace($t, '("version"\s*:\s*")[^"]+(")', "`${1}$Version`${2}", 1))
  Push-Location $frontend
  try { $code = Invoke-Native { npm version $Version --no-git-tag-version --allow-same-version *> $null } } finally { Pop-Location }
  if ($code -ne 0) { Undo-Version; Fail "npm version failed" }
}

# ---- build -------------------------------------------------------------------------
Step "Building the signed installer (2-3 minutes)"
$env:TAURI_SIGNING_PRIVATE_KEY = [IO.File]::ReadAllText($KeyPath).Trim()
if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "" }
Push-Location $desktop
try {
  $code = Invoke-Native { cargo tauri build }
} finally {
  Pop-Location
  Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
}
if ($code -ne 0) { Undo-Version; Fail "cargo tauri build failed (exit $code); see the output above" }

$nsis = Join-Path $root "target\release\bundle\nsis"
$exe = Get-ChildItem $nsis -Filter "*_${Version}_x64-setup.exe" | Select-Object -First 1
if (-not $exe) { Undo-Version; Fail "installer for $Version not found in $nsis" }
$sig = "$($exe.FullName).sig"
if (-not (Test-Path $sig)) { Undo-Version; Fail "no signature next to the installer ($sig); is bundle.createUpdaterArtifacts on?" }

$out = Join-Path $root "dist-release\$Version"
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item $exe.FullName $out -Force
$assetName = $exe.Name -replace ' ', '.'   # GitHub turns spaces in asset names into dots
$latest = [ordered]@{
  version   = $Version
  notes     = $Notes
  pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
  platforms = [ordered]@{
    "windows-x86_64" = [ordered]@{
      signature = [IO.File]::ReadAllText($sig).Trim()
      url       = "https://github.com/$repo/releases/download/v$Version/$assetName"
    }
  }
}
$latestPath = Join-Path $out "latest.json"
Set-Text $latestPath ($latest | ConvertTo-Json -Depth 5)
$installer = Join-Path $out $exe.Name

if ($BuildOnly) {
  Write-Host "`nBuilt $Version in $out (not published)." -ForegroundColor Green
  exit 0
}

# ---- git -------------------------------------------------------------------------------
Step "Committing and tagging v$Version"
Git add -- @versionFiles | Out-Null
if (Git diff --cached --name-only) { Git commit -q -m "Release v$Version" -m $Notes | Out-Null }
Git tag -a "v$Version" -m "NovaScreen $Version" -m $Notes | Out-Null
if ((Invoke-Native { git.exe -C $root push -q origin main "refs/tags/v$Version" 2>&1 | Out-Null }) -ne 0) {
  Fail "git push failed. The release commit and tag exist locally; fix the problem, then run:`n  git push origin main v$Version`n  & `"$gh`" release create v$Version `"$installer`" `"$latestPath`" --title `"NovaScreen $Version`" --notes `"$Notes`""
}

# ---- GitHub release -----------------------------------------------------------------------
Step "Publishing the GitHub release"
$body = "$Notes`n`n**Install:** download ``$($exe.Name)`` and run it, or use System > Updates in NovaScreen."
if ((Invoke-Native { & $gh release create "v$Version" $installer $latestPath --repo $repo --title "NovaScreen $Version" --notes $body --verify-tag }) -ne 0) {
  Fail "creating the release failed. The tag is pushed; run:`n  & `"$gh`" release create v$Version `"$installer`" `"$latestPath`" --repo $repo --title `"NovaScreen $Version`" --notes `"$Notes`""
}

# ---- check what installed apps will see --------------------------------------------------------
Step "Checking the update address"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$seen = $null
for ($i = 0; -not $private -and $i -lt 6 -and $seen -ne $Version; $i++) {
  try {
    # GitHub serves release assets as application/octet-stream, so decode the bytes ourselves.
    $r = Invoke-WebRequest -UseBasicParsing -Uri $endpoint -Headers @{ "Cache-Control" = "no-cache" }
    $json = if ($r.Content -is [byte[]]) { [Text.Encoding]::UTF8.GetString($r.Content) } else { $r.Content }
    $seen = ($json | ConvertFrom-Json).version
  } catch { $seen = $null }
  if ($seen -ne $Version) { Start-Sleep -Seconds 5 }
}
if ($private) {
  Write-Host "`nNovaScreen $Version is released: https://github.com/$repo/releases/tag/v$Version" -ForegroundColor Green
  Write-Host "The repo is private, so install it from that page (NovaScreen's update check cannot see it)."
} elseif ($seen -eq $Version) {
  Write-Host "`nNovaScreen $Version is released: https://github.com/$repo/releases/tag/v$Version" -ForegroundColor Green
  Write-Host "Installed copies will offer it the next time they check for updates."
} else {
  Write-Warning "The release is published, but the update address still reports '$seen'. GitHub can take a minute; check $endpoint"
}
