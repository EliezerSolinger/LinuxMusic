# O cliente leve (thin client)

Target: an AMD E1-1200 laptop (2012, 2 Bobcat cores at 1.4 GHz, no SSE4.1/AVX, about 6-8x slower per core than a modern
core), Radeon HD 7310 (Mesa r600, OpenGL; no Vulkan), 4 GB, 1366x768, Linux. The audio runs on a server; the client
draws and sends gestures (`linuxmusicbeta --connect`).

Status of this document: what is built, what was measured (and what could not be), what is still open.

## 1. How the client redraws (read first)

There is no light mode: the program is light by itself, the same way on every machine (decision: no switches to find,
no machine that needs one). The behaviour below is the only one.

- `Core` (lm-gui/src/core.rs) pumps the port every 10 ms on GPUI's clock and notifies the workspace. The workspace
  observes it and re-renders; each live view asks for its next animation frame itself.
- One pace, `lm-gui-plugins/src/pace.rs`: `pace::HZ` = 30 frames a second. `pace::again` is the one way to ask for the
  next animation frame; it comes no sooner than 1/30 s after the previous one (a timer on GPUI's clock wakes the single
  view that asked). Why 30: a meter or a moving spectrum reads as continuous from about 25 frames a second, the meters'
  ballistics (attack in one frame, fall smoothed per frame) look the same at 30 as at 60, and 33 ms is a frame the AMD
  E1-1200 can build and paint with a core to spare. 60 would double the cost for nothing the eye can tell.
- Visibility: a view that asks for a frame while its window is not presented (covered, minimized, another desktop, a
  sleeping display: `Window::is_visible`, from `NSWindow.occlusionState`, Wayland `suspended`, X11 visibility) is parked:
  no frame, no timer. It is woken by `observe_window_visibility` when the window is shown again. Test:
  `pace::tests::an_animation_draws_at_the_pace_and_stops_while_the_window_is_hidden`. (Windows and compositing X11 do not
  report covering; there only minimizing is detected.) Waveform and picker loading frames go through `pace::again` too.
- `Core::on_pump` tells the interface at once when the project, the preferences, the status or the UI state changed
  (an O(1) `same_node` check: the user's edits are not delayed) or when something the user waits for arrived (errors,
  MIDI, peaks); telemetry news and the meters' fall wait for the pace's beat (`Core::notified`, `Core::coalesced`).
- Nothing moving, nothing drawn: a stopped project told the interface at most 3 times in 10 s of simulated time
  (test `the_interface_redraws_on_change_and_at_the_pace`); while playing, never more than the pace.
- The client asks the server for telemetry at the pace's rate (`ClientConfig::telemetry_hz = pace::HZ`).
- The session builds its status tree when something it shows changed (`Session::status_stale`: the project's tree and
  saved tree, the preferences, the device, the safe mode, the project's flags; identity checks, no disk), not on every
  pump; the disk is scanned for interrupted takes when a project opens and after takes are recovered or discarded
  (`scan_interrupted`). Test: `lm-session/tests/status_events.rs`.
- Panels already cache their pictures by state and draw only the controls whose state changed; GPUI re-renders only the
  view that was notified (the panel), not the workspace, for a panel-only animation.
- Drawing costs that are paid once: the two-color gradients of buttons, rack ears and cheeks, picker cards and the desk's
  caps are strips of pixels rendered once and shared by color pair (`lm-gui/src/ui/gradient.rs`), shown as a stretched
  picture. The SSL module's painted gradients (needle, bezel, glass) and the panel backgrounds remain GPU gradient quads
  inside one paint pass.
- Thumbnails (the effect picker) are drawn at the pixels they are shown with: the card's 390 px times the window's
  scale factor (390 on a 1x screen, 780 on a 2x one).

### The picture cache

`image_cache.rs`, one per panel face. A face draws each control to a picture, keyed by state. Its budget is not a
constant: it is 1.5 times the pictures one frame shows (the working set), between a 16 MB floor and a 128 MB ceiling,
and only pictures not shown in the current frame are evicted (the least recently shown first), so what is on screen
never competes with itself. The frames of a live display (a spectrum, a scope, a meter) never repeat: they are marked
transient and live for the frame after they were drawn only (an idle display asks for the same picture again and hits).
Closed panels hand their pictures to the window to drop from its atlas. Tests: `image_cache::tests` and
`the_picture_cache_holds_the_working_set_of_big_faces` (hit rate of 95 % or more over 30 frames, bytes under the
ceiling, a closed panel releases its pictures).

## 2. What is not done

- Telemetry is asked for all nodes. The protocol supports `nodes` (lm-remote server, `telemetry` message), but the
  client has no way to say which meters are on screen: each page would have to register its visible rows and strips
  with `Core` (composition, mixer, transport are files other agents are editing). Open.
- The server sends displays (spectrum/scope frames) at a fixed 33 ms (close to the pace).

## 3. Memory: the leak found

Plugin panels (`PluginPanel::images`) cached the picture of every control state in a `HashMap` that never evicted. A
live display's state includes its frame data, so it never repeats: one new CPU-drawn picture per frame (0.3-1 MB) for as
long as the face is open, and GPUI also keeps an atlas texture for every painted picture until `Window::drop_image`.
Fix: `lm-gui-plugins/src/image_cache.rs`, an LRU with a byte budget and an entry cap; pictures that leave it, and those of
panels that are closed, are dropped from the window's atlas at paint time. Tests: `image_cache::tests`
(ten simulated minutes of a live display stays inside the budget; every panel spec is built once, since specs leak
their keys).
Audited and bounded already: waveform tiles (32 MB images + 16 MB blocks), effect-picker pictures (one per plugin),
effect window panels/faces (pruned), Baixo LM DesignTable (96 tables / 16 MB), Zyn PAD (`PAD_BUDGET`).
Server side (found while measuring): `lm-headless serve` watched its stdin with `read_to_end` into a `Vec`, so an endless
input (`< /dev/zero`) grew it to gigabytes in seconds (4 GB in 6 s, any project, even none). Now it reads and drops 4 KB
blocks (`drain`, with a test). After the fix the server with the 16-track project is flat at 50 MB RSS from 5 s to 120 s,
idle. Not measured: playing, and the client's RSS over a long run (the Mac was out of memory during the session).

## 4. Build and binary

- `linuxmusicbeta` links the whole session and every plugin crate (85 MB with debug info, release), because the client
  needs the project's schemas (`internal_plugins().project_schemas()`), and the schemas live in the plugin descriptors
  that also carry the DSP factories. A client binary without DSP needs the server to send the schemas in the handshake
  (lm-remote) or a descriptor-only crate split. Not done: it changes the protocol (decision for the lm-remote owner).
  `lm-gui-plugins` also depends on `lm-plugins-modeling`/`lm-modeling` for the Baixo LM face's tables.
- Memory caches are capped (section 3).

## 5. Measurements

Tools (kept in the scratch folder, not in the repo): `bench_project` (crates/lm-headless/examples: N synth tracks),
`LM_BENCH=idle|play|scroll|drag` (lm-gui/src/bench.rs; `drag` sweeps a knob of the master's first effect through
`param_write` + gestures every 10 ms), a malloc-counting interposer, and `ps` CPU time.
This Mac was overloaded (load average 30-230, swapping) during the whole session and the real window was not
reliably receiving display-link frames, so no trustworthy per-scenario CPU numbers were obtained. What is available:

| scenario (client, 16 tracks, loopback server) | CPU of one core | RSS | note |
|---|---|---|---|
| idle, project open (before and after) | 0.3 % / 1.0 % | 111 MB | load average 30-150: noise |

Budgets for the E1 (Bobcat ~ 7x slower per core than this Mac): idle < 2 % of one E1 core means < 0.3 % here; playback
with 16 meters < 30 % of an E1 core means < 4 % here; the frame cost (`work_ms`) must stay under 4 ms here (about 28 ms on
the E1, inside the 33 ms of the pace). These are to be verified when the machine is quiet; the commands are above.

## 6. The OpenGL path (HD 7310)

GPUI's wgpu renderer (gpui-pre-wgpu 0.3.12) instantiates `Backends::VULKAN | Backends::GL`, enumerates every adapter
and, natively, requires `Limits::downlevel_defaults()` and the storage-buffer shader variant (the WebGL2 variant is
used only on wasm). That needs OpenGL 4.3 / ES 3.1 (SSBOs): Mesa's r600 driver gives GL 4.5 on Evergreen-class chips
(the HD 7310 is a Wrestler, Evergreen family) but exposes ES 3.0/GL 3.3 on some stacks; if the device cannot be created
the program fails at window creation. `WGPU_BACKEND` is ignored by GPUI (it does not use `from_env`); to force the GL
path on a machine that also has Vulkan, hide the Vulkan ICDs: `VK_ICD_FILENAMES=/nonexistent linuxmusicbeta ...`.
Not verified here: macOS has no GL adapter. To do on the ThinkPad (ssh, Ubuntu 24.04) with that variable set.
Dual-source blending (subpixel text) is dropped automatically where missing.

## 7. Open items

- Telemetry `changed` flag in `RemotePort::pump` (lm-remote, owner informed): equal telemetry frames still wake the pump.
- Schemas in the handshake (thin binary).
- Verify on the E1 or the ThinkPad with the GL path; long-run RSS sampling; per-scenario numbers on a quiet machine.

## 8. Baseline x86-64

No `target-cpu`/`target-feature` anywhere (`.cargo/config*.toml` absent; the C/C++ build scripts add no `-march`). The E1
has no SSE4.1, AVX, FMA or BMI. `ci/check-baseline-x86.py` (a step of `.github/workflows/beta.yml`) fails when a build
file sets target-cpu/-feature or an `-march`/`-mavx`/`-msse4`/`-mfma` flag, or when a Rust file uses `#[target_feature]`,
`cfg(target_feature = "<newer than SSE2>")` or `core::arch::x86` intrinsics without `is_x86_feature_detected!` in the
same file; a line may say `baseline-ok` with the reason. Dependencies that pick instructions at run time (blake3) are
fine; one that selects at compile time must not be enabled with such features.
