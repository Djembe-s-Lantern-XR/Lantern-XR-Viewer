# Optional. Run from the extracted Windows package. No changes to the shell or registry.
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'LanternXR-PublicBeta.exe'
if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Extract the complete Windows package first.' }
$shell = New-Object -ComObject WScript.Shell
foreach ($mode in 'Desktop','VR') {
    $cmd = Join-Path $PSScriptRoot "Start Lantern XR $mode.cmd"
    $path = Join-Path $PSScriptRoot "Lantern XR Beta 5 $mode.lnk"
    if (!(Test-Path -LiteralPath $cmd -PathType Leaf)) { throw "Missing $cmd" }
    if (Test-Path -LiteralPath $path) { Write-Warning "Keeping existing shortcut $path"; continue }
    $link = $shell.CreateShortcut($path)
    $link.TargetPath = $cmd
    $link.WorkingDirectory = $PSScriptRoot
    $link.IconLocation = "$exe,0"
    $link.Save()
    $check = $shell.CreateShortcut($path)
    if ($check.TargetPath -ne $cmd -or $check.WorkingDirectory -ne $PSScriptRoot -or
        $check.Arguments -or ($check.IconLocation -replace ',\s*0$', '') -ne $exe) { throw "Check $path" }
}
