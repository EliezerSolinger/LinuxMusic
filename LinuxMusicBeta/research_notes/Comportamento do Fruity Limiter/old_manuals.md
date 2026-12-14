# Fruity Limiter and Fruity Compressor: what older official docs say (that the current manual omits)

Research date 2026-12-14. Method: Wayback Machine CDX listing plus raw (`id_`) snapshot fetches of every distinct archived version of the manual pages, converted to text and diffed version by version; web search for product history and the Fruity Compressor's origin. The baseline is `docs/juicy-research.md`; below is only what it lacks.

Confidence tags: **[IL-old]** = Image-Line manual text in an archived snapshot (primary, high); **[IL-now]** = current manual; **[3P-review]** = magazine review (medium-high); **[3P-blog]** = third-party page (medium-low); **[inf]** = my inference (not a fact).

Snapshots read (all primary Image-Line help pages):
- L08 Fruity Limiter, Oct/Dec 2008 (FL 8 help): https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm (identical digest to http://www.flstudio.com/help/html/plugins/Fruity%20Limiter.htm captured 20081006175316, the earliest capture of that page)
- L09a Aug 2009: https://web.archive.org/web/20090826182815/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm
- L09d Dec 2009: https://web.archive.org/web/20091227120448/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm
- L10, L11 (May 2010, Jul 2011): same path, timestamps 20100501083254, 20110711070758
- L13, L14 (Jan 2013, Oct 2014): https://web.archive.org/web/20141009074701/http://www.image-line.com/support/FLHelp/html/plugins/Fruity%20Limiter.htm (and 20130107040455)
- L18 May 2018: https://web.archive.org/web/20180530002827/https://www.image-line.com/support/flstudio_online_manual/html/plugins/Fruity%20Limiter.htm (same as Feb 2019, Sep 2020 and Apr 2021 captures)
- L23, L26 (Aug 2023, Nov 2026): https://web.archive.org/web/20230822090652/https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm
- C03 Fruity Compressor, Apr 2003 (FL 4 era): https://web.archive.org/web/20030425165816/http://www.flstudio.com:80/help/html/plugins/Fruity%20Compressor.htm
- C06 Mar 2006: https://web.archive.org/web/20060326084648/http://www.flstudio.com:80/help/html/plugins/Fruity%20Compressor.htm
- C08 Dec 2008: https://web.archive.org/web/20081223010448/http://flstudio.image-line.com/help/html/plugins/Fruity%20Compressor.htm
- C18 May 2018: https://web.archive.org/web/20180530002845/https://www.image-line.com/support/flstudio_online_manual/html/plugins/Fruity%20Compressor.htm
- FL Studio Mobile Limiter / Compressor module pages, May 2018: https://web.archive.org/web/20180530002902/https://www.image-line.com/support/flstudio_online_manual/html/plugins/FL%20Studio%20Mobile_Module_Limiter.htm and ...Module_Compressor.htm

Headline: no archived Image-Line page, in any year 2003 to 2026, gives numeric ranges or defaults for any Fruity Limiter knob other than what the baseline has (CEIL max +12 dB, THRESH max 0 dB, SUSTAIN 0 to 1000 ms, gate GAIN default 100 %). The old docs do add (a) the origin of the Fruity Compressor (Sonitus:fx), which unlocks third-party facts about its built-in limiter, Vintage and TCR; (b) the older names and wording of the Limiter's controls (AHEAD, "Release 2"), which clarify the "two release controls"; (c) DSP credits; (d) the dating of features (introduced FL 8, March 2008; 0.2 dB safety added 2021-2023).

## 1. Version history and what changed between manual versions

### Takeaway
Fruity Limiter appeared in FL Studio 8 (March 2008); its manual text is stable from late 2009 on, except the AHEAD knob was renamed SUSTAIN (and defined as an RMS averaging window, 0-1000 ms) sometime between Oct 2014 and May 2018, and the "0.2 dB compressor safety" option first appears between Apr 2021 and Aug 2023. Fruity Compressor's documented ranges are identical from 2003 to today.

### Cited Findings
- Fruity Limiter was a new plugin in FL Studio 8, released 26 March 2008; review lists it as single-band compressor and limiter "in series". [3P-review] — [Sound On Sound FL Studio 8 review](https://www.soundonsound.com/reviews/image-line-fl-studio-8)
- The earliest archived manual page for Fruity Limiter is Oct 2008 (flstudio.com/help); no earlier capture exists. [IL-old] — [L08 capture list via CDX](https://web.archive.org/web/20081006175316/http://www.flstudio.com/help/html/plugins/Fruity%20Limiter.htm)
- L08 signal flow: input, Compressor, Limiter (with integrated gate), SAT, output. There is no separate "Gain" stage listed; the purple GAIN is called "Input gain" on both tabs. [IL-old] — [L08](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)
- From Aug 2009 the flow lists "Compressor (COMP), Gain, Limiter" and GAIN becomes "Post compression output (makeup) gain", "post-Compressor and pre-Limiter". The same knob is described on both tabs, so it is one shared parameter. [IL-old] — [L09a](https://web.archive.org/web/20090826182815/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)
- L08 places a SAT knob on the COMP tab too ("Controls the level over which saturation will be applied"), as well as on the LIMIT tab; L09-L14 keep the SAT entry on the COMP tab; L18 and the current page list SAT only under Limiter. [IL-old] — [L08](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm); [L18](https://web.archive.org/web/20180530002827/https://www.image-line.com/support/flstudio_online_manual/html/plugins/Fruity%20Limiter.htm). The SOS review also lists Saturation among the compressor-tab Loudness controls. [3P-review] — [SOS](https://www.soundonsound.com/reviews/image-line-fl-studio-8)
- Knob name change: 2008-2014 the fourth Envelope knob on both tabs is "AHEAD"; by 2018 it is "SUSTAIN". [IL-old] — [L14](https://web.archive.org/web/20141009074701/http://www.image-line.com/support/FLHelp/html/plugins/Fruity%20Limiter.htm); [L18](https://web.archive.org/web/20180530002827/https://www.image-line.com/support/flstudio_online_manual/html/plugins/Fruity%20Limiter.htm)
- Isolation note evolved: Aug 2009 "turning the threshold knob on either stage to the maximum dB value"; Dec 2009 onward "Limiter CEIL or Compressor THRESH to their maximum"; 2018 adds "In the case of the Limiter also set ATT to 0". [IL-old] — [L09a](https://web.archive.org/web/20090826182815/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm); [L09d](https://web.archive.org/web/20091227120448/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm); [L18](https://web.archive.org/web/20180530002827/https://www.image-line.com/support/flstudio_online_manual/html/plugins/Fruity%20Limiter.htm)
- L08 said the limiter "can't be bypassed while the compressor section ... can"; from Dec 2009 it can be "effectively bypassed by turning the ceiling (CEIL) to max and attack (ATT) to minimum". [IL-old] — same L08 / L09d links.
- Sidechain selector on the COMP tab first appears in the Dec 2009 page (absent in Aug 2009 and 2008). [IL-old] — [L09d](https://web.archive.org/web/20091227120448/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)
- Options menu: up to Apr 2021 only "Options - Displays plugin information"; the "0.2 dB compressor safety" item ("Adds -0.2 dB of extra headroom to the compression section") first appears in the Aug 2023 capture. [IL-old] — [L21 capture 20210403082549](https://web.archive.org/web/20210403082549/https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm); [L23](https://web.archive.org/web/20230822090652/https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm)
- L08 Comparison bank mentions a "Lock spare state" general option protecting the stored A/B state from overwriting; later pages drop that sentence. [IL-old] — [L08](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)
- L08 display note: "The blue signal trace is the RMS signal with the compressor envelope applied" (kept until 2014); L18 changes it to "the RMS input signal". [IL-old] — L08 / L18 links above.
- Plugin credits (all versions): Didier Dambrin plugin and interface; Frederic Vanmol VST port; "Laurent de Soras: Saturation algorithm"; "Robert Bristow-Johnson: Filter algorithm"; thanks to the music-dsp mailing list. L18 adds Miroslav Krajcovic, vectorial UI. [IL-old] — [L08](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm); [L18](https://web.archive.org/web/20180530002827/https://www.image-line.com/support/flstudio_online_manual/html/plugins/Fruity%20Limiter.htm)
- Fruity Compressor ranges (Threshold 0.0 to -60.0 dB, Ratio 0.4:1 to 30:1, Gain +30 to -30 dB, Attack 0.0 to 400.0 ms, Release 1 to 4000 ms, knee widths 0/6/7/15 dB) are word-for-word the same in 2003, 2006, 2008 and 2018. C03 calls Gain "make-up gain". The "legacy plugin, we recommend Fruity Limiter" line first appears in C18 (not in C08). [IL-old] — [C03](https://web.archive.org/web/20030425165816/http://www.flstudio.com:80/help/html/plugins/Fruity%20Compressor.htm); [C08](https://web.archive.org/web/20081223010448/http://flstudio.image-line.com/help/html/plugins/Fruity%20Compressor.htm); [C18](https://web.archive.org/web/20180530002845/https://www.image-line.com/support/flstudio_online_manual/html/plugins/Fruity%20Compressor.htm)

### Inferences
- [inf] The RBJ credit suggests a biquad filter somewhere in the Limiter (plausibly the RMS detector smoothing, a detector pre-filter, or the saturation oversampling/anti-alias filter); the de Soras credit suggests the saturator is one of his published music-dsp waveshapers or uses his polyphase half-band (HIIR-style) resampling. Neither is stated.
- [inf] Because the SAT knob is listed on both tabs in the early manuals and the GAIN knob likewise, the two tabs are views over one parameter set in which GAIN and SAT are shared; only THRESH/RATIO/KNEE (COMP) and CEIL (LIMIT) and the two envelope sets are tab-specific.
- [inf] For Juicy: the 0.2 dB safety is a late addition (FL 21-era), confirming it is an option, off for old projects; the baseline's "default off" choice is consistent.

### Gaps
- No capture of the FL 8 .chm help itself; the Oct 2008 web page is the oldest text. The exact FL version that renamed AHEAD to SUSTAIN (2015-2017 captures of image-line.com/support/FLHelp were not read; three exist from 2015) is unknown.
- The FL Studio 8.0.0 history page on image-line.com does not mention the Limiter at all (checked: https://www.image-line.com/fl-studio-news/history/fl-studio-8-0-0).

## 2. Ranges and defaults for GAIN, SAT, CEIL, ATT, REL, CURVE, SUSTAIN, THRESH, RATIO, KNEE, gate

### Takeaway
None of the 12 archived versions (2008-2026) states a range, unit or default beyond the four already in the baseline. The old pages add no numbers; ranges must come from measurement or the plugin's hint bar.

### Cited Findings
- Only numbers present across all versions: THRESH max 0 dB (disables compressor), CEIL max +12 dB, SUSTAIN 0 to 1000 ms (from 2018 only; AHEAD had no range), gate GAIN default 100 % ("no gating"), CURVE 1 to 8, attack/release "in ms". [IL-old] — [L09d](https://web.archive.org/web/20091227120448/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm); [L18](https://web.archive.org/web/20180530002827/https://www.image-line.com/support/flstudio_online_manual/html/plugins/Fruity%20Limiter.htm)
- AHEAD (2009-2014) is described as "envelope sustain time (in ms)", so the unit of SUSTAIN was ms throughout. [IL-old] — [L09d](https://web.archive.org/web/20091227120448/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)
- "In the default position the lines overlap at 0 dB" (GAIN, CEIL, THRESH markers), present since 2008, implies default GAIN 0 dB, CEIL 0 dB, THRESH 0 dB. [IL-old] — [L08](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)
- Gate wording unchanged since 2008: GAIN 100 % default; THRESH opens "immediately"; release on falling below "this same threshold"; REL "acts in the same way as the release in an ADSR envelope". No units for THRESH or REL. [IL-old] — L08 link above.
- Gated-snare recipe (from Aug 2009): gate Gain to minimum, Release high, Threshold to open on the hit; "Tune release length to match the BPM", implying REL reaches beat-length times (hundreds of ms or more). [IL-old] — [L09a](https://web.archive.org/web/20090826182815/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)
- Limiting is described as "compression ratios greater than 10:1"; no statement that RATIO reaches infinity. [IL-old] — L08 link.

### Inferences
- [inf] The default-marker sentence makes THRESH = CEIL = GAIN = 0 dB the factory default fairly solid (the baseline table already uses these values; the old pages strengthen it from "blog" to "IL implied").
- [inf] Gated-snare advice implies gate REL extends to at least ~500 ms to 1 s.

### Gaps
- RATIO range (including any infinity stop or <1 expansion floor), KNEE scale, GAIN range, SAT range, ATT/REL ranges and all non-gate defaults: not in any Image-Line page found. Measure in FL (hint bar).

## 3. CURVE law, the "two release controls", sustain/RMS, look-ahead

### Takeaway
The 2008 page says the limiter's CURVE sets "Attack & Release 2 curves", which explains "two release controls": the limiter release is a two-part envelope where REL is the main release and the second release segment's curve is the one CURVE shapes; AHEAD/SUSTAIN is a hold-like window that delays release. CURVE was "steep slope" (1) to "low slope" (8) before 2014, renamed "tension" afterwards. No formula anywhere.

### Cited Findings
- L08 limiter: "CURVE (Attack & Release 2 curves)"; "This control sets both the Attack and Release 2 curves." The compressor tab in the same page says "Attack & Release curve" without the "2". [IL-old] — [L08](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)
- L08 to L13: CURVE range described as "curve 1 (steep slope) to 8 (low slope)"; from L14: "1 (immediate attack/release) to 8 (slow attack/release)", "tension". [IL-old] — L08; [L14](https://web.archive.org/web/20141009074701/http://www.image-line.com/support/FLHelp/html/plugins/Fruity%20Limiter.htm)
- L08 limiter REL: "There are two release controls, this is the main influence for the compression envelope release time." The compressor REL in L08 says the same; from Aug 2009 the compressor REL drops "two release controls", the limiter REL keeps it. [IL-old] — L08; L09a.
- L08 limiter AHEAD: "Look ahead sustain window", "a sustain function to prevent the compression envelope from releasing too early". Compressor AHEAD (L08): "an envelope sustain time", "no effect on the signal throughput delay". [IL-old] — L08.
- 2009-2014: AHEAD is "Limiter envelope sustain time (in ms)" / "Compressor envelope sustain time (in ms)", explicitly "not a 'look-ahead' function". [IL-old] — L09d, L14.
- 2018-now: compressor SUSTAIN = duration over which input "is averaged (RMS)"; limiter SUSTAIN = duration over which "input peaks are averaged (RMS)", 0-1000 ms. [IL-old] — L18.
- Limiter ATT (L08): "In summary, the Limiter delay = ATT time." [IL-old] — L08.
- L08 compressor ATT says the attack time "also sets the 'look-ahead' time for the limiter" and adds output delay "equal to the ATT time"; 2011-2014 compressor ATT still says it "is linked to a 'look-ahead' function"; 2018-now says "The ATT control for the compressor channel does not affect look-ahead". Contradictory across versions. [IL-old] — L08; [L13](https://web.archive.org/web/20130107040455/http://www.image-line.com/support/FLHelp/html/plugins/Fruity%20Limiter.htm); L18.
- Zero-latency recipe (all versions): set limiter attack to zero and use the compressor's attack instead. [IL-old] — L08.
- SOS 2008: envelope section has "attack and release times, with different slope types available for each", and "the limiter's look-ahead time can also be adjusted". [3P-review] — [SOS](https://www.soundonsound.com/reviews/image-line-fl-studio-8)

### Inferences
- [inf] Model consistent with all wording: limiter gain-reduction envelope = attack ramp over ATT (= look-ahead), then a hold/"sustain" stage of SUSTAIN ms during which release is suppressed (early text) or the detector is averaged (later text), then release with time REL. "Release 2" plausibly names the curved release segment after a first (instant or linear) segment; CURVE shapes attack and that segment. Two compatible implementations: (a) peak detector -> max-hold over SUSTAIN window -> attack/release smoother; (b) moving-RMS window of SUSTAIN length. The 2008 "look ahead sustain window" phrase favours (a), a sliding-window max (look-ahead-style min/max filter), while the 2018 text favours an averaging window. A sliding max of SUSTAIN length acts both as "sustain" and as "prevents releasing too early", so (a) fits every version; recommend (a) for the limiter, RMS window for the compressor.
- [inf] The 2008 claim that compressor ATT set the look-ahead was probably documentation error (the 2018 text is explicit), or there was a shared ATT parameter in FL 8 that was split later; Juicy should follow the current behaviour (only limiter ATT sets latency).
- [inf] The SOS phrase "different slope types for each" may mean the CURVE knob on each tab is independent (one per stage), not that attack and release have separate curves.

### Gaps
- No mathematical description of CURVE values 1-8, of how REL and the second release interact, or of the exact SUSTAIN algorithm, in any version.

## 4. Fruity Compressor: origin, built-in limiter, knee, Vintage, TCR

### Takeaway
The 2003 manual says Fruity Compressor is based on Ultrafunk's Sonitus:fx compressor (fx:compressor, Sonitus:fx R2). Third-party Sonitus documentation then supplies what IL never stated: the built-in peak limiter clamps output at 0 dBFS with about 1.5 ms look-ahead, Vintage ratio relaxes toward 1:1 above threshold, and Vintage-mode TCR lengthens release as the signal decays.

### Cited Findings
- "Fruity Compressor is an FL Studio exclusive plugin, based on fx:compressor, a part of Ultrafunk's Sonitus:fx R2" package. Credits: Ultrafunk (all versions). [IL-old] — [C03](https://web.archive.org/web/20030425165816/http://www.flstudio.com:80/help/html/plugins/Fruity%20Compressor.htm)
- C03 wording of knee: "the dB range above and below the threshold where the compression goes from 1:1 to the selected compression ratio"; values Hard 0, Medium 6, Vintage 7, Soft 15 dB. Unchanged later. [IL-old] — C03.
- C03 TCR: "/R types enable TCR (Transient Controlled Release)"; release "adjusted in relation to the current Release parameter setting"; Vintage "also affects the TCR parameter, utilizing a different release time adjustment method". [IL-old] — C03.
- C08 "When to use": individual tracks, vocals, kick/percussion and bass; for master use Multiband Compressor or Maximus. [IL-old] — [C08](https://web.archive.org/web/20081223010448/http://flstudio.image-line.com/help/html/plugins/Fruity%20Compressor.htm)
- Sonitus Compressor limiter: "clamps the output to 0dBFS" with "a 1.5ms look-ahead function"; at ratio 1:1 it becomes a limiter, "applying more limiting as you increase the amount of gain". Ratio goes down to 0.4:1 (expander), and the knee also shapes the expansion transition. [3P-review] — [SOS, Cakewalk: Sonitus Effects](https://www.soundonsound.com/techniques/cakewalk-sonitus-effects)
- Sonitus Compressor: limiter is a button; without it, output above 0 dB is clipped; enabling it adds about 1.5 ms delay; "The limiter can take effect even when you're not using compression". [3P-review] — [SOS, Dynamics Control In Sonar 4](https://www.soundonsound.com/techniques/dynamics-control-sonar-4)
- Sonitus Type "Norm" curve is "normally and linearly"; Vintage "starts out like a normal curve" then moves back toward 1:1 above threshold, letting transients punch. [3P-review] — same SOS Sonar 4 link.
- Sonitus TCR: in Vintage mode "the release time increases as the signal decays"; in normal mode TCR changes release to reduce pumping and breathing; TCR adjusts release "around the current release setting", e.g. a rapidly decaying input needs no long release. [3P-review] — [SOS Sonitus Effects](https://www.soundonsound.com/techniques/cakewalk-sonitus-effects); [SOS Sonar 4](https://www.soundonsound.com/techniques/dynamics-control-sonar-4)
- In Sonitus the knee is a continuous control (hard to "ultra-soft") and Normal/Vintage is a separate switch; Fruity Compressor reduces this to 8 presets (4 knees x TCR on/off), with Vintage as a knee+mode preset. [3P-blog for the Sonitus side] — [ProRec Sonitus:fx R3](https://prorec.com/sonitusfx-r3/); Fruity side [C03](https://web.archive.org/web/20030425165816/http://www.flstudio.com:80/help/html/plugins/Fruity%20Compressor.htm)
- Japanese review: Sonitus compressor output never exceeds 0 dB; light CPU; presets emulate Neve 33609 and UREI 1176. [3P-blog, page partly garbled] — [kuro.nengu.jp](https://kuro.nengu.jp/tools_sonituscomp.html)

### Inferences
- [inf] Fruity Compressor's "built-in peak limiting" and "Gain ... controls the amount of limiting" are the Sonitus limiter: a brick-wall at 0 dBFS after makeup Gain with ~1.5 ms look-ahead. Whether it is always on in the Fruity version (no Limiter button in the FL UI) is not stated, but the IL wording ("with built-in peak limiting", Gain controls limiting) implies it is always on; that also explains why the Fruity Compressor has a "Report latency" checkbox (latency ~1.5 ms ≈ 66 samples at 44.1 kHz). This directly answers the baseline gap "Compressor built-in limiting": use a fixed 0 dBFS look-ahead limiter of 1.5 ms, latency reported.
- [inf] Vintage/R: program-dependent release that grows as the signal decays (opto-like: fast initial recovery, slower tail). Non-Vintage /R: release shortened for fast-decaying (transient) material, kept at the set value for sustained material.

### Gaps
- No Sonitus or IL text gives the Vintage ratio-relaxation law (where it starts, how fast it returns to 1:1), the TCR algorithm, or whether Fruity Compressor's limiter can be turned off. The Sonitus:fx manual (Ultrafunk/Cakewalk) itself was not found online; Wayback has no indexed ultrafunk.com pages.

## 5. Saturation, safety, other Image-Line products

### Takeaway
Old docs add only qualitative saturation text and the saturation-algorithm credit; FL Studio Mobile's Limiter and Compressor are different, simpler designs and are not a source for the desktop Fruity Limiter.

### Cited Findings
- SAT (all versions): signals "reaching into the red region will be saturated"; turn left to lower the threshold; "Set by ear"; saturation bending "progressively increases as the input approaches the maximum (0 dB)". TIP: let input peak over the limit threshold then blend in "Soft-clipping" from the saturator. [IL-old] — [L08](https://web.archive.org/web/20081211033849/http://flstudio.image-line.com/help/html/plugins/Fruity%20Limiter.htm)
- SOS: "the Saturation control providing a pleasant warmth"; overpowering at extremes. [3P-review] — [SOS FL 8](https://www.soundonsound.com/reviews/image-line-fl-studio-8)
- FL Studio Mobile Limiter: only Threshold, Release Time, Output Gain. [IL-old] — [Mobile Limiter](https://web.archive.org/web/20180530002902/https://www.image-line.com/support/flstudio_online_manual/html/plugins/FL%20Studio%20Mobile_Module_Limiter.htm)
- FL Studio Mobile Compressor: Threshold, Ratio, Attack, Hold, Release, Level, with automatic gain compensation as threshold drops. [IL-old] — [Mobile Compressor](https://web.archive.org/web/20180530002902/https://www.image-line.com/support/flstudio_online_manual/html/plugins/FL%20Studio%20Mobile_Module_Compressor.htm)
- Related desktop plugins named in the manual: Maximus (multiband) and Soundgoodizer (since L08/L11). [IL-old] — L18.

### Inferences
- [inf] The saturation is a soft clipper whose knee/threshold is set by SAT and whose ceiling is 0 dBFS ("as the input approaches the maximum (0 dB)"); i.e. curve bends from the SAT threshold up to 0 dB full scale. This fits the baseline recommendation (tanh-style from SAT threshold), adding that the asymptote is 0 dBFS.
- [inf] Mobile modules share nothing documentable with the desktop limiter (different controls), so they should not be used as evidence.

### Gaps
- No old doc gives the saturation curve, range of SAT, oversampling, or the 0.2 dB safety mechanism beyond the one sentence. FL Studio Groove / other IL products: no documentation of the same limiter found.
