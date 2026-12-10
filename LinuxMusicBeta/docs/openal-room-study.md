# OpenAL Soft study for the global room

Study of OpenAL Soft (commit f9745d2, 2026-12-05) for the "room" design: per-instrument early
reflections from the instrument's stage position, one shared late tail per project, up to 4 virtual
microphones per acoustic instrument, rooms chosen by name.

Local copy: `refs/openal-soft/` (repo root of LinuxMusic, shallow clone, ~9.9 MB, git-excluded
locally via `.git/info/exclude`). All paths below are relative to it. Line numbers are for that commit.

Legend: **[fact]** read in the code; **[guess]** my inference or memory of the literature, to be
verified before relying on it.

## 1. Licence and encumbrance

- OpenAL Soft is LGPL (the library, `COPYING`: GNU Library GPL v2; file headers say "or any later
  version"). The reverb header names Chris Robinson and Christopher Fitzgerald (`alc/effects/reverb.cpp:1-19`).
  `README.md:121` credits Creative Labs for the original source base.
- Our rule: study, then reimplement from the description of the algorithm, never copy code or
  tables transcribed from the source. Constants that follow from physics or from published
  literature (speed of sound 343.3 m/s, -60 dB definition of T60, Householder matrices) are not
  copyrightable, but do not copy their lists of "average room" delay lengths either: derive our own.
- EAX/EFX history **[guess, from memory]**: EAX reverb is Creative's API/parameter model, EFX is
  an OpenAL extension defined by Creative. Not known to me to be patent-encumbered at the algorithm
  level (the structure is Gerzon/Jot/Schroeder lineage, all old, with expired patents; Schroeder's
  and Moorer's designs are decades old). I have not done a patent search; the safe route is
  to implement the published, physically derived structures (FDN, image-source) and not mimic the
  EAX parameter set. The name "EAX" and the preset names are Creative trade dress; do not use them.
- `include/AL/efx-presets.h` has no licence header at all. **[fact]** It is Creative's preset list
  as distributed with EFX. Its status is unclear, so do not ship those 113 numeric tables or their
  names (GENERIC, PADDEDCELL, CONCERTHALL, ...). Use them only as a sanity reference for what
  order of magnitude of RT60 / HF ratio a type of room has (e.g. concert hall ~3.9 s, 0.7 HF ratio).
  The numbers are also game-oriented and often exaggerated (HANGAR 10 s, DOME_SAINTPAULS 10.5 s),
  and they are not measured data. Our named rooms should be built from physical data
  (dimensions + materials) that we define ourselves (section 5).

## 2. What OpenAL Soft contains, algorithm by algorithm

### 2.1 Reverb effect (`alc/effects/reverb.cpp`, 1928 lines)

**Structure [fact]**: a 4-line "A-format" (tetrahedral) design operating on a first-order ambisonic
signal. The effect is an aux send: the source signal, after per-source send gain/filters, enters the
effect; output is B-format panned to the main mix.

Pipeline per block (`processEarly` 1588, `processLate` 1727):

1. Input (4 channels derived from B-format via `B2A` matrix, line 118) goes through 4 decorrelating
   taps from one shared delay line (`EARLY_TAP_LENGTHS`, 212; tap time = `(length*density_mult +
   ReflectionsDelay)`; `updateDelayLine` 1104). Then a master LP/HP (biquad high/low shelf, 1235-1250).
2. `Allpass4` (404, 1538): 4 independent Schroeder all-pass lines, coefficient `diffusion^2/sqrt2`
   (line 975), lengths `EARLY_ALLPASS_LENGTHS` (222) ~0.5-0.65 ms scaled by density.
3. "Secondary reflections": the signals are written *reflected* (line i <-> N-1-i, "spatially
   opposite" lines) into `EarlyReflections::Delay` and read back with lengths `EARLY_LINE_LENGTHS`
   (248) and gain `Coeff = 0.001^(len/decayTime)` (990-992). Comment 140-250 gives the derivation: for
   a source and listener at random positions along a dimension d_a, the primary and opposite
   reflections' delays sum to 2*d_a/c, so mirrored lines are spaced by 2*(r_a - R). That is the
   whole "early reflection model": **statistical, not geometric**.
4. Output of the first stage is passed through the 4x4 orthogonal `VectorScatter` (1432, see below)
   and written to the late-line input (`mLateDelayIn`).
5. Late: a 4-line FDN with modulated (cubic-interpolated, `Modulation` 462, 999) feedback delays
   `LATE_LINE_LENGTHS` (275, 9.7-19.4 ms at 5 m reference, scaled by density), per-line T60 filter
   (`T60Filter` 413, 957) and a Gerzon vector all-pass (`VecAllpass` 395, 1482) acting as the
   diffusion stage, with the scatter matrix as the feedback matrix. Late output is multiplied with
   the matrix `LateA2B` (143) into B-format.

**Equations / constants worth noting [fact]**:
- Decay coefficient for a path of length L seconds: `g = 0.001^(L/T60)` (`CalcDecayCoeff` 888) =
  Jot's per-delay-line attenuation rule.
- Three-band T60: mid gain `g_mid`, plus a **low shelf** and **high shelf** per line with gains
  `g_LF/g_mid`, `g_HF/g_mid` at reference frequencies `LFReference` and `HFReference`
  (defaults in presets 250 Hz and 5 kHz) (`T60Filter::calcCoeffs` 957). Decay times are
  `T60*DecayLFRatio` / `T60*DecayHFRatio`, clamped to 0.1-20 s (81-82, 1262-1272).
- HF decay limited by air absorption: `HF ratio <= 1 / (c * decayLength(airAbsGainHF, T60))`
  (`CalcLimitedHfRatio` 937). I.e. T60_HF cannot exceed the time at which air alone would have
  absorbed 60 dB at the HF reference; sensible and physical. Air absorption gain default
  0.99426 per metre at HF ref (-0.05 dB/m, `core/context.h:32`).
- Density gain compensation: `sqrt(1 - a^2)` where `a` is the decay coefficient of the average
  late-line length (`CalcDensityGain` 899, 1058). Energy-normalises the input to the recursive
  stage (area under the squared exponential decay). Good, general trick; the weighted decay time over
  the 3 bands is used as `T60` input (1051-1057).
- Diffusion maps to a rotation: matrix `[x y -y y; -y x y y; y -y x y; -y -y -y x]` with
  `t = diffusion*atan(sqrt3)`, `x = cos t`, `y = sin t / sqrt3` (922-933, 1400-1420). At
  diffusion 0 it is the identity (no scattering), at 1 it is the maximum-mixing orthogonal matrix.
  Orthogonality means the loop is lossless before the damping filters, so stability depends only on
  the filters. This is a neat parametrisation of "how diffuse" for a small matrix.
- Density/room size: `lengthMult = max(1, cbrt(density*1000))`, up to 10x; all line lengths scale
  linearly (749, `DensityScale` 166). Reference room 5 m average dimension.
- Modulation: depth coefficient 0.05 (+-5% delay swing max, "nearest to Creative hardware"),
  LFO rate by `ModulationTime` (default 0.25 s), depth scaled so pitch deviation is constant
  (1000-1027). It reduces metallic ringing of a small 4-line FDN.
- Pipeline cross-fade: when a parameter change alters the loop, a second pipeline is started and the
  two are cross-faded over up to 100000 samples (`mFadeSampleCount` 1340-1352, `mPipelines`) to avoid
  zipper noise. Worth copying as an idea (double-buffered reverb state).

**Quality assessment**: 4 delay lines is the minimum size; it is a game-grade reverb. Short
lines + modulation give a smooth, fairly dense tail, but with only 4 lines modal density is low for
big halls with long decay (the code hides this with modulation and the diffusion all-pass).
The shelf-based 3-band decay is coarse (2 shelves = LF / MF / HF). For a music-production room it
is below what we need, but the **structure and the equations are all standard and correct**.

**Fit to our design**:
- Late tail: take the equations (g per line from T60, band-dependent T60, density gain, diffusion as
  orthogonal-matrix mix, modulation, double-buffered parameter switch). Use more lines (8 or 16,
  section 5.3), proper delay-length selection and a better absorption filter.
- Early reflections: **not reusable as a model.** They are position-independent (the code never
  sees the source position, only the send gain/filters), do not depend on the room shape, and are
  the same set of 4 + 4 taps for every source. They cannot give per-instrument stage position.

### 2.2 Distance attenuation, air absorption, cones (`alc/alu.cpp` 1820-1948, 1970-2010)

**[fact]** Per-source, in the voice parameter calculation:
- Distance models Inverse (`ref/(ref + rolloff*(d-ref))`, written with `lerp(ref, d, rolloff)` 1851),
  Linear, Exponent (`(d/ref)^-rolloff`), plus clamped variants (1827-1900). Standard OpenAL
  models; the physical one for a point source in free field is 1/d (inverse with rolloff 1).
- Per-slot "room rolloff": the wet send uses its own rolloff factor (`roomrolloff`, 1777-1795),
  so the reverb send falls off less than the direct. In a real diffuse field the reverb level is
  position independent; this is a game approximation to that.
- Air absorption: `drygain.HF *= airAbsGainHF ^ (meters * AirAbsorptionFactor)` (1978-1980). A
  single high-shelf gain at HF reference per metre, so a one-pole-ish treatment. OK for audio at
  stage distances (a few metres) but physically air absorption is ~ f^2 and
  humidity dependent (ISO 9613-1 gives exact formulae, **[guess]** citing from memory).
- Wet send "initial decay" by distance: `0.001^(d / (T60*c))*(1-dryAttn)+dryAttn` (1994-2008). The
  code itself says "FIXME: This is very likely not correct". Do not use.
- Source cones (1911-1930): angle between source direction and the vector to the listener, three
  regions: inside inner angle gain 1; between inner and outer lerp to `OuterGain` and
  `OuterGainHF`; outside outer constant. Applies to dry and optionally wet. This is a primitive
  directivity: 1 broadband gain + 1 HF gain. For acoustic instruments we want real directivity data,
  frequency dependent (section 4).
- Doppler (2016-2042), not needed.

**Fit**: distance 1/d and the air-absorption concept are reusable; implement air absorption as a
frequency-dependent filter from ISO 9613-1 style coefficients rather than a single shelf. Cones are
too coarse for instruments.

### 2.3 HRTF and ambisonic pipeline (`core/hrtf.cpp`, `core/ambi_utils.hpp`, `core/bformatdec.cpp`, `core/filters/nfc.cpp`, `alc/panning.cpp`)

**[fact, partly skimmed]**
- Ambisonic mixing: all voices and the reverb output are panned into an ambisonic bus (1st to 3rd
  order, ACN/N3D internally, `FromSN3D`/`FromN3D` tables in `ambi_utils.hpp:21-40`;
  `CalcAmbiCoeffs(y,z,x)` 233, `CalcDirectionCoeffs` 288), then decoded to speakers (`bformatdec.cpp`,
  AmbDec-style files in `presets/`) or to HRTF.
- HRTF: stores a set of HRIRs on a (elevation, azimuth) grid, interpolates 4 neighbours (`getCoeffs` 128,
  delays per ear for ITD 171-181), and **builds a direct-ambisonic-to-binaural filter set**
  (`DirectHrtfState::build` 202) so the ambisonic bus can be rendered binaurally with N*2 FIRs
  rather than per-source HRIR. Default dataset SADIE II subject D1 (`docs/hrtf.txt`), custom ones in a
  .mhr format.
- Near-field control filters (`core/filters/nfc.cpp`, 1st to 4th order; first-order form lines 55-85):
  `g = 1 + b*w/2`, bass-boost for a source at distance r together with bass-cut for the control
  (speaker) distance; derived from NFC-HOA (Daniel 2003) with the polynomial coefficients
  B1..B4 (`nfc.cpp:57-60`, they are the Bessel-polynomial coefficients). Importantly, this is the
  same maths as the **proximity effect** of a pressure-gradient microphone (section 4.3).
- `BandSplitter` (`core/filters/splitter.cpp`): 2nd-order Linkwitz-Riley-ish phase-matched
  split (all-pass-compensated), used to apply a different gain to LF/HF of ambisonic orders
  (`processHfScale`, `processScale`). Useful as a primitive for per-band processing.

**Fit**: for a stereo DAW the HRTF part is optional (monitoring on headphones, later). The ambisonic
bus idea is useful for the late tail and for room/ambience mics (B-format -> virtual first-order mic is
a linear combination, section 4.2), but a stage with 4 close mics per instrument must use per-mic
geometry, which B-format at one point cannot supply.

### 2.4 Filter primitives (`core/filters/biquad.cpp/.h`)

**[fact]** RBJ-cookbook biquads: low/high shelf, peaking, low/high-pass, band-pass (`biquad.cpp`
69-135, `setParams` 55-138); shelves with `sqrt(gain)*alpha*2` term (80-97). Interface helpers
`rcpQFromSlope`, `rcpQFromBandwidth` (biquad.h 92-192); `BiquadInterpFilter` for coefficient
interpolation; gain floor -100 dB (line 60-65, a documented hack); `DualBiquad` processes two
sections. Direct form, nothing unusual. The `f0norm` is clamped to 0.49. Reusable as ideas; we
already have our own DSP crate (`crates/lm-dsp`). The `BandSplitter` is the more interesting one
(phase-matched two-band split with one first-order all-pass + two LPs).

### 2.5 EFX preset table (`include/AL/efx-presets.h`, 404 lines)

**[fact]** 113 presets, each a 25-field struct (`EFXEAXREVERBPROPERTIES`, 7-32): density, diffusion,
gain, gainHF, gainLF, decayTime, decayHFRatio, decayLFRatio, reflectionsGain, reflectionsDelay,
reflectionsPan[3], lateReverbGain, lateReverbDelay, lateReverbPan[3], echoTime, echoDepth,
modulationTime, modulationDepth, airAbsorptionGainHF, hfReference, lfReference,
roomRolloffFactor, decayHFLimit. Groups: generic, "mood" (castle, factory, ice palace, space
station, wooden, sports, prefab, dome/pipe, outdoors, driving, city), plus
PADDEDCELL, ROOM, BATHROOM, LIVINGROOM, STONEROOM, AUDITORIUM, CONCERTHALL, CAVE, ARENA, HANGAR,
CHAPEL, DUSTYROOM, ...

Sample values (for orientation only, do not ship): CONCERTHALL decay 3.92 s, HF ratio 0.70,
refl. delay 20 ms, late delay 29 ms; AUDITORIUM 4.32 s / 0.59; LIVINGROOM 0.5 s / HF ratio 0.10
(very damped); STONEROOM 2.31 s / 0.64; WOODEN_HALL 3.45 s / 0.30, LF ref 99.6 Hz; PREFAB_PRACTISEROOM
1.12 s, LF ratio 0.18, density 0.40; CHAPEL 4.62 s / 0.64; PADDEDCELL 0.17 s.

Weaknesses for us: (a) game semantic parameters, no geometry, (b) reflections/late "gain" are
relative levels chosen by ear, (c) no per-wall material data, (d) licence unclear (1), (e) the room size
is only a "density" knob. They tell us only typical RT60 and HF/LF ratios.

### 2.6 Other effects of note

`alc/effects/convolution.cpp` (partitioned convolution reverb: loads an IR, optionally B-format),
`echo.cpp`, `chorus.cpp`, `compressor.cpp`, `equalizer.cpp`. None implement geometry. The convolution
effect is relevant as the alternative route for named rooms (IR sets, section 5.5).

## 3. What OpenAL does not have (and what we need)

| Need | OpenAL | Standard technique |
|---|---|---|
| Early reflections from room shape and positions | no (statistical taps, `reverb.cpp:140-250`) | Image-source method: Allen & Berkley, "Image method for efficiently simulating small-room acoustics", JASA 65(4), 1979. Extensions: Borish 1984 (arbitrary polyhedra), Kuttruff "Room Acoustics" (the book), Savioja & Svensson 2015 "Overview of geometrical room acoustic modeling techniques" (JASA 138). |
| Position-dependent direct/reverberant ratio | no (only room rolloff factor) | Critical distance `d_c = 0.057*sqrt(V/T60)` m (Kuttruff; from Sabine, **[guess: constant 0.057 from memory]**) |
| Frequency-dependent wall absorption per surface | no | Octave-band absorption coefficients per material (tables in Kuttruff, Vorlaender "Auralization"); Sabine `T = 0.161 V/A`, Eyring `T = 0.161 V / (-S ln(1-alpha))` |
| Microphone polar patterns, frequency response, proximity effect | no (only cone gain) | First-order pattern `p(theta)=a+(1-a)cos(theta)`; Eargle "The Microphone Book"; Gerzon 1975 "The design of precisely coincident microphone arrays"; proximity per Eargle / Daniel 2003 near-field |
| Source directivity per frequency | cone only | Measured instrument directivity (Meyer, "Acoustics and the Performance of Music", Springer; Pollow et al. 2012, "Calculation of head-related transfer functions for arbitrary field points"... **[guess]** better cite: Shabtai, Behler, Vorlaender, Weinzierl, "Generation and analysis of an acoustic radiation pattern database for forty-one musical instruments", JASA 141, 2017) |
| Large FDN with proper delay choice | 4 lines | Jot & Chaigne, "Digital delay networks for designing artificial reverberators", AES 90th, 1991; Jot 1997 "Efficient models for reverberation and distance rendering in computer music and virtual audio reality"; Schlecht & Habets, "On lossless feedback delay networks", IEEE TSP 2017; Rocchesso & Smith "Circulant and elliptic feedback delay networks for artificial reverberation" 1997 |
| Reference history | none | Schroeder 1962 "Natural sounding artificial reverberation", JAES; Schroeder & Logan 1961; Moorer 1979 "About this reverberation business", CMJ 3(2); Gerzon 1971 "Synthetic stereo reverberation"; Dattorro 1997 "Effect design part 1: reverberator and other filters", JAES 45(9); Stautner & Puckette 1982 (first FDN); Valimaki, Parker, Savioja, Smith, Abel, "Fifty years of artificial reverberation", IEEE TASLP 20(5), 2012; Valimaki et al., "More than 50 years of artificial reverberation", AES 60th Conf. 2016 (updated survey) |

## 4. Design pieces we have to add

### 4.1 Image-source early reflections (shoebox)

For a rectangular room Lx,Ly,Lz, source S and receiver R: the image of the source for wall
reflection indices (nx,ny,nz) and parity (px,py,pz) is, per axis,
`x_img = (1-2*px)*Sx + 2*nx*Lx` (Allen & Berkley eq. 2 style), distance `d = |x_img - R|`,
delay `t = d/c`, amplitude `prod(beta_wall)^(count)/d` (beta = reflection coefficient, `sqrt(1-alpha)`),
direction of arrival = unit vector from R to the image (needed for mic pattern and for panning).
Number of images up to order N is the centred octahedral number series 1, 7, 25, 63, 129
(order 0 direct, +6, +18, +38, +66) **[from combinatorics, check by enumeration]**.
Order 2 (24 reflections + direct) already covers the ~first 20-40 ms of
a typical hall and the important lateral reflections; order 3 (62) is cheap enough per source.
The model is exact only for a rectangular room with specular reflection; it ignores scattering and
diffraction, which is fine for the early part. Allen and Berkley also note that it is correct for
the first reflections and a poor model of the late field (images become dense and the model needs
random jitter / diffuse tail, e.g. Lehmann & Johansson 2008 on adding a diffuse tail).

Needed per image: fractional delay (linear or Lagrange interpolation, one tap each), gain 1/d,
a wall filter. Per-image filters would be expensive; instead group images by reflection order and
use **one filter per order** that holds the product of the band-dependent coefficients averaged
over the walls involved (error small for a room with uniform materials). For non-uniform walls,
filter per (wall-set), or apply 3-band gains precomputed per image into a small number of shared
filters (3-band split once at the source input, gains per image per band applied on the taps: 3
multiplies/tap instead of a filter per tap).

### 4.2 Source directivity

Each image leaves the source in a different direction. Apply `D(f, direction)` per image: for
acoustic instruments a coarse table (2-4 bands x ~20 directions, interpolated) from measured
radiation patterns. Cheap because it is evaluated at the parameter rate, not per sample.

### 4.3 Virtual microphones

Model: `y(t) = sum_images g_i * M(theta_i, f) * delayed(x)` + tail contribution, where theta_i is the
angle between the mic axis and the arrival direction of image i, and the direct sound is image 0.

- First-order pattern **[well known]**: `p(theta) = a + (1-a) cos theta`; omni a=1, wide cardioid
  0.7, cardioid 0.5, supercardioid 0.37, hypercardioid 0.25, figure-8 0. For a classic mic model
  the *coefficient a varies with frequency* (diaphragm size, capsule geometry: HF narrowing for
  large-diaphragm capsules, LF going toward omni for some designs). Implementation: split the
  mic input into 2-3 bands (use a `BandSplitter`-like split) and weigh each image with `p_band(theta)`;
  or equivalently compute for each image a per-band gain triple and apply it (the 3-band gain trick
  of 4.1).
- Equivalent decomposition used in B-format virtual microphones (Gerzon 1975): `y = a*W + (1-a)*(cosphi cosdelta X + ...)`.
  OpenAL's ambisonic bus would deliver exactly this for a *single point*; so that is only right
  for room/ambient mics. For 4 close mics per instrument at different positions, evaluate geometry per mic.
- Frequency response curve: one fixed filter per mic model (a few peaking biquads and shelves from
  published response plots; **needs data, not from OpenAL**), plus an off-axis colouration, optional.
- Proximity effect: the gradient part `(1-a)` is boosted by `(1 + 1/(j k r))` for a spherical wave
  at distance r (`k = 2 pi f / c`). So the filter is a first-order low-shelf-like boost with corner
  `f_c = c/(2 pi r)` (r=5 cm gives ~1.1 kHz; r=30 cm ~180 Hz) applied to the gradient component only; at
  frequencies below `f_c` +6 dB/oct up to the limit set by the capsule's high-pass design (most real mics
  roll off/limit the bass, so add a bounded boost). This is the same mathematics as the NFC filters
  in `core/filters/nfc.cpp:55-85` (first order: bass-boost `1 + b w1/2`), which is a quick
  confirmation but we should derive from `1 + 1/(jkr)` ourselves. Cost: one 1st-order filter per mic
  per image (or applied on the direct sound only plus on the sum, because the reflections arrive at
  r_i >> r so their boost is below the audio band, **[guess: acceptable simplification]**).
  Since r changes when the user moves the mic, coefficient update must be smoothed.
- Tail: diffuse-field response of a first-order mic of pattern `a`: power `a^2 + (1-a)^2/3`
  relative to omni (cardioid 1/3: DI = 4.8 dB; figure-8 1/3; hyper 0.25..; **[from standard theory]**).
  So a cardioid in the shared tail receives `sqrt(1/3)` of an omni's tail amplitude, and each mic should
  use a *different* decorrelated combination of the FDN outputs (otherwise all mics of the project have
  identical tail and collapse in mono).

### 4.4 Shared late tail

See 5.3. The late tail is by definition position-independent (diffuse field) after the mixing
time; source position only sets its level (direct-to-reverberant ratio) and its onset.

## 5. Recommended design

### 5.1 Overall signal flow

```
instrument i --(stage position p_i)--> [ER_i: image-source taps, per mic m] --> mic m channel
        \                                                                        ^
         \--> send level s_i(d) --> [shared late FDN (project)] --> per-mic decorrelated tap + mic diffuse gain
```
- Room (project-level, named): shoebox dims, wall material per wall (or per ceiling/floor/4 walls), stage
  origin and size, listener/mic reference. Plus "how much room each instrument has" = per-instrument
  scalar (a) wet/dry ER level, (b) tail send level; the position still determines delays.
- The mixer receives, per mic: direct + ER_i,m (per-instrument stage) + tail share. The user's
  "mic -> own mixer channel" maps naturally: each mic output (direct + ER + tail share) is a mono
  signal, panned in the mixer.

### 5.2 Per-source early reflections

- Image-source order 2 (24 reflections + direct) by default, order 3 on a quality setting. **[guess]**
  Cost/instrument: 25 fractional-delay reads + 3-band gains ~ 25*(~10 flops) ~ 250 flops/sample for
  one mic. With 4 mics and 10 acoustic instruments: 10*4*250 = 10k flops/sample = 0.5 GFLOP/s at
  48 kHz, in line with one modest plug-in; vectorisable. Order 3: 63 taps, ~2.5x.
- Geometry update is control rate (when the user moves an instrument/mic, or sources move): recompute
  delays/gains (cheap) and crossfade/slew delays to avoid zipper/pitch artefacts (Doppler effect is
  audible if delay glides fast: use block-wise cross-fading between two tap sets like OpenAL does for
  pipelines, `reverb.cpp:1340-1352`, or smoothed delay ramps).
- One input delay line per instrument, shared by all its mics (taps read from it).
- Wall absorption: store per-wall 6 octave-band absorption (125 Hz ... 4 kHz plus extrapolation); reduce to
  3 bands for the tap gains (LF/MF/HF split matching the tail's three decay bands).
- Air absorption per image: path length dependent HF loss: use the same 3-band structure: HF gain `exp(-m_HF*d)`.
- Reflections in a studio live room are partly diffuse; add a mild random delay jitter or lowpass
  smoothing for order >= 2 **[guess]** to avoid comb-filter flutter with a mic.

### 5.3 Shared late tail (FDN)

- **8 lines** default (16 for "high quality"), delay lengths mutually prime (or a stagger from
  geometric progression rounded to primes), total spread from the room mean free path
  `l = 4V/S` and 1.5x-3x of it; recommended range of lengths ~ `[0.5 l/c .. 3 l/c]`. **[guess]** (Jot's
  guidelines: lengths that sum to give a modal density `N_modes(t) ~ 4 pi c^3 t^2 / V` high enough
  at the frequency of interest; for 8 lines we rely on diffusion + modulation like OpenAL.)
- Feedback matrix: Householder `A = I - (2/N) 1 1^T` (O(N) to apply) or Hadamard (N=8,16): orthogonal,
  fast, no per-sample matrix multiply. Matches OpenAL's "orthogonal matrix, lossless before the
  damping filters" idea (reverb.cpp 1400-1430) but scalable.
- Decay control: per line `g_i(w) = 10^(-3 * m_i/(fs * T60(w)))` (Jot) implemented with 3-band
  shelf pair like OpenAL (`T60Filter`, 957) but better: a 4-6 band graphic-EQ-style filter
  (Schlecht & Habets "Accurate reverberation time control in feedback delay networks", DAFx 2017) to follow the
  per-octave T60 obtained from Sabine/Eyring on our material table. Cap HF with air absorption
  as OpenAL does (`CalcLimitedHfRatio`, 937).
- Tone correction filter at output (Jot): removes the spectral colouring from the damping filters so
  that initial level is band independent. OpenAL does not have it explicitly (uses `DensityGain` scalar).
- Input diffusion: 2-4 series Schroeder all-pass stages (coefficient ~0.5-0.7) per input channel (Dattorro,
  Schroeder). OpenAL's "diffusion" as a rotation angle in the scattering matrix is a good additional
  parametrisation (0 = identity matrix, 1 = full mix) for the feedback matrix.
- Modulation of delay lines (0.05 depth is an OpenAL limit) to fight metallic ring in an 8-line FDN.
- Level normalisation: input gain `sqrt(1-a^2)` like OpenAL's `CalcDensityGain` (899) so changing T60
  does not change loudness; but better calibrated physically: tail level relative to direct = from
  critical distance (4.1): `E_rev/E_dir = (16 pi d^2)/(A)`-style relation **[guess: formula from memory of
  Kuttruff]**.
- Onset: tail fed through a pre-delay related to the first-order reflections, then fade-in over ~mixing
  time (order 50-80 ms in halls **[guess]**), matched to the ER orders: ER cover t < t_mix, the FDN
  covers the rest; avoid doubling energy by high-passing the tail input at start (a ramp).
- Output: N lines -> M decorrelated mic taps via orthogonal combination (`Q` matrix), per mic diffuse gain as in
  4.3. Optional first-order B-format output for room/ambience mics and monitor.
- Parameter changes: double buffering and cross-fade as in OpenAL (`mPipelines`, 1340-1352).

### 5.4 Named rooms

Do not import EFX preset numbers. A named room = a record we author:
- Dimensions (Lx,Ly,Lz), stage rectangle, default listener, 6-wall material ids, optional
  scattering coefficient, optional "ceiling shape" scalar (diffusion), temperature/humidity.
- Derived: V, S, A_band, RT60_band (Sabine/Eyring), mean free path, d_c. Optionally a measured
  RT60 override for rooms where we want the exact decay.
- Material table (alpha per octave band) from published tables (Kuttruff, Vorlaender, Beranek) - these are physical data;
  we need to check each source's licence (published tables are generally data, not copyrightable, but
  cite).
- Names: our own (e.g. "Live room small wood", "Concert hall shoebox", "Cathedral"), not EAX/Creative names.
- A one-knob "how much room each instrument has" maps to ER gain, tail send, and optionally
  "stage distance" (moves the instrument deeper in the room => lower d_c ratio).
- The EFX table can serve as a sanity check: RT60 order of magnitude (small rooms 0.2-1 s, halls 2-4 s,
  cathedrals 4-8+ s) and HF/LF ratios 0.3-0.7 / 0.1-1.3 for typical rooms.

### 5.5 Alternatives

- Convolution of measured room IRs (a la `alc/effects/convolution.cpp`) gives better realism for named
  rooms but fixes source and mic positions and costs a licence for each IR set; not compatible
  with the "position on stage" requirement. Could be a later "measured room" alternative for the tail only.
- Full feedback ray-tracing or wave-based: too costly for the DAW's realtime path.

### 5.6 Virtual mics read the room (decision)

Per-mic early reflections: **yes**, each mic gets its own image-source set (from its own position and
orientation) because mic angle and distance alter both delays and which reflections the pattern attenuates
(this is where a cardioid's rear rejection or a figure-8's side null really matters). The cost is
`mics*25` taps per instrument; fine. The tail is shared; each mic receives it through its own
decorrelated combination with diffuse-field gain.
Order of operations per mic:
1. direct (image 0): pattern + response curve + proximity (filter derived from r),
2. ER images: pattern at arrival angle (per-band), wall + air filters,
3. tail share.

## 6. Open items / guesses to verify

- Constants labeled [guess] above (critical distance 0.057, mixing time, EFX/EAX patent status,
  citations from memory such as titles/years) need verification against the papers.
- Check Allen & Berkley's low-frequency artefact (their method with perfectly rigid walls yields
  DC offset; solved by a high-pass, Peterson 1986) before relying on the 1/d image tap model at LF.
- A microphone data source (polar plots, response curves per model) is needed; OpenAL offers none.
- Need a test: compare our FDN against `lm-dsp` existing reverbs under `crates/lm-plugins-effects`
  (plate/spring/room reverbs already exist there, not read here).
