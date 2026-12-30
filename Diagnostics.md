# Optional performance report

Find the optional diagnostic tools inside **install**.

1. With the viewer closed, run **Start Performance Test.cmd**. Choose D for desktop or V for VR. Connect a headset before V. Record graphics preset, desktop window size, headset refresh rate, approximate avatar count and what was active. Avoid identifying places, people and window titles.
2. Try one condition for several minutes. For a comparison, close the viewer, collect the first result, then repeat with one deliberate change. Compare after initial loading and use similar camera angles.
3. While running, **Collect Diagnostic Report.cmd** can include a working-set snapshot. Run it again soon after normal exit for the last written samples. The preview opens in Notepad. Closed viewers have no live memory sample. **System Compatibility Check.cmd** includes the same locally available measurements and Windows hardware fields.
4. Read the text before sharing. It is under `%LOCALAPPDATA%\LanternXR-PublicBeta\LanternXR-PublicBeta\Reports`. Delete any fields you do not want shared. The tool does not upload. **Do not attach raw logs**, dumps, chat, passwords, codes, account names, room details, location, unrevised screenshots or window titles.
5. In the Lantern XR Viewer repository choose **Issues → New issue**, select a template and add steps, expected result, observed result and frequency. Drag only the reviewed .txt into the issue editor, preview the post and submit. Other authorized testers can read it. Send sensitive security concerns directly to the maintainer through your invitation channel instead.

## Reading the numbers

Reports summarize available recent intervals from the newest viewer log, with a 16 MiB read limit per file. Check build match before comparison. FPS percentiles describe sampled intervals, not individual frames. Maximum interval and slow counts indicate stalls. Avatar limit is a setting, not an actual scene count. XR reports use a recent matching-in-time rehearsal where available. XR submission rate measures the viewer, not headset display refresh or synthesized frames. CPU and GPU counters have different scopes. Video memory usage can include other activity. Operating system adapter memory can be inaccurate. Warning and error totals are counts only. For missing fields record measurements manually or mark them unavailable. Rehearsal segments, log rotation, disabled counters and sampling times can leave gaps.
