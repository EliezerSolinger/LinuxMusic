//! The design tables shipped with the Baixo LM (`data/bass-design-tables.bin`, made by `examples/bass_tables.rs`).
//!
//! A shipped table must be the one the design code makes today, bit for bit, or the instrument would sound as an older
//! version of the code did. `the_shipped_tables_are_the_built_ones` holds that for a sample of them; with
//! `LM_FULL_TABLES=1` it holds it for every table (CI runs it so, and makes the file again when `DESIGN_VERSION`
//! changes: `cargo run --release -p lm-plugins-modeling --example bass_tables -- crates/lm-plugins-modeling/data/bass-design-tables.bin
//! --ages new,used,old`). `every_factory_string_has_its_shipped_table` holds that nothing of the factory matrix is
//! missing.

use lm_modeling::models::precision::{self, Build};
use lm_modeling::resonate::{DesignTable, StringParams};
use lm_plugins_modeling::bass;

const RATES: [f64; 3] = [44100.0, 48000.0, 96000.0];

/// The strings of every factory configuration: model x its stock, roundwound and flatwound strings x age x gauge x tuning
fn factory() -> Vec<(String, Build)> {
    let mut all = Vec::new();
    for model in bass::AVAILABLE_MODELS {
        for set in bass::STRING_SETS {
            for age in bass::STRING_AGES {
                for gauge in bass::GAUGES {
                    for tuning in bass::TUNINGS {
                        let build = Build {
                            flatwound: set == "flatwound",
                            stock: set == "stock",
                            age: bass::string_age_value(age),
                            gauge: bass::gauge_value(gauge),
                            tuning: bass::tuning_value(tuning),
                            ..Build::of(bass::bass_model(model))
                        };
                        all.push((format!("{model}/{set}/{age}/{gauge}/{tuning}"), build));
                    }
                }
            }
        }
    }
    all
}

fn strings_of(build: &Build) -> Vec<StringParams> {
    precision::design_params(build, 0.1).expect("params")
}

#[test]
fn every_factory_string_has_its_shipped_table() {
    bass::register_shipped_tables();
    let mut missing = Vec::new();
    for (name, build) in factory() {
        for p in strings_of(&build) {
            for fs in RATES {
                if DesignTable::shipped(fs, &p).is_none() {
                    missing.push(format!("{name} at {fs}"));
                }
            }
        }
    }
    missing.dedup();
    assert!(
        missing.is_empty(),
        "{} factory tables are not shipped (make the file again: see this file's header), the first: {:?}",
        missing.len(),
        &missing[..missing.len().min(3)]
    );
}

#[test]
fn the_shipped_tables_are_the_built_ones() {
    bass::register_shipped_tables();
    let full = std::env::var_os("LM_FULL_TABLES").is_some();
    let mut checked = 0;
    for (i, (name, build)) in factory().into_iter().enumerate() {
        // a sample: every 40th configuration, and the whole matrix when asked
        if !full && i % 40 != 0 {
            continue;
        }
        for p in strings_of(&build) {
            for fs in RATES {
                let shipped = DesignTable::shipped(fs, &p).unwrap_or_else(|| panic!("{name} at {fs}: not shipped"));
                let built = DesignTable::build(fs, &p);
                assert!(
                    shipped.encoded() == built.encoded(),
                    "{name} at {fs}: the shipped table is not the built one (bump DESIGN_VERSION and make the file again)"
                );
                checked += 1;
                if !full {
                    break;
                }
            }
        }
    }
    eprintln!("{checked} shipped tables equal the built ones");
    assert!(checked > 0);
}

/// What a factory configuration costs the first time it is played: from the shipped tables, from the folder of files
/// (a configuration this machine has built before), and built.
#[test]
fn a_factory_configuration_loads_in_tens_of_milliseconds() {
    use std::time::Instant;
    bass::register_shipped_tables();
    let dir = std::env::temp_dir().join(format!("lm-bass-tables-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    lm_modeling::resonate::set_table_cache_dir(Some(dir.clone()));
    let build = Build { flatwound: true, age: 0.5, ..Build::of(bass::bass_model("sr506")) };
    let ps = strings_of(&build);
    let t = Instant::now();
    DesignTable::prefetch(48000.0, &ps);
    let shipped = t.elapsed();
    eprintln!("first use of a factory six-string set (shipped tables): {shipped:.2?}");
    // an unusual configuration (not shipped): built once, written, then read
    let odd: Vec<StringParams> =
        ps.iter().map(|p| StringParams { inharmonicity: p.inharmonicity * 1.01, ..*p }).collect();
    let t = Instant::now();
    DesignTable::prefetch(48000.0, &odd);
    let built = t.elapsed();
    eprintln!("a set that is not shipped, built and written: {built:.2?}");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(shipped.as_millis() < 100, "the first use of a factory set took {shipped:?}");
}
