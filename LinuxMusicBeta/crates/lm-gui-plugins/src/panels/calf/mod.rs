//! The faces of the Calf Studio Gear units, drawn from Calf's own GUI description: every unit's layout is the XML of
//! `gui/gui/<unit>.xml` (embedded), packed as GTK packs it ([`layout`]), its widgets drawn as Calf's code draws
//! them ([`draw`]) over Calf's plate and ears, and the whole set as one rack unit scaled to the rack's width.
//!
//! To give a new Calf port its face: nothing, when its id is `calf-<unit>` (the unit's id in `gui/gui/`), its
//! parameters keep Calf's names (`metadata.cpp`), a parameter that is a list of choices is a choice field whose keys
//! are the choices' texts in lower case without punctuation (or a line in [`build::KEY_OVERRIDES`]), its live
//! frame is the unit's output parameters in Calf's order (the meters, then the clip lights...), and a parameter the
//! GUI shows that the port leaves out is a line in [`build::NOT_PORTED`].
//!
//! Layout: `xml` (the language), `params` (Calf's parameter descriptions and conversions), `layout` (GTK's packing
//! and the widgets' natural sizes), `reg` (what each surface stands for), `draw` (the widgets), `graphs` (what a unit
//! draws on its LCD screens), `build` (the face), `images` (the embedded style).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use crate::spec::PanelSpec;

pub mod build;
pub mod draw;
pub mod graphs;
pub mod graphs_dsp;
pub mod graphs_dyn;
pub mod graphs_freq;
pub mod graphs_mod;
pub mod graphs_wave;
pub mod images;
pub mod layout;
pub mod params;
pub mod reg;
pub mod xml;

#[cfg(test)]
mod tests;

/// The face of a Calf plugin (`calf-<unit>`), `None` for another plugin or a Calf unit without a description
pub fn calf_face(plugin: &str) -> Option<&'static PanelSpec> {
    Some(&face_of(plugin)?.spec)
}

/// Where the rack's bypass switch goes on the face of a Calf plugin (its centre, in the face's pixels)
pub fn calf_power(plugin: &str) -> Option<(f32, f32)> {
    face_of(plugin)?.power
}

static FACES: LazyLock<Mutex<HashMap<String, Option<&'static build::Face>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The unit name Calf's GUI files use for a port's id where the two differ (the id follows the LADSPA label)
fn calf_unit(id: &str) -> &str {
    match id {
        "equalizer5band" => "eq5",
        "equalizer8band" => "eq8",
        "equalizer12band" => "eq12",
        "equalizer30band" => "eq30",
        "compensationdelay" => "compdelay",
        "stereotools" => "stereo",
        "monoinput" => "mono",
        "xover2band" => "xover2",
        "xover3band" => "xover3",
        "xover4band" => "xover4",
        other => other,
    }
}

fn face_of(plugin: &str) -> Option<&'static build::Face> {
    let id = calf_unit(plugin.strip_prefix("calf-")?);
    let mut faces = FACES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(f) = faces.get(plugin) {
        return *f;
    }
    let built = unit_xml(id).map(|(unit, xml)| {
        let plugin: &'static str = Box::leak(plugin.to_owned().into_boxed_str());
        &*Box::leak(Box::new(build::build(plugin, unit, &xml)))
    });
    faces.insert(plugin.to_owned(), built);
    built
}

/// A unit's description and its parsed XML
pub fn unit_xml(id: &str) -> Option<(&'static params::Unit, xml::Node)> {
    let unit = params::unit(id)?;
    let src = images::XMLS.iter().find(|(n, _)| *n == id)?.1;
    let node = xml::parse(src).ok()?;
    Some((unit, node))
}

/// The Calf units that have a GUI description
pub fn units() -> impl Iterator<Item = &'static str> {
    images::XMLS.iter().map(|(n, _)| *n)
}
