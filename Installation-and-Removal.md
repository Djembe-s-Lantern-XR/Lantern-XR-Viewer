# Install, update or remove Lantern XR

**Read Privacy-Policy.md before downloading.** This independent experiment is unsigned. A SmartScreen notice can appear. Do not disable security protections, run as administrator, bypass an organizational policy or make a security exception. Stop and contact the maintainer if a download is blocked or you are unsure of its origin.

## Install for your Windows account

1. With all viewers closed, back up the two public beta folders below. Keep your working beta.
2. From the [release page](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/tag/lantern-xr-10.8.0-beta.6) save **Lantern-XR-Setup-x64.msi** and **SHA256SUMS.txt**. Open PowerShell in Downloads. Run `Get-FileHash .\Lantern-XR-Setup-x64.msi -Algorithm SHA256 | Format-List`. Compare all 64 characters to the entry for that file. Stop on any mismatch.
3. Double-click the verified installer and follow the prompts. It puts the program and Getting-Started.html in `%LOCALAPPDATA%\Programs\Lantern XR Public Beta` and creates one desktop shortcut. There is no automatic launch.
4. For Quest, connect Virtual Desktop using VDXR. Open **Lantern XR Public Beta**. Resolve any Windows prompts, click back into the viewer and sign in on the desktop. Click **VR** when the world appears. Press Esc to leave VR. Desktop use requires no headset.

## Portable option

Verify **Lantern-XR-Windows-x64.zip** using the same steps with the ZIP filename. Choose **Extract All** into a fresh folder. Open **Start Lantern XR.cmd**. Keep the install folder and START HERE.html with it. This uses the same public beta preferences. Close the viewer before switching versions.

## Update and roll back

Keep the old portable folder. For a later MSI, verify and run the newer installer with the viewer closed. To go back, close Lantern, uninstall the new MSI and use the earlier release. If necessary, preserve your newer profile elsewhere and restore matching profile backups.

## Remove

Quit Lantern. For the installer choose **Windows Settings → Apps → Installed apps → Lantern XR Public Beta → Uninstall**. For the portable version remove only its extracted folder and any shortcuts you created. Both methods leave your beta preferences in place.

For a complete reset, press Windows+R and inspect these paths one at a time. Back up any wanted files. Delete only the innermost beta folders after confirming both names.

- `%APPDATA%\LanternXR-PublicBeta\LanternXR-PublicBeta`
- `%LOCALAPPDATA%\LanternXR-PublicBeta\LanternXR-PublicBeta`

In Windows Credential Manager under Windows Credentials, remove only entries clearly labeled **Lantern XR Public Beta** for this copy if still present. Do not remove another viewer's entries. Separately remove exported files, reports or backups you no longer want. No changes to OpenXR, Windows audio, OBS or graphics preferences are needed.
