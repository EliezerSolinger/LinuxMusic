#![allow(clippy::print_stdout, clippy::print_stderr)]
//! Runs the analysis on a few IDMT-SMT-Bass notes (extracted by hand into a scratch folder; the dataset is
//! reference-only). Skipped when the folder is absent. Directory: `LM_LAB_BASS_DIR`, default the session scratchpad.
//! `cargo test -p lm-modeling-lab --test bass_notes -- --nocapture`

use lm_modeling_lab::analysis::inharm::{InharmOptions, estimate_f0_yin, estimate_inharmonicity};
use lm_modeling_lab::analysis::t60::partial_t60;
use lm_modeling_lab::analysis::transient::{detect_onset, separate_note};
use lm_modeling_lab::analysis::wav::read_wav;
use lm_modeling_lab::metrics::bark::note_bark_distance;
use lm_modeling_lab::metrics::loudness::lufs_integrated;
use std::path::PathBuf;

fn dir() -> PathBuf {
    std::env::var("LM_LAB_BASS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/private/tmp/claude-501/s/854307269177/scratchpad/lab"))
}

#[test]
fn measure_bass_notes() {
    let Ok(rd) = std::fs::read_dir(dir()) else {
        eprintln!("no bass folder, skipped");
        return;
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map(|e| e == "wav").unwrap_or(false))
        .collect();
    files.sort();
    let mut b_points = vec![];
    for p in &files {
        let w = read_wav(p).unwrap();
        let x = w.mono();
        let rate = w.rate;
        let (onset, peak) = detect_onset(&x, rate, 0.02).unwrap();
        let tail = &x[peak..];
        let f0g = estimate_f0_yin(tail, rate, 30.0, 400.0);
        let name = p.file_name().unwrap().to_string_lossy();
        println!(
            "\n{name}: rate {rate}, {:.2}s, onset {:.3}s, peak {:.3}s, LUFS {:.1}, yin {:?}",
            x.len() as f64 / rate,
            onset as f64 / rate,
            peak as f64 / rate,
            lufs_integrated(&x, rate),
            f0g
        );
        let Some(g) = f0g else { continue };
        let Some(fit) = estimate_inharmonicity(&tail[(0.1 * rate) as usize..], rate, g, InharmOptions::default())
        else {
            println!("  no inharmonicity fit");
            continue;
        };
        println!(
            "  f0 {:.3} Hz  B {:.3e} +- {:.1e}  partials {}  rms {:.2} cents",
            fit.f0,
            fit.b,
            fit.b_sigma,
            fit.partials.len(),
            fit.rms_cents
        );
        let midi = 69.0 + 12.0 * (fit.f0 / 440.0).log2();
        b_points.push((midi, fit.b));
        let seg = &x[peak + (0.05 * rate) as usize..];
        let mut line = String::from(
            "  T60 (partial: s; ? = extrapolated from < 10 dB of decay, * = double decay, t = cut at the mute): ",
        );
        for &n in &[1usize, 2, 3, 4, 6, 8, 10, 14] {
            if let Some(&(_, f, a)) = fit.partials.iter().find(|q| q.0 == n) {
                let res = (0.4 * fit.f0).clamp(3.0, 20.0);
                match partial_t60(seg, rate, f, res) {
                    Some(r) => {
                        line += &format!(
                            "{n}: {:.2}{}{}{} [{:.0} dB] ",
                            r.t60,
                            if r.double.is_some() { "*" } else { "" },
                            if r.drop_db < 10.0 { "?" } else { "" },
                            if r.truncated { "t" } else { "" },
                            r.drop_db
                        )
                    }
                    None => line += &format!("{n}: - "),
                }
            }
        }
        println!("{line}");
        if let Some((model, _, tr)) = separate_note(&x, rate, 30.0, 400.0, 0.05, 0.05) {
            let en_x: f64 = x[onset..onset + tr.len()].iter().map(|v| v * v).sum();
            let en_t: f64 = tr.iter().map(|v| v * v).sum();
            println!(
                "  sustain model: {} partials; transient energy {:.1}% of the first 50 ms",
                model.partials.len(),
                100.0 * en_t / en_x
            );
        }
    }
    // the same note against itself is distance zero, against another note it is not
    if files.len() >= 2 {
        let a = read_wav(&files[0]).unwrap();
        let b = read_wav(&files[1]).unwrap();
        let d0 = note_bark_distance(&a.mono(), &a.mono(), a.rate).unwrap();
        let d1 = note_bark_distance(&a.mono(), &b.mono(), a.rate).unwrap();
        println!("\nbark distance same note {d0:?}; two different notes {d1:?}");
    }
    if let Some((c0, c1)) = lm_modeling_lab::analysis::inharm::fit_b_curve(&b_points) {
        println!("B(note) fit: ln B = {c0:.2} + {c1:.3} * midi");
    }
}
