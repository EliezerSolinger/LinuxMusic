//! The Siodoni two-string bench: draws the instrument at 2x and saves it as `siodoni_2.png` in the pictures' directory
//! (`$LM_RACK_FACES`, else the system's temporary directory, `lm-rack-faces/`).
//!
//! ```text
//! cargo run -q -p lm-rack-face-dev --bin siodoni_2
//! ```

#[allow(clippy::print_stdout)]
fn main() {
    let path = lm_rack_face_dev::pictures_dir().join("siodoni_2.png");
    lm_gui_plugins::instruments::siodoni_2::render(2.0).to_canvas().save_png(&path.to_string_lossy());
    println!("saved {}", path.display());
}
