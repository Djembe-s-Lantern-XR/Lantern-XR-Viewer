[All topics](README.md) &nbsp; / &nbsp; Performance and help

# Read FPS, repeat and frame age

Compare like with like. A video panel refreshing at 30 FPS can coexist with a 72 Hz headset.

**Rehearsal → live readings**

1. **Check frame time.** At 72 Hz the frame budget is about 13.9 ms. Look for sustained increases in CPU or GPU time and for spikes. A viewer rate near 36 FPS is about half of 72. That number alone cannot identify the cause.

2. **Check capture separately.** Capture FPS describes the incoming application image. Age tells you how old the received frame is. Repeat counts uses of an earlier capture image. A quiet score or a slower source can repeat normally.

3. **Compare one change.** Pause all captures, then resume them. Lower one panel’s rate or resolution and compare. A high repeat count with increasing age during moving video is more useful evidence than repeats on a still page.

4. **Check the rest of the scene.** Consider object complexity, textures, shadows, video, avatar detail, second cameras and recording. Fewer avatars alone cannot guarantee a higher rate. Mark missing counters as unavailable.

> Performance Mode filters notifications. Use Rehearsal for performance measurements.

## Related instructions

[Record a rehearsal](record.md) · [Make scores and browser text readable](readability.md) · [Collect a safe diagnostic summary](report.md)

---

← [Record a rehearsal](record.md) · [All topics](README.md) · [Collect a safe diagnostic summary](report.md) →
