//! The wiring of an instrument as a passive network (docs/pickup-simulation.md 1.5, 1.7, 6.2).
//!
//! A model's wiring schematic is plain data: which pickups the selector connects at each position and how their
//! coils are wired (series, parallel, split, out of phase), the volume pots (value, taper, treble bleed), the tone
//! pots with their caps, and the load (cable capacitance, amplifier input resistance and capacitance). The
//! controls are the instrument's own: switch position, pot rotations, push-pull coil modes.
//!
//! Whenever a control moves, [`PickupCircuit::set`] writes the network of the present position (each coil is its
//! DC resistance in series with its inductance, with the winding capacitance across its terminals and an
//! optional eddy-loss resistance across the inductance) and solves it with `lm_dsp::analog::network`. The EMF
//! sources are independent, so each gets its own small state-space filter with the other sources shorted
//! (superposition): the output is the sum of the filters' outputs. A series pair is one source (summed EMFs,
//! `L1 + L2 + 2kM`, `R1 + R2`), a parallel pair is two. No allocation anywhere.

use crate::numeric::flush64;
use lm_dsp::analog::network::{MAX_NODES, MAX_PARTS, MAX_STATES, Network, NetworkFilter, Part};

/// Most coils across all pickups of an instrument.
pub const MAX_COILS: usize = 4;
/// Most pickup units (a unit is 1 or 2 coils, e.g. a single coil or a humbucker).
pub const MAX_UNITS: usize = 4;
/// Most selector positions.
pub const MAX_POSITIONS: usize = 8;
/// Most volume pots.
pub const MAX_VOLUMES: usize = 4;
/// Most tone circuits.
pub const MAX_TONES: usize = 4;
/// Most independent EMF sources (series pairs count once, parallel coils twice).
pub const MAX_BRANCHES: usize = 4;

/// Why a wiring schematic could not be solved. The circuit is left silent when it happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CircuitError {
    /// The network needs more nodes than the solver holds.
    TooManyNodes { nodes: usize, limit: usize },
    /// The load hangs on a node the network does not have.
    LoadNodeOutOfRange { node: usize, nodes: usize },
    /// The network needs more parts than the solver holds (the parts past the limit would be dropped).
    TooManyParts { limit: usize },
    /// The network needs more reactive states than the solver holds.
    TooManyStates { limit: usize },
}

/// The node layout's check: the network must fit the solver and the output node must be one of its nodes. The
/// schematic's own caps (branches, volumes, tones) keep the layout within [`MAX_NODES`]; a layout that would not fit
/// is an error, not a silently smaller network.
pub fn check_layout(nodes: usize, load_node: usize, limit: usize) -> Result<(), CircuitError> {
    if nodes > limit {
        return Err(CircuitError::TooManyNodes { nodes, limit });
    }
    if load_node >= nodes {
        return Err(CircuitError::LoadNodeOutOfRange { node: load_node, nodes });
    }
    Ok(())
}

/// The electrical values of one coil. Zero `r_loss_ohm` means no eddy-loss resistor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoilElectrical {
    /// DC resistance, ohms.
    pub r_dc_ohm: f32,
    /// Inductance, henries.
    pub l_henry: f32,
    /// Winding capacitance across the coil, farads.
    pub c_wind_f: f32,
    /// Resistance in parallel with the inductance standing for eddy and core losses (0: none).
    pub r_loss_ohm: f32,
}

impl CoilElectrical {
    /// A coil with no loss resistor.
    pub const fn new(r_dc_ohm: f32, l_henry: f32, c_wind_f: f32) -> Self {
        Self { r_dc_ohm, l_henry, c_wind_f, r_loss_ohm: 0.0 }
    }
}

/// How the coils of one pickup unit are wired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoilMode {
    /// Both coils in series, string signals adding (the standard humbucker).
    Series,
    /// Both coils in parallel (a quarter of the inductance for equal coils).
    Parallel,
    /// Only coil `i` of the unit (coil split); the other is disconnected.
    Single(u8),
    /// Series with the second coil reversed (out of phase).
    OutOfPhase,
}

/// How a pot's resistance follows its rotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taper {
    /// Linear.
    Linear,
    /// Audio (log) taper: 10 % of the resistance at half rotation.
    Audio,
    /// Reverse audio.
    ReverseAudio,
}

impl Taper {
    /// The resistance fraction `0..=1` at rotation `p` `0..=1`.
    pub fn fraction(self, p: f32) -> f32 {
        let p = p.clamp(0.0, 1.0);
        let audio = |p: f32| if p <= 0.5 { 0.2 * p } else { 0.1 + 1.8 * (p - 0.5) };
        match self {
            Taper::Linear => p,
            Taper::Audio => audio(p),
            Taper::ReverseAudio => 1.0 - audio(1.0 - p),
        }
    }
}

/// A treble bleed across the top of a volume pot: a cap, with an optional resistor in series and one in parallel
/// with the cap (0 = none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bleed {
    /// The cap, farads.
    pub cap_f: f32,
    /// Resistor in series with the cap, ohms.
    pub series_ohm: f32,
    /// Resistor across the cap, ohms.
    pub parallel_ohm: f32,
}

/// A volume pot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PotSpec {
    /// Total resistance, ohms.
    pub ohms: f32,
    /// Taper.
    pub taper: Taper,
    /// Optional treble bleed.
    pub bleed: Option<Bleed>,
}

/// A tone control: the pot in series with the cap, from the pickup's hot node to ground. Rotation 1 is the
/// pot at full resistance (tone open), 0 the cap alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneSpec {
    /// Pot resistance, ohms.
    pub pot_ohms: f32,
    /// Taper.
    pub taper: Taper,
    /// Tone cap, farads.
    pub cap_f: f32,
    /// `false`: hung on the hot node of the volume pot of the unit that selects it (the tone before the volume).
    /// `true`: hung on the node where the volume pots' wipers join, the sum of every selected pickup (the Jazz Bass's
    /// one shared tone, after the volumes). Every unit that uses a shared tone names the same tone index.
    pub on_sum: bool,
}

/// The fixed part of a pickup unit's wiring: which coils, and which volume and tone it feeds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitSpec {
    /// Index of its first coil in the coil list.
    pub first_coil: u8,
    /// 1 or 2 coils.
    pub n_coils: u8,
    /// Coupling coefficient between its two coils (series inductance `L1 + L2 +- 2 k sqrt(L1 L2)`).
    pub mutual_k: f32,
    /// The volume pot its signal goes through (units sharing one share a hot node).
    pub volume: u8,
    /// The tone circuit hung on its hot node while it is selected.
    pub tone: Option<u8>,
}

/// What the selector does with one unit at one position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitHookup {
    /// Connected.
    pub on: bool,
    /// How its coils are wired in this position.
    pub mode: CoilMode,
    /// Whole unit reversed (out of phase with the others).
    pub reversed: bool,
}

impl UnitHookup {
    /// Not connected.
    pub const OFF: Self = Self { on: false, mode: CoilMode::Series, reversed: false };
    /// Connected, standard wiring (series for a humbucker).
    pub const ON: Self = Self { on: true, mode: CoilMode::Series, reversed: false };
    /// Connected with the given coil wiring.
    pub const fn with(mode: CoilMode) -> Self {
        Self { on: true, mode, reversed: false }
    }
}

/// One selector position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchPosition {
    /// What each unit does.
    pub units: [UnitHookup; MAX_UNITS],
    /// The bass-cut filter is in circuit in this position (needs [`WiringSchematic::bass_cut`]).
    pub bass_cut: bool,
}

/// A passive bass cut: a series capacitor from the summed signal to the output, with a shunt resistor at the output
/// (a first-order high-pass; the cut is in or out with a selector position, see [`SwitchPosition::bass_cut`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BassCut {
    /// The series capacitor, farads.
    pub cap_f: f32,
    /// The shunt resistor at the output, ohms (with the cap: the corner is `1 / (2 pi R C)`).
    pub shunt_ohm: f32,
}

/// A model's wiring schematic (a Rust constant per model).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WiringSchematic {
    /// Pickup units (1..=MAX_UNITS).
    pub n_units: u8,
    /// Their wiring.
    pub units: [UnitSpec; MAX_UNITS],
    /// Selector positions.
    pub n_positions: u8,
    /// What each position connects.
    pub positions: [SwitchPosition; MAX_POSITIONS],
    /// Volume pots.
    pub n_volumes: u8,
    /// The pots.
    pub volumes: [PotSpec; MAX_VOLUMES],
    /// Tone circuits.
    pub n_tones: u8,
    /// The circuits.
    pub tones: [ToneSpec; MAX_TONES],
    /// The passive bass cut, if the instrument has one (switched by the selector positions).
    pub bass_cut: Option<BassCut>,
}

impl WiringSchematic {
    /// One single coil straight to the load (no pots, no tone): a Rhodes pickup, a lone coil in a test.
    pub fn single_pickup() -> Self {
        let unit = UnitSpec { first_coil: 0, n_coils: 1, mutual_k: 0.0, volume: 0, tone: None };
        let pos = SwitchPosition {
            units: [UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF, UnitHookup::OFF],
            bass_cut: false,
        };
        // a 1 Gohm "pot" at full rotation: transparent
        let pot = PotSpec { ohms: 1.0e9, taper: Taper::Linear, bleed: None };
        Self {
            n_units: 1,
            units: [unit; MAX_UNITS],
            n_positions: 1,
            positions: [pos; MAX_POSITIONS],
            n_volumes: 1,
            volumes: [pot; MAX_VOLUMES],
            n_tones: 0,
            tones: [ToneSpec { pot_ohms: 1.0, taper: Taper::Linear, cap_f: 1e-9, on_sum: false }; MAX_TONES],
            bass_cut: None,
        }
    }
}

/// The instrument's own controls (all `0..=1` rotations).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WiringControls {
    /// Selector position index.
    pub switch: u8,
    /// Volume pot rotations (1 = full).
    pub volume: [f32; MAX_VOLUMES],
    /// Tone rotations (1 = open).
    pub tone: [f32; MAX_TONES],
    /// Push-pull coil modes that override the selector's (coil split, series/parallel switch).
    pub mode_override: [Option<CoilMode>; MAX_UNITS],
    /// The balance pot's gang of each unit (a dual-gang blend, `0..=1`: 1 passes the unit whole, 0 cuts it; see
    /// [`blend_resistance`]). At 1 no gang is in circuit at all, so an instrument without a balance pot is untouched.
    pub blend: [f32; MAX_UNITS],
}

impl Default for WiringControls {
    fn default() -> Self {
        Self {
            switch: 0,
            volume: [1.0; MAX_VOLUMES],
            tone: [1.0; MAX_TONES],
            mode_override: [None; MAX_UNITS],
            blend: [1.0; MAX_UNITS],
        }
    }
}

/// The resistance, ohms, one gang of a dual-gang balance (blend) pot puts in series with its pickup at rotation `p`
/// `0..=1` (1: the gang passes its pickup whole, 0 ohms; 0: the pickup is cut). It is in series with the pickup and
/// shunts nothing, so a gang at its end cuts its pickup without touching the others or the output. The taper stands
/// for the M/N taper of a balance pot with a centre detent: it is nearly a short over the first part of the travel
/// and climbs steeply after, `1 Gohm * (1 - p)^4`, so against an amplifier input of a megohm the far pickup is
/// down 60 dB at the end of the travel and down 6 dB a third of the way in **[guess: the values of the pot]**.
///
/// What a search of the literature and the parts catalogues found (15/12): the balance (blend) pots sold for this are
/// 250 kohm, linear taper, split shaft, with a centre detent (the CTS "Balance-Blend" pot, Philadelphia Luthier Tools
/// listing; the Goeldo and Sadowsky "M/N" 250k balance pots, Thomann), and a bass forum describes a blend pot as two
/// stacked volume pots whose result at the centre depends on the taper. No source reached gives the pot's lug wiring or the
/// curve of its two tracks, so the stand-in stays a guess; a faithful one is two 250 kohm linear tracks, each with its
/// share to ground (a divider per gang, which the network does not have: a shunt on the shared hot node would short
/// it).
pub fn blend_resistance(p: f32) -> f64 {
    let q = f64::from(1.0 - p.clamp(0.0, 1.0));
    let q2 = q * q;
    1.0e9 * q2 * q2
}

/// What hangs on the output: cable and amplifier input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    /// Cable capacitance, farads (about 100 pF per metre).
    pub cable_f: f32,
    /// Amplifier input resistance, ohms.
    pub amp_r_ohm: f32,
    /// Amplifier input capacitance, farads.
    pub amp_c_f: f32,
}

impl Load {
    /// A 4.5 m cable into a 1 MOhm input. **[guess]**
    pub const STANDARD: Self = Self { cable_f: 450e-12, amp_r_ohm: 1.0e6, amp_c_f: 20e-12 };
}

#[derive(Clone, Copy, Debug, Default)]
struct Branch {
    w: [f64; MAX_COILS],
    r: f64,
    l: f64,
    c: f64,
    r_loss: f64,
    volume: usize,
    /// The balance gang's series resistance after the winding, ohms (0: none)
    series: f64,
}

/// A part counter that records when the network's capacity is exceeded (no panic on the audio thread; the caller
/// turns the record into an error).
struct Builder<'a> {
    net: &'a mut Network,
    parts: usize,
    states: usize,
    /// The first capacity the network ran out of, if any: the network is then not solvable and is an error.
    full: Option<CircuitError>,
}

impl Builder<'_> {
    fn add(&mut self, a: usize, b: usize, part: Part) {
        if a == b {
            return;
        }
        if self.parts >= MAX_PARTS {
            self.full.get_or_insert(CircuitError::TooManyParts { limit: MAX_PARTS });
            return;
        }
        let reactive = !matches!(part, Part::R(_));
        if reactive {
            if self.states >= MAX_STATES {
                self.full.get_or_insert(CircuitError::TooManyStates { limit: MAX_STATES });
                return;
            }
            self.states += 1;
        }
        self.parts += 1;
        self.net.add(a, b, part);
    }
}

/// The solved wiring of one instrument.
#[derive(Clone, Debug)]
pub struct PickupCircuit {
    filters: [NetworkFilter; MAX_BRANCHES],
    nets: [Network; MAX_BRANCHES],
    branches: [Branch; MAX_BRANCHES],
    n_branches: usize,
}

impl PickupCircuit {
    /// Build (no parts yet: silent until [`PickupCircuit::set`]).
    pub fn new(rate: f64) -> Self {
        Self {
            filters: core::array::from_fn(|_| NetworkFilter::new(rate)),
            nets: core::array::from_fn(|_| Network::new(3, 1, 2)),
            branches: [Branch::default(); MAX_BRANCHES],
            n_branches: 0,
        }
    }

    /// Silence the states.
    pub fn reset(&mut self) {
        for f in &mut self.filters {
            f.reset();
        }
    }

    /// Which coils feed the present network (the others need not be computed).
    pub fn coils_used(&self) -> [bool; MAX_COILS] {
        let mut used = [false; MAX_COILS];
        for b in &self.branches[..self.n_branches] {
            for (u, w) in used.iter_mut().zip(b.w) {
                *u |= w != 0.0;
            }
        }
        used
    }

    /// Write and solve the network of the present controls. `coils` are the coils' electrical values and
    /// `polarity` the sign each coil's string EMF has in the standard series wiring. Allocation-free.
    ///
    /// A schematic that cannot be solved (see [`CircuitError`]) leaves the circuit silent; use
    /// [`PickupCircuit::try_set`] to see the error.
    pub fn set(
        &mut self,
        coils: &[CoilElectrical; MAX_COILS],
        polarity: &[f32; MAX_COILS],
        sch: &WiringSchematic,
        ctl: &WiringControls,
        load: &Load,
    ) {
        let _ = self.try_set(coils, polarity, sch, ctl, load);
    }

    /// As [`PickupCircuit::set`], returning the reason when the schematic cannot be solved. On error the circuit
    /// is left silent.
    pub fn try_set(
        &mut self,
        coils: &[CoilElectrical; MAX_COILS],
        polarity: &[f32; MAX_COILS],
        sch: &WiringSchematic,
        ctl: &WiringControls,
        load: &Load,
    ) -> Result<(), CircuitError> {
        let r = self.write_network(coils, polarity, sch, ctl, load);
        if r.is_err() {
            self.n_branches = 0;
        }
        r
    }

    fn write_network(
        &mut self,
        coils: &[CoilElectrical; MAX_COILS],
        polarity: &[f32; MAX_COILS],
        sch: &WiringSchematic,
        ctl: &WiringControls,
        load: &Load,
    ) -> Result<(), CircuitError> {
        let n_pos = (sch.n_positions as usize).clamp(1, MAX_POSITIONS);
        let pos = &sch.positions[(ctl.switch as usize).min(n_pos - 1)];
        let mut n_br = 0;
        let mut vol_on = [false; MAX_VOLUMES];
        let mut tone_hot = [usize::MAX; MAX_TONES]; // the volume group each active tone hangs on
        for u in 0..(sch.n_units as usize).min(MAX_UNITS) {
            let hook = &pos.units[u];
            if !hook.on {
                continue;
            }
            let spec = &sch.units[u];
            let first = spec.first_coil as usize;
            let nc = (spec.n_coils as usize).clamp(1, 2).min(MAX_COILS.saturating_sub(first));
            if nc == 0 {
                continue;
            }
            let vol = (spec.volume as usize).min(MAX_VOLUMES - 1);
            let series = if ctl.blend[u] < 1.0 { blend_resistance(ctl.blend[u]) } else { 0.0 };
            let mode = ctl.mode_override[u].unwrap_or(hook.mode);
            let sign = if hook.reversed { -1.0 } else { 1.0 };
            let coil = |i: usize| {
                let c = &coils[first + i];
                (f64::from(c.r_dc_ohm), f64::from(c.l_henry), f64::from(c.c_wind_f), f64::from(c.r_loss_ohm))
            };
            let pol = |i: usize| f64::from(polarity[first + i]) * sign;
            let mut push = |b: Branch, n_br: &mut usize| {
                if *n_br < MAX_BRANCHES {
                    self.branches[*n_br] = b;
                    *n_br += 1;
                }
            };
            let mode = if nc == 1 { CoilMode::Single(0) } else { mode };
            match mode {
                CoilMode::Single(i) => {
                    let i = (i as usize).min(nc - 1);
                    let (r, l, c, rl) = coil(i);
                    let mut w = [0.0; MAX_COILS];
                    w[first + i] = pol(i);
                    push(Branch { w, r, l, c, r_loss: rl, volume: vol, series }, &mut n_br);
                }
                CoilMode::Parallel => {
                    for i in 0..nc {
                        let (r, l, c, rl) = coil(i);
                        let mut w = [0.0; MAX_COILS];
                        w[first + i] = pol(i);
                        push(Branch { w, r, l, c, r_loss: rl, volume: vol, series }, &mut n_br);
                    }
                }
                CoilMode::Series | CoilMode::OutOfPhase => {
                    let flip = if mode == CoilMode::OutOfPhase { -1.0 } else { 1.0 };
                    let (r1, l1, c1, rl1) = coil(0);
                    let (r2, l2, c2, rl2) = coil(1);
                    let m = flip * 2.0 * f64::from(spec.mutual_k) * libm::sqrt(l1 * l2);
                    let c = if c1 > 0.0 && c2 > 0.0 { c1 * c2 / (c1 + c2) } else { c1.max(c2) };
                    let mut w = [0.0; MAX_COILS];
                    w[first] = pol(0);
                    w[first + 1] = flip * pol(1);
                    let rl = if rl1 > 0.0 && rl2 > 0.0 { rl1 + rl2 } else { 0.0 };
                    push(Branch { w, r: r1 + r2, l: (l1 + l2 + m).max(1e-6), c, r_loss: rl, volume: vol, series }, &mut n_br);
                }
            }
            vol_on[vol] = true;
            if let Some(t) = spec.tone {
                let t = (t as usize).min(MAX_TONES - 1);
                tone_hot[t] = vol;
            }
        }
        self.n_branches = n_br;
        for b in &mut self.branches[n_br..] {
            *b = Branch::default();
        }

        // node layout: 0 ground, 1 the active source's input, then the sources' middles, the hot nodes, the
        // tone and bleed nodes, the output
        let mut next = 2;
        let mut mid = [0usize; MAX_BRANCHES];
        for m in mid.iter_mut().take(n_br) {
            *m = next;
            next += 1;
        }
        // the node after the winding capacitance of a branch that has a balance gang behind it
        let mut pre = [0usize; MAX_BRANCHES];
        for (k, b) in self.branches[..n_br].iter().enumerate() {
            if b.series > 0.0 {
                pre[k] = next;
                next += 1;
            }
        }
        let mut hot = [0usize; MAX_VOLUMES];
        let mut bleed_node = [0usize; MAX_VOLUMES];
        for v in 0..MAX_VOLUMES {
            if vol_on[v] {
                hot[v] = next;
                next += 1;
                if sch.volumes[v].bleed.is_some() {
                    bleed_node[v] = next;
                    next += 1;
                }
            }
        }
        let mut tone_node = [0usize; MAX_TONES];
        for t in 0..(sch.n_tones as usize).min(MAX_TONES) {
            if tone_hot[t] != usize::MAX && vol_on[tone_hot[t]] {
                tone_node[t] = next;
                next += 1;
            }
        }
        let out = next;
        // the bass cut's output node, when the cut is in circuit: the load hangs there, behind the series cap
        let bass_on = pos.bass_cut && sch.bass_cut.is_some();
        let load_node = if bass_on { next + 1 } else { out };
        let nodes = if bass_on { next + 2 } else { next + 1 };
        check_layout(nodes, load_node, MAX_NODES)?;

        // prewarp the bilinear transform at the dominant resonance: the coils (all sources shorted, so their
        // inductances in parallel) against every capacitance at the hot nodes and the load
        let mut inv_l = 0.0;
        let mut c_tot = f64::from(load.cable_f + load.amp_c_f);
        for b in &self.branches[..n_br] {
            inv_l += 1.0 / b.l.max(1e-6);
            c_tot += b.c;
        }
        let warp_hz =
            if n_br > 0 && c_tot > 0.0 { 1.0 / (2.0 * core::f64::consts::PI * libm::sqrt(c_tot / inv_l)) } else { 0.0 };

        for a in 0..n_br {
            let mut net = Network::new(nodes, 1, load_node);
            let mut bd = Builder { net: &mut net, parts: 0, states: 0, full: None };
            for (k, b) in self.branches[..n_br].iter().enumerate() {
                let src = if k == a { 1 } else { 0 };
                let h = hot[b.volume];
                // (the winding's own node: the pot's hot node, or the one before the balance gang)
                let w = if b.series > 0.0 { pre[k] } else { h };
                bd.add(src, mid[k], Part::R(b.r.max(1e-3)));
                bd.add(mid[k], w, Part::L(b.l.max(1e-6)));
                if b.r_loss > 0.0 {
                    bd.add(mid[k], w, Part::R(b.r_loss));
                }
                if b.c > 0.0 {
                    bd.add(w, 0, Part::C(b.c));
                }
                if b.series > 0.0 {
                    bd.add(w, h, Part::R(b.series));
                }
            }
            for v in 0..MAX_VOLUMES {
                if !vol_on[v] {
                    continue;
                }
                let pot = &sch.volumes[v];
                let f = f64::from(pot.taper.fraction(ctl.volume[v])).clamp(0.0, 1.0);
                let total = f64::from(pot.ohms).max(1.0);
                bd.add(hot[v], out, Part::R((total * (1.0 - f)).max(1.0)));
                bd.add(out, 0, Part::R((total * f).max(1.0)));
                if let Some(bl) = pot.bleed {
                    let n = bleed_node[v];
                    bd.add(hot[v], n, Part::C(f64::from(bl.cap_f).max(1e-13)));
                    if bl.parallel_ohm > 0.0 {
                        bd.add(hot[v], n, Part::R(f64::from(bl.parallel_ohm)));
                    }
                    bd.add(n, out, Part::R(f64::from(bl.series_ohm).max(1.0)));
                }
            }
            for t in 0..(sch.n_tones as usize).min(MAX_TONES) {
                if tone_node[t] == 0 {
                    continue;
                }
                let tn = &sch.tones[t];
                let r = (f64::from(tn.pot_ohms) * f64::from(tn.taper.fraction(ctl.tone[t]))).max(1.0);
                let hang = if tn.on_sum { out } else { hot[tone_hot[t]] };
                bd.add(hang, tone_node[t], Part::R(r));
                bd.add(tone_node[t], 0, Part::C(f64::from(tn.cap_f).max(1e-13)));
            }
            if let (true, Some(bc)) = (bass_on, sch.bass_cut) {
                bd.add(out, load_node, Part::C(f64::from(bc.cap_f).max(1e-13)));
                bd.add(load_node, 0, Part::R(f64::from(bc.shunt_ohm).max(1.0)));
            }
            let cl = f64::from(load.cable_f + load.amp_c_f);
            if cl > 0.0 {
                bd.add(load_node, 0, Part::C(cl));
            }
            bd.add(load_node, 0, Part::R(f64::from(load.amp_r_ohm).max(1.0)));
            if let Some(e) = bd.full {
                return Err(e);
            }
            self.filters[a].set_prewarp(warp_hz);
            self.filters[a].set(&net);
            self.nets[a] = net;
        }
        Ok(())
    }

    /// One sample: the coils' EMFs in, the voltage at the amplifier input out.
    #[inline]
    pub fn process(&mut self, emf: &[f64; MAX_COILS]) -> f64 {
        let mut y = 0.0;
        for (b, f) in self.branches[..self.n_branches].iter().zip(&mut self.filters) {
            let mut e = 0.0;
            for (w, v) in b.w.iter().zip(emf) {
                e += w * v;
            }
            y += f.process(e);
        }
        flush64(y)
    }

    /// The analog response magnitude at `f` for the same EMF on every coil (each with its string-signal sign):
    /// the closed-form network, for tests and for plotting.
    pub fn response(&self, f: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (b, net) in self.branches[..self.n_branches].iter().zip(&self.nets) {
            let e: f64 = b.w.iter().sum();
            let (r, i) = net.response(f);
            re += r * e;
            im += i * e;
        }
        libm::sqrt(re * re + im * im)
    }

    /// The real-time filters' response magnitude at `f` (impulse-response based, so slow: tests only).
    pub fn filter_response(&self, f: f64) -> f64 {
        // linear: the sum of each filter's complex response needs phase, so run the whole bank on an impulse
        let mut copy = self.clone();
        copy.reset();
        let rate = copy.filters[0].rate();
        let n = (0.25 * rate) as usize;
        let w = 2.0 * core::f64::consts::PI * f / rate;
        let (mut re, mut im) = (0.0, 0.0);
        let mut emf = [0.0; MAX_COILS];
        for i in 0..n {
            for (e, c) in emf.iter_mut().enumerate() {
                *c = if i == 0 { 1.0 } else { 0.0 } * if copy.coils_used()[e] { 1.0 } else { 0.0 };
            }
            let h = copy.process(&emf);
            re += h * libm::cos(w * i as f64);
            im -= h * libm::sin(w * i as f64);
        }
        libm::sqrt(re * re + im * im)
    }
}
