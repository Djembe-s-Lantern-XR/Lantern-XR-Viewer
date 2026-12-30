# Lantern XR 10.8 · Public Beta 4

Experimental Windows x64 build based on Aurora Viewer. Modified 30 December 2026. This software is not provided or supported by Linden Lab, the makers of Second Life.

**Before downloading**, read the privacy notice below or [on the project](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/main/Privacy-Policy.md). [Known issues](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/main/Known-Issues.md) · [Installation and removal](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/main/Installation-and-Removal.md) · [Best-effort support](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/issues/new/choose). No Aurora or Linden Lab endorsement, directory listing or certification is claimed.

**Use one viewer at a time.** An earlier Personal session lost the GPU device during overlapping graphics tests. The exact cause is unresolved. This build is unsigned. Use a new folder, keep backups, and do not bypass security protections.

**Content and control notice.** Online activity can include adult content, media, voice, real account actions and payments. Optional RLVa can restrict your viewer. Captured applications may reveal sensitive content, receive real input or reconnect to a previously authorized source. Stop capture and check every broadcast path before going live. Keep your headset's physical boundary enabled.

## Changes since Closed Beta 3

- Integrates the remaining Aurora changes through v0.9.16-beta.20261229.2 and v0.9.16-beta.20261230.1. Two subsequent merged changes address native gamepad pitch and consecutive material edits. The [integration record](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/main/docs/lantern/INTEGRATION.md) separates them.
- Includes dense mesh simplification improvements, rigged normals, attachment menus after crossings, avatar sit handling, account attachment limits, deterministic inventory Favorites, material variants and selection of invisible objects in Build. Check the new **Select invisible objects** option if a transparent surface intercepts editing.
- Includes the official ray-tracing memory fallback. It is separate from recovery after loss of a graphics device. The original rigged blend optimization and group chat join queue are retained.
- Keeps independent windows, native UI, keyboard, mouse, controller and camera controls, workspaces, optional capture, HUD and editing tools. This channel has its own settings, credentials and cache. It does not import your other viewer's settings or app permissions.
- Uses the existing 8 MiB MSVC startup stack reservation. No automatic beta updates or live crash submissions. Hardware performance and compatibility require direct testing.

## Which file to get

- **Lantern-XR-Windows-x64.zip** contains the viewer. Verify it against **SHA256SUMS.txt**, extract everything together and open **START HERE.html**. Launch with **Start on Desktop.cmd** or **Start in VR.cmd**.
- **Getting-Started.html** is a standalone searchable handbook. **Tester-Checklist.md** is the test card.
- **Lantern-XR-Corresponding-Source.zip** contains the matching viewer, build scripts, revision and offline Cargo dependencies. **Dependency-Notices.zip** contains supplemental notices. GitHub's auto-generated source archives omit vendored dependencies.

See [the Third-Party Viewer Policy](https://secondlife.com/corporate/third-party-viewers) and [project licensing](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/main/Licensing.md).
