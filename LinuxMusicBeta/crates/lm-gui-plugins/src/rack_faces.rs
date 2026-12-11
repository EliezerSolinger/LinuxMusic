//! The rack faces against the real plugins: every face of the registry passes the kit's checks
//! ([`crate::rackkit::check`]) with its plugin's parameters, and its pictures are saved to be looked at
//! (`LM_RACK_FACES=<dir>`, else the system's temporary directory, `lm-rack-faces/`).

use crate::panels::rack::FACES;
use crate::rackkit;

/// The parameters of the program's effects: (key, default, min, max)
fn params_of(plugin: &str) -> Vec<(&'static str, f64, f64, f64)> {
    let all = lm_plugins_effects::ALL
        .iter()
        .chain(lm_plugins_analog::ALL.iter())
        .copied()
        .chain([&lm_plugins_ampandir::DESCRIPTOR, &lm_plugins_amplifikation::DESCRIPTOR])
        .chain(lm_plugins_amplifikation::PEDALS.iter().copied())
        .chain(lm_plugins_guitarix::ALL.iter().map(|(_, d)| *d));
    let d = all.into_iter().find(|d| d.id == plugin).unwrap_or_else(|| panic!("{plugin}: not a plugin of the program"));
    d.schema().params.iter().map(|p| (p.key, p.def, p.min, p.max)).collect()
}

#[test]
fn rack_faces() {
    let dir = std::env::var("LM_RACK_FACES")
        .map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), std::path::PathBuf::from);
    std::fs::create_dir_all(&dir).unwrap();
    let mut seen = Vec::new();
    for (plugin, face) in FACES {
        assert!(!seen.contains(plugin), "{plugin}: listed twice");
        seen.push(*plugin);
        let params = params_of(plugin);
        if let Err(problems) = rackkit::check(face(), plugin, &params) {
            panic!("{plugin}:\n  {}", problems.join("\n  "));
        }
        rackkit::save_pictures(face(), &params, &dir);
    }
}
