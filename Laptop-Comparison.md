# Desktop laptop comparison

Use the ordinary desktop launcher. No headset, controllers or VR runtime are required. This test does not change Windows graphics settings. Windows 10/11 x64 and a Vulkan graphics driver are needed. A Vulkan DLL alone cannot establish feature support.

1. Run **System Compatibility Check.cmd**. Record Windows version, CPU, installed RAM, adapters and drivers. Check dedicated graphics memory in Task Manager → Performance → GPU. The Windows AdapterRAM field is approximate and can truncate above 4 GiB or describe shared graphics incorrectly. If available, compare the actual selected Vulkan adapter in the report after launch. Record any missing library or startup error. Stop if blocked.
2. Try **Start Lantern XR.cmd**. Time launch to login screen separately from login to a responsive world. Test typing, menus, inventory and scrolling while textures arrive. Note checkerboards, missing avatars, freezes, graphics errors and whether switching apps stays responsive. Keep the laptop on the same power source throughout.
3. For an optional lighter starting point, open **Preferences → Graphics**, choose **Low**, try **32 m** draw distance where available and record the exact settings the viewer accepted. Match window size, resolution, visible avatars, shadows and frame limit across viewers. Never copy settings folders between products. If the same settings are unavailable, note the difference.
4. Run only one viewer at a time. Use **install → Start Performance Test.cmd** then D. After loading, stand in a quiet place for two minutes and a populated place for two more. Observe time until surfaces sharpen and nearby avatars finish loading. Let the scene settle before measuring. Repeat with official Aurora at similar times, view direction and settings. Try a second pass after the cache warms.
5. Compare frame rates and memory from the same tools where possible. Collect the beta's report and review it. Note thermal throttling or sustained fan noise if apparent. Do not attach any raw logs.

| Observation | Aurora | Beta |
|---|---|---|
| Version, adapter, driver | | |
| Preset, size, distance, avatar limit | | |
| Startup / login seconds | | |
| Quiet / populated FPS | | |
| Texture / avatar load time | | |
| Working set at start / end | | |
| Responsiveness / rendering errors | | |

**Report even a startup failure.** Use the Desktop performance issue template. Share approximate crowd size only. Nothing here guarantees support for a particular laptop.
