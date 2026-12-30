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
