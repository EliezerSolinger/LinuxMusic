//! Build-time tool (not runtime): turns the Surrey microphone impulse-response dataset into the Rust constants of
//! `src/models/surrey_data.rs`.
//!
//! Dataset: Franco, Brookes, De Sena, University of Surrey, "A multi-angle, multi-distance dataset of microphone
//! impulse responses", doi 10.5281/zenodo.4633508, licence CC BY 4.0.
//!
//! Usage (from `LinuxMusicBeta`):
//! ```text
//! CARGO_TARGET_DIR=... cargo run --release -p lm-microfones --example surrey_gen -- \
//!     <Microphone_Impulse_Responses.zip> <scratch dir> <output .rs>
//! ```
//! The zip is 1.5 GB and 56 GB unzipped, so only one `Normalised_IRs/<mic>_<distance>/24bit` folder is extracted at
//! a time (every 10 degrees: 36 files, about 50 MB) into the scratch dir and deleted right after use. The
//! "Normalised" IRs are normalised per folder (-1 dBFS peak of the folder), so levels between angles of one folder
//! are true, but levels between distances are not: everything across distances is therefore referenced to 1 kHz.
//!
//! What is computed per mic setting, all from the IRs (which are already gated to about 20 ms after the direct
//! sound, i.e. quasi-anechoic):
//! * the response of the NTi M2211 measurement mic at the same distance removes the loudspeaker colouration;
//! * on-axis response: mic/NTi at 0 degrees, 5 m, smoothed to 1/3 octave, dB relative to 1 kHz;
//! * per-band signed polar table at 5 m (plane-wave limit): magnitude from the band RMS ratio to the on-axis
//!   spectrum, sign from the real part of the complex projection (rear-lobe polarity), left and right sides
//!   averaged on the 10 degree grid;
//! * diffuse-field response: sphere average (weight sin theta) of the power response, 1/3 octave, same reference;
//! * proximity: on-axis response at 0.5 m and 1.25 m relative to 5 m, and `k_prox` fitted to the near-field term.

use std::f64::consts::PI;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const NFFT: usize = 8192;
const FS: f64 = 48_000.0;
const N_BANDS: usize = lm_microfones::N_BANDS;
const BAND_EDGES_HZ: [f32; N_BANDS + 1] = lm_microfones::BAND_EDGES_HZ;
/// Version written into the generated file; bump when the output changes.
const GENERATOR_VERSION: u32 = 2;
const ANGLES: usize = 36; // 0, 10, ..., 350
const DISTANCES: [(&str, f64); 3] = [("50cm", 0.5), ("125cm", 1.25), ("5m", 5.0)];

/// (module name, folder prefix, display note)
const SETS: &[(&str, &str)] = &[
    ("u87_omni", "NeumannU87AiOmni"),
    ("u87_cardioid", "NeumannU87AiCardioid"),
    ("u87_figure8", "NeumannU87AiBidirect"),
    ("u47fet", "NeumannU47FET"),
    ("c414_omni", "AKGC414Omni"),
    ("c414_cardioid", "AKGC414Cardioid"),
    ("c414_hyper", "AKGC414Hyper"),
    ("c414_figure8", "AKGC414Bidirect"),
    ("sm57", "ShureSM57"),
    ("re20", "ElectroVoiceRE20"),
    ("r121", "RoyerR121"),
];

type Spec = Vec<(f64, f64)>; // (re, im) for bins 0..=NFFT/2

fn read_wav(path: &Path) -> Vec<f64> {
    let w = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(&w[0..4] == b"RIFF" && &w[8..12] == b"WAVE", "not a wav");
    let mut p = 12;
    let (mut bits, mut chans, mut tag) = (0u16, 0u16, 0u16);
    while p + 8 <= w.len() {
        let id = &w[p..p + 4];
        let len = u32::from_le_bytes([w[p + 4], w[p + 5], w[p + 6], w[p + 7]]) as usize;
        let body = p + 8;
        if id == b"fmt " {
            tag = u16::from_le_bytes([w[body], w[body + 1]]);
            chans = u16::from_le_bytes([w[body + 2], w[body + 3]]);
            bits = u16::from_le_bytes([w[body + 14], w[body + 15]]);
        } else if id == b"data" {
            assert!(chans == 1, "expected mono");
            let d = &w[body..(body + len).min(w.len())];
            return match (bits, tag) {
                (24, _) => (0..d.len() / 3)
                    .map(|i| {
                        let v = i32::from(d[3 * i])
                            | (i32::from(d[3 * i + 1]) << 8)
                            | (i32::from(d[3 * i + 2] as i8) << 16);
                        f64::from(v) / 8_388_608.0
                    })
                    .collect(),
                (32, 3) => (0..d.len() / 4)
                    .map(|i| f64::from(f32::from_le_bytes([d[4 * i], d[4 * i + 1], d[4 * i + 2], d[4 * i + 3]])))
                    .collect(),
                (32, _) => (0..d.len() / 4)
                    .map(|i| {
                        f64::from(i32::from_le_bytes([d[4 * i], d[4 * i + 1], d[4 * i + 2], d[4 * i + 3]]))
                            / 2_147_483_648.0
                    })
                    .collect(),
                _ => panic!("unsupported wav format {bits} bit tag {tag}"),
            };
        }
        p = body + len + (len & 1);
    }
    panic!("no data chunk");
}

fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * PI / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (a, b) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

fn spectrum(x: &[f64]) -> Spec {
    let mut re = vec![0.0; NFFT];
    let mut im = vec![0.0; NFFT];
    for (i, v) in x.iter().take(NFFT).enumerate() {
        re[i] = *v;
    }
    fft(&mut re, &mut im);
    (0..=NFFT / 2).map(|k| (re[k], im[k])).collect()
}

fn bin_hz(k: usize) -> f64 {
    k as f64 * FS / NFFT as f64
}

/// Extract one folder (the 24-bit one; a few folders of the dataset only have the 32-bit files), load the 36
/// spectra, delete the folder again.
fn load_folder(zip: &Path, scratch: &Path, folder: &str) -> Vec<Spec> {
    let mut depth = "24bit";
    let extract = |depth: &str| {
        let pat = format!("Microphone_Impulse_Responses/Normalised_IRs/{folder}/{depth}/*0Deg_{depth}.wav");
        let st = Command::new("unzip")
            .arg("-q")
            .arg("-o")
            .arg(zip)
            .arg(&pat)
            .arg("-d")
            .arg(scratch)
            .status()
            .expect("unzip");
        st.success()
    };
    if !extract(depth) {
        depth = "32bit";
        assert!(extract(depth), "unzip {folder}");
    }
    let dir: PathBuf = scratch.join("Microphone_Impulse_Responses/Normalised_IRs").join(folder).join(depth);
    let mut out = Vec::new();
    for a in 0..ANGLES {
        let deg = a * 10;
        // the dataset's own file names have a typo for the U47 FET ("NeumanU47FET_..."), so match on the suffix
        let suffix = format!("_{deg}Deg_{depth}.wav");
        let f = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.file_name().unwrap().to_string_lossy().ends_with(&suffix))
            .unwrap_or_else(|| panic!("{folder}: no file for {deg} deg"));
        out.push(spectrum(&read_wav(&f)));
    }
    fs::remove_dir_all(scratch.join("Microphone_Impulse_Responses")).ok();
    out
}

fn mag2(s: (f64, f64)) -> f64 {
    s.0 * s.0 + s.1 * s.1
}

/// 1/3 octave centres 80 Hz .. 16 kHz.
fn third_octaves() -> Vec<f64> {
    let mut v = Vec::new();
    let mut f = 80.0f64;
    while f < 16_100.0 {
        v.push(f);
        f *= 2f64.powf(1.0 / 3.0);
    }
    v
}

fn third_octave_db(power: &dyn Fn(usize) -> f64, fc: f64) -> f64 {
    let (lo, hi) = (fc / 2f64.powf(1.0 / 6.0), fc * 2f64.powf(1.0 / 6.0));
    let (mut s, mut n) = (0.0f64, 0.0f64);
    for k in 1..=NFFT / 2 {
        let f = bin_hz(k);
        if f >= lo && f < hi {
            s += power(k);
            n += 1.0;
        }
    }
    10.0 * (s / n.max(1.0)).max(1e-30).log10()
}

fn band_bins(b: usize) -> impl Iterator<Item = usize> {
    let (lo, hi) = (f64::from(BAND_EDGES_HZ[b]), f64::from(BAND_EDGES_HZ[b + 1]));
    (1..=NFFT / 2).filter(move |&k| bin_hz(k) >= lo && bin_hz(k) < hi)
}

struct SetResult {
    polar: [[f64; 19]; N_BANDS],
    on_axis: Vec<(f64, f64)>,
    diffuse: Vec<(f64, f64)>,
    prox: Vec<(f64, Vec<(f64, f64)>)>,
    a_band: [f64; N_BANDS],
    a_ref: f64,
    prox_k: f64,
    prox_rms: f64,
    di_db: [f64; N_BANDS],
}

fn onaxis_db(mic: &Spec, nti: &Spec, fcs: &[f64]) -> Vec<f64> {
    let raw: Vec<f64> =
        fcs.iter().map(|&fc| third_octave_db(&|k| mag2(mic[k]), fc) - third_octave_db(&|k| mag2(nti[k]), fc)).collect();
    let r1k = fcs.iter().position(|&f| (f - 1000.0).abs() < 60.0).unwrap();
    let r = raw[r1k];
    raw.iter().map(|v| v - r).collect()
}

fn fit_a(angles_deg: &[f64], g: &[f64]) -> f64 {
    let (mut num, mut den) = (0.0, 0.0);
    for (&t, &gv) in angles_deg.iter().zip(g) {
        let c = (t * PI / 180.0).cos();
        num += (gv - c) * (1.0 - c);
        den += (1.0 - c) * (1.0 - c);
    }
    (num / den).clamp(0.0, 1.0)
}

fn process_set(zip: &Path, scratch: &Path, prefix: &str, nti: &[Vec<Spec>; 3]) -> SetResult {
    let fcs = third_octaves();
    let mut on_axis_by_d: Vec<Vec<f64>> = Vec::new();
    let mut result: Option<SetResult> = None;
    let mut polar5 = [[0.0f64; 19]; N_BANDS];
    let mut diffuse = Vec::new();
    let mut a_band = [0.0; N_BANDS];
    let mut di_db = [0.0; N_BANDS];
    for (di, (dname, _)) in DISTANCES.iter().enumerate() {
        let folder = format!("{prefix}_{dname}");
        eprintln!("  {folder}");
        let spec = load_folder(zip, scratch, &folder);
        on_axis_by_d.push(onaxis_db(&spec[0], &nti[di][0], &fcs));
        if di == 2 {
            // polar tables and diffuse at 5 m
            for b in 0..N_BANDS {
                let den: f64 = band_bins(b).map(|k| mag2(spec[0][k])).sum();
                for (i, row) in polar5[b].iter_mut().enumerate() {
                    let deg = i * 10;
                    let idx = [deg / 10, (360 - deg) / 10 % ANGLES];
                    let (mut m2, mut proj) = (0.0, 0.0);
                    for &ai in &idx {
                        m2 += band_bins(b).map(|k| mag2(spec[ai][k])).sum::<f64>() / den;
                        proj += band_bins(b)
                            .map(|k| spec[ai][k].0 * spec[0][k].0 + spec[ai][k].1 * spec[0][k].1)
                            .sum::<f64>()
                            / den;
                    }
                    m2 /= 2.0;
                    proj /= 2.0;
                    let _ = proj;
                    *row = m2.sqrt();
                }
                let angs: Vec<f64> = (0..19).map(|i| i as f64 * 10.0).collect();
                // polarity: the first-order family flips the sign once, at its null; choose the flip index whose
                // signed table best fits `a + (1 - a) cos`. (The complex projection is too sensitive to the
                // sub-sample alignment of the capsule on the turntable at high frequencies to decide it.)
                let mags = polar5[b];
                let mut best = (f64::MAX, 19usize);
                for flip in 1..=19usize {
                    // a real rear lobe of inverted polarity has a null next to the flip; without one (an omni's
                    // shadowed HF, say) the sign stays positive
                    if flip < 19 && mags[flip - 1].min(mags[flip]) > 0.3 {
                        continue;
                    }
                    let g: Vec<f64> = (0..19).map(|i| if i < flip { mags[i] } else { -mags[i] }).collect();
                    let a = fit_a(&angs, &g);
                    let sse: f64 = (0..19)
                        .map(|i| {
                            let c = (angs[i] * PI / 180.0).cos();
                            (g[i] - (a + (1.0 - a) * c)).powi(2)
                        })
                        .sum();
                    if sse < best.0 {
                        best = (sse, flip);
                    }
                }
                for i in 0..19 {
                    if i >= best.1 {
                        polar5[b][i] = -mags[i];
                    }
                }
                a_band[b] = fit_a(&angs, &polar5[b]);
                // diffuse energy of this band's table, in dB below omni... as directivity index
                let w: Vec<f64> = (0..19).map(|i| (i as f64 * 10.0 * PI / 180.0).sin()).collect();
                let ws: f64 = w.iter().sum();
                let e: f64 = (0..19).map(|i| w[i] * polar5[b][i] * polar5[b][i]).sum::<f64>() / ws;
                di_db[b] = -10.0 * e.log10();
            }
            // diffuse: sphere average of the power response
            let w: Vec<f64> = (0..19).map(|i| (i as f64 * 10.0 * PI / 180.0).sin()).collect();
            let ws: f64 = w.iter().sum();
            let power = |k: usize| -> f64 {
                (0..19)
                    .map(|i| {
                        let deg = i * 10;
                        let a = deg / 10;
                        let bidx = (360 - deg) / 10 % ANGLES;
                        w[i] * 0.5 * (mag2(spec[a][k]) + mag2(spec[bidx][k]))
                    })
                    .sum::<f64>()
                    / ws
            };
            let r1k_db = {
                let fc = fcs.iter().copied().find(|&f| (f - 1000.0).abs() < 60.0).unwrap();
                third_octave_db(&|k| mag2(spec[0][k]), fc) - third_octave_db(&|k| mag2(nti[2][0][k]), fc)
            };
            for &fc in &fcs {
                let d = third_octave_db(&power, fc) - third_octave_db(&|k| mag2(nti[2][0][k]), fc) - r1k_db;
                diffuse.push((fc, d));
            }
        }
    }
    // proximity: 0.5 m and 1.25 m relative to 5 m
    let mut prox = Vec::new();
    for di in 0..2 {
        let curve: Vec<(f64, f64)> =
            fcs.iter().enumerate().map(|(i, &f)| (f, on_axis_by_d[di][i] - on_axis_by_d[2][i])).collect();
        prox.push((DISTANCES[di].1, curve));
    }
    // fit k_prox over 80..500 Hz against the near-field term with the LF pattern coefficient
    let a_lf = (a_band[0] + a_band[1]) / 2.0;
    let theory = |k: f64, f: f64, r: f64| -> f64 {
        let kr = 2.0 * PI * f / 343.0 * r;
        let g = k * (1.0 - a_lf);
        10.0 * (1.0 + (g / kr) * (g / kr)).log10()
    };
    let (mut best_k, mut best_e) = (1.0, f64::MAX);
    for step in 0..=100 {
        let k = step as f64 / 100.0;
        let mut e = 0.0;
        let mut n = 0.0;
        for (r, curve) in &prox {
            for &(f, d) in curve.iter().filter(|(f, _)| *f <= 500.0) {
                let t = theory(k, f, *r) - theory(k, f, 5.0);
                e += (t - d) * (t - d);
                n += 1.0;
            }
        }
        if e / n < best_e {
            best_e = e / n;
            best_k = k;
        }
    }
    let on_axis: Vec<(f64, f64)> = fcs.iter().enumerate().map(|(i, &f)| (f, on_axis_by_d[2][i])).collect();
    let angs: Vec<f64> = (0..19).map(|i| i as f64 * 10.0).collect();
    let a_ref = (a_band[2] + a_band[1] + a_band[3]) / 3.0;
    let _ = angs;
    result.replace(SetResult {
        polar: polar5,
        on_axis,
        diffuse,
        prox,
        a_band,
        a_ref,
        prox_k: best_k,
        prox_rms: best_e.sqrt(),
        di_db,
    });
    result.unwrap()
}

fn emit_points(out: &mut String, name: &str, pts: &[(f64, f64)]) {
    let _ = writeln!(out, "    pub static {name}: [ResponsePoint; {}] = [", pts.len());
    for (f, d) in pts {
        let _ = writeln!(out, "        ResponsePoint {{ hz: {f:.1}, db: {d:.2} }},");
    }
    let _ = writeln!(out, "    ];");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert!(args.len() >= 4, "usage: surrey_gen <zip> <scratch> <out.rs> [set-name ...]");
    let (zip, scratch, outp) = (PathBuf::from(&args[1]), PathBuf::from(&args[2]), PathBuf::from(&args[3]));
    fs::create_dir_all(&scratch).unwrap();
    let only: Vec<&String> = args[4..].iter().collect();
    eprintln!("NTi M2211 reference");
    let mut nti_all: Vec<Vec<Spec>> = Vec::new();
    for (dname, _) in DISTANCES {
        nti_all.push(load_folder(&zip, &scratch, &format!("NTiM2211_{dname}")));
    }
    let nti: [Vec<Spec>; 3] = [nti_all.remove(0), nti_all.remove(0), nti_all.remove(0)];

    let mut out = String::new();
    out.push_str(
        "//! GENERATED by `examples/surrey_gen.rs`; do not edit by hand.\n\
//!\n\
//! Data derived from: Juan Carlos Franco, Tim Brookes, Enzo De Sena, Institute of Sound Recording, University of\n\
//! Surrey, \"A multi-angle, multi-distance dataset of microphone impulse responses\", doi 10.5281/zenodo.4633508,\n\
//! licensed CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/). The numbers below are derived statistics\n\
//! (band polar gains, 1/3 octave responses, a fitted proximity constant) of the measured impulse responses; no\n\
//! audio is redistributed. Reference microphone: NTi M2211 (same dataset).\n\
#![allow(clippy::all)]\n\n\
",
    );
    out.push_str("use crate::model::{PolarTable, ResponsePoint};\n\n");
    // provenance: the archive's size and SHA-256 (shasum, no extra crate), and this generator's version
    let zip_bytes = fs::metadata(&zip).expect("zip").len();
    let sha = String::from_utf8(Command::new("shasum").args(["-a", "256"]).arg(&zip).output().expect("shasum").stdout)
        .expect("utf8")
        .split_whitespace()
        .next()
        .expect("sha256")
        .to_string();
    let _ = writeln!(
        out,
        "/// Source archive `Microphone_Impulse_Responses.zip` (Surrey, doi 10.5281/zenodo.4633508): size in bytes and SHA-256.\n\
pub const SOURCE_ZIP_BYTES: u64 = {zip_bytes};\npub const SOURCE_ZIP_SHA256: &str = \"{sha}\";\n\
/// Version of `examples/surrey_gen.rs` that wrote this file (2: the band edges come from `BAND_EDGES_HZ`).\n\
pub const GENERATOR_VERSION: u32 = {GENERATOR_VERSION};\n"
    );
    for (name, prefix) in SETS {
        if !only.is_empty() && !only.iter().any(|o| o.as_str() == *name) {
            continue;
        }
        eprintln!("{name} ({prefix})");
        let r = process_set(&zip, &scratch, prefix, &nti);
        eprintln!(
            "  a/band {:?}\n  a_ref {:.3} prox_k {:.2} (rms {:.2} dB)\n  DI/band {:?}",
            r.a_band.map(|v| (v * 100.0).round() / 100.0),
            r.a_ref,
            r.prox_k,
            r.prox_rms,
            r.di_db.map(|v| (v * 10.0).round() / 10.0)
        );
        let _ = writeln!(out, "/// {prefix}: 36 angles, three distances.\npub mod {name} {{\n    use super::*;");
        let _ = writeln!(out, "    /// Nominal first-order `a` (mean of the 500 Hz..4 kHz bands' fits).");
        let _ = writeln!(out, "    pub const A_REF: f32 = {:.3};", r.a_ref);
        let _ = writeln!(out, "    /// Fitted first-order `a` per band.");
        let _ = writeln!(
            out,
            "    pub const A_BAND: [f32; {N_BANDS}] = [{}];",
            r.a_band.iter().map(|v| format!("{v:.3}")).collect::<Vec<_>>().join(", ")
        );
        let _ = writeln!(
            out,
            "    /// Fitted multiplier of the near-field term (rms residual {:.2} dB over 80..500 Hz).",
            r.prox_rms
        );
        let _ = writeln!(out, "    pub const PROX_K: f32 = {:.2};", r.prox_k);
        let _ = writeln!(out, "    /// Signed band gains re on-axis at 5 m, `[band][angle / 10 deg]`.");
        let _ = writeln!(out, "    pub static POLAR: PolarTable = PolarTable {{ gain: [");
        for row in &r.polar {
            let _ =
                writeln!(out, "        [{}],", row.iter().map(|v| format!("{v:.4}")).collect::<Vec<_>>().join(", "));
        }
        let _ = writeln!(out, "    ] }};");
        emit_points(&mut out, "ON_AXIS", &r.on_axis);
        emit_points(&mut out, "DIFFUSE", &r.diffuse);
        for (i, (rm, curve)) in r.prox.iter().enumerate() {
            let _ = writeln!(out, "    /// On-axis response at {rm} m relative to 5 m (dB, 1 kHz referenced).");
            emit_points(&mut out, &format!("PROX_{}", ["50CM", "125CM"][i]), curve);
        }
        let _ = writeln!(out, "}}\n");
    }
    fs::write(&outp, out).unwrap();
    eprintln!("wrote {}", outp.display());
}
