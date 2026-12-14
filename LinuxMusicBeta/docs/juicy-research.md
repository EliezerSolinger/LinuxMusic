# Juicy Limiter / Juicy Compressor: consolidated spec

Our units: **Juicy Limiter** (behavioural model: Fruity Limiter) and **Juicy Compressor** (behavioural model: Fruity Compressor, itself derived from Ultrafunk Sonitus:fx). Only behaviour is re-implemented: no Image-Line artwork, text, code or preset data.

Date: 2026-12-14. Full evidence, quotes and links: `reports/Comportamento do Fruity Limiter.md`. This file is the implementation spec; every decision cites its basis.

Confidence tags: **[IL]** current Image-Line manual; **[IL-old]** archived manual (2003–2023); **[staff]** Image-Line staff forum post; **[RE]** reverse-engineered state format (DawVert); **[user]** forum user report/test; **[tut]** tutorial; **[3P]** magazine/third-party; **[choice]** Juicy engineering decision (no source answers). **[DEPARTURE]** marks a deliberate break from documented FL behaviour.

Guiding rule (user): where sources are silent, choose what is most musical. Concretely: the ceiling always holds, timing is in ms and identical at every sample rate, saturation is oversampled, release is program-dependent where offered. FL quirks that come from failure modes (sample-rate-dependent distortion, look-ahead leaking into the compressor) are not reproduced.

Off-limits: the `FL8-Retro-Limiter-Native` repository contains translated machine code (MASM, "original SSE routines"). Do not read its source. Its compiled binary, like FL itself, may only be used as a black-box A/B reference.

No third-party measurements of either plugin exist (no Plugin Doctor curves, aliasing spectra, latency or true-peak figures). Everything numeric not tagged [IL]/[staff]/[user]/[RE] is a [choice].

---

## 1. Signal flow, controls, ranges, defaults

### 1.1 Juicy Limiter

Flow [IL-old 2009, IL]: `in -> COMP -> GAIN -> LIMIT (+ integrated GATE) -> SAT -> out`. GAIN is one shared parameter shown on both tabs; COMP/LIMIT tabs are two views of one parameter set [IL-old, RE].

Reset principle (coordinator decision, matches FL [IL-old]: GAIN, CEIL and THRESH markers "overlap at 0 dB" at reset): **inserting the plugin must not change the sound** of material that stays below 0 dBFS. Therefore at reset THRESH = 0 dB (compressor inactive), GAIN = 0 dB, CEIL = 0 dB, SAT off, gate GAIN 100 %. RATIO 4:1 and KNEE 25 % are preset so that lowering THRESH immediately sounds musical. The +5.5 dB start-up figure seen in tutorials is a shipped preset ("Basic with limiter", native 1288 ≈ +5.46 dB) [3P], not the reset state; Juicy may ship an equivalent "Master loud" preset, never as reset.

| Control | Range | Reset | Taper / resolution | Basis |
|---|---|---|---|---|
| COMP THRESH | −60 to 0 dB; **0 dB = compressor bypassed** | 0 dB | linear dB, 0.1 dB | 0 dB max/off [IL]; −60 mirrors Compressor [choice] |
| COMP RATIO | 0.4:1 to 30:1, plus **∞:1** top stop; < 1 expands | 4:1 | log in ratio | 0.4–30 from Sonitus [IL]; ∞ added (user asked for one, implying FL lacks it [user]) [choice] |
| COMP KNEE | 0–100 % = 0–24 dB total width | 25 % (6 dB) | linear | % unit seen in FL8 rebuild [3P]; width [choice] |
| COMP ATT | 0–1000 ms | 5 ms | log, 0.1 ms | 0.1 ms steps from raw 10000 [RE, inference]; reset [choice] |
| COMP REL | 0–1000 ms | 100 ms | log, 0.1 ms | same |
| COMP SUSTAIN | 0–1000 ms (RMS window) | 1 ms | log, 0.1 ms | range [IL]; 1 ms default [user] |
| COMP CURVE | 1–8 integer | 1 | stepped | range [IL]; default 1 [tut] |
| GAIN | −24 to +24 dB | 0 dB | linear dB | reset 0 dB [IL-old]; range [choice] |
| LIMIT CEIL | −24 to +12 dB | 0 dB | linear dB | +12 max [IL, staff]; min [choice] |
| LIMIT ATT (= look-ahead) | 0–100 ms | 2 ms | log, 0.1 ms | look-ahead link [IL, staff]; 2 ms factory [user]; 100 ms cap [choice] |
| LIMIT REL | 0–1000 ms | 100 ms | log, 0.1 ms | [choice] |
| LIMIT SUSTAIN (peak hold) | 0–1000 ms | 1 ms | log, 0.1 ms | range [IL]; [choice] |
| LIMIT CURVE | 1–8 | 4 | stepped | range [IL]; default [choice] |
| SAT | −24 to 0 dB threshold; **0 dB = off** | 0 (off) | linear dB | lower = more saturation [IL]; range [choice] |
| GATE GAIN | 0–100 % (100 % = no gating; 0 % = −80 dB) | 100 % | linear in dB across 0–−80 | [IL]; mapping [choice] |
| GATE THRESH | −80 to 0 dB | −80 dB | linear dB | [choice] |
| GATE REL | 1–1000 ms | 100 ms | log | reaches beat lengths [IL-old]; [choice] |
| 0.2 dB safety | toggle | off | | option exists since 2021–23 [IL-old] |
| True-peak limiting | toggle | on | | [choice] |
| SIDECHAIN | external input (host sidechain / mixer send) | none | | [IL] |
| A/B | store/flip spare state | | | [IL]; our generic A/B |

Persisted state: JSON tree, values in physical units (dB, ms, ratio), not FL integers. FL raw maxima for reference only [RE]: GAIN/CEIL 2000, SAT/THRESH/KNEE/RATIO 1000, time params 10000, CURVE 8.

### 1.2 Juicy Compressor

Ranges identical to Fruity Compressor / Sonitus since 2003 [IL, IL-old]:

| Control | Range | Reset | Basis |
|---|---|---|---|
| Threshold | −60 to 0 dB | 0 dB | [IL]; reset [choice] |
| Ratio | 0.4:1 to 30:1 | 4:1 | [IL]; reset [choice] |
| Gain | −30 to +30 dB (drives the fixed limiter) | 0 dB | [IL] |
| Attack | 0–400 ms, 0.1 ms | 5 ms | [IL, RE]; reset [choice] |
| Release | 1–4000 ms, 1 ms | 200 ms | [IL, RE]; reset [choice] |
| Type | Hard / Medium / Vintage / Soft, each ±/R (TCR) | Hard | [IL]; knee = type % 4, TCR = type >> 2 [RE] |
| Sidechain | external input | none | [IL] |

Latency is always reported (FL's "Report latency" checkbox exists only for pre-FL-20 project compatibility [IL]; we have no legacy to protect).

## 2. Detection

### 2.1 Juicy Limiter compressor detector: windowed RMS
- FL fact: "the compressor section uses RMS and not peak" [staff, nucleon 2025]; SUSTAIN (formerly AHEAD) is the RMS window; less SUSTAIN reacts more to peaks [staff, shroomhead_one]. SUSTAIN replaces a sidechain high-pass and is "where most of the CPU goes" [staff, gol 2013]. User fit: −6 dB sine, −15 dB threshold, 20:1, SUSTAIN 1 ms → output ≈ −13 dB; DC loses no depth at any SUSTAIN [user]. That is a moving mean-square.
- Juicy: per channel, boxcar running mean of x² over N = round(SUSTAIN·fs) samples (running sum with periodic exact re-summation every 2^16 samples to kill float drift; f64 accumulator). Level L = 10·log10(mean + 1e−30). SUSTAIN = 0 → L = 20·log10|x|.
- Stereo: **100 % linked** [user, DC test]; combine = max(L_left, L_right) [choice].
- Sidechain: when connected, the sidechain replaces the input of the compressor detector only; limiter and gate keep listening to the main path [choice]. No detector filter (no sidechain EQ in FL [staff]; gol rejects it).

### 2.2 Juicy Limiter limiter detector: look-ahead peak
- Linked peak: p[n] = max(|xL|, |xR|) of the post-GAIN signal; with true-peak on, p is the max of the 4× oversampled (polyphase, 48-tap windowed-sinc) estimate, per ITU-R BS.1770 style [choice].
- Required gain g_req[n] = min(1, C / p[n]), C = CEIL linear (minus 0.2 dB when safety is on).

### 2.3 Juicy Compressor detector
- Linked peak (max of |L|,|R|), no RMS window [choice]. Sonitus documents no RMS option.

## 3. Envelopes: CURVE law, attack/release, look-ahead, SUSTAIN

### 3.1 CURVE law (both units' CURVE knobs; Juicy Compressor uses CURVE = 1 fixed)
FL facts: one tension for attack and release [IL, staff gol: "attack & release curve"]; 1 = immediate, 8 = slow [IL]; too low a CURVE lets gain track the waveform "at audio rate" [staff]; CURVE 8 cured sub-bass distortion [user]; matters most on long releases [tut]. Saved state holds separate limiter attack/release curves [RE], 2008 manual: "Attack & Release 2 curves" [IL-old].

Juicy [choice, per coordinator]: gain reduction GR (dB, ≥ 0) is smoothed by a cascade of n = CURVE one-pole stages, each asymmetric (attack coefficient when the stage input rises above its state, release otherwise).
- Gamma(n) 90 % quantiles q_n = 2.303, 3.890, 5.322, 6.681, 7.994, 9.275, 10.532, 11.771 for n = 1..8.
- Attack per-stage τ_a = ATT / q_n. Release per-stage τ_r = REL · f / q_n with f = 1 + (CURVE − 1)/7 (so CURVE 8 doubles the release, long releases change most).
- Coefficient a = exp(−1 / (τ·fs)); τ = 0 → pass-through.
- Result: the dialled time is always the 90 % settling time; CURVE 1 = pure exponential, CURVE 8 = S-shaped, ripple-free.

### 3.2 Juicy Limiter compressor envelope
Static GR from section 4 on the RMS level, then the CURVE cascade with COMP ATT/REL. No look-ahead [DEPARTURE from FL quirk: in FL the limiter look-ahead also shifts the compressor, which staff confirmed in 2009; we keep stages independent].

### 3.3 Juicy Limiter look-ahead limiter
FL facts: ATT is the look-ahead and the latency, "hard linked" so it always reacts in time [staff, IL-old]; ATT 0 behaves like a clipper [user]; longer look-ahead lengthens release even at REL 0 [user].
Juicy:
1. Delay line D = round(LIMIT ATT · fs) samples on the post-GAIN audio (both channels).
2. g1 = sliding minimum of g_req over D + H samples, H = round(LIMIT SUSTAIN · fs) (SUSTAIN = peak hold extending the window; this reproduces "release starts later with more look-ahead").
3. g2 = moving average of g1 over D samples (linear ramp that reaches the target exactly when the peak leaves the delay line; since a moving average of a sliding minimum over the same window never exceeds the required gain at the peak, the ceiling holds).
4. Release: g2 → dB GR → release-only CURVE cascade (attack stages instantaneous, the ramp already did the attack) with LIMIT REL and LIMIT CURVE. Final gain = min(g2, released gain) in linear terms, so release never lets a sample exceed C.
5. ATT = 0: D = 0, output = sample-wise hard clip at C (as FL) followed by release smoothing for gain only below.
6. Safety net: after gain, a final sample clamp at C (only active on numerical edge cases; counts in a debug counter, must be 0 in tests).
Latency reported = D (plus oversampling filter latency, section 5).

### 3.4 Juicy Compressor built-in limiter
FL/Sonitus facts: always on, not editable, 64-sample (1.45 ms) look-ahead [staff 2009]; clamps to 0 dBFS, acts even without compression, more Gain = more limiting [3P Sonitus docs].
Juicy: same algorithm as 3.3 with C = 0 dBFS (sample peak), D = round(1.45 ms · fs) at every rate [choice: constant time, not constant 64 samples], H = 0, release 50 ms, CURVE 1. Latency always reported.

### 3.5 TCR (Juicy Compressor "/R" types)
Sonitus: release adjusted "around the current release setting", shorter on fast-decaying material; in Vintage, longer as the signal decays [3P].
Juicy [choice]: two GR envelopes, output GR = max(fast, slow).
- Normal /R: fast = release REL/4; slow = attack (charge) τ 300 ms, release 2·REL.
- Vintage/R: fast = REL/2; slow charge 100 ms, release 4·REL.
Short transients recover quickly; sustained compression releases slowly.

## 4. Static curve: knee, ratio, Vintage, expansion

Let o = L − T (dB over threshold), W = knee width (dB, total), R = ratio, s = 1 − 1/R (s = 1 for ∞; s < 0 for R < 1, which expands).
- Quadratic soft knee [choice for shape; IL widths]: GR = 0 for o ≤ −W/2; GR = s·(o + W/2)² / (2W) for |o| < W/2; GR = s·o above.
- Widths: Juicy Limiter KNEE 0–100 % → 0–24 dB. Juicy Compressor Hard 0, Medium 6, Vintage 7, Soft 15 dB [IL].
- Vintage [choice, after Sonitus description]: above the knee GR = s·o up to o = 10 dB; beyond, GR = s·(10 + 10·(1 − e^−(o−10)/10)), so the effective ratio eases back toward 1:1 on the loudest peaks.
- Expansion (R < 1): GR negative (gain added above threshold), capped at +24 dB boost to stay safe [choice]; the limiter after it holds the ceiling (Juicy Limiter) / the fixed limiter does (Juicy Compressor).
- THRESH = 0 dB in Juicy Limiter: the compressor block is skipped entirely (bit-transparent), matching FL "0 dB disables the compressor" [IL].
- 0.2 dB safety [IL-old wording: "−0.2 dB extra headroom to the compression section"]: when on, compressor output and the working ceiling C are lowered by 0.2 dB. Off by default.

## 5. Saturation (Juicy Limiter SAT)

FL facts: saturates signal "reaching into the red region", lower = more, bending increases toward 0 dB [IL-old]; probably the same curve family as Fruity Soft Clipper (threshold + soft knee) [user, disputed]; algorithm credited to Laurent de Soras [IL-old]; no oversampling evidence, sample-rate dependence reported [user].
Juicy [choice, per coordinator]: threshold T (linear) from SAT dB; for |x| ≤ T: y = x; above: y = sign(x)·(T + (1 − T)·tanh((|x| − T)/(1 − T))), levelling at 0 dBFS. Processed at **4× oversampling** with IIR polyphase half-band stages (HIIR-style, 2 stages, ≥ 90 dB stopband); latency of the up/down chain added to the reported latency. SAT = 0 dB → stage bypassed (no oversampling cost, bit-transparent).
Position: after the limiter, so CEIL above 0 dB with SAT on gives soft clipping toward 0 dBFS.

## 6. Noise gate (Juicy Limiter)

FL facts [IL-old]: opens "immediately" above THRESH, closes at "this same threshold" (no hysteresis), REL like an ADSR release, GAIN = closed level, 100 % = no gating; integrated with the limiter, before SAT. A user wished for hysteresis [user].

Juicy:
- Detector: linked peak of the post-GAIN signal, read at the **input** of the look-ahead delay line (so the gate sees events D samples early).
- **[DEPARTURE, deliberate]** Hysteresis: opens at THRESH, closes at THRESH − 2 dB (prevents chatter on decaying tones).
- **[DEPARTURE, deliberate]** Opening ramp: 1 ms raised-cosine from closed level to unity, started early through the look-ahead so transients are not clipped (with LIMIT ATT < 1 ms the ramp is shortened to ATT, min 0.1 ms, to avoid clicks).
- Closing: linear-in-dB fall over GATE REL down to the closed level.
- GATE GAIN 100 % → gate bypassed. 0 % → −80 dB floor.
- Gain applied together with the limiter gain on the delayed audio.

## 7. Latency, CPU, quirks

- Juicy Limiter latency = round(LIMIT ATT·fs) + SAT oversampling latency (when SAT is on) + true-peak estimator latency (0: the estimator runs on the undelayed side-chain, its delay is absorbed into D when D ≥ estimator delay; when ATT is below that, the estimator delay sets a minimum latency, reported). Changing ATT changes latency: report via the host's latency-change mechanism; ramp with a short crossfade [choice].
- Juicy Compressor latency = round(1.45 ms·fs), always reported.
- CPU: the RMS running sum and sliding min/max (monotonic deque, O(1) amortised) keep cost independent of window length. No allocation in process(); buffers sized at prepare() for max fs and max windows.
- Rate independence: all times in ms, all windows recomputed on sample-rate change; tests must pass at 44.1, 48, 96, 192 kHz.
- Not reproduced: FL's look-ahead affecting the compressor; sample-rate-dependent distortion at low SUSTAIN [user report]; Fruity Compressor's unreported latency option.
- Isolation recipes (documented for users): compressor only = CEIL +12 dB; limiter only = THRESH 0 dB [IL].

## 8. Display and metering

- Juicy Limiter: scrolling graph, scale −48 to +6 dB [choice]: input peaks, output peaks (overlap shaded), RMS detector level, gain-reduction envelope, GAIN/CEIL/THRESH markers; transfer curve overlay while editing THRESH/RATIO/KNEE; scroll speed; click to pause; per-layer toggles. Layers follow FL's documented set [IL]; colours and drawing in our rack style (own visual, no FL artwork).
- Juicy Compressor: adds a gain-reduction meter (FL has none [user]) plus input/output meters.
- Peak layer: instant attack, 1.5 s decay; RMS layer shows the actual detector value.
- Meter data is produced on the audio thread into a lock-free ring, drawn on the UI thread.

---

## Decision table (summary)

| Topic | Decision | Basis |
|---|---|---|
| Reset state | THRESH 0 (compressor off), GAIN 0, CEIL 0, SAT off, gate 100 %: insertion is transparent below 0 dBFS. RATIO 4:1, KNEE 25 % preset for musical first use. | Coordinator; matches FL [IL-old] |
| COMP detector | Boxcar RMS over SUSTAIN, linked by max | [staff], [user] |
| CURVE | n = CURVE cascaded one-poles, τ from gamma 90 % quantiles, release ×(1 + (CURVE−1)/7) | [staff] intent; [choice] law |
| Limiter | Look-ahead = ATT, sliding min + ramp, peak-hold SUSTAIN, guaranteed ceiling, true-peak on | [staff], [IL-old]; [choice] |
| Look-ahead placement | After COMP and GAIN only; compressor unaffected | [DEPARTURE from quirk] |
| Compressor limiter | Fixed 0 dBFS, 1.45 ms at every rate, 50 ms release | [staff], [3P] |
| Knee | Quadratic, limiter 0–24 dB, compressor 0/6/7/15 dB | [IL] widths |
| Vintage | Ratio eases to 1:1 beyond 10 dB over threshold | [3P] description; [choice] law |
| TCR | Fast/slow dual release, max of both | [3P] description; [choice] |
| SAT | tanh knee from threshold to 0 dBFS, 4× oversampled IIR half-band | [IL-old], [user]; [choice] |
| Gate | Hysteresis 2 dB + 1 ms look-ahead opening ramp | **[DEPARTURE, deliberate]** |
| Ranges | ∞ ratio stop added; LIMIT ATT capped 100 ms | [choice] |
| Stereo / sidechain | 100 % linked; sidechain feeds COMP detector only, unfiltered | [user], [staff] |

## Tests (lm-dsp, run at 44.1/48/96/192 kHz)

1. **Transparency at reset**: random noise at −1 dBFS peak through a reset Juicy Limiter equals the input delayed by the reported latency (bit-exact with SAT off, true-peak headroom not hit). Same for Juicy Compressor at Gain 0 with material below 0 dBFS.
2. **Ceiling**: drive +24 dB of GAIN into noise, drums and a 50 Hz sine at every ATT in {0, 0.1, 2, 10, 100} ms, every LIMIT CURVE: max |out| ≤ C (sample peak); with true-peak on, 4× reconstructed peak ≤ C + 0.1 dB. Safety-clamp counter = 0.
3. **Latency**: Dirac in → output peak at exactly the reported latency for each ATT and with SAT on/off.
4. **RMS detector**: reproduce the user test: −6 dB sine 1 kHz, THRESH −15, 20:1, SUSTAIN 0 → steady output ≈ −15 dB peak; SUSTAIN ≥ 10 ms → ≈ −11.7 dB peak (±0.3 dB). DC input: identical GR at all SUSTAIN.
5. **Static curve**: stepped 1 kHz tones −60..+6 dB, long windows, compare GR to section 4 formulas within 0.05 dB for all knee widths, ratios 0.4, 1, 4, 30, ∞, and Vintage.
6. **CURVE timing**: GR step response 90 % settling = ATT (attack) and REL·f (release) within 2 % for CURVE 1..8; CURVE 8 has zero overshoot and a monotonic S shape.
7. **Low-frequency ripple**: 40 Hz sine, COMP ATT/REL 1 ms: THD of output at CURVE 8 at least 20 dB lower than at CURVE 1.
8. **Peak hold**: two bursts separated by less than LIMIT SUSTAIN: no gain recovery between them.
9. **Gate**: decaying tone crossing THRESH: exactly one open and one close event (hysteresis); open ramp completes before the transient reaches the output; closed level matches GATE GAIN mapping.
10. **SAT aliasing**: 2-tone 9 kHz + 10 kHz at 44.1 kHz, SAT −12 dB: alias products below −80 dBFS in the audible band.
11. **TCR**: single 5 ms burst recovers in ≈ REL/4; 2 s sustained compression recovers in ≈ 2·REL.
12. **Sample-rate invariance**: the same program at 44.1 and 96 kHz, resampled, gives GR envelopes within 0.1 dB.
13. **Real-time safety**: no allocations in process() (alloc counter), parameter changes mid-block click-free (smoothed 20 ms).

Black-box A/B (when an FL install is available): sweeps, steps, Dirac, 50 Hz at CURVE 1 vs 8, two-tone aliasing, latency vs ATT. Record deviations; adjust only [choice] items, never [DEPARTURE] items.

## Sources

- Full evidence report: `reports/Comportamento do Fruity Limiter.md` (all links inline).
- Fruity Limiter manual (current): https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm
- Archived manuals: 2008 https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm ; 2009 https://web.archive.org/web/20090826182815/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm ; 2014 https://web.archive.org/web/20141009074701/http://www.image-line.com/support/FLHelp/html/plugins/Fruity%20Limiter.htm ; 2023 https://web.archive.org/web/20230822090652/https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm
- Fruity Compressor manual: current https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Compressor.htm ; 2003 https://web.archive.org/web/20030425165816/http://www.flstudio.com:80/help/html/plugins/Fruity%20Compressor.htm
- Staff: RMS detector https://forum.image-line.com/viewtopic.php?p=2034516 ; SUSTAIN/Ahead https://forum.image-line.com/viewtopic.php?p=2034486 ; gol on SUSTAIN https://forum.image-line.com/viewtopic.php?p=803243 , https://forum.image-line.com/viewtopic.php?p=803251 ; gol on CURVE https://forum.image-line.com/viewtopic.php?p=803244 , https://forum.image-line.com/viewtopic.php?p=803241 ; attack hard-linked to look-ahead https://forum.image-line.com/viewtopic.php?p=1999861 ; CEIL +12 https://forum.image-line.com/viewtopic.php?p=803546 ; no sidechain EQ https://forum.image-line.com/viewtopic.php?p=803535 ; look-ahead affects compressor https://forum.image-line.com/viewtopic.php?p=205385 ; Fruity Compressor 64-sample limiter https://forum.image-line.com/viewtopic.php?p=205375 , https://forum.image-line.com/viewtopic.php?p=214143
- Users: RMS sine test https://forum.image-line.com/viewtopic.php?p=2034435 ; DC test https://forum.image-line.com/viewtopic.php?p=2034447 ; SUSTAIN 1 ms default https://forum.image-line.com/viewtopic.php?p=2034449 ; Dirac/clipper https://forum.image-line.com/viewtopic.php?p=1999759 ; 2 ms factory attack https://forum.image-line.com/viewtopic.php?p=1383976 ; stereo link https://forum.image-line.com/viewtopic.php?p=1991590 ; ∞ ratio request https://forum.image-line.com/viewtopic.php?p=1981828 ; SAT vs Soft Clipper https://forum.image-line.com/viewtopic.php?p=1981613 , https://forum.image-line.com/viewtopic.php?p=1981626 ; gate hysteresis wish https://forum.image-line.com/viewtopic.php?p=2034412 ; CURVE 8 bass fix https://forum.image-line.com/viewtopic.php?p=803235 ; sample-rate distortion https://forum.image-line.com/viewtopic.php?p=2034692
- State format: DawVert https://github.com/DawVert/DawVert (fl_studio.ddef, fl_studio.dset, universal__n_flstudio.py)
- Sonitus: SOS https://www.soundonsound.com/techniques/cakewalk-sonitus-effects ; https://www.soundonsound.com/techniques/dynamics-control-sonar-4
- Tutorial (CURVE default): https://mixelite.com/blog/fruity-limiter-sidechain/
