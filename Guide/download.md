[All topics](README.md) &nbsp; / &nbsp; Start here

# Download the Windows viewer

Lantern XR 10.8 Public Beta 5 is based on Aurora Viewer. One Windows download includes desktop and VR. No GitHub account or invitation is required.

**GitHub • Windows x64**

> This software is not provided or supported by Linden Lab, the makers of Second Life. This build is independent, unsigned and experimental. Review the [privacy notice](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/lantern-xr-10.8.0-beta.5/Privacy-Policy.md), [known limitations](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/lantern-xr-10.8.0-beta.5/Known-Issues.md) and [license information](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/lantern-xr-10.8.0-beta.5/Licensing.md) first. Use the [public issue tracker](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/issues/new/choose) for help. Grid content and external media can include mature material. Optional RLVa restrictions can affect actions, chat and camera controls. Capturing a display can reveal other apps. Some features behave differently from the official viewer.

**[Download Windows ZIP](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.5/Lantern-XR-Windows-x64.zip)** · [Checksums](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.5/SHA256SUMS.txt)

1. **Save the Windows ZIP.** Use [Click here to download Lantern XR for Windows](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.5/Lantern-XR-Windows-x64.zip). Save [SHA256SUMS.txt](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.5/SHA256SUMS.txt) in the same folder. Skip the Code menu and source files.

2. **Check the file.** In the folder containing both downloads, type `powershell` in the File Explorer address bar and press Enter. Run the command below. Compare all 64 characters with the Windows ZIP line in the checksum file.

    `Get-FileHash -Algorithm SHA256 .\Lantern-XR-Windows-x64.zip | Format-List`

3. **Extract the ZIP.** Stop if the hash differs. In Downloads, right-click `Lantern-XR-Windows-x64.zip` and choose **Extract All**. Open the new folder and keep its contents together. Close any other viewer before starting.

4. **Choose a launcher.** For Quest 3, connect using Virtual Desktop and VDXR, then double-click `Start in VR.cmd`. For a monitor, double-click `Start on Desktop.cmd`. Windows may hide the .cmd ending.

> Stop if the hash differs or Windows blocks the file. Keep Windows protections enabled. If there is no viewer in your ZIP, you probably downloaded GitHub’s automatic source archive via Code. Use the Windows asset instead.

## Related instructions

[Extract and choose a launcher](install.md) · [Update, go back or remove the beta](upgrade.md) · [Privacy, credits and matching source](privacy.md)

---

[All topics](README.md) · [Extract and choose a launcher](install.md) →
