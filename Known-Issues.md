# Known issues and testing boundaries

- Run one viewer at a time. A related Personal build lost its GPU device during concurrent graphics testing. The trigger remains uncertain. Aurora’s new ray-tracing memory fallback addresses a separate failure mode. Stop after a freeze and report the time, version, runtime and workload without private data.

- This package still needs independent physical headset and live-grid testing. Curved Workspace depends on the active OpenXR runtime and layer budget. If the surface is unavailable or input feels offset, select Spatial Windows and report the runtime and symptoms.
- Keep the headset boundary active. Stop and use the headset system controls if its boundary or floor no longer matches the room. The viewer's room pins and portal settings do not calibrate the headset boundary.
- The corrected room-fixed world menu needs final physical headset confirmation. Extreme runtime fields of view, font sizes, unusual submenu widths, custom pie arrangements and limited composition layers need special attention. The desktop workspace is optional.
- Windows x64 only. Unsigned. Real graphics and VR compatibility depend on your device and drivers. An OpenXR runtime is needed for VR. Virtual Desktop with VDXR is the main target. Application panels, controller editing, keyboard return, room pins and passthrough remain experimental.
- External app control depends on Windows focus, privilege, graphics mode and the app. Minimized windows, protected media and elevation can prevent capture or input. Try CPU Compatibility at a lower rate to check capture behavior. Each additional panel can cost frame time. Audio stays on its normal path.
- A taskbar selection may be necessary after a focus refusal. Never type secrets while uncertain about focus. A clean eye mirror does not guarantee privacy in OBS, monitor capture or headset casting.
- Performance depends on much more than nearby avatar count. Test performance on your own hardware. SpaceMouse, Xbox, particular HUDs, live DJ tools and streaming setups require independent checks. Do not rely on the beta for a performance without a tested fallback.
- There is no automatic beta update or automatic live crash reporting. Optional media components and network services may have their own requirements. Manual reports contain only available measurements. Read Diagnostics.md first.
- Keep a backup before changing versions. This is an independent experiment. Use the public Issues page for support.
