//! Calf's parameter descriptions (`metadata.cpp`, dumped once with Calf's own code into `assets/calf/params.tsv`, one
//! `P` line for each unit and one `R` line for each of its parameters, in Calf's order): the names, the flags, the
//! ranges and the choice lists, and Calf's own conversions between a value and its knob position
//! (`parameter_properties::from_01`, `to_01`, `to_string`, `get_char_count`, `get_increment`, `giface.cpp`).

use std::collections::HashMap;
use std::sync::LazyLock;

pub const PF_TYPEMASK: u32 = 0x000F;
pub const PF_FLOAT: u32 = 0;
pub const PF_INT: u32 = 1;
pub const PF_BOOL: u32 = 2;
pub const PF_ENUM: u32 = 3;
pub const PF_ENUM_MULTI: u32 = 4;
pub const PF_SCALEMASK: u32 = 0xF0;
pub const PF_SCALE_QUAD: u32 = 0x50;
pub const PF_SCALE_LOG: u32 = 0x20;
pub const PF_SCALE_GAIN: u32 = 0x30;
pub const PF_SCALE_PERC: u32 = 0x40;
pub const PF_SCALE_LOG_INF: u32 = 0x60;
pub const PF_CTLMASK: u32 = 0x000F00;
pub const PF_CTL_FADER: u32 = 0x000200;
pub const PF_CTL_COMBO: u32 = 0x000400;
pub const PF_PROP_OUTPUT: u32 = 0x200000;
pub const PF_UNITMASK: u32 = 0x0F00_0000;
pub const PF_UNIT_DB: u32 = 0x0100_0000;
pub const PF_UNIT_DBFS: u32 = 0x0E00_0000;
pub const PF_UNIT_HZ: u32 = 0x0300_0000;
pub const PF_UNIT_SEC: u32 = 0x0400_0000;
pub const PF_UNIT_MSEC: u32 = 0x0500_0000;
pub const PF_UNIT_CENTS: u32 = 0x0600_0000;
pub const PF_UNIT_SEMITONES: u32 = 0x0700_0000;
pub const PF_UNIT_BPM: u32 = 0x0800_0000;
pub const PF_UNIT_DEG: u32 = 0x0900_0000;
pub const PF_UNIT_NOTE: u32 = 0x0A00_0000;
pub const PF_UNIT_RPM: u32 = 0x0B00_0000;
pub const PF_UNIT_SAMPLES: u32 = 0x0C00_0000;
pub const PF_DIGITMASK: u32 = 0xE000_0000;
pub const PF_DIGIT_0: u32 = 0x2000_0000;
pub const PF_DIGIT_1: u32 = 0x4000_0000;
pub const PF_DIGIT_2: u32 = 0x6000_0000;
pub const PF_DIGIT_3: u32 = 0x8000_0000;

/// What Calf calls infinity for a parameter that has one
const FAKE_INFINITY: f32 = 65536.0 * 65536.0;

/// One parameter of a unit
#[derive(Clone, Debug)]
pub struct Param {
    /// The short name: the port's key (`level_in`)
    pub key: String,
    /// The human-readable name (what a `<label param=...>` shows)
    pub name: String,
    pub flags: u32,
    pub min: f32,
    pub max: f32,
    pub def: f32,
    pub step: f32,
    pub choices: Vec<String>,
}

/// One unit's description
#[derive(Clone, Debug)]
pub struct Unit {
    pub id: String,
    pub label: String,
    pub params: Vec<Param>,
}

impl Unit {
    pub fn param(&self, key: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.key == key)
    }

    /// The position of the output parameter `key` among the unit's outputs (meters, clip lights...) in Calf's order:
    /// the index of its value in the unit's live frame, by the convention of the ports (docs/calf-port-prompt.md)
    pub fn frame_index(&self, key: &str) -> Option<usize> {
        self.params.iter().filter(|p| p.is_output()).position(|p| p.key == key)
    }
}

static UNITS: LazyLock<HashMap<String, Unit>> = LazyLock::new(|| {
    let mut out: HashMap<String, Unit> = HashMap::new();
    let mut cur: Option<Unit> = None;
    for line in include_str!("../../../assets/calf/params.tsv").lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f.first().copied() {
            Some("P") if f.len() >= 4 => {
                if let Some(u) = cur.take() {
                    out.insert(u.id.clone(), u);
                }
                cur = Some(Unit { id: f[1].to_owned(), label: f[3].to_owned(), params: Vec::new() });
            }
            Some("R") if f.len() >= 10 => {
                let num = |i: usize| f[i].parse::<f32>().unwrap_or(0.0);
                let choices = if f[9].is_empty() { Vec::new() } else { f[9].split('|').map(str::to_owned).collect() };
                if let Some(u) = cur.as_mut() {
                    u.params.push(Param {
                        key: f[1].to_owned(),
                        name: f[2].to_owned(),
                        flags: f[3].parse().unwrap_or(0),
                        min: num(4),
                        max: num(5),
                        def: num(6),
                        step: num(7),
                        choices,
                    });
                }
            }
            _ => {}
        }
    }
    if let Some(u) = cur.take() {
        out.insert(u.id.clone(), u);
    }
    out
});

/// The description of the unit with this Calf id (`vintagedelay`), absent for an unknown one
pub fn unit(id: &str) -> Option<&'static Unit> {
    UNITS.get(id)
}

/// `%g` of C: six significant digits, the shortest form
pub fn fmt_g(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".into()
        } else if v > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }
    let exp = v.abs().log10().floor() as i32;
    // the exponent after rounding to six digits (9.999999 rounds to 10)
    let digits = 6 - 1;
    let rounded = format!("{:.*e}", digits as usize, v);
    let (m, e) = rounded.split_once('e').unwrap_or((&rounded, "0"));
    let e: i32 = e.parse().unwrap_or(exp);
    if !(-4..6).contains(&e) {
        let m = m.trim_end_matches('0').trim_end_matches('.');
        return format!("{m}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    let decimals = (digits - e).max(0) as usize;
    let s = format!("{v:.decimals$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s }
}

pub fn amp_to_db(v: f64) -> f64 {
    6.0 * v.ln() / 2f64.ln()
}

impl Param {
    pub fn is_output(&self) -> bool {
        self.flags & PF_PROP_OUTPUT != 0
    }

    pub fn is_choice(&self) -> bool {
        self.flags & PF_TYPEMASK == PF_ENUM && !self.choices.is_empty()
    }

    /// `from_01`: the value at knob position `v` (0 to 1)
    pub fn from_01(&self, v: f64) -> f64 {
        let (min, max) = (f64::from(self.min), f64::from(self.max));
        let v = v.clamp(0.0, 1.0);
        let mut value = match self.flags & PF_SCALEMASK {
            PF_SCALE_QUAD => min + (max - min) * v * v,
            PF_SCALE_LOG => min * (max / min).powf(v),
            PF_SCALE_GAIN => {
                if v < 0.00001 {
                    min
                } else {
                    let rmin = min.max(1.0 / 1024.0);
                    rmin * (max / rmin).powf(v)
                }
            }
            PF_SCALE_LOG_INF => {
                let step = f64::from(self.step);
                if v > (step - 1.0) / step {
                    f64::from(FAKE_INFINITY)
                } else {
                    min * (max / min).powf(v * step / (step - 1.0))
                }
            }
            _ => min + (max - min) * v,
        };
        if matches!(self.flags & PF_TYPEMASK, PF_INT | PF_BOOL | PF_ENUM | PF_ENUM_MULTI) {
            value = if value > 0.0 { (value + 0.5).trunc() } else { (value - 0.5).trunc() };
        }
        value
    }

    /// `to_01`: the knob position of `value`
    pub fn to_01(&self, value: f64) -> f64 {
        let (min, max) = (f64::from(self.min), f64::from(self.max));
        let u = match self.flags & PF_SCALEMASK {
            PF_SCALE_QUAD => ((value - min) / (max - min)).max(0.0).sqrt(),
            PF_SCALE_LOG => (value / min).ln() / (max / min).ln(),
            PF_SCALE_LOG_INF => {
                if value >= f64::from(FAKE_INFINITY) {
                    return 1.0;
                }
                let step = f64::from(self.step);
                (step - 1.0) * (value / min).ln() / (step * (max / min).ln())
            }
            PF_SCALE_GAIN => {
                if value < 1.0 / 1024.0 {
                    return 0.0;
                }
                let rmin = min.max(1.0 / 1024.0);
                (value / rmin).ln() / (max / rmin).ln()
            }
            _ => (value - min) / (max - min),
        };
        if u.is_nan() { 0.0 } else { u.clamp(0.0, 1.0) }
    }

    /// `get_increment`: the knob's step in its 0..1 travel
    pub fn increment(&self) -> f64 {
        let step = f64::from(self.step);
        if step > 1.0 {
            1.0 / (step - 1.0)
        } else if step > 0.0 && step < 1.0 {
            step
        } else if self.flags & PF_TYPEMASK != PF_FLOAT {
            1.0 / f64::from(self.max - self.min)
        } else {
            0.01
        }
    }

    /// `to_string`: the value as Calf's GUI shows it
    pub fn to_string(&self, value: f64) -> String {
        let flags = self.flags;
        if flags & PF_SCALEMASK == PF_SCALE_PERC {
            return format!("{:.2}%", 100.0 * value);
        }
        if flags & PF_SCALEMASK == PF_SCALE_GAIN {
            let unit = if flags & PF_UNITMASK == PF_UNIT_DBFS { "dBFS" } else { "dB" };
            if value < 1.0 / 1024.0 {
                return format!("-inf {unit}");
            }
            return format!("{:.1} {unit}", amp_to_db(value));
        }
        let mut buf = match flags & PF_TYPEMASK {
            PF_INT | PF_BOOL | PF_ENUM | PF_ENUM_MULTI => fmt_g(value.trunc()),
            PF_FLOAT => {
                let v = (value * 1000.0).round() / 1000.0;
                match flags & PF_DIGITMASK {
                    PF_DIGIT_0 => format!("{v:.0}"),
                    PF_DIGIT_1 => format!("{v:.1}"),
                    PF_DIGIT_2 => format!("{v:.2}"),
                    PF_DIGIT_3 => format!("{v:.3}"),
                    _ => fmt_g(v),
                }
            }
            _ => fmt_g(value),
        };
        if flags & PF_SCALEMASK == PF_SCALE_LOG_INF && value >= f64::from(FAKE_INFINITY) {
            buf = "\u{221e}".to_owned();
        }
        let unit = match flags & PF_UNITMASK {
            PF_UNIT_DB => " dB",
            PF_UNIT_DBFS => " dBFS",
            PF_UNIT_HZ => " Hz",
            PF_UNIT_SEC => " s",
            PF_UNIT_MSEC => " ms",
            PF_UNIT_CENTS => " ct",
            PF_UNIT_SEMITONES => "#",
            PF_UNIT_BPM => " bpm",
            PF_UNIT_RPM => " rpm",
            PF_UNIT_DEG => " deg",
            PF_UNIT_SAMPLES => " smpl",
            PF_UNIT_NOTE => {
                const NOTES: [&str; 12] = ["C ", "C#", "D ", "D#", "E ", "F ", "F#", "G ", "G#", "A ", "A#", "B "];
                let n = value as i32;
                if !(0..=127).contains(&n) {
                    return "---".to_owned();
                }
                return format!("{}{}", NOTES[(n % 12) as usize], n / 12 - 2);
            }
            _ => "",
        };
        format!("{buf}{unit}")
    }

    /// `get_char_count`: the width in characters a value display reserves
    pub fn char_count(&self) -> usize {
        if self.flags & PF_SCALEMASK == PF_SCALE_PERC {
            return 6;
        }
        if self.flags & PF_SCALEMASK == PF_SCALE_GAIN {
            let a = format!("{:.0} dB", 6.0 * f64::from(self.min).ln() / 2f64.ln()).len();
            let b = format!("{:.0} dB", 6.0 * f64::from(self.max).ln() / 2f64.ln()).len();
            return a.max(b) + 2;
        }
        let (min, max) = (f64::from(self.min), f64::from(self.max));
        let len = |v: f64| self.to_string(v).chars().count();
        len(min).max(len(max)).max(len(min + (max - min) / 3.0)).max(3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_description_has_every_unit_and_converts_like_calf() {
        let vd = unit("vintagedelay").expect("vintage delay");
        let lin = vd.param("level_in").unwrap();
        // the gain scale: the middle of the knob is 0 dB (1/64 to 64)
        assert!((lin.from_01(0.5) - 1.0).abs() < 1e-6);
        assert!((lin.to_01(1.0) - 0.5).abs() < 1e-9);
        assert_eq!(lin.to_string(1.0), "0.0 dB");
        assert_eq!(lin.char_count(), 8);
        assert_eq!(vd.param("feedback").unwrap().to_string(0.5), "50.00%");
        assert_eq!(vd.param("subdiv").unwrap().to_string(4.0), "4");
        assert_eq!(vd.param("mix_mode").unwrap().choices.len(), 4);
        // the meters are outputs, in Calf's order: the index into the live frame
        assert_eq!(vd.frame_index("meter_inL"), Some(0));
        assert_eq!(vd.frame_index("clip_outR"), Some(7));
        assert_eq!(fmt_g(0.1), "0.1");
        assert_eq!(fmt_g(1234567.0), "1.23457e+06");
        assert!(unit("transientdesigner").is_some());
    }
}
