# Known issues and testing boundaries

## Local tracking and input

Optical hands require usable joints from the runtime and an unobstructed view. Finger positions and thumb bends vary by avatar and attachment. First Person requires avatar visibility. Flycam uses normal animations. Bare-hand actions require runtime support. If a runtime identifies a pinch as a real controller or sends a Windows click, it can bypass source filtering. Without reliable source labels, selecting passive hands can also disable controller input on that side. Keep a mouse nearby. Try Controller on both sides and release all triggers. If necessary press Esc and change the settings on desktop. The wrist X selects animations, and does not close the toolbar.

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

## Desktop startup and capture

- This beta is unsigned. Windows or local policy may block it. Keep protections enabled. The installer leaves portable copies in place. Open only one copy at a time.
- OpenXR device preparation happens at startup. If the headset was disconnected or preparation failed, the VR button may offer a restart. Connect the headset before starting Lantern for a smoother transition. Windows permission dialogs can still take focus.
- Capture performance depends on the window, hardware, runtime and other workloads. CPU Compatibility changes how image data reaches the GPU. It does not increase the source frame rate. Check audio and picture timing before performing.
