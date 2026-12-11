//! The Precision Bass bench: draws the instrument at 2x and saves it as `precision_bass.png` in the pictures' directory
//! (`$LM_RACK_FACES`, else the system's temporary directory, `lm-rack-faces/`).
//!
//! ```text
//! cargo run -q -p lm-rack-face-dev --bin precision_bass
//! ```

#[allow(clippy::print_stdout)]
fn main() {
    let path = lm_rack_face_dev::pictures_dir().join("precision_bass.png");
    lm_gui_plugins::instruments::precision_bass::render(2.0).to_canvas().save_png(&path.to_string_lossy());
    println!("saved {}", path.display());
}
