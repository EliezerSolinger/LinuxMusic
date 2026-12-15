//! The preferences' tree: every key the interface writes exists, and files from before keep their values.

use lm_session::prefs::Preferences;
use lm_state::{PathStep, Value};

fn key(p: &[&str]) -> Vec<PathStep> {
    p.iter().map(|k| PathStep::key(k)).collect()
}

#[test]
fn every_key_the_settings_screen_writes_is_in_the_defaults() {
    let mut prefs = Preferences::in_memory();
    for (path, value) in [
        (&["general", "reopenLast"][..], Value::bool(true)),
        (&["interface", "tooltips"], Value::bool(false)),
        (&["recording", "lanes"], Value::bool(false)),
        (&["folders", "soundfont"], Value::text("/x.sf2")),
        (&["backup", "autosaveMinutes"], Value::int(0)),
        (&["plugins", "windowsOnTop"], Value::bool(true)),
    ] {
        prefs.set(&key(path), value).unwrap();
    }
    assert_eq!(prefs.bool(&["general", "reopenLast"]), Some(true));
    assert_eq!(prefs.int(&["backup", "autosaveMinutes"]), Some(0));
}

#[test]
fn a_file_from_before_keeps_the_moved_values() {
    let dir = std::env::temp_dir().join(format!("lm-prefs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("preferences.json");
    std::fs::write(&file, r#"{"allowedFolders": ["/a"], "autosaveSeconds": 300}"#).unwrap();
    let (prefs, error) = Preferences::load(file);
    assert!(error.is_none());
    let allowed: Vec<_> = prefs.get(&["folders", "allowed"]).unwrap().items().filter_map(Value::as_text).collect();
    assert_eq!(allowed, ["/a"]);
    assert_eq!(prefs.int(&["backup", "autosaveMinutes"]), Some(5));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_removed_light_mode_keys_are_dropped_on_loading() {
    // `interface.lightMode` (the settings row) and `display.light` (what the pace read) are gone: there is no light
    // mode, the program is light by itself. A file written before loses both and keeps everything else of its
    // sections; the screen can no longer write them.
    let dir = std::env::temp_dir().join(format!("lm-prefs-light-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("preferences.json");
    std::fs::write(
        &file,
        r#"{"interface": {"lightMode": "on", "tooltips": false}, "display": {"light": "on"}}"#,
    )
    .unwrap();
    let (mut prefs, error) = Preferences::load(file);
    assert!(error.is_none());
    assert!(prefs.get(&["interface", "lightMode"]).is_none());
    assert!(prefs.get(&["display"]).is_none());
    assert_eq!(prefs.bool(&["interface", "tooltips"]), Some(false), "the rest of the section is kept");
    let written = lm_state::to_json_compact(prefs.tree()).unwrap_or_default();
    assert!(!written.contains("lightMode") && !written.contains("light\""), "{written}");
    assert!(prefs.set(&key(&["interface", "lightMode"]), Value::text("on")).is_err());
    std::fs::remove_dir_all(dir).ok();
}
