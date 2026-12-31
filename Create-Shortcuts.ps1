# Portable ZIP only. The MSI already creates its own desktop shortcut.
$ErrorActionPreference='Stop'
$exe=Join-Path $PSScriptRoot 'LanternXR-PublicBeta.exe'
if(!(Test-Path -LiteralPath $exe -PathType Leaf)){throw 'Extract the complete Windows ZIP first'}
$file=Join-Path $PSScriptRoot 'Lantern XR Portable.lnk'
if(Test-Path -LiteralPath $file){throw 'This portable shortcut already exists'}
$shortcut=(New-Object -ComObject WScript.Shell).CreateShortcut($file)
$shortcut.TargetPath=$exe
$shortcut.Arguments='--vr-ready'
$shortcut.WorkingDirectory=$PSScriptRoot
$shortcut.IconLocation="$exe,0"
$shortcut.Save()
Write-Output "Copy Lantern XR Portable.lnk to your desktop."
