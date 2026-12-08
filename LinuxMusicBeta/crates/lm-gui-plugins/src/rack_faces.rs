//! The rack faces against the real plugins: every control of a face is on a parameter the plugin has, the face is a
//! rack unit, and its picture is saved to be looked at (`LM_RACK_FACES=<dir>`, else the system's temporary
//! directory, `lm-rack-faces/<plugin>.png`).

use crate::panels::rack::FACES;
use crate::rackkit;
use crate::spec::{Kind, Target};

/// The parameters of the program's effects: (key, default, min, max) by plugin
fn params_of(plugin: &str) -> Vec<(&'static str, f64, f64, f64)> {
    let all = lm_plugins_effects::ALL
        .iter()
        .chain(lm_plugins_analog::ALL.iter())
        .copied()
        .chain([&lm_plugins_ampandir::DESCRIPTOR]);
    let d = all.into_iter().find(|d| d.id == plugin).unwrap_or_else(|| panic!("{plugin}: not a plugin of the program"));
    d.schema().params.iter().map(|p| (p.key, p.def, p.min, p.max)).collect()
}

#[test]
fn rack_faces() {
    let dir = std::env::var("LM_RACK_FACES")
        .map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), std::path::PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    for (plugin, face) in FACES {
        let face = face();
        assert_eq!(face.plugin, *plugin);
        assert!(crate::rack_format_of(face.size).is_some(), "{plugin}: a face is a rack unit ({:?})", face.size);
        let params = params_of(plugin);
        // every control that moves something moves a parameter of the plugin
        for c in &face.controls {
            if c.is_decoration() {
                continue;
            }
            match c.target() {
                Target::Param(key) => assert!(params.iter().any(|p| p.0 == key), "{plugin}: no parameter {key:?}"),
                Target::Field(_) => {}
            }
            // inside the plate
            let (w, h) = c.size();
            assert!(c.x >= 0.0 && c.y >= 0.0 && c.x + w <= face.size.0 && c.y + h <= face.size.1, "{plugin}: {} is off the plate", c.id);
        }
        // what a surface reads is a parameter too
        for c in &face.controls {
            if let Kind::Surface(s) = &c.kind {
                for key in s.reads {
                    assert!(params.iter().any(|p| p.0 == *key), "{plugin}: reads no parameter {key:?}");
                }
            }
        }
        let of = |key: &str| {
            let p = params.iter().find(|p| p.0 == key).unwrap_or_else(|| panic!("{plugin}: draws from no parameter {key:?}"));
            (p.1, p.2, p.3)
        };
        // at rest (the defaults, no signal), then at work (the knobs turned, the switches on, a loud live frame)
        let rest = rackkit::preview(face, &of, &[], 2.0);
        rest.save_png(dir.join(format!("{plugin}.png")).to_str().unwrap());
        let busy = |key: &str| {
            let (_, lo, hi) = of(key);
            (lo + (hi - lo) * 0.8, lo, hi)
        };
        let frame = [0.5f32, 0.35, 0.4, 0.3, 0.45, 0.5, 0.6, 0.2];
        let work = rackkit::preview(face, &busy, &frame, 2.0);
        work.save_png(dir.join(format!("{plugin}-work.png")).to_str().unwrap());
    }
}
