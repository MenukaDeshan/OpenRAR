param(
    [string]$ExePath = (Join-Path $PSScriptRoot "..\target\release\openrar.exe")
)

$ErrorActionPreference = "Stop"
$exe = (Resolve-Path $ExePath).Path
$ico = Join-Path (Split-Path $exe -Parent) "openrar.ico"

function Set-RegVal($key, $name, $val) {
    $psKey = "Registry::$key"
    if (-not (Test-Path -LiteralPath $psKey)) {
        New-Item -Path $psKey -Force | Out-Null
    }
    $prop = if ($null -eq $name) { "(Default)" } else { $name }
    Set-ItemProperty -LiteralPath $psKey -Name $prop -Value $val -Type String
}

function Remove-RegKey($key) {
    $psKey = "Registry::$key"
    if (Test-Path -LiteralPath $psKey) {
        Remove-Item -LiteralPath $psKey -Recurse -Force
    }
}

$exts = @(".rar", ".zip", ".7z", ".tar", ".tgz", ".gz")
$iconVal = if (Test-Path $ico) { $ico } else { $exe }

# Clean up any legacy/duplicate OpenRAR dropdown keys first
Remove-RegKey "HKEY_CURRENT_USER\Software\Classes\*\shell\OpenRAR"
Remove-RegKey "HKEY_CURRENT_USER\Software\Classes\Directory\shell\OpenRAR"
foreach ($ext in $exts) {
    Remove-RegKey "HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\$ext\shell\OpenRAR_Extract"
    Remove-RegKey "HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\$ext\shell\OpenRAR"
}

$nonArchiveFilter = 'NOT System.FileExtension:=".rar" AND NOT System.FileExtension:=".zip" AND NOT System.FileExtension:=".7z" AND NOT System.FileExtension:=".tar" AND NOT System.FileExtension:=".tgz" AND NOT System.FileExtension:=".gz"'

# 1. Non-archive files: single OpenRAR dropdown
$fileScope = "HKEY_CURRENT_USER\Software\Classes\*\shell\OpenRAR"
Set-RegVal $fileScope "MUIVerb" "OpenRAR"
Set-RegVal $fileScope "Icon" $iconVal
Set-RegVal $fileScope "SubCommands" ""
Set-RegVal $fileScope "AppliesTo" $nonArchiveFilter
foreach ($item in @(
    @("01_add_archive", "Add to archive...", "`"$exe`" --add `"%1`""),
    @("02_quick_zip", "Add to ZIP here", "`"$exe`" --quick-zip `"%1`""),
    @("03_quick_7z", "Add to 7Z here", "`"$exe`" --quick-7z `"%1`"")
)) {
    Set-RegVal "$fileScope\shell\$($item[0])" "MUIVerb" $item[1]
    Set-RegVal "$fileScope\shell\$($item[0])" "Icon" $iconVal
    Set-RegVal "$fileScope\shell\$($item[0])\command" $null $item[2]
}

# 2. Folders: single OpenRAR dropdown
$dirScope = "HKEY_CURRENT_USER\Software\Classes\Directory\shell\OpenRAR"
Set-RegVal $dirScope "MUIVerb" "OpenRAR"
Set-RegVal $dirScope "Icon" $iconVal
Set-RegVal $dirScope "SubCommands" ""
foreach ($item in @(
    @("01_add_archive", "Add to archive...", "`"$exe`" --add `"%1`""),
    @("02_quick_zip", "Add to ZIP here", "`"$exe`" --quick-zip `"%1`""),
    @("03_quick_7z", "Add to 7Z here", "`"$exe`" --quick-7z `"%1`""),
    @("04_open", "Open folder in OpenRAR", "`"$exe`" `"%1`"")
)) {
    Set-RegVal "$dirScope\shell\$($item[0])" "MUIVerb" $item[1]
    Set-RegVal "$dirScope\shell\$($item[0])" "Icon" $iconVal
    Set-RegVal "$dirScope\shell\$($item[0])\command" $null $item[2]
}

# 3. Archive files: ONE combined OpenRAR dropdown (Extract + Open + Test + Add)
foreach ($ext in $exts) {
    $base = "HKEY_CURRENT_USER\Software\Classes\SystemFileAssociations\$ext\shell\OpenRAR"
    Set-RegVal $base "MUIVerb" "OpenRAR"
    Set-RegVal $base "Icon" $iconVal
    Set-RegVal $base "SubCommands" ""
    foreach ($item in @(
        @("01_open", "Open with OpenRAR", "`"$exe`" `"%1`""),
        @("02_extract_here", "Extract Here", "`"$exe`" --extract-here `"%1`""),
        @("03_extract_folder", "Extract to subfolder", "`"$exe`" --extract-folder `"%1`""),
        @("04_extract_to", "Extract files...", "`"$exe`" --extract-dialog `"%1`""),
        @("05_test", "Test archive", "`"$exe`" --test `"%1`""),
        @("06_add_archive", "Add to archive...", "`"$exe`" --add `"%1`""),
        @("07_quick_zip", "Add to ZIP here", "`"$exe`" --quick-zip `"%1`""),
        @("08_quick_7z", "Add to 7Z here", "`"$exe`" --quick-7z `"%1`"")
    )) {
        Set-RegVal "$base\shell\$($item[0])" "MUIVerb" $item[1]
        Set-RegVal "$base\shell\$($item[0])" "Icon" $iconVal
        Set-RegVal "$base\shell\$($item[0])\command" $null $item[2]
    }
}

& ie4uinit.exe -show 2>$null | Out-Null
Write-Host "Installed unified OpenRAR Windows Explorer context menu for current user."