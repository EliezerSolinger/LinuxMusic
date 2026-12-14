//! The bench of Juicy Compressor's rack face: checks the face against its plugin, then saves its pictures at rest and
//! at work (a synthetic drum loop through the unit's laws, `lm_rack_face_dev::juicy`). `LM_RACK_FACES=<dir> cargo run
//! -q -p lm-rack-face-dev --bin juicy_compressor`

pub use lm_gui_plugins::{RackWidth, analogwidgets, i18n, rack_size, rackkit, raster, spec, widgets};

#[path = "../../../lm-gui-plugins/src/panels/rack/juicy_compressor.rs"]
mod face;

use lm_gui_plugins::rackkit::{Shown, preview_shown};
use lm_rack_face_dev::{juicy, params_of, pictures_dir};

#[allow(clippy::print_stdout, clippy::print_stderr)]
fn main() {
    let plugin = face::ID;
    let params = params_of(plugin);
    match rackkit::check(&face::FACE, plugin, &params) {
        Ok(notes) => notes.iter().for_each(|n| println!("note: {n}")),
        Err(problems) => {
            problems.iter().for_each(|p| eprintln!("WRONG: {p}"));
            std::process::exit(1);
        }
    }
    let dir = pictures_dir();
    let of = |busy: bool| {
        let params = params.clone();
        let plugin = plugin;
        move |key: &str| {
            let p = params.iter().find(|p| p.0 == key).unwrap_or_else(|| panic!("{key}: a parameter"));
            let (def, lo, hi) = (p.1, p.2, p.3);
            let value = if busy { juicy::work_value(plugin, key).unwrap_or(lo + (hi - lo) * 0.8) } else { def };
            (value, lo, hi)
        }
    };
    let zoom = std::env::var("LM_RACK_ZOOM").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0);
    let history = juicy::compressor_history(6.0, 0.03);
    let frame = history.last().map(|(_, f)| f.clone()).unwrap_or_default();
    let save = |name: &str, shown: &Shown<'_>, busy: bool| {
        let path = dir.join(name);
        preview_shown(&face::FACE, &of(busy), shown, zoom).save_png(&path.to_string_lossy());
        println!("saved {}", path.display());
    };
    save("juicy-compressor.png", &Shown { fields: &[("type", "hard"), ("truePeak", "off")], ..Shown::default() }, false);
    save(
        "juicy-compressor-work.png",
        &Shown { frame: &frame, history: &history, fields: &[("type", "softr"), ("truePeak", "on")], ..Shown::default() },
        true,
    );
}
