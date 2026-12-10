# LADSPA port inventory (swh, cmt, caps, tap)

Revision 2 (2026-12-10): scope widened. Plugins that do the job in a relatively different way are ported as they are (DISTINCT), plugins that overlap an existing unit are ported with an addition (TWIST), and only plugins that would merely duplicate an existing unit stay out (SAME). Generated from `legado/plugins/LadspaEffect/{swh,cmt,caps,tap}` and the libraries in `build/plugins/ladspa`. The Calf set (46 plugins in veal.so) is already native and excluded.

Classes: NEW (a function the program lacks), DISTINCT (overlaps in function but works differently: port as is), TWIST (port with an addition that makes it a different tool, the original algorithm stays the core that the A/B proves), SAME (not worth porting), BLOCK (building block / control utility / debug / ambisonic / raw delay line / oscillator / noise), INSTR (instrument or generator).

## Summary

- Plugins inventoried: 234 (swh 112, cmt 64, caps 39, tap 19).
- NEW 52, DISTINCT 39, TWIST 54, SAME 8, BLOCK 73, INSTR 8. Portable effects: 145 plugins in 36 units; revision 1 had 91 DUP and 83 BLOCK: 83 of the DUP are now DISTINCT or TWIST, 8 SAME; the BLOCK recheck moved 10 plugins into units (comb and allpass lines into the Resonator, AM into the Modulator Family, bode CV into the Bode Shifter, Aliasing into Vinyl and Lo-Fi).
- Nothing needs MIDI. Special needs: sidechain keys (SC2, SC3, and the Gate/Dynamics strip), second audio input (Modulator Family, Vocoder 16), latency (several, flagged by the host), transport tempo (Scape, and every TWIST that adds tempo sync).
- Ambisonic encoders/decoders, raw delay lines, trackers, oscillators, noise, identity/null/debug stay BLOCK. Hilbert, comb splitter, sifter, rate shifter, modulatable delay, sledgehammer, mixer/split/xfade stay BLOCK after the recheck (no mixing use, or building blocks of units above).

Existing units checked against (Beta): effects crate (amplifier, bass booster, bitcrush, chorus, compressor, crossover EQ, de-esser, delay, dispersion, dual filter, dynamics processor, EQ, exciter, flanger, frequency shifter, graphic EQ, granular pitch shifter, lomm, multitap echo, noise gate, peak limiter, phaser, plate reverb, reverb SC, slew distortion, spring reverb, stereo enhancer, stereo matrix, tape echo, tremolo, wave shaper, analyzers), the 46 Calf units, the analog classics, the 97 Guitarix units, ampandir and Amplifikation.

## swh (Steve Harris): 112 plugins

NEW 28, DISTINCT 24, TWIST 29, SAME 5, BLOCK 24, INSTR 2

| Library | Label | Name | In/Out | Ctrl | Lat | Class | Unit | Note |
|---|---|---|---|---|---|---|---|---|
| alias_1407.so | alias | Aliasing | 1/1 | 1 |  | TWIST | N09 Vinyl and Lo-Fi | aliasing level: folded in as an aliasing-noise degradation mode |
| allpass_1895.so | allpass_c | Allpass delay line, cubic spline interpolation | 1/1 | 3 |  | TWIST | N35 Comb and Allpass Resonator | allpass line mode (phase smear) |
| allpass_1895.so | allpass_l | Allpass delay line, linear interpolation | 1/1 | 3 |  | TWIST | N35 Comb and Allpass Resonator | allpass linear |
| allpass_1895.so | allpass_n | Allpass delay line, noninterpolating | 1/1 | 3 |  | TWIST | N35 Comb and Allpass Resonator | allpass non-interp. |
| am_pitchshift_1433.so | amPitchshift | AM pitchshifter | 1/1 | 4 | yes | DISTINCT | N28 Pitch Shifter Family | AM-based shift: lo-fi metallic, not a true pitch shift |
| amp_1181.so | amp | Simple amplifier | 1/1 | 1 |  | SAME | - | a gain knob; Amplifier does exactly this and a twist would only be a duplicate |
| analogue_osc_1416.so | analogueOsc | Analogue Oscillator | 0/1 | 4 |  | BLOCK | - | oscillator |
| bandpass_a_iir_1893.so | bandpass_a_iir | Glame Bandpass Analog Filter | 1/1 | 2 |  | DISTINCT | N20 Filter Bank | analogue-prototype band-pass, different phase and skirt shape |
| bandpass_iir_1892.so | bandpass_iir | Glame Bandpass Filter | 1/1 | 3 |  | TWIST | N20 Filter Bank | band-pass with bandwidth; same twist |
| bode_shifter_1431.so | bodeShifter | Bode frequency shifter | 1/2 | 1 | yes | TWIST | N29 Bode Shifter | shifter with up and down outputs; add feedback to make a barberpole |
| bode_shifter_cv_1432.so | bodeShifterCV | Bode frequency shifter (CV) | 2/3 | 3 | yes | TWIST | N29 Bode Shifter | CV input becomes the unit LFO/envelope |
| butterworth_1902.so | butthigh_iir | GLAME Butterworth Highpass | 1/1 | 2 |  | DISTINCT | N20 Filter Bank | Butterworth high-pass |
| butterworth_1902.so | buttlow_iir | GLAME Butterworth Lowpass | 1/1 | 2 |  | DISTINCT | N20 Filter Bank | Butterworth: maximally flat passband, exact slope law |
| butterworth_1902.so | bwxover_iir | Glame Butterworth X-over Filter | 1/2 | 2 |  | DISTINCT | N20 Filter Bank | Butterworth crossover with two outputs (low/high); distinct from Calf X-Over: single split, flat sum |
| chebstortion_1430.so | chebstortion | Chebyshev distortion | 1/1 | 1 |  | NEW | N10 Harmonic Generator |  |
| comb_1190.so | comb | Comb Filter | 1/1 | 2 |  | TWIST | N35 Comb and Allpass Resonator | comb filter tuned in Hz/note with resonance |
| comb_1887.so | comb_c | Comb delay line, cubic spline interpolation | 1/1 | 3 |  | TWIST | N35 Comb and Allpass Resonator | cubic-interpolated comb line as the smooth mode |
| comb_1887.so | comb_l | Comb delay line, linear interpolation | 1/1 | 3 |  | TWIST | N35 Comb and Allpass Resonator | linear mode |
| comb_1887.so | comb_n | Comb delay line, noninterpolating | 1/1 | 3 |  | TWIST | N35 Comb and Allpass Resonator | non-interp. mode |
| comb_splitter_1411.so | combSplitter | Comb Splitter | 1/2 | 1 |  | BLOCK | - | comb-filter two-way splitter; novelty, no mixing use |
| const_1909.so | const | Constant Signal Generator | 1/1 | 1 |  | BLOCK | - | constant signal |
| crossover_dist_1404.so | crossoverDist | Crossover distortion | 1/1 | 2 |  | NEW | N13 Wave Folder and Fracture |  |
| dc_remove_1207.so | dcRemove | DC Offset Remover | 1/1 | 0 |  | NEW | N06 Restoration: Declip and DC |  |
| debug_1184.so | debug | Debug Plugin | 1/1 | 2 |  | BLOCK | - | debug |
| decay_1886.so | decay | Exponential signal decay | 1/1 | 1 |  | BLOCK | - | exponential decay, control/utility |
| decimator_1202.so | decimator | Decimator | 1/1 | 2 |  | TWIST | N09 Vinyl and Lo-Fi | sample-rate/bit reducer; twist: tempo-locked rate and a lo-fi mix. Different from Bitcrush: sample-hold decimator with its own aliasing law |
| declip_1195.so | declip | Declipper | 1/1 | 0 |  | NEW | N06 Restoration: Declip and DC |  |
| delay_1898.so | delay_c | Simple delay line, cubic spline interpolation | 1/1 | 2 |  | BLOCK | - | raw delay line |
| delay_1898.so | delay_l | Simple delay line, linear interpolation | 1/1 | 2 |  | BLOCK | - | raw delay line |
| delay_1898.so | delay_n | Simple delay line, noninterpolating | 1/1 | 2 |  | BLOCK | - | raw delay line |
| delayorama_1402.so | delayorama | Delayorama | 1/1 | 11 |  | NEW | N12 Scatter Delay |  |
| diode_1185.so | diode | Diode Processor | 1/1 | 1 |  | NEW | N13 Wave Folder and Fracture |  |
| divider_1186.so | divider | Audio Divider (Suboctave Generator) | 1/1 | 1 |  | NEW | N16 Sub-Octave Divider |  |
| dj_eq_1901.so | dj_eq | DJ EQ | 2/2 | 3 | yes | NEW | N01 Isolator |  |
| dj_eq_1901.so | dj_eq_mono | DJ EQ (mono) | 1/1 | 3 | yes | NEW | N01 Isolator |  |
| dj_flanger_1438.so | djFlanger | DJ flanger | 1/1 | 4 |  | TWIST | N24 Flanger Family | DJ-oriented flanger: twist: tempo-sync and a kill-switch crossfader |
| dyson_compress_1403.so | dysonCompress | Dyson compressor | 1/1 | 4 |  | NEW | N03 SC Series Dynamics |  |
| fad_delay_1192.so | fadDelay | Fractionally Addressed Delay Line | 1/1 | 2 |  | BLOCK | - | raw delay line |
| fast_lookahead_limiter_1913.so | fastLookaheadLimiter | Fast Lookahead limiter | 2/2 | 3 | yes | DISTINCT | N21 Limiter and Maximiser Family | lookahead stereo-linked, attack time and limit in dB |
| flanger_1191.so | flanger | Flanger | 1/1 | 4 |  | TWIST | N24 Flanger Family | classic flanger law; twist: tempo-synced LFO and through-zero switch |
| fm_osc_1415.so | fmOsc | FM Oscillator | 1/1 | 1 |  | BLOCK | - | FM oscillator driven by its input (control-style) |
| foldover_1213.so | foldover | Foldover distortion | 1/1 | 2 |  | NEW | N13 Wave Folder and Fracture |  |
| foverdrive_1196.so | foverdrive | Fast overdrive | 1/1 | 1 |  | NEW | N05 Valve Warmth |  |
| freq_tracker_1418.so | freqTracker | Frequency tracker | 1/1 | 1 |  | BLOCK | - | frequency tracker, control-like output |
| gate_1410.so | gate | Gate | 1/1 | 8 |  | SAME | - | older version of swh gate_1921 (same controls); port only the 1921 one |
| gate_1921.so | gate | Gate | 1/1 | 8 |  | DISTINCT | N22 Gate and Dynamics Strip | key LF/HF filters, hold, range, key-listen: more than the existing gates |
| gate_1921.so | stereo_gate | Stereo Gate | 2/2 | 8 |  | DISTINCT | N22 Gate and Dynamics Strip | stereo-linked version, folded in as channel count |
| giant_flange_1437.so | giantFlange | Giant flange | 1/1 | 7 |  | DISTINCT | N24 Flanger Family | two delays and two LFOs, range up to ~10 s (the existing flanger tops out in ms) |
| gong_1424.so | gong | Gong model | 1/1 | 27 |  | INSTR | - | physical-model gong, excited by its input (27 controls) |
| gong_beater_1439.so | gongBeater | Gong beater | 1/1 | 3 |  | INSTR | - | exciter for the gong model |
| gsm_1215.so | gsm | GSM simulator | 1/1 | 3 | yes | NEW | N09 Vinyl and Lo-Fi |  |
| gverb_1216.so | gverb | GVerb | 1/2 | 7 |  | NEW | N04 Room Reverbs |  |
| hard_limiter_1413.so | hardLimiter | Hard Limiter | 1/1 | 3 |  | TWIST | N21 Limiter and Maximiser Family | hard limiter: add ceiling/true-peak and auto-release |
| harmonic_gen_1220.so | harmonicGen | Harmonic generator | 1/1 | 10 |  | NEW | N10 Harmonic Generator |  |
| hermes_filter_1200.so | hermesFilter | Hermes Filter | 1/1 | 52 |  | NEW | N11 Modulated Filter Lab |  |
| highpass_iir_1890.so | highpass_iir | Glame Highpass Filter | 1/1 | 2 |  | TWIST | N20 Filter Bank | Glame IIR high-pass, same twist |
| hilbert_1440.so | hilbert | Hilbert transformer | 1/2 | 0 | yes | BLOCK | - | Hilbert transformer (quadrature pair), building block of shifters |
| imp_1199.so | imp | Impulse convolver | 1/1 | 3 | yes | SAME | - | impulse convolver equal to the ampandir/Guitarix IR loader |
| impulse_1885.so | impulse_fc | Nonbandlimited single-sample impulses (Frequency: Control) | 0/1 | 1 |  | BLOCK | - | impulse generator |
| inv_1429.so | inv | Inverter | 1/1 | 0 |  | SAME | - | polarity flip, already a switch in Calf Stereo Tools |
| karaoke_1409.so | karaoke | Karaoke | 2/2 | 1 |  | TWIST | N30 Stereo Image Tools | vocal remover; twist: keep bass and kick centre, remove only above a frequency |
| latency_1914.so | artificialLatency | Artificial latency | 1/1 | 1 | yes | SAME | - | Calf Compensation Delay does the same, in ms and samples |
| lcr_delay_1436.so | lcrDelay | L/C/R Delay | 2/2 | 11 |  | NEW | N08 Stereo Delay Lab |  |
| lowpass_iir_1891.so | lowpass_iir | Glame Lowpass Filter | 1/1 | 2 |  | TWIST | N20 Filter Bank | Glame IIR low-pass with a stages (slope) control; add the shared sweep LFO/envelope |
| ls_filter_1908.so | lsFilter | LS Filter | 1/1 | 3 |  | TWIST | N18 Parametric EQ Family | shelf: add a Tilt control and a high/low pair in one box, the classic console shelf pair, with a switch for the shelf turnover family |
| matrix_ms_st_1421.so | matrixMSSt | Matrix: MS to Stereo | 2/2 | 1 |  | TWIST | N30 Stereo Image Tools | M/S decode with M and S gain and solo |
| matrix_spatialiser_1422.so | matrixSpatialiser | Matrix Spatialiser | 2/2 | 1 |  | DISTINCT | N30 Stereo Image Tools | widening by matrix, no delay |
| matrix_st_ms_1420.so | matrixStMS | Matrix: Stereo to MS | 2/2 | 0 |  | TWIST | N30 Stereo Image Tools | M/S encode |
| mbeq_1197.so | mbeq | Multiband EQ | 1/1 | 15 | yes | DISTINCT | N19 Graphic EQ Family | 15 bands (50 Hz shelf to 20 kHz), wide gain range -70..+30 dB, different centres and law from our graphic |
| mod_delay_1419.so | modDelay | Modulatable delay | 2/1 | 1 |  | BLOCK | - | delay with audio-rate time input, building block |
| multivoice_chorus_1201.so | multivoiceChorus | Multivoice Chorus | 1/1 | 6 |  | DISTINCT | N23 Chorus Family | N voices with detune/phase spread, thickening instead of swirl |
| notch_iir_1894.so | notch_iir | Mag's Notch Filter | 1/1 | 3 |  | TWIST | N20 Filter Bank | notch with width; twist: tempo-swept notch |
| phasers_1217.so | autoPhaser | Auto phaser | 1/1 | 5 |  | DISTINCT | N25 Phase Lab | sweep driven by the input envelope, not an LFO |
| phasers_1217.so | fourByFourPole | 4 x 4 pole allpass | 1/1 | 8 |  | DISTINCT | N25 Phase Lab | 4 groups of 4 allpass poles each with their own frequency/spread (8 controls) |
| phasers_1217.so | lfoPhaser | LFO Phaser | 1/1 | 4 |  | TWIST | N25 Phase Lab | LFO phaser; twist: tempo-synced, stereo offset |
| pitch_scale_1193.so | pitchScale | Pitch Scaler | 1/1 | 1 | yes | TWIST | N28 Pitch Shifter Family | time-domain scaler: second voice and interval |
| pitch_scale_1194.so | pitchScaleHQ | Higher Quality Pitch Scaler | 1/1 | 1 | yes | DISTINCT | N28 Pitch Shifter Family | HQ scaler with a different sound from the FFT Detune |
| plate_1423.so | plate | Plate reverb | 1/2 | 3 |  | DISTINCT | N27 Plate and Freeverb Family | Steve Harris plate: small, hard Schroeder plate, different tail |
| pointer_cast_1910.so | pointerCastDistortion | Pointer cast distortion | 1/1 | 2 |  | NEW | N13 Wave Folder and Fracture |  |
| rate_shifter_1417.so | rateShifter | Rate shifter | 1/1 | 1 |  | BLOCK | - | resampling rate shifter, building block |
| retro_flange_1208.so | retroFlange | Retro Flanger | 1/1 | 2 |  | DISTINCT | N24 Flanger Family | 2-knob vintage flanger |
| revdelay_1605.so | revdelay | Reverse Delay (5s max) | 1/1 | 5 |  | TWIST | N26 Echo Family | reverse delay with feedback; twist: tempo-synced length and ducking |
| ringmod_1188.so | ringmod_1i1o1l | Ringmod with LFO | 1/1 | 6 |  | DISTINCT | N32 Modulator Family | built-in multi-wave LFO carrier, five waveforms |
| ringmod_1188.so | ringmod_2i1o | Ringmod with two inputs | 2/1 | 1 |  | DISTINCT | N32 Modulator Family | external carrier |
| satan_maximiser_1408.so | satanMaximiser | Barry's Satan Maximiser | 1/1 | 2 |  | DISTINCT | N21 Limiter and Maximiser Family | maximiser: envelope-shaped saturation for loudness, aggressive character |
| sc1_1425.so | sc1 | SC1 | 1/1 | 6 |  | NEW | N03 SC Series Dynamics |  |
| sc2_1426.so | sc2 | SC2 | 2/1 | 6 |  | NEW | N03 SC Series Dynamics |  |
| sc3_1427.so | sc3 | SC3 | 3/2 | 7 |  | NEW | N03 SC Series Dynamics |  |
| sc4_1882.so | sc4 | SC4 | 2/2 | 7 |  | NEW | N03 SC Series Dynamics |  |
| sc4m_1916.so | sc4m | SC4 mono | 1/1 | 7 |  | NEW | N03 SC Series Dynamics |  |
| se4_1883.so | se4 | SE4 | 2/2 | 7 |  | NEW | N03 SC Series Dynamics |  |
| shaper_1187.so | shaper | Wave shaper | 1/1 | 1 |  | TWIST | N13 Wave Folder and Fracture | shaper with selectable curve family; twist: curve morph and oversampling |
| sifter_1210.so | sifter | Signal sifter | 1/1 | 1 |  | BLOCK | - | sample sorter, novelty |
| sin_cos_1881.so | sinCos | Sine + cosine oscillator | 0/2 | 2 |  | BLOCK | - | quadrature oscillator |
| single_para_1203.so | singlePara | Single band parametric | 1/1 | 3 |  | TWIST | N18 Parametric EQ Family | swept single peak: add a tilt/shelf partner and an M/S switch so it is a surgical mid/side notcher, not another Peak EQ |
| sinus_wavewrapper_1198.so | sinusWavewrapper | Sinus wavewrapper | 1/1 | 1 |  | NEW | N13 Wave Folder and Fracture |  |
| smooth_decimate_1414.so | smoothDecimate | Smooth Decimator | 1/1 | 2 |  | DISTINCT | N09 Vinyl and Lo-Fi | decimator with a smoothing low-pass before and after, softer than hard crush |
| split_1406.so | split | Mono to Stereo splitter | 1/2 | 0 |  | BLOCK | - | mono-to-stereo duplicator (routing) |
| step_muxer_1212.so | stepMuxer | Step Demuxer | 9/1 | 1 |  | BLOCK | - | 9-way step demultiplexer (control-driven routing) |
| surround_encoder_1401.so | surroundEncoder | Surround matrix encoder | 4/2 | 0 |  | BLOCK | - | surround matrix encoder |
| svf_1214.so | svf | State Variable Filter | 1/1 | 4 |  | TWIST | N20 Filter Bank | state-variable (LP/BP/HP/notch, Q) with sweep and an extra drive stage in the loop |
| tape_delay_1211.so | tapeDelay | Tape Delay Simulation | 1/1 | 10 |  | DISTINCT | N26 Echo Family | four free tap positions plus saturation and drift; not the RE-201 head table |
| transient_1206.so | transient | Transient mangler | 1/1 | 2 |  | TWIST | N36 Detail Dynamics | attack/sustain; twist: 3-band split |
| triple_para_1204.so | triplePara | Triple band parametric with shelves | 1/1 | 15 |  | DISTINCT | N18 Parametric EQ Family | 3 fully parametric bands plus low and high shelves in one filter chain with its own gain/freq/bandwidth law; different layout from the 5/8/12-band EQs |
| valve_1209.so | valve | Valve saturation | 1/1 | 2 |  | NEW | N05 Valve Warmth |  |
| valve_rect_1405.so | valveRect | Valve rectifier | 1/1 | 2 |  | NEW | N05 Valve Warmth |  |
| vocoder_1337.so | vocoder | Vocoder | 2/2 | 18 |  | DISTINCT | N33 Vocoder 16 | fixed 16 bands with per-band levels; distinct from the Calf Vocoder |
| vynil_1905.so | vynil | VyNil (Vinyl Effect) | 2/2 | 5 |  | NEW | N09 Vinyl and Lo-Fi |  |
| wave_terrain_1412.so | waveTerrain | Wave Terrain Oscillator | 2/1 | 0 |  | BLOCK | - | wave-terrain oscillator |
| xfade_1915.so | xfade | Crossfade | 4/2 | 1 |  | BLOCK | - | crossfade, routing utility |
| xfade_1915.so | xfade4 | Crossfade (4 outs) | 4/4 | 1 |  | BLOCK | - | crossfade, 4 outputs, routing utility |
| zm1_1428.so | zm1 | z-1 | 1/1 | 0 |  | BLOCK | - | one-sample delay |

## cmt (Computer Music Toolkit): 64 plugins

NEW 5, DISTINCT 0, TWIST 12, SAME 2, BLOCK 41, INSTR 4

| Library | Label | Name | In/Out | Ctrl | Lat | Class | Unit | Note |
|---|---|---|---|---|---|---|---|---|
| cmt.so | am | Amplitude Modulator | 2/1 | 0 |  | TWIST | N32 Modulator Family | AM: add a carrier offset and a wet mix |
| cmt.so | amp_mono | Amplifier (Mono) | 1/1 | 1 |  | SAME | - | same: a gain knob |
| cmt.so | amp_stereo | Amplifier (Stereo) | 2/2 | 1 |  | SAME | - | same: a gain knob |
| cmt.so | analogue | Analogue Voice | 0/1 | 28 |  | INSTR | - | analogue-style monophonic voice (28 controls), needs a note/gate driver |
| cmt.so | bf2cube | Ambisonic Decoder (B-Format to Cube) | 4/8 | 0 |  | BLOCK | - | ambisonic decoder, 8 outputs |
| cmt.so | bf2quad | Ambisonic Decoder (B-Format to Quad) | 4/4 | 0 |  | BLOCK | - | ambisonic decoder, 4 outputs |
| cmt.so | bf2stereo | Ambisonic Decoder (B-Format to Stereo) | 4/2 | 0 |  | BLOCK | - | ambisonic decoder to stereo (only useful with the encoder, no surround workflow in the program) |
| cmt.so | bf_rotate_z | Ambisonic Rotation (B-Format, Horizontal) | 4/4 | 1 |  | BLOCK | - | ambisonic rotation |
| cmt.so | canyon_delay | Canyon Delay | 2/2 | 5 |  | NEW | N08 Stereo Delay Lab |  |
| cmt.so | compress_peak | Simple Compressor (Peak Envelope Tracking) | 1/1 | 4 |  | TWIST | N22 Gate and Dynamics Strip | Richard Furse envelope compressor, peak tracking; peak/RMS switch |
| cmt.so | compress_rms | Simple Compressor (RMS Envelope Tracking) | 1/1 | 4 |  | TWIST | N22 Gate and Dynamics Strip | same, RMS tracking |
| cmt.so | delay_0.01s | Echo Delay Line (Maximum Delay 0.01s) | 1/1 | 2 |  | BLOCK | - | raw delay line |
| cmt.so | delay_0.1s | Echo Delay Line (Maximum Delay 0.1s) | 1/1 | 2 |  | BLOCK | - | raw delay line |
| cmt.so | delay_1s | Echo Delay Line (Maximum Delay 1s) | 1/1 | 2 |  | BLOCK | - | raw delay line |
| cmt.so | delay_5s | Echo Delay Line (Maximum Delay 5s) | 1/1 | 2 |  | BLOCK | - | raw delay line |
| cmt.so | delay_60s | Echo Delay Line (Maximum Delay 60s) | 1/1 | 2 |  | BLOCK | - | raw delay line |
| cmt.so | disintegrator | Disintegrator | 1/1 | 2 |  | NEW | N13 Wave Folder and Fracture |  |
| cmt.so | encode_bformat | Ambisonic Encoder (B-Format) | 1/4 | 3 |  | BLOCK | - | ambisonic encoder |
| cmt.so | encode_fmh | Ambisonic Encoder (FMH-Format) | 1/9 | 3 |  | BLOCK | - | ambisonic encoder (2nd order) |
| cmt.so | expand_peak | Simple Expander (Peak Envelope Tracking) | 1/1 | 4 |  | TWIST | N22 Gate and Dynamics Strip | downward expander; sidechain and duck |
| cmt.so | expand_rms | Simple Expander (RMS Envelope Tracking) | 1/1 | 4 |  | TWIST | N22 Gate and Dynamics Strip | downward expander RMS |
| cmt.so | fbdelay_0.01s | Feedback Delay Line (Maximum Delay 0.01s) | 1/1 | 3 |  | BLOCK | - | raw feedback delay line |
| cmt.so | fbdelay_0.1s | Feedback Delay Line (Maximum Delay 0.1s) | 1/1 | 3 |  | BLOCK | - | raw feedback delay line |
| cmt.so | fbdelay_1s | Feedback Delay Line (Maximum Delay 1s) | 1/1 | 3 |  | BLOCK | - | raw feedback delay line |
| cmt.so | fbdelay_5s | Feedback Delay Line (Maximum Delay 5s) | 1/1 | 3 |  | BLOCK | - | raw feedback delay line |
| cmt.so | fbdelay_60s | Feedback Delay Line (Maximum Delay 60s) | 1/1 | 3 |  | BLOCK | - | raw feedback delay line |
| cmt.so | fmh2bf | FMH-Format to B-Format (Discards RSTUV Channels) | 9/4 | 0 |  | BLOCK | - | ambisonic format converter |
| cmt.so | fmh2oct | Ambisonic Decoder (FMH-Format to Octagon) | 9/8 | 0 |  | BLOCK | - | ambisonic decoder, 8 outputs |
| cmt.so | fmh_rotate_z | Ambisonic Rotation (FMH-Format, Horizontal) | 9/9 | 1 |  | BLOCK | - | ambisonic rotation |
| cmt.so | freeverb3 | Freeverb (Version 3) | 2/2 | 6 |  | TWIST | N27 Plate and Freeverb Family | Freeverb v3 stereo; same algorithm as Guitarix Freeverb, so add freeze, pre-delay and width |
| cmt.so | grain_scatter | Granular Scatter Processor | 1/1 | 4 |  | NEW | N12 Scatter Delay |  |
| cmt.so | hard_gate | Hard Gate | 1/1 | 1 |  | TWIST | N22 Gate and Dynamics Strip | instant gate; twist: sidechain and duck |
| cmt.so | hpf | High Pass Filter (One Pole) | 1/1 | 1 |  | TWIST | N20 Filter Bank | one-pole 6 dB/oct high-pass: gentle tilt filter mode |
| cmt.so | identity_audio | Identity (Audio) | 1/1 | 0 |  | BLOCK | - | identity/test plugin |
| cmt.so | identity_control | Identity (Control) | 0/0 | 1 |  | BLOCK | - | identity/test plugin (control) |
| cmt.so | limit_peak | Simple Limiter (Peak Envelope Tracking) | 1/1 | 3 |  | TWIST | N22 Gate and Dynamics Strip | limiter on the same envelope trackers |
| cmt.so | limit_rms | Simple Limiter (RMS Envelope Tracking) | 1/1 | 3 |  | TWIST | N22 Gate and Dynamics Strip | limiter RMS |
| cmt.so | lofi | Lo Fi | 2/2 | 3 |  | NEW | N09 Vinyl and Lo-Fi |  |
| cmt.so | logistic | Logistic Map Control Generator | 0/1 | 2 |  | BLOCK | - | chaotic control-signal generator |
| cmt.so | lpf | Low Pass Filter (One Pole) | 1/1 | 1 |  | TWIST | N20 Filter Bank | one-pole 6 dB/oct low-pass: gentle tilt filter mode |
| cmt.so | mixer | Mixer (Stereo to Mono) | 2/1 | 0 |  | BLOCK | - | stereo-to-mono sum (Stereo Matrix covers it) |
| cmt.so | noise_source_white | Noise Source (White) | 0/1 | 1 |  | BLOCK | - | noise source |
| cmt.so | null_ai | Null (Audio Input) | 1/0 | 0 |  | BLOCK | - | null/debug |
| cmt.so | null_ao | Null (Audio Output) | 0/1 | 0 |  | BLOCK | - | null/debug |
| cmt.so | null_ci | Null (Control Input) | 0/0 | 1 |  | BLOCK | - | null/debug |
| cmt.so | null_co | Null (Control Output) | 0/0 | 0 |  | BLOCK | - | null/debug |
| cmt.so | organ | Organ | 0/1 | 20 |  | INSTR | - | additive/drawbar-style organ (20 controls) |
| cmt.so | peak | Peak Monitor | 1/0 | 0 |  | BLOCK | - | peak monitor, control output only |
| cmt.so | phasemod | Phase Modulated Voice | 0/1 | 45 |  | INSTR | - | phase-modulation (DX-style) voice, 45 controls |
| cmt.so | pink_full_frequency | Pink Noise (full frequency range) | 0/1 | 0 |  | BLOCK | - | noise source |
| cmt.so | pink_interpolated_audio | Pink Noise (Interpolated) | 0/1 | 1 |  | BLOCK | - | noise source |
| cmt.so | pink_sh | Pink Noise (sample and hold) | 0/1 | 1 |  | BLOCK | - | noise source (sample and hold) |
| cmt.so | sine_faaa | Sine Oscillator (Freq:audio, Amp:audio) | 2/1 | 0 |  | BLOCK | - | oscillator |
| cmt.so | sine_faac | Sine Oscillator (Freq:audio, Amp:control) | 1/1 | 1 |  | BLOCK | - | oscillator |
| cmt.so | sine_fcaa | Sine Oscillator (Freq:control, Amp:audio) | 1/1 | 1 |  | BLOCK | - | oscillator |
| cmt.so | sine_fcac | Sine Oscillator (Freq:control, Amp:control) | 0/1 | 2 |  | BLOCK | - | oscillator |
| cmt.so | sledgehammer | Dynamic Sledgehammer | 2/1 | 3 |  | BLOCK | - | odd dynamic modulator between two audio inputs (carrier/modulator); not a mixing tool |
| cmt.so | syndrum | Syn Drum | 0/1 | 5 |  | INSTR | - | synthetic drum voice (triggered) |
| cmt.so | track_max_peak | Envelope Tracker (Maximum Peak) | 1/0 | 1 |  | BLOCK | - | envelope tracker, control output |
| cmt.so | track_max_rms | Envelope Tracker (Maximum RMS) | 1/0 | 1 |  | BLOCK | - | envelope tracker, control output |
| cmt.so | track_peak | Envelope Tracker (Peak) | 1/0 | 1 |  | BLOCK | - | envelope tracker, control output |
| cmt.so | track_rms | Envelope Tracker (RMS) | 1/0 | 1 |  | BLOCK | - | envelope tracker, control output |
| cmt.so | vcf303 | VCF 303 | 1/1 | 5 |  | NEW | N11 Modulated Filter Lab |  |
| cmt.so | wshape_sine | Wave Shaper (Sine-Based) | 1/1 | 1 |  | TWIST | N13 Wave Folder and Fracture | sine wave shaper; twist: fold count |

## caps (C* Audio Plugin Suite): 39 plugins

NEW 11, DISTINCT 9, TWIST 9, SAME 1, BLOCK 7, INSTR 2

| Library | Label | Name | In/Out | Ctrl | Lat | Class | Unit | Note |
|---|---|---|---|---|---|---|---|---|
| caps.so | AmpIII | C* AmpIII - Tube amp | 1/1 | 3 | yes | NEW | N17 CAPS Guitar Rig |  |
| caps.so | AmpIV | C* AmpIV - Tube amp + tone controls | 1/1 | 7 | yes | NEW | N17 CAPS Guitar Rig |  |
| caps.so | AmpV | C* AmpV - Tube amp | 1/1 | 5 | yes | NEW | N17 CAPS Guitar Rig |  |
| caps.so | AmpVTS | C* AmpVTS - Tube amp + Tone stack | 1/1 | 7 | yes | NEW | N17 CAPS Guitar Rig |  |
| caps.so | AutoWah | C* AutoWah - Resonant envelope-following filter | 1/1 | 3 |  | TWIST | N11 Modulated Filter Lab | envelope-following resonant filter; twist: tempo-synced LFO option and up/down direction |
| caps.so | CEO | C* CEO - Chief Executive Oscillator | 0/1 | 3 |  | BLOCK | - | oscillator (sine/click metronome-style generator) |
| caps.so | CabinetI | C* CabinetI - Loudspeaker cabinet emulation | 1/1 | 2 |  | DISTINCT | N17 CAPS Guitar Rig | loudspeaker model by IIR filter bank, not an impulse response |
| caps.so | CabinetII | C* CabinetII - Refined loudspeaker cabinet emulation | 1/1 | 2 |  | DISTINCT | N17 CAPS Guitar Rig | refined cabinet model |
| caps.so | ChorusI | C* ChorusI - Mono chorus/flanger | 1/1 | 6 |  | DISTINCT | N23 Chorus Family | mono chorus/flanger, tuned for fast feedback |
| caps.so | ChorusII | C* ChorusII - Mono chorus/flanger modulated by a fractal | 1/1 | 6 |  | DISTINCT | N23 Chorus Family | LFO is a Roessler-like fractal: non-periodic, natural drift |
| caps.so | Click | C* Click - Metronome | 0/1 | 3 |  | BLOCK | - | metronome click generator (the program has its own metronome) |
| caps.so | Clip | C* Clip - Hard clipper, 8x oversampled | 1/1 | 1 | yes | TWIST | N13 Wave Folder and Fracture | hard clipper 8x oversampled; twist: soft-knee clip curve and ceiling in dB |
| caps.so | Compress | C* Compress - Mono compressor | 1/1 | 6 |  | TWIST | N22 Gate and Dynamics Strip | CAPS mono compressor (saturation-style soft knee); twist: sidechain filter and parallel mix |
| caps.so | Dirac | C* Dirac - One-sample impulse generator | 0/1 | 3 |  | BLOCK | - | impulse generator (test signal) |
| caps.so | Eq | C* Eq - 10-band equalizer | 1/1 | 10 |  | TWIST | N19 Graphic EQ Family | 10-band CAPS design (analogue-modelled Q): add per-band solo and an M/S mode, a graphic you can use on the sides only |
| caps.so | Eq2x2 | C* Eq2x2 - stereo 10-band equalizer | 2/2 | 10 |  | TWIST | N19 Graphic EQ Family | stereo CAPS Eq: same, merged as the stereo channel count of the unit |
| caps.so | HRTF | C* HRTF - Head-related transfer function at elevation 0 | 1/2 | 1 |  | NEW | N15 Binaural Pan |  |
| caps.so | JVRev | C* JVRev - Stanford-style reverb from STK | 1/2 | 2 |  | NEW | N04 Room Reverbs |  |
| caps.so | Lorenz | C* Lorenz - The sound of a Lorenz attractor | 0/1 | 5 |  | INSTR | - | chaos-attractor sound source (drones/noise textures) |
| caps.so | Narrower | C* Narrower - Stereo image width reduction | 2/2 | 1 |  | SAME | - | one-knob width reduction: Stereo Enhancer/Calf Stereo Tools already narrow |
| caps.so | Pan | C* Pan - Pan and width | 1/2 | 4 |  | DISTINCT | N30 Stereo Image Tools | pan with width on a mono source, 4 controls |
| caps.so | PhaserI | C* PhaserI - Mono phaser | 1/1 | 4 |  | DISTINCT | N25 Phase Lab | six-stage analogue-style with fixed feedback law |
| caps.so | PhaserII | C* PhaserII - Mono phaser modulated by a Lorenz fractal | 1/1 | 4 |  | DISTINCT | N25 Phase Lab | fractal-modulated sweep |
| caps.so | Plate | C* Plate - Versatile plate reverb | 1/2 | 4 |  | TWIST | N27 Plate and Freeverb Family | Dattorro plate (SAME algorithm as the Guitarix plate), so add pre-delay, freeze and duck |
| caps.so | Plate2x2 | C* Plate2x2 - Versatile plate reverb, stereo inputs | 2/2 | 4 |  | TWIST | N27 Plate and Freeverb Family | stereo input version = channel count of the unit |
| caps.so | PreampIII | C* PreampIII - Tube preamp emulation | 1/1 | 2 | yes | NEW | N17 CAPS Guitar Rig |  |
| caps.so | PreampIV | C* PreampIV - Tube preamp emulation + tone controls | 1/1 | 6 | yes | NEW | N17 CAPS Guitar Rig |  |
| caps.so | Roessler | C* Roessler - The sound of a Roessler attractor | 0/1 | 5 |  | INSTR | - | chaos-attractor sound source (drones/noise textures) |
| caps.so | Scape | C* Scape - Stereo delay + Filters | 1/2 | 5 |  | NEW | N08 Stereo Delay Lab |  |
| caps.so | Sin | C* Sin - Sine wave generator | 0/1 | 2 |  | BLOCK | - | sine generator |
| caps.so | StereoChorusI | C* StereoChorusI - Stereo chorus/flanger | 1/2 | 7 |  | DISTINCT | N23 Chorus Family | stereo output chorus with L/R phase relationship |
| caps.so | StereoChorusII | C* StereoChorusII - Stereo chorus/flanger modulated by a fractal | 1/2 | 6 |  | DISTINCT | N23 Chorus Family | stereo + fractal LFO |
| caps.so | SweepVFI | C* SweepVFI - Resonant filter swept by a Lorenz fractal | 1/1 | 7 |  | NEW | N11 Modulated Filter Lab |  |
| caps.so | SweepVFII | C* SweepVFII - Resonant filter, f and Q swept by a Lorenz fractal | 1/1 | 11 |  | NEW | N11 Modulated Filter Lab |  |
| caps.so | ToneStack | C* ToneStack - Tone stack emulation | 1/1 | 4 |  | TWIST | N17 CAPS Guitar Rig | tone stack as a mixing tone EQ for any source |
| caps.so | ToneStackLT | C* ToneStackLT - Tone stack emulation, lattice filter 44.1 | 1/1 | 3 |  | TWIST | N17 CAPS Guitar Rig | lattice tone stack, same use |
| caps.so | VCOd | C* VCOd - Double VCO with detune and hard sync options | 0/1 | 9 |  | BLOCK | - | double VCO oscillator with sync (synth building block; instruments crates cover voices) |
| caps.so | VCOs | C* VCOs - Virtual 'analogue' oscillator | 0/1 | 4 |  | BLOCK | - | oscillator |
| caps.so | White | C* White - White noise generator | 0/1 | 1 |  | BLOCK | - | white noise source |

## tap (Tom Szilagyi Audio Plugins): 19 plugins

NEW 8, DISTINCT 6, TWIST 4, SAME 0, BLOCK 1, INSTR 0

| Library | Label | Name | In/Out | Ctrl | Lat | Class | Unit | Note |
|---|---|---|---|---|---|---|---|---|
| tap_autopan.so | tap_autopan | TAP AutoPanner | 2/2 | 3 |  | TWIST | N31 Tremolo and Autopan | autopan, M/S and tempo-synced; the existing Pulsator is Calf style |
| tap_chorusflanger.so | tap_chorusflanger | TAP Chorus/Flanger | 2/2 | 7 |  | DISTINCT | N23 Chorus Family | stereo; sweep in the flanger range as well, sine-law delay |
| tap_deesser.so | tap_deesser | TAP DeEsser | 1/1 | 4 |  | TWIST | N36 Detail Dynamics | listen mode and split-band: only the sibilant band attenuated, different from the broadband existing de-essers |
| tap_doubler.so | tap_doubler | TAP Fractal Doubler | 2/2 | 8 |  | NEW | N07 Fractal Doubler |  |
| tap_dynamics_m.so | tap_dynamics_m | TAP Dynamics (M) | 1/1 | 5 |  | NEW | N02 TAP Dynamics |  |
| tap_dynamics_st.so | tap_dynamics_st | TAP Dynamics (St) | 2/2 | 6 |  | NEW | N02 TAP Dynamics |  |
| tap_echo.so | tap_stereo_echo | TAP Stereo Echo | 2/2 | 10 |  | DISTINCT | N26 Echo Family | dual delays with cross mode, Haas effect, output swap; different stereo handling from the stereo delays we have |
| tap_eq.so | tap_equalizer | TAP Equalizer | 1/1 | 16 |  | DISTINCT | N18 Parametric EQ Family | 8 bands with fixed roles (shelves at the ends), gain and frequency per band; Tom Szilagyi bell law |
| tap_eqbw.so | tap_equalizer_bw | TAP Equalizer/BW | 1/1 | 24 |  | DISTINCT | N18 Parametric EQ Family | same 8 bands plus a bandwidth control per band (24 controls); different from the fixed-Q 8-band |
| tap_limiter.so | tap_limiter | TAP Scaling Limiter | 1/1 | 2 | yes | DISTINCT | N21 Limiter and Maximiser Family | scaling limiter: gain follows the signal with a rate-limited curve, different from a peak limiter |
| tap_pinknoise.so | tap_pinknoise | TAP Pink/Fractal Noise | 1/1 | 3 |  | BLOCK | - | pink noise mixer/generator |
| tap_pitch.so | tap_pitch | TAP Pitch Shifter | 1/1 | 4 | yes | DISTINCT | N28 Pitch Shifter Family | semitone + fine + dry/wet; crossfade granular |
| tap_reflector.so | tap_reflector | TAP Reflector | 1/1 | 3 |  | NEW | N14 Vibrato and Doppler |  |
| tap_reverb.so | tap_reverb | TAP Reverberator | 2/2 | 8 |  | NEW | N04 Room Reverbs |  |
| tap_rotspeak.so | tap_rotspeak | TAP Rotary Speaker | 2/2 | 4 | yes | TWIST | N34 Rotary Cabinet | speed switch with horn/drum inertia (ramp), mic distance |
| tap_sigmoid.so | tap_sigmoid | TAP Sigmoid Booster | 1/1 | 2 |  | NEW | N05 Valve Warmth |  |
| tap_tremolo.so | tap_tremolo | TAP Tremolo | 1/1 | 3 |  | TWIST | N31 Tremolo and Autopan | tempo-synced and stereo-offset tremolo |
| tap_tubewarmth.so | tap_tubewarmth | TAP TubeWarmth | 1/1 | 2 |  | NEW | N05 Valve Warmth |  |
| tap_vibrato.so | tap_vibrato | TAP Vibrato | 1/1 | 4 | yes | NEW | N14 Vibrato and Doppler |  |

## Proposed units, with source plugins

### N01 Isolator (wave 1)

- Sources: dj_eq_1901.so `dj_eq` [NEW] (2 in/2 out, 3 ctrl); dj_eq_1901.so `dj_eq_mono` [NEW] (1 in/1 out, 3 ctrl).
- What it does: 3-band DJ isolator: low/mid/high each from -70 dB (kill) to +6 dB, steep crossovers.
- Controls / channels: 3 controls; stereo (and mono variant = channel count).
- Special needs: latency (crossover filters, flagged by the plugin).
- Faceplate identity: 90s DJ club mixer, rotary isolator section.

### N02 TAP Dynamics (wave 1)

- Sources: tap_dynamics_m.so `tap_dynamics_m` [NEW] (1 in/1 out, 5 ctrl); tap_dynamics_st.so `tap_dynamics_st` [NEW] (2 in/2 out, 6 ctrl).
- What it does: Compressor/limiter/expander/gate driven by 15 selectable transfer curves (the 'Function' knob), attack/release, offset and makeup gain; stereo version has 3 stereo-link modes.
- Controls / channels: 5 controls (mono), 6 (stereo: + stereo mode); mono and stereo.
- Special needs: none.
- Faceplate identity: 90s DSP dynamics rack with a transfer-curve display.

### N03 SC Series Dynamics (wave 1)

- Sources: dyson_compress_1403.so `dysonCompress` [NEW] (1 in/1 out, 4 ctrl); sc1_1425.so `sc1` [NEW] (1 in/1 out, 6 ctrl); sc2_1426.so `sc2` [NEW] (2 in/1 out, 6 ctrl); sc3_1427.so `sc3` [NEW] (3 in/2 out, 7 ctrl); sc4_1882.so `sc4` [NEW] (2 in/2 out, 7 ctrl); sc4m_1916.so `sc4m` [NEW] (1 in/1 out, 7 ctrl); se4_1883.so `se4` [NEW] (2 in/2 out, 7 ctrl).
- What it does: Steve Harris feed-forward compressors with RMS/peak blend, soft knee and makeup, plus the SE4 expander and the Dyson peak compressor. Modes: SC1 (mono), SC2 (with key input), SC3 (two channels + chain balance), SC4 (stereo, RMS/peak), SE4 (expander), Dyson (auto-level squash). Honest note: functionally close to the existing compressors; the value is the character (RMS/peak slider, sidechain key), so it is a medium priority.
- Controls / channels: 6-7 controls per mode (Dyson 4); mono/stereo by mode.
- Special needs: SC2/SC3 take a sidechain key input (engine already routes keys to built-ins).
- Faceplate identity: late-80s 1U studio compressor/expander, grey front, VU strip.

### N04 Room Reverbs (wave 1)

- Sources: caps.so `JVRev` [NEW] (1 in/2 out, 2 ctrl); gverb_1216.so `gverb` [NEW] (1 in/2 out, 7 ctrl); tap_reverb.so `tap_reverb` [NEW] (2 in/2 out, 8 ctrl).
- What it does: Three distinct algorithmic reverbs under one Algorithm selector: GVerb (room size/RT60/damping/bandwidth, early and tail levels), JVRev (Stanford/STK, T60 + blend), TAP Reverberator (43 impulse-derived room types with comb/allpass/band-pass switches, decay, enhanced stereo). Plate/Freeverb variants of the sets are DUP and left out.
- Controls / channels: GVerb 7, JVRev 2, TAP 8; mono in -> stereo out (TAP: stereo in).
- Special needs: none (TAP types are large lookup tables).
- Faceplate identity: 90s digital multi-effect rack, reverb page with algorithm names.

### N05 Valve Warmth (wave 1)

- Sources: foverdrive_1196.so `foverdrive` [NEW] (1 in/1 out, 1 ctrl); tap_sigmoid.so `tap_sigmoid` [NEW] (1 in/1 out, 2 ctrl); tap_tubewarmth.so `tap_tubewarmth` [NEW] (1 in/1 out, 2 ctrl); valve_1209.so `valve` [NEW] (1 in/1 out, 2 ctrl); valve_rect_1405.so `valveRect` [NEW] (1 in/1 out, 2 ctrl).
- What it does: Soft saturation family: Valve (level + character), Valve Rectifier (sag + distortion), TubeWarmth (drive + tape/tube blend), Sigmoid Booster (pre/post gain around a sigmoid), Fast Overdrive. One Mode selector, shared drive/mix surface. Honest note: partly overlaps Calf Saturator/Tape Simulator; the distinct part is rectifier sag and the TubeWarmth blend.
- Controls / channels: 1-2 controls each; mono (process per channel).
- Special needs: none.
- Faceplate identity: 50s-60s tube line-amplifier / channel preamp.

### N06 Restoration: Declip and DC (wave 1)

- Sources: dc_remove_1207.so `dcRemove` [NEW] (1 in/1 out, 0 ctrl); declip_1195.so `declip` [NEW] (1 in/1 out, 0 ctrl).
- What it does: Declipper (repairs hard-clipped peaks by interpolation, no controls) and DC offset remover. Both are pure repair tools with no equivalent in the program.
- Controls / channels: 0 controls each; mono.
- Special needs: none (declip is look-ahead free in the source).
- Faceplate identity: 70s broadcast restoration box, plain utilitarian panel.

### N07 Fractal Doubler (wave 1)

- Sources: tap_doubler.so `tap_doubler` [NEW] (2 in/2 out, 8 ctrl).
- What it does: TAP Fractal Doubler: automatic double tracking, two delays with fractal time/pitch wandering, dry and wet each with their own stereo position.
- Controls / channels: 8 controls; stereo.
- Special needs: none.
- Faceplate identity: 60s studio ADT (artificial double tracking) box.

### N08 Stereo Delay Lab (wave 1)

- Sources: caps.so `Scape` [NEW] (1 in/2 out, 5 ctrl); cmt.so `canyon_delay` [NEW] (2 in/2 out, 5 ctrl); lcr_delay_1436.so `lcrDelay` [NEW] (2 in/2 out, 11 ctrl).
- What it does: Three stereo delays with their own character under one Mode selector: L/C/R (three taps with level, feedback, damping, spread), Canyon (cross-fed left-to-right and right-to-left times and feedbacks, low-pass in the loop), Scape (tempo-synced stereo delay with a filter bank and fractal wobble, BPM + divider). Tape/stereo echo of the sets are DUP.
- Controls / channels: L/C/R 11, Canyon 5, Scape 5; stereo (Scape mono in -> stereo out).
- Special needs: Scape wants the transport tempo (BPM link).
- Faceplate identity: 80s studio digital delay rack.

### N09 Vinyl and Lo-Fi (wave 2)

- Sources: alias_1407.so `alias` [TWIST] (1 in/1 out, 1 ctrl); cmt.so `lofi` [NEW] (2 in/2 out, 3 ctrl); decimator_1202.so `decimator` [TWIST] (1 in/1 out, 2 ctrl); gsm_1215.so `gsm` [NEW] (1 in/1 out, 3 ctrl); smooth_decimate_1414.so `smoothDecimate` [DISTINCT] (1 in/1 out, 2 ctrl); vynil_1905.so `vynil` [NEW] (2 in/2 out, 5 ctrl).
- What it does: Record/lo-fi degradations: VyNil (year, RPM, surface warp, crackle, wear), Lo Fi (crackle, power-supply overload, op-amp bandwidth) and GSM codec simulator (passes, bit-error rate). Mode selector.
- Controls / channels: VyNil 5, Lo Fi 3, GSM 3; stereo (GSM mono).
- Special needs: GSM reports latency (codec frame).
- Faceplate identity: 70s broadcast vinyl restoration box (inverse: the dirt generator) with a 78/33 RPM turntable look.

### N10 Harmonic Generator (wave 2)

- Sources: chebstortion_1430.so `chebstortion` [NEW] (1 in/1 out, 1 ctrl); harmonic_gen_1220.so `harmonicGen` [NEW] (1 in/1 out, 10 ctrl).
- What it does: Harmonic Generator: ten sliders set the level (positive or negative) of the fundamental and harmonics 2 to 10 via Chebyshev polynomials; plus Chebyshev distortion (one drive knob). A different exciter: the user sculpts the harmonic spectrum.
- Controls / channels: 10 controls (+1); mono.
- Special needs: none.
- Faceplate identity: 70s lab harmonic synthesizer / bench enhancer.

### N11 Modulated Filter Lab (wave 2)

- Sources: caps.so `AutoWah` [TWIST] (1 in/1 out, 3 ctrl); caps.so `SweepVFI` [NEW] (1 in/1 out, 7 ctrl); caps.so `SweepVFII` [NEW] (1 in/1 out, 11 ctrl); cmt.so `vcf303` [NEW] (1 in/1 out, 5 ctrl); hermes_filter_1200.so `hermesFilter` [NEW] (1 in/1 out, 52 ctrl).
- What it does: Filters moved by something unusual: Sweep VF I and II (resonant filter swept by a Lorenz fractal, mode, depth per axis, Q too in II), VCF 303 (TB-303 style diode-ladder resonant low-pass with trigger, envelope mod, decay) and Hermes Filter (two LFOs, two oscillators, sequenced filter, 52 controls). Calf Filterclavier/Envelope Filter and the Wah units do not cover chaos modulation or 303 envelope.
- Controls / channels: SweepVF 7/11, VCF303 5, Hermes 52; mono.
- Special needs: VCF303 trigger is a toggle control (note-gated by a MIDI/trigger map later).
- Faceplate identity: 80s analogue modular filter / acid-bass box.

### N12 Scatter Delay (wave 2)

- Sources: cmt.so `grain_scatter` [NEW] (1 in/1 out, 4 ctrl); delayorama_1402.so `delayorama` [NEW] (1 in/1 out, 11 ctrl).
- What it does: Texture delays: Delayorama (many randomized taps: number, first delay, range, change, randomness) and Granular Scatter (density, scatter, grain length/attack). Sound-design, not a plain echo.
- Controls / channels: Delayorama 11, Scatter 4; mono.
- Special needs: none.
- Faceplate identity: 90s digital multi-effect rack, 'ambient' page.

### N13 Wave Folder and Fracture (wave 2)

- Sources: caps.so `Clip` [TWIST] (1 in/1 out, 1 ctrl); cmt.so `disintegrator` [NEW] (1 in/1 out, 2 ctrl); cmt.so `wshape_sine` [TWIST] (1 in/1 out, 1 ctrl); crossover_dist_1404.so `crossoverDist` [NEW] (1 in/1 out, 2 ctrl); diode_1185.so `diode` [NEW] (1 in/1 out, 1 ctrl); foldover_1213.so `foldover` [NEW] (1 in/1 out, 2 ctrl); pointer_cast_1910.so `pointerCastDistortion` [NEW] (1 in/1 out, 2 ctrl); shaper_1187.so `shaper` [TWIST] (1 in/1 out, 1 ctrl); sinus_wavewrapper_1198.so `sinusWavewrapper` [NEW] (1 in/1 out, 1 ctrl).
- What it does: Waveshaping family with its own sounds: Foldover (drive+skew), Sinus Wavewrapper (sine fold), Crossover distortion (dead-zone, smoothing), Diode (half-wave), Pointer-cast (bit-corrupting), Disintegrator (random sample drop). Mode selector. Wave Shaper (drawn curve) is DUP only for the plain curves.
- Controls / channels: 1-2 controls each; mono.
- Special needs: none.
- Faceplate identity: 80s industrial rack, small fuzz-box styled in an 80s studio rack.

### N14 Vibrato and Doppler (wave 2)

- Sources: tap_reflector.so `tap_reflector` [NEW] (1 in/1 out, 3 ctrl); tap_vibrato.so `tap_vibrato` [NEW] (1 in/1 out, 4 ctrl).
- What it does: TAP Vibrato (pure pitch modulation: frequency, depth, dry/wet) and TAP Reflector (moving-reflector Doppler fragments). The program has tremolo and chorus but no true vibrato.
- Controls / channels: Vibrato 4, Reflector 3; mono.
- Special needs: Vibrato reports latency (pitch-mod delay line).
- Faceplate identity: 60s rotary-and-vibrato effects box (Leslie-era stage unit).

### N15 Binaural Pan (wave 2)

- Sources: caps.so `HRTF` [NEW] (1 in/2 out, 1 ctrl).
- What it does: CAPS HRTF: places a mono source on the horizontal plane (-36..+36 steps) using head-related impulse responses at elevation 0, for headphones.
- Controls / channels: 1 control; mono in, stereo out.
- Special needs: none.
- Faceplate identity: 70s dummy-head binaural studio panner.

### N16 Sub-Octave Divider (wave 2)

- Sources: divider_1186.so `divider` [NEW] (1 in/1 out, 1 ctrl).
- What it does: Audio divider (suboctave generator): flip-flop division by 1-8 of the input for fat synth-bass layers. Not available elsewhere (Bass Booster is EQ-like).
- Controls / channels: 1 control; mono.
- Special needs: none.
- Faceplate identity: 70s octave-divider guitar/bass pedal.

### N17 CAPS Guitar Rig (wave 5)

- Sources: caps.so `AmpIII` [NEW] (1 in/1 out, 3 ctrl); caps.so `AmpIV` [NEW] (1 in/1 out, 7 ctrl); caps.so `AmpV` [NEW] (1 in/1 out, 5 ctrl); caps.so `AmpVTS` [NEW] (1 in/1 out, 7 ctrl); caps.so `CabinetI` [DISTINCT] (1 in/1 out, 2 ctrl); caps.so `CabinetII` [DISTINCT] (1 in/1 out, 2 ctrl); caps.so `PreampIII` [NEW] (1 in/1 out, 2 ctrl); caps.so `PreampIV` [NEW] (1 in/1 out, 6 ctrl); caps.so `ToneStack` [TWIST] (1 in/1 out, 4 ctrl); caps.so `ToneStackLT` [TWIST] (1 in/1 out, 3 ctrl).
- What it does: The CAPS amps, preamps, models, cabinets and tone stacks. Overlaps the 97 Guitarix units in purpose; the CAPS voicing and emulated cabinet models (IIR-based, not impulse) are different. ToneStack is also a stand-alone vintage tone EQ for any source..
- Controls / channels: AmpIII 3, AmpIV 7, AmpV 5, AmpVTS 7, PreampIII 2, PreampIV 6, CabinetI/II 2, ToneStack 4, ToneStackLT 3; mono.
- Special needs: oversampling latency flagged.
- Faceplate identity: 60s tube guitar preamp head and speaker cabinet.

### N18 Parametric EQ Family (wave 3)

- Sources: ls_filter_1908.so `lsFilter` [TWIST] (1 in/1 out, 3 ctrl); single_para_1203.so `singlePara` [TWIST] (1 in/1 out, 3 ctrl); tap_eq.so `tap_equalizer` [DISTINCT] (1 in/1 out, 16 ctrl); tap_eqbw.so `tap_equalizer_bw` [DISTINCT] (1 in/1 out, 24 ctrl); triple_para_1204.so `triplePara` [DISTINCT] (1 in/1 out, 15 ctrl).
- What it does: One unit, selector for the band layout: single peaking band, shelf, 3-band with shelves, TAP 8-band and TAP 8-band with per-band bandwidth. Existing EQ/Calf 5-8-12 differ in the band count and UI; these differ in layout and filter law (TAP bands are fixed-role, per-band BW in octaves)..
- Controls / channels: singlePara 3, lsFilter 3, triplePara 15, TAP EQ 16, TAP EQ/BW 24; mono per channel.
- Special needs: none (twist: M/S and stereo-linked mode).
- Faceplate identity: 70s console channel strip, 4-knob-per-band parametric with a stepped Q.

### N19 Graphic EQ Family (wave 3)

- Sources: caps.so `Eq` [TWIST] (1 in/1 out, 10 ctrl); caps.so `Eq2x2` [TWIST] (2 in/2 out, 10 ctrl); mbeq_1197.so `mbeq` [DISTINCT] (1 in/1 out, 15 ctrl).
- What it does: Two graphic designs: swh multiband EQ (15 bands, 50 Hz to 20 kHz, -70..+30 dB, band overlap law) and CAPS Eq (10 octave bands from an analogue model with fixed Q). Different band count/centres and gain range from the existing 10-band graphic..
- Controls / channels: mbeq 15, caps Eq 10 (+stereo Eq2x2 10); mono/stereo.
- Special needs: mbeq reports latency.
- Faceplate identity: 80s rack graphic equaliser with LED sliders (the existing one is a plain mixer-style graphic).

### N20 Filter Bank (wave 3)

- Sources: bandpass_a_iir_1893.so `bandpass_a_iir` [DISTINCT] (1 in/1 out, 2 ctrl); bandpass_iir_1892.so `bandpass_iir` [TWIST] (1 in/1 out, 3 ctrl); butterworth_1902.so `butthigh_iir` [DISTINCT] (1 in/1 out, 2 ctrl); butterworth_1902.so `buttlow_iir` [DISTINCT] (1 in/1 out, 2 ctrl); butterworth_1902.so `bwxover_iir` [DISTINCT] (1 in/2 out, 2 ctrl); cmt.so `hpf` [TWIST] (1 in/1 out, 1 ctrl); cmt.so `lpf` [TWIST] (1 in/1 out, 1 ctrl); highpass_iir_1890.so `highpass_iir` [TWIST] (1 in/1 out, 2 ctrl); lowpass_iir_1891.so `lowpass_iir` [TWIST] (1 in/1 out, 2 ctrl); notch_iir_1894.so `notch_iir` [TWIST] (1 in/1 out, 3 ctrl); svf_1214.so `svf` [TWIST] (1 in/1 out, 4 ctrl).
- What it does: Glame IIR set (low-pass, high-pass, band-pass, analogue band-pass, notch), Butterworth low/high (steeper, flat passband), state-variable filter with four outputs-as-mode, one-pole 6 dB filters and the Butterworth crossover (two outputs). Existing Dual Filter/Calf Filter differ in slope law and resonance behaviour; the twist is a Sweep section (tempo-synced LFO or envelope) shared by all modes and a slope selector..
- Controls / channels: 2-4 controls per mode; mono per channel; Crossover mode has two outputs.
- Special needs: none.
- Faceplate identity: 70s modular-synth filter module, panel of sockets and knobs.

### N21 Limiter and Maximiser Family (wave 3)

- Sources: fast_lookahead_limiter_1913.so `fastLookaheadLimiter` [DISTINCT] (2 in/2 out, 3 ctrl); hard_limiter_1413.so `hardLimiter` [TWIST] (1 in/1 out, 3 ctrl); satan_maximiser_1408.so `satanMaximiser` [DISTINCT] (1 in/1 out, 2 ctrl); tap_limiter.so `tap_limiter` [DISTINCT] (1 in/1 out, 2 ctrl).
- What it does: Four limiter algorithms in one unit: hard limiter, TAP scaling limiter (gain scaling with a ceiling), fast lookahead limiter (stereo-linked, attack/limit/release) and Barry's Satan Maximiser (heavy loudness maximiser). Twist: shared true-peak ceiling, dither switch and a loudness-match listen button..
- Controls / channels: hardLimiter 3, tap_limiter 2, fastLookaheadLimiter 3, satanMaximiser 2; mono/stereo.
- Special needs: lookahead latency (fast lookahead and TAP limiter).
- Faceplate identity: 80s mastering-chain brickwall limiter, big LED meter.

### N22 Gate and Dynamics Strip (wave 3)

- Sources: caps.so `Compress` [TWIST] (1 in/1 out, 6 ctrl); cmt.so `compress_peak` [TWIST] (1 in/1 out, 4 ctrl); cmt.so `compress_rms` [TWIST] (1 in/1 out, 4 ctrl); cmt.so `expand_peak` [TWIST] (1 in/1 out, 4 ctrl); cmt.so `expand_rms` [TWIST] (1 in/1 out, 4 ctrl); cmt.so `hard_gate` [TWIST] (1 in/1 out, 1 ctrl); cmt.so `limit_peak` [TWIST] (1 in/1 out, 3 ctrl); cmt.so `limit_rms` [TWIST] (1 in/1 out, 3 ctrl); gate_1921.so `gate` [DISTINCT] (1 in/1 out, 8 ctrl); gate_1921.so `stereo_gate` [DISTINCT] (2 in/2 out, 8 ctrl).
- What it does: Keyed gate with LF/HF key filters, hold, range and key-listen (swh), the cmt expander/limiter/compressor set with peak or RMS tracking (one Mode: compress/expand/limit, one Tracking switch), the caps mono compressor, hard gate. Twist: sidechain key input and duck mode on the strip..
- Controls / channels: gate 8, cmt strips 3-4 each, caps Compress 6; mono/stereo.
- Special needs: key filters in the gate; optional sidechain key.
- Faceplate identity: 80s modular studio dynamics (envelope-tracking), patch-panel strip.

### N23 Chorus Family (wave 3)

- Sources: caps.so `ChorusI` [DISTINCT] (1 in/1 out, 6 ctrl); caps.so `ChorusII` [DISTINCT] (1 in/1 out, 6 ctrl); caps.so `StereoChorusI` [DISTINCT] (1 in/2 out, 7 ctrl); caps.so `StereoChorusII` [DISTINCT] (1 in/2 out, 6 ctrl); multivoice_chorus_1201.so `multivoiceChorus` [DISTINCT] (1 in/1 out, 6 ctrl); tap_chorusflanger.so `tap_chorusflanger` [DISTINCT] (2 in/2 out, 7 ctrl).
- What it does: CAPS ChorusI (sine LFO), ChorusII (fractal-modulated LFO: aperiodic motion), stereo versions, swh multivoice chorus (up to many voices with detune/phase), TAP chorus/flanger (stereo with sweep and flanger-range delay). Different delay-line law, LFO and stereo handling from the existing chorus/Calf Multi Chorus; fractal modulation is a different sound..
- Controls / channels: ChorusI/II 6, StereoChorusI 7, StereoChorusII 6, multivoice 6, TAP chorus/flanger 7; mono/stereo.
- Special needs: none.
- Faceplate identity: 80s BBD chorus pedal / string-ensemble electronics.

### N24 Flanger Family (wave 3)

- Sources: dj_flanger_1438.so `djFlanger` [TWIST] (1 in/1 out, 4 ctrl); flanger_1191.so `flanger` [TWIST] (1 in/1 out, 4 ctrl); giant_flange_1437.so `giantFlange` [DISTINCT] (1 in/1 out, 7 ctrl); retro_flange_1208.so `retroFlange` [DISTINCT] (1 in/1 out, 2 ctrl).
- What it does: Four distinct flangers: swh Flanger (triangle/sine LFO, delay range, feedback), DJ flanger (always-on mix for a DJ), Retro flanger (vintage, low controls) and Giant Flange (two delays, two LFOs, up to 10 s range: jet/space sweeps no normal flanger reaches)..
- Controls / channels: flanger 4, djFlanger 4, retroFlange 2, giantFlange 7; mono.
- Special needs: none (twist: tempo sync).
- Faceplate identity: 70s stomp-box flanger (swh/Furse school) with a big sweep knob.

### N25 Phase Lab (wave 3)

- Sources: caps.so `PhaserI` [DISTINCT] (1 in/1 out, 4 ctrl); caps.so `PhaserII` [DISTINCT] (1 in/1 out, 4 ctrl); phasers_1217.so `autoPhaser` [DISTINCT] (1 in/1 out, 5 ctrl); phasers_1217.so `fourByFourPole` [DISTINCT] (1 in/1 out, 8 ctrl); phasers_1217.so `lfoPhaser` [TWIST] (1 in/1 out, 4 ctrl).
- What it does: caps PhaserI (sine) and PhaserII (fractal), swh auto phaser (envelope follower drives the sweep), LFO phaser, 4x4 pole allpass (4 groups of 4 poles with per-group control). Different stage layout and modulation sources from the existing phasers..
- Controls / channels: PhaserI/II 4, auto 5, LFO 4, 4x4-pole 8; mono.
- Special needs: none.
- Faceplate identity: 70s stomp-box phase shifter, orange enamel.

### N26 Echo Family (wave 4)

- Sources: revdelay_1605.so `revdelay` [TWIST] (1 in/1 out, 5 ctrl); tap_echo.so `tap_stereo_echo` [DISTINCT] (2 in/2 out, 10 ctrl); tape_delay_1211.so `tapeDelay` [DISTINCT] (1 in/1 out, 10 ctrl).
- What it does: swh Tape Delay (four read heads with distance/gain, tape saturation, drift), TAP Stereo Echo (cross-feedback, Haas mode, swap) and swh reverse delay with feedback. Different from RE-201/Tape Echo (fixed head layout) and Vintage Delay..
- Controls / channels: tapeDelay 10, tap stereo echo 10, revdelay 5; mono/stereo.
- Special needs: tempo link (twist).
- Faceplate identity: 60s reel-to-reel tape-slapback deck.

### N27 Plate and Freeverb Family (wave 4)

- Sources: caps.so `Plate` [TWIST] (1 in/2 out, 4 ctrl); caps.so `Plate2x2` [TWIST] (2 in/2 out, 4 ctrl); cmt.so `freeverb3` [TWIST] (2 in/2 out, 6 ctrl); plate_1423.so `plate` [DISTINCT] (1 in/2 out, 3 ctrl).
- What it does: CAPS Plate (Dattorro-type, bandwidth/tail/damping/blend), stereo-in variant, swh Plate (compact Schroeder), Freeverb v3 (comb/allpass bank with its own stereo spread). Twists: pre-delay, freeze and ducking to make them different from the Dattorro plate and Freeverb already present..
- Controls / channels: plate 3, Plate 4, Plate2x2 4, freeverb3 6; mono->stereo / stereo.
- Special needs: none.
- Faceplate identity: 70s budget plate/spring-and-plate rackmount reverb.

### N28 Pitch Shifter Family (wave 4)

- Sources: am_pitchshift_1433.so `amPitchshift` [DISTINCT] (1 in/1 out, 4 ctrl); pitch_scale_1193.so `pitchScale` [TWIST] (1 in/1 out, 1 ctrl); pitch_scale_1194.so `pitchScaleHQ` [DISTINCT] (1 in/1 out, 1 ctrl); tap_pitch.so `tap_pitch` [DISTINCT] (1 in/1 out, 4 ctrl).
- What it does: Four different shifting algorithms: swh pitch scaler (time-domain), pitch scaler HQ (FFT-style), TAP pitch (granular crossfade, semitone/fine/dry/wet) and AM pitchshifter. Twist: two voices (intervals), key/scale snap and tempo-free formant switch..
- Controls / channels: pitchScale 1, pitchScaleHQ 1, TAP pitch 4, AM pitchshifter 4; mono.
- Special needs: latency (all four).
- Faceplate identity: 90s harmoniser rack with 2 voices (the existing Detune/Granular are single-voice).

### N29 Bode Shifter (wave 4)

- Sources: bode_shifter_1431.so `bodeShifter` [TWIST] (1 in/2 out, 1 ctrl); bode_shifter_cv_1432.so `bodeShifterCV` [TWIST] (2 in/3 out, 3 ctrl).
- What it does: Single-sideband frequency shifter with up and down outputs, plus the CV variant (shift modulated by an LFO and the mix). Twist: feedback and an LFO/envelope modulating the shift (barberpole effect)..
- Controls / channels: bodeShifter 1, CV variant 3; mono -> mono/2 outs.
- Special needs: latency (Hilbert).
- Faceplate identity: 70s analogue lab frequency shifter (Bode school).

### N30 Stereo Image Tools (wave 4)

- Sources: caps.so `Pan` [DISTINCT] (1 in/2 out, 4 ctrl); karaoke_1409.so `karaoke` [TWIST] (2 in/2 out, 1 ctrl); matrix_ms_st_1421.so `matrixMSSt` [TWIST] (2 in/2 out, 1 ctrl); matrix_spatialiser_1422.so `matrixSpatialiser` [DISTINCT] (2 in/2 out, 1 ctrl); matrix_st_ms_1420.so `matrixStMS` [TWIST] (2 in/2 out, 0 ctrl).
- What it does: Pan and width (CAPS: constant-power with mono-compatible width), Matrix Spatialiser (Haas-like widening), Matrix M/S encode/decode with per-signal gain and solo, vocal remover with bass preserved..
- Controls / channels: pan 4, narrower 1, spatialiser 1, M/S matrices 0-1, karaoke 1; stereo.
- Special needs: none.
- Faceplate identity: 70s broadcast mastering matrix panel.

### N31 Tremolo and Autopan (wave 4)

- Sources: tap_autopan.so `tap_autopan` [TWIST] (2 in/2 out, 3 ctrl); tap_tremolo.so `tap_tremolo` [TWIST] (1 in/1 out, 3 ctrl).
- What it does: TAP tremolo (LFO frequency, depth, gain, sine/triangle law) and autopanner; twist: tempo-synced rates, M/S choice and phase-offset stereo..
- Controls / channels: tap_tremolo 3, tap_autopan 3; stereo.
- Special needs: tempo link (twist).
- Faceplate identity: 60s tube-amp tremolo/vibrato panel.

### N32 Modulator Family (wave 4)

- Sources: cmt.so `am` [TWIST] (2 in/1 out, 0 ctrl); ringmod_1188.so `ringmod_1i1o1l` [DISTINCT] (1 in/1 out, 6 ctrl); ringmod_1188.so `ringmod_2i1o` [DISTINCT] (2 in/1 out, 1 ctrl).
- What it does: swh ring modulator with built-in LFO oscillator (waveform choice), the two-input form for external carriers, and the cmt amplitude modulator (AM keeps the carrier, unlike ring mod). Twist: carrier tuned by note/Hz and envelope follower..
- Controls / channels: ringmod 6, 2-in 1, AM 0; mono (second audio input for modulator).
- Special needs: second audio input.
- Faceplate identity: 60s musique-concrete lab ring modulator.

### N33 Vocoder 16 (wave 4)

- Sources: vocoder_1337.so `vocoder` [DISTINCT] (2 in/2 out, 18 ctrl).
- What it does: swh vocoder: 16 fixed bands, per-band level and an attack/decay law, different from the Calf 32 band. Twist: band-link and formant-shift, a sibilant pass-through..
- Controls / channels: vocoder 18 controls; carrier + modulator stereo.
- Special needs: second (carrier) input.
- Faceplate identity: 70s studio vocoder box with 16 LEDs.

### N34 Rotary Cabinet (wave 5)

- Sources: tap_rotspeak.so `tap_rotspeak` [TWIST] (2 in/2 out, 4 ctrl).
- What it does: TAP rotary speaker: horn and drum with different speeds and crossover. Twist: speed ramp (slow/fast with inertia) and horn/drum mic placement, as it is a rotary effect different in model from Calf's..
- Controls / channels: tap_rotspeak 4; stereo.
- Special needs: latency flagged.
- Faceplate identity: 60s organ rotating-horn cabinet.

### N35 Comb and Allpass Resonator (wave 5)

- Sources: allpass_1895.so `allpass_c` [TWIST] (1 in/1 out, 3 ctrl); allpass_1895.so `allpass_l` [TWIST] (1 in/1 out, 3 ctrl); allpass_1895.so `allpass_n` [TWIST] (1 in/1 out, 3 ctrl); comb_1190.so `comb` [TWIST] (1 in/1 out, 2 ctrl); comb_1887.so `comb_c` [TWIST] (1 in/1 out, 3 ctrl); comb_1887.so `comb_l` [TWIST] (1 in/1 out, 3 ctrl); comb_1887.so `comb_n` [TWIST] (1 in/1 out, 3 ctrl).
- What it does: The comb filter and the comb/allpass delay lines, used as an effect: a resonator tuned to a note, with decay and detuned stereo pair. Raw lines stay BLOCK elsewhere; this is the one effect form..
- Controls / channels: comb 2, comb delay 3, allpass 3; mono.
- Special needs: none.
- Faceplate identity: 70s lab comb-filter resonator / tuned feedback box.

### N36 Detail Dynamics (wave 5)

- Sources: tap_deesser.so `tap_deesser` [TWIST] (1 in/1 out, 4 ctrl); transient_1206.so `transient` [TWIST] (1 in/1 out, 2 ctrl).
- What it does: TAP de-esser (sidechain band-pass, ratio style, listen) and swh transient mangler (attack and sustain). Twist: per-band processing and a sidechain monitor for both..
- Controls / channels: tap_deesser 4, transient 2; mono.
- Special needs: none.
- Faceplate identity: 80s vocal-chain de-esser and attack/sustain shaper.

## Recommended porting order

### Wave 1

| Unit | Plugins | Identity |
|---|---|---|
| N01 Isolator | 2 | 90s DJ club mixer, rotary isolator section |
| N02 TAP Dynamics | 2 | 90s DSP dynamics rack with a transfer-curve display |
| N03 SC Series Dynamics | 7 | late-80s 1U studio compressor/expander, grey front, VU strip |
| N04 Room Reverbs | 3 | 90s digital multi-effect rack, reverb page with algorithm names |
| N05 Valve Warmth | 5 | 50s-60s tube line-amplifier / channel preamp |
| N06 Restoration: Declip and DC | 2 | 70s broadcast restoration box, plain utilitarian panel |
| N07 Fractal Doubler | 1 | 60s studio ADT (artificial double tracking) box |
| N08 Stereo Delay Lab | 3 | 80s studio digital delay rack |

### Wave 2

| Unit | Plugins | Identity |
|---|---|---|
| N09 Vinyl and Lo-Fi | 6 | 70s broadcast vinyl restoration box (inverse: the dirt generator) with a 78/33 RPM turntable look |
| N10 Harmonic Generator | 2 | 70s lab harmonic synthesizer / bench enhancer |
| N11 Modulated Filter Lab | 5 | 80s analogue modular filter / acid-bass box |
| N12 Scatter Delay | 2 | 90s digital multi-effect rack, 'ambient' page |
| N13 Wave Folder and Fracture | 9 | 80s industrial rack, small fuzz-box styled in an 80s studio rack |
| N14 Vibrato and Doppler | 2 | 60s rotary-and-vibrato effects box (Leslie-era stage unit) |
| N15 Binaural Pan | 1 | 70s dummy-head binaural studio panner |
| N16 Sub-Octave Divider | 1 | 70s octave-divider guitar/bass pedal |

### Wave 3

| Unit | Plugins | Identity |
|---|---|---|
| N18 Parametric EQ Family | 5 | 70s console channel strip, 4-knob-per-band parametric with a stepped Q |
| N19 Graphic EQ Family | 3 | 80s rack graphic equaliser with LED sliders (the existing one is a plain mixer-style graphic) |
| N20 Filter Bank | 11 | 70s modular-synth filter module, panel of sockets and knobs |
| N21 Limiter and Maximiser Family | 4 | 80s mastering-chain brickwall limiter, big LED meter |
| N22 Gate and Dynamics Strip | 10 | 80s modular studio dynamics (envelope-tracking), patch-panel strip |
| N23 Chorus Family | 6 | 80s BBD chorus pedal / string-ensemble electronics |
| N24 Flanger Family | 4 | 70s stomp-box flanger (swh/Furse school) with a big sweep knob |
| N25 Phase Lab | 5 | 70s stomp-box phase shifter, orange enamel |

### Wave 4

| Unit | Plugins | Identity |
|---|---|---|
| N26 Echo Family | 3 | 60s reel-to-reel tape-slapback deck |
| N27 Plate and Freeverb Family | 4 | 70s budget plate/spring-and-plate rackmount reverb |
| N28 Pitch Shifter Family | 4 | 90s harmoniser rack with 2 voices (the existing Detune/Granular are single-voice) |
| N29 Bode Shifter | 2 | 70s analogue lab frequency shifter (Bode school) |
| N30 Stereo Image Tools | 5 | 70s broadcast mastering matrix panel |
| N31 Tremolo and Autopan | 2 | 60s tube-amp tremolo/vibrato panel |
| N32 Modulator Family | 3 | 60s musique-concrete lab ring modulator |
| N33 Vocoder 16 | 1 | 70s studio vocoder box with 16 LEDs |

### Wave 5

| Unit | Plugins | Identity |
|---|---|---|
| N34 Rotary Cabinet | 1 | 60s organ rotating-horn cabinet |
| N35 Comb and Allpass Resonator | 7 | 70s lab comb-filter resonator / tuned feedback box |
| N36 Detail Dynamics | 2 | 80s vocal-chain de-esser and attack/sustain shaper |
| N17 CAPS Guitar Rig | 10 | 60s tube guitar preamp head and speaker cabinet |

Total: 36 units absorbing 145 plugins; 8 SAME, 73 BLOCK and 8 INSTR are not in the effect port.

## SAME (not ported, and why)

- amp_1181.so `amp`: a gain knob; Amplifier does exactly this and a twist would only be a duplicate
- caps.so `Narrower`: one-knob width reduction: Stereo Enhancer/Calf Stereo Tools already narrow
- cmt.so `amp_mono`: same: a gain knob
- cmt.so `amp_stereo`: same: a gain knob
- gate_1410.so `gate`: older version of swh gate_1921 (same controls); port only the 1921 one
- imp_1199.so `imp`: impulse convolver equal to the ampandir/Guitarix IR loader
- inv_1429.so `inv`: polarity flip, already a switch in Calf Stereo Tools
- latency_1914.so `artificialLatency`: Calf Compensation Delay does the same, in ms and samples

## INSTR (instruments and generators, separate from the effect port)

- caps.so `Lorenz` (C* Lorenz - The sound of a Lorenz attractor, 5 ctrl): chaos-attractor sound source (drones/noise textures)
- caps.so `Roessler` (C* Roessler - The sound of a Roessler attractor, 5 ctrl): chaos-attractor sound source (drones/noise textures)
- cmt.so `analogue` (Analogue Voice, 28 ctrl): analogue-style monophonic voice (28 controls), needs a note/gate driver
- cmt.so `organ` (Organ, 20 ctrl): additive/drawbar-style organ (20 controls)
- cmt.so `phasemod` (Phase Modulated Voice, 45 ctrl): phase-modulation (DX-style) voice, 45 controls
- cmt.so `syndrum` (Syn Drum, 5 ctrl): synthetic drum voice (triggered)
- gong_1424.so `gong` (Gong model, 27 ctrl): physical-model gong, excited by its input (27 controls)
- gong_beater_1439.so `gongBeater` (Gong beater, 3 ctrl): exciter for the gong model

Organ, phase-modulation voice and gong have musical value; Lorenz and Roessler are sound-design curiosities. Check against the existing instrument crates before porting.
