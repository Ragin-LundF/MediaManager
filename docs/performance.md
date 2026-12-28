# Performance

Measured on 2026-12-28 on a MacBook with an Apple M5 Max (64 GB, internal SSD, macOS 27.3), release build, on a generated
library: 5,000 movies in one folder, 300 series in a second, 100 kids series in a third, 20,000 episodes; 24,665 small
videos, with NFO files and posters of 1000 x 1500 pixels.

| What | Measured | Goal |
|---|---|---|
| Start of the app until all titles are loaded | 0.12-0.14 s (0.6 s the very first time) | < 2 s |
| List of 5,000 movies from the database | 26 ms | < 300 ms |
| List of 400 series | 15 ms | |
| A movie with all details | 0.03 ms | < 100 ms |
| First scan: 5,000 movies / 300 series / 100 series | 0.34 s / 0.57 s / 0.20 s | < 60 s |
| Rescan without changes: 5,000 movies | 0.07 s | < 3 s |
| `ffprobe` for all videos, in the background | 40 s / 93 s / 31 s | |
| Rename: preview / run, 5,000 movies | 0.45 s / 7.4 s | |
| A frame while scrolling fast, median / slowest: posters | 0.8 ms / 2.7 ms | 16 ms |
| ... shelf | 2.8 ms / 12 ms | 16 ms |
| ... table | 1.0 ms / 1.2 ms | 16 ms |
| Memory after scrolling through posters, shelf and table | 348-370 MB | < 500 MB |
| CPU when idle | 0 s of CPU time in 30 s | 0 % |
| Quitting while `ffprobe` runs | 0.2 s | |

After quitting, and after `kill -9`, in the middle of the `ffprobe` job, the database was intact and the next start went on
with the videos that were left.

## Not measured

The screen was locked, and macOS does not draw windows then:

- Frames and memory come from the same views and the same Metal renderer, but painted without a window. A frame is the time
  the main thread needs to draw it; the smoothness on a real display was not seen.
- Idle CPU and quitting were measured with the packaged app, whose window was open but not visible. An animation that never
  ends would only show on a visible window.
- Everything was on a fast internal disk. Network drives are slower, above all for the first scan and `ffprobe`.

## Measure again

```bash
W=$(mktemp -d)
cargo run --release -p mm-app --example generate_library -- "$W/media" 5000 400 20000
MEDIAMANAGER_LIBRARY="$W/media" MEDIAMANAGER_DATA="$W/data" \
  cargo test --release -p mm-app --test performance -- --include-ignored --nocapture --test-threads=1
MallocLargeCache=0 MEDIAMANAGER_DATA="$W/data" \
  cargo test --release -p mediamanager scrolling -- --ignored --nocapture

# The app itself: "titles loaded" in the log, memory, CPU time
scripts/package-app.sh
open -n --env MEDIAMANAGER_DATA="$W/data" --env MEDIAMANAGER_LOG=warn,MediaManager=debug --stderr "$W/log" \
  target/release/MediaManager.app
footprint -p <pid> | grep Footprint; ps -o time= -p <pid>
rm -r "$W"
```

`MallocLargeCache=0` is what the packaged app runs with, see `Info.plist` in `scripts/package-app.sh`.
