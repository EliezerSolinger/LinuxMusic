//! The Hofner 500/1 bench: draws the instrument at 2x and saves it as `hofner_500_1.png` in the pictures' directory
//! (`$LM_RACK_FACES`, else the system's temporary directory, `lm-rack-faces/`).
//!
//! ```text
//! cargo run -q -p lm-rack-face-dev --bin hofner_500_1
//! ```

#[allow(clippy::print_stdout)]
fn main() {
    let path = lm_rack_face_dev::pictures_dir().join("hofner_500_1.png");
    lm_gui_plugins::instruments::hofner_500_1::render(2.0).to_canvas().save_png(&path.to_string_lossy());
    println!("saved {}", path.display());
}
