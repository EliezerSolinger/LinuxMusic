//! `FilterParams` (the original's 0..127 parameters, the maps to real values) and [`Filter`], the one the engines
//! hold: the category of the parameters (0 analog, 1 formant, 2 state variable) chooses the implementation
//! (`Filter::generate`).

use crate::analog_filter::AnalogFilter;
use crate::formant_filter::FormantFilter;
use crate::sv_filter::SvFilter;
use crate::{FF_MAX_FORMANTS, FF_MAX_SEQUENCE, FF_MAX_VOWELS, db_to_rap};

/// One formant of a vowel
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormantPar {
    pub freq: u8,
    pub amp: u8,
    pub q: u8,
}

/// The filter's parameters (`FilterParams`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilterParams {
    /// 0 analog, 1 formant, 2 state variable
    pub category: u8,
    /// Analog 0..8 (LP1, HP1, LP2, HP2, BP2, notch, peak, low shelf, high shelf); state variable 0..3 (LP, HP, BP, notch)
    pub ftype: u8,
    pub freq: u8,
    pub q: u8,
    /// Extra cascaded stages, 0..4
    pub stages: u8,
    pub freqtrack: u8,
    pub gain: u8,
    pub numformants: u8,
    pub formantslowness: u8,
    pub vowels: [[FormantPar; FF_MAX_FORMANTS]; FF_MAX_VOWELS],
    pub sequencesize: u8,
    pub sequence: [u8; FF_MAX_SEQUENCE],
    pub sequencestretch: u8,
    pub sequencereversed: bool,
    pub centerfreq: u8,
    pub octavesfreq: u8,
    pub vowelclearness: u8,
}

impl FilterParams {
    /// The original's constructor (`type`, `freq`, `q` defaults). The formants' frequencies were random in the
    /// original; here they are spread evenly and differently per vowel, so a default state is reproducible
    pub fn new(ftype: u8, freq: u8, q: u8) -> Self {
        let mut vowels = [[FormantPar { freq: 0, amp: 127, q: 64 }; FF_MAX_FORMANTS]; FF_MAX_VOWELS];
        for (j, v) in vowels.iter_mut().enumerate() {
            for (i, f) in v.iter_mut().enumerate() {
                f.freq = ((i * 29 + j * 17 + 11) % 128) as u8;
            }
        }
        let mut sequence = [0u8; FF_MAX_SEQUENCE];
        for (i, s) in sequence.iter_mut().enumerate() {
            *s = (i % FF_MAX_VOWELS) as u8;
        }
        Self {
            category: 0,
            ftype,
            freq,
            q,
            stages: 0,
            freqtrack: 64,
            gain: 64,
            numformants: 3,
            formantslowness: 64,
            vowels,
            sequencesize: 3,
            sequence,
            sequencestretch: 40,
            sequencereversed: false,
            centerfreq: 64,
            octavesfreq: 64,
            vowelclearness: 64,
        }
    }

    /// The cutoff as an offset in octaves from 1 kHz: -5..5 (`getfreq`)
    pub fn get_freq(&self) -> f32 {
        (self.freq as f32 / 64.0 - 1.0) * 5.0
    }

    /// 0.1..999.1 (`getq`)
    pub fn get_q(&self) -> f32 {
        libm::expf(libm::powf(self.q as f32 / 127.0, 2.0) * libm::logf(1000.0)) - 0.9
    }

    /// Octaves the cutoff moves per octave of the note, relative to 440 Hz (`getfreqtracking`)
    pub fn get_freq_tracking(&self, notefreq: f32) -> f32 {
        libm::logf(notefreq / 440.0) * (self.freqtrack as f32 - 64.0) / (64.0 * core::f32::consts::LN_2)
    }

    /// -30..30 dB (`getgain`)
    pub fn get_gain(&self) -> f32 {
        (self.gain as f32 / 64.0 - 1.0) * 30.0
    }

    /// Hz of a cutoff pitch in octaves from 1 kHz (`getrealfreq`)
    pub fn real_freq(freqpitch: f32) -> f32 {
        libm::powf(2.0, freqpitch + 9.965_784)
    }

    pub fn center_freq(&self) -> f32 {
        10_000.0 * libm::powf(10.0, -(1.0 - self.centerfreq as f32 / 127.0) * 2.0)
    }

    pub fn octaves_freq(&self) -> f32 {
        0.25 + 10.0 * self.octavesfreq as f32 / 127.0
    }

    /// The frequency at `x` in 0..1 of the formants' graph
    pub fn freq_x(&self, x: f32) -> f32 {
        let octf = libm::powf(2.0, self.octaves_freq());
        self.center_freq() / libm::sqrtf(octf) * libm::powf(octf, x.min(1.0))
    }

    pub fn formant_freq(&self, v: u8) -> f32 {
        self.freq_x(v as f32 / 127.0)
    }

    pub fn formant_amp(v: u8) -> f32 {
        libm::powf(0.1, (1.0 - v as f32 / 127.0) * 4.0)
    }

    pub fn formant_q(v: u8) -> f32 {
        libm::powf(25.0, (v as f32 - 32.0) / 64.0)
    }
}

impl Default for FilterParams {
    fn default() -> Self {
        Self::new(0, 64, 64)
    }
}

/// The filter an engine holds
#[derive(Debug)]
pub enum Filter {
    Analog(AnalogFilter),
    Sv(SvFilter),
    Formant(Box<FormantFilter>),
}

impl Filter {
    /// Builds the filter the parameters name (off the audio thread: the formant filter allocates)
    pub fn new(p: &FilterParams, sample_rate: f32) -> Self {
        match p.category {
            1 => Filter::Formant(Box::new(FormantFilter::new(p, sample_rate))),
            2 => {
                let mut f = SvFilter::new(p.ftype, 1000.0, p.get_q(), p.stages as usize, sample_rate);
                f.outgain = db_to_rap(p.get_gain());
                if f.outgain > 1.0 {
                    f.outgain = libm::sqrtf(f.outgain);
                }
                Filter::Sv(f)
            }
            _ => {
                let mut f = AnalogFilter::new(p.ftype, 1000.0, p.get_q(), p.stages as usize, sample_rate);
                if (6..=8).contains(&p.ftype) {
                    f.set_gain_db(p.get_gain());
                } else {
                    f.outgain = db_to_rap(p.get_gain());
                }
                Filter::Analog(f)
            }
        }
    }

    /// Frequency in Hz and Q (for the formant filter the frequency selects the position in the vowel sequence, as
    /// `setfreq_and_q` of the original does)
    pub fn set_freq_and_q(&mut self, freq: f32, q: f32) {
        match self {
            Filter::Analog(f) => f.set_freq_and_q(freq, q),
            Filter::Sv(f) => f.set_freq_and_q(freq, q),
            Filter::Formant(f) => f.set_freq_and_q(freq, q),
        }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        match self {
            Filter::Analog(f) => f.process(buf),
            Filter::Sv(f) => f.process(buf),
            Filter::Formant(f) => f.process(buf),
        }
    }

    /// Starts the filter over for a new note, with the parameters it was built from: no allocation
    pub fn restart(&mut self, p: &FilterParams, sample_rate: f32) {
        match self {
            Filter::Formant(f) => f.restart(),
            other => {
                // the analog and state-variable filters are plain values
                if let Filter::Analog(_) | Filter::Sv(_) = other {
                    *other = Filter::new(p, sample_rate);
                }
            }
        }
    }

    pub fn cleanup(&mut self) {
        match self {
            Filter::Analog(f) => f.cleanup(),
            Filter::Sv(f) => f.cleanup(),
            Filter::Formant(f) => f.cleanup(),
        }
    }
}

impl Clone for Filter {
    fn clone(&self) -> Self {
        match self {
            Filter::Analog(f) => Filter::Analog(f.clone()),
            Filter::Sv(f) => Filter::Sv(f.clone()),
            Filter::Formant(f) => Filter::Formant(f.clone()),
        }
    }

    /// Copies into the existing filter without allocating when both are of the same kind (the formant filter's
    /// buffers are reused)
    fn clone_from(&mut self, source: &Self) {
        match (&mut *self, source) {
            (Filter::Formant(a), Filter::Formant(b)) => a.clone_from(b),
            (a, b) => *a = b.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analog_filter::tests::measure;

    #[test]
    fn parameter_maps() {
        let p = FilterParams::new(2, 64, 64);
        assert_eq!(p.get_freq(), 0.0);
        assert!((FilterParams::real_freq(0.0) - 1000.0).abs() < 0.5);
        assert!((FilterParams::real_freq(1.0) - 2000.0).abs() < 1.0);
        let mut q = p;
        q.q = 0;
        assert!((q.get_q() - 0.1).abs() < 1e-5);
        q.q = 127;
        assert!((q.get_q() - 999.1).abs() < 0.1);
        assert_eq!(FilterParams { gain: 0, ..p }.get_gain(), -30.0);
        assert!((p.get_freq_tracking(880.0) - 0.0).abs() < 1e-6);
        let tr = FilterParams { freqtrack: 127, ..p };
        assert!((tr.get_freq_tracking(880.0) - 63.0 / 64.0).abs() < 1e-4);
        // formants: 1 kHz centre, 5.25 octaves wide; first at the low edge
        assert!((p.center_freq() - 1018.3).abs() < 1.0, "{}", p.center_freq());
        assert!((p.freq_x(0.5) - p.center_freq()).abs() < 1.0);
        assert!((FilterParams::formant_amp(127) - 1.0).abs() < 1e-6);
        assert!((FilterParams::formant_amp(0) - 1.0e-4).abs() < 1e-7);
        assert!((FilterParams::formant_q(32) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn dispatch_builds_each_category() {
        let sr = 48_000.0;
        let mut p = FilterParams::new(2, 64, 64);
        p.category = 0;
        let mut f = Filter::new(&p, sr);
        f.set_freq_and_q(1000.0, 0.7);
        assert!(matches!(f, Filter::Analog(_)));
        let g = measure(|b| f.process(b), sr, 100.0);
        assert!(g > 0.9);
        p.category = 2;
        p.ftype = 0;
        assert!(matches!(Filter::new(&p, sr), Filter::Sv(_)));
        p.category = 1;
        assert!(matches!(Filter::new(&p, sr), Filter::Formant(_)));
    }
}
