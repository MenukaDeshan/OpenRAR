param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [string]$Remote = "origin",
    [switch]$SkipTests
)

$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $root

if ($Version -notmatch '^\d+\.\d+\.\d+$') {
    throw "Version must be semantic X.Y.Z (e.g. 0.3.1)"
}

Write-Host "Bumping OpenRAR version to $Version..."
foreach ($toml in @("Cargo.toml", "crates\openrar-ext\Cargo.toml", "crates\openrar-setup\Cargo.toml")) {
    if (Test-Path $toml) {
        $text = [System.IO.File]::ReadAllText((Join-Path $root $toml))
        $text = [regex]::Replace($text, '(?m)^version\s*=\s*"[^"]+"', "version = `"$Version`"", 1)
        [System.IO.File]::WriteAllText((Join-Path $root $toml), $text, [System.Text.UTF8Encoding]::new($false))
    }
}

$manifest = Join-Path $root "packaging\AppxManifest.xml"
if (Test-Path $manifest) {
    $xml = [System.IO.File]::ReadAllText($manifest)
    $xml = [regex]::Replace($xml, 'Version="\d+\.\d+\.\d+\.\d+"', "Version=`"$Version.0`"")
    [System.IO.File]::WriteAllText($manifest, $xml, [System.Text.UTF8Encoding]::new($false))
}

if (-not $SkipTests) {
    Write-Host "Running workspace tests..."
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw "Tests failed; aborting release push." }
}

if (-not (Test-Path ".git")) {
    throw "Initialize git and add a GitHub remote first (git init && git remote add origin https://github.com/<you>/OpenRAR.git)."
}

$tag = "v$Version"
git add -A
git commit -m "release: $tag"
git tag -a $tag -m "OpenRAR $tag"
git push $Remote HEAD
git push $Remote $tag

Write-Host "Pushed $tag to $Remote — GitHub Actions will now build OpenRAR-x64-$Version-Setup.exe and publish the auto-update release."
