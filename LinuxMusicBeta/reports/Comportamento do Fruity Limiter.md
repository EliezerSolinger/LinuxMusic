# Rebuilding Fruity Limiter from staff testimony

Fruity Limiter is a single-band chain: an **RMS-detecting compressor** feeds a shared makeup GAIN, then a **look-ahead peak limiter** with an integrated noise gate, then a **soft saturator**. Image-Line has never published the math. The behaviour that matters can still be pinned down from three source types: the manual and its archived versions from 2008 onward, statements by Image-Line staff on the forum, and the reverse-engineered state format. The hard facts are these. The limiter's ATT is the look-ahead and sets the plugin latency. The compressor's SUSTAIN (once labelled AHEAD) is an RMS averaging window, 0–1000 ms, with a 1 ms default. CURVE (1–8) is one "tension" shared by attack and release. Too low a CURVE lets gain follow the waveform at audio rate. CEIL tops out at +12 dB. The factory limiter attack is 2 ms. The stereo detection is fully linked. The legacy Fruity Compressor is a Sonitus:fx derivative. Its ranges have not changed since 2003. It has a fixed, always-on peak limiter with **64 samples (1.45 ms) of look-ahead**. No third party has published a measurement of either plugin: no Plugin Doctor curves, aliasing spectra or true-peak figures. So the CURVE law, the knee and Vintage curves, the TCR algorithm, the SAT curve and most ranges and defaults remain engineering choices. The final table resolves them by the user's rule: whatever makes the plugin most musical. That means a guaranteed ceiling, rate-independent timing, oversampled saturation and program-dependent release, rather than reproducing FL quirks such as sample-rate-dependent distortion.

Confidence tags used below: **[IL]** current Image-Line manual; **[IL-old]** archived Image-Line manual; **[staff]** Image-Line staff forum post; **[RE]** reverse-engineered state format (DawVert); **[user]** forum user report or user test; **[tut]** tutorial; **[3P]** magazine review or third-party claim; **[choice]** Juicy engineering choice where no source answers.

## Twelve archived manuals fix the signal flow and the control set

Fruity Limiter shipped with FL Studio 8 in March 2008. Sound On Sound described it as a compressor and a limiter "in series" **[3P]** ([SOS FL 8 review](https://www.soundonsound.com/reviews/image-line-fl-studio-8)). Since August 2009 the documented flow has been **Input → Compressor → Gain → Limiter (with integrated noise gate) → Saturation → Output**. The purple GAIN is "post-compressor and pre-limiter" makeup gain. It appears on both tabs, so it is one shared parameter **[IL-old]** ([2009 manual](https://web.archive.org/web/20090826182815/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)). The COMP and LIMIT tabs are two views of one parameter set. The stored state confirms this. It is a flat list of 32-bit integers: gain, sat, limiter_ceil, limiter_att, limiter_att_curve, limiter_rel, limiter_rel_curve, limiter_sus, comp_thres, comp_knee, comp_ratio, comp_att, comp_rel, comp_att_curve, comp_sus, noise_gain, noise_thres, noise_rel. An A/B "spare" copy of all 18 values follows, then a display scroll speed **[RE]** ([DawVert fl_studio.ddef](https://github.com/DawVert/DawVert/blob/main/data_main/datadef/fl_studio.ddef)).

The manual history also dates several features. AHEAD was renamed SUSTAIN between 2014 and 2018, and the 2018 manual redefined it as an RMS averaging window of 0–1000 ms. The **"0.2 dB compressor safety"** option first appears between April 2021 and August 2023. The manual says it "adds −0.2 dB of extra headroom to the compression section" **[IL-old]** ([2023 manual](https://web.archive.org/web/20230822090652/https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm)). The credits name **Laurent de Soras for the saturation algorithm** and Robert Bristow-Johnson for a filter **[IL-old]** ([2008 manual](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)). That points to a music-dsp-lineage waveshaper and possibly half-band resampling, but neither is stated.

Few numbers are documented. The manuals give CEIL max **+12 dB**, which staff confirm ([nucleon](https://forum.image-line.com/viewtopic.php?p=803546)). They give THRESH max **0 dB** (compressor off), SUSTAIN **0–1000 ms**, CURVE **1–8**, and gate GAIN default **100 %** (no gating) **[IL]** ([manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm)). Since 2008 the manual has said the GAIN, CEIL and THRESH markers "overlap at 0 dB" in the default position. That implies **GAIN = CEIL = THRESH = 0 dB at reset** **[IL-old]** ([2008 manual](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)). A 2012 tutorial claims a +5.5 dB start-up GAIN ([Blancer](https://blancer.com/tutorials/410906/understanding-your-fruity-limiter/)). A clean-room-claimed FL8 rebuild resolves the conflict. Its "Basic with limiter" preset starts at native gain 1288, "about +5.46 dB" **[3P]** ([FL8-Retro-Limiter-Native README](https://raw.githubusercontent.com/papielguapo/FL8-Retro-Limiter-Native/main/README.md)). So +5.5 dB is a shipped preset, presumably the master template, not the plugin's reset state. The same source shows that the native gain scale is an integer, not dB.

Users report two more defaults: a factory limiter attack of **2 ms**, which they complain about as per-instance latency ([2019 thread](https://forum.image-line.com/viewtopic.php?p=1383976)), and a compressor SUSTAIN of **1 ms** ([pbali](https://forum.image-line.com/viewtopic.php?p=2034449)) **[user]**. A tutorial reports a COMP CURVE default of **1** ([mixelite](https://mixelite.com/blog/fruity-limiter-sidechain/)) **[tut]**.

The state format gives raw integer maxima **[RE]** ([fl_studio.dset](https://github.com/DawVert/DawVert/blob/main/data_main/dataset/fl_studio.dset)):

| Parameter | Raw max |
|---|---|
| GAIN | 2000 |
| CEIL | 2000 |
| SAT | 1000 |
| THRESH, KNEE, RATIO | 1000 each |
| Every time parameter (ATT, REL, SUSTAIN on both stages; gate REL) | 10000 |
| CURVE | 8 |
| Gate GAIN, gate THRESH | 1000 each |

SUSTAIN's documented 0–1000 ms against its raw 10000 implies **0.1 ms steps**. By the same encoding, the other time knobs would likely also reach 1000 ms. This is an inference.

No source gives the RATIO range. A 2024 user asked for an ∞:1 ratio, which implies no infinity stop exists ([forum](https://forum.image-line.com/viewtopic.php?p=1981828)) **[user]**. KNEE appears as a percentage (e.g. 25 %) in the FL8 rebuild **[3P]**. The gated-snare recipe ("tune release length to match the BPM") implies gate REL reaches beat lengths **[IL-old]** ([2009 manual](https://web.archive.org/web/20090826182815/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)).

## The compressor hears RMS over SUSTAIN; the limiter hears peaks ahead of time

The most important new fact is the detector. In November 2025, Image-Line's nucleon explained why output exceeds the threshold at 20:1: "the compressor section uses RMS and not peak" **[staff]** ([forum](https://forum.image-line.com/viewtopic.php?p=2034516)). shroomhead_one, also staff, added two points. The knob "used to be called 'Ahead'". Less SUSTAIN reacts more to peaks, while more SUSTAIN makes gain reduction follow RMS **[staff]** ([forum](https://forum.image-line.com/viewtopic.php?p=2034486)).

Didier Dambrin (gol), the plugin's author, gave the reason for the design in 2013. SUSTAIN is the window that makes "slow ripples won't be mistaken for volume changes", it is "where most of the CPU goes", and it takes the place of a sidechain high-pass. He rejects filtering the detector as no longer "a proper compressor" **[staff]** ([p=803243](https://forum.image-line.com/viewtopic.php?p=803243), [p=803251](https://forum.image-line.com/viewtopic.php?p=803251)).

A user measurement fits this. Setup: a −6 dB sine, threshold −15 dB, 20:1, SUSTAIN 1 ms. The output was about −13 dB, and it reached −15 dB only at SUSTAIN 0 **[user]** ([pbali](https://forum.image-line.com/viewtopic.php?p=2034435)). A DC input lost no depth at any SUSTAIN value **[user]** ([levendis](https://forum.image-line.com/viewtopic.php?p=2034447)). That is the signature of mean-square averaging: a sine's RMS sits 3 dB below its peak, while DC has none.

A full-RMS detector predicts a −11.7 dB output peak in that test. MeldaProduction MCompressor's 0.5 ms RMS mode gave −11.5 dB in the same thread **[user]** ([levendis](https://forum.image-line.com/viewtopic.php?p=2034872)). The FL result sits between full peak and full RMS, as a window shorter than the sine period would produce.

The CPU remark points to a true moving window, such as a boxcar running sum, rather than a nearly free one-pole filter. That is weak evidence.

Detection is **100 % stereo-linked**. A DC test with one channel lowered showed it, and users build Patcher presets to unlink it **[user]** ([forum](https://forum.image-line.com/viewtopic.php?p=1991590), [p=1991599](https://forum.image-line.com/viewtopic.php?p=1991599)). There is no internal sidechain EQ **[staff]** ([nucleon](https://forum.image-line.com/viewtopic.php?p=803535)). How L and R are combined is not stated.

The limiter side has these sources:

| Claim | Source |
|---|---|
| "the attack time is hard linked to the look ahead time" so that it "always reacts in time to limit peaks" | **[staff]** ([nucleon 2025](https://forum.image-line.com/viewtopic.php?p=1999861)) |
| ATT sets the look-ahead delay and the latency; "the Limiter delay = ATT time" | **[IL-old]** ([2008](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)) |
| With look-ahead, release and sustain at 0, a Dirac passes "just like a clipper" | **[user]** ([pudkFA](https://forum.image-line.com/viewtopic.php?p=1999759)) |
| Raising look-ahead lengthens the release even at REL 0 | **[user]** ([pudkFA](https://forum.image-line.com/viewtopic.php?p=1999759)) |
| The look-ahead also changes the compressor: "Testing, indeed it does, missed that" | **[staff]** ([nucleon 2009](https://forum.image-line.com/viewtopic.php?p=205385)) |

The 2008 manual calls limiter AHEAD a "look ahead sustain window" that stops "the compression envelope from releasing too early". It labels the limiter's CURVE "Attack & Release 2 curves" and says "there are two release controls" **[IL-old]** ([2008](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)). The 2018 text says the limiter SUSTAIN averages "input peaks". Read together, the limiter's SUSTAIN behaves like a **peak hold**: a sliding maximum that delays release. That reading is an inference. Juicy adopts it because a hold, unlike an RMS window, keeps the ceiling guarantee. The stored separate limiter attack and release curves **[RE]** fit the "Release 2" segment naming.

## CURVE is one tension, and low values let bass distort

The manual defines CURVE as the tension of the attack and release curves, from 1 (immediate) to 8 (slow) **[IL]**. Before 2014 it read "steep slope" to "low slope" **[IL-old]** ([2014 manual](https://web.archive.org/web/20141009074701/http://www.image-line.com/support/FLHelp/html/plugins/Fruity%20Limiter.htm)). gol corrected a user: it is "not 'attack curve' it's 'attack & release curve'". He also explained that too short a curve lets "the waveform compress in-between peaks at audio rate" **[staff]** ([p=803244](https://forum.image-line.com/viewtopic.php?p=803244), [p=803241](https://forum.image-line.com/viewtopic.php?p=803241)). Users fixed sub-bass distortion by setting CURVE to 8 **[user]** ([p=803235](https://forum.image-line.com/viewtopic.php?p=803235)).

So low CURVE values are fast and ripple-prone, and high values are slow and smooth. The law fits a smoother whose order or coefficient changes with CURVE better than a fixed-time ramp with an exponent. Tutorials add that CURVE matters most on long releases, where it shapes pumping **[tut]** ([mixelite](https://mixelite.com/blog/fruity-limiter-sidechain/)). One user says the sample rate changes how the plugin distorts at low SUSTAIN and short release **[user]** ([4mB](https://forum.image-line.com/viewtopic.php?p=2034692)). Juicy specifies every time in milliseconds so that behaviour does not depend on the sample rate.

The coordinator's decision fits all of this:

- CURVE 1 is a fast exponential.
- CURVE 8 is a slow, S-shaped release, with the biggest effect on long releases.

The spec realises it as a cascade of *n* = CURVE one-pole smoothers. One pole gives a pure exponential. A cascade gives a gamma-shaped, S-curved step response with better ripple rejection, which is exactly the cure gol describes. Each stage's time constant comes from the gamma 90 % quantile, so the dialled time keeps its meaning.

## Fruity Compressor is Sonitus underneath, with a fixed 64-sample limiter

The 2003 manual calls Fruity Compressor "based on fx:compressor, a part of Ultrafunk's Sonitus:fx R2" **[IL-old]** ([2003 manual](https://web.archive.org/web/20030425165816/http://www.flstudio.com:80/help/html/plugins/Fruity%20Compressor.htm)). Its ranges are word-for-word the same from 2003 to today:

| Control | Range |
|---|---|
| Threshold | 0 to −60 dB |
| Ratio | 0.4:1 to 30:1 (below 1:1 expands) |
| Gain | ±30 dB |
| Attack | 0–400 ms |
| Release | 1–4000 ms |
| Type | Hard, Medium, Vintage, Soft (knee widths 0, 6, 7, 15 dB), each with or without /R (TCR) |

([2003](https://web.archive.org/web/20030425165816/http://www.flstudio.com:80/help/html/plugins/Fruity%20Compressor.htm); [current manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Compressor.htm)) **[IL]**.

The stored integers match those ranges. Threshold, ratio and gain are in tenths. Attack is in 0.1 ms steps and release in 1 ms steps. Type is decoded as knee = `type % 4` and TCR = `type >> 2` **[RE]** ([DawVert converter](https://github.com/DawVert/DawVert/blob/main/plugins/plugconv/universal__n_flstudio.py)). No source gives factory defaults.

Staff settle the built-in limiter. Fruity Compressor "has a built in limiting section, that you cant edit". It "always has a 1.45ms (64 sample) look ahead/latency" **[staff]** ([nucleon 2009](https://forum.image-line.com/viewtopic.php?p=205375), [p=214143](https://forum.image-line.com/viewtopic.php?p=214143)). Sonitus documentation adds the target. The limiter "clamps the output to 0dBFS" with "a 1.5ms look-ahead". It acts even without compression, and more makeup gain means more limiting **[3P]** ([SOS Sonitus Effects](https://www.soundonsound.com/techniques/cakewalk-sonitus-effects)). This explains the IL line that Gain "controls the amount of limiting" and the later "Report latency" checkbox **[IL]**.

The same Sonitus reviews describe the two modes **[3P]** ([SOS Sonar 4](https://www.soundonsound.com/techniques/dynamics-control-sonar-4)):

- Vintage "starts out like a normal curve", then moves back toward 1:1 above threshold so that transients punch through.
- TCR adjusts release "around the current release setting". It shortens release on fast-decaying material. In Vintage it lengthens release "as the signal decays".

No one gives the laws themselves. A 2026 user confirms that Fruity Compressor still has no gain-reduction meter **[user]** ([forum](https://forum.image-line.com/viewtopic.php?p=2056956)).

## Saturation and the gate are the thinnest evidence

Since 2008 the manual has said SAT saturates signal "reaching into the red region". Lower settings saturate more, and the bending "progressively increases as the input approaches the maximum (0 dB)" **[IL-old]** ([2008](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)). A 2024 sine test found that SAT and Fruity Soft Clipper "seem to apply the same kind of saturation" **[user]** ([forum](https://forum.image-line.com/viewtopic.php?p=1981613)). The Soft Clipper manual describes a threshold followed by "gentle (soft knee) compression" **[IL]** ([Soft Clipper manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Soft%20Clipper.htm)). The evidence on these points:

| Question | Evidence |
|---|---|
| Is SAT the same curve as Soft Clipper? | Another user disputed it, saying SAT has "slight inflation" **[user]** ([p=1981626](https://forum.image-line.com/viewtopic.php?p=1981626)) |
| Curve family | No source |
| Oversampling | No source. Sample-rate dependence hints that it is not oversampled. |
| True-peak handling | No source |

For the gate, the manual states only three things **[IL-old]**. The gate opens "immediately" above THRESH and closes at "this same threshold", so it has no hysteresis. REL acts like an ADSR release. GAIN is the closed level, with 100 % meaning no gating. A 2025 user wished FL had a gate with hysteresis **[user]** ([forum](https://forum.image-line.com/viewtopic.php?p=2034412)).

Two of the coordinator's choices depart from the documented original. Both are flagged in the table below because the user's rule, "most musical", favours them:

- The gate gets a small hysteresis and a short opening ramp.
- The saturator gets a Soft-Clipper-style knee from the SAT threshold up to 0 dBFS, oversampled.

The display layers are documented **[IL]**:

- input peaks (purple)
- output peaks (green), with the overlap in grey
- RMS input (blue)
- gain envelope (white)
- GAIN, CEIL and THRESH markers
- a scroll-speed slider and click-to-pause
- the knee/ratio envelope, shown while a knob is held

The FL8 rebuild also reproduces a COMP transfer curve on hover **[3P]**. The state stores the scroll speed **[RE]**.

No third-party measurement of either plugin exists, by any tool or on any reachable site ([KVR true-peak test thread](https://www.kvraudio.com/forum/viewtopic.php?t=354995&start=15)). The FL8 rebuild's claim of sample-exact output is unverified. Its file layout (hand-written MASM, "original SSE routines") marks it as translated machine code, so its source is off limits. The compiled plugin could serve only as a black-box reference, like FL itself, and it models FL 8 rather than today's build.

## Engineering choices where no source answers

| Gap | Juicy decision | Basis |
|---|---|---|
| CURVE law | Cascade of n = CURVE asymmetric one-pole smoothers in the dB gain-reduction domain. CURVE 1 is a fast exponential; CURVE 8 is an S-shaped release. Per-stage τ = T·f / q_n, where q_n is the gamma(n) 90 % quantile (2.303, 3.890, 5.322, 6.681, 7.994, 9.275, 10.532, 11.771). Attack uses f = 1. Release uses f = 1 + (CURVE−1)/7, so CURVE 8 recovers in twice the time and long releases change most. | Coordinator decision, consistent with gol's "audio rate" remark [choice] |
| Compressor detector | Boxcar running RMS over SUSTAIN per channel; SUSTAIN 0 means instantaneous \|x\|. Linked by the max of the channels. | Staff RMS statements; linking per coordinator |
| Limiter SUSTAIN | Sliding-maximum peak hold of SUSTAIN ms added to the look-ahead window. Not RMS: the ceiling must hold. | 2008 "sustain window" wording [choice] |
| Look-ahead | One delay line of LIMIT ATT on the post-compressor path. Gain = sliding minimum over ATT, then a moving-average ramp of ATT length, then the release cascade. Latency = round(ATT·fs). ATT 0 is a hard clipper at CEIL. The compressor runs without look-ahead, so the FL quirk of look-ahead nudging the compressor is not reproduced. | Staff and manual; ceiling guarantee [choice] |
| True peak and 0.2 dB | Limiter detector on a 4× oversampled true-peak estimate (on by default). The "0.2 dB safety" toggle (default off) lowers the working ceiling and the compressor output by 0.2 dB. | Coordinator decision; IL says the 0.2 dB applies to the compression section |
| SAT | Unity below threshold T. Above it, y = T + (1−T)·tanh((\|x\|−T)/(1−T)), levelling at 0 dBFS. 4× oversampled through IIR half-band (HIIR-style) filters. Range −24 to 0 dB; 0 dB = off (default). | Coordinator decision; Soft Clipper user test; de Soras credit |
| Gate | Opens on a linked peak at THRESH and closes 2 dB below it. 1 ms raised-cosine opening ramp started early through the look-ahead. Linear-in-dB release over REL down to the closed level (100 % = no gating, 0 % = −80 dB floor). THRESH −80 to 0 dB, REL 1–1000 ms. | Coordinator decision; deviates from documented no-hysteresis |
| Knee | Quadratic soft knee centred on threshold. Total width: Limiter KNEE 0–100 % = 0–24 dB; Compressor 0, 6, 7, 15 dB. | IL widths [choice for shape] |
| Vintage | Above the knee, GR = (1−1/R)·o up to 10 dB over threshold (o = dB over threshold). Beyond that, GR = (1−1/R)·(10 + 10·(1−e^−(o−10)/10)), so the ratio eases toward 1:1 on the loudest peaks. | Coordinator decision; Sonitus description |
| TCR | Two release envelopes; GR = max of the two. Fast envelope: release REL/4. Slow envelope: charges with τ 300 ms, releases at 2·REL. Short transients recover fast; sustained material releases slowly. Vintage/R: fast REL/2, charge 100 ms, slow 4·REL. | Coordinator decision; Sonitus description |
| Compressor limiter | Always on, 0 dBFS ceiling, look-ahead of 64 samples at 44.1 kHz held at 1.45 ms at other rates, 50 ms release, latency reported. | Staff 64 samples; time-constant across rates [choice] |
| Stereo, sidechain | Fully linked. Sidechain feeds the compressor detector only; no detector filter. | Users; gol |
| Ranges | GAIN ±24 dB; CEIL −24 to +12 dB; THRESH −60 to 0 dB; RATIO 0.4:1 to 30:1 plus an ∞ top stop; COMP ATT/REL/SUSTAIN 0–1000 ms; LIMIT ATT 0–100 ms; LIMIT REL and SUSTAIN 0–1000 ms; 0.1 ms resolution. | RE 0.1 ms inference; look-ahead capped [choice] |
| Defaults | GAIN 0, CEIL 0, THRESH 0, RATIO 4:1, KNEE 25 %, COMP ATT 5 ms, COMP REL 100 ms, COMP SUSTAIN 1 ms, COMP CURVE 1, LIMIT ATT 2 ms, LIMIT REL 100 ms, LIMIT SUSTAIN 1 ms, LIMIT CURVE 4, SAT off, gate GAIN 100 %. Compressor: 0 dB, 4:1, 0 dB, 5 ms, 200 ms, Hard. | Sourced values plus musical choices |
| Display | Juicy Limiter: scrolling input and output peaks, RMS, GR envelope, markers, transfer curve while editing KNEE/RATIO/THRESH, pause, layer toggles, speed, in our rack style. Scale −48 to +6 dB. Juicy Compressor: GR meter. | Coordinator decision |

## Conclusion

The forum answered more than the manuals did. Three staff sentences carry most of the design: "the compressor section uses RMS", "the attack time is hard linked to the look ahead time" and "it's 'attack & release curve'". From them, Fruity Limiter reads as two coupled detectors. One is an averaging compressor whose SUSTAIN window replaces a sidechain filter. The other is a look-ahead peak limiter whose window doubles as its release floor. The legacy compressor turns out to be an old Sonitus design with a fixed 64-sample brick wall.

What remains is unmeasured rather than unknowable. The choices in the table are tuned for musicality. They hold the ceiling exactly, stay identical across sample rates and oversample the saturator, where the original appears to do none of these. Juicy will therefore sound like Fruity Limiter does when it is used well, not when it fails. A single A/B session against a real FL install would validate them: sweeps, steps, a Dirac, a 50 Hz tone at CURVE 1 against 8, and two-tone aliasing.
