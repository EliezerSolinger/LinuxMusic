//! A circuit solved at each sample, from a netlist ([`Netlist`]) that ngspice runs as well: the engine of the analog
//! units (the LA-2A, the 1176, the Pultecs...), whose A/B reference is ngspice running the same text.
//!
//! The method is the DK method's (David Yeh's; Holters and Zölzer's "nodal DK"): modified nodal analysis with the
//! capacitors and inductors as trapezoidal companions, whose history currents are the state, solved once for the
//! linear part, so that each sample costs a few small matrix products and Newton's method on the nonlinear parts'
//! ports only (the tubes' grid, screen and plate voltages, the diodes', the cores', and the resistors set at each
//! sample, as a photocell). Parameter resistors (pots) are in the linear part: setting one rebuilds the matrices
//! before the next sample (no allocation), which costs about what a block of samples does, so pots move at block
//! rate.
//!
//! Before the first sample the circuit sits at its DC operating point (capacitors open, inductors shorted), as
//! ngspice starts a transient analysis.

pub mod devices;
mod fast;
pub mod netlist;

pub use netlist::{Element, Netlist, ParseError};

use devices::{Pentode, Sections, TRIODE_PLATE_TO_CATHODE, remote_triode_currents, triode_currents};
use netlist::Node;

use crate::tube::Triode;

/// S from every node to ground, as ngspice's GMIN
const GMIN: f64 = 1e-12;
/// S: an inductor at DC
const SHORT: f64 = 1e3;
/// kT/q at 27 °C, SPICE's nominal temperature (V)
const THERMAL_VOLTAGE: f64 = 0.025_864_6;
/// Newton's method's limits
const MAX_ITERATIONS: usize = 60;
/// A sample's first try (from its guess): one that needs more takes the continuation instead, cheaper than the rest
/// of the iterations it would fail in
const FIRST_TRY: usize = 16;
/// Of the ports' last step, relative: the currents follow it to first order, so they are within its square (at the
/// LA-2A's rate, its output within -123 dB of a solution to 1e-9)
const TOLERANCE: f64 = 1e-3;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Triode(Triode),
    /// A remote-cutoff triode: its sections
    RemoteTriode(Triode, Sections),
    Pentode(Pentode),
    /// Saturation current, emission times the thermal voltage
    Diode(f64, f64),
    /// Its conductance is set from outside: its index among the variables
    Variable(usize),
    /// Magnetizing inductance, saturation flux; trapezoidal flux and the last voltage
    Core {
        inductance: f64,
        saturation: f64,
    },
    /// Ports Vbe, Vbc; currents base to emitter, base to collector, collector to emitter
    Bjt(devices::Bjt),
    /// Ports Vgs, Vgd; currents gate to source, gate to drain, drain to source
    Jfet(devices::Jfet),
}

#[derive(Clone, Copy, Debug)]
struct Device {
    kind: Kind,
    /// First control port and first output, in the circuit's port and output lists
    port: usize,
    out: usize,
    /// The largest step of a port voltage in one iteration (V)
    step: f64,
    /// Its ports are p-n junctions, forward when positive (1) or negative (-1); 0 if not: a step that goes
    /// further into conduction is limited to `step`, as SPICE limits a junction's (its exponential would
    /// overshoot), the others are not
    junction: f64,
}

impl Device {
    fn ports(&self) -> usize {
        match self.kind {
            Kind::Triode(_) | Kind::RemoteTriode(..) | Kind::Bjt(_) | Kind::Jfet(_) => 2,
            Kind::Pentode(_) => 3,
            _ => 1,
        }
    }

    fn outs(&self) -> usize {
        match self.kind {
            Kind::Triode(_) | Kind::RemoteTriode(..) => 2,
            Kind::Pentode(_) | Kind::Bjt(_) | Kind::Jfet(_) => 3,
            _ => 1,
        }
    }

    /// A port's step, limited
    fn limit(&self, step: f64, voltage: f64) -> f64 {
        if self.junction != 0.0 {
            // Into conduction past 0.5 V: at most `step`; any other way, free
            let forward = self.junction * step;
            if forward > self.step && self.junction * (voltage + step) > 0.5 {
                return self.junction * self.step;
            }
            step
        } else {
            step.clamp(-self.step, self.step)
        }
    }

    /// Port @p k's step, limited: a tube's grid (its first port) as a junction's toward grid current (past 0 V, at
    /// most `step`), its plate and screen free (their currents smooth: a stage swinging a hundred volts a sample
    /// would take as many steps at a fixed limit); the other devices' as [`Self::limit`]
    fn limit_port(&self, k: usize, step: f64, voltage: f64) -> f64 {
        match self.kind {
            Kind::Triode(_) | Kind::RemoteTriode(..) | Kind::Pentode(_) => {
                if k == 0 && step > self.step && voltage + step > 0.0 { (self.step).max(-voltage) } else { step }
            }
            _ => self.limit(step, voltage),
        }
    }
}

/// An inductor, or inductors coupled: their branches and their inductance matrix
#[derive(Clone, Debug)]
struct Group {
    branches: Vec<(Node, Node)>,
    names: Vec<String>,
    inductance: Vec<f64>,
}

#[derive(Clone, Debug)]
struct Source {
    a: Node,
    b: Node,
    volts: f64,
    input: Option<usize>,
}

/// What a linearized circuit solves with at each sample: the ports split into the linearized parts' (L) and the
/// variable resistors' (V); L's eliminated once
#[derive(Clone, Debug, Default)]
struct Linearized {
    /// The ports and the devices' slopes at the operating point
    ports: Vec<f64>,
    jacobian: Vec<f64>,
    /// The linearized devices' ports and outputs; the devices kept (variable resistors, and the nonlinear ones asked
    /// for), their ports and outputs
    lin: Vec<usize>,
    lin_outs: Vec<usize>,
    kept: Vec<usize>,
    var: Vec<usize>,
    var_outs: Vec<usize>,
    /// J_L, by the linearized outputs' and ports' orders (output i by port j)
    jl: Vec<f64>,
    /// (I - K_LL J_L)^-1, K_VL J_L M_L, K_VV + K_VL J_L M_L K_LV (the kept ports by the kept outputs)
    m: Vec<f64>,
    w: Vec<f64>,
    r: Vec<f64>,
    // Scratch
    a: Vec<f64>,
    pivots: Vec<usize>,
    b: Vec<f64>,
    rhs: Vec<f64>,
    c: Vec<f64>,
    system: Vec<f64>,
    var_pivots: Vec<usize>,
}

#[derive(Debug)]
pub struct CircuitError(pub String);

impl std::fmt::Display for CircuitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CircuitError {}

impl From<ParseError> for CircuitError {
    fn from(e: ParseError) -> Self {
        CircuitError(e.to_string())
    }
}

/// A resistor set from outside: a parameter (rebuilds the matrices) or a variable (a port)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResistorId(usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VariableId(usize);

/// A circuit at a sample rate
#[derive(Clone, Debug)]
pub struct Circuit {
    period: f64,
    nodes: usize,
    /// Unknowns: the nodes but ground, then the sources' currents
    size: usize,
    resistors: Vec<(String, Node, Node, f64)>,
    capacitors: Vec<(Node, Node, f64)>,
    groups: Vec<Group>,
    transconductances: Vec<(Node, Node, Node, Node, f64)>,
    sources: Vec<Source>,
    devices: Vec<Device>,
    /// The devices' names (the netlist's), for [`Self::linearize_except`]
    device_names: Vec<String>,
    port_nodes: Vec<(Node, Node)>,
    out_nodes: Vec<(Node, Node)>,
    probes: Vec<(String, Node, Node)>,
    variables: Vec<String>,
    inputs: usize,

    /// States: one per capacitor, then one per inductor branch
    states: usize,
    /// Columns of the reduced matrices: states, inputs, the constant, the outputs' currents
    columns: usize,
    /// Rows: ports (the linear part's port voltages and K), next states, probes
    port_matrix: Vec<f64>,
    state_matrix: Vec<f64>,
    probe_matrix: Vec<f64>,

    // State
    z: Vec<f64>,
    ports: Vec<f64>,
    conductances: Vec<f64>,
    flux: Vec<f64>,
    last_voltage: Vec<f64>,
    /// The ports one and two samples before, for the next sample's first guess
    previous_ports: Vec<f64>,
    older_ports: Vec<f64>,
    /// The linear part of the ports' equations at the last solution, where a sample Newton's method fails on is
    /// continued from ([`Self::continuation`]), and scratch for it
    last_linear: Vec<f64>,
    target_linear: Vec<f64>,
    saved_ports: Vec<f64>,
    /// The ports at the operating point, where [`Self::reset`] puts them back
    rest_ports: Vec<f64>,
    /// The states and the devices' currents at the DC operating point: z holds their deviations from these, so that
    /// a big capacitor's history current at a fine step (2C/T times hundreds of volts) never meets the milliamperes
    /// that flow through it in the same sum (the reduced matrices' constant column carries them, summed once)
    state_reference: Vec<f64>,
    current_reference: Vec<f64>,
    /// Linearized ([`Self::linearize`]): every nonlinear part replaced by its slopes at the operating point
    linearized: Option<Linearized>,
    dirty: bool,
    /// Iterations of the last sample, and the samples Newton's method did not converge on from its first guess (it
    /// starts again from the linear part's), for tests and statistics
    pub iterations: usize,
    pub restarts: u64,

    // Scratch
    a: Vec<f64>,
    inverse: Vec<f64>,
    pivots: Vec<usize>,
    x: Vec<f64>,
    linear: Vec<f64>,
    jacobian: Vec<f64>,
    residual: Vec<f64>,
    device_jacobian: Vec<f64>,
    next: Vec<f64>,
    /// K by columns (each device output's column of port voltages), and the ports' LU's row exchanges
    k_columns: Vec<f64>,
    port_pivots: Vec<usize>,
}

fn index(node: Node) -> Option<usize> {
    node.checked_sub(1)
}

/// Inverts @p a (n x n, row major, destroyed) into @p inverse; false if singular
fn invert(a: &mut [f64], inverse: &mut [f64], pivots: &mut [usize], n: usize) -> bool {
    // LU with partial pivoting, in place
    for (i, p) in pivots.iter_mut().enumerate().take(n) {
        *p = i;
    }
    for k in 0..n {
        let mut best = k;
        for r in k + 1..n {
            if a[r * n + k].abs() > a[best * n + k].abs() {
                best = r;
            }
        }
        if a[best * n + k] == 0.0 {
            return false;
        }
        if best != k {
            for c in 0..n {
                a.swap(k * n + c, best * n + c);
            }
            pivots.swap(k, best);
        }
        let pivot = a[k * n + k];
        for r in k + 1..n {
            let f = a[r * n + k] / pivot;
            a[r * n + k] = f;
            if f != 0.0 {
                for c in k + 1..n {
                    a[r * n + c] -= f * a[k * n + c];
                }
            }
        }
    }
    // Solve for each column of the identity
    for col in 0..n {
        let column = &mut inverse[col * n..col * n + n];
        for r in 0..n {
            column[r] = if pivots[r] == col { 1.0 } else { 0.0 };
        }
        for r in 0..n {
            let mut v = column[r];
            for c in 0..r {
                v -= a[r * n + c] * column[c];
            }
            column[r] = v;
        }
        for r in (0..n).rev() {
            let mut v = column[r];
            for c in r + 1..n {
                v -= a[r * n + c] * column[c];
            }
            column[r] = v / a[r * n + r];
        }
    }
    // Columns were written as rows: transpose
    for r in 0..n {
        for c in r + 1..n {
            inverse.swap(r * n + c, c * n + r);
        }
    }
    true
}

/// Factors @p m (n x n, row major) in place as P m = L U, the multipliers below the diagonal; false if singular
fn lu_factor(m: &mut [f64], pivots: &mut [usize], n: usize) -> bool {
    for k in 0..n {
        let mut best = k;
        let mut size = m[k * n + k].abs();
        for r in k + 1..n {
            let v = m[r * n + k].abs();
            if v > size {
                best = r;
                size = v;
            }
        }
        if size == 0.0 || !size.is_finite() {
            return false;
        }
        pivots[k] = best;
        if best != k {
            for c in 0..n {
                m.swap(k * n + c, best * n + c);
            }
        }
        let inverse = 1.0 / m[k * n + k];
        let (top, rest) = m.split_at_mut((k + 1) * n);
        let pivot_row = &top[k * n + k + 1..k * n + n];
        for row in rest.chunks_exact_mut(n) {
            let f = row[k] * inverse;
            row[k] = f;
            if f != 0.0 {
                for (x, p) in row[k + 1..].iter_mut().zip(pivot_row) {
                    *x -= f * p;
                }
            }
        }
    }
    true
}

/// Solves with [`lu_factor`]'s factors, @p b in place
fn lu_solve(m: &[f64], pivots: &[usize], b: &mut [f64], n: usize) {
    for k in 0..n {
        b.swap(k, pivots[k]);
    }
    for r in 0..n {
        let row = &m[r * n..r * n + r];
        let v: f64 = row.iter().zip(&b[..r]).map(|(a, x)| a * x).sum();
        b[r] -= v;
    }
    for r in (0..n).rev() {
        let row = &m[r * n + r + 1..r * n + n];
        let v: f64 = row.iter().zip(&b[r + 1..n]).map(|(a, x)| a * x).sum();
        b[r] = (b[r] - v) / m[r * n + r];
    }
}

impl Circuit {
    /// Parses @p text and prepares it for @p sample_rate, at its DC operating point
    pub fn from_text(text: &str, sample_rate: f64) -> Result<Circuit, CircuitError> {
        Circuit::new(&Netlist::parse(text)?, sample_rate)
    }

    /// @p netlist at @p sample_rate, at its DC operating point. Allocates: never on the audio thread.
    pub fn new(netlist: &Netlist, sample_rate: f64) -> Result<Circuit, CircuitError> {
        let mut c = Circuit {
            period: 1.0 / sample_rate,
            nodes: netlist.nodes.len() - 1,
            size: 0,
            resistors: Vec::new(),
            capacitors: Vec::new(),
            groups: Vec::new(),
            transconductances: Vec::new(),
            sources: Vec::new(),
            devices: Vec::new(),
            device_names: Vec::new(),
            port_nodes: Vec::new(),
            out_nodes: Vec::new(),
            probes: netlist.probes.iter().map(|p| (p.name.clone(), p.a, p.b)).collect(),
            variables: netlist.variables.clone(),
            inputs: netlist.inputs,
            states: 0,
            columns: 0,
            port_matrix: Vec::new(),
            state_matrix: Vec::new(),
            probe_matrix: Vec::new(),
            z: Vec::new(),
            ports: Vec::new(),
            conductances: Vec::new(),
            flux: Vec::new(),
            last_voltage: Vec::new(),
            previous_ports: Vec::new(),
            last_linear: Vec::new(),
            target_linear: Vec::new(),
            saved_ports: Vec::new(),
            older_ports: Vec::new(),
            rest_ports: Vec::new(),
            state_reference: Vec::new(),
            current_reference: Vec::new(),
            linearized: None,
            dirty: false,
            iterations: 0,
            restarts: 0,
            a: Vec::new(),
            inverse: Vec::new(),
            pivots: Vec::new(),
            x: Vec::new(),
            linear: Vec::new(),
            jacobian: Vec::new(),
            residual: Vec::new(),
            device_jacobian: Vec::new(),
            next: Vec::new(),
            k_columns: Vec::new(),
            port_pivots: Vec::new(),
        };

        let device =
            |c: &mut Circuit, name: &str, kind: Kind, ports: &[(Node, Node)], outs: &[(Node, Node)], step: f64| {
                let junction = match kind {
                    Kind::Bjt(t) => {
                        if t.pnp {
                            -1.0
                        } else {
                            1.0
                        }
                    }
                    Kind::Jfet(t) => {
                        if t.p_channel {
                            -1.0
                        } else {
                            1.0
                        }
                    }
                    // (a diode's, too: free to swing in reverse, held back only into conduction)
                    Kind::Diode(..) => 1.0,
                    _ => 0.0,
                };
                c.devices.push(Device { kind, port: c.port_nodes.len(), out: c.out_nodes.len(), step, junction });
                c.device_names.push(name.to_string());
                c.port_nodes.extend_from_slice(ports);
                c.out_nodes.extend_from_slice(outs);
            };
        let mut inductors: Vec<(String, Node, Node, f64)> = Vec::new();
        let mut couplings: Vec<(String, String, f64)> = Vec::new();
        for element in &netlist.elements {
            match element {
                Element::Resistor { name, a, b, ohms } => {
                    if netlist.variables.contains(name) {
                        let conductance = 1.0 / ohms;
                        let id = c.conductances.len();
                        c.conductances.push(conductance);
                        device(&mut c, name, Kind::Variable(id), &[(*a, *b)], &[(*a, *b)], f64::INFINITY);
                    } else {
                        c.resistors.push((name.clone(), *a, *b, *ohms));
                    }
                }
                Element::Capacitor { a, b, farads, .. } => c.capacitors.push((*a, *b, *farads)),
                Element::Inductor { name, a, b, henries } => inductors.push((name.clone(), *a, *b, *henries)),
                Element::Coupling { first, second, k } => couplings.push((first.clone(), second.clone(), *k)),
                Element::Source { a, b, volts, input, .. } => {
                    c.sources.push(Source { a: *a, b: *b, volts: *volts, input: *input })
                }
                Element::Transconductance { a, b, c: cc, d, gm, .. } => {
                    c.transconductances.push((*a, *b, *cc, *d, *gm))
                }
                Element::Diode { name, anode, cathode, saturation, emission } => {
                    let vt = THERMAL_VOLTAGE * emission;
                    device(
                        &mut c,
                        name,
                        Kind::Diode(*saturation, vt),
                        &[(*anode, *cathode)],
                        &[(*anode, *cathode)],
                        0.1,
                    );
                }
                Element::Triode { name, plate, grid, cathode, tube, sections } => {
                    device(
                        &mut c,
                        name,
                        sections.map_or(Kind::Triode(*tube), |s| Kind::RemoteTriode(*tube, s)),
                        &[(*grid, *cathode), (*plate, *cathode)],
                        &[(*grid, *cathode), (*plate, *cathode)],
                        20.0,
                    );
                    c.capacitors.push((*grid, *plate, tube.grid_to_plate));
                    c.capacitors.push((*grid, *cathode, tube.grid_to_cathode));
                    c.capacitors.push((*plate, *cathode, TRIODE_PLATE_TO_CATHODE));
                }
                Element::Pentode { name, plate, screen, grid, cathode, tube } => {
                    device(
                        &mut c,
                        name,
                        Kind::Pentode(*tube),
                        &[(*grid, *cathode), (*screen, *cathode), (*plate, *cathode)],
                        &[(*grid, *cathode), (*screen, *cathode), (*plate, *cathode)],
                        20.0,
                    );
                    c.capacitors.push((*grid, *cathode, tube.grid_to_cathode));
                    c.capacitors.push((*plate, *cathode, tube.plate_to_cathode));
                    c.capacitors.push((*grid, *plate, tube.grid_to_plate));
                }
                Element::Bjt { name, collector, base, emitter, transistor } => {
                    device(
                        &mut c,
                        name,
                        Kind::Bjt(*transistor),
                        &[(*base, *emitter), (*base, *collector)],
                        &[(*base, *emitter), (*base, *collector), (*collector, *emitter)],
                        0.1,
                    );
                }
                Element::Jfet { name, drain, gate, source, transistor } => {
                    device(
                        &mut c,
                        name,
                        Kind::Jfet(*transistor),
                        &[(*gate, *source), (*gate, *drain)],
                        &[(*gate, *source), (*gate, *drain), (*drain, *source)],
                        0.1,
                    );
                }
                Element::Core { name, a, b, inductance, saturation } => {
                    device(
                        &mut c,
                        name,
                        Kind::Core { inductance: *inductance, saturation: *saturation },
                        &[(*a, *b)],
                        &[(*a, *b)],
                        f64::INFINITY,
                    );
                }
            }
        }

        // Inductors into groups, coupled ones together
        let mut group_of: Vec<Option<usize>> = vec![None; inductors.len()];
        let find = |name: &str| inductors.iter().position(|l| l.0 == name);
        for (first, second, _) in &couplings {
            let (Some(i), Some(j)) = (find(first), find(second)) else {
                return Err(CircuitError(format!("coupling of unknown inductors {first} {second}")));
            };
            match (group_of[i], group_of[j]) {
                (None, None) => {
                    let g = c.groups.len();
                    c.groups.push(Group { branches: Vec::new(), names: Vec::new(), inductance: Vec::new() });
                    group_of[i] = Some(g);
                    group_of[j] = Some(g);
                }
                (Some(g), None) => group_of[j] = Some(g),
                (None, Some(g)) => group_of[i] = Some(g),
                (Some(g), Some(h)) if g != h => {
                    for slot in group_of.iter_mut() {
                        if *slot == Some(h) {
                            *slot = Some(g);
                        }
                    }
                }
                _ => {}
            }
        }
        for (i, slot) in group_of.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(c.groups.len());
                c.groups.push(Group { branches: Vec::new(), names: Vec::new(), inductance: Vec::new() });
            }
            let _ = i;
        }
        for (i, (name, a, b, _)) in inductors.iter().enumerate() {
            let g = &mut c.groups[group_of[i].unwrap_or(0)];
            g.branches.push((*a, *b));
            g.names.push(name.clone());
        }
        c.groups.retain(|g| !g.branches.is_empty());
        for g in &mut c.groups {
            let q = g.branches.len();
            g.inductance = vec![0.0; q * q];
            let value = |name: &str| inductors.iter().find(|l| l.0 == name).map_or(0.0, |l| l.3);
            for r in 0..q {
                g.inductance[r * q + r] = value(&g.names[r]);
            }
            for (first, second, k) in &couplings {
                if let (Some(r), Some(s)) =
                    (g.names.iter().position(|n| n == first), g.names.iter().position(|n| n == second))
                {
                    let m = k * (value(first) * value(second)).sqrt();
                    g.inductance[r * q + s] = m;
                    g.inductance[s * q + r] = m;
                }
            }
        }

        c.size = c.nodes + c.sources.len();
        c.states = c.capacitors.len() + c.groups.iter().map(|g| g.branches.len()).sum::<usize>();
        let mv = c.port_nodes.len();
        let mi = c.out_nodes.len();
        c.columns = c.states + c.inputs + 1 + mi;
        let n = c.size;
        c.port_matrix = vec![0.0; mv * c.columns];
        c.state_matrix = vec![0.0; c.states * c.columns];
        c.probe_matrix = vec![0.0; c.probes.len() * c.columns];
        c.z = vec![0.0; c.columns];
        c.ports = vec![0.0; mv];
        c.previous_ports = vec![0.0; mv];
        c.older_ports = vec![0.0; mv];
        c.last_linear = vec![0.0; mv];
        c.target_linear = vec![0.0; mv];
        c.saved_ports = vec![0.0; mv];
        c.state_reference = vec![0.0; c.states];
        c.current_reference = vec![0.0; mi];
        c.flux = vec![0.0; c.devices.len()];
        c.last_voltage = vec![0.0; c.devices.len()];
        c.a = vec![0.0; n * n];
        c.inverse = vec![0.0; n * n];
        c.pivots = vec![0; n];
        c.x = vec![0.0; n * c.columns];
        c.linear = vec![0.0; mv];
        c.jacobian = vec![0.0; mv * mv];
        c.residual = vec![0.0; mv];
        c.device_jacobian = vec![0.0; mi * 3];
        c.next = vec![0.0; c.states.max(1)];
        c.k_columns = vec![0.0; mv * mi];
        c.port_pivots = vec![0; mv];

        c.operating_point()?;
        Ok(c)
    }

    /// The parameter resistor (not a variable) named @p name
    pub fn resistor(&self, name: &str) -> Option<ResistorId> {
        let name = name.to_ascii_lowercase();
        self.resistors.iter().position(|r| r.0 == name).map(ResistorId)
    }

    /// Sets a parameter resistor: the matrices are rebuilt before the next sample
    pub fn set_resistance(&mut self, id: ResistorId, ohms: f64) {
        let r = &mut self.resistors[id.0].3;
        if *r != ohms {
            *r = ohms;
            self.dirty = true;
        }
    }

    /// The variable resistor named @p name
    pub fn variable(&self, name: &str) -> Option<VariableId> {
        let name = name.to_ascii_lowercase();
        self.variables.iter().position(|v| *v == name).map(VariableId)
    }

    /// Sets a variable resistor, for the next sample
    #[inline]
    pub fn set_variable(&mut self, id: VariableId, ohms: f64) {
        self.conductances[id.0] = 1.0 / ohms.max(1e-6);
    }

    /// The index of a probe in what [`Self::step`] gives
    pub fn probe(&self, name: &str) -> Option<usize> {
        self.probes.iter().position(|p| p.0.eq_ignore_ascii_case(name))
    }

    pub fn probes(&self) -> usize {
        self.probes.len()
    }

    pub fn inputs(&self) -> usize {
        self.inputs
    }

    /// Stamps the linear part into `a` (transient, or DC: capacitors open, inductors shorted)
    fn assemble(&mut self, dc: bool) {
        let n = self.size;
        self.a.iter_mut().for_each(|v| *v = 0.0);
        let a = &mut self.a;
        let mut stamp = |p: Node, q: Node, r: Node, s: Node, g: f64| {
            // Current leaving p (entering q) of g times V(r, s)
            for (row, sign) in [(p, 1.0), (q, -1.0)] {
                let Some(row) = index(row) else { continue };
                if let Some(col) = index(r) {
                    a[row * n + col] += sign * g;
                }
                if let Some(col) = index(s) {
                    a[row * n + col] -= sign * g;
                }
            }
        };
        for &(_, p, q, ohms) in &self.resistors {
            stamp(p, q, p, q, 1.0 / ohms);
        }
        for &(p, q, r, s, gm) in &self.transconductances {
            stamp(p, q, r, s, gm);
        }
        if !dc {
            for &(p, q, farads) in &self.capacitors {
                stamp(p, q, p, q, 2.0 * farads / self.period);
            }
        }
        for g in &self.groups {
            let q = g.branches.len();
            if dc {
                for &(p, s) in &g.branches {
                    stamp(p, s, p, s, SHORT);
                }
            } else {
                let conductance = group_conductance(g, self.period);
                for r in 0..q {
                    for c in 0..q {
                        let (p, s) = g.branches[r];
                        let (u, v) = g.branches[c];
                        stamp(p, s, u, v, conductance[r * q + c]);
                    }
                }
            }
        }
        for (k, source) in self.sources.iter().enumerate() {
            let row = self.nodes + k;
            if let Some(i) = index(source.a) {
                a[i * n + row] += 1.0;
                a[row * n + i] += 1.0;
            }
            if let Some(i) = index(source.b) {
                a[i * n + row] -= 1.0;
                a[row * n + i] -= 1.0;
            }
        }
        for i in 0..self.nodes {
            a[i * n + i] += GMIN;
        }
    }

    /// Inverts the assembled matrix and reduces it: X = A^-1 [state sources, inputs, constant, device currents],
    /// then the ports, next states and probes as rows of the columns of X
    fn reduce(&mut self, dc: bool) -> Result<(), CircuitError> {
        let n = self.size;
        if !invert(&mut self.a, &mut self.inverse, &mut self.pivots, n) {
            return Err(CircuitError("the circuit's matrix is singular (a floating node?)".into()));
        }
        let columns = self.columns;
        let inverse = &self.inverse;
        let x = &mut self.x;
        x.iter_mut().for_each(|v| *v = 0.0);
        // A column of X for a current of 1 from node p to node q (leaving p, entering q)
        let current = |x: &mut [f64], column: usize, p: Node, q: Node, scale: f64| {
            for r in 0..n {
                let mut v = 0.0;
                if let Some(i) = index(p) {
                    v -= inverse[r * n + i];
                }
                if let Some(i) = index(q) {
                    v += inverse[r * n + i];
                }
                x[r * columns + column] += scale * v;
            }
        };
        let mut column = 0;
        // States. A capacitor's current is g v - h (a source h from q to p), an inductor branch's g v + h
        for &(p, q, _) in &self.capacitors {
            if !dc {
                current(x, column, q, p, 1.0);
            }
            column += 1;
        }
        for g in &self.groups {
            for &(p, q) in &g.branches {
                if !dc {
                    current(x, column, p, q, 1.0);
                }
                column += 1;
            }
        }
        // Inputs and the constant
        let inputs_at = self.states;
        let constant = inputs_at + self.inputs;
        for (k, source) in self.sources.iter().enumerate() {
            let row = self.nodes + k;
            for r in 0..n {
                let v = inverse[r * n + row];
                x[r * columns + constant] += source.volts * v;
                if let Some(input) = source.input {
                    x[r * columns + inputs_at + input] += v;
                }
            }
        }
        // Device currents, leaving their first node
        for (o, &(p, q)) in self.out_nodes.iter().enumerate() {
            current(x, constant + 1 + o, p, q, 1.0);
        }

        let row_of = |x: &[f64], p: Node, q: Node, c: usize| -> f64 {
            index(p).map_or(0.0, |i| x[i * columns + c]) - index(q).map_or(0.0, |i| x[i * columns + c])
        };
        for (port, &(p, q)) in self.port_nodes.iter().enumerate() {
            for c in 0..columns {
                self.port_matrix[port * columns + c] = row_of(x, p, q, c);
            }
        }
        for (probe, &(_, p, q)) in self.probes.iter().enumerate() {
            for c in 0..columns {
                self.probe_matrix[probe * columns + c] = row_of(x, p, q, c);
            }
        }
        if !dc {
            // Next states: a capacitor's h' = 2 g v - h; an inductor group's h' = 2 G v + h
            let mut state = 0;
            for &(p, q, farads) in &self.capacitors {
                let g = 2.0 * farads / self.period;
                for c in 0..columns {
                    self.state_matrix[state * columns + c] = 2.0 * g * row_of(x, p, q, c);
                }
                self.state_matrix[state * columns + state] -= 1.0;
                state += 1;
            }
            for g in &self.groups {
                let q = g.branches.len();
                let conductance = group_conductance(g, self.period);
                for r in 0..q {
                    for c in 0..columns {
                        let mut v = 0.0;
                        for s in 0..q {
                            let (u, w) = g.branches[s];
                            v += conductance[r * q + s] * row_of(x, u, w, c);
                        }
                        self.state_matrix[(state + r) * columns + c] = 2.0 * v;
                    }
                    self.state_matrix[(state + r) * columns + state + r] += 1.0;
                }
                state += q;
            }
            self.fold_references();
        }
        self.refresh_k();
        Ok(())
    }

    /// K by columns, from the port matrix's tail
    fn refresh_k(&mut self) {
        let (mv, columns) = (self.port_nodes.len(), self.columns);
        let tail = self.states + self.inputs + 1;
        for o in 0..self.out_nodes.len() {
            for port in 0..mv {
                self.k_columns[o * mv + port] = self.port_matrix[port * columns + tail + o];
            }
        }
    }

    /// Moves the reduced matrices to work on deviations from the operating point: each row's constant takes what the
    /// reference states and currents give it (and a next state's row its own reference away)
    fn fold_references(&mut self) {
        let columns = self.columns;
        let constant = self.states + self.inputs;
        let tail = constant + 1;
        let (h, i) = (&self.state_reference, &self.current_reference);
        let fold = |row: &mut [f64]| {
            let offset = fast::dot(&row[..h.len()], h) + fast::dot(&row[tail..], i);
            row[constant] += offset;
        };
        for row in self.port_matrix.chunks_exact_mut(columns) {
            fold(row);
        }
        for row in self.probe_matrix.chunks_exact_mut(columns) {
            fold(row);
        }
        for (r, row) in self.state_matrix.chunks_exact_mut(columns).enumerate() {
            fold(row);
            row[constant] -= h[r];
        }
    }

    /// Finds the DC operating point and sets the states from it
    fn operating_point(&mut self) -> Result<(), CircuitError> {
        self.operating_point_at(&[])
    }

    /// The operating point again, after parameter resistors moved, with the inputs held at @p inputs (absent ones
    /// at 0): the state the next sample starts from. Allocates: never on the audio thread
    pub fn settle(&mut self, inputs: &[f64]) -> Result<(), CircuitError> {
        self.dirty = false;
        self.operating_point_at(inputs)
    }

    fn operating_point_at(&mut self, inputs: &[f64]) -> Result<(), CircuitError> {
        self.assemble(true);
        self.reduce(true)?;
        let constant = self.states + self.inputs;
        self.z.iter_mut().for_each(|v| *v = 0.0);
        self.ports.iter_mut().for_each(|v| *v = 0.0);
        // Source stepping: the supplies (and the inputs' levels) ramped up, Newton's method from each point
        let steps = 40;
        let mut converged = false;
        for step in 1..=steps {
            let fraction = step as f64 / steps as f64;
            self.z[constant] = fraction;
            for (k, v) in inputs.iter().enumerate().take(self.inputs) {
                self.z[self.states + k] = fraction * v;
            }
            converged = self.newton(true);
        }
        if !converged {
            return Err(CircuitError("no DC operating point".into()));
        }
        // The states: capacitors carry no current, h = g v; inductors carry the shorts' currents, h = i
        let columns = self.columns;
        let n = self.size;
        let mut voltages = vec![0.0; n];
        for (r, v) in voltages.iter_mut().enumerate() {
            *v = (0..columns).map(|c| self.x[r * columns + c] * self.z[c]).sum();
        }
        let node = |v: &[f64], p: Node| index(p).map_or(0.0, |i| v[i]);
        let mut h = Vec::with_capacity(self.states);
        for &(p, q, farads) in &self.capacitors {
            h.push(2.0 * farads / self.period * (node(&voltages, p) - node(&voltages, q)));
        }
        for g in &self.groups {
            for &(p, q) in &g.branches {
                h.push(SHORT * (node(&voltages, p) - node(&voltages, q)));
            }
        }
        let tail = constant + 1;
        self.state_reference.copy_from_slice(&h);
        let currents = self.z[tail..].to_vec();
        self.current_reference.copy_from_slice(&currents);
        self.assemble(false);
        self.reduce(false)?;
        // At the operating point every deviation is 0
        self.z[..self.states].iter_mut().for_each(|v| *v = 0.0);
        self.z[tail..].iter_mut().for_each(|v| *v = 0.0);
        self.previous_ports.copy_from_slice(&self.ports);
        self.older_ports.copy_from_slice(&self.ports);
        self.rest_ports = self.ports.clone();
        Ok(())
    }

    /// The devices' currents at the ports, into z's tail, and their derivatives (each device's block)
    fn evaluate(&mut self, dc: bool) {
        for d in 0..self.devices.len() {
            self.evaluate_device(d, dc);
        }
        if !dc {
            let tail = self.states + self.inputs + 1;
            for (i, reference) in self.z[tail..].iter_mut().zip(&self.current_reference) {
                *i -= reference;
            }
        }
    }

    /// One device's currents (into z's tail, not yet less their references) and slopes, at the ports' values
    #[inline]
    fn evaluate_device(&mut self, d: usize, dc: bool) {
        let tail = self.states + self.inputs + 1;
        let half = self.period / 2.0;
        let device = self.devices[d];
        {
            let p = &self.ports[device.port..];
            let i = &mut self.z[tail + device.out..];
            let j = &mut self.device_jacobian[device.out * 3..];
            match device.kind {
                Kind::Triode(t) => {
                    let (grid, plate) = triode_currents(&t, p[0], p[1]);
                    i[0] = grid.value;
                    i[1] = plate.value;
                    j[..6].copy_from_slice(&[grid.by_grid, 0.0, 0.0, plate.by_grid, plate.by_plate, 0.0]);
                }
                Kind::RemoteTriode(t, sections) => {
                    let (grid, plate) = remote_triode_currents(&t, &sections, p[0], p[1]);
                    i[0] = grid.value;
                    i[1] = plate.value;
                    j[..6].copy_from_slice(&[grid.by_grid, 0.0, 0.0, plate.by_grid, plate.by_plate, 0.0]);
                }
                Kind::Pentode(t) => {
                    let c = t.currents(p[0], p[1], p[2]);
                    i[0] = c.grid;
                    i[1] = c.screen;
                    i[2] = c.plate;
                    for r in 0..3 {
                        j[r * 3..r * 3 + 3].copy_from_slice(&c.jacobian[r]);
                    }
                }
                Kind::Diode(saturation, vt) => {
                    let e = fast::exp((p[0] / vt).min(80.0));
                    i[0] = saturation * (e - 1.0);
                    j[0] = saturation * e / vt;
                }
                Kind::Bjt(t) => {
                    let (currents, slopes) = devices::bjt_currents(&t, p[0], p[1], THERMAL_VOLTAGE);
                    i[..3].copy_from_slice(&currents);
                    for r in 0..3 {
                        j[r * 3..r * 3 + 3].copy_from_slice(&[slopes[r][0], slopes[r][1], 0.0]);
                    }
                }
                Kind::Jfet(t) => {
                    let (currents, slopes) = devices::jfet_currents(&t, p[0], p[1], THERMAL_VOLTAGE);
                    i[..3].copy_from_slice(&currents);
                    for r in 0..3 {
                        j[r * 3..r * 3 + 3].copy_from_slice(&[slopes[r][0], slopes[r][1], 0.0]);
                    }
                }
                Kind::Variable(v) => {
                    let g = self.conductances[v];
                    i[0] = g * p[0];
                    j[0] = g;
                }
                Kind::Core { inductance, saturation } => {
                    if dc {
                        i[0] = 0.0;
                        j[0] = 0.0;
                    } else {
                        let flux = self.flux[d] + half * (p[0] + self.last_voltage[d]);
                        let s2 = saturation * saturation;
                        i[0] = flux * flux * flux / s2 / inductance;
                        j[0] = 3.0 * flux * flux / s2 / inductance * half;
                    }
                }
            }
        }
    }

    /// Newton's method on the ports, from their last values: p = linear + K i(p)
    fn newton(&mut self, dc: bool) -> bool {
        let mv = self.port_nodes.len();
        let columns = self.columns;
        let tail = self.states + self.inputs + 1;
        for port in 0..mv {
            let row = &self.port_matrix[port * columns..port * columns + tail];
            self.linear[port] = fast::dot(row, &self.z[..tail]);
        }
        let converged = self.iterate(dc, if dc { MAX_ITERATIONS } else { FIRST_TRY });
        if converged {
            self.last_linear[..mv].copy_from_slice(&self.linear[..mv]);
        }
        converged
    }

    /// Newton's method from the ports' values, on the linear part in `self.linear`, in at most @p max steps
    fn iterate(&mut self, dc: bool, max: usize) -> bool {
        let mv = self.port_nodes.len();
        let tail = self.states + self.inputs + 1;
        if mv == 0 {
            self.iterations = 0;
            return true;
        }
        for iteration in 0..max {
            self.evaluate(dc);
            // The residual, F = linear + K i - p (K by its columns)
            self.residual[..mv].copy_from_slice(&self.linear[..mv]);
            for (o, &i) in self.z[tail..].iter().enumerate() {
                if i != 0.0 {
                    let column = &self.k_columns[o * mv..o * mv + mv];
                    for (r, k) in self.residual[..mv].iter_mut().zip(column) {
                        *r += k * i;
                    }
                }
            }
            for (r, p) in self.residual[..mv].iter_mut().zip(&self.ports) {
                *r -= p;
            }
            // The Jacobian, I - K di/dp (K by its columns), factored
            {
                let jacobian = &mut self.jacobian[..mv * mv];
                jacobian.iter_mut().for_each(|v| *v = 0.0);
                for d in 0..mv {
                    jacobian[d * mv + d] = 1.0;
                }
                for device in &self.devices {
                    let ports = device.ports();
                    for o in 0..device.outs() {
                        let out = device.out + o;
                        let column = &self.k_columns[out * mv..out * mv + mv];
                        for c in 0..ports {
                            let slope = self.device_jacobian[out * 3 + c];
                            if slope == 0.0 {
                                continue;
                            }
                            let col = device.port + c;
                            for (r, k) in column.iter().enumerate() {
                                jacobian[r * mv + col] -= k * slope;
                            }
                        }
                    }
                }
                if !lu_factor(jacobian, &mut self.port_pivots, mv) {
                    return false;
                }
            }
            lu_solve(&self.jacobian[..mv * mv], &self.port_pivots, &mut self.residual[..mv], mv);
            let mut largest = 0.0f64;
            for device in &self.devices {
                for c in 0..device.ports() {
                    let port = device.port + c;
                    let step = device.limit_port(c, self.residual[port], self.ports[port]);
                    self.residual[port] = step;
                    largest = largest.max(step.abs() / (1.0 + self.ports[port].abs()));
                    self.ports[port] += step;
                }
            }
            if !largest.is_finite() {
                return false;
            }
            if largest < TOLERANCE {
                // The currents were evaluated before this last step: they follow it to first order, from their
                // slopes (so that the circuit's linear equations hold exactly), which leaves an error of the order of
                // the step squared: Newton's method converges quadratically
                for device in &self.devices {
                    let ports = device.ports();
                    for o in 0..device.outs() {
                        let mut di = 0.0;
                        for c in 0..ports {
                            di += self.device_jacobian[(device.out + o) * 3 + c] * self.residual[device.port + c];
                        }
                        self.z[tail + device.out + o] += di;
                    }
                }
                self.iterations = iteration + 1;
                return true;
            }
        }
        self.evaluate(dc);
        self.iterations = max;
        false
    }

    /// One sample: @p inputs in, the probes' voltages out
    pub fn step(&mut self, inputs: &[f64], probes: &mut [f64]) {
        if self.dirty {
            self.dirty = false;
            self.assemble(false);
            // (A circuit that was not singular stays so with positive resistances)
            let _ = self.reduce(false);
            self.relinearize();
        }
        let states = self.states;
        self.z[states..states + self.inputs].copy_from_slice(&inputs[..self.inputs]);
        self.z[states + self.inputs] = 1.0;
        if self.linearized.is_some() {
            self.solve_linear();
        } else {
            self.solve_nonlinear();
        }
        let columns = self.columns;
        for (probe, out) in probes.iter_mut().enumerate().take(self.probes.len()) {
            let row = &self.probe_matrix[probe * columns..probe * columns + columns];
            *out = fast::dot(row, &self.z);
        }
        for s in 0..states {
            let row = &self.state_matrix[s * columns..s * columns + columns];
            self.next[s] = fast::dot(row, &self.z);
        }
        self.z[..states].copy_from_slice(&self.next[..states]);
        let half = self.period / 2.0;
        for (d, device) in self.devices.iter().enumerate() {
            if let Kind::Core { .. } = device.kind {
                let v = self.ports[device.port];
                self.flux[d] += half * (v + self.last_voltage[d]);
                self.last_voltage[d] = v;
            }
        }
    }

    fn solve_nonlinear(&mut self) {
        // The first guess: the ports' last three values, extrapolated by a parabola (a junction's no further into
        // conduction than a Newton step would go); after a sample that took Newton's method more than two steps (an
        // edge: a stage switching on or off, a rectifier starting to conduct), the last values themselves, which the
        // parabola overshoots there
        let extrapolate = self.iterations <= 2;
        for device in &self.devices {
            for c in device.port..device.port + device.ports() {
                let last = self.ports[c];
                let guess =
                    if extrapolate { 3.0 * (last - self.previous_ports[c]) + self.older_ports[c] } else { last };
                self.ports[c] = if device.junction != 0.0 { last + device.limit(guess - last, last) } else { guess };
                self.older_ports[c] = self.previous_ports[c];
                self.previous_ports[c] = last;
            }
        }
        if !self.newton(false) {
            self.restarts += 1;
            if !self.continuation() {
                // Out of the circuit's reach (a NaN in): the last sample's solution
                self.ports.copy_from_slice(&self.previous_ports);
                self.evaluate(false);
            }
        }
    }

    /// A sample Newton's method failed on (a hard edge: a transistor saturating into a transformer), solved by
    /// continuation: the ports' equations moved from the last sample's, which its solution solves, to this one's in
    /// steps, each from the last step's solution, shorter after a failure and longer after a success
    fn continuation(&mut self) -> bool {
        let mv = self.port_nodes.len();
        self.target_linear[..mv].copy_from_slice(&self.linear[..mv]);
        if self.target_linear[..mv].iter().any(|v| !v.is_finite()) {
            return false;
        }
        self.ports.copy_from_slice(&self.previous_ports);
        let (mut done, mut step) = (0.0f64, 0.125f64);
        while done < 1.0 {
            let to = (done + step).min(1.0);
            for p in 0..mv {
                self.linear[p] = self.last_linear[p] + to * (self.target_linear[p] - self.last_linear[p]);
            }
            self.saved_ports[..mv].copy_from_slice(&self.ports[..mv]);
            if self.iterate(false, MAX_ITERATIONS) {
                done = to;
                step *= 2.0;
            } else {
                self.ports[..mv].copy_from_slice(&self.saved_ports[..mv]);
                step *= 0.25;
                if step < 1e-6 {
                    return false;
                }
            }
        }
        self.last_linear[..mv].copy_from_slice(&self.target_linear[..mv]);
        true
    }

    /// Replaces every nonlinear part (tubes, transistors, diodes, cores) by its slopes at the operating point, for
    /// good: a linear circuit, but for the variable resistors, solved without Newton's method (the analog units'
    /// economy mode). Allocates: call when preparing
    pub fn linearize(&mut self) {
        self.linearize_except(&[]);
    }

    /// [`Self::linearize`], but for the devices named in @p keep (a gain cell's FET, a rectifier's diodes), which stay
    /// nonlinear: Newton's method on their ports alone, the rest of the circuit folded into a few matrices. Allocates
    pub fn linearize_except(&mut self, keep: &[&str]) {
        let mut l =
            Linearized { ports: self.ports.clone(), jacobian: self.device_jacobian.clone(), ..Default::default() };
        for (d, device) in self.devices.iter().enumerate() {
            if matches!(device.kind, Kind::Variable(_))
                || keep.iter().any(|k| k.eq_ignore_ascii_case(&self.device_names[d]))
            {
                l.kept.push(d);
                l.var.extend(device.port..device.port + device.ports());
                l.var_outs.extend(device.out..device.out + device.outs());
            } else {
                l.lin.extend(device.port..device.port + device.ports());
                l.lin_outs.extend(device.out..device.out + device.outs());
            }
        }
        let (nl, no, nv, nvo) = (l.lin.len(), l.lin_outs.len(), l.var.len(), l.var_outs.len());
        l.jl = vec![0.0; no * nl];
        for (i, &o) in l.lin_outs.iter().enumerate() {
            for (j, &c) in l.lin.iter().enumerate() {
                l.jl[i * nl + j] = self.slope(&l, o, c);
            }
        }
        l.m = vec![0.0; nl * nl];
        l.w = vec![0.0; nv * nl];
        l.r = vec![0.0; nv * nvo];
        l.a = vec![0.0; nl * nl];
        l.pivots = vec![0; nl.max(1)];
        l.b = vec![0.0; self.port_nodes.len()];
        l.rhs = vec![0.0; nl.max(nv)];
        l.c = vec![0.0; nv];
        l.system = vec![0.0; nv * nv];
        l.var_pivots = vec![0; nv.max(1)];
        self.linearized = Some(l);
        self.relinearize();
    }

    /// The device's slope of output @p o by port @p c (both global), at the operating point; 0 across devices
    fn slope(&self, l: &Linearized, o: usize, c: usize) -> f64 {
        self.devices
            .iter()
            .find(|d| (d.out..d.out + d.outs()).contains(&o))
            .filter(|d| (d.port..d.port + d.ports()).contains(&c))
            .map_or(0.0, |d| l.jacobian[o * 3 + (c - d.port)])
    }

    /// The linearized matrices, from the reduced ones (again after a pot moved)
    fn relinearize(&mut self) {
        let Some(mut l) = self.linearized.take() else { return };
        let columns = self.columns;
        let tail = self.states + self.inputs + 1;
        let k = |row: usize, out: usize| self.port_matrix[row * columns + tail + out];
        let nl = l.lin.len();
        // K_LL J_L and K_VL J_L, by the linearized outputs
        let kj = |row: usize, j: usize, l: &Linearized| -> f64 {
            l.lin_outs.iter().enumerate().map(|(q, &o)| k(row, o) * l.jl[q * nl + j]).sum()
        };
        // A = I - K_LL J_L
        for (i, &pi) in l.lin.iter().enumerate() {
            for j in 0..nl {
                l.a[i * nl + j] = if i == j { 1.0 } else { 0.0 } - kj(pi, j, &l);
            }
        }
        let (mut a, mut m, mut pivots) =
            (std::mem::take(&mut l.a), std::mem::take(&mut l.m), std::mem::take(&mut l.pivots));
        invert(&mut a, &mut m, &mut pivots, nl);
        (l.a, l.m, l.pivots) = (a, m, pivots);
        // W = K_VL J_L M
        for (i, &pi) in l.var.iter().enumerate() {
            let row: Vec<f64> = (0..nl).map(|q| kj(pi, q, &l)).collect();
            for j in 0..nl {
                l.w[i * nl + j] = (0..nl).map(|q| row[q] * l.m[q * nl + j]).sum();
            }
        }
        // R = K_VV + W K_LV
        let nvo = l.var_outs.len();
        for (i, &pi) in l.var.iter().enumerate() {
            for (j, &oj) in l.var_outs.iter().enumerate() {
                let mut v = k(pi, oj);
                for (q, &pq) in l.lin.iter().enumerate() {
                    v += l.w[i * nl + q] * k(pq, oj);
                }
                l.r[i * nvo + j] = v;
            }
        }
        self.linearized = Some(l);
    }

    /// One linearized sample's ports and currents (z's tail), in place of Newton's method
    fn solve_linear(&mut self) {
        let Some(mut l) = self.linearized.take() else { return };
        let columns = self.columns;
        let tail = self.states + self.inputs + 1;
        let (nl, nv) = (l.lin.len(), l.var.len());
        for port in 0..self.port_nodes.len() {
            let row = &self.port_matrix[port * columns..port * columns + tail];
            l.b[port] = fast::dot(row, &self.z[..tail]) - l.ports[port];
        }
        // The kept ports: dp_V = c + R di_V(p_V), c = b_V + W b_L, by Newton's method from their last values (one
        // step for variable resistors alone: they are linear)
        for (i, &pi) in l.var.iter().enumerate() {
            let mut q = l.b[pi];
            for (j, &pj) in l.lin.iter().enumerate() {
                q += l.w[i * nl + j] * l.b[pj];
            }
            l.c[i] = q;
        }
        if nv > 0 {
            self.solve_kept(&mut l);
        }
        // The linearized ports: dp_L = M (b_L + K_LV di_V), and their currents di_L = J_L dp_L
        for (i, &pi) in l.lin.iter().enumerate() {
            let mut v = l.b[pi];
            for &ov in &l.var_outs {
                v += self.port_matrix[pi * columns + tail + ov] * self.z[tail + ov];
            }
            l.rhs[i] = v;
        }
        for (i, &pi) in l.lin.iter().enumerate() {
            let dp: f64 = (0..nl).map(|j| l.m[i * nl + j] * l.rhs[j]).sum();
            self.ports[pi] = l.ports[pi] + dp;
        }
        for (i, &o) in l.lin_outs.iter().enumerate() {
            let mut di = 0.0;
            for (j, &c) in l.lin.iter().enumerate() {
                di += l.jl[i * nl + j] * (self.ports[c] - l.ports[c]);
            }
            self.z[tail + o] = di;
        }
        self.linearized = Some(l);
    }

    /// Newton's method on the kept ports of a linearized circuit: F = c + R di_V(p_V) - dp_V
    fn solve_kept(&mut self, l: &mut Linearized) {
        let tail = self.states + self.inputs + 1;
        let (nv, nvo) = (l.var.len(), l.var_outs.len());
        for _ in 0..MAX_ITERATIONS {
            for &d in &l.kept {
                self.evaluate_device(d, false);
            }
            for &o in &l.var_outs {
                self.z[tail + o] -= self.current_reference[o];
            }
            // The residual, and the Jacobian I - R J_V (J_V block diagonal: each device's outputs by its ports)
            for (i, &pi) in l.var.iter().enumerate() {
                let mut f = l.c[i] - (self.ports[pi] - l.ports[pi]);
                for (j, &oj) in l.var_outs.iter().enumerate() {
                    f += l.r[i * nvo + j] * self.z[tail + oj];
                }
                l.rhs[i] = f;
                let row = &mut l.system[i * nv..i * nv + nv];
                row.iter_mut().for_each(|v| *v = 0.0);
                row[i] = 1.0;
            }
            let mut vo = 0;
            let mut vp = 0;
            for &d in &l.kept {
                let device = self.devices[d];
                for o in 0..device.outs() {
                    for c in 0..device.ports() {
                        let slope = self.device_jacobian[(device.out + o) * 3 + c];
                        if slope != 0.0 {
                            for i in 0..nv {
                                l.system[i * nv + vp + c] -= l.r[i * nvo + vo + o] * slope;
                            }
                        }
                    }
                }
                vo += device.outs();
                vp += device.ports();
            }
            if !lu_factor(&mut l.system, &mut l.var_pivots, nv) {
                return;
            }
            lu_solve(&l.system, &l.var_pivots, &mut l.rhs[..nv], nv);
            let mut largest = 0.0f64;
            let mut vp = 0;
            for &d in &l.kept {
                let device = self.devices[d];
                for c in 0..device.ports() {
                    let port = device.port + c;
                    let step = device.limit_port(c, l.rhs[vp + c], self.ports[port]);
                    l.rhs[vp + c] = step;
                    largest = largest.max(step.abs() / (1.0 + self.ports[port].abs()));
                    self.ports[port] += step;
                }
                vp += device.ports();
            }
            if !largest.is_finite() {
                return;
            }
            if largest < TOLERANCE {
                // The currents follow the last step to first order (as in `iterate`)
                let mut vp = 0;
                for &d in &l.kept {
                    let device = self.devices[d];
                    for o in 0..device.outs() {
                        let mut di = 0.0;
                        for c in 0..device.ports() {
                            di += self.device_jacobian[(device.out + o) * 3 + c] * l.rhs[vp + c];
                        }
                        self.z[tail + device.out + o] += di;
                    }
                    vp += device.ports();
                }
                return;
            }
        }
    }

    /// Back at the operating point, as after [`Self::new`] (no allocation; the operating point of the pots the circuit
    /// was built with: one that moved since settles from there)
    pub fn reset(&mut self) {
        let states = self.states;
        let tail = states + self.inputs + 1;
        self.z[..states].iter_mut().for_each(|v| *v = 0.0);
        self.z[tail..].iter_mut().for_each(|v| *v = 0.0);
        self.ports.copy_from_slice(&self.rest_ports);
        self.previous_ports.copy_from_slice(&self.rest_ports);
        self.older_ports.copy_from_slice(&self.rest_ports);
        self.flux.iter_mut().for_each(|v| *v = 0.0);
        self.last_voltage.iter_mut().for_each(|v| *v = 0.0);
    }

    /// The reduced system's size: states, ports, columns (for the cost's accounting)
    pub fn shape(&self) -> String {
        format!(
            "{} states, {} ports, {} columns, {} unknowns",
            self.states,
            self.port_nodes.len(),
            self.columns,
            self.size
        )
    }

    /// Whether the state is finite (a test of the solver)
    pub fn is_finite(&self) -> bool {
        self.z.iter().chain(&self.ports).all(|v| v.is_finite())
    }
}

/// (T / 2) L^-1 of a group of inductors
fn group_conductance(g: &Group, period: f64) -> Vec<f64> {
    let q = g.branches.len();
    let mut a = g.inductance.clone();
    let mut inverse = vec![0.0; q * q];
    let mut pivots = vec![0; q];
    invert(&mut a, &mut inverse, &mut pivots, q);
    inverse.iter_mut().for_each(|v| *v *= period / 2.0);
    inverse
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::f64c::PI;

    #[test]
    fn inversion() {
        let mut a = vec![4.0, 7.0, 2.0, 6.0];
        let mut inverse = vec![0.0; 4];
        let mut pivots = vec![0; 2];
        assert!(invert(&mut a, &mut inverse, &mut pivots, 2));
        let expected = [0.6, -0.7, -0.2, 0.4];
        for (a, b) in inverse.iter().zip(expected) {
            assert!((a - b).abs() < 1e-12, "{inverse:?}");
        }
    }

    /// An RC low-pass against its exact trapezoidal (bilinear) response
    #[test]
    fn rc_low_pass() {
        let rate = 48000.0;
        let mut c = Circuit::from_text("VIN in 0 0\nR1 in out 1k\nC1 out 0 1u\n*@ output out out\n", rate).unwrap();
        let mut out = [0.0];
        // A sine at the corner: -3 dB, after the transient
        let f = 1.0 / (2.0 * PI * 1e3 * 1e-6);
        let mut peak = 0.0f64;
        for n in 0..48000 {
            c.step(&[crate::math::sin(2.0 * PI * f * n as f64 / rate)], &mut out);
            if n > 24000 {
                peak = peak.max(out[0].abs());
            }
        }
        // The bilinear transform warps the corner slightly: at 159 Hz it is ~1/sqrt(2)
        assert!((peak - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-3, "{peak}");
    }

    #[test]
    fn a_divider_at_dc_and_a_variable_resistor() {
        let mut c = Circuit::from_text(
            "V1 top 0 DC 10\nR1 top mid 1k\nR2 mid 0 1k\nVIN in 0 0\nR3 in x 1k\nR4 x 0 1k\n*@ variable R4\n\
             *@ output mid mid\n*@ output x x\n",
            48000.0,
        )
        .unwrap();
        let mut out = [0.0; 2];
        c.step(&[1.0], &mut out);
        assert!((out[0] - 5.0).abs() < 1e-6, "{out:?}");
        assert!((out[1] - 0.5).abs() < 1e-6);
        let v = c.variable("r4").unwrap();
        c.set_variable(v, 3e3);
        c.step(&[1.0], &mut out);
        assert!((out[1] - 0.75).abs() < 1e-6, "{out:?}");
        let r = c.resistor("r1").unwrap();
        c.set_resistance(r, 3e3);
        c.step(&[1.0], &mut out);
        assert!((out[0] - 2.5).abs() < 1e-6, "{out:?}");
    }

    #[test]
    fn a_triode_stage_biases_as_the_desk_s() {
        // The desk's 12AX7 stage: 250 V, 100 k, 1.5 k bypassed
        let mut c = Circuit::from_text(
            "VIN in 0 0\nC1 in g 22n\nRg g 0 1meg\nX1 p g k 12AX7\nRp p bplus 100k\nVb bplus 0 DC 250\n\
             Rk k 0 1.5k\nCk k 0 22u\n*@ output p p\n*@ output k k\n",
            96000.0,
        )
        .unwrap();
        let mut out = [0.0; 2];
        c.step(&[0.0], &mut out);
        let model = crate::tube::TubeModel::new(crate::tube::TubeCircuit::new(
            devices::TRIODES[0].1,
            250.0,
            100e3,
            1.5e3,
            22e-6,
        ));
        assert!((out[0] - model.plate).abs() < 0.01, "{out:?} {}", model.plate);
        assert!((out[1] - model.cathode).abs() < 0.001, "{out:?} {}", model.cathode);
        // And amplifies by its gain at 1 kHz
        let mut peak = 0.0f64;
        for n in 0..96000 {
            c.step(&[0.01 * crate::math::sin(2.0 * PI * 1000.0 * n as f64 / 96000.0)], &mut out);
            if n > 48000 {
                peak = peak.max((out[0] - model.plate).abs());
            }
        }
        assert!((peak / 0.01 / model.gain.abs() - 1.0).abs() < 0.05, "{} {}", peak / 0.01, model.gain);
        assert!(c.iterations <= 4, "{}", c.iterations);
    }

    /// Linearized, a stage is the same for a small signal, and does not clip for a big one
    #[test]
    fn a_linearized_stage_is_its_small_signal() {
        let text = "VIN in 0 0\nC1 in g 22n\nRg g 0 1meg\nX1 p g k 12AX7\nRp p bplus 100k\nVb bplus 0 DC 250\n\
                    Rk k 0 1.5k\nCk k 0 22u\nCo p out 22n\nRl out 0 1meg\nRv out 0 1meg\n*@ variable Rv\n\
                    *@ output out out\n";
        let rate = 96000.0;
        let run = |linear: bool, amplitude: f64, load: f64| {
            let mut c = Circuit::from_text(text, rate).unwrap();
            if linear {
                c.linearize();
            }
            let v = c.variable("Rv").unwrap();
            c.set_variable(v, load);
            let mut out = [0.0];
            let mut y = Vec::new();
            for n in 0..9600 {
                c.step(&[amplitude * crate::math::sin(2.0 * PI * 1000.0 * n as f64 / rate)], &mut out);
                y.push(out[0]);
            }
            y
        };
        for load in [1e6, 30e3] {
            let (a, b) = (run(false, 1e-4, load), run(true, 1e-4, load));
            let peak = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let worst = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0f64, f64::max);
            assert!(worst / peak < 1e-3, "{load}: {}", worst / peak);
        }
        let big = run(true, 3.0, 1e6);
        let peak = big[4800..].iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let small = run(true, 1e-3, 1e6);
        let small_peak = small[4800..].iter().fold(0.0f64, |m, v| m.max(v.abs()));
        assert!((peak / small_peak / 3000.0 - 1.0).abs() < 1e-6, "linear");
    }

    #[test]
    fn a_transformer_steps_up() {
        // 1:10 turns (inductances 1:100), tightly coupled, loaded
        let mut c = Circuit::from_text(
            "VIN in 0 0\nRs in p 600\nL1 p 0 2\nL2 s 0 200\nK1 L1 L2 0.9999\nRl s 0 1meg\n*@ output s s\n",
            96000.0,
        )
        .unwrap();
        let mut out = [0.0];
        let mut peak = 0.0f64;
        for n in 0..96000 {
            c.step(&[crate::math::sin(2.0 * PI * 1000.0 * n as f64 / 96000.0)], &mut out);
            if n > 48000 {
                peak = peak.max(out[0].abs());
            }
        }
        // The source's 600 ohms against the load reflected to the primary, 10 k
        assert!((peak - 10.0 * 10e3 / 10.6e3).abs() < 0.02, "{peak}");
    }
}
