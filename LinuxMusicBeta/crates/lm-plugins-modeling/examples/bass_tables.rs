//! Makes the design tables shipped with the Baixo LM: every factory configuration's strings, designed once here instead of
//! on the first note of every session.
//!
//! `cargo run --release -p lm-plugins-modeling --example bass_tables -- OUT.bin [--rates 48000,44100,96000]
//!  [--ages new,used,old] [--models precision,jazz,...] [--sets stock,roundwound,flatwound]
//!  [--gauges light,medium,heavy] [--tunings standard,drop_d,one_step_down] [--count]`
//!
//! `--count` only lists how many distinct tables and nodes the selection needs and the bundle's size (an estimate from
//! one built table), without designing anything. The file goes to `crates/lm-plugins-modeling/data/` and is embedded by
//! `bass.rs`; CI makes it again whenever `DESIGN_VERSION` changes (the test `the_shipped_tables_are_the_built_ones` says
//! so when a table in it is stale).

use lm_modeling::models::precision::{self, BassModel, Build, Gauge, Tuning};
use lm_modeling::resonate::{DesignTable, StringParams, table_bundle};
use lm_plugins_modeling::bass;

fn list<'a>(args: &'a [String], name: &str, default: &'a str) -> Vec<&'a str> {
    let at = args.iter().position(|a| a == name);
    at.and_then(|i| args.get(i + 1)).map_or(default, String::as_str).split(',').collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().filter(|a| !a.starts_with("--")).expect("OUT.bin");
    let rates: Vec<f64> =
        list(&args, "--rates", "48000,44100,96000").iter().map(|r| r.parse().expect("rate")).collect();
    let ages = list(&args, "--ages", "new");
    let all_models = bass::AVAILABLE_MODELS.join(",");
    let models = list(&args, "--models", &all_models);
    let sets = list(&args, "--sets", "stock,roundwound,flatwound");
    let gauges = list(&args, "--gauges", "light,medium,heavy");
    let tunings = list(&args, "--tunings", "standard,drop_d,one_step_down");
    let count_only = args.iter().any(|a| a == "--count");
    let mut params: Vec<StringParams> = Vec::new();
    for model in &models {
        let model: BassModel = bass::bass_model(model);
        for set in &sets {
            for age in &ages {
                for gauge in &gauges {
                    for tuning in &tunings {
                        let (gauge, tuning): (Gauge, Tuning) = (bass::gauge_value(gauge), bass::tuning_value(tuning));
                        let build = Build {
                            flatwound: *set == "flatwound",
                            stock: *set == "stock",
                            age: bass::string_age_value(age),
                            gauge,
                            tuning,
                            ..Build::of(model)
                        };
                        params.extend(precision::design_params(&build, 0.1).expect("params"));
                    }
                }
            }
        }
    }
    let started = std::time::Instant::now();
    let mut tables: Vec<DesignTable> = Vec::new();
    for &fs in &rates {
        // distinct tables of this rate (a stock set that is the roundwound one is the same tables)
        let mut distinct = DesignTable::distinct(fs, &params);
        eprintln!(
            "rate {fs}: {} distinct tables, {} nodes",
            distinct.len(),
            distinct.iter().map(|p| p.1).sum::<usize>()
        );
        if count_only {
            continue;
        }
        let ps: Vec<StringParams> = distinct.drain(..).map(|p| p.0).collect();
        // in batches, so that a long run shows progress and holds little memory
        for chunk in ps.chunks(64) {
            tables.extend(DesignTable::build_unique(fs, chunk));
            eprintln!("  {} tables built, {:.0} s", tables.len(), started.elapsed().as_secs_f64());
        }
    }
    if count_only {
        // one table's stored size, scaled
        let sample = DesignTable::build_unique(48000.0, &params[..1]);
        let bytes = table_bundle(&sample).len();
        let per_node = bytes as f64 / sample[0].node_count() as f64;
        let nodes: usize =
            rates.iter().map(|&fs| DesignTable::distinct(fs, &params).iter().map(|p| p.1).sum::<usize>()).sum();
        eprintln!("about {:.1} MB ({per_node:.0} bytes a node, {nodes} nodes)", per_node * nodes as f64 / 1e6);
        return;
    }
    let bytes = table_bundle(&tables);
    std::fs::write(out, &bytes).expect("write");
    eprintln!("{} tables, {} bytes, {:.0} s", tables.len(), bytes.len(), started.elapsed().as_secs_f64());
}
