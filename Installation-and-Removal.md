# Install, update or remove Lantern XR

**Read Privacy-Policy.md before downloading.** This independent experiment is unsigned. A SmartScreen notice can appear. Do not disable security protections, run as administrator, bypass an organizational policy or make a security exception. Stop and contact the maintainer if a download is blocked or you are unsure of its origin.

## First installation

Upgrading from Public Beta 4 uses the same Public Beta profile. Close all viewers and make a private backup of both profile folders listed below first. Extract this release into a separate folder. Keep the earlier folder until you have checked your settings, desk alignment and controls. Private previews use a different profile.

1. Read the privacy notice on the [release page](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/tag/lantern-xr-10.8.0-beta.5). This build is for 64-bit Windows.
2. Under **Assets**, download **Lantern-XR-Windows-x64.zip** and **SHA256SUMS.txt**. GitHub's generated source files do not include a ready-to-run viewer. For a rebuild, use **Lantern-XR-Corresponding-Source.zip**.
3. Verify the download. In File Explorer open the folder containing both files, type `powershell` in the address bar and press Enter. Run `Get-FileHash -Algorithm SHA256 .\Lantern-XR-Windows-x64.zip | Format-List`. Compare all 64 characters against the Windows line in SHA256SUMS.txt. Stop on a mismatch.
4. Right-click the ZIP, select **Extract All**, choose a new writable folder such as Documents\Lantern Beta 5 and open the extracted folder. Keep all its files together. Close any other running viewer first.
5. Read **START HERE.html**. Double-click **Start on Desktop.cmd** for a monitor or **Start in VR.cmd** for a headset. The **install** folder contains the optional **System Compatibility Check.cmd** tool. Windows may hide the .cmd ending. A 64-bit Windows PC and a compatible Vulkan graphics device and driver are required. The report tool also uses Windows .NET Framework and WMI. If a runtime library is missing, record its name and consult the maintainer. Never download individual DLLs from third-party sites.
6. Confirm the title and version in About. Sign in yourself only if you choose to test online. Review the grid's terms and use your own MFA. A live transaction or inventory edit is real. To test VR, quit, connect your headset to the PC, start a working OpenXR runtime such as VDXR and use **Start in VR.cmd**. Without a compatible runtime use desktop. See General-and-VR.md.
7. For a timed test open **install** and start **Start Performance Test.cmd**, then D for desktop or V for VR. After a session run **Collect Diagnostic Report.cmd**. Review the text locally. See Diagnostics.md before sharing.

## Update or return to a previous build

**Help → Check for Updates** opens the independent Releases page. Downloads and installation are manual. Your account password belongs only in your viewer. Do not give anyone a password or verification code.

This channel uses its own profile. It will not import official, Personal or Closed Beta settings, accounts, saved window targets or calibration automatically. To return to another channel, quit this one and open its previous launcher. For updates within this channel, quit fully. Keep the previous extracted directory. Back up the two beta folders below to a secure private location before trying a newer build. Verify and extract each release beside the previous one. Starting the new beta normally reuses this profile. If you need to go back, quit and start the old launcher. If a newer settings format causes trouble, rename only the beta folders, restore their matching backups to their original names and reopen the older release. Avoid overwriting newer work. Expect to sign in again if a credential was forgotten.

## Remove

Sign out and forget saved logins in the beta. Exit. Delete only the extracted beta folder, its own shortcuts and its downloaded ZIP if desired. This preserves preferences.

For a complete reset, press Windows+R and inspect these paths one at a time. Back up any wanted files. Delete only the innermost beta folders after confirming both names.

- `%APPDATA%\LanternXR-PublicBeta\LanternXR-PublicBeta`
- `%LOCALAPPDATA%\LanternXR-PublicBeta\LanternXR-PublicBeta`

In Windows Credential Manager under Windows Credentials, remove only entries clearly labeled **Lantern XR Public Beta** for this copy if still present. Do not remove another viewer's entries. Separately remove exported files, reports or backups you no longer want. No changes to OpenXR, Windows audio, OBS or graphics preferences are needed.

## Optional Windows shortcuts

After extraction, open PowerShell in the install folder and run `./Create-Shortcuts.ps1` to add Desktop and VR shortcuts inside that folder. Each uses the packaged viewer's icon and the original .cmd launcher. You can copy the shortcuts to your desktop. If you move the installation, create fresh shortcuts in its new location. If local policy restricts scripts, use the original .cmd files directly.
