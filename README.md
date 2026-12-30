![Lantern XR](docs/branding/README-Banner.png)

# Lantern XR 10.8 · Public Beta 4

**An independent Windows x64 viewer based on Aurora Viewer.** Use the desktop as usual or bring native conversations, inventory and other windows into OpenXR. A physical keyboard and mouse remain useful in VR.

This software is not provided or supported by Linden Lab, the makers of Second Life.

Lantern XR is an experimental project for testing changes we hope to contribute to Aurora. Aurora has not approved or endorsed this build. We claim no listing in the Second Life Viewer Directory. Read [how we handle data](Privacy-Policy.md), [known issues](Known-Issues.md), [changes](Release-Notes.md) and [licensing](Licensing.md) before installing. Use one viewer at a time.

## Start here

| Your goal | What to open |
|---|---|
| Download the viewer | [Beta 4 release and download disclosures](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/releases/tag/lantern-xr-10.8.0-beta.4). Draft assets become available only after publication. |
| Install or remove it | [Step-by-step Windows instructions](Installation-and-Removal.md) |
| Try a headset | [Quest 3 and Virtual Desktop](Guide/headset.md) · [Controller reference](Guide/controls.md) |
| Find a feature | [All 52 instructions](Guide/README.md) · For instant search, open **START HERE.html** in the extracted folder. |
| Test or report a problem | [Test card](Tester-Checklist.md) · [Safe diagnostics](Diagnostics.md) · [Security](SECURITY.md) |
| Evaluate the code | [Build from source](beta/README.md) · [Integration record](docs/lantern/INTEGRATION.md) · [Architecture](ARCHITECTURE.md) |
| Watch the viewer | [Demonstration video slots](docs/lantern/Demos.md) |

1. Under **Assets**, save **Lantern-XR-Windows-x64.zip** and **SHA256SUMS.txt**. Compare the SHA-256 value as described in the installation instructions. GitHub's green Code button downloads source.
2. Choose **Extract All** and use a fresh folder. Keep the entire folder together. Close any other viewer. This unsigned package should never require disabling Windows protections.
3. For a monitor, double-click **Start on Desktop.cmd**. For VR, first connect your headset and OpenXR runtime, then double-click **Start in VR.cmd**. Check for **Lantern XR Public Beta 4** in About.
4. In VR, hold **Y** or use **Shift+F8** for recovery. **Escape** exits VR. Back up your settings before upgrades. Personal, Closed Beta and official Aurora profiles are separate.

## What to expect

Earlier Personal builds have been used with Quest 3 and Virtual Desktop VDXR on Windows and NVIDIA Vulkan. Those sessions do not certify this exact build, other hardware, a particular frame rate or another runtime. Use the [hardware notes and limitations](Known-Issues.md).

![Preview of the wrist toolbar](docs/branding/Wrist-example.png)

*Interface example from the project guide. This is not proof of headset validation.*

Optional window capture can expose other applications and send real input. Scripts and RLVa can restrict behavior if enabled. Media and grid content can include adult material. Review capture and streaming boundaries before sharing your screen. The beta uses manual updates and local diagnostic previews.

## Feedback and credits

[Report a bug or suggest a feature](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/issues/new/choose) using synthetic examples. **Issues are public after release.** Community support is best effort. Do not include raw logs, credentials, private messages or identities. Never send a password to a maintainer.

Derived from [Aurora Viewer](https://github.com/Aurora-Viewer/Aurora-Viewer). Copyright © the Aurora Viewer contributors and other credited authors. Modified through 30 December 2026. See [GPLv3 or later](LICENSE), [notices](NOTICE.md), [third-party materials](THIRD-PARTY-LICENSES.md) and [trademarks](TRADEMARKS.md). Source history retains the original Aurora ancestry. The matching release source ZIP includes locked dependency sources and build scripts.

Development included AI coding assistance. The supplied Lantern XR product identity contains AI-generated artwork. It is kept separate from upstream proposals. See [provenance](docs/lantern/PROVENANCE.md).
