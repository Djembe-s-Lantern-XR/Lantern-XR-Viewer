[All topics](README.md) &nbsp; / &nbsp; Start here

# Download the Windows viewer

Lantern XR 10.8 Public Beta 6 is based on Aurora Viewer. One Windows download includes desktop and VR. No GitHub account or invitation is required.

**GitHub • Windows x64**

> This software is not provided or supported by Linden Lab, the makers of Second Life. This build is independent, unsigned and experimental. Review the [privacy notice](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/lantern-xr-10.8.0-beta.6/Privacy-Policy.md), [known limitations](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/lantern-xr-10.8.0-beta.6/Known-Issues.md) and [license information](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/lantern-xr-10.8.0-beta.6/Licensing.md) first. Use the [public issue tracker](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/issues/new/choose) for help. Grid content and external media can include mature material. Optional RLVa restrictions can affect actions, chat and camera controls. Capturing a display can reveal other apps. Some features behave differently from the official viewer.

**[Download Windows ZIP](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.6/Lantern-XR-Windows-x64.zip)** · [Checksums](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.6/SHA256SUMS.txt)

1. **Choose your download.** Save the [Windows installer](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.6/Lantern-XR-Setup-x64.msi) and [SHA256SUMS.txt](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.6/SHA256SUMS.txt) together. If you prefer a folder without installing, use the [portable ZIP](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.6/Lantern-XR-Windows-x64.zip) instead. Skip the Code menu and source downloads.

2. **Check the file.** In Downloads type `powershell` in the File Explorer address bar and press Enter. Run this command. Compare all 64 characters with the matching filename in the checksum file. For the portable version, substitute `Lantern-XR-Windows-x64.zip`.

    `Get-FileHash -Algorithm SHA256 .\Lantern-XR-Setup-x64.msi | Format-List`

3. **Install.** Close any running viewer and double-click `Lantern-XR-Setup-x64.msi`. Review the license and follow Windows Installer. Look for one **Lantern XR Public Beta** shortcut on your desktop.

4. **Open Lantern.** For Quest, connect Virtual Desktop to this PC using VDXR first. Start Lantern from the same shortcut either way. Resolve Windows prompts, click back into Lantern and sign in yourself. Stay on the monitor or click **VR** once the world appears.

> Stop if the hash differs or Windows blocks the file. Keep Windows protections enabled. If there is no viewer in your ZIP, you probably downloaded GitHub’s automatic source archive via Code. Use the Windows asset instead.

## Related instructions

[Install once and start from desktop](install.md) · [Update, go back or remove the beta](upgrade.md) · [Privacy, credits and matching source](privacy.md)

---

[All topics](README.md) · [Install once and start from desktop](install.md) →
