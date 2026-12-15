//! Hashes the source of the loop design (`resonate/{loss,dispersion,waveguide}.rs`) into `LM_DESIGN_SOURCE_HASH`.
//!
//! The design tables kept on disk are keyed by `DESIGN_VERSION`, which a person bumps when the design changes. In a
//! development build that is one thing too many to remember: editing `loss.rs` and running a test would serve the tables
//! the old code made. A development build therefore adds this hash to the key of the tables it keeps in the folder (a
//! release build, whose tables are the shipped ones and the folder's, keeps `DESIGN_VERSION` alone).

use std::path::Path;

fn fnv64(bytes: &[u8], mut h: u64) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn main() {
    let dir = Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir")).join("src/resonate");
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for name in ["loss.rs", "dispersion.rs", "waveguide.rs"] {
        let path = dir.join(name);
        println!("cargo:rerun-if-changed={}", path.display());
        h = fnv64(&std::fs::read(&path).unwrap_or_default(), h);
    }
    println!("cargo:rustc-env=LM_DESIGN_SOURCE_HASH={h:016x}");
}
