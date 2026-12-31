# Lantern XR 10.8 · Public Beta 5

Experimental Windows x64 build based on Aurora Viewer. Modified 30 December 2026. This software is not provided or supported by Linden Lab, the makers of Second Life.

**Before downloading**, read the privacy notice below or [on the project](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/main/Privacy-Policy.md). [Known issues](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/main/Known-Issues.md) · [Installation and removal](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/main/Installation-and-Removal.md) · [Best-effort support](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/issues/new/choose). No Aurora or Linden Lab endorsement, directory listing or certification is claimed.

**Use one viewer at a time.** An earlier Personal session lost the GPU device during overlapping graphics tests. The exact cause is unresolved. This build is unsigned. Use a new folder, keep backups, and do not bypass security protections.

**Content and control notice.** Online activity can include adult content, media, voice, real account actions and payments. Optional RLVa can restrict your viewer. Captured applications may reveal sensitive content, receive real input or reconnect to a previously authorized source. Stop capture and check every broadcast path before going live. Keep your headset's physical boundary enabled.

## Changes since Public Beta 4

- Local arm movement from controllers, optional hand and finger poses, elbow response, controller pitch and separate bare-wrist adjustments. Other viewers do not receive a new tracking stream.
- Use the open hand, controller or X next to Recenter to change both arms. X restores ordinary animations. Input off blocks bare-hand actions while your avatar’s fingers can still move. Bare-hand interaction starts off.
- Preferences → VR → Tracking has Apply and Cancel above the controls. You can set each side separately, including Auto.
- Seated first-person Recenter uses the avatar’s facing direction. Clear All in the VR notification center uses the native dismissal rules, preserving unanswered requests.
- Back up your existing Public Beta profile while the viewer is closed. Extract into a fresh folder and keep Beta 4 for rollback.
- A runtime may emulate devices. If fingers still click, disable Hand Tracking in Virtual Desktop → Input using a controller. If controller rays disappear, use your mouse to switch to Controller and release both triggers and grips. See Known-Issues.md.

## Which file to get

- **Lantern-XR-Windows-x64.zip** contains the viewer. Verify it against **SHA256SUMS.txt**, extract everything together and open **START HERE.html**. Launch with **Start on Desktop.cmd** or **Start in VR.cmd**.
- **Getting-Started.html** is a standalone searchable handbook. **Tester-Checklist.md** is the test card.
- **Lantern-XR-Corresponding-Source.zip** contains the matching viewer, build scripts, revision and offline Cargo dependencies. **Dependency-Notices.zip** contains supplemental notices. GitHub's auto-generated source archives omit vendored dependencies.

See [the Third-Party Viewer Policy](https://secondlife.com/corporate/third-party-viewers) and [project licensing](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/blob/main/Licensing.md).
