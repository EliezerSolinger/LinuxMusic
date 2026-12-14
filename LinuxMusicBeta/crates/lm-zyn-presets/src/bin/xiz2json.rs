//! `xiz2json`: converts every ZynAddSubFX `.xiz` preset under a banks folder into the generic JSON tree
//! and writes the bank inventory CSV for curation.
//!
//! Usage: `xiz2json [BANKS_DIR] [JSON_OUT_DIR] [CSV_OUT]`. Each preset is checked for losslessness
//! (XML flattened and JSON flattened must be equal) before its JSON is written. The report goes to stdout.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use lm_zyn_presets::{PresetSummary, flatten_json, flatten_xml, parse_xiz, summarize, xml_text};

const DEFAULT_BANKS: &str = "/Users/castrot1/Desktop/LinuxMusic/refs/zynaddsubfx/instruments/banks";
const DEFAULT_JSON_OUT: &str = "/private/tmp/claude-501/s/854307269177/scratchpad/zyn-json";
const DEFAULT_CSV: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/zyn-presets-inventory.csv");

/// Guessed category from the bank folder name only (the curation pass revises it per preset).
fn category_of_bank(bank: &str) -> &'static str {
    match bank {
        "Arpeggios" => "arpeggio",
        "Bass" => "bass",
        "Brass" => "brass",
        "Choir and Voice" => "voice",
        "Cormi_Noise" | "Noises" => "fx-noise",
        "Cormi_Sound" | "Dual" | "Synth" => "synth",
        "Drums" => "drums",
        "Fantasy" | "Pads" => "pad",
        "Guitar" => "guitar",
        "Organ" | "Rhodes" | "SynthPiano" => "keys",
        "Plucked" => "plucked",
        "Reed and Wind" => "wind",
        "Strings" => "strings",
        "Splitted" => "split",
        "Misc" => "misc",
        _ => "mixed",
    }
}

struct Row {
    bank: String,
    file: String,
    summary: PresetSummary,
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn combo(engines: &[&str]) -> String {
    if engines.is_empty() { "none".to_owned() } else { engines.join("+") }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let banks = PathBuf::from(args.first().map_or(DEFAULT_BANKS, String::as_str));
    let json_out = PathBuf::from(args.get(1).map_or(DEFAULT_JSON_OUT, String::as_str));
    let csv_out = PathBuf::from(args.get(2).map_or(DEFAULT_CSV, String::as_str));

    let mut bank_dirs: Vec<PathBuf> = fs::read_dir(&banks)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", banks.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    bank_dirs.sort();

    let mut rows: Vec<Row> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    let mut total_files = 0usize;

    for bank_dir in &bank_dirs {
        let bank = bank_dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut files: Vec<PathBuf> = fs::read_dir(bank_dir)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", bank_dir.display()))
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "xiz"))
            .collect();
        files.sort();
        for path in files {
            total_files += 1;
            let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            match convert(&path, &bank, &json_out) {
                Ok(summary) => rows.push(Row { bank: bank.clone(), file, summary }),
                Err(reason) => failures.push(format!("{bank}/{file}: {reason}")),
            }
        }
    }

    write_csv(&csv_out, &rows).unwrap_or_else(|e| panic!("cannot write {}: {e}", csv_out.display()));
    print_report(total_files, &rows, &failures, &json_out, &csv_out);
}

/// Parses one preset, checks losslessness against its XML, writes the JSON, and returns the summary.
fn convert(path: &Path, bank: &str, json_out: &Path) -> Result<PresetSummary, String> {
    let bytes = fs::read(path).map_err(|e| format!("read failed: {e}"))?;
    let json = parse_xiz(&bytes).map_err(|e| e.to_string())?;
    let xml = xml_text(&bytes).map_err(|e| e.to_string())?;
    let xml_lines = flatten_xml(&xml).map_err(|e| e.to_string())?;
    if flatten_json(&json) != xml_lines {
        return Err("round-trip mismatch: JSON differs from XML".to_owned());
    }
    let summary = summarize(&json).map_err(|e| format!("summary failed: {e}"))?;
    let dir = json_out.join(bank);
    fs::create_dir_all(&dir).map_err(|e| format!("create dir failed: {e}"))?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let text = serde_json::to_string(&json).map_err(|e| format!("JSON encode failed: {e}"))?;
    fs::write(dir.join(format!("{stem}.json")), text).map_err(|e| format!("write failed: {e}"))?;
    Ok(summary)
}

fn write_csv(path: &Path, rows: &[Row]) -> std::io::Result<()> {
    let mut out = String::from(
        "bank,file,name,author,comments,category_guess,kit_items_total,kit_items_enabled,kit_item_engines,engines_used,add_voices_enabled,effects\n",
    );
    for r in rows {
        let s = &r.summary;
        let item_engines: Vec<String> = s
            .kit_items
            .iter()
            .map(|k| if k.enabled { combo(&[k.add.then_some("ADD"), k.sub.then_some("SUB"), k.pad.then_some("PAD")].into_iter().flatten().collect::<Vec<_>>()) } else { "off".to_owned() })
            .collect();
        let effects = if s.effects.is_empty() { "none".to_owned() } else { s.effects.join(";") };
        let fields = [
            csv_field(&r.bank),
            csv_field(&r.file),
            csv_field(&s.name),
            csv_field(&s.author),
            csv_field(s.comments.trim_end()),
            category_of_bank(&r.bank).to_owned(),
            s.kit_items_total.to_string(),
            s.kit_items_enabled().to_string(),
            csv_field(&item_engines.join("|")),
            combo(&s.engines_used()),
            s.add_voices_enabled().to_string(),
            effects,
        ];
        let mut line = String::new();
        let _ = writeln!(line, "{}", fields.join(","));
        out.push_str(&line);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, out)
}

fn print_report(total: usize, rows: &[Row], failures: &[String], json_out: &Path, csv_out: &Path) {
    println!("files found: {total}");
    println!("parsed:      {}", rows.len());
    println!("failed:      {}", failures.len());
    for f in failures {
        println!("  FAIL {f}");
    }
    let mut per_bank: BTreeMap<&str, usize> = BTreeMap::new();
    let mut per_combo: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows {
        *per_bank.entry(r.bank.as_str()).or_default() += 1;
        *per_combo.entry(combo(&r.summary.engines_used())).or_default() += 1;
    }
    println!("per bank:");
    for (b, n) in &per_bank {
        println!("  {n:>5}  {b}  [{}]", category_of_bank(b));
    }
    println!("per engine combo (engines enabled on any enabled kit item):");
    for (c, n) in &per_combo {
        println!("  {n:>5}  {c}");
    }
    println!("json: {}", json_out.display());
    println!("csv:  {}", csv_out.display());
}
