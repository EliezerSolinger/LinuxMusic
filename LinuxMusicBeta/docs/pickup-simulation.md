# Pickup simulation (magnetic, electrostatic, piezo) for lm-modeling

Research note for the `Pickup` stage of `crates/lm-modeling` (see `docs/lm-modeling-architecture.md`, sections 4.12 and 4.13,
and `docs/instrument-datasets.md`). Mics are a separate crate and are not covered here.

Marking: **[src]** = read in a source during this research (URL given); **[known]** = textbook/standard physics or
well-known result, from memory; **[verify]** = number or claim from memory or from forums that must be checked before it is
frozen into a preset; **[guess]** = engineering proposal, no source.

Correction to the architecture doc: section 4.12 cites "Paiva, Pakarinen, Valimaki, Reducing the computational complexity of a
magnetic pickup model". The paper that exists is R. C. D. Paiva, J. Pakarinen, V. Valimaki, "Acoustics and Modeling of Pickups",
J. Audio Eng. Soc. 60(10), 768-782, 2012 **[src]** https://aes2.org/publications/elibrary-page/?id=16551 . The "reducing complexity"
title could not be found; fix that line.

---------------------------------------------------------------------------------------------------------------------------

## 1. Magnetic pickup physics

### 1.1 Transduction (Faraday) and what is sensed
A magnetic pickup is a coil around (or beside) a magnet; the ferromagnetic string is magnetised by the magnet and perturbs the
flux linked by the coil. The output voltage is `v = -dPhi/dt` **[known]**. For small motion, `Phi` is linear in the string's
transverse displacement at the pickup, so `v` is proportional to the string *velocity* (a differentiator, +6 dB/oct, +90 deg)
**[known]**. Novak et al. found exactly this experimentally: fitted filters rise ~6 dB/oct with phase ~pi/2, i.e. a static
polynomial followed by a differentiator **[src]** https://mdpi.com/2076-3417/7/1/50 .

Horton & Moore model the magnet and the ferromagnetic string as surfaces carrying magnetic charge and predict the field change
caused by the string with good accuracy **[src]** (N. G. Horton, T. R. Moore, "Modeling the magnetic pickup of an electric guitar",
Am. J. Phys. 77(2), 2009, DOI 10.1119/1.2990663; PDF via https://users.manchester.edu/Facstaff/GWClark/PHYS301/AJP%20Articles/AJP%20Electric%20Guitar%20pickup.pdf ).
Guadagnin et al. (ISMA 2017) compare that numeric model with a simpler analytic one assuming a uniform magnet field
**[src]** https://isma2017.cirmmt.mcgill.ca/proceedings/pdf/ISMA_2017_paper_40.pdf . Lemarquand & Lemarquand (IEEE Trans. Magn. 43(9),
2007) give an analytic magnetostatic model **[src, title only]** https://hal.archives-ouvertes.fr/file/index/docid/436999/filename/IEEE_43_9_lemarquand.pdf .
Reference for everything electrical and mechanical: M. Zollner, *Physik der Elektrogitarre* (free PDF at gitarrenphysik.de; chapters
on pickups, position, RLC) **[known; chapter numbers not checked]**. Paiva/Pakarinen/Valimaki JAES 2012 is the DSP-oriented synthesis
of these **[src, abstract]**.

### 1.2 Aperture and position: comb plus lowpass
Two spatial effects, both linear:

1. **Position comb.** A pickup at distance `d` from the bridge on a string of length `L` samples the mode `n` with amplitude
   `sin(n*pi*d/L)` **[known]**. Harmonics with `n*d/L` an integer vanish (notches). A bridge pickup (d/L ~ 0.05-0.1) is bright
   and thin (first notch very high, strong highs); a neck pickup (d/L ~ 0.2-0.25) is round (notches at multiples of
   `L/d` = harmonics 4, 8 ...). Equivalent in the time domain: the sum of the right-going and left-going waves, i.e. a feed-forward comb
   with delay `2d/c` in a waveguide **[known]**.
2. **Aperture lowpass.** The coil/magnet senses a window, not a point; the string's displacement is weighted by the field's
   sensitivity profile `w(x)` along the string, effective width ~ a few mm (single-coil pole piece ~ 5-10 mm effective, humbucker
   coil ~ 8-10 mm each) **[verify]**. Output = displacement convolved with `w`, then differentiated. For a mode with wavelength
   `lambda`, the window gives `W(k)`, e.g. `sinc(k*a/2)` for a rectangular window of width `a`, a lowpass whose first null
   lies at `lambda = a` **[known]**; for a 1 mm effective aperture and E1 the effect is nil, for a 6 mm window it matters above
   ~10+ kHz for plucked strings, so it is a mild lowpass in practice **[guess]**. Paiva et al. treat position and finite width
   explicitly **[src, abstract]**.

### 1.3 Nonlinearity vs string-magnet distance
Flux through the coil depends on string distance `z` nonlinearly (field decays roughly as an inverse power of distance), so a
string oscillating symmetrically about rest produces output with even harmonics and an amplitude-dependent spectrum; the effect
grows as the string approaches the pickup (low action, hard attack, strong magnets, large amplitude on the bass strings)
**[known]**. Horton & Moore give the magnetostatics; Paiva et al. use a **static nonlinearity** `f(z)` before the differentiator
(output `= d/dt f(x(t))`) **[src, abstract; the equation form is the standard Hammerstein reading]**. Novak et al. identified a
polynomial: `alpha1=7.5e-2, alpha2=6.75e-3, alpha3=2.11e-3, alpha4=4.75e-4, alpha5=8.31e-4` for a single-coil (SSL-5) at 5 mm
string distance, shaker driven 15-500 Hz, vertical motion only; conclusion: a *standard* Hammerstein (static polynomial then
differentiator) is sufficient there **[src]** https://mdpi.com/2076-3417/7/1/50 . Their DAFx-2018 paper compares single-coil,
humbucker and rail pickups and proposes an empirical model fitting all three **[src, abstract]**
https://dafx.de/paper-archive/details/JCqRtbANQpElhfD0MhcwmA ; the coefficients of that paper were not retrieved
**[verify]**. Practical reading of the numbers: ratio `alpha2/alpha1 ~ 0.09` per unit of the scaled displacement, so 2nd harmonic
distortion is on the order of -20 dB at the displacements they used and scales linearly with amplitude **[derived from src, rough]**.

Consequences for the model: (a) one parameter set per pickup (`alpha_n`) fixed at a reference string distance; (b) the
distance enters as a scaling of the displacement into the polynomial (`x / z0`), so raising a pole piece = more nonlinearity
and more output; (c) near-zero static contribution (even terms produce a DC/low-frequency component that the coil's
differentiator removes).

### 1.4 Polarisation: horizontal vs vertical motion
The pickup is not equally sensitive to the string's two transverse polarisations: vertical (towards the pole) changes the gap
strongly; horizontal (across the pole) changes the flux through the coil mainly at second order (symmetric about the pole axis)
**[known]**. Novak's shaker only excited the vertical direction and they flag horizontal as untested **[src]**. A plucked/picked
string has both; a string that rotates elliptically gives phasing/beats and the characteristic frequency doubling of horizontal
motion seen by a centred pole **[known qualitatively]**. Model proposal: the resonator emits `motion` for one polarisation; for
two polarisations either add a second motion output (needs the resonator to carry two) or mix `motion_v + k_h * motion_h^2`-like
term as a nonlinear cross term. First version: vertical only, with `polarization_h` (0..1) reserved **[guess]**.

### 1.5 Coil as an RLC circuit
Pickup coil: inductance `L` (with core/ferrous string effects making it frequency dependent), series DC resistance `R`,
distributed winding capacitance `C_p`; the source is the induced EMF. Load: cable capacitance `C_cable` (~ 100 pF/m typical for
instrument cable, so ~ 500-1000 pF for 5-8 m) **[verify]**, volume pot `R_vol` (250k single-coil / 500k humbucker), tone pot
and capacitor, amplifier input `R_in` (typically 1 MOhm) **[known]**. The resulting transfer function is a 2nd-order
resonant lowpass with `f_res = 1/(2*pi*sqrt(L*C_tot))`, `C_tot = C_p + C_cable (+ tone cap in circuit)`, and Q set by `R`,
the pot loading and eddy-current losses **[known]**. Examples: `L = 2.4 H`, `C_tot = 700 pF` gives `f_res ~ 3.9 kHz` (vintage
single coil range 4-8 kHz unloaded in the 5-10 kHz area once cable is short **[verify]**); `L = 4.2 H`, `C_tot = 700 pF`
gives `~ 2.9 kHz` (humbucker, 2-4 kHz) **[computed]**. Volume pot lowered = more series loading of the source resistance
against the cable capacitance changes `Q` and peak frequency; tone pot at 0 puts a shunt capacitor `C_tone` (22-47 nF) across the
output through a resistor and lowers the peak to hundreds of Hz to ~1.5 kHz **[known]**. A classic 4-resistor topology for
Strat/Les Paul controls is in Zollner **[known]**.

The existing doc's resonant-peak ranges (humbucker 2-5 kHz, singles 4-8 kHz) are consistent with the above.

### 1.6 Typical electrical data per pickup type
| Pickup | R (DC) | L | Magnet | Source / confidence |
|---|---|---|---|---|
| Fender P-bass split-coil (Pure Vintage '62 reissue) | 10.5 kOhm | 5.9 H | alnico 5 | **[src]** Fender product page, https://fender.com/en-US/parts/pickups-preamps/original-precision-bass-pickups/0992046000.html (figures reported by search summary) |
| Fender Jazz Bass '62 style, neck | 7.25 kOhm | 3.2 H | alnico 2 | **[src]** https://fender.com/parts/pickups-preamps/pure-vintage-66-jazz-bass-pickup-set/0992391000.html and https://fender.com/en-AU/parti/jazz-bass-parts/pickup-jazz-bass-pure-vintage-62/0992123000.html |
| Fender Jazz Bass '62 style, bridge | 7.5 kOhm | 3.35 H | alnico 2 | same **[src]** |
| Jazz Bass Ultra Noiseless Vintage | neck 12.6-13.2k, bridge 14.6-15.2k | neck 4.6 H, bridge 5.8 H | n/a (stacked noiseless) | **[src]** https://www.fender.com/products/ultra-noiseless-vintage-jazz-bass-pickup-set |
| Fender Strat vintage single coil | ~5.6-6.2 kOhm | ~2.2-2.6 H | alnico 5 (neck/bridge), RW/RP middle for hum cancel in 3-pickup | **[verify]** typical vintage numbers; check Fender spec pages (Pure Vintage '59/'65) |
| Fender Tele bridge | ~7.2-7.8 kOhm | ~2.5-3 H | alnico 5 | **[verify]** |
| Gibson PAF-type humbucker | ~7.5-8.5 kOhm | ~3.5-4.5 H (user brief: 4-4.5 H) | alnico 2/3/5 | **[verify]** |
| P-90 (soap bar, single wide coil) | ~7.5-8.5 kOhm | ~6-8 H | alnico 5 bar | **[verify]** |
| Fender Jazzmaster (wide flat coil) | ~6-8 kOhm | ~3-4 H, low-ish resonant peak due to larger coil capacitance | alnico 5 | **[verify]**; Squier CV '60s Jazzmaster specs on squier page **[verify]** |
| Danelectro lipstick | ~3.5-5 kOhm, low L (< 2 H), tube-shaped chrome housing | alnico bar | **[verify]** |
| Ibanez JEM + DiMarzio Evolution | high-output ceramic humbuckers, ~15-17 kOhm bridge, ~8-9 kOhm neck | ceramic | **[verify]** on DiMarzio site (Evolution Bridge/Neck spec sheet) |
| Music Man StingRay humbucker + preamp | humbucker ~ 8-10 kOhm? | | **[verify]**: no source found in this pass; preamp is active, battery 18 V, 3-band EQ (later 2-band) **[known; verify band edges]** |
| Active (EMG type) | low-impedance buffer output (~1-10 kOhm), loading-immune | ceramic/alnico | **[known]** |

All "typical" rows must be re-measured/verified before use; the three Fender rows with **[src]** came from manufacturer pages.
Eddy currents and string/core loading make the inductance frequency dependent (L falls at HF) **[known]**; Zollner and Paiva
cover it.

### 1.7 Humbuckers, split coils, hum cancelling
A humbucker is two coils with opposite magnet polarity and opposite winding sense, connected in series (standard) or parallel
(coil tap/parallel; roughly 1/4 the inductance, higher resonant peak) **[known]**. Signal from the string adds (the string sees
two opposite magnetic polarities and the induced EMFs are of opposite polarity as well, so they add); external hum fields add in
opposite sense and cancel **[known]**.
Acoustically the humbucker is a *two-aperture* pickup: the coils are side by side along the string (about 19 mm centre to centre
in a standard Gibson-sized humbucker; roughly 38 mm overall **[verify]**). The output = sum of the displacement at two positions,
`d` and `d + s`, an extra comb on top of the position comb: `|cos(pi*n*s/L)|`-like notches at harmonics where `n*s/L = 1/2`
**[derived]**; this is why humbuckers sound "fatter"/darker than single coils at the same centre position (a one-pole lowpass
effect of the wider aperture plus the higher inductance) **[known qualitatively]**. In series: `L_total = L1 + L2 + 2M` with
mutual inductance `M`; parallel: `(L1 L2 - M^2)/(L1 + L2 - 2M)` **[known]**.

Split-coil P-bass: two half coils, each under two strings (E,A under one, D,G under the other), staggered along the string
(the two halves sit at different distances from the bridge) and wired humbucking: each string is sensed by *one* coil
only, but the two coils' hum is cancelled **[known]**. Model it as two apertures with different `d` and a different
per-string weight: strings E,A weigh the bridge-side coil 1 and the other coil 0, and vice versa (leakage 0 .. 0.1 for the
neighbouring string's field overlap) **[guess]**. Jazz Bass: two independent single coils (stacked-hum-cancelling versions
differ) and a blend pot; the blend between two positions is the major timbral control **[known]**. StingRay: one humbucker
(two rows of 4 pole pieces, ceramic magnets in recent years, alnico earlier **[verify]**) close to the bridge (about 1.5-2 inches
from the bridge saddle area, **[verify]**).

### 1.8 Magnets and their audible effect
Alnico 2 (weaker, warmer, softer breakup), alnico 3 (weakest; early PAFs), alnico 5 (strongest of the alnicos, stronger
attack), ceramic/ferrite (high coercivity, strong, tighter and brighter highs, more output with the same turns) **[known]**.
Model parameter: `magnet_strength` -> (a) gain of the transduction, (b) the same strength multiplies the displacement scaling
into the nonlinearity (stronger field = steeper `f(z)`), (c) the magnetic pull `F_pull` on the string. Stronger magnets near
low-pitched strings introduce **string-pull / wolf-tone** effects: the pickup's attraction detunes the string slightly and
damps/modulates the fundamental, audible as a beating or unstable pitch on notes near the fundamental at high magnetic
strength (notably Strat neck pickup and bass pickups placed close to the strings; the original Strat pickup warnings from Fender
about "stratitis") **[known qualitatively]**. In a time-domain model this is the term `F_mag(z) ~ -dU/dz` fed back to the
resonator (`Resonator::drive`), a tiny nonlinear spring (stiffening or softening); only worth it for the Strat neck and
low strings **[guess]**.

### 1.9 Eddy currents and covers
A metal cover (nickel-silver P-90/Tele bridge plate/humbucker cover) is a conductor in the coil's field: eddy currents give a
frequency-dependent loss and slightly lower the HF peak and Q (the "cover = darker" effect, ~ 1-3 dB near the resonance)
**[known; magnitude verify]**. Zollner discusses coil losses via the equivalent parallel resistance `R_p(f)` **[known]**.
Model: part of `Q` / an `R_loss` in the RLC block. Core (slug/bar/pole piece) losses are the same.

### 1.10 Active pickups and preamps
Active pickups (EMG-style) put a buffer/preamp right at the coil: low output impedance (cable and amp-pot loading no
longer interact), higher resonance, flat response, gain 20-30 dB **[known]**. The StingRay preamp (Music Man): 3-band EQ
(bass about +/-18 dB at 40-50 Hz?, treble about +/-18 dB at 4-5 kHz?, mid in 3-band later version) **[verify all numbers]**; the
2- and 3-band versions differ over the years **[verify]**. Implement as shelving/peaking biquads with gain controls (user's
"few controls": bass, treble, possibly mid), plus a gentle soft-clip when the 9/18 V supply headroom is hit **[guess]**.
Source for EQ curves still to be found; try the Music Man schematics / Sterling Ball documentation.

---------------------------------------------------------------------------------------------------------------------------

## 2. Electric piano pickups

### 2.1 Rhodes (electromagnetic, tine + tonebar)
Mechanics: the hammer tip (neoprene) hits a steel tine (the tuning-fork leg), the tonebar (resonating mass) forms a fork with the tine.
A pickup (coil on a magnet) sits next to the tine tip; the tine is magnetised by a permanent magnet and moves through the
pickup's field. The pickup's response is highly nonlinear with respect to the tine's offset in front of the pole piece:
strong asymmetry gives even harmonics; when the tine rests off-centre (voicing) the sound ranges from sweet/bell-like
(tine centred: odd+even small, mostly the fundamental) to "bark" (tine off-centre: strong 2nd-3rd harmonics, growl at
forte) **[known; Pfeifle and Sonderbo discuss]**. Voicing is done by adjusting the pickup position relative to the tine
(horizontal and vertical), and the tine-tonebar spring offset **[known]**.

Sources: F. Pfeifle, "Real-time Physical Model of a Wurlitzer and Rhodes Electronic Piano", DAFx-17, Edinburgh: physical model of
the mechanics plus an electromagnetic pickup model, FPGA, measured agreement **[src, abstract]**
https://dafx.de/paper-archive/details/W0D0fMDJBUxiacAi_398wg . A. Falaize, T. Helie, "Passive modelling of the electrodynamic
loudspeaker / port-Hamiltonian Rhodes", J. Sound and Vibration 2016 (nonlinear port-Hamiltonian model of the Rhodes pickup:
tine movement modulates flux in the coil) **[src, abstract]** https://afalaize.github.io/posts/rhodes . T. Sonderbo, Aalborg
master's thesis, real-time FDTD Rhodes; reports that the absence of a physically based pickup leads to deviations from the
characteristic tone **[src]** https://projekter.aau.dk/projekter/files/719175589/Master_Thesis_Real_time_physical_model_of_the_Rhodes_Electric_Piano_Tobias_Sonderbo.pdf .
Also the Valimaki et al. 2006 review for the framework **[src]** https://www.ece.uvic.ca/~bctill/papers/numacoust/V%c3%a4lim%c3%a4ki_etal_2006.pdf .
A "Pakarinen Rhodes" paper could not be confirmed in this search **[verify; do not cite]**.
I could not read full texts of Pfeifle or Falaize here; the pickup equations (flux vs tine position) must be read from the PDFs
before implementation **[verify]**.

Model plan: `v = -d/dt [ f(x - x_off) ]` where `x` is the tine tip displacement (from the resonator's `motion`), `x_off` the
voicing offset (a user "voicing" parameter: pickup alignment) and `f` a static nonlinear map (e.g. `f(u) = u/(1+(u/u0)^2)`-like
saturating or inverse-power map; fit to published or measured data **[guess]**). Because the output is the derivative of
`f`, even harmonics come from the asymmetry, the bell from the centred case. Then the pickup coil RLC (Rhodes passes into
the preamp/pickup cable; the Mark I has a passive output; the Suitcase has an on-board preamp **[known]**). Alias risk: the
map generates harmonics well above the tine's fundamentals; use 2x-4x oversampling or ADAA (see section 4).

### 2.2 Wurlitzer 200A (electrostatic reed pickup)
Mechanics: felt hammer hits a steel reed (vibrating, clamped at one end); the reed is one plate of a capacitor with a
comb-shaped pickup plate; a DC polarisation (the reed bank is at ~ 170 V DC per sources, Wikipedia says 170 V and the
service manual says 150 V on the 200A **[verify]**) charges it; reed motion changes the capacitance `C(x) ~ eps*A/(d - x)`,
so the output current/voltage `v ~ d/dt[Q]`; the preamp input is a very high-impedance node (>10 MOhm
**[verify]**), thus the reed pickup operates close to constant charge: `V = Q/C(x) ~ (d - x)/ (eps*A) * Q`, almost
*linear* in `x`, while a constant-voltage load gives a nonlinear `1/(d - x)` current-like response. The actual behaviour
is a high-pass between `C(x)` and the input resistance `R_in` (the corner frequency `1/(2*pi*R_in*C)` is low); the
nonlinearity is the `1/(d-x)` term, odd/even harmonics increase with the reed's amplitude and the instrument's bark at forte
**[known; the exact circuit to verify against the schematic]**.
Sources: Pfeifle DAFx-17 **[src]**; the open-source OpenWurli plugin models the pickup as a capacitive `1/(1-y)` nonlinearity
with RC highpass, derived from the schematic and checked with SPICE **[src]** https://github.com/hal0zer0/openwurli (read the
code/docs for the numbers, licence **[verify]**); the 1950s patent US2881650 describes the capacitance-varying reed
**[src]** https://patents.google.com/patent/US2881650 . A Reaktor model uses two parallel saturators for odd and even
harmonics **[src, listing only]**.

Model plan: `y = x/d0` (normalised displacement; `d0` = rest gap, sets the nonlinearity strength; the user's "bark"),
`q = y/(1 - y)` or `1/(1 - y)` form with clipping at `y < 0.9`, then a first-order highpass (`R_in*C`) and the 200A preamp
(a 2-transistor stage; belongs to the amp block, not the pickup).

### 2.3 Hohner Clavinet D6 (string + tangent, two single-coil pickups)
Mechanics: a key presses a tangent (rubber-tipped plunger) against an anvil; the string is struck/held at the key's point; two
(identical electrically, different positions/shapes) single-coil magnetic pickups sit under the strings, one near the bridge
end, one near the middle **[src]** Gabrielli et al. (below). A 4-way rocker/slide switch chooses pickup combinations (both in
series or out of phase: each of 4 settings is a combination of bridge/neck pickups and their phase; D6: A+B in
phase, A only, B only ... **[verify exact mapping]**) which maps exactly onto the two-aperture sum in section 1.7, with the
out-of-phase setting producing a comb with very bright, thin tone **[known qualitatively]**.

Sources: L. Remaggi, L. Gabrielli, R. C. D. de Paiva, V. Valimaki, S. Squartini, "A pickup model for the Clavinet", DAFx-12,
York: physical inspection and electrical measurements, magnetic-flux nonlinearity model, inserted in a digital waveguide
model of the string **[src, abstract]** https://dafx.de/paper-archive/details/LLNq5mLTHOeoFVjy2lRN-w ; Gabrielli, Valimaki,
Bilbao, "Real-time emulation of the Clavinet", EURASIP J. Adv. Signal Process. 2013:103: waveguide + beating equalizer + pickup
model cascaded outside the loop, Pure Data, 10-voice polyphony **[src]**
https://asp-eurasipjournals.springeropen.com/articles/10.1186/1687-6180-2013-103 and
https://www.ness.music.ed.ac.uk/wp-content/uploads/2013/06/Gabrielli.pdf (not fully read; pickup coil data, position and the
nonlinear map there **[verify: read before fitting]**). The paper notes the pickup nonlinearity; the string is excited by
a hard tangent (strong HF transients, short sustain), so the *pickup* is one of several sources of the Clavinet's twang.

### 2.4 Yamaha CP-80 (piezo under strings)
The CP-80 is an acoustic-string electric grand: real strings with a **piezoelectric pickup** per string/pair under the
bridge (not magnetic) **[known]**; each note's piezo sees the bridge force; an on-board preamp with a tone control
**[verify]**. Model as section 3: `bridge_force` of the string through a piezo block, plus the CP-80's EQ (a simple
tilt; verify with the service manual). No published DSP model found in this pass; treat as **[guess]**.

---------------------------------------------------------------------------------------------------------------------------

## 3. Piezo pickups

### 3.1 Transducer physics
A piezoelectric element generates charge proportional to the **force (or strain) applied**, not velocity: `Q = d33 * F`
**[known]**. Electrically: a voltage source in series with the element capacitance `C_p` (hundreds of pF to a few nF; a DIY
source gives 420 pF for one violin element **[src, forum]**), i.e. a very high source impedance. The preamp's input resistance
`R_in` forms a **highpass** with `C_p`, `f_c = 1/(2*pi*R_in*C_p)`: with `C_p = 1 nF`, `R_in = 1 MOhm` -> 160 Hz (the "thin,
quacky" sound with a bad load); 10 MOhm -> 16 Hz **[computed]**. A forum example gave 198 Hz for 420 pF and ~2 MOhm
**[src, forum, rough]** https://www.diyaudio.com/community/goto/post?id=5304622 . Rule of thumb: input impedance >= ~10x
the piezo's source impedance (> 2-10 MOhm for under-saddle systems) **[src, anecdotal]**
https://www.premierguitar.com/tools-for-the-task-under-saddle-pickup-systems . Source impedance is a complex function of
frequency (R, C and L effective), not a single number **[src, forum]**. Layered bimorph elements give lower output impedance
**[src, forum]**.

Mechanical coupling: an under-saddle element is squeezed between the saddle and the bridge slot, so it senses the **vertical
force at the bridge**, dominated by the string's vertical force at the saddle (the same quantity `bridge_force` in our resonator),
filtered by the element's mounting stiffness and the saddle/bridge resonance **[known]**. That explains: strong
high-frequency content (the force has all harmonics of the string at the termination with no `1/n` rolloff of displacement:
the force is the string slope, equal to *velocity*-scaled for ideal waveguide terminations ... precisely force = tension *
slope at the end = `Z0 * v` for a travelling wave, so the spectrum is a velocity-like tilt), a pronounced attack transient
(**piezo "spike"**), and the "quack" at ~ 1-4 kHz from the bridge/saddle resonance plus mismatched impedance
**[known qualitatively]**. The sound is "harsh/glassy" because it contains no body radiation; acoustic guitars blend it with
a mic, and EQ systems apply a notch at ~ 800 Hz-1.5 kHz (quack notch), plus a treble rolloff and a bass boost **[known;
numbers verify]**.

Placements: under-saddle (force at the bridge: most common), under the bridge plate (internal; picks up top plate vibration more),
soundboard-contact transducers (stick-on; sense top-plate acceleration, strongly body coloured and feedback-prone), bridge-wing
(upright bass: piezo discs in the bridge wings/feet sense bridge motion per side; a double bass "bridge pickup" emphasises
low strings on one side and high on the other **[verify]**). Contact mics: force/acceleration of the surface at one point;
frequency response from modal behaviour of the body at that point **[known]**.

### 3.2 Modelling approach
1. `bridge_force` from the resonator (per string), summed at the coupling; for an under-saddle element the quantity is the
   per-string vertical force at its saddle position (the doc's `PickupInput` currently carries `motion` and `velocity` at the
   pickup position; the piezo needs `bridge_force` per element too - see section 6).
2. Mounting/sensitivity filter: short resonant peak(s): `H_mount(s)` as one or two biquads (resonance at 1-3 kHz Q 2-4,
   fitted) **[guess]**.
3. Source/load RC: first-order highpass `f_c = 1/(2 pi R_in C_p)` (control `input_impedance` from the preamp) and optional
   cable capacitance loading in the case of passive output **[known]**.
4. Preamp: onboard EQ (bass, mid, treble, notch/phase, "brilliance"), as biquads; its input impedance sets 3. (The user's
   "few controls": volume, tone/treble, possibly notch.)
5. Blend with a mic (if the model has one) happens in the acoustic stage: blend control (piezo vs mic); in the chain they
   are two *outputs* of the Chain (`Pickup` and `Acoustic`) mixed after, so a Chain needs a `PiezoPlusMic` topology
   [Architecture doc section 3: a different Chain type].

No published, openly available *DSP* model of under-saddle pickup response was found in this pass (search returned magazine and
forum material only) **[src: none]**; therefore the filters are fitted to measurement/recordings. For fitting data: GuitarSet
(hexaphonic pickup + mic, CC BY 4.0) gives per-string piezo-like (hex) signals and a mic simultaneously, so
`piezo / mic` and `piezo / simulated bridge force` spectra can be fitted **[src: docs/instrument-datasets.md]**.

---------------------------------------------------------------------------------------------------------------------------

## 4. Simulation approaches and their cost

### 4.1 Position comb and aperture
- **Delay-based (waveguide)**: the digital waveguide already has two rails; the pickup reads `y(d) = right[d] + left[d]` (position
  tap). Cost: two delay-line reads with fractional interpolation. Dual tap for humbuckers/aperture: 2-4 taps (e.g. Gauss-Legendre
  points across the aperture window) with window weights; 4 taps = ~ 4 interpolated reads per string per sample **[guess;
  proposed in the architecture doc as "2-3 points"]**. Moving the pickup is a read position change (click-free, via
  interpolation / smoothing).
- **Window convolution** (for modal/FDTD strings): sample the string at the aperture points and apply weights `w_i`; or in
  modal form each mode's amplitude `sin(n*pi*d/L) * W(n*pi/L)` is precomputed: `y = sum_n a_n(t) * g_n` with `g_n` constant
  per pickup (cost = number of modes; this is what the Pianoteq-style modal engines would use **[guess]**).
- Cheaper alternative: a feed-forward comb with delay `2d/c` (the doc's "comb") only valid for an ideal string reflection; fine
  for a first version, with an extra 1-pole lowpass as aperture **[known]**.

### 4.2 Nonlinearity
Static map `f(x)` (polynomial of order 3-5, per Novak et al. or a rational/tanh-like function) on the *displacement-scale* signal
before the differentiator (equivalent output `d/dt f(x)`), then a derivative filter. A direct nonlinear then differentiate means
the nonlinearity acts on a signal with a `1/f` spectrum (low frequencies dominate), so its aliasing is limited; but
an order-5 polynomial creates up to 5x bandwidth so use 2x oversampling for high notes or **antiderivative anti-aliasing**
(1st/2nd-order ADAA for the static map; Parker, Zavalishin, Le Bivic, DAFx-16; Bilbao et al. 2017 **[known]**) rather than a
3-4x oversampled FIR **[guess]**. Differentiator: instead of differentiating after the map, in the ADAA form the derivative of
`F(x)` pairs naturally with it: `v[n] = (F(x[n]) - F(x[n-1]))/T` is an exact first-order difference **[known, nice property]**.

### 4.3 RLC
Biquad (2nd-order lowpass-resonator, bilinear transform with prewarp at `f_res`, `Q`): coefficients from `L`, `R`, `C_tot`,
`R_load`. Volume pot and tone: separate update functions `retune()` (the user's 2 controls: volume, tone) - volume changes the
load resistance and so `Q` and `f_res`; tone adds the shunt branch (more states: a 3rd-order system: solve as 2 biquads or
1 biquad + 1 one-pole, or a **Wave Digital Filter** / state-space for exact nonlinear-free LTI **[known]**). Cost: ~ 5-10
flops/sample per voice-channel for the pickup (all strings summed first, as the chain is linear after the nonlinear map)
**[guess]**. The coil inductance is slightly nonlinear (core saturation) but at guitar levels negligible; Zollner measured
frequency-dependent loss which a fitted parallel R-L ladder (Foster) can reproduce **[known qualitatively]**.

### 4.4 Cost per voice (rough, `f32`, 48 kHz, 6 strings) **[guess]**
Per-string: position taps (4 reads) + weights (4 mul-add) + static map (~ 6 flops) + 2x oversampling (when used,
~ 2x the map cost + 2 half-band FIRs ~ 16 flops) -> ~ 40-60 flops/string/sample. Summed strings once: RLC (~ 10 flops) and
tone/volume (~ 10). ~ 300 flops per sample for 6 strings -> ~ 14 Mflops/s per voice at 48 kHz, well within a budget
(< 1% of one modern core per voice) **[guess]**; monophonic basses 1-4 strings are cheaper.

### 4.5 Existing products (what is documented)
- **MODO Bass** (IK Multimedia): physical-modelling bass that explicitly models pickups (type, position, volume/tone) and
  strings/body; IK describes modelling of "pickup" physics but no implementation papers; **[verify product page; no technical
  source retrieved]**.
- **Pianoteq** (Modartt) electric pianos add-on: physical modelling with tines/reeds and pickup models; Modartt publishes a
  description of its modal engine in general, not the pickup details **[verify]**. Arturia Stage-73, Lounge Lizard EP-4
  (AAS: physical modelling of the tine + tonebar and pickup with "bark"), Applied Acoustics describes it as physical modelling
  without equations **[verify]**. Ample Sound / Shreddage are sample-based with scripted articulations (no pickup model; pickup
  choice = different sample sets) **[known]**. Commercial detail unavailable, so the academic papers (section 1-2) are the
  only citable basis **[src]**. Gabrielli et al. note that a commercial Clavinet product "explicitly employs physical models"
  but with no algorithm information available **[src, via search summary]**.

---------------------------------------------------------------------------------------------------------------------------

## 5. Data for our models and for validation

### 5.1 Instrument-by-instrument data to collect (status)
| Instrument | Pickup(s) | Data available now | Gap |
|---|---|---|---|
| Baixo LM Precision | split-coil P (alnico 5): 10.5 kOhm / 5.9 H **[src]** (the pair; each half 5.25 kOhm / 2.95 H) | R, L, magnet from Fender; the stagger of the halves (10 mm), aperture (12 mm), position (0.2 of the scale, 34 in) are **[guess]** | measure the halves' offset along the string and the distance from the bridge (Fender routing drawings; ~ 4 inches from the saddle? **[verify]**); the pots' values are from the rules of 1.5 (500k, 22 nF) **[guess]** |
| Jazz Bass | 2 single coils: neck 7.25k/3.2 H, bridge 7.5k/3.35 H, alnico 2 **[src]** | R, L, magnets | positions (bridge pickup ~ 1.75"? neck ~ 4"? from bridge **[verify]**) |
| StingRay | 1 humbucker + active 3-band | none (no source in this pass) | spec from Music Man (pickup DC R, magnet ceramic/alnico, preamp curve), pickup position |
| Siodoni 2-string bass | unknown (probably custom single coil or piezo) | none | ask the user which pickup; treat as a Jazz-like single coil until measured **[guess]** |
| Strat | 3 single coils | R 5.9 kOhm / L 2.4 H, the middle of the typical range **[verify]**; EGFxSet gives 5 pickup combinations for fitting **[src]** | positions 55 / 110 / 160 mm from the saddle for bridge/mid/neck (the setup's 0.085 / 0.17 / 0.247 of a 648 mm scale) **[verify; from standard Strat layout, confirm with a ruler on a drawing]** |
| Tele | bridge + neck single coils | typical R/L **[verify]** | positions, steel plate effect |
| Les Paul | 2 PAF-type humbuckers | R, L typical **[verify]** | positions on 24.75" scale |
| ES-335 | 2 humbuckers | same as PAF **[verify]** | semi-hollow: some body coupling to strings, handled by the body stage |
| Squier CV '60s Jazzmaster | wide single coil x2 | **[verify]** | position, wide aperture (~ 2 inch long along the string? **[verify]**) |
| Ibanez JEM | DiMarzio Evolution humbuckers | **[verify]** DiMarzio spec | position |
| Danelectro lipstick | two lipstick single coils | **[verify]** | position, a noticeably low-L pickup |
| Rhodes | magnetic pickup per tine | Pfeifle, Falaize, Sonderbo PDFs (not fully read) | extract pickup constants and nonlinear map from those papers |
| Wurlitzer 200A | electrostatic reed bank | OpenWurli, Pfeifle, patent | read the schematic bias/gap values; confirm 150 vs 170 V |
| Clavinet D6 | 2 single coils + switch | Gabrielli, Remaggi papers (read PDF) | extract coil data, positions, nonlinear map |
| CP-80 | piezo per string | none | service manual |
| Guitarron, viola caipira, acoustic guitars | under-saddle piezo | no direct data | fit from GuitarSet hex/mic (steel strings) |
| Upright bass | bridge piezo / wing | no data | design from physics |

### 5.2 Datasets for fitting and validation (from `docs/instrument-datasets.md`)
- **EGFxSet** (CC BY 4.0) https://zenodo.org/records/7044411 : all notes of a 22-fret Stratocaster in five pickup selector
  positions (bridge, bridge+middle, middle, middle+neck, neck), clean and through twelve effects; annotated with string, fret,
  pickup configuration **[src]** (https://egfxset.github.io ; DAFx 2024 paper). Use `Clean.zip`. Validation: for each string/fret,
  estimate the spectral envelope ratio `|X_bridge(f)| / |X_neck(f)|` per harmonic and compare with the predicted
  `|sin(n*pi*d_b/L) / sin(n*pi*d_n/L)|` and the RLC/loading differences **[plan]**. Caveat: only the combination (selector)
  is known, the guitar's wiring/loading is the same across positions, and no information on string height or the unit's
  actual pickup measurements **[known]**.
- **IDMT-SMT-Bass** (CC BY-NC-ND, research only) https://zenodo.org/records/7188892 : three 4-string basses x three pickup settings
  each, DI, isolated notes E1-G3 **[src]**; instrument and pickup models are not named; can be used to fit relative pickup
  transfer functions between settings (neck vs bridge: comb) and typical harmonic content vs pluck style, not absolute
  pickup parameters.
- **IDMT-SMT-Guitar** (NC-ND) : seven guitars with varied pickup settings **[src: docs]**.
- **GuitarSet** (CC BY 4.0): hexaphonic pickup + mic, acoustic steel string **[src: docs]**: fit piezo/mic ratio.
- Original measurements by the user (strongly recommended where it matters): sweep a string with a shaker/`audio` and measure
  the pickup voltage; sweep the pickup coil impedance (LCR meter: L, R and C with loading; Zollner's method) and measure the
  magnitude response with a function generator and a small driver coil. A cheap alternative for the user: record
  the instrument's own guitar through an interface at 96 kHz, DI, in each switch position.

---------------------------------------------------------------------------------------------------------------------------

## 6. Recommended design for the `Pickup` stages

### 6.1 Interface gap (done)
Taps exist: `Pickup::tap_positions()` and `PickupInput::taps`, `taps_h`, `tap_velocity`, `bridge_force`, `motion_h` (`stage.rs`;
`tests/taps.rs`). The text below is the original proposal, kept for the reasoning.
`ResonatorOut { bridge_force, contact_velocity, motion }` and `PickupInput { element, motion, velocity }` (read from
`crates/lm-modeling/src/stage.rs`) are enough for a vertical-only magnetic pickup at **one point**, but not for:
- an *aperture* or *humbucker* (needs motion at several positions: `Resonator` has to expose `motion_at(x)` or a small array
  `motion[K]` (K = 4 sample points) per string, positions chosen by the Pickup's params);
- a *piezo* (needs `bridge_force`, which is in `ResonatorOut` but not in `PickupInput`; add `bridge_force: f32`);
- polarisation (a second transverse component `motion_h`).
Proposal: extend `PickupInput` with `bridge_force`, `motion_h`, and `taps: [f32; 4]` (displacement at the tap offsets
requested by the pickup; the Pickup publishes `tap_positions()`; the Resonator's `retune` receives them) **[guess]**. Tap positions
change only on pickup selection (not per sample).

### 6.2 Data model (Params, `Copy`, plain data; presets as Rust consts)
As built (the sketch below is the first proposal):
- One table of electrical values: `components.rs` (`PRECISION_SPLIT_COIL`, `JAZZ_BRIDGE_SINGLE`, `JAZZ_NECK_SINGLE`,
  `STRAT_SINGLE`, `PAF`, each with its source tag). The values are the pickup's totals (a humbucker's pair as connected).
  The per-model `PAF_COIL`/`PRECISION_HALF`/`JAZZ_NECK` copies of earlier code are gone.
- `PickupDef` carries the geometry the stage needs: `coil_spacing_mm`, `strings_per_coil` (a split coil reads its own
  strings), `gap_bass_mm`/`gap_treble_mm`, `pole_radius_mm`, `aperture_mm`.
- `PickupSetup` (the placed pickups, fractions of the scale from the bridge) plus its wiring is a `PickupRig`
  (`components.rs`); a model that names a rig fully specifies its pickups and their wiring.
- `pickup/adapter.rs` turns a rig into `MagneticParams` (`magnetic_params`): coils in metres (`fraction * scale_length`,
  the unit conversion happens only there), halves of a humbucker (`coil_electrical`: DCR/2, `L/(2+2k)`, terminal
  capacitance kept), winding and magnet signs (a humbucker's second coil reversed), per-string weights, and the output
  calibration (`magnet_gain` from the magnet, `REF_STRING_VELOCITY_M_S` and `REF_PICKUP_OUTPUT_V`, both **[guess]**).
- Digital level: pickup output is in volts; 1 V is 0 dBFS (`adapter::FULL_SCALE_V`, `volts_to_dbfs`).
- Each coil has a `polarity` (winding sense) and a `magnet_sign`; the string sign (`string_sign()`, their product) goes
  into the wiring network, a uniform hum is induced per coil with the magnet sign only, so a reversed winding cancels it
  (`MagneticPickup::tick_with_hum`).
- Wiring: `pickup/presets.rs` holds the schematics (Precision: one split coil, 500k volume, 500k tone with 22 nF, one
  position; Strat; Les Paul; Jazz). `NO_WIRING` for acoustic models.
Original sketch:
```rust
pub struct MagneticCoil {
    pub pos_from_bridge_m: f32,   // centre of the coil's window along the string (m)
    pub aperture_m: f32,          // effective window width (m)
    pub polarity: f32,            // +1 / -1 (humbucker coil sense)
    pub strings: [f32; MAX_STRINGS], // per-string weight (split coil, rail/pole stagger, 0..1 leakage)
    pub gap_m: f32,               // rest string-pole distance (sets nonlinearity scaling)
    pub pull: f32,                // magnet strength -> string pull (wolf) feedback, 0 = off
}
pub struct MagneticPickup {
    pub coils: [MagneticCoil; 2],         // 1 or 2; 2 = humbucker or split
    pub wiring: Wiring,                   // Series | Parallel | Single(i) | OutOfPhase
    pub nonlin: [f32; 5],                 // static map polynomial / or rational params (Novak-style alpha_n)
    pub l_henry: f32, pub r_ohm: f32, pub c_wind_f: f32, pub q_loss: f32, // coil (per wiring)
    pub magnet_gain: f32,                 // overall output scale (alnico2..ceramic)
    pub pol_h: f32,                       // horizontal-polarisation sensitivity
}
pub struct PickupCircuit {                // pots, cable, amp input
    pub cable_f: f32, pub vol_pot_ohm: f32, pub tone_pot_ohm: f32, pub tone_cap_f: f32, pub amp_in_ohm: f32,
    pub preamp: Option<ActivePreamp>,     // StingRay: bass/treble(/mid) shelves + headroom
}
pub struct PiezoPickup { pub sens: f32, pub c_p_f: f32, pub mount: [Biquad2; 2], pub preamp_in_ohm: f32, pub eq: PiezoEq }
pub struct ElectrostaticPickup { pub bias_v: f32, pub gap_m: f32, pub r_in_ohm: f32 } // Wurlitzer
pub struct TinePickup { pub offset: f32, pub nonlin: ..., pub coil: ... }              // Rhodes
```
- Selector (the user's control `pickup` 0..1/enum): a set of constants `PickupSetup` listing which pickups are active and
  their wiring (Strat 5 positions, Tele 2, PRECISION single). Blend (Jazz) = continuous gain between pickups.
- User controls (few): selector, volume, tone, (StingRay: bass, treble), (Rhodes: voicing/"bark"), (Wurlitzer: "bark"/gap), (piezo:
  tone, blend with mic).
- Presets over presets (as built: the components' layers and rigs): `PRECISION_SPLIT_COIL`, `JAZZ_BRIDGE_SINGLE`, `STINGRAY_HUMBUCKER`, `STRAT_SINGLE`, `TELE_BRIDGE`, `PAF`, etc.
  as already listed in section 5 of the architecture doc, plus `JAZZMASTER_WIDE`, `LIPSTICK`, `DIMARZIO_EVOLUTION`,
  `RHODES_TINE`, `WURLY_REED`, `CLAV_D6_{A,B}`, `CP80_PIEZO`.

### 6.3 Signal flow (per voice)
1. For each string: taps `y_k` (vertical), weight per coil and per string, aperture weights, sum -> `x_coil_j`.
2. Nonlinear map with ADAA (or 2x) per coil: `F(x/gap)`; `u_j = (F[n] - F[n-1])/T` (derivative included).
3. Sum coils per wiring (+/-). Series: add; parallel: change the RLC parameters, keep the sum.
4. Sum the strings; one RLC biquad (plus tone path) -> optional preamp -> out. Linear stage after the sum = one filter per
   voice, not per string.
5. Magnet pull term (optional): per string force `-g(x)` into `Resonator::drive`.
Piezo: `bridge_force_i -> sum -> mount biquads -> highpass (R_in*C_p) -> EQ`. Wurlitzer/Rhodes: one "string" per voice (single tine/
reed), the same flow with `TinePickup`/`ElectrostaticPickup`.

### 6.4 Cost
Estimated 40-60 flops/string/sample plus ~ 20 for the common RLC and tone; 6 strings ~ 300 flops -> negligible. Per-sample alloc
none; no `Vec` after `new`; params via `retune` with smoothing; `taps` arrays fixed size **[guess]**.

### 6.5 Validation plan
1. **Comb notches**: feed an ideal plucked string of known `L` with the pickup at `d`; the spectrum of each harmonic `n` must
   equal `sin(n*pi*d/L)` within 0.5 dB for the unloaded, aperture-free case; notches at `n = k*L/d`. Humbucker: extra notch pattern
   from the coil spacing `s`.
2. **Aperture**: verify the first null of `sinc(k*a/2)` for synthetic standing waves.
3. **RLC peak**: swept sinusoid through the electrical block; peak at `1/(2*pi*sqrt(L*C))` within 2%, `Q` within 10% of the
   preset's value; pot-volume position changes match the closed-form loading; the `L` and `R` from Fender data above.
4. **Harmonics vs height**: sinusoidal 82 Hz at several `gap` values; compare 2nd/3rd harmonic ratios with Novak's
   `alpha_n` (rough -20 dB at 5 mm / their displacement scale) and the trend (distortion grows as gap shrinks) **[src for the model;
   absolute dB must be checked against the paper's tables]**.
5. **Recordings**: EGFxSet Strat selector positions (per-harmonic envelopes and the ratio between positions); IDMT-SMT-Bass
   neck-vs-bridge settings (relative spectra, Bark distance); GuitarSet piezo/mic; CC BY-NC-ND data used only for fitting numbers.
6. **Electric pianos**: Rhodes/Wurlitzer bark vs velocity: spectral centroid vs hammer velocity monotonic and matching
   published measurements (Pfeifle / Sonderbo) **[verify target numbers]**; Clavinet switch positions comb patterns.
7. **Real-time**: allocation-free test (existing infrastructure), alias check (ADAA/oversampled difference below -60 dB for a
   10 kHz test of the map).

---------------------------------------------------------------------------------------------------------------------------

## 7. Sources
- Horton & Moore, Am. J. Phys. 77(2), 2009 - https://users.manchester.edu/Facstaff/GWClark/PHYS301/AJP%20Articles/AJP%20Electric%20Guitar%20pickup.pdf , https://scholarship.rollins.edu/stud_fac/14
- Paiva, Pakarinen, Valimaki, "Acoustics and Modeling of Pickups", JAES 60(10), 2012 - https://aes2.org/publications/elibrary-page/?id=16551
- Novak et al., "Measurements and Modeling of the Nonlinear Behavior of a Guitar Pickup at Low Frequencies", Appl. Sci. 7(1):50, 2017 - https://mdpi.com/2076-3417/7/1/50
- Novak et al., "Experimental Study of Guitar Pickup Nonlinearity", DAFx-2018 - https://dafx.de/paper-archive/details/JCqRtbANQpElhfD0MhcwmA (PDF https://www.dafx.de/paper-archive/2018/papers/DAFx2018_paper_39.pdf)
- Guadagnin et al., ISMA 2017 - https://isma2017.cirmmt.mcgill.ca/proceedings/pdf/ISMA_2017_paper_40.pdf
- Lemarquand & Lemarquand, IEEE Trans. Magn. 43(9) - https://hal.archives-ouvertes.fr/file/index/docid/436999/filename/IEEE_43_9_lemarquand.pdf
- Remaggi, Gabrielli, Paiva, Valimaki, Squartini, "A pickup model for the Clavinet", DAFx-12 - https://dafx.de/paper-archive/details/LLNq5mLTHOeoFVjy2lRN-w
- Gabrielli, Valimaki, Bilbao, "Real-time emulation of the Clavinet", EURASIP JASP 2013:103 - https://asp-eurasipjournals.springeropen.com/articles/10.1186/1687-6180-2013-103
- Pfeifle, "Real-time Physical Model of a Wurlitzer and Rhodes Electronic Piano", DAFx-17 - https://dafx.de/paper-archive/details/W0D0fMDJBUxiacAi_398wg
- Falaize & Helie, Rhodes port-Hamiltonian model - https://afalaize.github.io/posts/rhodes
- Sonderbo, Aalborg MSc thesis - https://projekter.aau.dk/projekter/files/719175589/Master_Thesis_Real_time_physical_model_of_the_Rhodes_Electric_Piano_Tobias_Sonderbo.pdf
- OpenWurli - https://github.com/hal0zer0/openwurli ; US2881650 - https://patents.google.com/patent/US2881650
- Valimaki et al. 2006 review - https://www.ece.uvic.ca/~bctill/papers/numacoust/V%c3%a4lim%c3%a4ki_etal_2006.pdf
- Zollner, *Physik der Elektrogitarre* (book) **[known; not fetched]**
- Fender pickup spec pages (P-bass, Jazz Bass) - URLs in table 1.6
- Piezo loading: https://www.premierguitar.com/tools-for-the-task-under-saddle-pickup-systems , https://www.diyaudio.com/community/goto/post?id=5304622 (anecdotal)
- EGFxSet - https://zenodo.org/records/7044411 , https://egfxset.github.io ; datasets overview `docs/instrument-datasets.md`

## 8. Open items (to close before freezing presets)
1. Read the PDFs of Paiva JAES 2012, Remaggi DAFx-12, Gabrielli 2013, Pfeifle DAFx-17, Falaize 2016 and Novak DAFx-18 for equations
   and coefficients (this pass only reached abstracts or summaries).
2. Collect measured R/L/C and positions for Strat, Tele, PAF, Jazzmaster, lipstick, DiMarzio Evolution, StingRay (manufacturer pages or
   an LCR measurement by the user on their real instruments). Still open: the Strat's 5.9 kOhm / 2.4 H and the PAF's
   7.7 kOhm / 4.5 H are **[verify]** (midpoints of typical ranges, no spec sheet in our sources).
3. StingRay preamp EQ curves and the Wurlitzer 200A bias voltage/gap (schematics).
4. The interface change of 6.1 is in place (`stage.rs`); the resonator side fills the taps.
5. Correct the section 4.12 citation in the architecture doc.
6. The Precision's stagger (10 mm), aperture (12 mm), winding capacitance (150 pF) and the pots (500k, 500k, 22 nF) are
   **[guess]**; the two reference numbers of the output calibration (0.1 m/s, 0.2 V) are **[guess]** and should be checked
   against a recording of a passive bass on a typical pluck (the level of a dataset pluck, the IDMT-SMT-Bass DI files).
7. The stiff poles of a network (a 1 ohm pot leg, sub-nanosecond time constants) ring at about 1e-21 for seconds under the
   bilinear transform; the stages' output silence floor (`numeric::SILENCE_FLOOR`, 1 pV) hides it. The filter itself is
   in `lm_dsp::analog::network`; a pole-zero check there would remove the ringing at the source.
