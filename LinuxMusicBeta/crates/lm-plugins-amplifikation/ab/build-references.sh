#!/bin/sh
# Builds legacy-harness against the legacy model's own sources (legado/plugins/AmplifikationLite/AmpLiteDsp.cpp,
# AmpLiteData.h and the AmpAndIr convolver, unchanged) and writes the A/B references of Amplifikation Lite:
# `reference/<case>.f32` for each case of cases.json. Needs a C++20 compiler, fftw3f and libsamplerate (Homebrew:
# `brew install fftw libsamplerate`). The legacy program itself is not needed (the harness has no Qt).
# Usage: crates/lm-plugins-amplifikation/ab/build-references.sh
# From a worktree without legado/: LEGACY_ROOT=/Users/castrot1/Desktop/LinuxMusic crates/lm-plugins-amplifikation/ab/...
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=${LEGACY_ROOT:-$(cd "$here/../../../.." && pwd)}
legacy="$root/legado/plugins/AmplifikationLite"
prefix=${BREW_PREFIX:-/opt/homebrew}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
${CXX:-clang++} -std=c++20 -O2 -ffp-contract=off -I"$legacy" -I"$prefix/include" \
	"$here/legacy-harness.cpp" "$legacy/AmpLiteDsp.cpp" "$root/legado/plugins/AmpAndIr/Convolver.cpp" \
	-L"$prefix/lib" -lfftw3f -lsamplerate -o "$work/legacy-harness"
mkdir -p "$here/reference"
"$work/legacy-harness" "$here/cases.json" "$here/reference"
