# LM Mastering Effects (CLAP)

The classic mastering effects of the LinuxMusic project as CLAP plugins, with a window GUI (phase F9). Five files, one
per effect, each with its own plugin ids. The DSP is the project's own:

| File (staged name)         | Effect                                   | Plugin ids                                                    | DSP                                                                         |
|----------------------------|------------------------------------------|---------------------------------------------------------------|-----------------------------------------------------------------------------|
| `lm-ssl-bus-comp.clap`     | SSL 4000 G bus compressor                | `lm.ssl-bus-comp.stereo`, `lm.ssl-bus-comp.mono`              | `lm_dsp::analog::ssl_bus::SslBus`                                           |
| `lm-pultec-eqp1a.clap`     | Pultec EQP-1A equalizer                  | `lm.pultec-eqp1a.stereo`, `lm.pultec-eqp1a.mono`              | `lm_dsp::analog::pultec_eqp1a::EqP1a`                                       |
| `lm-peak-limiter.clap`     | Look-ahead true-peak limiter             | `lm.peak-limiter.stereo`, `lm.peak-limiter.mono`              | `lm-plugins-effects` peak limiter (its descriptor and processor)            |
| `lm-maximizer.clap`        | Brickwall maximiser (true peak, dither)  | `lm.maximizer.stereo`, `lm.maximizer.mono`                    | `lm-plugins-effects` maximizer (its descriptor and processor)               |
| `lm-master-stereo.clap`    | Master stereo: width, mono bass, air     | `lm.master-stereo` (stereo only)                              | `lm_dsp::master::StereoSection`                                             |

Each file holds one effect; the stereo and mono ids of an effect are the same DSP with one or two channels.

## Parameters

Ranges and defaults are the project's own declarations (the plugin schemas, the analog plugins' tables, and the mixing
page's knobs for the master stereo section). Stepped parameters are integers; choices are stepped with their keys as
the value text.

- SSL bus compressor (8): `threshold` -15..10 dBu (0); `ratio` 2:1, 4:1, 10:1 (index 0..2, 1); `attack` 0.1 to 30 ms
  (index 0..5, 3); `release` 0.1, 0.3, 0.6, 1.2 s, AUTO (index 0..4, 1); `makeup` -5..15 dB (0); `sidechainHp` 0..300 Hz
  (0 off); `link` 0/1 (1); `in` 0/1 (1).
- Pultec EQP-1A (9): `lowFrequency` 0..3 (2); `lowBoost` 0..10 (0); `lowAtten` 0..10 (0); `highFrequency` 0..6 (4);
  `highBoost` 0..10 (0); `bandwidth` 0..10 (5); `attenSelect` 0..2 (2); `highAtten` 0..10 (0); `in` 0/1 (1).
- Peak limiter (6): `drive` 0..24 dB (0); `ceiling` -20..0 dB (-1); `release` 20..2000 ms (200); `auto` 0/1 (1);
  `link` 0..100 % (100); `character` clean, fet, diode (clean).
- Maximizer (12): `ceiling` -20..0 dB (-1); `gain` -20..20 dB (0); `release` 0.01..2 s (0.5075); `wet` 0..1 (1);
  `residue` 0..1 (0); `decay` 2..30 samples (30); `knee` -90..0 dB (-12); `truePeak` 0/1 (0); `dither` 0/1 (0);
  `autoRelease` 0/1 (0); `listen` 0/1 (0); `mode` hard, scaling, lookahead, maximiser (lookahead).
- Master stereo (4): `width` 0..200 % (100); `monoBass` 0..100 % (0); `bassFrequency` 20..500 Hz (120); `air` -12..12 dB (0).

Changing the peak limiter's `character` or the maximiser's `mode` selects another of the unit's prebuilt processors
(all built when the plugin is activated, so a change allocates nothing); the new one starts from its reset state.

## Window

Each plugin opens a window (CLAP `gui`, API X11) with the controls of all its parameters: knobs (drag up or down, Shift
for fine, wheel, double-click resets), faders (the same), switches (click), and choices (click or wheel steps through
the names). The sections and labels follow the project's own panels (`crates/lm-gui-plugins/src/panels/`, read for
layout only). The window is drawn with `lm-gl-core-gl` (OpenGL 3.3 core) and the font FiraMono-Medium (OFL, `assets/`).
Every mouse change goes to the host as a gesture and a value at the next flush; a host change redraws the window.
The code is in `src/ui/`: `panel.rs` (layout and mouse), `paint.rs`, `gui.rs` (the X window and the CLAP extension),
`text.rs`, `specs.rs` (the five windows). The framework is a copy of the channel strip's (`tools/clap-strip`).

Live meters (`src/meter.rs`, measured in `process` into lock-free atomics, drawn with a 300 ms hold and a 20 dB/s fall, redrawn
only when a bar moves by 0.5 dB): the SSL bus compressor and the peak limiter show a gain-reduction bar (0 to 20 dB, from
the right; the SSL's own `reduction`, the limiter's display frame); the maximiser shows input and output level bars and its
gain-reduction bar (display frame). The Pultec and the master stereo section have no meter. Manual meter check:
`DISPLAY=:0.0 cargo run --release --example meter_check -- <dir> <plugin id> <dBFS A> <dBFS B> [index=value ...]`.

Manual check on an X server: `DISPLAY=:0.0 cargo run --release --example window_check -- <dir>` opens each window
embedded in an override-redirect window, drags one knob with XTEST, and writes xwd/PNG captures into `<dir>`.

## Build

From this folder (its own Cargo workspace, outside the main one). One library per effect is built by choosing the
feature:

    CARGO_TARGET_DIR=/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/target-clap-master \
      cargo build --release --no-default-features --features ssl

The features are `ssl`, `pultec`, `limiter`, `maximizer`, `master-stereo`. With no feature flags (the default, all of
them) one library holds all nine plugins. The library is `liblm_clap_master.so` in `$CARGO_TARGET_DIR/release/`. Test
with `cargo test --release` (all features).

## Install

Copy the `.so` to the CLAP folder under the staged name (the name must end in `.clap`):

    mkdir -p ~/.clap && cp liblm_clap_master.so ~/.clap/lm-maximizer.clap

Then rescan plugins in Reaper (Preferences, Plug-ins, CLAP, rescan). The plugins appear under the names above.

## Tests

`cargo test --release` checks the entry and the plugin list, each parameter count and range, the stereo and mono
audio of every plugin through the CLAP entry (a sine, in blocks of 512 frames) against the DSP run directly with the
same values and blocks (the maximum difference is 0 for all nine), and the state round trip.

## Not included

- The windows are not compared with the app's panels pixel by pixel.
- No external sidechain input (the SSL's own sidechain high-pass is a parameter).
- Latency is not reported to the host (the look-ahead of the limiter and the maximiser is not compensated by Reaper).
- Sample rates: every rate is accepted. The peak limiter and the maximiser are timed at no less than 22.05 kHz (the
  limiter's look-ahead buffer is empty below about 21.3 kHz, and its DSP cannot run there), so a host below that rate
  gets their timing at 22.05 kHz.
- Denormals: the plugins do not set flush-to-zero; the validator warns of a slowdown on denormal input (no failure).
- Mono on the master stereo section: it is stereo only (a stereo field has no mono form).
- The state holds the parameter values only, not the units' tolerance seeds (the reference units are used, as the
  channel strip's neutral tolerance).
- The mode and character choices are stepped parameters; the low-latency variants of the limiter and maximiser
  (other structures in the project) are not exposed.
