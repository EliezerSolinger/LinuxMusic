//! F6g: CPU cost of the software-drawn live items (Canvas f32 -> RenderImage), per frame, release build.
use std::time::Instant;

use lm_gui_plugins::{rackkit, rackkit_extra, raster::{Canvas, Rgba}};

fn bench<F: FnMut() -> usize>(name: &str, mut f: F) {
    for _ in 0..50 {
        std::hint::black_box(f());
    }
    let mut times = Vec::new();
    for _ in 0..400 {
        let t = Instant::now();
        std::hint::black_box(f());
        times.push(t.elapsed().as_secs_f64() * 1e6);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "{name:<58} median {:>9.1} us   p90 {:>9.1} us   min {:>9.1} us",
        times[times.len() / 2],
        times[times.len() * 9 / 10],
        times[0]
    );
}

fn main() {
    for scale in [1.0f32, 2.0] {
        println!("--- scale {scale} ---");
        let mut d = 0.0f32;
        // needle_meter, 96x170 logical (as rack/maletomp.rs), bezel radius 40
        bench(&format!("needle_meter 96x170 draw only (x{scale})"), || {
            d = (d + 0.013) % 1.0;
            let mut c = Canvas::new(96.0, 170.0, scale);
            rackkit_extra::needle_meter(&mut c, 48.0, 85.0, 40.0, d, 0xE8DCB0, "VU", 0.8);
            1
        });
        bench(&format!("needle_meter 96x170 draw + into_image (x{scale})"), || {
            d = (d + 0.013) % 1.0;
            let mut c = Canvas::new(96.0, 170.0, scale);
            rackkit_extra::needle_meter(&mut c, 48.0, 85.0, 40.0, d, 0xE8DCB0, "VU", 0.8);
            std::sync::Arc::strong_count(&c.into_image())
        });
        bench(&format!("vu() 84x150 draw + into_image (x{scale})"), || {
            d = (d + 0.013) % 1.0;
            let mut c = Canvas::new(84.0, 150.0, scale);
            rackkit::vu(&mut c, 2.0, 2.0, 80.0, 146.0, d, 0xE8DCB0, "VU", 0.8);
            std::sync::Arc::strong_count(&c.into_image())
        });
        bench(&format!("led_bar vertical 12x120, 20 seg, draw + into_image (x{scale})"), || {
            d = (d + 0.013) % 1.0;
            let mut c = Canvas::new(12.0, 120.0, scale);
            rackkit::led_bar(&mut c, 0.0, 0.0, 12.0, 120.0, 20, d, 0.6, 0.85);
            std::sync::Arc::strong_count(&c.into_image())
        });
        // Equivalent of draw_waterfall (spectrumanalyzer.rs:392): 96x256 cells of fill_rect on 540x170.
        bench(&format!("waterfall-equivalent 24576 fill_rect 540x170 + into_image (x{scale})"), || {
            d = (d + 0.013) % 1.0;
            let mut c = Canvas::new(540.0, 170.0, scale);
            let (x, y, w, h) = (26.0f32, 1.0f32, 540.0 - 52.0, 170.0 - 3.0);
            c.fill_rect(x, y, w, h, Rgba::rgb(0, 0, 0));
            for j in 0..256usize {
                let (y0, y1) = ((y + h * j as f32 / 256.0).floor(), (y + h * (j + 1) as f32 / 256.0).floor());
                for i in 0..96usize {
                    let (x0, x1) = ((x + w * i as f32 / 96.0).floor(), (x + w * (i + 1) as f32 / 96.0).floor());
                    let v = (((i * 7 + j * 13) as f32 * 0.01 + d).fract() * 255.0) as u8;
                    c.fill_rect(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0), Rgba::rgb(v, 255 - v, 90));
                }
            }
            std::sync::Arc::strong_count(&c.into_image())
        });
    }
}
