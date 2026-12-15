//! The build id: a hash of the sources of every crate whose code decides what the two ends say to each other (the protocol,
//! the port, the state and document model, the session). Two binaries built from the same sources have the same id, and
//! a binary built from other sources (a `lm-headless` left from before the last change) has another: the interface refuses
//! to talk to it with a clear error instead of failing in the middle of a session. Plain std, no new dependency.

use std::path::Path;

fn walk(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, files);
        } else if p.extension().is_some_and(|x| x == "rs" || x == "toml") {
            files.push(p);
        }
    }
}

fn main() {
    let manifest = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let crates = manifest.parent().expect("crates folder").to_path_buf();
    let mut files = Vec::new();
    for c in ["lm-remote", "lm-port", "lm-state", "lm-doc", "lm-session", "lm-base"] {
        let dir = crates.join(c);
        println!("cargo:rerun-if-changed={}", dir.join("src").display());
        println!("cargo:rerun-if-changed={}", dir.join("Cargo.toml").display());
        walk(&dir.join("src"), &mut files);
        files.push(dir.join("Cargo.toml"));
    }
    files.sort();
    // FNV-1a over the relative path and the bytes of every file
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    };
    for f in &files {
        eat(f.strip_prefix(&crates).unwrap_or(f).to_string_lossy().as_bytes());
        if let Ok(bytes) = std::fs::read(f) {
            eat(&bytes);
        }
    }
    println!("cargo:rustc-env=LM_BUILD_ID={h:016x}");
}
