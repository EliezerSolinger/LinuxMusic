# Fruity Limiter / Fruity Compressor: third-party measurements, tests and re-implementations

Research date: 2026-12-14. Second pass after docs/juicy-research.md. About 20 search/fetch calls (web search, Image-Line forum, KVR, GitHub). Confidence tags: [3P-measured] = a real third-party measurement; [3P-claim] = a third party's claim of measurement/validation, not independently checked; [forum] = user statement or anecdote; [IL] = Image-Line manual; [NF] = not found.

Headline: still **no published Plugin Doctor, Bertom or DDMF curves, aliasing spectra, true-peak overshoot figures or CPU numbers** for either plugin on any reachable site (KVR, Image-Line forum, GitHub, blogs; Reddit/Gearspace/YouTube gave no relevant hits). The new items are: (1) a 2009 forum statement that the Fruity Compressor's latency is 64 samples; (2) a 2009 thread suggesting the control now called SUSTAIN was once labelled "ahead"; (3) a 2024 sine test saying Limiter SAT and Fruity Soft Clipper sound like the same saturation; (4) a GitHub project, FL8-Retro-Limiter-Native, that claims to match the FL8 Fruity Limiter DLL sample for sample. Its build includes MASM and "original SSE routines", which suggests it comes from disassembly, so its source must not be used.

## Q1. Plugin Doctor / Bertom / DDMF analyses, comparisons with Maximus / Pro-L, aliasing tests

### Takeaway
No third-party measurement of Fruity Limiter or Fruity Compressor was found. That covers transfer curves, attack and release timing, harmonics and aliasing, true peak and CPU. Searches for comparisons with Maximus or Pro-L returned only general limiter threads.

### Cited Findings
- A search for a Plugin Doctor analysis of Fruity Limiter found only the manual and generic Plugin Doctor product pages. [NF] — [IL manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm); [gearnews on Plugin Doctor](https://gearnews.com/?p=27810)
- KVR threads such as "Best limiter", "Which one is your most transparent limiter?" and "True peak meters and inter-sample limiters test" never measure Fruity Limiter. [NF] — [KVR transparent limiters](https://www.kvraudio.com/forum/viewtopic.php?t=465730&start=15); [KVR true peak test](https://www.kvraudio.com/forum/viewtopic.php?t=354995&start=15)
- One KVR user calls Fruity Limiter "great as a transparent compressor" with the ceiling all the way up. Another says it shows visually how the sound is being squeezed. [forum, opinion, 2010] — [KVR t=294047](https://www.kvraudio.com/forum/viewtopic.php?t=294047)
- In the same thread, one user says the Limiter "has more release curves then VCS" (Nasty VCS) and has a saturation knob. Another (mystran) dislikes the old Fruity Compressor; no numbers. [forum] — [KVR t=294047](https://www.kvraudio.com/forum/viewtopic.php?t=294047)
- A search for harmonic or saturation-curve measurements of Fruity Limiter SAT found none. [NF] — [IL forum t=86547](https://forum.image-line.com/viewtopic.php?t=86547)

### Inferences
- The project's own measurement plan in juicy-research.md remains the only path to real numbers: sweeps, steps, a Dirac, stepped 1 kHz tones and an alias two-tone test, run against a real FL Studio.

### Gaps
- Reddit r/FL_Studio, Gearspace and YouTube titles and descriptions produced no relevant hits through the search tool. Fetching Reddit and Gearspace was blocked in the first pass. A Plugin Doctor screenshot in a Reddit post or YouTube video cannot be ruled out.
- CPU usage, aliasing or oversampling, and true-peak overshoot: [NF] for both plugins.

## Q2. Null, loudness and "clipper at 0 attack" experiments

### Takeaway
The only experimental evidence is a 2025 forum Dirac test. At look-ahead, release and sustain all 0 ms, the limiter behaves like a clipper. Raising look-ahead lengthens both attack and release even with release at 0. A reply says attack is hard-linked to look-ahead.

### Cited Findings
- Test: a Dirac spike (from Fruity Convolver) through Fruity Limiter with look-ahead, release and sustain at 0 ms "behaves just like a clipper". The user reports instant attack and release. [forum, user experiment, Apr 2025, pudkFA] — [IL forum p=1999761](https://forum.image-line.com/viewtopic.php?p=1999761)
- Same thread: raising look-ahead lengthened attack and release although release and sustain stayed at 0. [forum] — [IL forum p=1999761](https://forum.image-line.com/viewtopic.php?p=1999761)
- Reply by "nucleon" (role not shown; text truncated): "the attack time is hard linked to the l…". The attached waveform images need a login. [forum] — [IL forum p=1999761](https://forum.image-line.com/viewtopic.php?p=1999761)
- The manual says limiter ATT sets the look-ahead delay and so the latency, and 0 attack gives zero latency. [IL] — [IL manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm)
- 2009 feature request (user Dion): a "global lookahead/latency control (not tied to limiter attack...)". This confirms the coupling has existed since at least FL 8/9. [forum, Feb 2009] — [IL forum p=205375](https://forum.image-line.com/viewtopic.php?p=205375)
- The same 2009 post asks to "rename current 'ahead' control to 'sustain'". This implies the control now called SUSTAIN was labelled AHEAD in FL 8-era builds, and the user judged it behaves as a sustain. [forum] — [IL forum p=205375](https://forum.image-line.com/viewtopic.php?p=205375)
- A 2011 forum user said a small SAT setting "hard clipped everything but somehow without artifacts". This is a subjective observation, not a measurement. [forum] — [IL forum t=86547](https://forum.image-line.com/viewtopic.php?t=86547)

### Inferences
- The release lengthening at release 0 fits a model where the gain envelope is a symmetric ramp or window of look-ahead length (for example a moving-minimum or hold smoothed over the ATT window). Recovery then takes about ATT even with REL = 0. This is consistent with the model already proposed in juicy-research.md §3, but still an inference.
- The old "ahead" label suggests that in older versions SUSTAIN was a hold or peak-averaging window tied to look-ahead. This reinforces "SUSTAIN = averaging/hold window" over "second release stage".

### Gaps
- No null test against a plain clipper, no loudness (LUFS) comparison, and no numbers for overshoot at ATT 0. The thread attachments and nucleon's full reply need a forum login (topic t=333068).

## Q3. Open-source or community clones and how they model CURVE, SUSTAIN and saturation

### Takeaway
One public re-implementation exists: papielguapo/FL8-Retro-Limiter-Native, a JUCE VST3 project. It claims sample-exact identity with the FL Studio 8 Fruity Limiter DLL across 84 cases. Its file layout points to translation of the original machine code. It is a validation claim, not a published analysis. Do NOT read or reuse its DSP source: the project's rule is to re-implement functionality only, with no Image-Line code. No JSFX, Vital or other clones were found.

### Cited Findings
- The project describes itself as an independent Windows x64 VST3 that rebuilds the FL Studio 8 Fruity Limiter. It is not affiliated with Image-Line and loads no original DLLs at runtime. Version 0.4.3, 7 commits, 0 stars. [3P-claim] — [GitHub papielguapo/FL8-Retro-Limiter-Native](https://github.com/papielguapo/FL8-Retro-Limiter-Native)
- Validation claim: "84 casos de audio, correspondientes a 28 ajustes" at 44.1, 48 and 96 kHz (impulses, tones, overload, noise, silence). It reports output "idéntica muestra por muestra" against the original DLL, used only as a test reference. [3P-claim, unverified] — [README](https://raw.githubusercontent.com/papielguapo/FL8-Retro-Limiter-Native/main/README.md)
- It also claims identical visuals: 11 analyzer scenes (784,740 px) and 120 COMP-curve profiles (21,240 coordinates). The author warns this covers tested cases, "no una prueba exhaustiva" (not an exhaustive test). [3P-claim] — [README](https://raw.githubusercontent.com/papielguapo/FL8-Retro-Limiter-Native/main/README.md)
- Modelled stages: limiter, compressor, "saturación suave" (soft saturation) and noise gate. KNEE is a percentage (e.g. 25 %), RATIO is a value like 4.3:1, and the COMP transfer curve shows on hover. The README does not document SUSTAIN or look-ahead beyond "compensación de latencia" (latency compensation). [3P-claim] — [README](https://raw.githubusercontent.com/papielguapo/FL8-Retro-Limiter-Native/main/README.md)
- The "Basic with limiter" preset starts at "ganancia nativa 1288, aproximadamente +5,46 dB" (native gain 1288, about +5.46 dB). This means the internal gain parameter is an integer scale, not dB. [3P-claim] — [README](https://raw.githubusercontent.com/papielguapo/FL8-Retro-Limiter-Native/main/README.md)
- Source files include NativeMath.asm, NativeCoefficientMath.asm, ExactParameterTables.h, IppLn.h, IppSqrt.h and IppA24.h. Building needs MASM, and the README says buffer alignment affects "el orden de cálculo de algunas rutinas SSE originales" (the calculation order of some original SSE routines). [3P, file listing] — [GitHub Source/](https://github.com/papielguapo/FL8-Retro-Limiter-Native/tree/main/Source)
- License: none stated for the project itself; NOTICE.md covers JUCE and third-party terms. [3P] — [README](https://raw.githubusercontent.com/papielguapo/FL8-Retro-Limiter-Native/main/README.md)
- No JSFX, Reaper, Vital or other Fruity Limiter clones were found. Search hits were generic limiters (E-Limiter600 JSFX, LazyLimiter in Faust, Yohng W1 as a Waves L1 clone). The forum's "Limitless Clone" is a Patcher preset built from Fruity Limiter and Maximus, not a DSP clone. [NF] — [KVR E-Limiter600](https://www.kvraudio.com/product/e-limiter600-jsfx-by-windows-g); [IL forum Limitless Clone](https://forum.image-line.com/viewtopic.php?p=1177839)

### Inferences
- "Original SSE routines", hand-written .asm and "Ipp*" math headers (likely Intel IPP ln/sqrt approximations) mean the clone reproduces the FL8 binary's arithmetic. It is a translated disassembly, not a clean-room model. Legally and under the project rule it is off limits as a code source.
- Using the clone only as a black-box test reference (running the compiled plugin against Juicy output) has the same legal standing as measuring FL Studio itself. Even so, it reproduces FL **8** and may differ from today's Fruity Limiter.
- KNEE in percent and the integer gain scale agree with our plan to expose KNEE as 0..100 %.

### Gaps
- How the clone models CURVE, SUSTAIN and the SAT curve is not documented in prose; it lives only in code we should not read.
- Whether the current FL 2024/2025 Fruity Limiter is still the FL8 algorithm: [NF].

## Q4. Legacy Fruity Compressor: knee types and TCR versus measured behaviour

### Takeaway
No measurement of the knee curves or TCR was found. The one new number is a 2009 forum statement that the Fruity Compressor's latency is 64 samples. That points to a fixed look-ahead, consistent with the "built-in peak limiting" in the manual.

### Cited Findings
- "Fruity Compressors latency is 64 samples btw." — "nucleon", 5 Mar 2009. Role is not shown on the page; the same user gives technical answers in other threads. [forum, possibly informed] — [IL forum p=216089](https://forum.image-line.com/viewtopic.php?p=216089)
- Same thread: a user says the compressor has "a small latency that cannot be compensated" (before Report latency existed). They also claim "the release knob doesn't affect anything" in their use case. [forum, anecdote] — [IL forum p=216089](https://forum.image-line.com/viewtopic.php?p=216089)
- Knee widths (Hard 0, Medium 6, Vintage 7, Soft 15 dB), Vintage based on the LA-2A, and TCR adjusting release in real time all come from the manual only. No independent measurement exists. [IL; NF for measurement] — [IL manual Fruity Compressor](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Compressor.htm)
- Today's "Report latency" checkbox, recommended on, exists for compatibility with projects from before FL 20. This matches the 2009 complaint that the latency could not be compensated. [IL] — [IL manual Fruity Compressor](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Compressor.htm)

### Inferences
- Recommended Juicy Compressor default: a fixed 64-sample look-ahead for the built-in peak limiter, reported as latency. This replaces the 1 ms guess in juicy-research.md; at 44.1 kHz 64 samples is 1.45 ms. Whether the original uses 64 samples at every sample rate: [NF].

### Gaps
- Measured knee shape, Vintage ratio roll-back and TCR release law: [NF]. These need our own measurements.

## Q5. Limiter SAT versus Fruity Soft Clipper (saturation curve)

### Takeaway
A 2024 user sine test found that Fruity Limiter SAT and Fruity Soft Clipper seem to apply "the same kind of saturation". The manual calls Soft Clipper a close relative and describes its curve as a soft knee above a threshold. No curve equation or harmonic data was published.

### Cited Findings
- A user tested both on a sine wave: they "seem to apply the same kind of saturation". The reply is truncated and no staff confirmation is visible; frequency and level are not given. [forum, informal test, Dec 2024] — [IL forum p=1981626](https://forum.image-line.com/viewtopic.php?p=1981626)
- The Soft Clipper manual describes a threshold above which it compresses with "gentle (soft knee) compression", followed by Post Gain. The manual says the Limiter is a closely related plugin, better "if you need a more transparent clip protection". [IL] — [IL manual Fruity Soft Clipper](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Soft%20Clipper.htm)
- A 2011 forum post says SAT "introduces more harmonics via distortion". No measurement was given. [forum] — [IL forum t=86547](https://forum.image-line.com/viewtopic.php?t=86547)

### Inferences
- Model Juicy SAT and a future Juicy Soft Clipper with one shared soft-knee curve that is unity below the threshold and compresses smoothly above it, then tune both by ear and measurement. This is weak evidence (one informal sine test) but cheap to adopt.

### Gaps
- Curve family (tanh, cubic, rational), symmetry (odd vs even harmonics), oversampling and aliasing for SAT: [NF].
