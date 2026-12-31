# Lantern XR privacy notice before download

**Public Beta 5 · 30 December 2026**

Read this notice before downloading. Lantern XR is maintained independently. For public, non-sensitive questions use [Lantern XR issues](https://github.com/Djembe-s-Lantern-XR/Lantern-XR-Viewer/issues). For confidential reports, see [Security and privacy](SECURITY.md). Do not post personal details. This software is not provided or supported by Linden Lab, the makers of Second Life.

## What leaves the computer

- Starting an online viewer can contact network services before you sign in. Examples include grid login information, the Aurora news feed and external assets hosted on GitHub. A request can disclose an IP address, time, client version and device or protocol details. Opening web links sends a request to the destination through your browser. **Check for Updates** opens GitHub's Releases page. GitHub handles your GitHub sign-in.
- Signing in sends account authentication material, a login name, credentials derived from the password and applicable verification data to the selected grid over its login connection. Standard viewer login may send machine, installation and network identifiers, channel, version, platform, graphics and start-location details. Use only a trusted grid. Review and accept the grid terms yourself when prompted. The maintainer does not need your password or verification code.
- While connected, the grid and its services receive normal protocol traffic such as region and asset requests, location, camera and movement updates, interactions, viewer performance statistics where supported, communications, uploads and inventory actions. Other users may receive your actions, avatar, messages, media or voice. Grid and service retention is outside the maintainer's control. See [Second Life privacy](https://www.lindenlab.com/privacy).
- Voice, parcel media, streaming, embedded content, searches, translation, GIFs, maps, external links and optional integrations may contact third parties. These may receive media requests, addresses, search terms, submitted content, voice or usage information. For example the GIF integration supports provider analytics events. Disable optional features you do not want. A local extension, stream, recording or screen share has its own privacy boundary.
- This beta disables the built-in automatic updater and live crash submission. It has no new maintainer telemetry endpoint. Rehearsal recording and report generation are local. No report goes to the beta maintainer automatically. This is an implementation review, not a guarantee about external service behavior or an independent network audit.

## The handbook and optional keys

The HTML handbook works offline. Searches and page changes are handled in this browser. Choosing an external link opens GitHub. Optional GIF searches contact the selected provider. Provider keys are stored as plain text in the local settings file. Never share this file or upload it to an issue.

## What stays on this computer

Optional arm, wrist and finger tracking drives your local avatar. Lantern uses OpenXR poses and input source information on this PC. It does not send a joint stream to the grid or to other viewers. It stores your tracking choices and calibration in the public beta profile. Enabling hand interactions can cause ordinary viewer actions, such as sitting or clicking an object. Those actions follow the normal grid rules. Your headset and streaming runtime manage their own tracking and input.

- The normal Windows profile uses **%APPDATA%\LanternXR-PublicBeta\LanternXR-PublicBeta\config** for preferences, account-related files, layouts, saved application selections, physical workspace and diagnostics. **%LOCALAPPDATA%\LanternXR-PublicBeta\LanternXR-PublicBeta** holds local data, cache, logs and Reports. Conversation history, downloaded files, snapshots and exports can also be stored elsewhere according to settings. Logs and crash files can include private names, content, locations, identifiers and paths. Treat them as sensitive.
- Saving a password uses Windows credential storage under a separate beta service. Remembered MFA material, where supported, uses its own credential entry and expiry. Other viewers' credentials are not imported by the beta. The grid may retain sessions independently. Anyone with access to your unlocked account may be able to use a saved login. Avoid remembering credentials on shared computers.
- OpenXR and the installed runtime handle tracked headset, controller pose, button and reference-space information. The viewer uses these to position views and panels and derive in-world actions. Saved layouts may contain room-relative poses, desk measurements and portal masks. Passthrough depends on the runtime or streaming software. Its camera and device processing is separate from Lantern XR. Keep physical data private.
- Window or monitor capture can display every visible pixel in the selected source, including messages, financial details and other users' information. Saved layouts can retain executable identities, matching titles, classes and capture settings. Authorized matches may reconnect. Input forwarding can act on a real application. Stop capture and revoke automatic reconnection when finished. A clean viewer eye mirror does not protect monitor capture, other recording software, headset sharing or a camera pointed at your screen.

## Reports, retention and removal

The optional report tools examine hardware and driver fields, performance samples and event counts locally. A report can identify your system. Review it before you share anything. Public issues, comments and attachments can be indexed or copied by anyone. GitHub handles submitted material under [its privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement). Use GitHub’s edit or delete controls where available. Removal cannot recall copies. Never upload raw logs, dumps, private chat, screens with names, credentials or profile folders.

Files may persist across upgrades until rotated, cleared or deleted. With the viewer closed, remove only the beta folders above and the beta's credential entries as described in [Installation and removal](Installation-and-Removal.md). Delete any exports, report copies and backups separately. Removing local files does not erase grid or third-party records.
