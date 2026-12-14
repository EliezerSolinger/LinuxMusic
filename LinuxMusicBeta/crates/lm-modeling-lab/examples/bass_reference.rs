#![allow(clippy::print_stdout, clippy::print_stderr)]
//! Reference measurements of the electric bass from the IDMT-SMT-Bass dataset (Abesser, Fraunhofer IDMT, v1.1).
//!
//! Reads the single-note WAVs of the plucking-style folders (PS/FS, PS/PK, PS/MU, PS/SP, PS/ST), measures per file:
//! f0 and its offset from equal temperament, inharmonicity B (f_n = n f0 sqrt(1 + B n^2)), the initial amplitudes
//! of the partials (sustain model extrapolated to the onset), the plucking position (comb fit of
//! |sin(n pi beta)| on the amplitudes), T60 per partial (with the drop check), the attack rise and transient length.
//! Aggregates per instrument x string x technique (median and quartiles), per string x fret and per technique.
//!
//! Writes `crates/lm-modeling-lab/data/idmt_bass_measurements.json` and `docs/baixo-lm-reference-measurements.md`.
//! Dataset root: env `LM_IDMT_BASS` (default: the extracted PS folder under refs/datasets, git-ignored).
//! Run: `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl cargo run -p lm-modeling-lab --example bass_reference --release`

use lm_modeling_lab::analysis::inharm::{InharmOptions, estimate_f0_yin, estimate_inharmonicity};
use lm_modeling_lab::analysis::t60::partial_t60;
use lm_modeling_lab::analysis::transient::{detect_onset, extract_transient, fit_sustain};
use lm_modeling_lab::analysis::wav::read_wav;
use std::f64::consts::{LN_10, PI};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const STRINGS: [&str; 4] = ["E1", "A1", "D2", "G2"];
/// Equal-tempered open strings, standard 4-string tuning.
const OPEN_HZ: [f64; 4] = [41.2034, 55.0, 73.4162, 97.9989];
const INSTRUMENTS: [&str; 3] = ["Fame Baphomet NTB 4", "Warwick 4", "Yamaha BB604 Jazz Bass 4"];
const TECHNIQUES: [(&str, &str); 5] = [
    ("FS", "finger-style"),
    ("PK", "picked"),
    ("MU", "muted"),
    ("SP", "slap-pluck"),
    ("ST", "slap-thumb"),
];
const T60_ORDERS: [usize; 7] = [1, 2, 3, 5, 10, 15, 20];
const MAX_ORDER: usize = 20;
const FRETS: usize = 13;

#[derive(Clone, Debug)]
struct Job {
    path: PathBuf,
    k: usize,
    s: usize,
    fret: usize,
    t: usize,
}

#[derive(Clone, Debug)]
struct Rec {
    k: usize,
    s: usize,
    fret: usize,
    t: usize,
    /// Measured f0 against the equal-tempered fretted note, in cents.
    cents: f64,
    b: f64,
    b_sigma: f64,
    /// Plucking position (fraction of the vibrating length) and its fit residual (dB) and spectral tilt.
    beta: Option<f64>,
    pluck_db: f64,
    tilt: f64,
    rise_ms: f64,
    trans_ms: Option<f64>,
    /// T60 per order in `T60_ORDERS` (seconds, double decay flag), only where the drop was at least 10 dB.
    t60: [Option<(f64, bool)>; 7],
}

fn job_path_meta(path: &Path) -> Option<(usize, usize, usize, usize)> {
    // BS_[k]_EQ_[m]_[PS]_[ES]_[string]_[fret].wav
    let stem = path.file_stem()?.to_str()?;
    let p: Vec<&str> = stem.split('_').collect();
    if p.len() != 8 || p[0] != "BS" {
        return None;
    }
    let k = p[1].parse::<usize>().ok()?.checked_sub(1)?;
    let t = TECHNIQUES.iter().position(|(c, _)| *c == p[4])?;
    let s = p[6].parse::<usize>().ok()?.checked_sub(1)?;
    let fret = p[7].parse::<usize>().ok()?;
    if k >= 3 || s >= 4 || fret >= FRETS {
        return None;
    }
    Some((k, s, fret, t))
}

/// Least squares of `ln A_n = c + tilt ln n + ln|sin(n pi beta)|` over beta; returns (beta, rms dB, tilt).
fn pluck_fit(amps: &[(usize, f64)]) -> Option<(f64, f64, f64)> {
    let pts: Vec<(f64, f64)> = amps.iter().filter(|&&(_, a)| a > 0.0).map(|&(n, a)| (n as f64, a.ln())).collect();
    if pts.len() < 5 {
        return None;
    }
    let mut best: Option<(f64, f64, f64)> = None;
    for i in 1..=200 {
        let beta = 0.0025 * i as f64;
        // partials near a notch carry no information about the position: left out
        let rows: Vec<(f64, f64)> = pts
            .iter()
            .filter_map(|&(n, la)| {
                let s = (n * PI * beta).sin().abs();
                (s >= 0.1).then(|| (n.ln(), la - s.ln()))
            })
            .collect();
        if rows.len() < 5 {
            continue;
        }
        let m = rows.len() as f64;
        let sx: f64 = rows.iter().map(|r| r.0).sum();
        let sy: f64 = rows.iter().map(|r| r.1).sum();
        let sxx: f64 = rows.iter().map(|r| r.0 * r.0).sum();
        let sxy: f64 = rows.iter().map(|r| r.0 * r.1).sum();
        let den = m * sxx - sx * sx;
        if den.abs() < 1e-12 {
            continue;
        }
        let tilt = (m * sxy - sx * sy) / den;
        let c = (sy - tilt * sx) / m;
        let rss: f64 = rows.iter().map(|&(x, y)| (y - c - tilt * x).powi(2)).sum();
        let db = 20.0 / LN_10 * (rss / m).sqrt();
        if best.is_none_or(|b| db < b.1) {
            best = Some((beta, db, tilt));
        }
    }
    best
}

/// Time (ms from the onset) at which the residual transient envelope first falls 20 dB under its maximum.
fn transient_ms(resid: &[f64], rate: f64) -> Option<f64> {
    let win = ((0.002 * rate) as usize).max(8);
    let hop = (win / 2).max(1);
    if resid.len() < 4 * win {
        return None;
    }
    let env: Vec<f64> = (0..(resid.len() - win) / hop)
        .map(|i| {
            let s = &resid[i * hop..i * hop + win];
            (s.iter().map(|v| v * v).sum::<f64>() / win as f64).sqrt()
        })
        .collect();
    let (p, &mx) = env.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    if mx <= 0.0 {
        return None;
    }
    let q = (p..env.len()).find(|&i| env[i] < 0.1 * mx)?;
    Some((q * hop + win / 2) as f64 / rate * 1000.0)
}

fn analyse(job: &Job) -> Option<Rec> {
    let w = read_wav(&job.path).ok()?;
    let rate = w.rate;
    let x = w.mono();
    let (onset, peak) = detect_onset(&x, rate, 0.02)?;
    let nominal = OPEN_HZ[job.s] * 2f64.powf(job.fret as f64 / 12.0);
    let skip = (0.1 * rate) as usize;
    let tail = &x[peak..];
    if tail.len() < skip + 8192 {
        return None;
    }
    // YIN guides the search only when it lands near the nominal note (no octave errors)
    let guess = match estimate_f0_yin(tail, rate, 30.0, 400.0) {
        Some(f) if (f / nominal - 1.0).abs() < 0.03 => f,
        _ => nominal,
    };
    let fit = estimate_inharmonicity(&tail[skip..], rate, guess, InharmOptions::default())?;
    let cents = 1200.0 * (fit.f0 / nominal).log2();

    // per-partial T60 on the sustain part; the sustain model supplies the initial amplitudes
    let from = onset + skip;
    let to = ((onset as f64 + 3.0 * rate) as usize).min(x.len());
    let mut t60 = [None; 7];
    let (mut freqs, mut sigmas, mut orders) = (Vec::new(), Vec::new(), Vec::new());
    for &(n, f, _) in &fit.partials {
        if n > MAX_ORDER {
            continue;
        }
        let res = (0.4 * fit.f0).clamp(3.0, 20.0);
        let Some(r) = partial_t60(&x[from.min(x.len() - 1)..], rate, f, res) else { continue };
        if !(r.t60.is_finite() && r.t60 > 0.0) {
            continue;
        }
        if let Some(j) = T60_ORDERS.iter().position(|&m| m == n) {
            if r.drop_db >= 10.0 {
                t60[j] = Some((r.t60, r.double.is_some()));
            }
        }
        freqs.push(f);
        sigmas.push(3.0 * LN_10 / r.t60);
        orders.push(n);
    }
    let model = fit_sustain(&x, rate, &freqs, &sigmas, from, to)?;
    let t_on = onset as f64 / rate;
    let amps: Vec<(usize, f64)> = model
        .partials
        .iter()
        .zip(&orders)
        .map(|(p, &n)| (n, p.a.hypot(p.b) * (-p.sigma * t_on).exp()))
        .collect();
    let (beta, pluck_db, tilt) = match pluck_fit(&amps) {
        Some((b, d, t)) => (Some(b), d, t),
        None => (None, f64::NAN, f64::NAN),
    };
    let resid = extract_transient(&x, &model, onset, (0.5 * rate) as usize);
    Some(Rec {
        k: job.k,
        s: job.s,
        fret: job.fret,
        t: job.t,
        cents,
        b: fit.b,
        b_sigma: fit.b_sigma,
        beta,
        pluck_db,
        tilt,
        rise_ms: (peak as f64 - onset as f64) / rate * 1000.0,
        trans_ms: transient_ms(&resid, rate),
        t60,
    })
}

#[derive(Clone, Copy, Debug)]
struct Q {
    n: usize,
    med: f64,
    p25: f64,
    p75: f64,
}

fn quant(v: &[f64]) -> Option<Q> {
    if v.is_empty() {
        return None;
    }
    let mut s: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if s.is_empty() {
        return None;
    }
    s.sort_by(f64::total_cmp);
    let at = |p: f64| s[((s.len() - 1) as f64 * p).round() as usize];
    Some(Q { n: s.len(), med: at(0.5), p25: at(0.25), p75: at(0.75) })
}

#[derive(Default, Debug)]
struct Group {
    n: usize,
    tuning: Option<Q>,
    cents: Option<Q>,
    b: Option<Q>,
    beta: Option<Q>,
    tilt: Option<Q>,
    pluck_db: Option<Q>,
    rise: Option<Q>,
    trans: Option<Q>,
    t60: Vec<Option<Q>>,
    double_frac: Vec<Option<f64>>,
    /// Slope of ln T60 against ln(order), over the per-order medians.
    slope: Option<f64>,
}

fn group(recs: &[&Rec]) -> Group {
    let col = |f: &dyn Fn(&Rec) -> Option<f64>| -> Vec<f64> { recs.iter().filter_map(|r| f(r)).collect() };
    let t60: Vec<Option<Q>> = (0..T60_ORDERS.len())
        .map(|j| quant(&col(&|r: &Rec| r.t60[j].map(|v| v.0))))
        .collect();
    let double_frac = (0..T60_ORDERS.len())
        .map(|j| {
            let all: Vec<bool> = recs.iter().filter_map(|r| r.t60[j].map(|v| v.1)).collect();
            (!all.is_empty()).then(|| all.iter().filter(|&&d| d).count() as f64 / all.len() as f64)
        })
        .collect();
    let pts: Vec<(f64, f64)> = t60
        .iter()
        .enumerate()
        .filter_map(|(j, q)| q.map(|q| ((T60_ORDERS[j] as f64).ln(), q.med.ln())))
        .collect();
    let slope = (pts.len() >= 3).then(|| {
        let m = pts.len() as f64;
        let sx: f64 = pts.iter().map(|p| p.0).sum();
        let sy: f64 = pts.iter().map(|p| p.1).sum();
        let sxx: f64 = pts.iter().map(|p| p.0 * p.0).sum();
        let sxy: f64 = pts.iter().map(|p| p.0 * p.1).sum();
        (m * sxy - sx * sy) / (m * sxx - sx * sx)
    });
    let fret0: Vec<f64> = recs.iter().filter(|r| r.fret == 0).map(|r| r.cents).collect();
    Group {
        n: recs.len(),
        tuning: quant(&fret0),
        cents: quant(&col(&|r| Some(r.cents))),
        b: quant(&col(&|r| Some(r.b))),
        beta: quant(&col(&|r| r.beta)),
        tilt: quant(&col(&|r| r.beta.map(|_| r.tilt))),
        pluck_db: quant(&col(&|r| r.beta.map(|_| r.pluck_db))),
        rise: quant(&col(&|r| Some(r.rise_ms))),
        trans: quant(&col(&|r| r.trans_ms)),
        t60,
        double_frac,
        slope,
    }
}

fn fq(q: Option<Q>, digits: usize) -> String {
    match q {
        Some(q) => format!("{:.*} [{:.*}, {:.*}]", digits, q.med, digits, q.p25, digits, q.p75),
        None => "-".into(),
    }
}

fn fb(q: Option<Q>) -> String {
    match q {
        Some(q) => format!("{:.2e} [{:.2e}, {:.2e}]", q.med, q.p25, q.p75),
        None => "-".into(),
    }
}

fn fmed(q: Option<Q>, digits: usize) -> String {
    q.map_or("-".into(), |q| format!("{:.*}", digits, q.med))
}

fn jq(q: Option<Q>) -> String {
    match q {
        Some(q) => format!("{{\"n\": {}, \"median\": {:e}, \"p25\": {:e}, \"p75\": {:e}}}", q.n, q.med, q.p25, q.p75),
        None => "null".into(),
    }
}

fn jopt(v: Option<f64>) -> String {
    v.map_or("null".into(), |v| format!("{v:e}"))
}

fn jgroup(g: &Group) -> String {
    let t60: Vec<String> = T60_ORDERS
        .iter()
        .enumerate()
        .map(|(j, n)| format!("{{\"order\": {n}, \"t60\": {}, \"double_decay_fraction\": {}}}", jq(g.t60[j]), jopt(g.double_frac[j])))
        .collect();
    format!(
        "\"n_files\": {}, \"tuning_cents_fret0\": {}, \"intonation_cents\": {}, \"B\": {}, \"pluck_beta\": {}, \"pluck_fit_db\": {}, \"spectral_tilt\": {}, \"rise_ms\": {}, \"transient_ms\": {}, \"t60_slope_vs_ln_order\": {}, \"t60_by_order\": [{}]",
        g.n,
        jq(g.tuning),
        jq(g.cents),
        jq(g.b),
        jq(g.beta),
        jq(g.pluck_db),
        jq(g.tilt),
        jq(g.rise),
        jq(g.trans),
        jopt(g.slope),
        t60.join(", ")
    )
}

const METHOD: &str = "\
## 6. Method

- **Files and grouping.** Only the plucking-style folders PS/FS, PS/PK, PS/MU, PS/SP and PS/ST are used (the expression-style subclasses are not). Each file is one note: instrument k, pickup m, string, fret. The three pickup settings are pooled (13 frets x 3 pickups = 39 notes per instrument x string x technique). Expression styles are not in the table.
- **Onset and sustain.** Onset: 20 ms RMS envelope first reaching 2 % of its maximum, refined to the first sample above 10 % of the local peak (`detect_onset`). The sustain starts 100 ms after the envelope peak.
- **f0 and tuning.** YIN (30-400 Hz) guides the search only when it lands within 3 % of the equal-tempered note; otherwise the nominal frequency is the guess. The partial search (`estimate_inharmonicity`, up to 40 partials) refines f0. Tuning offset = cents of the fitted f0 against the equal-tempered note of the same string and fret (open strings: fret 0, E1 41.2034 Hz, A1 55.0 Hz, D2 73.4162 Hz, G2 97.9989 Hz).
- **Inharmonicity B.** Law f_n = n f0 sqrt(1 + B n^2) fitted by weighted regression on the accepted partials (`estimate_inharmonicity`). Reported: median and quartiles over the notes of each group.
- **Initial partial amplitudes and plucking position.** Each partial up to order 20 is modelled as an exponentially decaying sinusoid (frequency from the partial search, decay from its own T60) fitted jointly by least squares on the sustain (`fit_sustain`) and extrapolated back to the onset. The initial amplitude A_n is the model value at the onset. For an ideal string plucked at fraction beta of its length, A_n is proportional to |sin(n pi beta)| / n^2 (a comb with notches at n = 1/beta, 2/beta, ...). The fit grid is beta in [0.0025, 0.5], with ln A_n = c + tilt ln n + ln|sin(n pi beta)|, c and tilt free; partials within 0.1 of a notch are left out. beta is therefore an *effective* position: pickup, body and the non-ideal (finger, pick, slap) excitation shape are all folded into the tilt and the residual, so read beta together with `pluck_fit_db`. beta and 1 - beta are indistinguishable (the bridge and nut sides give the same comb).
- **T60 per partial.** `partial_t60` on the sustain (weighted log-linear fit of the envelope of each partial, double-exponential check by AIC). Kept only where the envelope falls at least 10 dB over the fit segment. `double_decay_fraction` is the share of notes where the double decay is preferred. The log-log slope of T60 against the partial order summarises how the loss grows with frequency: the loss-filter target.
- **Attack (old columns).** `rise_ms`: envelope peak minus onset of a 20 ms RMS envelope; it is not comparable with any render measured another way, the attack of record is section 9 (one estimator, `analysis::attack`, for recordings and renders). `transient_ms`: the sustain model is subtracted from the note (`extract_transient`, 0.5 s) and the time from the onset until the residual envelope (2 ms RMS) falls 20 dB under its own maximum. This depends on the sustain model being good in the attack, so treat it as an upper-level indicator.
- **Muted technique.** Its faster decay appears directly in the T60 columns for MU (compare the same instrument and string with FS).
- **Aggregation.** Median with the 25th and 75th percentiles; `n` is the count of notes that gave a value (T60 counts are smaller: partials with a drop under 10 dB are dropped).
- **Analysis code.** Uses only `lm-modeling-lab::analysis` (wav, inharm, t60, transient). Nothing from the audio is stored: the JSON and the tables are aggregates.
";

const LICENCE: &str = "\
## 7. Dataset, attribution and licence

- **Dataset.** IDMT-SMT-Bass, version 1.1 (May 2011), Jakob Abesser, Fraunhofer IDMT (contact datasets@idmt.fraunhofer.de). Single-note recordings, 44.1 kHz, 24-bit, mono. Acknowledgements in the dataset's own description: Michael Stein and Ralf Hess for the instruments; GlobalMusic2One (BMBF) and Songs2See funding. Related papers: Abesser, Lukashevich, Schuller, ICASSP 2010 (plucking and expression styles); Abesser, Dittmar, Schuller, AES Semantic Audio 2011 (frequency modulation techniques).
- **Licence: conflicting statements.** The description PDF shipped in the archive (IDMT-SMT-Bass-Description.pdf) says the dataset is provided for evaluation purposes under **CC BY-SA 4.0**. The earlier research note `docs/instrument-datasets.md` records **CC BY-NC-ND 4.0** as verified from the Zenodo record (7188892). The two must be resolved before any redistribution. Until then the stricter reading (NC-ND: no commercial use, no derivatives) is the one to respect. This document contains only aggregated numbers (medians and quartiles), no audio and no per-file data, and is used for private fitting and comparison.
- **Attribution.** Abesser, J. (2011). IDMT-SMT-Bass, v1.1. Fraunhofer IDMT.
";

const LIMITS: &str = "\
## 8. Limits

- Single recordings through the instruments' pickups (direct feel, no microphone stated), so pickup and preamp colouration is inside every measured value. The three pickup settings are pooled.
- Plucking position from amplitudes is an effective value (see method); it is a tuning target for the comb, not a physical measurement of the contact point.
- Bass tuning is taken from the equal-tempered reference; the recordings may carry their own offset (the tuning column shows it).
- Sustain model and transient are approximations; the transient length is an indicator.
";

fn main() {
    let root = std::env::var("LM_IDMT_BASS").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from("/Users/castrot1/Desktop/LinuxMusic/refs/datasets/IDMT-SMT-Bass/extracted")
    });
    let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let json_path = crate_dir.join("data/idmt_bass_measurements.json");
    let doc_path = crate_dir.join("../../docs/baixo-lm-reference-measurements.md");

    let mut jobs = Vec::new();
    for (t, (code, _)) in TECHNIQUES.iter().enumerate() {
        let dir = root.join("PS").join(code);
        let Ok(rd) = std::fs::read_dir(&dir) else {
            eprintln!("missing folder {}", dir.display());
            continue;
        };
        for e in rd.flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "wav") {
                continue;
            }
            if let Some((k, s, fret, tt)) = job_path_meta(&path) {
                if tt == t {
                    jobs.push(Job { path, k, s, fret, t });
                }
            }
        }
    }
    jobs.sort_by(|a, b| a.path.cmp(&b.path));
    eprintln!("{} files", jobs.len());

    let nthreads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let chunk = jobs.len().div_ceil(nthreads).max(1);
    let results: Vec<Option<Rec>> = std::thread::scope(|sc| {
        let handles: Vec<_> = jobs
            .chunks(chunk)
            .map(|c| sc.spawn(move || c.iter().map(analyse).collect::<Vec<_>>()))
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("worker panicked")).collect()
    });
    let recs: Vec<Rec> = results.into_iter().flatten().collect();
    let failed = jobs.len() - recs.len();
    eprintln!("{} analysed, {} failed", recs.len(), failed);

    let all: Vec<&Rec> = recs.iter().collect();
    let cell = |k: usize, s: usize, t: usize| -> Group {
        group(&recs.iter().filter(|r| r.k == k && r.s == s && r.t == t).collect::<Vec<_>>())
    };
    let by_tech = |t: usize| -> Group { group(&all.iter().copied().filter(|r| r.t == t).collect::<Vec<_>>()) };
    let by_string = |s: usize| -> Group { group(&all.iter().copied().filter(|r| r.s == s).collect::<Vec<_>>()) };
    let by_sf = |s: usize, f: usize| -> Group {
        group(&all.iter().copied().filter(|r| r.s == s && r.fret == f).collect::<Vec<_>>())
    };
    let by_string_tech = |s: usize, t: usize| -> Group {
        group(&all.iter().copied().filter(|r| r.s == s && r.t == t).collect::<Vec<_>>())
    };

    // ---- JSON (aggregates only) ----
    let mut j = String::new();
    let _ = writeln!(j, "{{");
    let _ = writeln!(j, "  \"source\": \"IDMT-SMT-Bass v1.1 (Abesser, Fraunhofer IDMT, 2011)\",");
    let _ = writeln!(j, "  \"generated_by\": \"crates/lm-modeling-lab/examples/bass_reference.rs\",");
    let _ = writeln!(j, "  \"files_analysed\": {}, \"files_failed\": {},", recs.len(), failed);
    let _ = writeln!(j, "  \"instruments\": [{}],", INSTRUMENTS.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", "));
    let _ = writeln!(j, "  \"strings\": [\"E1\", \"A1\", \"D2\", \"G2\"],");
    let _ = writeln!(j, "  \"open_string_hz\": [41.2034, 55.0, 73.4162, 97.9989],");
    let _ = writeln!(j, "  \"techniques\": [{}],", TECHNIQUES.iter().map(|(c, n)| format!("{{\"code\": \"{c}\", \"name\": \"{n}\"}}")).collect::<Vec<_>>().join(", "));
    let _ = writeln!(j, "  \"t60_orders\": {:?},", T60_ORDERS);
    let _ = writeln!(j, "  \"cells\": [");
    let mut cell_items = Vec::new();
    for k in 0..3 {
        for s in 0..4 {
            for t in 0..5 {
                cell_items.push(format!(
                    "    {{\"instrument\": {k}, \"string\": \"{}\", \"technique\": \"{}\", {}}}",
                    STRINGS[s],
                    TECHNIQUES[t].0,
                    jgroup(&cell(k, s, t))
                ));
            }
        }
    }
    let _ = writeln!(j, "{}", cell_items.join(",\n"));
    let _ = writeln!(j, "  ],");
    let _ = writeln!(j, "  \"by_technique\": [");
    let _ = writeln!(
        j,
        "{}",
        (0..5)
            .map(|t| format!("    {{\"technique\": \"{}\", {}}}", TECHNIQUES[t].0, jgroup(&by_tech(t))))
            .collect::<Vec<_>>()
            .join(",\n")
    );
    let _ = writeln!(j, "  ],");
    let _ = writeln!(j, "  \"by_string\": [");
    let _ = writeln!(
        j,
        "{}",
        (0..4)
            .map(|s| format!("    {{\"string\": \"{}\", {}}}", STRINGS[s], jgroup(&by_string(s))))
            .collect::<Vec<_>>()
            .join(",\n")
    );
    let _ = writeln!(j, "  ],");
    let _ = writeln!(j, "  \"B_by_string_technique\": [");
    let mut bst = Vec::new();
    for s in 0..4 {
        for t in 0..5 {
            bst.push(format!(
                "    {{\"string\": \"{}\", \"technique\": \"{}\", \"B\": {}}}",
                STRINGS[s],
                TECHNIQUES[t].0,
                jq(by_string_tech(s, t).b)
            ));
        }
    }
    let _ = writeln!(j, "{}", bst.join(",\n"));
    let _ = writeln!(j, "  ],");
    let _ = writeln!(j, "  \"string_fret_pooled\": [");
    let mut sf = Vec::new();
    for s in 0..4 {
        for f in 0..FRETS {
            let g = by_sf(s, f);
            sf.push(format!(
                "    {{\"string\": \"{}\", \"fret\": {f}, \"n\": {}, \"B\": {}, \"intonation_cents\": {}}}",
                STRINGS[s],
                g.n,
                jq(g.b),
                jq(g.cents)
            ));
        }
    }
    let _ = writeln!(j, "{}", sf.join(",\n"));
    let _ = writeln!(j, "  ]");
    let _ = writeln!(j, "}}");
    if let Some(dir) = json_path.parent() {
        std::fs::create_dir_all(dir).expect("data dir");
    }
    std::fs::write(&json_path, &j).expect("write json");

    // ---- Markdown ----
    let mut m = String::new();
    let _ = writeln!(m, "# Electric bass: reference measurements from IDMT-SMT-Bass\n");
    let _ = writeln!(
        m,
        "Measured with `crates/lm-modeling-lab/examples/bass_reference.rs` on {} single-note recordings (failed or unusable: {}). Machine-readable copy: `crates/lm-modeling-lab/data/idmt_bass_measurements.json`. Values are median [25th, 75th percentile] over the notes of each group. Date: 2026-12-11.\n",
        recs.len(),
        failed
    );
    let _ = writeln!(m, "## 1. Dataset content\n");
    let _ = writeln!(m, "| Code | Technique | Notes |");
    let _ = writeln!(m, "|---|---|---|");
    for t in 0..5 {
        let _ = writeln!(m, "| {} | {} | {} |", TECHNIQUES[t].0, TECHNIQUES[t].1, by_tech(t).n);
    }
    let _ = writeln!(
        m,
        "\nThree 4-string basses (k = 1 Fame Baphomet NTB 4, 2 Warwick 4, 3 Yamaha BB604 Jazz Bass 4), three pickup settings each (neck, neck+bridge, bridge), strings E1 A1 D2 G2, frets 0 to 12. Expression-style folders (vibrato, bending, harmonics, dead notes, slides) were not analysed here.\n"
    );

    let _ = writeln!(m, "## 2. Headline numbers\n");
    let _ = writeln!(m, "### Inharmonicity B per string (all instruments, pooled)\n");
    let _ = writeln!(m, "| String | B median [IQR] | notes |");
    let _ = writeln!(m, "|---|---|---|");
    for s in 0..4 {
        let g = by_string(s);
        let _ = writeln!(m, "| {} | {} | {} |", STRINGS[s], fb(g.b), g.n);
    }
    let _ = writeln!(m, "\n### T60 by partial, per technique (pooled over instruments and strings)\n");
    let _ = writeln!(m, "| Technique | T60 partial 1 (s) | partial 5 | partial 10 | partial 20 | pluck beta | transient (ms) |");
    let _ = writeln!(m, "|---|---|---|---|---|---|---|");
    for t in 0..5 {
        let g = by_tech(t);
        let at = |n: usize| -> String {
            let j = T60_ORDERS.iter().position(|&o| o == n).expect("order");
            fmed(g.t60[j], 2)
        };
        let _ = writeln!(
            m,
            "| {} | {} | {} | {} | {} | {} | {} |",
            TECHNIQUES[t].0,
            at(1),
            at(5),
            at(10),
            at(20),
            fmed(g.beta, 3),
            fmed(g.trans, 0)
        );
    }
    let _ = writeln!(m, "\nPluck position beta by technique, median [IQR]:\n");
    let _ = writeln!(m, "| Technique | beta | fit residual (dB) | tilt (ln A per ln n) |");
    let _ = writeln!(m, "|---|---|---|---|");
    for t in 0..5 {
        let g = by_tech(t);
        let _ = writeln!(m, "| {} | {} | {} | {} |", TECHNIQUES[t].0, fq(g.beta, 3), fq(g.pluck_db, 2), fq(g.tilt, 2));
    }
    let _ = writeln!(m, "");

    let _ = writeln!(m, "## 3. Tuning and intonation\n");
    let _ = writeln!(m, "Open-string tuning offset in cents against equal temperament, fret 0, all techniques, per instrument:\n");
    let _ = writeln!(m, "| Instrument | E1 | A1 | D2 | G2 |");
    let _ = writeln!(m, "|---|---|---|---|---|");
    for k in 0..3 {
        let cells: Vec<String> = (0..4)
            .map(|s| {
                let g = group(&recs.iter().filter(|r| r.k == k && r.s == s && r.fret == 0).collect::<Vec<_>>());
                fq(g.tuning, 1)
            })
            .collect();
        let _ = writeln!(m, "| {} | {} | {} | {} | {} |", INSTRUMENTS[k], cells[0], cells[1], cells[2], cells[3]);
    }
    let _ = writeln!(m, "\nIntonation: median cents of the fitted f0 against the equal-tempered fretted note, pooled over instruments and techniques, at frets 0, 5, 7, 12:\n");
    let _ = writeln!(m, "| String | fret 0 | fret 5 | fret 7 | fret 12 |");
    let _ = writeln!(m, "|---|---|---|---|---|");
    for s in 0..4 {
        let v: Vec<String> = [0, 5, 7, 12].iter().map(|&f| fmed(by_sf(s, f).cents, 1)).collect();
        let _ = writeln!(m, "| {} | {} | {} | {} | {} |", STRINGS[s], v[0], v[1], v[2], v[3]);
    }
    let _ = writeln!(m, "");

    let _ = writeln!(m, "## 4. Inharmonicity B per string and fret (pooled over instruments, techniques and pickups)\n");
    let mut hdr = String::from("| String |");
    let mut sep = String::from("|---|");
    for f in 0..FRETS {
        let _ = write!(hdr, " {f} |");
        sep.push_str("---|");
    }
    let _ = writeln!(m, "{hdr}\n{sep}");
    for s in 0..4 {
        // B is small: print in units of 1e-5
        let row: Vec<String> = (0..FRETS)
            .map(|f| by_sf(s, f).b.map_or("-".into(), |q| format!("{:.2}", q.med * 1e5)))
            .collect();
        let _ = writeln!(m, "| {} | {} |", STRINGS[s], row.join(" | "));
    }
    let _ = writeln!(m, "\nValues are B x 10^5 (median). \n");

    let _ = writeln!(m, "## 5. Per instrument x string x technique\n");
    let _ = writeln!(m, "| Instr. | String | Tech. | Notes | Tuning (c, fret 0) | B (x10^-5) | Pluck beta | Tilt | Rise, peak minus onset on a 20 ms RMS (ms; NOT the attack estimator of section 9) | Transient (ms) | T60 p1 | T60 p2 | T60 p5 | T60 p10 | T60 p20 | slope ln T60/ln n | double frac p1 |");
    let _ = writeln!(m, "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for k in 0..3 {
        for s in 0..4 {
            for t in 0..5 {
                let g = cell(k, s, t);
                let t60 = |n: usize| -> String {
                    let j = T60_ORDERS.iter().position(|&o| o == n).expect("order");
                    fmed(g.t60[j], 2)
                };
                let b = g.b.map_or("-".into(), |q| {
                    format!("{:.2} [{:.2}, {:.2}]", q.med * 1e5, q.p25 * 1e5, q.p75 * 1e5)
                });
                let _ = writeln!(
                    m,
                    "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                    k + 1,
                    STRINGS[s],
                    TECHNIQUES[t].0,
                    g.n,
                    fmed(g.tuning, 1),
                    b,
                    fq(g.beta, 3),
                    fmed(g.tilt, 2),
                    fmed(g.rise, 1),
                    fmed(g.trans, 0),
                    t60(1),
                    t60(2),
                    t60(5),
                    t60(10),
                    t60(20),
                    g.slope.map_or("-".into(), |v| format!("{v:.2}")),
                    g.double_frac[0].map_or("-".into(), |v| format!("{v:.2}")),
                );
            }
        }
    }
    let _ = writeln!(m, "");
    let _ = writeln!(m, "T60 in seconds, median; a dash means no note passed the 10 dB drop check at that order.\n");

    let _ = writeln!(m, "{METHOD}");
    let _ = writeln!(m, "{LIMITS}");
    let _ = writeln!(m, "{LICENCE}");
    // section 9 (attack and brightness by the one estimator) is written by `bass_precision_v0 --measure` and kept by hand
    if let Ok(old) = std::fs::read_to_string(&doc_path) {
        if let Some(at) = old.find("\n## 9. ") {
            m.push_str(&old[at..]);
        }
    }
    std::fs::write(&doc_path, &m).expect("write doc");
    eprintln!("wrote {} and {}", json_path.display(), doc_path.display());
}
