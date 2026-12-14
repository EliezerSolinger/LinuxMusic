//! Radiation zones of an acoustic body (docs 2.9, 4.14): where each zone radiates from, which way it faces, and what
//! kind of source it is. The body makes one signal per zone (pressure at 1 m, per unit of the zone's volume
//! acceleration); the mic stage places each zone in front of each mic with the directivity given here.
//!
//! * [`ZoneKind::Monopole`]: a breathing source (the sound hole's air plug, the back): omni, `1/r`.
//! * [`ZoneKind::Dipole`]: a vibrating plate below its coincidence frequency: the front and back cancel at low
//!   frequency, so the level is `cos` of the angle to the plate normal (signed: the rear lobe is inverted).
//! * [`ZoneKind::Diffuse`]: the higher plate modes, which radiate in all directions at once; a mic sees them through
//!   its diffuse-field response (the mic's sphere average), not through one direction.

/// Radiation zones of the standard body (top, sound hole, back, diffuse top).
pub const N_ZONES: usize = 4;

/// Kind of a radiation zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneKind {
    /// Omnidirectional, the pressure of a volume source.
    Monopole,
    /// Figure of eight along `normal`.
    Dipole,
    /// Direction-independent (a diffuse field of many small sources).
    Diffuse,
}

/// Position, facing and kind of one zone, in metres in the instrument frame (origin at the bridge's point on the
/// top plate; `+z` is out of the top, toward the player's front).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneGeom {
    /// Position of the zone's source, m.
    pub pos: [f32; 3],
    /// Unit normal of the zone's face (the dipole axis), ignored by the other kinds.
    pub normal: [f32; 3],
    /// The kind of source.
    pub kind: ZoneKind,
}

/// The standard zone layout: top plate (dipole), sound hole (monopole, just inside the top), back (monopole at
/// `back_depth_m` behind the top), and the top's higher modes (diffuse).
pub fn standard_zones(back_depth_m: f32) -> [ZoneGeom; N_ZONES] {
    [
        ZoneGeom { pos: [0.0, 0.0, 0.0], normal: [0.0, 0.0, 1.0], kind: ZoneKind::Dipole },
        ZoneGeom { pos: [0.0, 0.0, -0.02], normal: [0.0, 0.0, 1.0], kind: ZoneKind::Monopole },
        ZoneGeom { pos: [0.0, 0.0, -back_depth_m], normal: [0.0, 0.0, -1.0], kind: ZoneKind::Monopole },
        ZoneGeom { pos: [0.0, 0.0, 0.0], normal: [0.0, 0.0, 1.0], kind: ZoneKind::Diffuse },
    ]
}

/// The signed directivity of a dipole zone toward a listener: `normal . to_listener` (unit vectors). Monopoles
/// return 1; a diffuse zone returns 1 here, the mic stage handles its diffuse response itself.
pub fn dipole_factor(z: &ZoneGeom, to_listener: [f32; 3]) -> f32 {
    match z.kind {
        ZoneKind::Dipole => z.normal[0] * to_listener[0] + z.normal[1] * to_listener[1] + z.normal[2] * to_listener[2],
        ZoneKind::Monopole | ZoneKind::Diffuse => 1.0,
    }
}
