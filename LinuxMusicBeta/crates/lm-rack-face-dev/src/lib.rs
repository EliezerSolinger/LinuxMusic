//! The bench a rack face is drawn on (docs/rack-faces.md). A face under work is a file of
//! `lm-gui-plugins/src/panels/rack/` that the panels' registry does not list yet; its binary here
//! (`src/bin/<plugin>.rs`, one line: [`face_bench!`]) compiles that file alone, checks the face against its plugin
//! and saves its pictures:
//!
//! ```text
//! cargo run -q -p lm-rack-face-dev --bin <plugin>
//! ```
//!
//! writes `<plugin>.png` (the parameters at their defaults, no signal) and `<plugin>-work.png` (the knobs turned, the
//! switches on, a loud live frame) in `$LM_RACK_FACES` (else the system's temporary directory, `lm-rack-faces/`), at
//! twice the size, and prints where. Several benches can run at once: each builds only its own binary.

use std::path::PathBuf;

pub use lm_gui_plugins;

pub mod juicy;
use lm_gui_plugins::rackkit;
use lm_gui_plugins::spec::PanelSpec;

/// The parameters of a plugin of the program: (key, default, min, max)
pub fn params_of(plugin: &str) -> Vec<(&'static str, f64, f64, f64)> {
    let all = lm_plugins_effects::ALL
        .iter()
        .chain(lm_plugins_analog::ALL.iter())
        .copied()
        .chain([&lm_plugins_ampandir::DESCRIPTOR]);
    let Some(d) = all.into_iter().find(|d| d.id == plugin) else {
        panic!("{plugin}: not an effect of the program");
    };
    d.schema().params.iter().map(|p| (p.key, p.def, p.min, p.max)).collect()
}

/// Where the pictures go
pub fn pictures_dir() -> PathBuf {
    let dir = std::env::var("LM_RACK_FACES")
        .map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), PathBuf::from);
    std::fs::create_dir_all(&dir).expect("the pictures' directory");
    dir
}

/// Checks `face` against `plugin` and saves its pictures; the process ends with an error on a face that is wrong
#[allow(clippy::print_stdout, clippy::print_stderr)]
pub fn run(plugin: &str, face: &PanelSpec) {
    let params = params_of(plugin);
    println!("{plugin}: {} parameters", params.len());
    for (key, def, min, max) in &params {
        println!("  {key}: {min} to {max}, default {def}");
    }
    match rackkit::check(face, plugin, &params) {
        Ok(notes) => notes.iter().for_each(|n| println!("note: {n}")),
        Err(problems) => {
            problems.iter().for_each(|p| eprintln!("WRONG: {p}"));
            std::process::exit(1);
        }
    }
    for path in rackkit::save_pictures(face, &params, &pictures_dir()) {
        println!("saved {}", path.display());
    }
}

/// A face's bench: `face_bench!("<plugin id>", "<the face's file, from this crate's src/bin>")`. The face's file is
/// compiled as it is in `lm-gui-plugins` (its `crate::rackkit`, `crate::raster`, `crate::spec`... are the same
/// modules), and must have `pub const ID` and `pub static FACE`
#[macro_export]
macro_rules! face_bench {
    ($plugin:literal, $file:literal) => {
        #[allow(unused_imports)]
        pub use $crate::lm_gui_plugins::{RackWidth, analogwidgets, rack_size, rackkit, raster, spec, widgets};

        #[path = $file]
        mod face;

        fn main() {
            assert_eq!(face::ID, $plugin, "the face's ID is its plugin's id");
            $crate::run($plugin, &face::FACE);
        }
    };
}
