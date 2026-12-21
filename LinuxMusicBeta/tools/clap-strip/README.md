# LM Channel Strip (CLAP)

The LinuxMusic mixer's channel strip (`lm_dsp::channel_strip::ChannelStrip`, unchanged) as a CLAP plugin. One library,
two plugins:

- `lm.channel-strip.stereo`: "LM Channel Strip (stereo)", 2 channels
- `lm.channel-strip.mono`: "LM Channel Strip (mono)", 1 channel

Every field of the strip's settings is a parameter (40 in all): strip 12, compressor 6, gate 6, EQ 16. Ranges and
defaults come from the mixer panel and the DSP's defaults. The drive (9 models: flat, op-amps, tubes), the
compressor model, its speed, the gate mode and the EQ series are stepped parameters in the DSP's order. Booleans are
0 or 1. State (presets) is saved as all parameter values.

## Build

From this folder (it is its own Cargo workspace, outside the main one):

    CARGO_TARGET_DIR=/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/target-clap cargo build --release

The library is `liblm_clap_strip.so` in `$CARGO_TARGET_DIR/release/`. Test with `cargo test --release`.

## Install

Copy the `.so` to a CLAP folder, renamed `lm-channel-strip.clap`:

    mkdir -p ~/.clap && cp liblm_clap_strip.so ~/.clap/lm-channel-strip.clap

Then rescan plugins in the host.

## Not included

- GUI (phases F7 to F9): a window with an OpenGL 3.3 context (`src/gui.rs`, `lm-gl-core-gl`), embedded or floating. It shows the strip's panel (`src/panel.rs`, `src/paint.rs`): knobs, faders, switches and choices for the 40 parameters, with value text from `value_to_text`. Mouse: drag, Shift for fine, wheel, double-click resets. Changes go to the host as gesture and value events at the next flush. Live meters (`src/meter.rs`): the output peak and RMS (L, R) and the compressor's and the gate's gain reduction (0 to 20 dB, from the right), measured in `process` into lock-free atomics and drawn with a 300 ms hold and a 20 dB/s fall; the window redraws only when a bar moves by 0.5 dB. Checked on an X server with XTEST (`examples/window_check.rs`) and with a sine through `process` (`examples/meter_check.rs`); not yet in a real host.
- No sidechain input.
- No oversampling of its own: the DSP's gain stage oversamples as the DSP does it.
- No per-channel tolerance (the desk's channel tolerances are not exposed; the plugin uses the neutral one).
- Latency is not reported (the DSP's filters have none that is declared).
