#!/usr/bin/env bash
# Removes old build artifacts from a Cargo target directory, in the spirit of cargo-sweep (not a dependency: nothing
# is installed). Dev-time only; it is not part of the program.
#
# Usage: tools/clean-stale-builds.sh [--days N] [--apply] <target dir>
#
#   --days N   an artifact counts as stale when its mtime is more than N days old (default 14)
#   --apply    delete. Without it the script only lists what it would delete, with the sizes (dry run, the default)
#
# What is swept, in every profile directory of the target (debug/, release/, ...): the entries of deps/ (objects,
# rlibs, test binaries, .dSYM folders), and the entries of .fingerprint/, build/ and incremental/. Top-level binaries
# of a profile (target/debug/lm-headless) are kept, and so are the directories cargo needs to find them again.
# Cargo rebuilds whatever was swept, so nothing is lost but time.
#
# Never touches a target directory that a process has open: if `lsof` lists any open file under it (a cargo or rustc
# running on it), the script stops for that target and deletes nothing.
set -euo pipefail

days=14
apply=0
target=""
while [ $# -gt 0 ]; do
    case "$1" in
        --days) days="${2:?--days needs a number}"; shift 2 ;;
        --apply) apply=1; shift ;;
        -h|--help) sed -n '2,18p' "$0"; exit 0 ;;
        -*) echo "unknown option: $1" >&2; exit 2 ;;
        *) target="$1"; shift ;;
    esac
done
[ -n "$target" ] || { echo "usage: $0 [--days N] [--apply] <target dir>" >&2; exit 2; }
[ -d "$target" ] || { echo "not a directory: $target" >&2; exit 2; }
target="$(cd "$target" && pwd -P)"

# A running cargo or rustc on this target: lsof lists its open files under the directory.
if command -v lsof >/dev/null 2>&1; then
    if lsof +D "$target" >/dev/null 2>&1; then
        echo "refusing: files under $target are open (a build is running on it); nothing deleted" >&2
        exit 1
    fi
else
    echo "refusing: lsof is needed to check for a running build; nothing deleted" >&2
    exit 1
fi

candidates="$(mktemp)"
trap 'rm -f "$candidates"' EXIT

for profile in "$target"/*/; do
    [ -d "$profile" ] || continue
    profile="${profile%/}"
    for sub in deps .fingerprint build incremental; do
        dir="$profile/$sub"
        [ -d "$dir" ] || continue
        # deps: any entry (files, .dSYM folders); the others: their per-package folders
        find "$dir" -mindepth 1 -maxdepth 1 -mtime +"$days" -print >> "$candidates"
    done
done

count="$(wc -l < "$candidates" | tr -d ' ')"
if [ "$count" -eq 0 ]; then
    echo "nothing older than $days days in $target"
    exit 0
fi

total_kb=0
while IFS= read -r entry; do
    kb="$(du -sk "$entry" 2>/dev/null | cut -f1)"
    total_kb=$((total_kb + ${kb:-0}))
done < "$candidates"
mb=$((total_kb / 1024))

if [ "$apply" -eq 1 ]; then
    while IFS= read -r entry; do
        rm -rf -- "$entry"
    done < "$candidates"
    echo "deleted $count entries older than $days days from $target (${mb} MB)"
else
    cut -c1-200 "$candidates"
    echo "dry run: $count entries older than $days days in $target (${mb} MB); add --apply to delete"
fi
