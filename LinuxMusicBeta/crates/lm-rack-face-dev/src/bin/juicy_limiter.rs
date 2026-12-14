//! The bench of Juicy Limiter's rack face: checks the face against its plugin, then saves its pictures with a synthetic
//! drum loop limited by the unit's laws (`lm_rack_face_dev::juicy`): the rest, the work of every tab, the transfer
//! curve while the threshold moves, and the paused screen. `LM_RACK_FACES=<dir> cargo run -q -p lm-rack-face-dev --bin
//! juicy_limiter`

pub use lm_gui_plugins::{RackWidth, analogwidgets, i18n, rack_size, rackkit, raster, spec, widgets};

#[path = "../../../lm-gui-plugins/src/panels/rack/juicy_limiter.rs"]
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
    // the parameters at rest, or at 80 % of their ranges (the work)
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
    let history = juicy::limiter_history(6.0, 0.03);
    let frame = history.last().map(|(_, f)| f.clone()).unwrap_or_default();
    let save = |name: &str, shown: &Shown<'_>, busy: bool| {
        let path = dir.join(name);
        let f = of(busy);
        preview_shown(&face::FACE, &f, shown, zoom).save_png(&path.to_string_lossy());
        println!("saved {}", path.display());
    };
    save("juicy-limiter.png", &Shown::default(), false);
    let live = Shown { view: 0, frame: &frame, history: &history, ..Shown::default() };
    save("juicy-limiter-work.png", &live, true);
    save("juicy-limiter-limit.png", &Shown { view: 1, ..live }, true);
    save("juicy-limiter-gate.png", &Shown { view: 2, ..live }, true);
    let dragging = Shown { dragging: Some("compThresh"), ..live };
    save("juicy-limiter-transfer.png", &dragging, true);
    let locals = [("pause", 1.0)];
    save("juicy-limiter-paused.png", &Shown { locals: &locals, ..live }, true);
}
