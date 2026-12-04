& reg delete "HKCU\Software\Classes\*\shell\OpenRAR" /f 2>$null | Out-Null
& reg delete "HKCU\Software\Classes\Directory\shell\OpenRAR" /f 2>$null | Out-Null
foreach ($ext in @(".rar", ".zip", ".7z", ".tar", ".tgz", ".gz")) {
    & reg delete "HKCU\Software\Classes\SystemFileAssociations\$ext\shell\OpenRAR_Extract" /f 2>$null | Out-Null
    & reg delete "HKCU\Software\Classes\SystemFileAssociations\$ext\shell\OpenRAR" /f 2>$null | Out-Null
}
& ie4uinit.exe -show 2>$null | Out-Null
Write-Host "Removed OpenRAR Windows Explorer context menu entries."