# What Image-Line staff have said about Fruity Limiter and Fruity Compressor internals

Scope: public posts by Image-Line developers and staff (gol = Didier Dambrin, nucleon, Scott, shroomhead_one) plus nearby user reports. This targets the "Open gaps" table in `docs/juicy-research.md`.

**Method.** Logged-out visitors to forum.image-line.com see only about 50 characters of each reply. The first post on a page is shown in full, though. Fetching `viewtopic.php?t=<topic>&start=<n>` puts post n first, so each post was read in full this way, with author and username colour. Wayback (web.archive.org) was unreachable from here and returned no CDX snapshots.

**How sources are labelled:**
- **STAFF** means one of these:
  - the forum shows the name in red (#AA0000), the Image-Line team colour: nucleon, Scott, Hevy (IL), shroomhead_one (rank "Content Creator");
  - the poster is gol. gol is Didier Dambrin, FL's lead developer and the author of these plugins. In the archived 2013 thread his name is not red, so his identity rests on common knowledge rather than on forum markup.
- **USER** means user hearsay or user measurement.
- **vlab** has unverified status and is treated as USER.

Quotes are kept under 15 words.

## 1. CURVE 1–8 law, attack/release envelopes, limiter release, "two release controls"

### Takeaway
Staff confirm only that CURVE is a single tension shared by attack and release. gol says too short a curve makes the gain follow the waveform "at audio rate" between peaks. Nobody from staff has published the mathematical law. The only staff statement on the limiter's release is indirect: release behaviour is tied to the look-ahead and attack (see section 3).

### Cited Findings
- **STAFF (gol, 2013).** CURVE is one control for both stages: "it's not 'attack curve' it's 'attack & release curve'". He points to the line that links the two on the GUI. [forum p=803244](https://forum.image-line.com/viewtopic.php?p=803244)
- **STAFF (gol, 2013).** With too short a curve, "you're letting the waveform compress in-between peaks at audio rate". So a low CURVE gives a fast detector or gain response that tracks individual cycles of low-frequency content. [forum p=803241](https://forum.image-line.com/viewtopic.php?p=803241)
- **USER (vlab, 2013).** Raising CURVE to 8 fixed distortion on sub frequencies. The original poster agreed: "Set the attack curve to 8 and voila!" [forum p=803235](https://forum.image-line.com/viewtopic.php?p=803235)
- **STAFF (nucleon, 2009).** The peak-controller ducking alternative to the limiter has "DEC knob and tension". "Tension" is FL's general term for its curve-shaped envelopes. [forum p=215493](https://forum.image-line.com/viewtopic.php?p=215493)
- **USER (roms, 2009).** In FL 8-era Fruity Limiter, sidechain-style ducking "the release knob doesn't affect anything". In Fruity Compressor, release "totally affects the pump". [forum p=214139](https://forum.image-line.com/viewtopic.php?p=214139), [p=214559](https://forum.image-line.com/viewtopic.php?p=214559)
- **Manual (official, not a forum post).** CURVE sets the tension of the attack and release curves, from 1 (near-immediate) to 8 (slow). [IL manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm)

### Inferences
- In gol's account, a low CURVE produces audio-rate gain modulation on bass. That fits a curve parameter that bends a smoothing filter's coefficient, making low values faster or more linear. It fits less well with a pure output-shape exponent applied to a fixed-time ramp.
- Test: at curve 1 versus curve 8 with equal ATT/REL, measure THD on a 50 Hz tone.

### Gaps
- No staff statement on the CURVE formula, on whether curve 1 means linear and 8 means exponential, or on the time-constant mapping.
- No staff statement on a "two release controls" design. Nothing found explains the separate limiter and compressor REL interaction beyond section 3.

## 2. SUSTAIN (formerly "AHEAD"): window type, peak vs RMS, stereo link, sidechain detection

### Takeaway
gol says SUSTAIN is the level-averaging window. It stops slow low-frequency ripples from being read as volume changes, and it is "where most of the CPU goes". nucleon (2025) says the compressor section detects RMS, not peak. shroomhead_one adds that more SUSTAIN moves the maximum gain reduction from peak-like towards RMS-like. A user measured that the gain reduction gets shallower as SUSTAIN grows, even at 20:1. The knob was originally labelled "Ahead".

### Cited Findings
- **STAFF (gol, 2013).** On why FL has no sidechain high-pass: "in FL it's the sustain that does that". It needs adjusting to the other settings, "not needed if the attack & release are large enough". [forum p=803243](https://forum.image-line.com/viewtopic.php?p=803243)
- **STAFF (gol, 2013).** The idea is "slow ripples won't be mistaken for volume changes - that's the job for the sustain". It is also "where most of the CPU goes". [forum p=803251](https://forum.image-line.com/viewtopic.php?p=803251)
- **STAFF (gol, 2013).** He is against filtering the detector: removing lows from the sidechain "it's not a proper compressor anymore", and "that's bad". [p=803251](https://forum.image-line.com/viewtopic.php?p=803251), [p=803284](https://forum.image-line.com/viewtopic.php?p=803284)
- **STAFF (nucleon, Nov 2025).** On output exceeding the threshold at 20:1: "the compressor section uses RMS and not peak". He attached an image titled "Fruity Limiter Peak and RMS". [forum p=2034516](https://forum.image-line.com/viewtopic.php?p=2034516)
- **STAFF (shroomhead_one, red name, Nov 2025):**
  - The control "used to be called 'Ahead'". It was renamed to avoid confusion with look-ahead.
  - Less SUSTAIN reacts more to peaks. More SUSTAIN makes the gain reduction reflect RMS.

  [forum p=2034486](https://forum.image-line.com/viewtopic.php?p=2034486)
- **STAFF (shroomhead_one, Nov 2025).** This is what compressors with "RMS style windowing" do. [p=2034878](https://forum.image-line.com/viewtopic.php?p=2034878)
- **USER measurement (pbali, Nov 2025).** Setup: -6 dB sine, threshold -15 dB, 20:1, ATT 0.
  - Output is about -13 dB at the default SUSTAIN of 1 ms.
  - Output is -15 dB only at SUSTAIN 0.
  - Gain reduction falls well short even at SUSTAIN 0.25 to 1 ms.
  - Staff (Scott) asked for the .flp; no fix was announced.

  [p=2034435](https://forum.image-line.com/viewtopic.php?p=2034435), [p=2034811](https://forum.image-line.com/viewtopic.php?p=2034811), [Scott p=2034459](https://forum.image-line.com/viewtopic.php?p=2034459)
- **USER (levendis, 2025).**
  - With a DC-offset input, gain reduction is the same at every SUSTAIN value. Only signals that oscillate lose depth.
  - MeldaProduction MCompressor with a 0.5 ms RMS window behaves the same way: about -11.5 dB output against -14.55 dB in peak mode.

  [p=2034447](https://forum.image-line.com/viewtopic.php?p=2034447), [p=2034872](https://forum.image-line.com/viewtopic.php?p=2034872)
- **USER (4mB, 2025).** With SUSTAIN 0 and short release it distorts. "FLimitere behaves differently at different sampling rates" in that respect. [p=2034692](https://forum.image-line.com/viewtopic.php?p=2034692)
- **USER (Dion, 2009).** Asked to rename "ahead" to "sustain (since this is what it is)". [p=205346](https://forum.image-line.com/viewtopic.php?p=205346)
- **USER (Youlean, 2013).** "compressor in Fruity Limiter is RMS". [p=803345](https://forum.image-line.com/viewtopic.php?p=803345)
- **USER, KVR (2013).** High "Ahead" lowers the whole signal level, not just the peaks. [KVR t=399742](https://www.kvraudio.com/forum/viewtopic.php?t=399742)
- **USER (pudkFA, 2025).** Stereo link: a DC test with one channel turned down shows Fruity Limiter is "100% stereo linked". [p=1991590](https://forum.image-line.com/viewtopic.php?p=1991590)
- **USER (FaBianB, 2025).** Built "Stereo Dual" Patcher presets to get unlinked behaviour, which confirms there is no link control. [p=1991599](https://forum.image-line.com/viewtopic.php?p=1991599)
- **STAFF (nucleon, 2013).** No internal sidechain EQ. The FL 11 Patcher preset "Internal EQ sidechain" is the official workaround. [p=803535](https://forum.image-line.com/viewtopic.php?p=803535)

### Inferences
- **The detector is an RMS average whose length is SUSTAIN.** The square root of a mean of squares sits below the peak; for a sine it is 3 dB lower. Compressing that value leaves peaks above the threshold. This explains the user's 2 dB overshoot, and the DC test with no loss matches it.
  - The recommended Juicy default, "SUSTAIN as peak averaging window", should therefore change to an RMS window over x² of length SUSTAIN for the compressor.
- **It is probably a true moving average.** pbali reports a partial loss even at 0.25 ms. gol's remark about CPU cost suggests a windowed mean, a boxcar or similar, rather than a one-pole: a one-pole is nearly free, while a running-sum window per channel costs more and was costlier in 2008. This is weak evidence.
- **The limiter's SUSTAIN** is also described in the manual as averaging (RMS). nucleon only stated RMS for the compressor, so the limiter's SUSTAIN may hold or average the peak envelope instead. Measure both.
- **Stereo link:** fully linked, as the Juicy defaults already assume.
- **Sidechain filter:** none, matching the Juicy default. gol was explicitly against adding one.

### Gaps
- Whether the window is a boxcar, a one-pole, or a hold followed by an average is not stated by staff.
- How the linked detector combines L and R (max, sum or mean) is not stated.
- Whether the limiter section's detector is RMS when SUSTAIN > 0 is not stated.

## 3. Look-ahead = limiter attack, latency, ATT 0 behaviour, release tied to look-ahead

### Takeaway
Staff confirm the limiter ATT is hard-linked to look-ahead "so it always reacts in time to limit peaks". In 2009, nucleon confirmed that the limiter ATT and look-ahead also change the compressor's behaviour. A user Dirac test shows two things:
- ATT, REL and SUSTAIN all at 0 behave like a clipper, with instant attack and release.
- Raising ATT adds a release tail even with REL = 0.

### Cited Findings
- **STAFF (nucleon, 2025).** "the attack time is hard linked to the look ahead time". The aim is that it "always reacts in time to limit peaks". [p=1999861](https://forum.image-line.com/viewtopic.php?p=1999861)
- **USER (pudkFA, 2025).** Look-ahead, release and sustain at 0 "behaves just like a clipper", with "instant attack and instant release". Turning up the look-ahead also lengthens the release. Staff did not explain the release part. [p=1999759](https://forum.image-line.com/viewtopic.php?p=1999759), [p=2000244](https://forum.image-line.com/viewtopic.php?p=2000244)
- **USER (FaBianB, 2025).** The limiter is "a striped down code from Maximus", per his own tests. [p=1999761](https://forum.image-line.com/viewtopic.php?p=1999761)
- **STAFF (nucleon, 2009).** At first he said the look-ahead does not affect the COMP attack. After testing: "Testing, indeed it does, missed that". [p=205375](https://forum.image-line.com/viewtopic.php?p=205375), [p=205385](https://forum.image-line.com/viewtopic.php?p=205385)
- **STAFF (nucleon, 2009).** To disable the LIMIT section, set its attack to 0 and the ceiling to maximum. [p=205375](https://forum.image-line.com/viewtopic.php?p=205375)
- **USER (Dion, 2009).** The look-ahead changes compressor behaviour "when the ceiling is set to max". [p=205386](https://forum.image-line.com/viewtopic.php?p=205386)
- **STAFF (nucleon, 2013).** With the ceiling at maximum (+12 dB), set the limiter attack to 0 for no look-ahead latency. This confirms the ceiling range tops out at +12 dB. [p=803546](https://forum.image-line.com/viewtopic.php?p=803546)
- **STAFF (gol, 2013).** Answering Youlean's claim that the limiter ATT changes the compressor sound, gol said his project "is using the compressor, not the limiter". He then advised users to read the manuals. [p=803557](https://forum.image-line.com/viewtopic.php?p=803557)
- **USER (Youlean, 2013).** Says the limiter attack affects the compressor and causes distortion at 0 ms. He advised not going below 2 ms. [p=803539](https://forum.image-line.com/viewtopic.php?p=803539)
- **USER (2019 thread).**
  - The default limiter attack is 2 ms in the factory .fst. Users complain that this adds latency per instance.
  - The look-ahead applies "only in the limiter section, not the compressor section".

  [p=1383976](https://forum.image-line.com/viewtopic.php?p=1383976), [p=1383984](https://forum.image-line.com/viewtopic.php?p=1383984), [p=1384295](https://forum.image-line.com/viewtopic.php?p=1384295)
- **Manual.** ATT sets the look-ahead delay and therefore the plugin latency. [IL manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm)

### Inferences
- **Delay and latency.** The whole plugin output, compressor included, is delayed by the limiter ATT, since the delay line sits before or around both stages. That explains why look-ahead "affects the compressor": the compressor sidechain sees the signal early relative to the delayed audio, which acts like a negative attack offset. Implement one delay line equal to the limiter ATT, ahead of the gain application of both stages, and report latency = round(ATT × fs).
- **Release tail.** The look-ahead gain envelope is probably a windowed minimum or a smoothing of length ATT. On release the gain therefore rises over that same window, so REL = 0 still gives a ramp of about ATT. This replaces the "release exponential with REL only" default: release = ATT-length smoothing followed by REL.
- **ATT 0.** Instant gain equal to the ceiling divided by |x| is a hard clipper at the ceiling.
- **Juicy default change.** The default limiter ATT should be 2 ms, per the factory preset complaints, not 8 ms. One user mentioned 8 ms, but in context that meant the summed latency of 4 instances.

### Gaps
- No staff explanation of the release tail added by ATT.
- No staff statement on how the look-ahead window is shaped: ramp, Hann or min-hold.

## 4. Saturation (SAT), "0.2 dB compressor safety", true-peak

### Takeaway
No staff statements were found. One user says the Fruity Limiter SAT sounds like the Fruity Soft Clipper on a sine. Another user says Soft Clipper equals the "B" saturation in Maximus, while the limiter SAT differs and has "slight inflation". None of this is verified.

### Cited Findings
- **USER (lancelance5_x, 2024).** The SAT and Soft Clipper "seem to apply the same kind of saturation" on a sine. [p=1981613](https://forum.image-line.com/viewtopic.php?p=1981613)
- **USER (nu.id, 2024).** Soft Clipper "is equivalent to the 'B' saturation in Maximus". The limiter's SAT is believed to be a different algorithm. [p=1981626](https://forum.image-line.com/viewtopic.php?p=1981626)
- **USER (lancelance5_x, 2024).** Asked for an ∞:1 compressor ratio, which implies the compressor ratio currently stops short of ∞. [p=1981828](https://forum.image-line.com/viewtopic.php?p=1981828)
- **USER (mrsieb, 2026).** Fruity Limiter keeps a mono low end mono under gain reduction, unlike Emphasis. This fits a linked, non-oversampled broadband gain. [p=2050187 thread](https://forum.image-line.com/viewtopic.php?p=2050187)

### Inferences
- Nothing from staff supports 4x oversampling of SAT. Because Fruity Limiter dates from 2008 and 4mB says behaviour depends on sample rate, it is likely not oversampled. Weak evidence; measure aliasing.

### Gaps
- No staff statement on the SAT curve, oversampling, the 0.2 dB safety, or true-peak/ISP. Both Image-Line forum and broader searches returned nothing.

## 5. Fruity Compressor (legacy): built-in limiting, latency, Vintage, TCR, peak vs RMS

### Takeaway
nucleon gives the one hard internal fact: Fruity Compressor has a fixed, non-editable built-in limiting section. It always uses a 64-sample (1.45 ms) look-ahead and latency. In 2009 that latency was not reported to the host, so it went uncompensated. Staff described Fruity Limiter as partly a replacement for Fruity Compressor. No staff statement covers Vintage or TCR beyond the manual.

### Cited Findings
- **STAFF (nucleon, 2009).** Fruity Compressor "has a built in limiting section, that you cant edit". It "always has a 1.45ms (64 sample) look ahead/latency". [p=205375](https://forum.image-line.com/viewtopic.php?p=205375)
- **STAFF (nucleon, 2009).** "Fruity Compressors latency is 64 samples btw." [p=214143](https://forum.image-line.com/viewtopic.php?p=214143)
- **USER (roms, 2009).** Fruity Compressor has "a fixed undetected latency". It is not compensated by plugin delay compensation (PDC). [p=215125](https://forum.image-line.com/viewtopic.php?p=215125)
- **STAFF (nucleon, 2009).** Fruity Limiter is "also a replacement to Fruity Compressor". [p=216058](https://forum.image-line.com/viewtopic.php?p=216058)
- **USER (levendis, 2025).** Fruity Compressor's threshold has "range-scaling" that feels non-linear. Gain goes "up to a whopping +30dB". Its types feel "animated", with input-dependent release. [p=2033899](https://forum.image-line.com/viewtopic.php?p=2033899)
- **USER (WilliamAshley, 2025).** Claims the Fruity Compressor source code is available. This is unverified hearsay. [p=2033918](https://forum.image-line.com/viewtopic.php?p=2033918)
- **USER (Cactusjoe91, 2026).** Fruity Compressor still has no gain-reduction meter. [p=2056956](https://forum.image-line.com/viewtopic.php?p=2056956)
- **Manual.**
  - Vintage is a 7 dB knee that emulates an LA-2A-type curve.
  - The /R types enable TCR, an automatic real-time release adjustment.
  - Vintage uses "a different release time adjustment method".

  [IL manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Compressor.htm)

### Inferences
- **Built-in limiting.** Change the Juicy default from 1 ms to exactly 64 samples of look-ahead, a fixed sample count independent of sample rate. 1.45 ms corresponds to 44.1 kHz. Report it as latency in Juicy even though the original did not report it in 2009.
- **Gain range.** The compressor gain range reaches +30 dB, according to the user report.

### Gaps
- No staff statements on the Vintage ratio curve, the TCR algorithm, the detector type (peak or RMS) of Fruity Compressor, or the built-in limiter's threshold or ceiling.

## 6. Noise gate

### Takeaway
No staff or user statements found on the gate's hysteresis, attack or closed-gain scaling. One 2025 user thread notes that FL lacks a gate with hysteresis, and FL's own gates were not cited as having it.

### Cited Findings
- **USER (AtomicOverdrive, 2025).** Uses third-party G8 for hysteresis. "I thought there was a Fruity plugin that had Hysteresis, but I cant remember which one." [p=2034412](https://forum.image-line.com/viewtopic.php?p=2034412)

### Inferences
- This weakly supports the "hysteresis-free" default.

### Gaps
- Gate internals: nothing found.

## 7. Defaults, ranges, quirks (collected)

### Takeaway
There are four concrete facts:
- The factory limiter ATT is 2 ms.
- The limiter ceiling maximum is +12 dB, per staff.
- The compressor SUSTAIN default is 1 ms, per a user.
- Fruity Compressor's makeup gain goes up to +30 dB, per a user.

### Cited Findings
- **USER (2019 thread).** The default limiter attack (look-ahead) is 2 ms. [p=1383976](https://forum.image-line.com/viewtopic.php?p=1383976), [p=1384295](https://forum.image-line.com/viewtopic.php?p=1384295)
- **STAFF (nucleon, 2013).** The limiter ceiling maximum is +12 dB. [p=803546](https://forum.image-line.com/viewtopic.php?p=803546)
- **USER (pbali, 2025).** "Sustain at the 1ms default". This refers to the compressor SUSTAIN. [p=2034449](https://forum.image-line.com/viewtopic.php?p=2034449)
- **USER (levendis, 2025).** Fruity Compressor gain goes up to +30 dB. [p=2033899](https://forum.image-line.com/viewtopic.php?p=2033899)
- **STAFF (gol, 2013).** "our plugins can sound bad if you tweak them at random". [p=803557](https://forum.image-line.com/viewtopic.php?p=803557)

### Inferences
- Revise the Juicy factory defaults:
  - limiter LIMIT ATT: 2 ms (currently 8 ms);
  - compressor SUSTAIN: 1 ms (currently 0).

### Gaps
- The other default values and knob tapers were not found in staff posts.
- Searches for older gol threads (2005–2008), such as the original Fruity Limiter release thread, did not surface bodies. Wayback was unavailable.
