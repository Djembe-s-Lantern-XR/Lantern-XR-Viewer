$ErrorActionPreference='Stop'
$live = @(Get-Process -Name aurora-viewer,LanternXR,LanternXR-Beta,LanternXR-PublicBeta,AuroraViewer -ErrorAction SilentlyContinue)
if ($live.Count) { throw 'Viewer active. Defer graphics tests and other viewer launches until the session ends.' }
