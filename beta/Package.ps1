# Staging allowlist for an independently extracted corresponding source tree.
param([Parameter(Mandatory)][string]$Destination)
$ErrorActionPreference='Stop'
# File-only staging. This script never runs the viewer, launchers or report tool.
$source=Split-Path $PSScriptRoot -Parent
$exe=Join-Path $source 'target/release/aurora-viewer.exe'
$id=([IO.File]::ReadAllText("$source/LANTERN-REVISION")).Trim().Substring(0,9)
if ((Get-Item $exe).VersionInfo.ProductVersion -ne "10.8.0-beta.4+g$id"){throw 'Source revision mismatch'}
if(Test-Path -LiteralPath $Destination){throw 'Use an empty new staging location'}
$root=(New-Item -ItemType Directory -Path $Destination).FullName
$dir=(New-Item -ItemType Directory -Path "$root/install").FullName
$run=Join-Path $dir 'LanternXR-PublicBeta.exe'
$copy=Join-Path (Split-Path $root -Parent) ('runtime-'+$id+'-'+[guid]::NewGuid().ToString('N'))
& "$source/scripts/package.ps1" -Exe $exe -Out $copy -Source $source -VersionFromResource
if(!(Test-Path "$copy/aurora-install.json")){throw 'Package check failed'}
Copy-Item -LiteralPath "$copy/aurora-viewer.exe" -Destination $run
foreach($file in @('LICENSE','NOTICE.md','aurora-install.json')){
  Copy-Item -LiteralPath "$copy/$file" -Destination $dir
}
foreach($file in @('TRADEMARKS.md','THIRD-PARTY-LICENSES.md')){
  Copy-Item -LiteralPath "$source/$file" -Destination $dir
}
foreach($d in @('emoji','dictionaries','fonts')){
 $dest=New-Item -ItemType Directory -Path "$dir/assets/$d" -Force
 Get-ChildItem -LiteralPath "$copy/assets/$d" -File |Where-Object { $_.Name -match '(LICENSE.*\.txt$|\.md$|\.txt$)' }|Copy-Item -Destination $dest.FullName
}
$icons=Join-Path $source 'assets/lantern-xr'
$null=New-Item -ItemType Directory -Force -Path "$dir/assets/lantern-xr"
Copy-Item -LiteralPath "$icons/icons.json" -Destination "$dir/assets/lantern-xr"
foreach($folder in 'png-24','png-32','png-48','png-64','png-128','svg'){
 $dest=New-Item -ItemType Directory -Path "$dir/assets/lantern-xr/$folder" -Force
 $set=@(Get-ChildItem -LiteralPath "$icons/$folder" -File|Where-Object { $_.Name -match '^[a-z0-9-]+\.(svg|png)$' })
 if($set.Count -ne 24){throw "Icon manifest mismatch $folder"}
 $set |Copy-Item -Destination $dest.FullName
}
& "$env:WINDIR/Microsoft.NET/Framework64/v4.0.30319/csc.exe" /nologo /target:winexe "/win32icon:$source/assets/lantern-xr/identity/Lantern-XR.ico" /platform:x64 /debug- /optimize+ /r:System.Management.dll /r:System.Windows.Forms.dll "/out:$dir\LanternReport.exe" (Join-Path $PSScriptRoot "Report.cs")
if($LASTEXITCODE){throw 'Report tool compilation failed'}
$base=@('@echo off','setlocal','cd /d "%~dp0"','if not exist "LanternXR-PublicBeta.exe" (echo Extract the entire ZIP first. & pause & exit /b 1)')
$base+=@('set "AURORA_VR_CAPTURE_TIMING="','set "AURORA_VR_REHEARSAL="','set "LANTERN_XR_TRACE="','set "AURORA_PROFILE="')
$desktop='start "" "%~dp0LanternXR-PublicBeta.exe"'
$vr=@('echo Connect the headset before login. If VR is unavailable the viewer stays on desktop.',($desktop+' --vr'))
$flows=[ordered]@{
 'Start Lantern XR Desktop'=@($desktop)
 'Start Lantern XR VR'=$vr
 'Start Performance Test'=@('choice /C DV /M "Test desktop (D) or VR (V)"','if errorlevel 3 exit /b 1','if errorlevel 2 goto headset','set "AURORA_PROFILE=1"','set "RUST_LOG=warn,aurora_viewer::frame_profile=info,aurora_render::main_thread=info,aurora_viewer::logging=info"',$desktop,'exit /b 0',':headset','set "AURORA_PROFILE=1"','set "RUST_LOG=warn,aurora_viewer::frame_profile=info,aurora_render::main_thread=info,aurora_viewer::logging=info,aurora_render::xr_frame=info"','set "AURORA_VR_REHEARSAL=1"')+$vr
 'System Compatibility Check'=@('start "" "%~dp0LanternReport.exe" system')
 'Collect Diagnostic Report'=@('start "" "%~dp0LanternReport.exe" report')
}
foreach($flow in $flows.GetEnumerator()){
 [IO.File]::WriteAllLines("$dir/$($flow.Key).cmd",[string[]]($base+$flow.Value),[Text.Encoding]::ASCII)
}
if((Get-FileHash $exe).Hash -ne (Get-FileHash $run).Hash){throw 'Package corruption'}
python "$PSScriptRoot/Check-Loader.py" $run
if($LASTEXITCODE){throw 'Loader check failed'}

# Explorer entry points. Keep the working files and diagnostic tools in install.
foreach($item in @{'Start in VR'='VR';'Start on Desktop'='Desktop'}.GetEnumerator()){
    $target='install\Start Lantern XR '+$item.Value+'.cmd'
    if(!(Test-Path -LiteralPath (Join-Path $root $target))){throw 'Missing launch target'}
    $lines=@('@echo off','setlocal',('if not exist "%~dp0'+$target+'" (echo Extract the entire ZIP first. & pause & exit /b 1)'),('"%~dp0'+$target+'"'))
    [IO.File]::WriteAllLines((Join-Path $root ($item.Key+'.cmd')),[string[]]$lines,[Text.Encoding]::ASCII)
}
Copy-Item -LiteralPath "$source/Getting-Started.html" -Destination "$root/START HERE.html"
foreach($guide in 'Getting-Started.html','Privacy-Policy.md','Installation-and-Removal.md','Release-Notes.md','Licensing.md','Tester-Checklist.md','Diagnostics.md','Known-Issues.md','Laptop-Comparison.md','General-and-VR.md','Create-Shortcuts.ps1','SECURITY.md'){
    Copy-Item -LiteralPath (Join-Path $source $guide) -Destination $dir
}
