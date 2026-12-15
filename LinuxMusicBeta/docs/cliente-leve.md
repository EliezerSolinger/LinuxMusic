# O cliente leve (thin client)

Target: an AMD E1-1200 laptop (2012, 2 Bobcat cores at 1.4 GHz, no SSE4.1/AVX, about 6-8x slower per core than a modern
core), Radeon HD 7310 (Mesa r600, OpenGL; no Vulkan), 4 GB, 1366x768, Linux. The audio runs on a server; the client
draws and sends gestures (`linuxmusicbeta --connect`).

Status of this document: what is built, what was measured (and what could not be), what is still open.

## 1. How the client redraws (read first)

- `Core` (lm-gui/src/core.rs) pumps the port every 10 ms on GPUI's clock and notifies the workspace. The workspace
  observes it and re-renders; each live view asks for its next animation frame itself.
- Before: every telemetry frame (`pump() == true`) notified at once (up to 60/s, asked in lm-gui-app/main.rs), and the
  playhead, the live displays and the faders' meters called `Window::request_animation_frame` on every frame: a frame per
  display refresh (60/s) for as long as the transport played or a live face was open.
- Now:
  - `lm-gui-plugins/src/pace.rs`: the one way to ask for the next animation frame is `pace::again`; it comes no sooner
    than the pace's period after the previous one (a timer on GPUI's clock wakes the single view that asked). Normal
    30 frames/s, light mode 15.
  - `Core::on_pump` tells the interface at once when the project, the preferences, the status or the UI state changed
    (an O(1) `same_node` check: the user's edits are not delayed) or when something the user waits for arrived (errors,
    MIDI, peaks); telemetry news and the meters' fall wait for the pace's beat (`Core::notified`, `Core::coalesced`).
  - Nothing moving, nothing drawn: a stopped project told the interface at most 3 times in 10 s of simulated time
    (test `the_interface_redraws_on_change_and_at_the_pace`); while playing, never more than the pace.
  - The client asks the server for telemetry at the pace's rate (30 Hz, 15 in light mode) instead of 60.
- Panels already cache their pictures by state and draw only the controls whose state changed; GPUI re-renders only the
  view that was notified (the panel), not the workspace, for a panel-only animation.

## 2. Light mode ("modo leve")

Preference `interface.lightMode` = `auto` (default) | `on` | `off`; `LM_LIGHT=on|off|auto` overrides it. Settings >
Appearance > "Light mode" (applies at once).
`auto` is on when: 2 cores or fewer; the renderer is software (`llvmpipe`); the Linux adapter is on the OpenGL path
(Mesa leaves the driver name empty, Vulkan drivers name themselves); or the median CPU cost of 90 drawn frames is over
10 ms (`pace::note_frame`, measured from the start of render to the end of paint).
Light mode: animation and telemetry 15 Hz, flat button gradients, plugin-face live displays move only while their window
is the active one, effect thumbnails drawn at 400 px instead of 800 (a quarter of the memory), panel picture cache budget
12 MB instead of 24 MB.

Open: the server sends displays (spectrum/scope frames) at a fixed 33 ms; a per-connection rate (15 Hz in light mode)
is a lm-remote server change (not made: another agent's file).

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
with 16 meters < 30 % of an E1 core means < 4 % here; the frame cost (`work_ms`) must stay under 8 ms here (56 ms on
the E1 = 17 fps) in light mode, so light mode is mandatory on that machine. These are to be verified when the machine is
quiet; the commands are above.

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
- Server displays rate per connection; schemas in the handshake (thin binary).
- Verify on the E1 or the ThinkPad with the GL path; long-run RSS sampling; per-scenario numbers on a quiet machine.

## 8. Baseline x86-64

No `target-cpu`/`target-feature` anywhere (`.cargo/config*.toml` absent; the C/C++ build scripts add no `-march`). The E1
has no SSE4.1, AVX, FMA or BMI. `ci/check-baseline-x86.py` (a step of `.github/workflows/beta.yml`) fails when a build
file sets target-cpu/-feature or an `-march`/`-mavx`/`-msse4`/`-mfma` flag, or when a Rust file uses `#[target_feature]`,
`cfg(target_feature = "<newer than SSE2>")` or `core::arch::x86` intrinsics without `is_x86_feature_detected!` in the
same file; a line may say `baseline-ok` with the reason. Dependencies that pick instructions at run time (blake3) are
fine; one that selects at compile time must not be enabled with such features.
