//! A circuit described in a subset of SPICE, so that the same text runs in ngspice (the reference of the analog
//! units' A/B) and in [`super::Circuit`].
//!
//! Lines, case-insensitive, `+` continuing the previous one:
//!
//! ```text
//! * a comment
//! R6 s a 68k                    resistor
//! C1 a b 0.02u                  capacitor
//! L1 a b 2.3                    inductor (H)
//! K1 L1 L2 0.999                coupling of two inductors
//! V1 bplus 0 DC 275             DC supply
//! VIN in 0 0                    an input (every source named VIN...), in order of appearance; the value is its offset
//! G1 a b c d 1e-3               current from a to b of 1e-3 times V(c, d)
//! D1 a k CLIP                   diode, with `.model CLIP D(IS=2.52e-9 N=1.752)`
//! Q4 c b e BC107                bipolar transistor, `.model BC107 NPN(IS=1e-14 BF=400 BR=4 VAF=100)` (or PNP)
//! J1 d g s FET                  junction FET, `.model FET NJF(VTO=-1.37 BETA=1.1m LAMBDA=2.3m IS=34f)` (or PJF)
//! X1 p g k 12AX7 [M=4]          a tube of the library (M= so many in parallel): triodes take plate, grid, cathode;
//!                               pentodes plate, screen,
//!                               grid, cathode
//! XT1 a b CORE LM=2.3 PHIS=0.05 a transformer core's saturation: across the winding whose inductance is LM, the
//!                               magnetizing current's excess phi^3 / (PHIS^2 LM) of the flux (the winding's
//!                               coupled inductor carries the linear phi / LM)
//! *@ output out o 0             what the circuit gives: the voltage from o to 0
//! *@ variable R7                a resistor set at each sample (a photocell): a port of the solver
//! *@ exact C4 Rsrc              parts a unit's tolerances leave alone: trimmed at the factory, or not the unit's
//! ```
//!
//! Values take SPICE's suffixes (f p n u m k meg g t; `M` is milli, as in SPICE). Other dot lines (`.tran`,
//! `.options`, `.end`, ...) are ignored, so that a whole deck parses.

use super::devices::{Bjt, Jfet, PENTODES, Pentode, REMOTE_TRIODES, Sections, TRIODES};
use crate::tube::Triode;

/// A node: 0 is ground
pub type Node = usize;

#[derive(Clone, Debug, PartialEq)]
pub enum Element {
    Resistor {
        name: String,
        a: Node,
        b: Node,
        ohms: f64,
    },
    Capacitor {
        name: String,
        a: Node,
        b: Node,
        farads: f64,
    },
    Inductor {
        name: String,
        a: Node,
        b: Node,
        henries: f64,
    },
    Coupling {
        first: String,
        second: String,
        k: f64,
    },
    /// A voltage source from a (+) to b (-): its value, or an input's
    Source {
        name: String,
        a: Node,
        b: Node,
        volts: f64,
        input: Option<usize>,
    },
    /// Current from a to b of gm times V(c, d)
    Transconductance {
        name: String,
        a: Node,
        b: Node,
        c: Node,
        d: Node,
        gm: f64,
    },
    Diode {
        name: String,
        anode: Node,
        cathode: Node,
        saturation: f64,
        emission: f64,
    },
    Bjt {
        name: String,
        collector: Node,
        base: Node,
        emitter: Node,
        transistor: Bjt,
    },
    Jfet {
        name: String,
        drain: Node,
        gate: Node,
        source: Node,
        transistor: Jfet,
    },
    Triode {
        name: String,
        plate: Node,
        grid: Node,
        cathode: Node,
        tube: Triode,
        /// A remote-cutoff triode's grid sections (the tube's mu and kg1 then unused)
        sections: Option<Sections>,
    },
    Pentode {
        name: String,
        plate: Node,
        screen: Node,
        grid: Node,
        cathode: Node,
        tube: Pentode,
    },
    /// A transformer core's saturation: the magnetizing current's excess phi^3 / (phis^2 Lm), of the flux phi across a
    /// and b (the integral of the voltage), over the winding's linear phi / Lm
    Core {
        name: String,
        a: Node,
        b: Node,
        inductance: f64,
        saturation: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    pub name: String,
    pub a: Node,
    pub b: Node,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Netlist {
    /// Node names, by number; 0 is ground
    pub nodes: Vec<String>,
    pub elements: Vec<Element>,
    pub probes: Vec<Probe>,
    /// Resistors that are ports of the solver, set at each sample
    pub variables: Vec<String>,
    /// Parts [`Netlist::toleranced`] leaves at their values
    pub exact: Vec<String>,
    pub inputs: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "netlist line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

/// A SPICE value: a number with an optional suffix, then letters that are ignored (units)
pub fn value(text: &str) -> Option<f64> {
    let t = text.to_ascii_lowercase();
    let end = t
        .char_indices()
        .find(|&(i, c)| {
            !(c.is_ascii_digit()
                || c == '.'
                || ((c == '-' || c == '+') && (i == 0 || t.as_bytes()[i - 1] == b'e'))
                || (c == 'e' && t[i + 1..].starts_with(|n: char| n.is_ascii_digit() || n == '-' || n == '+')))
        })
        .map_or(t.len(), |(i, _)| i);
    let number: f64 = t[..end].parse().ok()?;
    let rest = &t[end..];
    let scale = if rest.starts_with("meg") {
        1e6
    } else {
        match rest.chars().next() {
            Some('t') => 1e12,
            Some('g') => 1e9,
            Some('k') => 1e3,
            Some('m') => 1e-3,
            Some('u') => 1e-6,
            Some('n') => 1e-9,
            Some('p') => 1e-12,
            Some('f') => 1e-15,
            _ => 1.0,
        }
    };
    Some(number * scale)
}

struct Models {
    diodes: Vec<(String, f64, f64)>,
    bjts: Vec<(String, Bjt)>,
    jfets: Vec<(String, Jfet)>,
}

impl Netlist {
    pub fn parse(text: &str) -> Result<Netlist, ParseError> {
        let mut netlist = Netlist { nodes: vec!["0".into()], ..Default::default() };
        // Join continuations, keeping the first line's number
        let mut lines: Vec<(usize, String)> = Vec::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if let (Some(rest), Some(last)) = (line.strip_prefix('+'), lines.last_mut()) {
                last.1.push(' ');
                last.1.push_str(rest);
                continue;
            }
            lines.push((i + 1, line.to_string()));
        }

        // Models first: an element may come before its model
        let mut models = Models { diodes: Vec::new(), bjts: Vec::new(), jfets: Vec::new() };
        for (number, line) in &lines {
            let lower = line.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix(".model") {
                let rest = rest.replace(['(', ')', ','], " ");
                let mut words = rest.split_whitespace();
                let name = words.next().unwrap_or_default().to_string();
                let kind = words.next().unwrap_or_default().to_string();
                let mut parameters: Vec<(String, f64)> = Vec::new();
                for word in words {
                    let Some((key, v)) = word.split_once('=') else { continue };
                    let v = value(v).ok_or_else(|| ParseError { line: *number, message: format!("bad value {v}") })?;
                    parameters.push((key.to_string(), v));
                }
                let get = |key: &str, default: f64| parameters.iter().find(|(k, _)| k == key).map_or(default, |p| p.1);
                match kind.as_str() {
                    "d" => models.diodes.push((name, get("is", 1e-14), get("n", 1.0))),
                    "npn" | "pnp" => models.bjts.push((
                        name,
                        Bjt {
                            saturation: get("is", 1e-16),
                            forward_beta: get("bf", 100.0),
                            reverse_beta: get("br", 1.0),
                            early: get("vaf", f64::INFINITY),
                            pnp: kind == "pnp",
                        },
                    )),
                    "njf" | "pjf" => models.jfets.push((
                        name,
                        Jfet {
                            beta: get("beta", 1e-4),
                            threshold: get("vto", -2.0),
                            lambda: get("lambda", 0.0),
                            saturation: get("is", 1e-14),
                            p_channel: kind == "pjf",
                        },
                    )),
                    _ => {}
                }
            }
        }

        for (number, line) in lines {
            let error = |message: String| ParseError { line: number, message };
            if line.is_empty() {
                continue;
            }
            if let Some(directive) = line.strip_prefix("*@") {
                let words: Vec<&str> = directive.split_whitespace().collect();
                match words.first().map(|w| w.to_ascii_lowercase()).as_deref() {
                    Some("output") if words.len() >= 3 => {
                        let a = netlist.node(words[2]);
                        let b = words.get(3).map_or(0, |w| netlist.node(w));
                        netlist.probes.push(Probe { name: words[1].to_string(), a, b });
                    }
                    Some("variable") if words.len() == 2 => netlist.variables.push(words[1].to_ascii_lowercase()),
                    Some("exact") => netlist.exact.extend(words[1..].iter().map(|w| w.to_ascii_lowercase())),
                    _ => return Err(error(format!("unknown directive {directive}"))),
                }
                continue;
            }
            if line.starts_with('*') || line.starts_with('.') {
                continue;
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            let name = words[0].to_ascii_lowercase();
            let need = |count: usize| {
                if words.len() < count { Err(error(format!("{} needs {count} fields", words[0]))) } else { Ok(()) }
            };
            let number_at = |i: usize| value(words[i]).ok_or_else(|| error(format!("bad value {}", words[i])));
            match name.as_bytes()[0] {
                b'r' | b'c' | b'l' => {
                    need(4)?;
                    let (a, b) = (netlist.node(words[1]), netlist.node(words[2]));
                    let v = number_at(3)?;
                    netlist.elements.push(match name.as_bytes()[0] {
                        b'r' => Element::Resistor { name, a, b, ohms: v },
                        b'c' => Element::Capacitor { name, a, b, farads: v },
                        _ => Element::Inductor { name, a, b, henries: v },
                    });
                }
                b'k' => {
                    need(4)?;
                    netlist.elements.push(Element::Coupling {
                        first: words[1].to_ascii_lowercase(),
                        second: words[2].to_ascii_lowercase(),
                        k: number_at(3)?,
                    });
                }
                b'v' => {
                    need(4)?;
                    let (a, b) = (netlist.node(words[1]), netlist.node(words[2]));
                    let at = if words[3].eq_ignore_ascii_case("dc") { 4 } else { 3 };
                    need(at + 1)?;
                    let volts = number_at(at)?;
                    let input = name.starts_with("vin").then(|| {
                        netlist.inputs += 1;
                        netlist.inputs - 1
                    });
                    netlist.elements.push(Element::Source { name, a, b, volts, input });
                }
                b'g' => {
                    need(6)?;
                    let nodes = [1, 2, 3, 4].map(|i| netlist.node(words[i]));
                    netlist.elements.push(Element::Transconductance {
                        name,
                        a: nodes[0],
                        b: nodes[1],
                        c: nodes[2],
                        d: nodes[3],
                        gm: number_at(5)?,
                    });
                }
                b'd' => {
                    need(4)?;
                    let model = words[3].to_ascii_lowercase();
                    let &(_, saturation, emission) = models
                        .diodes
                        .iter()
                        .find(|(n, _, _)| *n == model)
                        .ok_or_else(|| error(format!("no diode model {model}")))?;
                    let (anode, cathode) = (netlist.node(words[1]), netlist.node(words[2]));
                    netlist.elements.push(Element::Diode { name, anode, cathode, saturation, emission });
                }
                b'q' => {
                    need(5)?;
                    let model = words[4].to_ascii_lowercase();
                    let &(_, transistor) = models
                        .bjts
                        .iter()
                        .find(|(n, _)| *n == model)
                        .ok_or_else(|| error(format!("no NPN or PNP model {model}")))?;
                    let nodes = [1, 2, 3].map(|i| netlist.node(words[i]));
                    netlist.elements.push(Element::Bjt {
                        name,
                        collector: nodes[0],
                        base: nodes[1],
                        emitter: nodes[2],
                        transistor,
                    });
                }
                b'j' => {
                    need(5)?;
                    let model = words[4].to_ascii_lowercase();
                    let &(_, transistor) = models
                        .jfets
                        .iter()
                        .find(|(n, _)| *n == model)
                        .ok_or_else(|| error(format!("no NJF or PJF model {model}")))?;
                    let nodes = [1, 2, 3].map(|i| netlist.node(words[i]));
                    netlist.elements.push(Element::Jfet {
                        name,
                        drain: nodes[0],
                        gate: nodes[1],
                        source: nodes[2],
                        transistor,
                    });
                }
                b'x' => {
                    // The model is the last word that is not a parameter
                    let model_at =
                        words.iter().rposition(|w| !w.contains('=') && !w.eq_ignore_ascii_case("params:")).unwrap_or(0);
                    let model = words[model_at].to_ascii_uppercase();
                    let nodes: Vec<Node> = words[1..model_at].iter().map(|w| netlist.node(w)).collect();
                    let parameter = |key: &str| -> Result<f64, ParseError> {
                        words[model_at + 1..]
                            .iter()
                            .find_map(|w| {
                                let (k, v) = w.split_once('=')?;
                                k.eq_ignore_ascii_case(key).then(|| value(v))
                            })
                            .flatten()
                            .ok_or_else(|| error(format!("{model} needs {key}=")))
                    };
                    if model == "CORE" {
                        if nodes.len() != 2 {
                            return Err(error("a core takes two nodes".into()));
                        }
                        netlist.elements.push(Element::Core {
                            name,
                            a: nodes[0],
                            b: nodes[1],
                            inductance: parameter("LM")?,
                            saturation: parameter("PHIS")?,
                        });
                    } else if let Some(&(_, tube)) = TRIODES.iter().find(|(n, _)| *n == model) {
                        // (M=: so many in parallel, as SPICE's m)
                        let m = parameter("M").unwrap_or(1.0);
                        let tube = Triode {
                            kg1: tube.kg1 / m,
                            grid_to_plate: tube.grid_to_plate * m,
                            grid_to_cathode: tube.grid_to_cathode * m,
                            ..tube
                        };
                        if nodes.len() != 3 {
                            return Err(error(format!("{model} takes plate, grid and cathode")));
                        }
                        netlist.elements.push(Element::Triode {
                            name,
                            plate: nodes[0],
                            grid: nodes[1],
                            cathode: nodes[2],
                            tube,
                            sections: None,
                        });
                    } else if let Some(&(_, tube, sections)) = REMOTE_TRIODES.iter().find(|(n, ..)| *n == model) {
                        let m = parameter("M").unwrap_or(1.0);
                        let tube = Triode {
                            kg1: tube.kg1 / m,
                            grid_to_plate: tube.grid_to_plate * m,
                            grid_to_cathode: tube.grid_to_cathode * m,
                            ..tube
                        };
                        let sections = sections.map(|(mu, kg1)| (mu, kg1 / m));
                        if nodes.len() != 3 {
                            return Err(error(format!("{model} takes plate, grid and cathode")));
                        }
                        netlist.elements.push(Element::Triode {
                            name,
                            plate: nodes[0],
                            grid: nodes[1],
                            cathode: nodes[2],
                            tube,
                            sections: Some(sections),
                        });
                    } else if let Some(&(_, tube)) = PENTODES.iter().find(|(n, _)| *n == model) {
                        if nodes.len() != 4 {
                            return Err(error(format!("{model} takes plate, screen, grid and cathode")));
                        }
                        netlist.elements.push(Element::Pentode {
                            name,
                            plate: nodes[0],
                            screen: nodes[1],
                            grid: nodes[2],
                            cathode: nodes[3],
                            tube,
                        });
                    } else {
                        return Err(error(format!("no model {model}")));
                    }
                }
                _ => return Err(error(format!("unknown element {}", words[0]))),
            }
        }

        for variable in &netlist.variables {
            if !netlist.elements.iter().any(|e| matches!(e, Element::Resistor { name, .. } if name == variable)) {
                return Err(ParseError { line: 0, message: format!("variable {variable} is no resistor") });
            }
        }
        Ok(netlist)
    }

    /// The number of the node named @p name
    pub fn node_index(&self, name: &str) -> Option<Node> {
        let name = name.to_ascii_lowercase();
        if name == "0" || name == "gnd" {
            return Some(0);
        }
        self.nodes.iter().position(|n| *n == name)
    }

    /// The same circuit with every node but ground and every part, probe and input renamed with `_suffix` (a unit
    /// among others in one circuit)
    pub fn suffixed(&self, suffix: &str) -> Netlist {
        let rename = |name: &str| format!("{name}_{suffix}");
        let mut n = self.clone();
        for node in n.nodes.iter_mut().skip(1) {
            *node = rename(node);
        }
        for e in &mut n.elements {
            match e {
                Element::Resistor { name, .. }
                | Element::Capacitor { name, .. }
                | Element::Inductor { name, .. }
                | Element::Source { name, .. }
                | Element::Transconductance { name, .. }
                | Element::Diode { name, .. }
                | Element::Bjt { name, .. }
                | Element::Jfet { name, .. }
                | Element::Triode { name, .. }
                | Element::Pentode { name, .. }
                | Element::Core { name, .. } => *name = rename(name),
                Element::Coupling { first, second, .. } => {
                    *first = rename(first);
                    *second = rename(second);
                }
            }
        }
        for p in &mut n.probes {
            p.name = rename(&p.name);
        }
        for v in n.variables.iter_mut().chain(n.exact.iter_mut()) {
            *v = rename(v);
        }
        n
    }

    /// This circuit and @p other in one (their nodes apart but ground; @p other's inputs after this one's)
    pub fn join(&self, other: &Netlist) -> Netlist {
        let mut n = self.clone();
        let mut map = vec![0; other.nodes.len()];
        for (i, name) in other.nodes.iter().enumerate().skip(1) {
            map[i] = n.node(name);
        }
        let offset = n.inputs;
        for e in &other.elements {
            let mut e = e.clone();
            match &mut e {
                Element::Resistor { a, b, .. }
                | Element::Capacitor { a, b, .. }
                | Element::Inductor { a, b, .. }
                | Element::Core { a, b, .. } => {
                    *a = map[*a];
                    *b = map[*b];
                }
                Element::Source { a, b, input, .. } => {
                    *a = map[*a];
                    *b = map[*b];
                    if let Some(i) = input {
                        *i += offset;
                    }
                }
                Element::Transconductance { a, b, c, d, .. } => {
                    for x in [a, b, c, d] {
                        *x = map[*x];
                    }
                }
                Element::Diode { anode, cathode, .. } => {
                    *anode = map[*anode];
                    *cathode = map[*cathode];
                }
                Element::Triode { plate, grid, cathode, .. } => {
                    for x in [plate, grid, cathode] {
                        *x = map[*x];
                    }
                }
                Element::Bjt { collector, base, emitter, .. } => {
                    for x in [collector, base, emitter] {
                        *x = map[*x];
                    }
                }
                Element::Jfet { drain, gate, source, .. } => {
                    for x in [drain, gate, source] {
                        *x = map[*x];
                    }
                }
                Element::Pentode { plate, screen, grid, cathode, .. } => {
                    for x in [plate, screen, grid, cathode] {
                        *x = map[*x];
                    }
                }
                Element::Coupling { .. } => {}
            }
            n.elements.push(e);
        }
        n.probes.extend(other.probes.iter().map(|p| Probe { name: p.name.clone(), a: map[p.a], b: map[p.b] }));
        n.variables.extend(other.variables.iter().cloned());
        n.exact.extend(other.exact.iter().cloned());
        n.inputs += other.inputs;
        n
    }

    /// Adds a resistor between two named nodes (which must exist)
    pub fn add_resistor(&mut self, name: &str, a: &str, b: &str, ohms: f64) -> Option<()> {
        let (a, b) = (self.node_index(a)?, self.node_index(b)?);
        self.elements.push(Element::Resistor { name: name.to_ascii_lowercase(), a, b, ohms });
        Some(())
    }

    /// The same circuit as one built unit: each part off its value as its kind's parts are (resistors within 5 %,
    /// film and paper capacitors 10 %, electrolytics -20 to +50 %, a tube's perveance 20 % and its mu 5 %,
    /// transformers' inductances and saturation 10 %), drawn from @p seed and the part's name, so that the same seed
    /// is always the same unit and a part added to the netlist leaves the others where they were. Parts marked
    /// `*@ exact`, variables and sources keep their values
    pub fn toleranced(&self, seed: u64) -> Netlist {
        let mut n = self.clone();
        // A normal deviate for the part, of standard deviation sigma, clipped at -low and +high
        let draw = |name: &str, salt: u64, sigma: f64, low: f64, high: f64| -> f64 {
            let mut h = seed ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            for b in name.bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
            let mut next = || {
                h = h.wrapping_add(0x9e37_79b9_7f4a_7c15);
                let mut z = h;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
            };
            let (u, v) = (next().max(1e-300), next());
            let gauss = (-2.0 * crate::math::log(u)).sqrt() * crate::math::cos(2.0 * core::f64::consts::PI * v);
            (1.0 + sigma * gauss).clamp(1.0 - low, 1.0 + high)
        };
        let exact = |name: &str| n.exact.iter().any(|e| e == name) || n.variables.iter().any(|v| v == name);
        let elements = std::mem::take(&mut n.elements);
        n.elements = elements
            .into_iter()
            .map(|e| match e {
                Element::Resistor { name, a, b, ohms } if !exact(&name) => {
                    let ohms = ohms * draw(&name, 1, 0.02, 0.05, 0.05);
                    Element::Resistor { name, a, b, ohms }
                }
                Element::Capacitor { name, a, b, farads } if !exact(&name) => {
                    // (electrolytics: the big ones)
                    let factor =
                        if farads >= 1e-6 { draw(&name, 2, 0.12, 0.2, 0.5) } else { draw(&name, 2, 0.04, 0.1, 0.1) };
                    Element::Capacitor { name, a, b, farads: farads * factor }
                }
                Element::Inductor { name, a, b, henries } if !exact(&name) => {
                    let henries = henries * draw(&name, 3, 0.04, 0.1, 0.1);
                    Element::Inductor { name, a, b, henries }
                }
                Element::Core { name, a, b, inductance, saturation } if !exact(&name) => {
                    let saturation = saturation * draw(&name, 4, 0.04, 0.1, 0.1);
                    Element::Core { name, a, b, inductance, saturation }
                }
                Element::Triode { name, plate, grid, cathode, mut tube, mut sections } if !exact(&name) => {
                    let (perveance, mu) = (draw(&name, 5, 0.08, 0.2, 0.2), draw(&name, 6, 0.02, 0.05, 0.05));
                    tube.kg1 /= perveance;
                    tube.mu *= mu;
                    if let Some(sections) = sections.as_mut() {
                        for section in sections {
                            section.0 *= mu;
                            section.1 /= perveance;
                        }
                    }
                    Element::Triode { name, plate, grid, cathode, tube, sections }
                }
                Element::Pentode { name, plate, screen, grid, cathode, mut tube } if !exact(&name) => {
                    let perveance = draw(&name, 5, 0.08, 0.2, 0.2);
                    tube.kg1 /= perveance;
                    tube.kg2 /= perveance;
                    tube.mu *= draw(&name, 6, 0.02, 0.05, 0.05);
                    Element::Pentode { name, plate, screen, grid, cathode, tube }
                }
                Element::Bjt { name, collector, base, emitter, mut transistor } if !exact(&name) => {
                    // (a type's current gains spread widely)
                    transistor.forward_beta *= draw(&name, 7, 0.12, 0.3, 0.3);
                    transistor.saturation *= draw(&name, 8, 0.1, 0.25, 0.25);
                    Element::Bjt { name, collector, base, emitter, transistor }
                }
                Element::Jfet { name, drain, gate, source, mut transistor } if !exact(&name) => {
                    transistor.threshold *= draw(&name, 9, 0.06, 0.15, 0.15);
                    transistor.beta *= draw(&name, 10, 0.08, 0.2, 0.2);
                    Element::Jfet { name, drain, gate, source, transistor }
                }
                other => other,
            })
            .collect();
        n
    }

    /// The number of a node, added if new
    fn node(&mut self, name: &str) -> Node {
        let name = name.to_ascii_lowercase();
        if name == "0" || name == "gnd" {
            return 0;
        }
        if let Some(i) = self.nodes.iter().position(|n| *n == name) {
            return i;
        }
        self.nodes.push(name);
        self.nodes.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_take_spice_suffixes() {
        assert_eq!(value("68k"), Some(68e3));
        assert_eq!(value("2.2meg"), Some(2.2e6));
        assert_eq!(value("2.2M"), Some(2.2e-3));
        assert_eq!(value("0.02u"), Some(0.02e-6));
        assert!((value("10uF").unwrap() - 10e-6).abs() < 1e-18);
        assert_eq!(value("1e-3"), Some(1e-3));
        assert_eq!(value("-1.5e+2"), Some(-150.0));
        assert_eq!(value("380pF"), Some(380e-12));
        assert_eq!(value("x"), None);
    }

    #[test]
    fn a_deck_parses() {
        let n = Netlist::parse(
            "* test\nVIN in 0 0\nR1 in a 1k\n+\nC1 a 0 1u\nX1 p a k 12AX7\nR2 p bplus 100k\nV1 bplus 0 DC 250\n\
             Rk k 0 1.5k\n*@ variable r2\n*@ output out p\n.model clip D(IS=1n N=2)\nD1 a 0 clip\n.tran 1u 1m\n.end\n",
        )
        .unwrap();
        assert_eq!(n.inputs, 1);
        assert_eq!(n.probes.len(), 1);
        assert_eq!(n.variables, vec!["r2".to_string()]);
        assert!(n.elements.iter().any(|e| matches!(e, Element::Diode { saturation, .. } if *saturation == 1e-9)));
        assert!(n.elements.iter().any(|e| matches!(e, Element::Triode { .. })));
    }

    #[test]
    fn two_units_join_into_one_circuit() {
        let unit = Netlist::parse("VIN in 0 0\nR1 in out 1k\nR2 out 0 1k\n*@ output out out\n").unwrap();
        let mut pair = unit.suffixed("l").join(&unit.suffixed("r"));
        assert_eq!(pair.inputs, 2);
        assert_eq!(pair.nodes.len(), 5);
        pair.add_resistor("Rlink", "out_l", "out_r", 1.0).unwrap();
        let mut c = crate::circuit::Circuit::new(&pair, 48000.0).unwrap();
        let mut out = [0.0; 2];
        c.step(&[1.0, 0.0], &mut out);
        // Tied, both halves read the mean of the two dividers (nearly: through 1 ohm)
        assert!((out[0] - 0.25).abs() < 1e-3 && (out[1] - 0.25).abs() < 1e-3, "{out:?}");
        assert_eq!(c.probe("out_r"), Some(1));
    }

    #[test]
    fn a_unit_s_parts_are_off_their_values_and_stay_so() {
        let n = Netlist::parse("R1 a 0 10k\nR2 a b 10k\nC1 b 0 1u\nC2 a 0 10n\nRx b 0 1k\n*@ exact Rx\n").unwrap();
        let value = |n: &Netlist, i: usize| match &n.elements[i] {
            Element::Resistor { ohms, .. } => *ohms,
            Element::Capacitor { farads, .. } => *farads,
            _ => 0.0,
        };
        let (a, b) = (n.toleranced(7), n.toleranced(8));
        assert_eq!(a, n.toleranced(7));
        assert_ne!(value(&a, 0), value(&b, 0));
        assert_ne!(value(&a, 0), value(&a, 1), "each part its own");
        assert_eq!(value(&a, 4), 1e3, "exact");
        for seed in 0..200 {
            let t = n.toleranced(seed);
            assert!((value(&t, 0) / 10e3 - 1.0).abs() <= 0.05 + 1e-12);
            assert!((0.8 - 1e-12..=1.5 + 1e-12).contains(&(value(&t, 2) / 1e-6)));
            assert!((value(&t, 3) / 10e-9 - 1.0).abs() <= 0.1 + 1e-12);
        }
        // Adding a part leaves the others where they were
        let more = Netlist::parse("R1 a 0 10k\nR0 a 0 1k\nR2 a b 10k\nC1 b 0 1u\nC2 a 0 10n\nRx b 0 1k\n").unwrap();
        assert_eq!(value(&more.toleranced(7), 0), value(&a, 0));
    }
}
