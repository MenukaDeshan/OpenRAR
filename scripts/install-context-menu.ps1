param(
    [string]$ExePath = (Join-Path $PSScriptRoot "..\target\release\openrar.exe")
)

$ErrorActionPreference = "Stop"
$exe = (Resolve-Path $ExePath).Path
$ico = Join-Path (Split-Path $exe -Parent) "openrar.ico"

function Set-RegVal($key, $name, $val) {
    if ($null -eq $name) {
        & reg add $key /ve /t REG_SZ /d $val /f | Out-Null
    } else {
        & reg add $key /v $name /t REG_SZ /d $val /f | Out-Null
    }
}

$iconVal = if (Test-Path $ico) { $ico } else { $exe }

foreach ($scope in @("HKCU\Software\Classes\*\shell\OpenRAR", "HKCU\Software\Classes\Directory\shell\OpenRAR")) {
    Set-RegVal $scope "MUIVerb" "OpenRAR"
    Set-RegVal $scope "Icon" $iconVal
    Set-RegVal $scope "SubCommands" ""

    Set-RegVal "$scope\shell\01_add_archive" "MUIVerb" "Add to archive..."
    Set-RegVal "$scope\shell\01_add_archive" "Icon" $iconVal
    Set-RegVal "$scope\shell\01_add_archive\command" $null "`"$exe`" --add `"%1`""

    Set-RegVal "$scope\shell\02_quick_zip" "MUIVerb" "Add to `".zip`""
    Set-RegVal "$scope\shell\02_quick_zip" "Icon" $iconVal
    Set-RegVal "$scope\shell\02_quick_zip\command" $null "`"$exe`" --quick-zip `"%1`""

    Set-RegVal "$scope\shell\03_open" "MUIVerb" "Open with OpenRAR"
    Set-RegVal "$scope\shell\03_open" "Icon" $iconVal
    Set-RegVal "$scope\shell\03_open\command" $null "`"$exe`" `"%1`""
}

foreach ($ext in @(".rar", ".zip", ".7z", ".tar", ".tgz", ".gz")) {
    $base = "HKCU\Software\Classes\SystemFileAssociations\$ext\shell\OpenRAR_Extract"
    Set-RegVal $base "MUIVerb" "OpenRAR Extract"
    Set-RegVal $base "Icon" $iconVal
    Set-RegVal $base "SubCommands" ""

    Set-RegVal "$base\shell\01_open" "MUIVerb" "Open with OpenRAR"
    Set-RegVal "$base\shell\01_open" "Icon" $iconVal
    Set-RegVal "$base\shell\01_open\command" $null "`"$exe`" `"%1`""

    Set-RegVal "$base\shell\02_extract_to" "MUIVerb" "Extract files..."
    Set-RegVal "$base\shell\02_extract_to" "Icon" $iconVal
    Set-RegVal "$base\shell\02_extract_to\command" $null "`"$exe`" --extract-dialog `"%1`""

    Set-RegVal "$base\shell\03_extract_here" "MUIVerb" "Extract Here"
    Set-RegVal "$base\shell\03_extract_here" "Icon" $iconVal
    Set-RegVal "$base\shell\03_extract_here\command" $null "`"$exe`" --extract-here `"%1`""

    Set-RegVal "$base\shell\04_extract_folder" "MUIVerb" "Extract to subfolder"
    Set-RegVal "$base\shell\04_extract_folder" "Icon" $iconVal
    Set-RegVal "$base\shell\04_extract_folder\command" $null "`"$exe`" --extract-folder `"%1`""
}

Write-Host "Installed OpenRAR Windows Explorer context menu for current user."
