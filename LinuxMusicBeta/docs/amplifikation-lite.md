# Amplifikation Lite and Kuassa Lite

Two plugins share the amp measured from Kuassa's Amplifikation Lite (crate `lm-plugins-amplifikation`):

- `amplifikation`: the measured model as it was ported. Its samples are the legacy's to the float's last bits
  (`tests/ab.rs`, -90 dBFS null). It does not change.
- `kuassa-lite`: the same amp (parameters `input`, `gain`, `bass`, `middle`, `treble`, `presence`, `volume`, fields
  `channel`, `cabinet`, `ir`, the same rack face) on a lighter variant of the model, `AmpLiteDsp::lite`. It accepts a
  small loss of fidelity for less CPU. It reports the same latency as the original.

The three channel-fixed pedals (`kuassa-clean`, `kuassa-rhythm`, `kuassa-lead`) were removed: the channel is a field
of the amp.

## Where the original's time went

Profiled with throwaway timers on each part alone (48 kHz, 4 s of signal, blocks of 256, percent of one core), against
3.3 % for the whole model on the rhythm channel (the plugin costs 3.4 % in `plugin_costs`):

| part | alone |
|---|---|
| oversampling down filter, 192 taps, per stage (two stages; three on lead) | 0.58 % |
| oversampling up filter (4 phases of 48 taps), both stages | about 0.7 % together (the remainder: its loop could not be timed alone, the compiler dropped it) |
| the built-in cabinet's 256-tap head (serial f32 sum) | 0.60 % |
| the 160-tap decimation FIR between the stages (serial f64) | 0.36 % |
| the curves' `asinh` and table reads, per stage (4 per sample) | 0.11 % |
| the flux `tanh`, 4 per sample | 0.06 % |
| power-amp FIR (4096 taps) and cabinet tail, partitioned FFT | 0.08 % and 0.06 % |
| six biquads and the tone stack | 0.07 % and 0.01 % |

At engine rates other than 48 kHz the two libsamplerate converters (Medium) add about 0.7 points of a core.

The cost was latency-bound dot products, not arithmetic: every sum was one long dependency chain.

## What Lite changes

All of it on the same tables and the same filters (no copy of a table but the f32 layouts of the oversampling prototype):

- the oversampling filters, the decimation FIR and the cabinet head are 8-lane f32 dot products over double-ring
  histories (no history shifting);
- `asinh` of the curves is an exponent plus an odd series of the mantissa (error below 1e-10), with no libm call and no
  branches;
- the output transformer's flux (rhythm, lead) evaluates its `tanh` once per sample instead of four times; the clean
  channel has no flux term and skips it;
- tried and refused: cutting the oversampling prototype (160 taps: -54 dB ESR, 128: -45 dB), the power-amp response
  to 2048 taps and the cabinet to 1024 (-54 dB), and the Fastest converter at 44.1 kHz (about 2.6x instead of 2.2x
  at -27 dB worst case, with the cabinet off): the fidelity cost far more than the little they saved.

No allocation on the audio thread; the tables are built in `new()` (the contract tests' allocation trap passes).

## Measured

Percent of one core, stereo, blocks of 256, default state, best of 8 runs of 2 s on a guitar signal
(`cargo test --release -p lm-plugins-amplifikation --test lite_ab -- --ignored --nocapture`):

| rate | channel | original | Kuassa Lite | ratio |
|---|---|---|---|---|
| 48 kHz | clean | 3.15 % | 1.10 % | 2.87x |
| 48 kHz | rhythm | 3.15 % | 1.11 % | 2.84x |
| 48 kHz | lead | 4.14 % | 1.51 % | 2.74x |
| 44.1 kHz | clean | 3.85 % | 1.79 % | 2.15x |
| 44.1 kHz | rhythm | 3.92 % | 1.82 % | 2.16x |
| 44.1 kHz | lead | 4.79 % | 2.19 % | 2.18x |

At 44.1 kHz the converters (the same libsamplerate Medium as the original, kept for fidelity) are about 0.7 points of
the Lite's 1.8 %. The Fastest converter (`CONVERTER_LITE` in `lib.rs`) would bring it to about 2.6x, at -27 dB ESR on
rhythm with the cabinet off (-36 dB with it on): not taken. The timings came from a machine under load, so they are
noisy by a few percent.

Deviation from the original (`tests/lite_ab.rs`, 4 s of plucked notes and chords with noise, error-to-signal ratio in dB
and the largest sample difference in dB under the original's peak), worst of 9 states per channel (default, cabinet off,
INPUT 1.0 and 0.05, GAIN 1.0 and 0.05, INPUT and GAIN at 1.0, every knob at 1.0, scooped with presence at 1.0), the same
at 48 kHz and 44.1 kHz:

| channel | worst ESR | worst max | default state ESR |
|---|---|---|---|
| clean | -128 dB | -117 dB | -129 dB |
| rhythm | -66 dB (cabinet off) | -56 dB | -72 dB |
| lead | -65 dB (cabinet off) | -56 dB | -70 dB |

The clean channel differs only by f32 rounding. Rhythm and lead differ by the once-per-sample flux `tanh`. The test
asserts these numbers with 5 dB of margin.
