# Faithful panel brief (real classic units)

User decision: the faces of the classics are the REAL look of the unit (not an invented brand), as the existing faithful
panels are: Pultec MEQ-5/EQP-1A/EQH-2/HLF-3C, Fairchild 670, LA-2A, 1176, dbx 160X, EMT 140, Fender 6G15.
Read first: crates/lm-gui-plugins/src/panels/pultec_meq5.rs and assets-src/pultec-meq5/faceplate.py (a 3U EQ panel), and
panels/fairchild670.rs + assets-src/fairchild670/faceplate.py (an 8U with meters), panels/urei1176.rs and
panels/la2a.rs for compressors with a needle meter, the generated assets (crates/lm-gui-plugins/assets/<id>/), the
`analogwidgets.rs` knobs (AnalogKnob styles: add new styles additively when the real knob differs), `asset!`, how the
panel is registered (panels/mod.rs, lib.rs `rack_size` table around line 267, rack_faces/tests, lm-gui-plugins tests),
and `git log --stat` of the commit that added the Fairchild/TS808 panel to see every place a face is wired.

Method (as in the existing faceplate.py files): find photographs of the real unit with a FREE license (Wikimedia Commons CC0 /
CC BY / CC BY-SA; cite title and license in the script's docstring; if only CC BY(-SA), keep the attribution in the
docstring) and the manufacturer's own manual/brochure diagrams for layout and legends; MEASURE the layout from them and
REDRAW it in vector (ImageMagick MVG via the Python script, 2x supersampled, wrapped in SVG as the others do): plate
colour and finish, screws, the engraved legends and scales exactly as on the unit (the real model name and the maker's
name as engraved text in a matching typeface are fine, as the existing panels do ("PULTEC"); do NOT embed or trace
photographs as raster/vector copies, and do NOT reproduce a manufacturer's logo artwork beyond engraved wordmark text),
knobs (position, size, pointer or skirt style, detents/steps exactly as the real unit: stepped selectors with the real
labels/values in the real positions), switches, VU/GR meters (only if the plugin publishes a live display frame: read the
plugin's `display` and the docs entry; otherwise static scale only where the real unit has a meter, and say so),
LEDs. Each control binds to the plugin's real parameter keys (read the plugin in crates/lm-plugins-analog/src/<id>.rs
and the docs/analogicos.md entry); stepped params map to selector positions; dB params to knob ranges. Rack size as the real unit
(1U/2U/3U..., width per the real unit; API 500-series modules are 1/4 or 1/2 width? check and choose the nearest the rack grid
supports, and document the choice). A back view/flip is NOT required unless the existing sibling panels have one for a
reason (the program's choices): follow the closest sibling.
Deliverables: assets-src/<id>/faceplate.py, generated assets, panels/<id>.rs, registration in every place the siblings are
wired (panels/mod.rs, rack table, face registry/tests, locale strings if panels use them), the lm-gui-plugins tests
passing (including the face checks that compare panel parameters with the plugin's schema), a picture of the result
saved by the face tests/bench (crates/lm-rack-face-dev or the test's LM_RACK_FACES dir) and LOOK at it (Read the PNG) and
fix what looks wrong; an entry/line in docs/analogicos.md where the unit's entry is ("Face: ...", sources/licenses).
Rules: work in /private/tmp/claude-501/wt/analog-eq/LinuxMusicBeta (CARGO_TARGET_DIR=/private/tmp/claude-501/wt/analog-eq-target,
cargo --release). The registration of the plugins themselves (ALL, categories, browser) is already in the tree; do not redo it.
Other agents draw other faces in the same tree: shared files only with small additive edits, re-read before editing.
Commit ONLY your own files by path, message ending `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`; do not push.
Disk is nearly full: delete outputs after reading. No workarounds: report what is not faithful and why. Final report:
sources and licenses, sizes, what is drawn live, the picture you looked at, unresolved.
