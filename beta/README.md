# Lantern XR 10.8 Public Beta 6 build

This revision adds background preparation of CPU capture uploads, desktop-first launch and a per-user MSI. It retains local hand tracking. Bare-hand clicks start off. Use the wrist switch or Preferences → VR → Tracking. Public beta releases share preferences. Back it up with the viewer closed before testing. Keep old portable folders for rollback.

Independent Windows x64 Aurora derivative, modified 31 December 2026. This build adds the optional curved workspace, room-based portal editing and a Windows stack reservation fix for startup with saved graphics presets. The beta adds seated and controller workflows, spatial UI and capture, building controls and a room-fixed world menu, isolates beta data, uses a separate login channel and disables automatic updates and crash upload. Preserve LICENSE, NOTICE.md, TRADEMARKS.md and third-party notices. This software is not provided or supported by Linden Lab, the makers of Second Life.

This revision brings the shared desk, individual portal adjustments, conversation selection, pointer recovery and virtual floor controls from the tested Personal branch. Package.ps1 copies Getting-Started.html as START HERE.html and includes a second copy in install. The searchable guide is a standalone document and makes no requests while browsing it offline.

## Starting on Windows

Install the MSI and use Lantern XR Public Beta, or extract the full ZIP and open Start Lantern XR.cmd. Both use --vr-ready to prepare the runtime and wait for the VR button. The legacy --vr command remains available for explicit automatic entry.

The viewer package opts in through its default Cargo feature list. Building the viewer with --no-default-features keeps the original opt-in behavior. Existing per-process AURORA_VR_NEARBY_CHAT, AURORA_VR_NATIVE_WORKSPACE and AURORA_VR_CONTROLLERS switches take precedence when present. Use 0 to disable an individual option for troubleshooting. The workspace requires the panel system. No launcher should set these three switches.

## Rebuild the matching release

Use the explicit Lantern-XR-Corresponding-Source.zip asset. GitHub's automatic source ZIP includes tracked source without vendored dependencies. Extract the matching asset to a short path outside other checkouts, on an NTFS disk with ample free space. The full Git object ID is in LANTERN-REVISION. Cargo.lock and vendor with .cargo/config.toml pin the dependency inputs including the wgpu fork. No GitHub account or online Cargo registry is needed for this build after toolchain setup.

Install x64 Windows Build Tools with MSVC C++, CMake, a Windows SDK (including rc.exe), .NET Framework 4.x, Python 3.11 or newer, PowerShell 7, Git, and rustup with the exact x86_64-pc-windows-msvc toolchain from rust-toolchain.toml. See HUMANS.md for toolchain details. Use a fresh PowerShell session with cmake, python and cargo on PATH. Leave AURORA_VERSION_TAG and AURORA_UPDATE_TEST_VERSION unset. From Viewer run

```powershell
./beta/Build.ps1 -Jobs 4
./beta/Package.ps1 -Destination (Join-Path (Split-Path (Get-Location)) 'New Beta Folder')
```

The release uses the repository release profile, symbols stripped and xr-static-loader enabled. The executable is in target/release before staging. Package from the verified executable without launching it. Run the idle guard before viewer or graphics tests. Package.ps1 uses the upstream asset staging script and compiles a local report preview with the Windows Framework compiler. The guide and privacy notices are included. Before redistribution add applicable dependency notices to install. Verify the required Microsoft runtime libraries or install the supported redistributable. Check its licensing before distributing runtime files. The precise bytes can depend on the Windows SDK and tool versions. No bit-for-bit guarantee is made. No browser audio extension, signing key or update service is required. This reproduces the build inputs, without promising identical timestamps or Windows resources.

## Preparing another reviewed revision

From a clean, approved checkout, perform the checks in AGENTS.md and scripts/check.ps1. Save a full verified recovery bundle outside the checkout. Update channel and version together and maintain a unique beta profile independent of Personal. Review all tracked changes, tags, dependency licensing and privacy. Run `cargo vendor --locked --versioned-dirs ../vendor > ../vendor.toml` (PowerShell 7), then `python beta/Export.py ../Source.zip ../vendor ../vendor.toml`. Build from the new archive as above. Check the loader both statically and on an available headset. Test the final extracted package with a fresh profile before distributing. Keep all draft uploads private and approval-gated. No release or automatic push is performed by these scripts.

## Per-user installer

Use Python 3.12 or newer with the portable WiX 3.14.1 binaries on Windows. Use the final, verified portable install directory including the app-local Microsoft runtime DLLs and Dependency-Notices.zip. Run `python beta/Installer.py path-to-install path-to-wix new-output-directory`. The installer includes a shortcut and an uninstall entry. It makes no firewall exceptions or settings migrations. For comparison with the older CPU uploader, set `LANTERN_XR_CPU_UPLOAD=0` in the viewer process environment before launch. This does not force a capture method.
