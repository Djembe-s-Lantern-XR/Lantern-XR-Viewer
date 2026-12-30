[All topics](README.md) &nbsp; / &nbsp; Start here

# Download the Windows viewer

Lantern XR 10.8 Public Beta 4 adds experimental VR tools to Aurora Viewer. One ZIP includes desktop and headset launchers.

**GitHub • Windows x64**

> This software is not provided or supported by Linden Lab, the makers of Second Life. This build is independent, unsigned and experimental. Review the [privacy notice](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/lantern-xr-10.8.0-beta.4/Privacy-Policy.md), [known limitations](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/lantern-xr-10.8.0-beta.4/Known-Issues.md) and [license information](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/lantern-xr-10.8.0-beta.4/Licensing.md) first. Use the [public issue tracker](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/issues/new/choose) for help. Grid content and external media can include mature material. Optional RLVa restrictions can affect actions, chat and camera controls. Capturing a display can reveal other apps. Some features behave differently from the official viewer.

**[Download Windows ZIP](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.4/Lantern-XR-Windows-x64.zip)** · [Checksums](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/download/lantern-xr-10.8.0-beta.4/SHA256SUMS.txt)

1. **Use the official Lantern XR release page.** Avoid third-party mirrors. Close other viewers and GPU test tools before starting. If this candidate is still a private draft, its download links will not work publicly.

2. **Open the [Beta 4 release](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/tag/lantern-xr-10.8.0-beta.4).** Under **Assets**, choose `Lantern-XR-Windows-x64.zip` and `SHA256SUMS.txt`. You can also download the searchable guide on its own.

3. **Check the file.** In the folder containing both downloads, type `powershell` in the File Explorer address bar and press Enter. Run the command below. Compare all 64 characters with the Windows ZIP line in the checksum file.

    `Get-FileHash -Algorithm SHA256 .\Lantern-XR-Windows-x64.zip | Format-List`

> Stop if the hash differs or Windows blocks the file. Keep Windows protections enabled. If there is no viewer in your ZIP, you probably downloaded GitHub’s automatic source archive via Code. Use the Windows asset instead.

## Related instructions

[Extract and choose a launcher](install.md) · [Update, go back or remove the beta](upgrade.md) · [Privacy, credits and matching source](privacy.md)

---

[All topics](README.md) · [Extract and choose a launcher](install.md) →
