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
//! X1 p g k 12AX7                a tube of the library: triodes take plate, grid, cathode; pentodes plate, screen,
//!                               grid, cathode
//! XT1 a b CORE LM=2.3 PHIS=0.05 a transformer core's saturation: across the winding whose inductance is LM, the
//!                               magnetizing current's excess phi^3 / (PHIS^2 LM) of the flux (the winding's
//!                               coupled inductor carries the linear phi / LM)
//! *@ output out o 0             what the circuit gives: the voltage from o to 0
//! *@ variable R7                a resistor set at each sample (a photocell): a port of the solver
//! ```
//!
//! Values take SPICE's suffixes (f p n u m k meg g t; `M` is milli, as in SPICE). Other dot lines (`.tran`,
//! `.options`, `.end`, ...) are ignored, so that a whole deck parses.

use super::devices::{PENTODES, Pentode, TRIODES};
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
    Triode {
        name: String,
        plate: Node,
        grid: Node,
        cathode: Node,
        tube: Triode,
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
        let mut models = Models { diodes: Vec::new() };
        for (number, line) in &lines {
            let lower = line.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix(".model") {
                let rest = rest.replace(['(', ')', ','], " ");
                let mut words = rest.split_whitespace();
                let name = words.next().unwrap_or_default().to_string();
                let kind = words.next().unwrap_or_default();
                if kind != "d" {
                    continue;
                }
                let mut saturation = 1e-14;
                let mut emission = 1.0;
                for word in words {
                    let Some((key, v)) = word.split_once('=') else { continue };
                    let v = value(v).ok_or_else(|| ParseError { line: *number, message: format!("bad value {v}") })?;
                    match key {
                        "is" => saturation = v,
                        "n" => emission = v,
                        _ => {}
                    }
                }
                models.diodes.push((name, saturation, emission));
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
                        if nodes.len() != 3 {
                            return Err(error(format!("{model} takes plate, grid and cathode")));
                        }
                        netlist.elements.push(Element::Triode {
                            name,
                            plate: nodes[0],
                            grid: nodes[1],
                            cathode: nodes[2],
                            tube,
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
}
