# LADSPA port inventory (swh, cmt, caps, tap)

Generated 2026-12-10 from `legado/plugins/LadspaEffect/{swh,cmt,caps,tap}` and the compiled libraries in `build/plugins/ladspa`. The Calf set (46 plugins in veal.so) is already native and excluded. Classes: BLOCK (building block / control utility), DUP (an existing unit does it), NEW (a function or character the program lacks), INSTR (instrument or generator).

## Summary

- Plugins inventoried: 234 (swh 112, cmt 64, caps 39, tap 19).
- BLOCK 83, DUP 91, NEW 52, INSTR 8.
- The 52 NEW plugins group into 17 proposed units (below), in 3 waves.
- No plugin needs MIDI; the only special needs are sidechain keys (SC2, SC3), latency (several, flagged by the host), and the transport tempo (Scape). None needs FFT in its own code except the pitch scalers (DUP, not ported).
- Genuinely useful from BLOCK: DC offset remover and Declipper are NEW (unit N06), not BLOCK. Ambisonic encoders/decoders, raw delay lines, trackers, oscillators and noise have no mixing use here; the Hilbert transformer and comb splitter are building blocks only.

Existing units checked against (Beta): effects crate (amplifier, bass booster, bitcrush, chorus, compressor, crossover EQ, de-esser, delay, dispersion, dual filter, dynamics processor, EQ, exciter, flanger, frequency shifter, graphic EQ, granular pitch shifter, lomm, multitap echo, noise gate, peak limiter, phaser, plate reverb, reverb SC, slew distortion, spring reverb, stereo enhancer, stereo matrix, tape echo, tremolo, wave shaper, analyzers), all 46 Calf units, the analog classics (1176, LA-2A, dbx 160X/166XL/266XL/231, Distressor, Fairchild 670, Pultecs, MEQ-5, EMT 140, 6G15 spring, RE-201, Memory Man, MDX1400, VX2000), the 97 Guitarix units, ampandir (NAM + IR) and Amplifikation.

## swh (Steve Harris): 112 plugins

BLOCK 33, DUP 49, NEW 28, INSTR 2

| Library | Label | Name | In/Out | Ctrl | Lat | Class | Existing unit / unit / reason |
|---|---|---|---|---|---|---|---|
| alias_1407.so | alias | Aliasing | 1/1 | 1 |  | BLOCK | aliasing test tone effect, a novelty with one knob (Bitcrush/Calf Crusher cover the sound) |
| allpass_1895.so | allpass_c | Allpass delay line, cubic spline interpolation | 1/1 | 3 |  | BLOCK | raw allpass delay line (cubic interp.) |
| allpass_1895.so | allpass_l | Allpass delay line, linear interpolation | 1/1 | 3 |  | BLOCK | raw allpass delay line (linear) |
| allpass_1895.so | allpass_n | Allpass delay line, noninterpolating | 1/1 | 3 |  | BLOCK | raw allpass delay line (non-interp.) |
| am_pitchshift_1433.so | amPitchshift | AM pitchshifter | 1/1 | 4 | yes | DUP | Frequency Shifter / Granular Pitch Shifter (AM-based shift, metallic character already given by the frequency shifter) |
| amp_1181.so | amp | Simple amplifier | 1/1 | 1 |  | DUP | Amplifier |
| analogue_osc_1416.so | analogueOsc | Analogue Oscillator | 0/1 | 4 |  | BLOCK | oscillator |
| bandpass_a_iir_1893.so | bandpass_a_iir | Glame Bandpass Analog Filter | 1/1 | 2 |  | DUP | Dual Filter / Calf Filter (band-pass) |
| bandpass_iir_1892.so | bandpass_iir | Glame Bandpass Filter | 1/1 | 3 |  | DUP | Dual Filter / Calf Filter (band-pass) |
| bode_shifter_1431.so | bodeShifter | Bode frequency shifter | 1/2 | 1 | yes | DUP | Frequency Shifter (Bode single-sideband shifter) |
| bode_shifter_cv_1432.so | bodeShifterCV | Bode frequency shifter (CV) | 2/3 | 3 | yes | BLOCK | CV-controlled variant of the Bode shifter (control-rate modulated; Frequency Shifter covers it) |
| butterworth_1902.so | butthigh_iir | GLAME Butterworth Highpass | 1/1 | 2 |  | DUP | Dual Filter (high-pass) |
| butterworth_1902.so | buttlow_iir | GLAME Butterworth Lowpass | 1/1 | 2 |  | DUP | Dual Filter (low-pass) |
| butterworth_1902.so | bwxover_iir | Glame Butterworth X-over Filter | 1/2 | 2 |  | DUP | Crossover EQ / Calf X-Over 2 Band |
| chebstortion_1430.so | chebstortion | Chebyshev distortion | 1/1 | 1 |  | NEW | N10 Harmonic Generator |
| comb_1190.so | comb | Comb Filter | 1/1 | 2 |  | BLOCK | comb filter building block |
| comb_1887.so | comb_c | Comb delay line, cubic spline interpolation | 1/1 | 3 |  | BLOCK | raw comb delay line |
| comb_1887.so | comb_l | Comb delay line, linear interpolation | 1/1 | 3 |  | BLOCK | raw comb delay line |
| comb_1887.so | comb_n | Comb delay line, noninterpolating | 1/1 | 3 |  | BLOCK | raw comb delay line |
| comb_splitter_1411.so | combSplitter | Comb Splitter | 1/2 | 1 |  | BLOCK | comb-filter two-way splitter; novelty, no mixing use |
| const_1909.so | const | Constant Signal Generator | 1/1 | 1 |  | BLOCK | constant signal |
| crossover_dist_1404.so | crossoverDist | Crossover distortion | 1/1 | 2 |  | NEW | N13 Wave Folder and Fracture |
| dc_remove_1207.so | dcRemove | DC Offset Remover | 1/1 | 0 |  | NEW | N06 Restoration: Declip and DC |
| debug_1184.so | debug | Debug Plugin | 1/1 | 2 |  | BLOCK | debug |
| decay_1886.so | decay | Exponential signal decay | 1/1 | 1 |  | BLOCK | exponential decay, control/utility |
| decimator_1202.so | decimator | Decimator | 1/1 | 2 |  | DUP | Bitcrush / Calf Crusher |
| declip_1195.so | declip | Declipper | 1/1 | 0 |  | NEW | N06 Restoration: Declip and DC |
| delay_1898.so | delay_c | Simple delay line, cubic spline interpolation | 1/1 | 2 |  | BLOCK | raw delay line |
| delay_1898.so | delay_l | Simple delay line, linear interpolation | 1/1 | 2 |  | BLOCK | raw delay line |
| delay_1898.so | delay_n | Simple delay line, noninterpolating | 1/1 | 2 |  | BLOCK | raw delay line |
| delayorama_1402.so | delayorama | Delayorama | 1/1 | 11 |  | NEW | N12 Scatter Delay |
| diode_1185.so | diode | Diode Processor | 1/1 | 1 |  | NEW | N13 Wave Folder and Fracture |
| divider_1186.so | divider | Audio Divider (Suboctave Generator) | 1/1 | 1 |  | NEW | N16 Sub-Octave Divider |
| dj_eq_1901.so | dj_eq | DJ EQ | 2/2 | 3 | yes | NEW | N01 Isolator |
| dj_eq_1901.so | dj_eq_mono | DJ EQ (mono) | 1/1 | 3 | yes | NEW | N01 Isolator |
| dj_flanger_1438.so | djFlanger | DJ flanger | 1/1 | 4 |  | DUP | Flanger / Calf Flanger |
| dyson_compress_1403.so | dysonCompress | Dyson compressor | 1/1 | 4 |  | NEW | N03 SC Series Dynamics |
| fad_delay_1192.so | fadDelay | Fractionally Addressed Delay Line | 1/1 | 2 |  | BLOCK | raw delay line |
| fast_lookahead_limiter_1913.so | fastLookaheadLimiter | Fast Lookahead limiter | 2/2 | 3 | yes | DUP | Peak Limiter / Calf Limiter (lookahead) |
| flanger_1191.so | flanger | Flanger | 1/1 | 4 |  | DUP | Flanger |
| fm_osc_1415.so | fmOsc | FM Oscillator | 1/1 | 1 |  | BLOCK | FM oscillator driven by its input (control-style) |
| foldover_1213.so | foldover | Foldover distortion | 1/1 | 2 |  | NEW | N13 Wave Folder and Fracture |
| foverdrive_1196.so | foverdrive | Fast overdrive | 1/1 | 1 |  | NEW | N05 Valve Warmth |
| freq_tracker_1418.so | freqTracker | Frequency tracker | 1/1 | 1 |  | BLOCK | frequency tracker, control-like output |
| gate_1410.so | gate | Gate | 1/1 | 8 |  | DUP | Noise Gate / Calf Gate (old version of gate_1921) |
| gate_1921.so | gate | Gate | 1/1 | 8 |  | DUP | Noise Gate / Calf Gate (key filters, hold, range) |
| gate_1921.so | stereo_gate | Stereo Gate | 2/2 | 8 |  | DUP | Noise Gate / Calf Gate |
| giant_flange_1437.so | giantFlange | Giant flange | 1/1 | 7 |  | DUP | Flanger (very long delay range; reachable with Flanger plus Delay) |
| gong_1424.so | gong | Gong model | 1/1 | 27 |  | INSTR | physical-model gong, excited by its input (27 controls) |
| gong_beater_1439.so | gongBeater | Gong beater | 1/1 | 3 |  | INSTR | exciter for the gong model |
| gsm_1215.so | gsm | GSM simulator | 1/1 | 3 | yes | NEW | N09 Vinyl and Lo-Fi |
| gverb_1216.so | gverb | GVerb | 1/2 | 7 |  | NEW | N04 Room Reverbs |
| hard_limiter_1413.so | hardLimiter | Hard Limiter | 1/1 | 3 |  | DUP | Peak Limiter |
| harmonic_gen_1220.so | harmonicGen | Harmonic generator | 1/1 | 10 |  | NEW | N10 Harmonic Generator |
| hermes_filter_1200.so | hermesFilter | Hermes Filter | 1/1 | 52 |  | NEW | N11 Modulated Filter Lab |
| highpass_iir_1890.so | highpass_iir | Glame Highpass Filter | 1/1 | 2 |  | DUP | Dual Filter |
| hilbert_1440.so | hilbert | Hilbert transformer | 1/2 | 0 | yes | BLOCK | Hilbert transformer (quadrature pair), building block of shifters |
| imp_1199.so | imp | Impulse convolver | 1/1 | 3 | yes | DUP | GX ImpulseResponse / ampandir IR convolver |
| impulse_1885.so | impulse_fc | Nonbandlimited single-sample impulses (Frequency: Control) | 0/1 | 1 |  | BLOCK | impulse generator |
| inv_1429.so | inv | Inverter | 1/1 | 0 |  | DUP | Calf Stereo Tools / Amplifier (polarity) |
| karaoke_1409.so | karaoke | Karaoke | 2/2 | 1 |  | DUP | Stereo Matrix / Calf Stereo Tools (centre removal by L-R) |
| latency_1914.so | artificialLatency | Artificial latency | 1/1 | 1 | yes | DUP | Calf Compensation Delay |
| lcr_delay_1436.so | lcrDelay | L/C/R Delay | 2/2 | 11 |  | NEW | N08 Stereo Delay Lab |
| lowpass_iir_1891.so | lowpass_iir | Glame Lowpass Filter | 1/1 | 2 |  | DUP | Dual Filter |
| ls_filter_1908.so | lsFilter | LS Filter | 1/1 | 3 |  | DUP | EQ / GX Baxandall (shelf) |
| matrix_ms_st_1421.so | matrixMSSt | Matrix: MS to Stereo | 2/2 | 1 |  | DUP | Stereo Matrix / Calf Stereo Tools (M/S decode) |
| matrix_spatialiser_1422.so | matrixSpatialiser | Matrix Spatialiser | 2/2 | 1 |  | DUP | Stereo Enhancer |
| matrix_st_ms_1420.so | matrixStMS | Matrix: Stereo to MS | 2/2 | 0 |  | DUP | Stereo Matrix / Calf Stereo Tools (M/S encode) |
| mbeq_1197.so | mbeq | Multiband EQ | 1/1 | 15 | yes | DUP | Graphic EQ (15-band) |
| mod_delay_1419.so | modDelay | Modulatable delay | 2/1 | 1 |  | BLOCK | delay with audio-rate time input, building block |
| multivoice_chorus_1201.so | multivoiceChorus | Multivoice Chorus | 1/1 | 6 |  | DUP | Calf Multi Chorus / Chorus |
| notch_iir_1894.so | notch_iir | Mag's Notch Filter | 1/1 | 3 |  | DUP | GX BiQuad Filter / Calf Filter (notch) |
| phasers_1217.so | autoPhaser | Auto phaser | 1/1 | 5 |  | DUP | Phaser / Calf Phaser |
| phasers_1217.so | fourByFourPole | 4 x 4 pole allpass | 1/1 | 8 |  | DUP | Phaser (allpass network) |
| phasers_1217.so | lfoPhaser | LFO Phaser | 1/1 | 4 |  | DUP | Phaser / Calf Phaser |
| pitch_scale_1193.so | pitchScale | Pitch Scaler | 1/1 | 1 | yes | DUP | Granular Pitch Shifter / GX Detune |
| pitch_scale_1194.so | pitchScaleHQ | Higher Quality Pitch Scaler | 1/1 | 1 | yes | DUP | GX Detune (FFT pitch shift) |
| plate_1423.so | plate | Plate reverb | 1/2 | 3 |  | DUP | Plate Reverb |
| pointer_cast_1910.so | pointerCastDistortion | Pointer cast distortion | 1/1 | 2 |  | NEW | N13 Wave Folder and Fracture |
| rate_shifter_1417.so | rateShifter | Rate shifter | 1/1 | 1 |  | BLOCK | resampling rate shifter, building block |
| retro_flange_1208.so | retroFlange | Retro Flanger | 1/1 | 2 |  | DUP | Flanger |
| revdelay_1605.so | revdelay | Reverse Delay (5s max) | 1/1 | 5 |  | DUP | Calf Reverse Delay / GX ReverseDelay |
| ringmod_1188.so | ringmod_1i1o1l | Ringmod with LFO | 1/1 | 6 |  | DUP | Calf Ring Modulator / GX Ring Modulator |
| ringmod_1188.so | ringmod_2i1o | Ringmod with two inputs | 2/1 | 1 |  | DUP | Calf Ring Modulator (needs a second audio input) |
| satan_maximiser_1408.so | satanMaximiser | Barry's Satan Maximiser | 1/1 | 2 |  | DUP | Peak Limiter / Calf Psy Clipper / Calf Multiband Limiter |
| sc1_1425.so | sc1 | SC1 | 1/1 | 6 |  | NEW | N03 SC Series Dynamics |
| sc2_1426.so | sc2 | SC2 | 2/1 | 6 |  | NEW | N03 SC Series Dynamics |
| sc3_1427.so | sc3 | SC3 | 3/2 | 7 |  | NEW | N03 SC Series Dynamics |
| sc4_1882.so | sc4 | SC4 | 2/2 | 7 |  | NEW | N03 SC Series Dynamics |
| sc4m_1916.so | sc4m | SC4 mono | 1/1 | 7 |  | NEW | N03 SC Series Dynamics |
| se4_1883.so | se4 | SE4 | 2/2 | 7 |  | NEW | N03 SC Series Dynamics |
| shaper_1187.so | shaper | Wave shaper | 1/1 | 1 |  | DUP | Wave Shaper |
| sifter_1210.so | sifter | Signal sifter | 1/1 | 1 |  | BLOCK | sample sorter, novelty |
| sin_cos_1881.so | sinCos | Sine + cosine oscillator | 0/2 | 2 |  | BLOCK | quadrature oscillator |
| single_para_1203.so | singlePara | Single band parametric | 1/1 | 3 |  | DUP | GX Peak EQ / EQ |
| sinus_wavewrapper_1198.so | sinusWavewrapper | Sinus wavewrapper | 1/1 | 1 |  | NEW | N13 Wave Folder and Fracture |
| smooth_decimate_1414.so | smoothDecimate | Smooth Decimator | 1/1 | 2 |  | DUP | Bitcrush / Calf Crusher |
| split_1406.so | split | Mono to Stereo splitter | 1/2 | 0 |  | BLOCK | mono-to-stereo duplicator (routing) |
| step_muxer_1212.so | stepMuxer | Step Demuxer | 9/1 | 1 |  | BLOCK | 9-way step demultiplexer (control-driven routing) |
| surround_encoder_1401.so | surroundEncoder | Surround matrix encoder | 4/2 | 0 |  | BLOCK | surround matrix encoder |
| svf_1214.so | svf | State Variable Filter | 1/1 | 4 |  | DUP | Dual Filter / Calf Filter (state variable) |
| tape_delay_1211.so | tapeDelay | Tape Delay Simulation | 1/1 | 10 |  | DUP | Tape Echo / RE-201 style echo |
| transient_1206.so | transient | Transient mangler | 1/1 | 2 |  | DUP | Calf Transient Designer |
| triple_para_1204.so | triplePara | Triple band parametric with shelves | 1/1 | 15 |  | DUP | EQ / Calf Equalizer 5 Band |
| valve_1209.so | valve | Valve saturation | 1/1 | 2 |  | NEW | N05 Valve Warmth |
| valve_rect_1405.so | valveRect | Valve rectifier | 1/1 | 2 |  | NEW | N05 Valve Warmth |
| vocoder_1337.so | vocoder | Vocoder | 2/2 | 18 |  | DUP | Calf Vocoder |
| vynil_1905.so | vynil | VyNil (Vinyl Effect) | 2/2 | 5 |  | NEW | N09 Vinyl and Lo-Fi |
| wave_terrain_1412.so | waveTerrain | Wave Terrain Oscillator | 2/1 | 0 |  | BLOCK | wave-terrain oscillator |
| xfade_1915.so | xfade | Crossfade | 4/2 | 1 |  | BLOCK | crossfade, routing utility |
| xfade_1915.so | xfade4 | Crossfade (4 outs) | 4/4 | 1 |  | BLOCK | crossfade, 4 outputs, routing utility |
| zm1_1428.so | zm1 | z-1 | 1/1 | 0 |  | BLOCK | one-sample delay |

## cmt (Computer Music Toolkit): 64 plugins

BLOCK 42, DUP 13, NEW 5, INSTR 4

| Library | Label | Name | In/Out | Ctrl | Lat | Class | Existing unit / unit / reason |
|---|---|---|---|---|---|---|---|
| cmt.so | am | Amplitude Modulator | 2/1 | 0 |  | BLOCK | amplitude modulator, two audio inputs (Ring Modulator covers it) |
| cmt.so | amp_mono | Amplifier (Mono) | 1/1 | 1 |  | DUP | Amplifier |
| cmt.so | amp_stereo | Amplifier (Stereo) | 2/2 | 1 |  | DUP | Amplifier |
| cmt.so | analogue | Analogue Voice | 0/1 | 28 |  | INSTR | analogue-style monophonic voice (28 controls), needs a note/gate driver |
| cmt.so | bf2cube | Ambisonic Decoder (B-Format to Cube) | 4/8 | 0 |  | BLOCK | ambisonic decoder, 8 outputs |
| cmt.so | bf2quad | Ambisonic Decoder (B-Format to Quad) | 4/4 | 0 |  | BLOCK | ambisonic decoder, 4 outputs |
| cmt.so | bf2stereo | Ambisonic Decoder (B-Format to Stereo) | 4/2 | 0 |  | BLOCK | ambisonic decoder to stereo (only useful with the encoder, no surround workflow in the program) |
| cmt.so | bf_rotate_z | Ambisonic Rotation (B-Format, Horizontal) | 4/4 | 1 |  | BLOCK | ambisonic rotation |
| cmt.so | canyon_delay | Canyon Delay | 2/2 | 5 |  | NEW | N08 Stereo Delay Lab |
| cmt.so | compress_peak | Simple Compressor (Peak Envelope Tracking) | 1/1 | 4 |  | DUP | Compressor |
| cmt.so | compress_rms | Simple Compressor (RMS Envelope Tracking) | 1/1 | 4 |  | DUP | Compressor |
| cmt.so | delay_0.01s | Echo Delay Line (Maximum Delay 0.01s) | 1/1 | 2 |  | BLOCK | raw delay line |
| cmt.so | delay_0.1s | Echo Delay Line (Maximum Delay 0.1s) | 1/1 | 2 |  | BLOCK | raw delay line |
| cmt.so | delay_1s | Echo Delay Line (Maximum Delay 1s) | 1/1 | 2 |  | BLOCK | raw delay line |
| cmt.so | delay_5s | Echo Delay Line (Maximum Delay 5s) | 1/1 | 2 |  | BLOCK | raw delay line |
| cmt.so | delay_60s | Echo Delay Line (Maximum Delay 60s) | 1/1 | 2 |  | BLOCK | raw delay line |
| cmt.so | disintegrator | Disintegrator | 1/1 | 2 |  | NEW | N13 Wave Folder and Fracture |
| cmt.so | encode_bformat | Ambisonic Encoder (B-Format) | 1/4 | 3 |  | BLOCK | ambisonic encoder |
| cmt.so | encode_fmh | Ambisonic Encoder (FMH-Format) | 1/9 | 3 |  | BLOCK | ambisonic encoder (2nd order) |
| cmt.so | expand_peak | Simple Expander (Peak Envelope Tracking) | 1/1 | 4 |  | DUP | Noise Gate / Calf Gate / GX Expander |
| cmt.so | expand_rms | Simple Expander (RMS Envelope Tracking) | 1/1 | 4 |  | DUP | Noise Gate / Calf Gate / GX Expander |
| cmt.so | fbdelay_0.01s | Feedback Delay Line (Maximum Delay 0.01s) | 1/1 | 3 |  | BLOCK | raw feedback delay line |
| cmt.so | fbdelay_0.1s | Feedback Delay Line (Maximum Delay 0.1s) | 1/1 | 3 |  | BLOCK | raw feedback delay line |
| cmt.so | fbdelay_1s | Feedback Delay Line (Maximum Delay 1s) | 1/1 | 3 |  | BLOCK | raw feedback delay line |
| cmt.so | fbdelay_5s | Feedback Delay Line (Maximum Delay 5s) | 1/1 | 3 |  | BLOCK | raw feedback delay line |
| cmt.so | fbdelay_60s | Feedback Delay Line (Maximum Delay 60s) | 1/1 | 3 |  | BLOCK | raw feedback delay line |
| cmt.so | fmh2bf | FMH-Format to B-Format (Discards RSTUV Channels) | 9/4 | 0 |  | BLOCK | ambisonic format converter |
| cmt.so | fmh2oct | Ambisonic Decoder (FMH-Format to Octagon) | 9/8 | 0 |  | BLOCK | ambisonic decoder, 8 outputs |
| cmt.so | fmh_rotate_z | Ambisonic Rotation (FMH-Format, Horizontal) | 9/9 | 1 |  | BLOCK | ambisonic rotation |
| cmt.so | freeverb3 | Freeverb (Version 3) | 2/2 | 6 |  | DUP | GX Freeverb |
| cmt.so | grain_scatter | Granular Scatter Processor | 1/1 | 4 |  | NEW | N12 Scatter Delay |
| cmt.so | hard_gate | Hard Gate | 1/1 | 1 |  | DUP | Noise Gate |
| cmt.so | hpf | High Pass Filter (One Pole) | 1/1 | 1 |  | DUP | Dual Filter (one-pole high-pass) |
| cmt.so | identity_audio | Identity (Audio) | 1/1 | 0 |  | BLOCK | identity/test plugin |
| cmt.so | identity_control | Identity (Control) | 0/0 | 1 |  | BLOCK | identity/test plugin (control) |
| cmt.so | limit_peak | Simple Limiter (Peak Envelope Tracking) | 1/1 | 3 |  | DUP | Peak Limiter |
| cmt.so | limit_rms | Simple Limiter (RMS Envelope Tracking) | 1/1 | 3 |  | DUP | Peak Limiter / Calf Limiter |
| cmt.so | lofi | Lo Fi | 2/2 | 3 |  | NEW | N09 Vinyl and Lo-Fi |
| cmt.so | logistic | Logistic Map Control Generator | 0/1 | 2 |  | BLOCK | chaotic control-signal generator |
| cmt.so | lpf | Low Pass Filter (One Pole) | 1/1 | 1 |  | DUP | Dual Filter (one-pole low-pass) |
| cmt.so | mixer | Mixer (Stereo to Mono) | 2/1 | 0 |  | BLOCK | stereo-to-mono sum (Stereo Matrix covers it) |
| cmt.so | noise_source_white | Noise Source (White) | 0/1 | 1 |  | BLOCK | noise source |
| cmt.so | null_ai | Null (Audio Input) | 1/0 | 0 |  | BLOCK | null/debug |
| cmt.so | null_ao | Null (Audio Output) | 0/1 | 0 |  | BLOCK | null/debug |
| cmt.so | null_ci | Null (Control Input) | 0/0 | 1 |  | BLOCK | null/debug |
| cmt.so | null_co | Null (Control Output) | 0/0 | 0 |  | BLOCK | null/debug |
| cmt.so | organ | Organ | 0/1 | 20 |  | INSTR | additive/drawbar-style organ (20 controls) |
| cmt.so | peak | Peak Monitor | 1/0 | 0 |  | BLOCK | peak monitor, control output only |
| cmt.so | phasemod | Phase Modulated Voice | 0/1 | 45 |  | INSTR | phase-modulation (DX-style) voice, 45 controls |
| cmt.so | pink_full_frequency | Pink Noise (full frequency range) | 0/1 | 0 |  | BLOCK | noise source |
| cmt.so | pink_interpolated_audio | Pink Noise (Interpolated) | 0/1 | 1 |  | BLOCK | noise source |
| cmt.so | pink_sh | Pink Noise (sample and hold) | 0/1 | 1 |  | BLOCK | noise source (sample and hold) |
| cmt.so | sine_faaa | Sine Oscillator (Freq:audio, Amp:audio) | 2/1 | 0 |  | BLOCK | oscillator |
| cmt.so | sine_faac | Sine Oscillator (Freq:audio, Amp:control) | 1/1 | 1 |  | BLOCK | oscillator |
| cmt.so | sine_fcaa | Sine Oscillator (Freq:control, Amp:audio) | 1/1 | 1 |  | BLOCK | oscillator |
| cmt.so | sine_fcac | Sine Oscillator (Freq:control, Amp:control) | 0/1 | 2 |  | BLOCK | oscillator |
| cmt.so | sledgehammer | Dynamic Sledgehammer | 2/1 | 3 |  | BLOCK | odd dynamic modulator between two audio inputs (carrier/modulator); not a mixing tool |
| cmt.so | syndrum | Syn Drum | 0/1 | 5 |  | INSTR | synthetic drum voice (triggered) |
| cmt.so | track_max_peak | Envelope Tracker (Maximum Peak) | 1/0 | 1 |  | BLOCK | envelope tracker, control output |
| cmt.so | track_max_rms | Envelope Tracker (Maximum RMS) | 1/0 | 1 |  | BLOCK | envelope tracker, control output |
| cmt.so | track_peak | Envelope Tracker (Peak) | 1/0 | 1 |  | BLOCK | envelope tracker, control output |
| cmt.so | track_rms | Envelope Tracker (RMS) | 1/0 | 1 |  | BLOCK | envelope tracker, control output |
| cmt.so | vcf303 | VCF 303 | 1/1 | 5 |  | NEW | N11 Modulated Filter Lab |
| cmt.so | wshape_sine | Wave Shaper (Sine-Based) | 1/1 | 1 |  | DUP | Wave Shaper (a sine curve is one shape of it) |

## caps (C* Audio Plugin Suite): 39 plugins

BLOCK 7, DUP 19, NEW 11, INSTR 2

| Library | Label | Name | In/Out | Ctrl | Lat | Class | Existing unit / unit / reason |
|---|---|---|---|---|---|---|---|
| caps.so | AmpIII | C* AmpIII - Tube amp | 1/1 | 3 | yes | NEW | N17 CAPS Tube Amps |
| caps.so | AmpIV | C* AmpIV - Tube amp + tone controls | 1/1 | 7 | yes | NEW | N17 CAPS Tube Amps |
| caps.so | AmpV | C* AmpV - Tube amp | 1/1 | 5 | yes | NEW | N17 CAPS Tube Amps |
| caps.so | AmpVTS | C* AmpVTS - Tube amp + Tone stack | 1/1 | 7 | yes | NEW | N17 CAPS Tube Amps |
| caps.so | AutoWah | C* AutoWah - Resonant envelope-following filter | 1/1 | 3 |  | DUP | Calf Envelope Filter / GX Wah (envelope follower into resonant band-pass) |
| caps.so | CEO | C* CEO - Chief Executive Oscillator | 0/1 | 3 |  | BLOCK | oscillator (sine/click metronome-style generator) |
| caps.so | CabinetI | C* CabinetI - Loudspeaker cabinet emulation | 1/1 | 2 |  | DUP | GX Cabinet / Amp Impulse / ampandir IR |
| caps.so | CabinetII | C* CabinetII - Refined loudspeaker cabinet emulation | 1/1 | 2 |  | DUP | GX Cabinet / Amp Impulse / ampandir IR |
| caps.so | ChorusI | C* ChorusI - Mono chorus/flanger | 1/1 | 6 |  | DUP | Chorus / Calf Multi Chorus |
| caps.so | ChorusII | C* ChorusII - Mono chorus/flanger modulated by a fractal | 1/1 | 6 |  | DUP | Chorus / Calf Multi Chorus (fractal LFO is a small variation) |
| caps.so | Click | C* Click - Metronome | 0/1 | 3 |  | BLOCK | metronome click generator (the program has its own metronome) |
| caps.so | Clip | C* Clip - Hard clipper, 8x oversampled | 1/1 | 1 | yes | DUP | Wave Shaper / Calf Psy Clipper (hard clip, 8x oversampled) |
| caps.so | Compress | C* Compress - Mono compressor | 1/1 | 6 |  | DUP | Compressor / Calf Mono Compressor |
| caps.so | Dirac | C* Dirac - One-sample impulse generator | 0/1 | 3 |  | BLOCK | impulse generator (test signal) |
| caps.so | Eq | C* Eq - 10-band equalizer | 1/1 | 10 |  | DUP | Graphic EQ (10 band) |
| caps.so | Eq2x2 | C* Eq2x2 - stereo 10-band equalizer | 2/2 | 10 |  | DUP | Graphic EQ (10 band, stereo) |
| caps.so | HRTF | C* HRTF - Head-related transfer function at elevation 0 | 1/2 | 1 |  | NEW | N15 Binaural Pan |
| caps.so | JVRev | C* JVRev - Stanford-style reverb from STK | 1/2 | 2 |  | NEW | N04 Room Reverbs |
| caps.so | Lorenz | C* Lorenz - The sound of a Lorenz attractor | 0/1 | 5 |  | INSTR | chaos-attractor sound source (drones/noise textures) |
| caps.so | Narrower | C* Narrower - Stereo image width reduction | 2/2 | 1 |  | DUP | Stereo Enhancer / Calf Stereo Tools |
| caps.so | Pan | C* Pan - Pan and width | 1/2 | 4 |  | DUP | Calf Stereo Tools / Stereo Matrix (pan + width) |
| caps.so | PhaserI | C* PhaserI - Mono phaser | 1/1 | 4 |  | DUP | Phaser / Calf Phaser |
| caps.so | PhaserII | C* PhaserII - Mono phaser modulated by a Lorenz fractal | 1/1 | 4 |  | DUP | Phaser / Calf Phaser (fractal LFO) |
| caps.so | Plate | C* Plate - Versatile plate reverb | 1/2 | 4 |  | DUP | Plate Reverb / GX Plate Reverb (Dattorro) / Calf Reverb |
| caps.so | Plate2x2 | C* Plate2x2 - Versatile plate reverb, stereo inputs | 2/2 | 4 |  | DUP | Plate Reverb (stereo-in variant) |
| caps.so | PreampIII | C* PreampIII - Tube preamp emulation | 1/1 | 2 | yes | NEW | N17 CAPS Tube Amps |
| caps.so | PreampIV | C* PreampIV - Tube preamp emulation + tone controls | 1/1 | 6 | yes | NEW | N17 CAPS Tube Amps |
| caps.so | Roessler | C* Roessler - The sound of a Roessler attractor | 0/1 | 5 |  | INSTR | chaos-attractor sound source (drones/noise textures) |
| caps.so | Scape | C* Scape - Stereo delay + Filters | 1/2 | 5 |  | NEW | N08 Stereo Delay Lab |
| caps.so | Sin | C* Sin - Sine wave generator | 0/1 | 2 |  | BLOCK | sine generator |
| caps.so | StereoChorusI | C* StereoChorusI - Stereo chorus/flanger | 1/2 | 7 |  | DUP | Chorus / Calf Multi Chorus |
| caps.so | StereoChorusII | C* StereoChorusII - Stereo chorus/flanger modulated by a fractal | 1/2 | 6 |  | DUP | Chorus / Calf Multi Chorus (fractal LFO) |
| caps.so | SweepVFI | C* SweepVFI - Resonant filter swept by a Lorenz fractal | 1/1 | 7 |  | NEW | N11 Modulated Filter Lab |
| caps.so | SweepVFII | C* SweepVFII - Resonant filter, f and Q swept by a Lorenz fractal | 1/1 | 11 |  | NEW | N11 Modulated Filter Lab |
| caps.so | ToneStack | C* ToneStack - Tone stack emulation | 1/1 | 4 |  | DUP | GX Tonestack (amp.tonestack) |
| caps.so | ToneStackLT | C* ToneStackLT - Tone stack emulation, lattice filter 44.1 | 1/1 | 3 |  | DUP | GX Tonestack (lattice-filter variant) |
| caps.so | VCOd | C* VCOd - Double VCO with detune and hard sync options | 0/1 | 9 |  | BLOCK | double VCO oscillator with sync (synth building block; instruments crates cover voices) |
| caps.so | VCOs | C* VCOs - Virtual 'analogue' oscillator | 0/1 | 4 |  | BLOCK | oscillator |
| caps.so | White | C* White - White noise generator | 0/1 | 1 |  | BLOCK | white noise source |

## tap (Tom Szilagyi Audio Plugins): 19 plugins

BLOCK 1, DUP 10, NEW 8, INSTR 0

| Library | Label | Name | In/Out | Ctrl | Lat | Class | Existing unit / unit / reason |
|---|---|---|---|---|---|---|---|
| tap_autopan.so | tap_autopan | TAP AutoPanner | 2/2 | 3 |  | DUP | Calf Pulsator / Tremolo (auto-pan) |
| tap_chorusflanger.so | tap_chorusflanger | TAP Chorus/Flanger | 2/2 | 7 |  | DUP | Chorus / Flanger |
| tap_deesser.so | tap_deesser | TAP DeEsser | 1/1 | 4 |  | DUP | De-esser / Calf Deesser |
| tap_doubler.so | tap_doubler | TAP Fractal Doubler | 2/2 | 8 |  | NEW | N07 Fractal Doubler |
| tap_dynamics_m.so | tap_dynamics_m | TAP Dynamics (M) | 1/1 | 5 |  | NEW | N02 TAP Dynamics |
| tap_dynamics_st.so | tap_dynamics_st | TAP Dynamics (St) | 2/2 | 6 |  | NEW | N02 TAP Dynamics |
| tap_echo.so | tap_stereo_echo | TAP Stereo Echo | 2/2 | 10 |  | DUP | GX Stereo Echo / Delay / Calf Vintage Delay |
| tap_eq.so | tap_equalizer | TAP Equalizer | 1/1 | 16 |  | DUP | EQ / Calf Equalizer 8 Band |
| tap_eqbw.so | tap_equalizer_bw | TAP Equalizer/BW | 1/1 | 24 |  | DUP | EQ / Calf Equalizer 8 Band |
| tap_limiter.so | tap_limiter | TAP Scaling Limiter | 1/1 | 2 | yes | DUP | Peak Limiter / Calf Limiter |
| tap_pinknoise.so | tap_pinknoise | TAP Pink/Fractal Noise | 1/1 | 3 |  | BLOCK | pink noise mixer/generator |
| tap_pitch.so | tap_pitch | TAP Pitch Shifter | 1/1 | 4 | yes | DUP | Granular Pitch Shifter / GX Detune |
| tap_reflector.so | tap_reflector | TAP Reflector | 1/1 | 3 |  | NEW | N14 Vibrato and Doppler |
| tap_reverb.so | tap_reverb | TAP Reverberator | 2/2 | 8 |  | NEW | N04 Room Reverbs |
| tap_rotspeak.so | tap_rotspeak | TAP Rotary Speaker | 2/2 | 4 | yes | DUP | Calf Rotary Speaker |
| tap_sigmoid.so | tap_sigmoid | TAP Sigmoid Booster | 1/1 | 2 |  | NEW | N05 Valve Warmth |
| tap_tremolo.so | tap_tremolo | TAP Tremolo | 1/1 | 3 |  | DUP | Tremolo |
| tap_tubewarmth.so | tap_tubewarmth | TAP TubeWarmth | 1/1 | 2 |  | NEW | N05 Valve Warmth |
| tap_vibrato.so | tap_vibrato | TAP Vibrato | 1/1 | 4 | yes | NEW | N14 Vibrato and Doppler |

## Proposed units (NEW), with source plugins

### N01 Isolator (wave 1)

- Sources: dj_eq_1901.so `dj_eq` (2 in/2 out, 3 ctrl); dj_eq_1901.so `dj_eq_mono` (1 in/1 out, 3 ctrl).
- What it does: 3-band DJ isolator: low/mid/high each from -70 dB (kill) to +6 dB, steep crossovers.
- Controls / channels: 3 controls; stereo (and mono variant = channel count).
- Special needs: latency (crossover filters, flagged by the plugin).
- Faceplate identity: 90s DJ club mixer, rotary isolator section.

### N02 TAP Dynamics (wave 1)

- Sources: tap_dynamics_m.so `tap_dynamics_m` (1 in/1 out, 5 ctrl); tap_dynamics_st.so `tap_dynamics_st` (2 in/2 out, 6 ctrl).
- What it does: Compressor/limiter/expander/gate driven by 15 selectable transfer curves (the 'Function' knob), attack/release, offset and makeup gain; stereo version has 3 stereo-link modes.
- Controls / channels: 5 controls (mono), 6 (stereo: + stereo mode); mono and stereo.
- Special needs: none.
- Faceplate identity: 90s DSP dynamics rack with a transfer-curve display.

### N03 SC Series Dynamics (wave 1)

- Sources: dyson_compress_1403.so `dysonCompress` (1 in/1 out, 4 ctrl); sc1_1425.so `sc1` (1 in/1 out, 6 ctrl); sc2_1426.so `sc2` (2 in/1 out, 6 ctrl); sc3_1427.so `sc3` (3 in/2 out, 7 ctrl); sc4_1882.so `sc4` (2 in/2 out, 7 ctrl); sc4m_1916.so `sc4m` (1 in/1 out, 7 ctrl); se4_1883.so `se4` (2 in/2 out, 7 ctrl).
- What it does: Steve Harris feed-forward compressors with RMS/peak blend, soft knee and makeup, plus the SE4 expander and the Dyson peak compressor. Modes: SC1 (mono), SC2 (with key input), SC3 (two channels + chain balance), SC4 (stereo, RMS/peak), SE4 (expander), Dyson (auto-level squash). Honest note: functionally close to the existing compressors; the value is the character (RMS/peak slider, sidechain key), so it is a medium priority.
- Controls / channels: 6-7 controls per mode (Dyson 4); mono/stereo by mode.
- Special needs: SC2/SC3 take a sidechain key input (engine already routes keys to built-ins).
- Faceplate identity: late-80s 1U studio compressor/expander, grey front, VU strip.

### N04 Room Reverbs (wave 1)

- Sources: caps.so `JVRev` (1 in/2 out, 2 ctrl); gverb_1216.so `gverb` (1 in/2 out, 7 ctrl); tap_reverb.so `tap_reverb` (2 in/2 out, 8 ctrl).
- What it does: Three distinct algorithmic reverbs under one Algorithm selector: GVerb (room size/RT60/damping/bandwidth, early and tail levels), JVRev (Stanford/STK, T60 + blend), TAP Reverberator (43 impulse-derived room types with comb/allpass/band-pass switches, decay, enhanced stereo). Plate/Freeverb variants of the sets are DUP and left out.
- Controls / channels: GVerb 7, JVRev 2, TAP 8; mono in -> stereo out (TAP: stereo in).
- Special needs: none (TAP types are large lookup tables).
- Faceplate identity: 90s digital multi-effect rack, reverb page with algorithm names.

### N05 Valve Warmth (wave 1)

- Sources: foverdrive_1196.so `foverdrive` (1 in/1 out, 1 ctrl); tap_sigmoid.so `tap_sigmoid` (1 in/1 out, 2 ctrl); tap_tubewarmth.so `tap_tubewarmth` (1 in/1 out, 2 ctrl); valve_1209.so `valve` (1 in/1 out, 2 ctrl); valve_rect_1405.so `valveRect` (1 in/1 out, 2 ctrl).
- What it does: Soft saturation family: Valve (level + character), Valve Rectifier (sag + distortion), TubeWarmth (drive + tape/tube blend), Sigmoid Booster (pre/post gain around a sigmoid), Fast Overdrive. One Mode selector, shared drive/mix surface. Honest note: partly overlaps Calf Saturator/Tape Simulator; the distinct part is rectifier sag and the TubeWarmth blend.
- Controls / channels: 1-2 controls each; mono (process per channel).
- Special needs: none.
- Faceplate identity: 50s-60s tube line-amplifier / channel preamp.

### N06 Restoration: Declip and DC (wave 1)

- Sources: dc_remove_1207.so `dcRemove` (1 in/1 out, 0 ctrl); declip_1195.so `declip` (1 in/1 out, 0 ctrl).
- What it does: Declipper (repairs hard-clipped peaks by interpolation, no controls) and DC offset remover. Both are pure repair tools with no equivalent in the program.
- Controls / channels: 0 controls each; mono.
- Special needs: none (declip is look-ahead free in the source).
- Faceplate identity: 70s broadcast restoration box, plain utilitarian panel.

### N07 Fractal Doubler (wave 1)

- Sources: tap_doubler.so `tap_doubler` (2 in/2 out, 8 ctrl).
- What it does: TAP Fractal Doubler: automatic double tracking, two delays with fractal time/pitch wandering, dry and wet each with their own stereo position.
- Controls / channels: 8 controls; stereo.
- Special needs: none.
- Faceplate identity: 60s studio ADT (artificial double tracking) box.

### N08 Stereo Delay Lab (wave 1)

- Sources: caps.so `Scape` (1 in/2 out, 5 ctrl); cmt.so `canyon_delay` (2 in/2 out, 5 ctrl); lcr_delay_1436.so `lcrDelay` (2 in/2 out, 11 ctrl).
- What it does: Three stereo delays with their own character under one Mode selector: L/C/R (three taps with level, feedback, damping, spread), Canyon (cross-fed left-to-right and right-to-left times and feedbacks, low-pass in the loop), Scape (tempo-synced stereo delay with a filter bank and fractal wobble, BPM + divider). Tape/stereo echo of the sets are DUP.
- Controls / channels: L/C/R 11, Canyon 5, Scape 5; stereo (Scape mono in -> stereo out).
- Special needs: Scape wants the transport tempo (BPM link).
- Faceplate identity: 80s studio digital delay rack.

### N09 Vinyl and Lo-Fi (wave 2)

- Sources: cmt.so `lofi` (2 in/2 out, 3 ctrl); gsm_1215.so `gsm` (1 in/1 out, 3 ctrl); vynil_1905.so `vynil` (2 in/2 out, 5 ctrl).
- What it does: Record/lo-fi degradations: VyNil (year, RPM, surface warp, crackle, wear), Lo Fi (crackle, power-supply overload, op-amp bandwidth) and GSM codec simulator (passes, bit-error rate). Mode selector.
- Controls / channels: VyNil 5, Lo Fi 3, GSM 3; stereo (GSM mono).
- Special needs: GSM reports latency (codec frame).
- Faceplate identity: 70s broadcast vinyl restoration box (inverse: the dirt generator) with a 78/33 RPM turntable look.

### N10 Harmonic Generator (wave 2)

- Sources: chebstortion_1430.so `chebstortion` (1 in/1 out, 1 ctrl); harmonic_gen_1220.so `harmonicGen` (1 in/1 out, 10 ctrl).
- What it does: Harmonic Generator: ten sliders set the level (positive or negative) of the fundamental and harmonics 2 to 10 via Chebyshev polynomials; plus Chebyshev distortion (one drive knob). A different exciter: the user sculpts the harmonic spectrum.
- Controls / channels: 10 controls (+1); mono.
- Special needs: none.
- Faceplate identity: 70s lab harmonic synthesizer / bench enhancer.

### N11 Modulated Filter Lab (wave 2)

- Sources: caps.so `SweepVFI` (1 in/1 out, 7 ctrl); caps.so `SweepVFII` (1 in/1 out, 11 ctrl); cmt.so `vcf303` (1 in/1 out, 5 ctrl); hermes_filter_1200.so `hermesFilter` (1 in/1 out, 52 ctrl).
- What it does: Filters moved by something unusual: Sweep VF I and II (resonant filter swept by a Lorenz fractal, mode, depth per axis, Q too in II), VCF 303 (TB-303 style diode-ladder resonant low-pass with trigger, envelope mod, decay) and Hermes Filter (two LFOs, two oscillators, sequenced filter, 52 controls). Calf Filterclavier/Envelope Filter and the Wah units do not cover chaos modulation or 303 envelope.
- Controls / channels: SweepVF 7/11, VCF303 5, Hermes 52; mono.
- Special needs: VCF303 trigger is a toggle control (note-gated by a MIDI/trigger map later).
- Faceplate identity: 80s analogue modular filter / acid-bass box.

### N12 Scatter Delay (wave 2)

- Sources: cmt.so `grain_scatter` (1 in/1 out, 4 ctrl); delayorama_1402.so `delayorama` (1 in/1 out, 11 ctrl).
- What it does: Texture delays: Delayorama (many randomized taps: number, first delay, range, change, randomness) and Granular Scatter (density, scatter, grain length/attack). Sound-design, not a plain echo.
- Controls / channels: Delayorama 11, Scatter 4; mono.
- Special needs: none.
- Faceplate identity: 90s digital multi-effect rack, 'ambient' page.

### N13 Wave Folder and Fracture (wave 2)

- Sources: cmt.so `disintegrator` (1 in/1 out, 2 ctrl); crossover_dist_1404.so `crossoverDist` (1 in/1 out, 2 ctrl); diode_1185.so `diode` (1 in/1 out, 1 ctrl); foldover_1213.so `foldover` (1 in/1 out, 2 ctrl); pointer_cast_1910.so `pointerCastDistortion` (1 in/1 out, 2 ctrl); sinus_wavewrapper_1198.so `sinusWavewrapper` (1 in/1 out, 1 ctrl).
- What it does: Waveshaping family with its own sounds: Foldover (drive+skew), Sinus Wavewrapper (sine fold), Crossover distortion (dead-zone, smoothing), Diode (half-wave), Pointer-cast (bit-corrupting), Disintegrator (random sample drop). Mode selector. Wave Shaper (drawn curve) is DUP only for the plain curves.
- Controls / channels: 1-2 controls each; mono.
- Special needs: none.
- Faceplate identity: 80s industrial rack, small fuzz-box styled in an 80s studio rack.

### N14 Vibrato and Doppler (wave 2)

- Sources: tap_reflector.so `tap_reflector` (1 in/1 out, 3 ctrl); tap_vibrato.so `tap_vibrato` (1 in/1 out, 4 ctrl).
- What it does: TAP Vibrato (pure pitch modulation: frequency, depth, dry/wet) and TAP Reflector (moving-reflector Doppler fragments). The program has tremolo and chorus but no true vibrato.
- Controls / channels: Vibrato 4, Reflector 3; mono.
- Special needs: Vibrato reports latency (pitch-mod delay line).
- Faceplate identity: 60s rotary-and-vibrato effects box (Leslie-era stage unit).

### N15 Binaural Pan (wave 2)

- Sources: caps.so `HRTF` (1 in/2 out, 1 ctrl).
- What it does: CAPS HRTF: places a mono source on the horizontal plane (-36..+36 steps) using head-related impulse responses at elevation 0, for headphones.
- Controls / channels: 1 control; mono in, stereo out.
- Special needs: none.
- Faceplate identity: 70s dummy-head binaural studio panner.

### N16 Sub-Octave Divider (wave 2)

- Sources: divider_1186.so `divider` (1 in/1 out, 1 ctrl).
- What it does: Audio divider (suboctave generator): flip-flop division by 1-8 of the input for fat synth-bass layers. Not available elsewhere (Bass Booster is EQ-like).
- Controls / channels: 1 control; mono.
- Special needs: none.
- Faceplate identity: 70s octave-divider guitar/bass pedal.

### N17 CAPS Tube Amps (wave 3)

- Sources: caps.so `AmpIII` (1 in/1 out, 3 ctrl); caps.so `AmpIV` (1 in/1 out, 7 ctrl); caps.so `AmpV` (1 in/1 out, 5 ctrl); caps.so `AmpVTS` (1 in/1 out, 7 ctrl); caps.so `PreampIII` (1 in/1 out, 2 ctrl); caps.so `PreampIV` (1 in/1 out, 6 ctrl).
- What it does: CAPS AmpIII, AmpIV, AmpV and AmpVTS (tube amp stages, AmpVTS with the tone-stack selector) and PreampIII/IV (tube preamps with tone controls). Mode selector. Overlaps the 97 Guitarix amps/preamps; the CAPS voicing is its own character, so this is last and optional.
- Controls / channels: AmpIII 3, AmpIV 7, AmpV 5, AmpVTS 7, PreampIII 2, PreampIV 6; mono.
- Special needs: oversampling latency flagged.
- Faceplate identity: 60s tube guitar preamp head.

## Recommended porting order

### Wave 1

| # | Unit | Plugins | Why here |
|---|---|---|---|
| N01 | Isolator | 2 | tiny, high mixing value (kill isolator), no equivalent |
| N02 | TAP Dynamics | 2 | curve-driven dynamics, distinct from every compressor present |
| N03 | SC Series Dynamics | 7 | six plugins in one unit; sidechain-capable workhorse family |
| N04 | Room Reverbs | 3 | three classic reverbs; reverb is the most used effect |
| N05 | Valve Warmth | 5 | cheap saturation staples, 5 plugins one surface |
| N06 | Restoration: Declip and DC | 2 | unique repair tools, almost no code |
| N07 | Fractal Doubler | 1 | vocal doubling missing from the program |
| N08 | Stereo Delay Lab | 3 | three characterful delays, one unit |

### Wave 2

| # | Unit | Plugins | Why here |
|---|---|---|---|
| N09 | Vinyl and Lo-Fi | 3 | 6 plugin variants of dirt/lo-fi; 70s broadcast look |
| N10 | Harmonic Generator | 2 | sculptable harmonics, distinct exciter |
| N11 | Modulated Filter Lab | 4 | 4 plugins, chaos/303 modulation not covered |
| N12 | Scatter Delay | 2 | sound-design delays |
| N13 | Wave Folder and Fracture | 6 | 6 distortion characters in one unit |
| N14 | Vibrato and Doppler | 2 | true vibrato missing |
| N15 | Binaural Pan | 1 | binaural headphone panner |
| N16 | Sub-Octave Divider | 1 | octave-divider bass tool |

### Wave 3

| # | Unit | Plugins | Why here |
|---|---|---|---|
| N17 | CAPS Tube Amps | 6 | optional: overlaps Guitarix amps |

Total: 17 units absorbing 52 plugins; 91 DUP and 83 BLOCK plugins are deliberately not ported; 8 INSTR are listed below.

## INSTR (instruments and generators, separate from the effect port)

- caps.so `Lorenz` (C* Lorenz - The sound of a Lorenz attractor, 5 ctrl): chaos-attractor sound source (drones/noise textures)
- caps.so `Roessler` (C* Roessler - The sound of a Roessler attractor, 5 ctrl): chaos-attractor sound source (drones/noise textures)
- cmt.so `analogue` (Analogue Voice, 28 ctrl): analogue-style monophonic voice (28 controls), needs a note/gate driver
- cmt.so `organ` (Organ, 20 ctrl): additive/drawbar-style organ (20 controls)
- cmt.so `phasemod` (Phase Modulated Voice, 45 ctrl): phase-modulation (DX-style) voice, 45 controls
- cmt.so `syndrum` (Syn Drum, 5 ctrl): synthetic drum voice (triggered)
- gong_1424.so `gong` (Gong model, 27 ctrl): physical-model gong, excited by its input (27 controls)
- gong_beater_1439.so `gongBeater` (Gong beater, 3 ctrl): exciter for the gong model

Suggestion: port INSTR later as native instruments only if the existing instrument crates lack them; the organ, phase-modulation voice and gong are the only ones with musical value, chaos oscillators (Lorenz, Roessler) are sound-design curiosities. Oscillators/noise/click in BLOCK are covered by the existing instrument and test-signal tools.
