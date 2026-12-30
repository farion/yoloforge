# Desktop render diagnostics

The SDL desktop has an opt-in, bounded 20-second frame capture. It records
timings, repaint call sites and resource counts, never prompts, image contents,
credentials or conversation text.

Create an empty `render-profile.request` in the **desktop user's** YoloForge
data directory. On Windows this is normally
`C:\Users\<user>\AppData\Local\yoloforge\YoloForge\data`.
An agent's isolated `USERPROFILE` / `LOCALAPPDATA` is not that directory.

The existing native filesystem watcher consumes the request, including while
the application is already running. No restart, sign-in or administrator
privileges are needed. A request at startup works as well. Capture the slow
state before closing a tab or restarting the application.

The result is `render-profile-<pid>-<timestamp>.jsonl` beside the request.
Capture stops automatically; another request starts a new capture. A request
during an existing capture finishes that capture first. The writer and process
memory sampler run outside the UI thread, using a bounded output queue.

Interpret the two-second records as follows:

- `stages`: call count, total wall time, maximum single-call wall time and
  thread CPU time where supported (Windows and Linux). Nested stages overlap;
  do not sum them as independent work.
- `gl.swap`: screen presentation / VSync wall time. Compare CPU time before
  treating waiting as CPU work.
- `image.dimensions`, `image.preview_request`, `image.texture_upload` and
  `image.tiles_upload`: work on the UI thread.
- `image.decode_worker`: background decode time, attributed when its result
  reaches the UI. It is not UI-thread work or time spent waiting in a queue.
- `resources`: texture count/bytes and thumbnail/dimension cache entry counts,
  including pending thumbnails.
- `process_memory`: resident and virtual bytes sampled by the writer; shared
  by all windows in this process. Do not sum it across window records.
- `background.total`: state progression for a hidden, minimized or occluded
  window without egui layout, texture painting or a buffer swap.

Regression tests use headless egui passes, simulated presentation times and
native file notifications. They do not start a user GUI, Factory or database.

## Debug CPU replay

Run `cargo test --locked -p factory-gui --bin yoloforge-gui desktop_cpu_replay -- --ignored --nocapture`
with no other tests in the process. The replay uses the same profiler, application
and egui tessellation at 1360 × 900. Each case warms for one second, then captures
two seconds with simulated 60 Hz presentation. `cpu_percent` here is UI-thread
time relative to **one** logical processor; it excludes GPU presentation. Memory
is resident bytes for the whole test executable, including retained allocator
pages from earlier cases. A sleeping window has no frame record.

The per-window scheduler waits for input, a coalesced backend message, an
application deadline or egui's next repaint. A hidden window can drain a burst
across multiple batches without running egui. For visible windows, delayed
repaints account for the display interval egui already deducted, even when
swap returns early. Immediate input remains eligible immediately.

The active chat keeps one borrowed display projection over immutable archive
rows. A text-only replacement of the unfinished final assistant row reuses
the prefix geometry. Structural changes rebuild the projection; VirtualList
handles viewport resizing. This does not page or defer historical reads.

The fixture's Tasks page itself has active milestones and a navigation gear.
Use window 1 of `two` as the static control. Window 0 adds a working indicator.
`history` has 2,000 Markdown/code messages; `stream` replaces the last message
at 100 ms intervals when the thread is available. `hidden` advances state only.

### Linux measurements (unchanged Cargo debug profile)

Native idle control: build with `cargo build --locked -p factory-gui`, set
`SDL_VIDEO_DRIVER=offscreen`, `LIBGL_ALWAYS_SOFTWARE=1`, point `XDG_DATA_HOME`
at a new temporary directory containing `yoloforge/render-profile.request`
and launch `yoloforge-gui --server http://127.0.0.1:1 --exit-after-ms 10100`.
Sample only the GUI PID's `/proc/<pid>/stat` user and system ticks and RSS.
The driver reported NVIDIA RTX PRO 2000 and VSync. Excluding startup, the
old loop painted five frames per 2.43 s (2.06 FPS, 1.85 ms CPU/frame), all
requested by the 500 ms timer. The new loop painted **zero** frames over
four consecutive two-second intervals. Startup SDL repaint wakes dropped
from 247 to zero; egui still presented the startup transition.

During seconds 6–10 the process used 6 → 3 ticks (100 Hz, 1.5 → 0.75% of
one core; short sample, 0.25 percentage point granularity), RSS ~210 → 211 MiB.
SDL offscreen `event.wait` itself consumed about 10 ms CPU/s in both captures.
This is a backend cost outside egui; zero frames does not imply zero process CPU.
The offscreen driver does not exercise real compositor occlusion.

Headless replay, baseline → final (CPU % of one logical processor, frame
CPU in ms, RSS in MiB):

| Case | CPU % | FPS | CPU/frame | RSS |
|---|---:|---:|---:|---:|
| Tasks (`idle`, animated) | 5.90 → 6.35 | 30 → 30 | 1.97 → 2.12 | 78.1 → 78.5 |
| Tasks + wave | 6.47 → 6.34 | 30 → 30 | 2.16 → 2.11 | 94.4 → 94.9 |
| Long chat + wave | 38.84 → 17.34 | 30 → 30.44 | 12.95 → 5.70 | 108.2 → 108.3 |
| Streaming + wave | 99.96 → 22.09 | 7.48 → 38.01 | 133.71 → 5.81 | 108.3 → 119.1 |
| Two: active | 6.99 → 6.11 | 30 → 30 | 2.33 → 2.04 | 157.2 → 168.0 |
| Two: static | 0.46 → 0 | 2 → 0 | 2.28 → — | shared |
| Hidden | 0.02 → 0 | 0 → 0 | — | 128.7 → 139.5 |

Zero here means no scheduled work in the capture. The main improvement is
history processing: `shell.body` fell from 11.00 to 3.82 ms/frame in history
and 132.22 to 3.99 ms/frame in streaming. Tessellation stayed near 0.22 ms.
Visible widgets still lay out each frame. Simple Tasks animation did not
consistently improve. The final replay retained about 11 MiB more RSS from
streaming onward; a preceding run used 108 MiB at streaming. These short
sequential samples do not isolate cache allocation or predict long-run RSS.

For platform validation, compare identical debug binaries built from the two
source revisions, with the same viewport, scaling, refresh rate and dataset.
On the eight-logical-processor Windows reference machine use the GUI PID's
`Get-Process -Id <pid>` `TotalProcessorTime` difference divided by elapsed
wall time and by eight, times 100. Sample `WorkingSet64` alongside it. Do not
include Factory or Runner processes. On macOS use the GUI PID's process CPU
and RSS and account for the per-core CPU convention. Capture 20 s each after
settling: static window, visible gear/wave, long history, live updates, active
and inactive windows together, minimized and fully occluded. Check input,
scroll selection and restore during a live stream. Windows targets are <0.5%
idle, <2% for visible animations and near zero minimized; these need a native
platform measurement, not a division of the Linux replay numbers.

### Review regression checks (Linux, debug)

All four previously failing tests passed in isolation and in the full GUI
suite. The local-sync test now verifies one checkout read and exactly two
receipt attempts after a 503. Retrying a completed checkout's receipt no
longer starts another sync. New change notifications, manual requests and
expired quiet periods still trigger checkout work.

The navigation test checks the purple `CHAT_CIRCLE_TEXT` glyph for input
and the rotating gear for work. The radio-question footer checks the full
model / reasoning default / provider and runner label. The MCP dialog test
checks that egui requests a repaint after its invisible sizing pass and that
the next frame contains the complete tool identity.

With `vips` and `vipsheader` on `PATH`, `cargo test --locked -p factory-gui
--bin yoloforge-gui -- --test-threads=4` passed 1,284 tests, with 4 ignored
and 0 failures. `python3 scripts/preflight.py` passed all 23 quick checks.
