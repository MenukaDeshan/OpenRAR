param(
    [string]$Version = "0.3.0"
)

$ErrorActionPreference = "Stop"
$env:PATH = "$env:USERPROFILE\.cargo\bin;" + $env:PATH
$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $root

Write-Host "=== 1/4 Building openrar, openrar-cli, and openrar_ext.dll (release) ==="
cargo build --release -p openrar -p openrar-ext
if ($LASTEXITCODE -ne 0) { throw "Release build failed" }

Write-Host "=== 2/4 Preparing Windows 11 Sparse MSIX assets ==="
Add-Type -AssemblyName System.Drawing
$pkgStage = Join-Path $root "target\pkg_stage"
$shellPkg = Join-Path $pkgStage "shell_pkg"
if (Test-Path $pkgStage) { Remove-Item -Recurse -Force $pkgStage }
New-Item -ItemType Directory -Force -Path $shellPkg | Out-Null

Copy-Item -Force "$root\packaging\AppxManifest.xml" "$shellPkg\AppxManifest.xml"

$srcImg = [System.Drawing.Image]::FromFile("$root\assets\openrar-logo.png")
foreach ($entry in @(
    @{ Name = "StoreLogo.png"; Size = 50 },
    @{ Name = "Square44x44Logo.png"; Size = 44 },
    @{ Name = "Square150x150Logo.png"; Size = 150 }
)) {
    $bmp = New-Object System.Drawing.Bitmap($entry.Size, $entry.Size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.DrawImage($srcImg, 0, 0, $entry.Size, $entry.Size)
    $g.Dispose()
    $bmp.Save((Join-Path $shellPkg $entry.Name), [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}
$srcImg.Dispose()

# Pack OpenRARExtPackage.msix if makeappx.exe is available
$makeappx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Recurse -Filter "makeappx.exe" -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -like "*\x64\makeappx.exe" } |
    Select-Object -Last 1 -ExpandProperty FullName
if ($makeappx) {
    & $makeappx pack /d $shellPkg /p "$pkgStage\OpenRARExtPackage.msix" /nv /o | Out-Null
    Write-Host "Packed OpenRARExtPackage.msix"
}

Copy-Item -Force "$root\target\release\openrar.exe" "$pkgStage\openrar.exe"
Copy-Item -Force "$root\target\release\openrar-cli.exe" "$pkgStage\openrar-cli.exe"
Copy-Item -Force "$root\target\release\openrar_ext.dll" "$pkgStage\openrar_ext.dll"
Copy-Item -Force "$root\assets\openrar.ico" "$pkgStage\openrar.ico"

# Also place openrar_ext.dll & shell_pkg next to target\release\openrar.exe for direct local testing
Copy-Item -Force "$root\assets\openrar.ico" "$root\target\release\openrar.ico"
if (Test-Path "$root\target\release\shell_pkg") { Remove-Item -Recurse -Force "$root\target\release\shell_pkg" }
Copy-Item -Recurse -Force $shellPkg "$root\target\release\shell_pkg"
if (Test-Path "$pkgStage\OpenRARExtPackage.msix") {
    Copy-Item -Force "$pkgStage\OpenRARExtPackage.msix" "$root\target\release\OpenRARExtPackage.msix"
}

Write-Host "=== 3/4 Compressing installer payload.zip ==="
Add-Type -AssemblyName System.IO.Compression.FileSystem
$payloadZip = Join-Path $root "crates\openrar-setup\payload.zip"
if (Test-Path $payloadZip) { Remove-Item -Force $payloadZip }
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $pkgStage,
    $payloadZip,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $false
)

Write-Host "=== 4/4 Compiling standalone OpenRAR-x64-$Version-Setup.exe ==="
cargo build --release -p openrar-setup
if ($LASTEXITCODE -ne 0) { throw "Setup binary build failed" }

$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$outExe = Join-Path $dist "OpenRAR-x64-$Version-Setup.exe"
Copy-Item -Force "$root\target\release\openrar-setup.exe" $outExe

$hash = (Get-FileHash $outExe -Algorithm SHA256).Hash.ToLower()
"$hash  OpenRAR-x64-$Version-Setup.exe" | Set-Content -Encoding ascii (Join-Path $dist "SHA256SUMS.txt")

$sizeMB = [math]::Round((Get-Item $outExe).Length / 1MB, 2)
Write-Host "Built standalone installer: $outExe ($sizeMB MB)"
Write-Host "SHA-256: $hash"
