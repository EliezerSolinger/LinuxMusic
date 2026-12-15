#!/usr/bin/env python3
"""The program runs on baseline x86-64 (docs/cliente-leve.md, section 8): the thin client's target, a 2012 AMD E1-1200
(Bobcat), has no SSE4.1, no AVX, no FMA, no BMI and no F16C. Nothing in the workspace may need them without asking the
CPU first.

This fails when:
  - a build file (`.cargo/config*.toml`, `Cargo.toml`, `build.rs`, a script of the CI or the build scripts) sets
    `target-cpu`, `target-feature` or a C/C++ `-march`/`-mavx*`/`-msse4*`/`-mfma`/`-mbmi*`/`-mpopcnt`/`-mf16c` flag;
  - a Rust file of a crate uses `#[target_feature(...)]`, `cfg(target_feature = "<newer than SSE2>")` or the x86
    intrinsics (`core::arch::x86*`, `std::arch::x86*`) without `is_x86_feature_detected!` in the same file (a
    function that is only called after the runtime check is the way to use them);
  - a line is not meant for the check by saying `baseline-ok` in a comment on it (with the reason beside it).

Vendored C/C++ (`vendor/` folders) is the library's own and is built by the crate's build.rs, which this check reads.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

sys.stdout.reconfigure(line_buffering=True)  # keep stdout and stderr in order in the CI log
sys.dont_write_bytecode = True  # no __pycache__ in the source tree
sys.path.insert(0, str(Path(__file__).resolve().parent))
import workspace  # noqa: E402

ROOT = workspace.WORKSPACE
NEWER = r"(ssse3|sse3|sse4[._0-9a]*|avx[0-9a-z_]*|fma|bmi[12]?|popcnt|f16c|lzcnt|movbe|pclmulqdq|aes|sha|vaes|xsave)"

BUILD_FLAGS = [
    re.compile(r"target[-_]cpu"),
    re.compile(r"target[-_]feature"),
    re.compile(r"-march="),
    re.compile(r"-m(avx[0-9a-z]*|sse4[._0-9a]*|ssse3|fma|bmi[12]?|popcnt|f16c|lzcnt|movbe)\b"),
]
RUST_NEEDS_CHECK = [
    re.compile(r"#\[\s*target_feature"),
    re.compile(r"target_feature\s*=\s*\"" + NEWER + r"\""),
    re.compile(r"\b(core|std)::arch::x86(_64)?\b"),
    re.compile(r"\b_mm(256|512)?_[a-z0-9_]+\("),
]
DETECT = re.compile(r"is_x86_feature_detected!|is_x86_feature_detected\b")
SKIP_DIRS = {"target", ".git", "vendor", "node_modules", "prototypes", "legado", "research_notes"}


def files(patterns: list[str]) -> list[Path]:
    out = []
    for pattern in patterns:
        for p in ROOT.rglob(pattern):
            if not any(part in SKIP_DIRS for part in p.relative_to(ROOT).parts) and p.is_file():
                out.append(p)
    return sorted(set(out))


def code_lines(path: Path, comment: str):
    """(number, line) of the lines that are not a whole-line comment and do not carry `baseline-ok`"""
    for n, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
        s = line.strip()
        if s.startswith(comment) or "baseline-ok" in line:
            continue
        yield n, line


def main() -> int:
    failures: list[str] = []
    # 1. build configuration
    builds = files(["build.rs", "config.toml", "config", "Cargo.toml", "*.sh"])
    builds = [p for p in builds if p.suffix in ("", ".rs", ".toml", ".sh")]
    for path in builds:
        if path.name == "config" and path.parent.name != ".cargo":
            continue
        comment = "//" if path.suffix == ".rs" else "#"
        for n, line in code_lines(path, comment):
            if any(rx.search(line) for rx in BUILD_FLAGS):
                failures.append(f"{path.relative_to(ROOT)}:{n}: {line.strip()}")
    # the `.cargo/config` files above the workspace count too (the build uses them)
    for parent in [ROOT, *ROOT.parents]:
        for name in ("config.toml", "config"):
            cfg = parent / ".cargo" / name
            if cfg.is_file():
                for n, line in code_lines(cfg, "#"):
                    if any(rx.search(line) for rx in BUILD_FLAGS):
                        failures.append(f"{cfg}:{n}: {line.strip()}")
    # 2. Rust sources
    for path in files(["*.rs"]):
        if path.name == "build.rs":
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        detects = bool(DETECT.search(text))
        for n, line in code_lines(path, "//"):
            if any(rx.search(line) for rx in RUST_NEEDS_CHECK) and not detects:
                failures.append(f"{path.relative_to(ROOT)}:{n}: {line.strip()} (no is_x86_feature_detected! in the file)")
    if failures:
        print("The program must run on baseline x86-64 (no SSE4.1, AVX, FMA, BMI on the thin client's CPU):")
        for f in failures:
            print("  " + f)
        print("Detect the feature at run time (is_x86_feature_detected!) and keep a baseline path, or mark the line "
              "`baseline-ok` with the reason (docs/cliente-leve.md, section 8).")
        return 1
    print(f"baseline x86-64: {len(builds)} build files and the Rust sources are clean")
    return 0


if __name__ == "__main__":
    sys.exit(main())
