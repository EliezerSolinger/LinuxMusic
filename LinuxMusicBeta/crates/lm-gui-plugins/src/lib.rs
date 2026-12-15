//! The native plugins' own panels, faithful to the legacy (interfaces.md, I-22; docs/plugins-visual.md): the
//! registry `plugin id → panel`, the legacy widgets, and one panel per plugin that had its own look.
//!
//! Only the `CorePort`: a panel reads the plugin node in the port's tree, moves its parameters by gestures and
//! `param_write`, its choices and switches by edits, and draws the plugin's live data from `display(node)`. It
//! keeps no pointer to the processor, so it works the same in the client (RemotePort).
//!
//! How the interface hosts a panel (agreed with lm-gui): the instrument window (design 05) and the effect window
//! ask `has_panel(plugin)`; with a panel they show `open(...)` in place of the generic editor, at the panel's
//! fixed size (`panel_size`); without one they show the generic editor. The host is lm-gui's core entity, which
//! implements [`PortHost`].
//!
//! Layout: `assets` (the legacy files, embedded), `raster` (the CPU painter with QPainter's semantics), `widgets`
//! (the LMMS widgets), `spec` (a panel as data), `panel` (the view, the gestures, the menu), `panels/<plugin>.rs`
//! (one per plugin), `i18n` (the texts; the legacy English strings are the keys).

#![forbid(unsafe_code)]

pub mod analogwidgets;
pub mod filepick;
pub mod neve73;
pub mod rackkit;
pub mod rackkit_catalogue;
pub mod rackkit_extra;
pub mod rackkit_instruments;
pub mod rackkit_pedal;
pub mod assets;
pub mod graphs;
pub mod gxwidgets;
pub mod host;
pub mod i18n;
pub mod image_cache;
pub mod instruments;
pub mod pace;
pub mod panel;
pub mod panels;
pub mod raster;
pub mod spec;
pub mod thumbs;
pub mod widgets;
pub mod zynface;

use gpui::{AnyView, App, AppContext, Entity, Window};
use lm_port::NodeId;

pub use host::{Gesture, Gestures, Outcome, PortHost, guard_activation, release_guard};
pub use i18n::set_language;
pub use panel::{PanelEvent, PluginPanel};

/// Whether the plugin has its own panel (else the window shows the generic editor)
pub fn has_panel(plugin: &str) -> bool {
    panels::spec(plugin).is_some() || plugin == zynface::ID
}

/// The panel's fixed size in logical pixels (the legacy view's)
pub fn panel_size(plugin: &str) -> Option<(f32, f32)> {
    if plugin == zynface::ID {
        return Some(zynface::SIZE);
    }
    panels::spec(plugin).map(|s| s.size)
}

/// Where a plugin's panel is shown, by its size
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelPlace {
    /// A few controls in a small panel: drawn in the rack itself, under the effect's row, with nothing to open
    Rack,
    /// In the effects' window, under the effect's card
    Window,
    /// Too large for a dock: in a window of its own
    Popup,
    /// A rack unit ([`rack_format`]): always shown, in the effects' rack, between its ears
    RackUnit,
}

/// A rack unit's panel: 19 inches wide and a whole number of units high, at one scale (482.6 mm and 44.45 mm). A
/// panel says it is one by its size alone ([`rack_size`]); it draws the faceplate between the ears, which the rack
/// draws with their screws
pub const RACK_W: f32 = 760.0;
pub const RACK_U: f32 = 70.0;

/// The width of a rack unit: the rack is a grid of four columns and a unit takes one, two, three or all four
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RackWidth {
    Quarter,
    Half,
    ThreeQuarter,
    Full,
}

impl RackWidth {
    /// All the widths, narrowest first
    pub const ALL: [RackWidth; 4] = [RackWidth::Quarter, RackWidth::Half, RackWidth::ThreeQuarter, RackWidth::Full];

    /// How many of the rack's four columns the width takes
    pub const fn columns(self) -> u8 {
        match self {
            RackWidth::Quarter => 1,
            RackWidth::Half => 2,
            RackWidth::ThreeQuarter => 3,
            RackWidth::Full => 4,
        }
    }

    /// The width in the panel's own pixels
    pub const fn px(self) -> f32 {
        RACK_W / 4.0 * self.columns() as f32
    }

    /// The width that takes `columns` columns (1 to 4)
    pub const fn of_columns(columns: u8) -> Option<RackWidth> {
        match columns {
            1 => Some(RackWidth::Quarter),
            2 => Some(RackWidth::Half),
            3 => Some(RackWidth::ThreeQuarter),
            4 => Some(RackWidth::Full),
            _ => None,
        }
    }
}

/// The size of the panel of a rack unit `units` high
pub const fn rack_size(units: u8, width: RackWidth) -> (f32, f32) {
    (width.px(), units as f32 * RACK_U)
}

/// The rack format of a panel's size: its height in units and its width; `None` for a panel that is not one
pub fn rack_format_of(size: (f32, f32)) -> Option<(u8, RackWidth)> {
    let width = RackWidth::ALL.into_iter().find(|w| w.px() == size.0)?;
    let units = size.1 / RACK_U;
    (units >= 1.0 && units <= 12.0 && units.fract() == 0.0).then_some((units as u8, width))
}

/// Where a rack unit's faceplate has its POWER switch (its centre, in the panel's coordinates): the rack makes it
/// the effect's bypass. `None` for a unit without one
pub fn rack_power(plugin: &str) -> Option<(f32, f32)> {
    match plugin {
        "la2a" => Some((643.0, 145.0)),
        "altec436" => Some(panels::altec436::POWER_SWITCH),
        "gates-sta-level" => Some(panels::gates_sta_level::POWER_SWITCH),
        "maletomp" => Some(panels::rack::maletomp::POWER),
        "gx-ts9sim" => Some(panels::rack::ts9pedal::power()),
        _ => panels::calf::calf_power(plugin),
    }
}

/// The hit area of a unit's POWER switch as the rack's bypass button (centre x, centre y, width, height, in the
/// panel's coordinates): the 28 x 40 px around [`rack_power`], or the unit's own (a pedal's footswitch or plate)
pub fn rack_power_area(plugin: &str) -> Option<(f32, f32, f32, f32)> {
    match plugin {
        "gx-ts9sim" => Some(panels::rack::ts9pedal::power_area()),
        _ => rack_power(plugin).map(|(x, y)| (x, y, 28.0, 40.0)),
    }
}

/// The rack face of a plugin (`panels::rack`): the faceplate the effects' rack shows for it, a rack unit drawn with
/// the [`rackkit`]. A plugin may have a face and a panel: the face has its quick controls and the panel all of them
pub fn rack_face(plugin: &str) -> Option<&'static spec::PanelSpec> {
    panels::rack::face(plugin)
}

/// The rack face of a plugin node as a view, drawn `zoom` times its size
pub fn open_face<H: PortHost>(
    plugin: &str,
    node: NodeId,
    host: Entity<H>,
    zoom: f32,
    cx: &mut App,
) -> Option<Entity<PluginPanel<H>>> {
    let spec = rack_face(plugin)?;
    Some(cx.new(|cx| {
        let mut panel = PluginPanel::new(host, node, spec, cx);
        panel.set_zoom(zoom, cx);
        panel
    }))
}

/// Whether the plugin's rack face is a pedal on a pedalboard tray ([`rackkit::PEDAL_SIZE`]): the pedal is the unit in
/// the rack, and the plugin's own panel (if it has one) is opened from the unit's ear instead of being the unit
pub fn rack_pedal(plugin: &str) -> bool {
    rack_face(plugin).is_some_and(|f| f.size == rackkit::PEDAL_SIZE)
}

/// The rack format of a plugin's panel
pub fn rack_format(plugin: &str) -> Option<(u8, RackWidth)> {
    if rack_pedal(plugin) {
        return None;
    }
    rack_format_of(panel_size(plugin)?)
}

/// The largest panel the rack draws in itself, and the largest one a dock holds
pub const RACK_PANEL: (f32, f32) = (220.0, 130.0);
pub const DOCK_PANEL: (f32, f32) = (430.0, 430.0);

/// Where the plugin's panel is shown; `None` for a plugin without one
pub fn panel_place(plugin: &str) -> Option<PanelPlace> {
    let (w, h) = panel_size(plugin)?;
    if rack_format_of((w, h)).is_some() && !rack_pedal(plugin) {
        return Some(PanelPlace::RackUnit);
    }
    Some(if w <= RACK_PANEL.0 && h <= RACK_PANEL.1 {
        PanelPlace::Rack
    } else if w > DOCK_PANEL.0 || h > DOCK_PANEL.1 {
        PanelPlace::Popup
    } else {
        PanelPlace::Window
    })
}

/// The panel of a plugin node, or `None` for a plugin without one
pub fn open<H: PortHost>(
    plugin: &str,
    node: NodeId,
    host: Entity<H>,
    _window: &mut Window,
    cx: &mut App,
) -> Option<AnyView> {
    let spec = panels::spec(plugin)?;
    Some(cx.new(|cx| PluginPanel::new(host, node, spec, cx)).into())
}

/// The panel as its entity, for a host that subscribes to its [`panel::PanelEvent`]s (the binding window)
pub fn open_entity<H: PortHost>(
    plugin: &str,
    node: NodeId,
    host: Entity<H>,
    cx: &mut App,
) -> Option<Entity<PluginPanel<H>>> {
    let spec = panels::spec(plugin)?;
    Some(cx.new(|cx| PluginPanel::new(host, node, spec, cx)))
}

/// The name of a Guitarix unit (`gx-ts9sim`: "Tube Screamer"), `None` for another plugin
pub fn guitarix_title(plugin: &str) -> Option<&'static str> {
    panels::guitarix::title(plugin)
}

/// The plugins that have a panel, in the registry's order
pub fn plugins_with_panels() -> Vec<&'static str> {
    panels::ALL.iter().map(|(id, _)| *id).chain(panels::guitarix::ids()).collect()
}

// the views' tests find controls by `debug_selector`, which GPUI records only with debug assertions
#[cfg(all(test, debug_assertions))]
mod tests;
#[cfg(test)]
mod tests_data;

#[cfg(test)]
mod rack_faces;

#[cfg(test)]
mod rack_tests {
    use super::*;

    /// A panel is a rack unit by its size alone: the rack's width (or half of it) and whole units
    #[test]
    fn a_rack_unit_is_known_by_its_size() {
        assert_eq!(rack_format_of(rack_size(3, RackWidth::Full)), Some((3, RackWidth::Full)));
        assert_eq!(rack_format_of(rack_size(1, RackWidth::Half)), Some((1, RackWidth::Half)));
        assert_eq!(rack_format_of(rack_size(2, RackWidth::Quarter)), Some((2, RackWidth::Quarter)));
        assert_eq!(rack_format_of(rack_size(1, RackWidth::ThreeQuarter)), Some((1, RackWidth::ThreeQuarter)));
        assert_eq!(rack_size(1, RackWidth::ThreeQuarter).0, 570.0);
        assert_eq!(RackWidth::Quarter.px(), 190.0);
        assert_eq!(rack_format_of((200.0, RACK_U)), None);
        assert_eq!(rack_format_of((RACK_W, 100.0)), None);
        assert_eq!(rack_format_of((800.0, 560.0)), None);
        // the analog units are, and no other panel is taken for one: a unit is neither drawn small nor sent to a
        // window
        for id in plugins_with_panels() {
            let unit = match id {
                "la2a" | "gates-sta-level" => Some((3, RackWidth::Full)),
                "urei1176" | "neve33609" | "ssl-bus-comp" | "altec436" => Some((2, RackWidth::Full)),
                "bad-hg2" => Some((3, RackWidth::Full)),
                "bad-hg2-plugin" => Some((3, RackWidth::Full)),
                "bad-hg2ms" => Some((6, RackWidth::Full)),
                "fairchild670" => Some((8, RackWidth::Full)),
                "rca-ba6a" => Some((5, RackWidth::Full)),
                "manley-slam" => Some((2, RackWidth::Full)),
                "dbx160x" | "dbx166xl" | "dbx266xl" | "vx2000" | "mdx1400" | "distressor" => Some((1, RackWidth::Full)),
                "pultec-eqp1a" | "pultec-meq5" | "fender6g15" => Some((3, RackWidth::Full)),
                "api2500" => Some((1, RackWidth::Full)),
                "dbx231" | "pultec-eqh2" | "pultec-hlf3c" | "emt140" => Some((2, RackWidth::Full)),
                "api560" => Some((2, RackWidth::Full)),
                "re201" => Some((4, RackWidth::Full)),
                "neve1073" | "neve1084" => Some((1, RackWidth::Half)),
                "api550a" | "api550b" => Some((2, RackWidth::Full)),
                "memoryman" => Some((4, RackWidth::Half)),
                // every Guitarix unit is one, of whatever size its legacy window asks (or a pedal on its tray)
                _ if id.starts_with("gx-") => {
                    assert!(rack_format(id).is_some() || rack_pedal(id), "{id}");
                    continue;
                }
                _ => None,
            };
            assert_eq!(rack_format(id), unit, "{id}");
        }
    }
}
