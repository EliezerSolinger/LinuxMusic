//! The Jazz Bass V bench: draws the instrument at 2x and saves it as `jazz_bass_v.png` in the pictures' directory
//! (`$LM_RACK_FACES`, else the system's temporary directory, `lm-rack-faces/`).
//!
//! ```text
//! cargo run -q -p lm-rack-face-dev --bin jazz_bass_v
//! ```

#[allow(clippy::print_stdout)]
fn main() {
    let path = lm_rack_face_dev::pictures_dir().join("jazz_bass_v.png");
    lm_gui_plugins::instruments::jazz_bass_v::render(2.0).to_canvas().save_png(&path.to_string_lossy());
    println!("saved {}", path.display());
}
