[All topics](README.md) &nbsp; / &nbsp; Start here

# Start on Quest 3 with Virtual Desktop

Start with a working Virtual Desktop connection. VDXR is the intended OpenXR runtime for this setup. SteamVR is optional.

**Quest 3 → Virtual Desktop → PC**

1. **Prepare the room.** Confirm the headset boundary matches the room, clear the area and keep the keyboard close. If the boundary looks wrong, stop and check it in Quest Home.

2. **Connect.** Start the Virtual Desktop Streamer on the PC. Connect from the headset, check that VDXR is your OpenXR runtime and wake both controllers. Make sure Virtual Desktop forwards them.

3. **If a pinch clicks things after you set down the controllers**, pick up a controller, open Virtual Desktop on the headset and check **Input → Hand Tracking**. Turn this off to prevent automatic switching to hands when the controllers sleep. Leave controller tracking enabled. This also affects other apps using Virtual Desktop.

4. **Start in VR.** Use `Start in VR.cmd` in the extracted folder. Sign in yourself. If still in desktop view, use the viewer’s VR control. On first use, verify depth in both eyes and free head movement before walking.

5. **Find viewer menus.** Use More or Customize Toolbar to add Viewer menus, VR Settings, Build, Appearance and Log out as needed. Log out ends your session. Exit VR returns you to the desktop. Close Application quits the viewer.

6. **Exit safely.** Finish or cancel any active edit. Press `Esc` to leave VR or use **VR recovery → Exit VR**. The desktop session can stay open. Use the VR control again to re-enter.

> If you see “VR is unavailable”, check the PC connection and active OpenXR runtime, then restart using the VR launcher. A connected desktop stream alone does not prove that an OpenXR session is available.

## Related instructions

[Take a two-minute first tour](first.md) · [Get a missing wrist menu or window back](recover.md) · [Tell the boundary and portals apart](boundary.md) · [Move your hands without clicking](tracking.md)

---

← [Extract and choose a launcher](install.md) · [All topics](README.md) · [Take a two-minute first tour](first.md) →
