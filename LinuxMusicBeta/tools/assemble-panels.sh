#!/bin/sh
# Assembles each panel's face: fill colour, the background art (SVG/PNG) and the live controls over it, at 1x and 2x,
# default and extreme control sets.  Usage: tools/assemble-panels.sh <out-folder> [id,id,...]
set -e
out=${1:?out folder}; only=${2:-}
layers="$out/layers"; mkdir -p "$layers" "$out"
cd "$(dirname "$0")/.."
env LM_PANEL_LAYERS=1 LM_PANEL_SNAPSHOTS="$layers" LM_PANEL_ONLY="$only" \
  cargo test -p lm-gui-plugins --lib tests_data::snapshots -- --exact >/dev/null
for meta in "$layers"/*.meta; do
  id=$(basename "$meta" .meta); read w h fill < "$meta"
  for set in default extreme; do for s in 1 2; do
    W=$((w*s)); H=$((h*s))
    bg=$(ls "$layers/$id.bg."* 2>/dev/null | head -1)
    if [ -n "$bg" ]; then
      magick -size ${W}x${H} "xc:#$fill" \( -background none -density $((72*s*2)) "$bg" -resize ${W}x${H}! \) -compose over -composite \
        "$layers/$id.$set@${s}x.png" -compose over -composite "$out/$id.$set@${s}x.png"
    else
      magick -size ${W}x${H} "xc:#$fill" "$layers/$id.$set@${s}x.png" -compose over -composite "$out/$id.$set@${s}x.png"
    fi
  done; done
done
