# Run from the extracted matching source. Uses the repository's normal Cargo release profile.
param([int]$Jobs=4)
$ErrorActionPreference='Stop'
$source=Split-Path $PSScriptRoot -Parent
Push-Location $source
try{
    if(!(Test-Path 'LANTERN-REVISION') -or !(Test-Path 'vendor') -or !(Test-Path '.cargo/config.toml')){throw 'Extract the complete source archive first'}
    $env:CARGO_NET_OFFLINE='true'
    $env:CARGO_INCREMENTAL='0'
    $env:CARGO_PROFILE_RELEASE_STRIP='symbols'
    $env:CARGO_PROFILE_RELEASE_DEBUG='false'
    $env:CARGO_TARGET_DIR=Join-Path $source 'target'
    $opts=@("--remap-path-prefix=$env:USERPROFILE=USER","--remap-path-prefix=$source=lantern-src","--remap-path-prefix=$($source.Replace('\','/'))=lantern-src")
    if($env:CARGO_HOME){$opts+="--remap-path-prefix=$env:CARGO_HOME=cargo"}
    if($env:RUSTUP_HOME){$opts+="--remap-path-prefix=$env:RUSTUP_HOME=rustup"}
    $env:CARGO_ENCODED_RUSTFLAGS=$opts -join [char]31
    cargo build --release --locked --offline --jobs $Jobs -p aurora-viewer --bin aurora-viewer --features xr-static-loader
    if($LASTEXITCODE){throw 'Release build failed'}
    $exe=(Resolve-Path 'target/release/aurora-viewer.exe').Path
    python "$PSScriptRoot/Check-Loader.py" $exe
    if($LASTEXITCODE){throw 'Missing built-in OpenXR loader'}
    (Get-Item $exe).VersionInfo.ProductVersion
}finally{Pop-Location}
