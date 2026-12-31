# Public Beta 6 · Desktop-first startup and capture

Derived from Aurora Viewer v0.9.16-beta.20261231.1 at 85611f5b26ad70aefcb52f5008f4b75f2f3f481d, including v0.9.16-beta.20261230.2 at a80492f7b2723d1e532cec8dfa0ddc99b3133ac0. Both original histories are retained. The integration keeps a single Windows stack reservation, existing profile isolation and both sets of localization keys. The dependency lock is unchanged from Beta 5.

- General VR changes include separate object confirmation panels, Avatar camera orbit and presets. Native actions still determine permissions and confirmation requirements.
- Capture changes prepare CPU Compatibility uploads on the capture worker. Bounded staging slots avoid waiting for the consumer. The older upload path remains available with LANTERN_XR_CPU_UPLOAD=0. Local rehearsal metrics include frame waits and pose costs. No avatar scheduling experiment is enabled.
- The --vr-ready switch prepares an XR-capable device while waiting for explicit user entry. The older --vr startup path remains separate. Both use the existing runtime failure guard.
- Distribution changes include an optional per-user Windows Installer package, one shortcut and a portable ZIP. They do not change the public beta profile, runtime registration, driver settings or the official viewer.
- AI assistance was used for implementation, release tooling and documentation. These are independent experimental changes. No upstream acceptance is implied.

# Public Beta 5 · Local tracking

## Public Beta 5

This release builds on the published Public Beta 4 source c30aea38f96226075488e007f5254fde9dcca287 and documentation c0a90de5f6388013e8e68bdb4c82c69328540907. It retains the same Aurora base c183118611db24481a8cf9bc40b55a8e9b50fe2b. No upstream merge or external tracking service was introduced. The historical integration record follows.

- Local controller arms, optical hand poses and per-side calibration use the renderer’s existing predicted frame and avatar skeleton. The wrist switches both sources. Bare-hand actions start off and use a separate permission from avatar pose sampling. Runtime support and limitations are described in Known-Issues.md.
- Input changes, seated camera alignment and notification dismissal are separate from the product resources and documentation. The public beta keeps the existing profile namespace. Settings absent in older profiles receive defaults. Back up a profile before switching versions.
- AI-assisted development included implementation, test fixtures and documentation. Physical device acceptance belongs to the tested build. Review the release notes and tester checklist for manual steps. The original Aurora authors and dependencies retain their respective attribution.

---

# Aurora integration · Lantern XR 10.8 Public Beta 4

**30 December 2026** · Candidate for evaluation. No upstream submission.

## Exact release selection

- Closed Beta 3 viewer `6a3214f7153fa7b15877866cf2194ef4c30ba8d6` already incorporated official [cee68a3fa94c4692be25b16a442ea8659cff22ed](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/cee68a3fa94c4692be25b16a442ea8659cff22ed). This is the common ancestor with both requested tags. Git ancestry determined duplicate changes, including fixes released later than their commits.
- [v0.9.16-beta.20261229.2](https://github.com/Aurora-Viewer/Aurora-Viewer/releases/tag/v0.9.16-beta.20261229.2) resolves to `00dd9c2d8f181c723813100a0ab02474fc39caa8`. Added the remaining 15 commits.
- [v0.9.16-beta.20261230.1](https://github.com/Aurora-Viewer/Aurora-Viewer/releases/tag/v0.9.16-beta.20261230.1) resolves to `c183118611db24481a8cf9bc40b55a8e9b50fe2b`. Added 22 more. The second tag contains the first. The integration used that ancestry once. Both tag targets and tree IDs matched the release repository's GitHub API records with verified commit status. That is not a separate claim of cryptographic tag signing.
- Separately applied [#7599](https://github.com/Aurora-Viewer/Aurora-Viewer/pull/7599), `7b3abcc70f16365efcf490aa6140c8284281a9d9`, and [#7619](https://github.com/Aurora-Viewer/Aurora-Viewer/pull/7619), `5bd61627fb870c7a924476d39fd3a4b5681a41aa`, with original authorship. Both were merged into Aurora after the requested tags. These address native gamepad pitch and changes to the same face while material requests are pending. Neither requires a second XR joystick binding or a new material editor.
- [#7622](https://github.com/Aurora-Viewer/Aurora-Viewer/pull/7622) was open at the integration cut. Its proposed stack reservation overlaps the existing Windows 8 MiB reservation. Retain a single reservation and the existing saved-preset initialization fix. The proposal's default construction changes are not included. Reevaluate after upstream acceptance, especially partial preset and old graphics settings tests.
- Main was inspected at `3974081698c38ca3eb4bf8bd9e9adf9aa07e8b39` for context only. Later unrelated changes, including plugin pack 6, are excluded. The Cargo lock remains unchanged. The tagged media plugin configuration is pack 5. Runtime media components and external codecs require separate verification.

## Code review decisions

43 paths were touched by both lines of development. Five required explicit conflict resolution.

| Files | Resolution and verification target |
|---|---|
| en.ftl, fr.ftl, ja.ftl | Keep the new Quick Find strings including the old search alias. Keep all unrelated VR strings and check for duplicate Fluent IDs per language. |
| aurora-viewer/build.rs | Use Aurora's relative MSVC icon path method with the Lantern artwork. Retain the non-MSVC path and independent executable metadata. Verify loader and stack after linking. |
| aurora-viewer/src/app.rs | Preserve the existing streaming duration measurement at its previous boundary and send SyncHostImages when textures report host wants. No additional frame loop. |

## Compatibility decisions

- **Rendering** — Retain prior specialized rigged blend passes and take the official skinning normal corrections and dense mesh simplification. Ray-tracing allocation pressure can now fall back without blanking the world. This does not address every device loss or guarantee higher VR frame rates.
- **World and avatar** — Use native per-account attachment limits, script menu route recovery after crossings, auxiliary bakes and animation override sit handling. Preserve local controller ownership, camera transforms and room alignment.
- **Building** — Keep the existing VR handles, HUD and ray entry points. The shared scene applies the official invisible-selection setting and grab exception. Use native material variants and the pending-material logic. Verify transparent targets, three consecutive face edits, permission denial and undo on a test object.
- **Chat, UI and inventory** — Keep the prior group join queue and native conversation selection, add Lines mode and moderator handling, and adopt deterministic Favorites lookup. Test both desktop and hosted panels. Do not create alternative copies of native stateful windows.
- **Packaging** — Keep Lantern assets, product labels, credential namespaces, crash handling, links and diagnostic preview out of Aurora contributions. The candidate has a new data namespace and no automatic transfer of another viewer's authorized app selections. Back up before attempting any migration. Releases need independent testing even when the same features worked in Personal.

The complete source ZIP names the final code revision in LANTERN-REVISION. See [test card](../../Tester-Checklist.md) and [provenance](PROVENANCE.md). The commit ledger below describes source ancestry, not manual validation.

## Already present from the previous official beta to the fork base

- [624a0723d](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/624a0723d2e456141532bf8fe71c33dbd6ed79af) feat(ui): Command Search opens as a small field, and its lists end after 16 rows (#7529)
- [992679a6c](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/992679a6c48aff70089f28d95142dfbd9eff5d42) feat(render): bokeh in the photo mode, lights out of focus become discs (#7527)
- [171d659b3](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/171d659b3505bfc7711ca95078ce379b85c875d7) perf(render): skip unused joint matrices on rigged meshes (#7514)
- [5a081f486](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/5a081f4861695699c9c568d25fcd9a550657100b) fix(avatar): a light trigger pull stays light on a DualSense (#7533)
- [860359946](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/8603599460e26d3774dc1f188d391361689af489) fix(render): a mirror in a room shows the room as it is, and holds still (#7525)
- [954cdb550](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/954cdb55024838117f30022dc44d0d7d7b7c5a40) fix(render): count each measured GPU frame once in the profile's averages (#7475)
- [02eaa7ef5](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/02eaa7ef541226ebda9ff2b9fd06b57f5f9cbea8) feat(ui): videos and sounds play in the built-in browser on Windows (#7536)
- [379b53648](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/379b5364878f1529aeb8821cb69bf5eff9e24a29) docs(tooling): short README, its content moved to the wiki (#7537)
- [d542a24fd](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/d542a24fd15d0122d4f6e12337a4782b710568bd) chore(tooling): reopen an issue when its reporter answers (#7546)
- [45a542520](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/45a542520b28da79efce258b681bce64869aa547) fix(chat): trust auroraviewer.com again and use it for the viewer's links (#7548)
- [65e7e643c](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/65e7e643cd59c0dbf4090cd5d1ec89e893429826) docs(tooling): fix the pointers left by the short README (#7550)
- [a25930342](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/a259303424ad749fcc9e5a3c2958f9170df2e2f4) chore(tooling): build the media plugins pack 5 without VLC on Windows (#7545)
- [0dda7c711](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/0dda7c711c1d47cb24c7c40cd300957efd5005be) docs(tooling): write down how old issues are closed (#7555)
- [c2f384c67](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/c2f384c6750c1ef5b16bf45c26928ce9711fbc28) docs(tooling): name the website's new address, auroraviewer.com (#7554)
- [2abb4ca6d](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/2abb4ca6d9af2399a7f053abb8ca8e0e2b927b17) perf(render): specialize color-only rigged blends in Layers and Split (#7552)
- [3c27186aa](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/3c27186aa43e8648b550bb445f3fe35d2228e386) fix(chat): queue group chat messages until the server confirms the join (#6948)
- [3226888fd](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/3226888fdaf5ecd2ac93c3974db01414b7826ff3) fix(audio-voice): keep worn-sound blocks on attachment loops and stop loops that outlive their source (#6927)
- [a192651be](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/a192651be4bee52171fe26b19dcb76ed13add681) feat(nameplate): slide overlapping name tags apart like Firestorm (#5938)
- [cee68a3fa](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/cee68a3fa94c4692be25b16a442ea8659cff22ed) fix(ui): Enter on the update prompt no longer logs in (#7310)

## First requested tag, remaining changes

- [901d1aa0d](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/901d1aa0dfb973f9afd2897f8cd2776290b51eed) fix(inventory): apply OpenSim InventoryDescendents for bought contents (#7399)
- [e82d8fb74](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/e82d8fb74fb4352f2dca79d4dd81997d18264bcc) fix(ui): block by name keeps the exact name (#7100)
- [06de739d6](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/06de739d6c5e380a31c633a5199d5024a9715576) fix(chat): Display moderator badges on own group chat messages (#6275)
- [e88d6f005](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/e88d6f0052aabc55cdf17ba468df85d866abaa3e) feat(network): fetch OpenSim host bakes over UDP when the grid has no appearance service (#3484)
- [7b4482e62](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/7b4482e628e954b8bcc8b6ab3fa61494caa9d6a1) fix(inventory): pick Favorites folder under My Inventory deterministically (#7322)
- [0936ee9dd](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/0936ee9ddbd971a91d1d9e91cf4dc1145cf6e85d) feat(chat): plain text messages in the Lines (Legacy) style, like Firestorm (#6257)
- [e742b331b](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/e742b331bf6a14bb736e6bc72d4f8d23a18747ae) test(tooling): two tests no longer fail when the machine is busy (#7556)
- [17985d9b8](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/17985d9b80e302e5e5c81b6d86bcff859dd23481) fix(world): script menus on worn attachments and vehicles keep working after a region crossing (#7408)
- [fb45785eb](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/fb45785eb604dc9b946ba975ffb94b0bac5cbbd3) fix(chat): the text you read no longer jumps at midnight (#7560)
- [a84996e8e](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/a84996e8e667566d763ee48fa401cff1201d8684) feat(render): bokeh lights among the studio lights (#7551)
- [448f36dd3](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/448f36dd3a6962bbe3dfbd638cccdcb79a042f7c) chore(tooling): generated build files no longer name the checkout's folder (#7093)
- [ff5d5d9ac](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/ff5d5d9ac282cc6a316c8ea20a3d45e20995653e) fix(ui): arrow keys move through the Search results (#7107)
- [8dc5e4c51](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/8dc5e4c510cf7ffe77c5f7084f2e96f4e3b407ca) fix(chat): each mention opens its own profile when a later one wraps (#7109)
- [f406ae5a2](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/f406ae5a2d40b3384d490ed98cad9e1810eb8420) fix(ui): Picks in the classic profile, with a picture you can change (#7071)
- [00dd9c2d8](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/00dd9c2d8f181c723813100a0ab02474fc39caa8) chore(ui): use the media plugins pack 5 on Windows (#7568)

## Second requested tag

- [bb613ced0](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/bb613ced0a44ec6c2d6da34d9600dd7184e40e25) fix(ui): Enter logs in from the switches and the eye of the password window too (#7575)
- [764b72374](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/764b72374737e077f012f786fa1d5f11125e8d92) fix(ui): show videos whole and in their own colours on Linux (#7578)
- [6532ac9c9](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/6532ac9c9fa01eb15f5e43eb1de8e83f9370b054) fix(network): ask for changed cached objects with CacheMissType 1 (#7127)
- [0ebb8f9ea](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/0ebb8f9ea7a0024b17fa6e62d1fe2b023452b27a) fix(render): stop losing frames on a Mac while the probes capture terrain (#7577)
- [6c341af39](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/6c341af39cb020d1fd44b4d429510dd31f47442b) feat(ui): Command Search is now called Quick Find (#7564)
- [1d97dbbda](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/1d97dbbda58cdbff4608193f38bd053933574ba7) test(ui): 77 tests no longer depend on the language of the PC (#7579)
- [858953267](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/85895326710ebd34de814ac86a6d04e51bd7e9c8) fix(network): drop a group invitation whose fee cannot be read, like Firestorm (#7581)
- [56a68eaaa](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/56a68eaaa7b326eddbfd9b2d922f539a097891fd) fix(build-tools): an orphan cannot be selected, like the Second Life viewer (#6357)
- [26a3e0b3d](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/26a3e0b3dad3cad2f5958b12f214c5c5ca00e40d) fix(avatar): the AO's sit plays over its base sit (#6355)
- [6b89321d4](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/6b89321d4242bfd17d49c8ec740d5e35ce1b0b64) fix(avatar): opaque aux bake shows over the add-on face it lies on (#6364)
- [b624835c4](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/b624835c490cf3814f8ae86a976530460c2a9dc7) chore(ui): use the media plugins pack 5 on Linux and macOS (#7584)
- [f196987d5](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/f196987d5b9e9a92077a66a7452016fa75c179ef) fix(ui): say why "Upload all" is greyed when the balance is too low (#7586)
- [4d6fa6753](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/4d6fa675344b42ca26ef16f9180c83c474fc2be0) fix(render): the world stays drawn when ray tracing finds no room in video memory (#7562)
- [087aaa60a](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/087aaa60af98a65b5aa02d0911c116ef7561aacb) fix(build-tools): select invisible objects in Build, on by default like the Second Life viewer (#6922)
- [c9da714b2](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/c9da714b28d1d22905ff7b1c6b9c17c10e65c0d5) fix(render): move rigged normals by their skinning matrix, like the Second Life viewer (#6818)
- [19b853047](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/19b85304756c5f121360027050993029bd12db84) fix(build-tools): a Blinn-Phong edit waits until the face's material is known (#7572)
- [d3948659f](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/d3948659f975b5eae6b5b31de56754ede9b7000d) feat(build-tools): material variants in the material editor (#4643)
- [4637805b0](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/4637805b0c6d1a1769ea684692fb8af212ab432d) perf(macos): raise frame thread priority during CPU contention (#7538)
- [519b5089a](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/519b5089a270d42bddc797a22c9cf33deb518808) perf(render): simplify dense meshes faster while the scene loads (#7597)
- [75fd61791](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/75fd6179119078d0da9fa5dd2e059310e2136392) fix(avatar): use the account's attachment limit instead of a fixed 38 (#7489)
- [9945dc72b](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/9945dc72b4e0a680afb50fc6d4261c386c2b474b) fix(network): tell a failed login connection with its cause (#7561)
- [c18311861](https://github.com/Aurora-Viewer/Aurora-Viewer/commit/c183118611db24481a8cf9bc40b55a8e9b50fe2b) fix(network): the region's own sky comes at login when the grid is not ready yet (#7605)
