//! The analog units' controls, drawn as the hardware's (lm-plugins-analog): their knobs as a knob style of the
//! panels ([`crate::widgets::KnobStyle::Analog`], so they turn, take the wheel, MIDI and automation as every knob),
//! and what their panels draw live: toggle switches' levers and meters' needles.
//!
//! Light comes from the upper left, as on the panels' artwork (assets-src).

use crate::raster::{Canvas, Cap, Paint, Rgba};

/// A knob of an analog unit
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnalogKnob {
    /// The LA-2A's GAIN and PEAK REDUCTION: a black skirted bakelite knob, a cream pointer line across its cap
    La2aLarge,
    /// The LA-2A's meter selector: the same, smaller, its three positions at left, top and right
    La2aSelector,
    /// A screwdriver pot on a back panel (the LA-2A's R37): a slotted metal head in its bushing
    Trim,
    /// The 1176's INPUT and OUTPUT: a black skirt under a knurled aluminium cap, a white line on the skirt
    Urei1176Large,
    /// Its ATTACK and RELEASE: the same, small
    Urei1176Small,
    /// The Gates Sta-Level's INPUT and OUTPUT: a black skirt under a brushed aluminium cap, a white line on the skirt
    /// (the output's a little smaller)
    GatesInput,
    GatesOutput,
    /// The Fairchild 670's INPUT GAIN and THRESHOLD: a big black knurled knob, a white dot near its edge
    FairchildLarge,
    /// Its TIME CONSTANT: a black pointer knob ("chicken head"), turning with its steps
    FairchildPointer,
    /// Its AGC switch: the same, two positions (LEFT-RIGHT at the left, LAT-VERT at the right)
    FairchildMode,
    /// The dbx 160X's knobs: a black knurled skirt under a coloured cap (THRESHOLD red, RATIO blue, OUTPUT green)
    DbxRed,
    DbxBlue,
    DbxGreen,
    /// The 166XL's and 266XL's small black knob with its white line
    DbxXl,
    /// The Pultec's big black bakelite knob: a fluted skirt round a domed cap, its index on the skirt
    PultecLarge,
    /// The Pultec's selectors: a black bakelite bar, tapered to its pointer
    PultecBar,
    /// The RE-201's knobs: a knurled aluminium skirt and cap, the line black; and its big MODE SELECTOR
    Re201,
    Re201Mode,
    /// The Fender 6G15's brown knobs ("brownface": a brown cap over a darker knurled skirt, a cream line)
    FenderBrown,
    /// The Deluxe Memory Man's big dark knobs (a deep navy cap, a white line)
    EhxDark,
    /// The Distressor's huge knobs: a cream dial numbered 0 to 10 that turns with the knob (read at the top), a black
    /// ring, a cream cap
    Distressor,
    /// The Neve 33609/J's selectors: a dark knurled skirt under a dark cap with a white line, each over its own travel
    /// (the compressor threshold's 16 positions, the limiter threshold's 12, the recoveries' 6, the gain, the ratio's 5)
    NeveThreshold,
    NeveLimitThreshold,
    NeveRecovery,
    NeveGain,
    NeveRatio,
    /// The API 2500+'s big knobs (ATTACK, RATIO, RELEASE, L/R LINK): a silver pointer knob with a black cap; its seven
    /// positions at -105 to +105 degrees, 35 apart (the knob snaps to them)
    Api2500Big,
    /// The SSL G series compressor's knobs: a white-silver ribbed skirt under a blue cap, a white pointer line across
    /// the cap; the RATIO's is the same on its three stops (-50, 0 and +50 degrees)
    SslBlue,
    SslBlueRatio,
    /// Its THRESH and VARIABLE release: the same, small, a grey cap (THRESH is drawn turned the other way: +20 dB
    /// at the left)
    Api2500Small,
    Api2500Thresh,
    /// Its make-up GAIN (a red cap) and MIX (a blue cap): small
    Api2500Red,
    Api2500Blue,
    /// The API 500-series EQs' gain knob: a black knurled knob with a white line
    ApiLarge,
    /// Their frequency selector: the same, smaller
    ApiSmall,
    /// The 550A/550B's concentric control, outer part: the white winged pointer knob with its blue ring (the GAIN).
    /// Its box is wider than the knob (drawn at the box's left) so that the box's centre is on the wing and not under
    /// the inner disc's box (the topmost control under a point wins the click)
    ApiConcGain,
    /// The same control's inner part: the grey disc (the FREQUENCY), a dark pointer line on it
    ApiConcFreq,
    /// The Neve 1073/1084's EQ gain knob (grey, fluted; zero at the bottom, 240 degrees of travel), the coloured
    /// frequency rings under it (the low shelf's four steps, the mid's six, the 1084's high shelf's three) and the
    /// 1073's high-pass wing knob (five steps)
    Neve73Cap,
    /// The high shelf's gain knob: the same grey knob on a black skirt, bigger (the photos' size)
    Neve73Hf,
    Neve73RingLow,
    Neve73RingMid,
    Neve73RingHigh,
    Neve73Wing,
    /// The Altec 436C's VOLUME (input gain): a black bakelite knob with a fluted skirt and a pointer, over its ring of dots
    Altec436Volume,
    /// The RCA BA-6A's black bakelite knobs over their cream skirt rings (the skirts are the artwork's): INPUT and OUTPUT
    /// over the full travel, the METER selector's five stops (-120 to +120, 60 apart), the BAL LIMIT's three (-50, 0, +50)
    Ba6aDial,
    Ba6aMeter,
    Ba6aLimit,
    /// The Manley SLAM!'s threshold, INPUT and OUTPUT knobs: a black bakelite knob on its ring of ticks
    SlamDial,
    /// Its SC HZ (FLAT, 100, 200), ATTACK (VF, F, M) and RELEASE (10 ms to 2 s, then CLIP) selectors: small black
    /// bakelite knobs; each draws its pointer on the figure's stops
    SlamSc,
    SlamAttack,
    SlamRelease,
    /// Its ELOP and FET threshold knobs: the small black knob with the serrated skirt (from the maker's own photographs)
    SlamThreshold,
    /// Its STEREO LINK (DUAL MONO, STEREO LINK, BOTH & EXT): a chrome lever with three stops
    SlamLink,
}

impl AnalogKnob {
    /// The knob's drawn size (its box; the knob is centered in it)
    pub fn size(self) -> (f32, f32) {
        match self {
            AnalogKnob::La2aLarge => (48.0, 48.0),
            AnalogKnob::La2aSelector => (42.0, 42.0),
            AnalogKnob::Trim => (24.0, 24.0),
            AnalogKnob::Urei1176Large => (52.0, 52.0),
            AnalogKnob::Urei1176Small => (28.0, 28.0),
            AnalogKnob::GatesInput => (96.0, 96.0),
            AnalogKnob::GatesOutput => (88.0, 88.0),
            AnalogKnob::FairchildLarge => (70.0, 70.0),
            AnalogKnob::FairchildPointer | AnalogKnob::FairchildMode => (44.0, 44.0),
            AnalogKnob::DbxRed | AnalogKnob::DbxBlue | AnalogKnob::DbxGreen => (30.0, 30.0),
            AnalogKnob::DbxXl => (20.0, 20.0),
            AnalogKnob::PultecLarge => (58.0, 58.0),
            AnalogKnob::PultecBar => (46.0, 46.0),
            AnalogKnob::Re201 => (46.0, 46.0),
            AnalogKnob::Re201Mode => (66.0, 66.0),
            AnalogKnob::FenderBrown => (34.0, 34.0),
            AnalogKnob::EhxDark => (48.0, 48.0),
            AnalogKnob::Distressor => (58.0, 58.0),
            AnalogKnob::NeveThreshold
            | AnalogKnob::NeveLimitThreshold
            | AnalogKnob::NeveRecovery
            | AnalogKnob::NeveGain
            | AnalogKnob::NeveRatio => (26.0, 26.0),
            AnalogKnob::Api2500Big => (34.0, 34.0),
            AnalogKnob::SslBlue | AnalogKnob::SslBlueRatio => (30.0, 30.0),
            AnalogKnob::Api2500Small | AnalogKnob::Api2500Thresh | AnalogKnob::Api2500Red | AnalogKnob::Api2500Blue => {
                (28.0, 28.0)
            }
            AnalogKnob::ApiLarge => (40.0, 40.0),
            AnalogKnob::ApiSmall => (30.0, 30.0),
            AnalogKnob::ApiConcGain => (90.0, 64.0),
            AnalogKnob::ApiConcFreq => (22.0, 22.0),
            AnalogKnob::Neve73Cap => (26.0, 26.0),
            AnalogKnob::Neve73Hf => (44.0, 44.0),
            // the ring's box reaches beyond its disc so that the box's centre is on the ring and not under the knob inside it
            AnalogKnob::Neve73RingLow | AnalogKnob::Neve73RingMid | AnalogKnob::Neve73RingHigh => (66.0, 38.0),
            AnalogKnob::Neve73Wing => (40.0, 40.0),
            AnalogKnob::Altec436Volume => (44.0, 44.0),
            AnalogKnob::Ba6aDial | AnalogKnob::Ba6aMeter | AnalogKnob::Ba6aLimit => (56.0, 56.0),
            AnalogKnob::SlamDial => (34.0, 34.0),
            AnalogKnob::SlamThreshold => (26.0, 26.0),
            AnalogKnob::SlamSc | AnalogKnob::SlamAttack | AnalogKnob::SlamLink => (26.0, 30.0),
            AnalogKnob::SlamRelease => (26.0, 26.0),
        }
    }
}

/// The point at `radius` from `center` at `angle` degrees (0 up, clockwise)
fn polar(center: (f32, f32), angle: f32, radius: f32) -> (f32, f32) {
    let a = angle.to_radians();
    (center.0 + radius * a.sin(), center.1 - radius * a.cos())
}

/// A soft shadow under a round thing: rings of decreasing alpha
fn shadow(c: &mut Canvas, cx: f32, cy: f32, r: f32, strength: f32) {
    for k in 0..5 {
        let grow = k as f32 * 0.9;
        let a = strength * (1.0 - k as f32 / 5.0) / 3.0;
        c.fill_circle(cx + 1.2, cy + 2.0, r + grow, &Paint::Solid(Rgba { r: 0.0, g: 0.0, b: 0.0, a }));
    }
}

/// A black bakelite knob with a skirt and a cap, its pointer line at `angle`
fn bakelite(c: &mut Canvas, center: (f32, f32), skirt: f32, cap: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, skirt, 0.9);
    let dim = if enabled { 1.0 } else { 0.6 };
    let shade = |v: u8| Rgba::rgb(v, v, v);
    // The skirt: lit from the upper left, its rim catching the light
    c.fill_circle(
        cx,
        cy,
        skirt,
        &Paint::Radial {
            cx: cx - skirt * 0.35,
            cy: cy - skirt * 0.45,
            radius: skirt * 1.6,
            stops: vec![(0.0, shade(70)), (0.45, shade(22)), (1.0, shade(6))],
        },
    );
    c.arc(
        cx - skirt + 0.6,
        cy - skirt + 0.6,
        2.0 * skirt - 1.2,
        95.0,
        80.0,
        1.0,
        Cap::Round,
        Rgba::alpha(255, 255, 255, 45),
    );
    // Its flutes: faint radial lines on the skirt, turning with the knob
    for k in 0..24 {
        let a = angle + k as f32 * 15.0;
        let (p, q) = (polar(center, a, cap + 1.5), polar(center, a, skirt - 1.2));
        c.line(p, q, 0.6, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    }
    // The cap: a domed top, its gloss up left
    c.fill_circle(cx, cy, cap + 0.8, &Paint::Solid(shade(4)));
    c.fill_circle(
        cx,
        cy,
        cap,
        &Paint::Radial {
            cx: cx - cap * 0.4,
            cy: cy - cap * 0.5,
            radius: cap * 1.7,
            stops: vec![(0.0, shade(88)), (0.3, shade(34)), (1.0, shade(10))],
        },
    );
    c.arc(cx - cap * 0.75, cy - cap * 0.8, cap * 1.2, 100.0, 60.0, 1.6, Cap::Round, Rgba::alpha(255, 255, 255, 70));
    // The pointer line, from near the center to the skirt's edge
    let color = Rgba { a: dim, ..Rgba::hex(0xe9e3d3) };
    let (p, q) = (polar(center, angle, cap * 0.25), polar(center, angle, skirt - 0.8));
    c.line(p, q, 2.0, Cap::Round, &Paint::Solid(color));
}

/// A black skirted knob with a knurled aluminium cap (the 1176's): its white line on the skirt at `angle`
fn aluminium(c: &mut Canvas, center: (f32, f32), skirt: f32, cap: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, skirt, 0.9);
    let shade = |v: u8| Rgba::rgb(v, v, v);
    c.fill_circle(
        cx,
        cy,
        skirt,
        &Paint::Radial {
            cx: cx - skirt * 0.35,
            cy: cy - skirt * 0.45,
            radius: skirt * 1.6,
            stops: vec![(0.0, shade(58)), (0.45, shade(18)), (1.0, shade(5))],
        },
    );
    c.arc(
        cx - skirt + 0.6,
        cy - skirt + 0.6,
        2.0 * skirt - 1.2,
        95.0,
        80.0,
        1.0,
        Cap::Round,
        Rgba::alpha(255, 255, 255, 40),
    );
    // The line on the skirt
    let color = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf2f0ea) };
    let (p, q) = (polar(center, angle, cap + 1.5), polar(center, angle, skirt - 0.8));
    c.line(p, q, 1.8, Cap::Round, &Paint::Solid(color));
    // The cap's knurled rim, turning with the knob, and its brushed top lit from the upper left
    c.fill_circle(cx, cy, cap + 1.0, &Paint::Solid(shade(12)));
    c.fill_circle(
        cx,
        cy,
        cap,
        &Paint::Radial {
            cx: cx - cap * 0.45,
            cy: cy - cap * 0.55,
            radius: cap * 1.8,
            stops: vec![(0.0, shade(238)), (0.4, shade(176)), (1.0, shade(96))],
        },
    );
    for k in 0..48 {
        let a = angle + k as f32 * 7.5;
        let (p, q) = (polar(center, a, cap - 1.6), polar(center, a, cap));
        c.line(p, q, 0.5, Cap::Flat, &Paint::Solid(Rgba::alpha(40, 40, 42, 120)));
    }
    c.fill_circle(
        cx,
        cy,
        cap - 2.0,
        &Paint::Radial {
            cx: cx - cap * 0.3,
            cy: cy - cap * 0.4,
            radius: cap * 1.6,
            stops: vec![(0.0, shade(250)), (0.5, shade(196)), (1.0, shade(132))],
        },
    );
}

/// A big black knurled knob (the Fairchild's): its skirt's knurls and a white dot near its edge at `angle`
fn knurled(c: &mut Canvas, center: (f32, f32), radius: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, radius, 0.9);
    let shade = |v: u8| Rgba::rgb(v, v, v);
    c.fill_circle(
        cx,
        cy,
        radius,
        &Paint::Radial {
            cx: cx - radius * 0.35,
            cy: cy - radius * 0.45,
            radius: radius * 1.6,
            stops: vec![(0.0, shade(64)), (0.45, shade(20)), (1.0, shade(5))],
        },
    );
    // The knurls round its rim, turning with it
    for k in 0..60 {
        let a = angle + k as f32 * 6.0;
        let (p, q) = (polar(center, a, radius - 3.0), polar(center, a, radius - 0.4));
        c.line(p, q, 0.8, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    }
    c.arc(
        cx - radius + 0.6,
        cy - radius + 0.6,
        2.0 * radius - 1.2,
        95.0,
        80.0,
        1.0,
        Cap::Round,
        Rgba::alpha(255, 255, 255, 45),
    );
    // The cap, a step inside, domed
    let cap = radius * 0.72;
    c.fill_circle(cx, cy, cap + 0.8, &Paint::Solid(shade(3)));
    c.fill_circle(
        cx,
        cy,
        cap,
        &Paint::Radial {
            cx: cx - cap * 0.4,
            cy: cy - cap * 0.5,
            radius: cap * 1.7,
            stops: vec![(0.0, shade(72)), (0.35, shade(26)), (1.0, shade(8))],
        },
    );
    let dot = polar(center, angle, cap * 0.72);
    let color = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf0ece2) };
    c.fill_circle(dot.0, dot.1, 2.4, &Paint::Solid(color));
}

/// The API 2500+'s fluted silver knob: a grey-silver skirt with a pointer fin toward `angle` and a centre cap of
/// `cap` (the big knobs a black insert, THRESH and VARIABLE a pale blue one, the output knobs coloured caps)
fn api_fluted(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, cap: Rgba, cap_frac: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, r, 0.8);
    let dim = if enabled { 1.0 } else { 0.7 };
    let shade = |v: f32| Rgba { r: v * dim / 255.0, g: v * dim / 255.0, b: v * dim / 255.0, a: 1.0 };
    let paint = Paint::Radial {
        cx: cx - r * 0.35,
        cy: cy - r * 0.45,
        radius: r * 2.0,
        stops: vec![(0.0, shade(232.0)), (0.5, shade(176.0)), (1.0, shade(104.0))],
    };
    // the fin: a broad wedge from the skirt to a blunt tip beyond it
    let tip = polar(center, angle, r * 1.28);
    let fin = [
        polar(tip, angle - 90.0, r * 0.26),
        polar(tip, angle + 90.0, r * 0.26),
        polar(center, angle + 52.0, r * 0.98),
        polar(center, angle - 52.0, r * 0.98),
    ];
    c.fill_polygon(&fin, &paint);
    c.fill_circle(cx, cy, r, &paint);
    // the flutes: faint ribs round the skirt
    for i in 0..12 {
        let a = i as f32 * 30.0 + 15.0;
        c.line(polar(center, a, r * 0.78), polar(center, a, r * 0.97), 0.5, Cap::Flat, &Paint::Solid(Rgba::alpha(60, 60, 64, 70)));
    }
    c.arc(cx - r + 0.5, cy - r + 0.5, 2.0 * r - 1.0, 100.0, 70.0, 0.9, Cap::Round, Rgba::alpha(255, 255, 255, 130));
    // the cap, a step inside
    let inner = r * cap_frac;
    c.fill_circle(cx, cy, inner + 0.7, &Paint::Solid(shade(48.0)));
    let lift = |v: f32| (v * 1.3).min(1.0);
    let top = Rgba { r: lift(cap.r), g: lift(cap.g), b: lift(cap.b), a: 1.0 };
    c.fill_circle(
        cx,
        cy,
        inner,
        &Paint::Radial { cx: cx - inner * 0.35, cy: cy - inner * 0.45, radius: inner * 1.6, stops: vec![(0.0, top), (1.0, cap)] },
    );
}

/// An SSL G series compressor knob: a white-silver skirt with fine ribs, its cap blue with a white pointer line
fn ssl_knob(c: &mut Canvas, center: (f32, f32), angle: f32, enabled: bool) {
    let (cx, cy) = center;
    let r = 13.5;
    shadow(c, cx, cy, r, 0.9);
    let dim = if enabled { 1.0 } else { 0.75 };
    let grey = |v: f32| Rgba { r: v * dim / 255.0, g: v * dim / 255.0, b: v * dim / 255.0, a: 1.0 };
    c.fill_circle(
        cx,
        cy,
        r,
        &Paint::Radial {
            cx: cx - r * 0.3,
            cy: cy - r * 0.4,
            radius: r * 2.0,
            stops: vec![(0.0, grey(246.0)), (0.55, grey(206.0)), (1.0, grey(140.0))],
        },
    );
    for k in 0..48 {
        let a = k as f32 * 7.5;
        c.line(polar(center, a, r - 2.2), polar(center, a, r - 0.4), 0.45, Cap::Flat, &Paint::Solid(Rgba::alpha(90, 92, 98, 90)));
    }
    c.arc(cx - r + 0.5, cy - r + 0.5, 2.0 * r - 1.0, 110.0, 70.0, 0.8, Cap::Round, Rgba::alpha(255, 255, 255, 170));
    let cap = r * 0.68;
    c.fill_circle(cx, cy, cap + 0.7, &Paint::Solid(grey(96.0)));
    c.fill_circle(
        cx,
        cy,
        cap,
        &Paint::Radial {
            cx: cx - cap * 0.35,
            cy: cy - cap * 0.45,
            radius: cap * 1.8,
            stops: vec![(0.0, Rgba::rgb(138, 178, 214)), (0.45, Rgba::rgb(62, 118, 172)), (1.0, Rgba::rgb(40, 84, 134))],
        },
    );
    let color = Rgba { a: if enabled { 1.0 } else { 0.7 }, ..Rgba::hex(0xf6f6f2) };
    c.line(polar(center, angle, cap * 0.1), polar(center, angle, cap * 1.0), 1.7, Cap::Round, &Paint::Solid(color));
}

/// A black pointer knob: a round hub and a tapering bar, its tip at `angle`
fn pointer(c: &mut Canvas, center: (f32, f32), size: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, size * 0.42, 0.8);
    let shade = |v: u8| Rgba::rgb(v, v, v);
    let tip = polar(center, angle, size * 0.95);
    let tail = polar(center, angle + 180.0, size * 0.55);
    let (l, r) = (polar(center, angle - 90.0, size * 0.22), polar(center, angle + 90.0, size * 0.22));
    let (tl, tr) = (polar(tip, angle - 90.0, size * 0.09), polar(tip, angle + 90.0, size * 0.09));
    let (al, ar) = (polar(tail, angle - 90.0, size * 0.2), polar(tail, angle + 90.0, size * 0.2));
    c.fill_polygon(&[tl, tr, r, ar, al, l], &Paint::Solid(shade(14)));
    c.fill_circle(
        cx,
        cy,
        size * 0.42,
        &Paint::Radial {
            cx: cx - size * 0.15,
            cy: cy - size * 0.2,
            radius: size * 0.7,
            stops: vec![(0.0, shade(70)), (0.5, shade(22)), (1.0, shade(6))],
        },
    );
    // The bar's ridge, lit, and its white line to the tip
    c.line(
        polar(center, angle, size * 0.1),
        polar(tip, angle + 180.0, 1.5),
        1.4,
        Cap::Round,
        &Paint::Solid(Rgba::alpha(255, 255, 255, 40)),
    );
    let color = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf0ece2) };
    c.line(polar(center, angle, size * 0.5), polar(tip, angle + 180.0, 2.0), 1.6, Cap::Round, &Paint::Solid(color));
}

/// A big bakelite knob: ten flutes round its skirt, a domed cap stepped inside, the index a white line on the skirt
fn fluted(c: &mut Canvas, center: (f32, f32), radius: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, radius, 1.0);
    let shade = |v: u8| Rgba::rgb(v, v, v);
    let lobe = radius * 0.3;
    for k in 0..10 {
        let (x, y) = polar(center, angle + k as f32 * 36.0 + 18.0, radius - lobe);
        c.fill_circle(x, y, lobe, &Paint::Solid(shade(10)));
    }
    c.fill_circle(
        cx,
        cy,
        radius - lobe * 0.7,
        &Paint::Radial {
            cx: cx - radius * 0.35,
            cy: cy - radius * 0.45,
            radius: radius * 1.5,
            stops: vec![(0.0, shade(58)), (0.5, shade(18)), (1.0, shade(4))],
        },
    );
    let cap = radius * 0.58;
    c.fill_circle(cx, cy, cap + 1.0, &Paint::Solid(shade(2)));
    c.fill_circle(
        cx,
        cy,
        cap,
        &Paint::Radial {
            cx: cx - cap * 0.4,
            cy: cy - cap * 0.5,
            radius: cap * 1.6,
            stops: vec![(0.0, shade(76)), (0.4, shade(26)), (1.0, shade(6))],
        },
    );
    c.arc(
        cx - cap + 1.0,
        cy - cap + 1.0,
        2.0 * cap - 2.0,
        100.0,
        70.0,
        1.2,
        Cap::Round,
        Rgba::alpha(255, 255, 255, 60),
    );
    let color = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf0ece2) };
    c.line(polar(center, angle, cap + 1.5), polar(center, angle, radius - 1.0), 1.8, Cap::Round, &Paint::Solid(color));
}

/// A bakelite bar knob: a long block across its hub, tapered at the pointer's end, its ridge lit
fn bar(c: &mut Canvas, center: (f32, f32), size: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, size * 0.45, 0.9);
    let shade = |v: u8| Rgba::rgb(v, v, v);
    let tip = polar(center, angle, size);
    let tail = polar(center, angle + 180.0, size * 0.75);
    let side = |p: (f32, f32), w: f32| (polar(p, angle - 90.0, w), polar(p, angle + 90.0, w));
    let (tl, tr) = side(tip, size * 0.12);
    let (al, ar) = side(tail, size * 0.3);
    let (ml, mr) = side(center, size * 0.32);
    c.fill_polygon(&[tl, tr, mr, ar, al, ml], &Paint::Solid(shade(12)));
    let (il, ir) = side(center, size * 0.18);
    let (jl, jr) = side(tail, size * 0.17);
    c.fill_polygon(&[il, ir, jr, jl], &Paint::Solid(shade(32)));
    c.line(
        polar(center, angle + 180.0, size * 0.6),
        tip,
        1.0,
        Cap::Round,
        &Paint::Solid(Rgba::alpha(255, 255, 255, 36)),
    );
    let color = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf0ece2) };
    c.line(polar(center, angle, size * 0.55), polar(tip, angle + 180.0, 2.0), 1.4, Cap::Round, &Paint::Solid(color));
}

/// A small black knurled knob with a coloured cap and a white line on the cap
fn capped(c: &mut Canvas, center: (f32, f32), radius: f32, cap: Rgba, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, radius, 0.8);
    let shade = |v: u8| Rgba::rgb(v, v, v);
    c.fill_circle(cx, cy, radius, &Paint::Solid(shade(14)));
    for k in 0..40 {
        let a = angle + k as f32 * 9.0;
        let (p, q) = (polar(center, a, radius - 2.0), polar(center, a, radius - 0.3));
        c.line(p, q, 0.7, Cap::Flat, &Paint::Solid(Rgba::alpha(90, 90, 92, 160)));
    }
    let r = radius * 0.68;
    let lighter = Rgba { r: (cap.r * 1.45).min(1.0), g: (cap.g * 1.45).min(1.0), b: (cap.b * 1.45).min(1.0), a: 1.0 };
    let darker = Rgba { r: cap.r * 0.55, g: cap.g * 0.55, b: cap.b * 0.55, a: 1.0 };
    c.fill_circle(
        cx,
        cy,
        r,
        &Paint::Radial {
            cx: cx - r * 0.4,
            cy: cy - r * 0.5,
            radius: r * 1.7,
            stops: vec![(0.0, lighter), (0.45, cap), (1.0, darker)],
        },
    );
    let color = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf4f2ec) };
    c.line(polar(center, angle, r * 0.15), polar(center, angle, r * 0.92), 1.4, Cap::Round, &Paint::Solid(color));
}

/// A Neve 33609 knob as on the unit: a grey ribbed collar, a darker blue skirt and a light blue cap with a small white
/// pointer line (the recovery knobs: the same blue cap on a grey skirt)
fn neve_knob(c: &mut Canvas, center: (f32, f32), angle: f32, enabled: bool, grey_skirt: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, 10.5, 0.8);
    c.fill_circle(cx, cy, 10.5, &Paint::Solid(Rgba::rgb(104, 108, 114)));
    for k in 0..36 {
        let a = angle + k as f32 * 10.0;
        let (p, q) = (polar(center, a, 8.6), polar(center, a, 10.3));
        c.line(p, q, 0.8, Cap::Flat, &Paint::Solid(Rgba::rgb(66, 69, 74)));
    }
    let skirt = if grey_skirt { Rgba::rgb(140, 144, 150) } else { Rgba::rgb(52, 90, 146) };
    c.fill_circle(cx, cy, 8.4, &Paint::Solid(skirt));
    let cap_r = if grey_skirt { 6.8 } else { 6.2 };
    c.fill_circle(
        cx,
        cy,
        cap_r,
        &Paint::Radial {
            cx: cx - 2.0,
            cy: cy - 2.6,
            radius: cap_r * 1.9,
            stops: vec![(0.0, Rgba::rgb(138, 184, 232)), (0.5, Rgba::rgb(106, 155, 209)), (1.0, Rgba::rgb(74, 118, 176))],
        },
    );
    let color = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::rgb(255, 255, 255) };
    c.line(polar(center, angle, 1.0), polar(center, angle, 9.6), 1.2, Cap::Round, &Paint::Solid(color));
}

/// The API 500-series EQ knob as photographed: a pale grey body with a four-lobed skirt and a tapered pointer wing
/// (white-grey), a blue ring round a flat grey centre disc
fn api_knob(c: &mut Canvas, center: (f32, f32), radius: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, radius * 0.9, 0.8);
    let a = if enabled { 1.0 } else { 0.6 };
    let body = Rgba { a, ..Rgba::rgb(214, 216, 220) };
    let blue = Rgba { a, ..Rgba::rgb(46, 92, 190) };
    // the pointer wing: a tapered fin from the body out to the scale
    let tip = polar(center, angle, radius * 1.02);
    let (l, r) = (polar(center, angle - 90.0, radius * 0.34), polar(center, angle + 90.0, radius * 0.34));
    let (tl, tr) = (polar(tip, angle - 90.0, radius * 0.07), polar(tip, angle + 90.0, radius * 0.07));
    c.fill_polygon(&[l, tl, tr, r], &Paint::Solid(body));
    // the body, with three lower lobes
    c.fill_circle(cx, cy, radius * 0.78, &Paint::Solid(body));
    for k in [90.0, 180.0, 270.0] {
        let p = polar(center, angle + k, radius * 0.62);
        c.fill_circle(p.0, p.1, radius * 0.32, &Paint::Solid(body));
    }
    c.fill_circle(cx, cy, radius * 0.58, &Paint::Solid(blue));
    c.fill_circle(cx, cy, radius * 0.46, &Paint::Solid(Rgba { a, ..Rgba::rgb(190, 194, 198) }));
    // a blue accent on the wing's root
    let q = polar(center, angle, radius * 0.66);
    c.fill_circle(q.0, q.1, radius * 0.17, &Paint::Solid(blue));
}

/// The 550's concentric control: the knob's centre in the gain box's own coordinates, the wing's radius
pub const CONC_GAIN_CENTER: (f32, f32) = (32.0, 32.0);
pub const CONC_R: f32 = 18.0;

/// The grey disc inside the blue ring (the frequency selector), with a dark pointer line at `angle` if given
fn api_conc_disc(c: &mut Canvas, center: (f32, f32), radius: f32, angle: Option<f32>, enabled: bool) {
    let (cx, cy) = center;
    let a = if enabled { 1.0 } else { 0.6 };
    let r = radius * 0.52;
    c.fill_circle(cx, cy, r + 0.6, &Paint::Solid(Rgba { a, ..Rgba::rgb(36, 64, 140) }));
    c.fill_circle(
        cx,
        cy,
        r,
        &Paint::Radial {
            cx: cx - r * 0.3,
            cy: cy - r * 0.35,
            radius: r * 1.6,
            stops: vec![(0.0, Rgba { a, ..Rgba::rgb(204, 208, 210) }), (1.0, Rgba { a, ..Rgba::rgb(150, 154, 158) })],
        },
    );
    if let Some(angle) = angle {
        c.line(polar(center, angle, r * 0.25), polar(center, angle, r * 0.92), 1.3, Cap::Round, &Paint::Solid(Rgba { a, ..Rgba::rgb(40, 44, 52) }));
    }
}

/// The gain part of the 550's concentric control: a white body with a long tapered wing at `angle` (it reaches
/// about 1.65 radii, between the first gain figures as in the photos), a blue cloverleaf ring on its back side and the
/// grey disc in the middle
fn api_conc_gain(c: &mut Canvas, center: (f32, f32), radius: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, radius * 0.95, 0.8);
    let a = if enabled { 1.0 } else { 0.6 };
    let body = Rgba { a, ..Rgba::rgb(238, 238, 234) };
    let edge = Rgba { a, ..Rgba::rgb(140, 142, 146) };
    let blue = Rgba { a, ..Rgba::rgb(44, 88, 186) };
    // the wing: long, tapering from the body to a rounded tip
    let reach = radius * 1.62;
    let tip = polar(center, angle, reach);
    let (base_w, tip_w) = (radius * 0.46, radius * 0.17);
    let wing = |grow: f32| {
        let (l, r) = (polar(center, angle - 90.0, base_w + grow), polar(center, angle + 90.0, base_w + grow));
        let (tl, tr) = (polar(tip, angle - 90.0, tip_w + grow), polar(tip, angle + 90.0, tip_w + grow));
        [l, tl, tr, r]
    };
    c.fill_polygon(&wing(0.7), &Paint::Solid(edge));
    c.fill_circle(tip.0, tip.1, tip_w + 0.7, &Paint::Solid(edge));
    c.fill_polygon(&wing(0.0), &Paint::Solid(body));
    c.fill_circle(tip.0, tip.1, tip_w, &Paint::Solid(body));
    // a light edge along the wing's left side
    c.line(polar(center, angle - 90.0, base_w * 0.55), polar(tip, angle - 90.0, tip_w * 0.5), 0.8, Cap::Round, &Paint::Solid(Rgba { a: a * 0.9, ..Rgba::rgb(255, 255, 255) }));
    // the body: a disc and three back lobes
    c.fill_circle(cx, cy, radius * 0.97, &Paint::Solid(edge));
    c.fill_circle(cx, cy, radius * 0.93, &Paint::Solid(body));
    for k in [120.0, 180.0, 240.0] {
        let p = polar(center, angle + k, radius * 0.72);
        c.fill_circle(p.0, p.1, radius * 0.3, &Paint::Solid(edge));
        c.fill_circle(p.0, p.1, radius * 0.27, &Paint::Solid(body));
    }
    // the blue ring with its lobes on the back, a lobe of it on the wing's root
    c.fill_circle(cx, cy, radius * 0.7, &Paint::Solid(blue));
    for k in [130.0, 180.0, 230.0] {
        let p = polar(center, angle + k, radius * 0.66);
        c.fill_circle(p.0, p.1, radius * 0.19, &Paint::Solid(blue));
    }
    let q = polar(center, angle, radius * 0.7);
    c.fill_circle(q.0, q.1, radius * 0.13, &Paint::Solid(blue));
    api_conc_disc(c, center, radius, None, enabled);
}

/// The digits as strokes (a box 1 wide and 1 high, y down): each a list of polylines
const DIGITS: [&[&[(f32, f32)]]; 10] = [
    &[&[
        (0.5, 0.0),
        (0.8, 0.1),
        (0.95, 0.35),
        (0.95, 0.65),
        (0.8, 0.9),
        (0.5, 1.0),
        (0.2, 0.9),
        (0.05, 0.65),
        (0.05, 0.35),
        (0.2, 0.1),
        (0.5, 0.0),
    ]],
    &[&[(0.25, 0.22), (0.55, 0.0), (0.55, 1.0)]],
    &[&[(0.1, 0.25), (0.25, 0.05), (0.5, 0.0), (0.75, 0.05), (0.9, 0.25), (0.85, 0.45), (0.1, 1.0), (0.92, 1.0)]],
    &[&[
        (0.1, 0.12),
        (0.4, 0.0),
        (0.75, 0.08),
        (0.85, 0.28),
        (0.5, 0.47),
        (0.85, 0.62),
        (0.9, 0.85),
        (0.6, 1.0),
        (0.3, 1.0),
        (0.08, 0.88),
    ]],
    &[&[(0.72, 1.0), (0.72, 0.0), (0.05, 0.7), (0.95, 0.7)]],
    &[&[
        (0.85, 0.0),
        (0.22, 0.0),
        (0.15, 0.45),
        (0.5, 0.38),
        (0.85, 0.55),
        (0.9, 0.8),
        (0.6, 1.0),
        (0.3, 1.0),
        (0.08, 0.88),
    ]],
    &[&[
        (0.82, 0.08),
        (0.5, 0.0),
        (0.2, 0.2),
        (0.08, 0.6),
        (0.2, 0.92),
        (0.5, 1.0),
        (0.8, 0.9),
        (0.92, 0.7),
        (0.8, 0.5),
        (0.5, 0.42),
        (0.2, 0.52),
        (0.1, 0.65),
    ]],
    &[&[(0.08, 0.0), (0.92, 0.0), (0.4, 1.0)]],
    &[
        &[
            (0.5, 0.0),
            (0.8, 0.08),
            (0.85, 0.25),
            (0.75, 0.42),
            (0.5, 0.48),
            (0.25, 0.42),
            (0.15, 0.25),
            (0.2, 0.08),
            (0.5, 0.0),
        ],
        &[
            (0.5, 0.48),
            (0.85, 0.58),
            (0.95, 0.78),
            (0.8, 0.95),
            (0.5, 1.0),
            (0.2, 0.95),
            (0.05, 0.78),
            (0.15, 0.58),
            (0.5, 0.48),
        ],
    ],
    &[&[
        (0.18, 0.92),
        (0.5, 1.0),
        (0.8, 0.8),
        (0.92, 0.4),
        (0.8, 0.08),
        (0.5, 0.0),
        (0.2, 0.1),
        (0.08, 0.3),
        (0.2, 0.5),
        (0.5, 0.58),
        (0.8, 0.48),
        (0.9, 0.35),
    ]],
];

/// A number in strokes, centred at @p at and turned by @p angle (degrees, clockwise: its top facing out), @p h high
fn number(c: &mut Canvas, at: (f32, f32), angle: f32, h: f32, n: u32, paint: &Paint) {
    let digits: Vec<u32> = n.to_string().bytes().map(|b| u32::from(b - b'0')).collect();
    let w = h * 0.55;
    let gap = w * 1.25;
    let (sa, ca) = angle.to_radians().sin_cos();
    for (i, d) in digits.iter().enumerate() {
        let offset = (i as f32 - (digits.len() - 1) as f32 / 2.0) * gap;
        for stroke in DIGITS[*d as usize] {
            let points: Vec<(f32, f32)> = stroke
                .iter()
                .map(|(x, y)| {
                    let (dx, dy) = (offset + (x - 0.5) * w, (y - 0.5) * h);
                    (at.0 + dx * ca - dy * sa, at.1 + dx * sa + dy * ca)
                })
                .collect();
            for pair in points.windows(2) {
                c.line(pair[0], pair[1], h * 0.13, Cap::Round, paint);
            }
        }
    }
}

/// The Distressor's knob: its cream dial turns with it, numbered 0 to 10 every 30 degrees (lower numbers clockwise of
/// the top), read at the top; a black ring and a cream cap inside
fn dial(c: &mut Canvas, center: (f32, f32), radius: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, radius, 0.8);
    let cream = |v: f32| Rgba { r: 0.93 * v, g: 0.90 * v, b: 0.80 * v, a: 1.0 };
    c.fill_circle(
        cx,
        cy,
        radius,
        &Paint::Radial {
            cx: cx - radius * 0.35,
            cy: cy - radius * 0.45,
            radius: radius * 1.7,
            stops: vec![(0.0, cream(1.04)), (0.6, cream(0.92)), (1.0, cream(0.7))],
        },
    );
    // The value at the top: 0 to 10.5 over the knob's travel
    let value = (angle + 135.0) / 270.0 * 10.5;
    let ink = Paint::Solid(Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::rgb(24, 22, 20) });
    let at = |v: f32| (value - v) * 30.0;
    let mut k = 0;
    while k <= 42 {
        let v = k as f32 * 0.25;
        let a = at(v);
        let long = if k % 4 == 0 {
            3.2
        } else if k % 2 == 0 {
            2.2
        } else {
            1.5
        };
        c.line(polar(center, a, radius - 0.6), polar(center, a, radius - 0.6 - long), 0.55, Cap::Flat, &ink);
        k += 1;
    }
    for n in 0..=10u32 {
        number(c, polar(center, at(n as f32), radius - 7.2), at(n as f32), 3.6, n, &ink);
    }
    let ring = radius * 0.6;
    c.fill_circle(cx, cy, ring, &Paint::Solid(Rgba::rgb(14, 14, 14)));
    let cap = ring - 2.6;
    c.fill_circle(
        cx,
        cy,
        cap,
        &Paint::Radial {
            cx: cx - cap * 0.4,
            cy: cy - cap * 0.5,
            radius: cap * 1.7,
            stops: vec![(0.0, cream(1.05)), (0.5, cream(0.93)), (1.0, cream(0.75))],
        },
    );
}

/// A square pushbutton of a button strip (the 1176's RATIO and METER): `pushed` sits lower and darker
pub fn draw_pushbutton(c: &mut Canvas, center: (f32, f32), size: f32, pushed: bool) {
    let (cx, cy) = center;
    let half = size / 2.0;
    let sink = if pushed { 1.0 } else { 0.0 };
    // Its shadow in the strip, shorter when it is in
    c.fill_rect(cx - half + 1.0, cy - half + 1.5, size, size, Rgba::alpha(0, 0, 0, if pushed { 60 } else { 140 }));
    let top = if pushed { (52, 22) } else { (74, 28) };
    c.fill_rect(cx - half, cy - half + sink, size, size, Rgba::rgb(12, 12, 13));
    let paint = Paint::Radial {
        cx: cx - half * 0.5,
        cy: cy - half * 0.6 + sink,
        radius: size * 1.2,
        stops: vec![(0.0, Rgba::rgb(top.0, top.0, top.0 + 2)), (1.0, Rgba::rgb(top.1, top.1, top.1 + 1))],
    };
    c.fill_polygon(
        &[
            (cx - half + 1.0, cy - half + 1.0 + sink),
            (cx + half - 1.0, cy - half + 1.0 + sink),
            (cx + half - 1.0, cy + half - 1.0 + sink),
            (cx - half + 1.0, cy + half - 1.0 + sink),
        ],
        &paint,
    );
    if pushed {
        // In its hole: the strip's edge shades its top
        c.fill_rect(cx - half + 1.0, cy - half + 1.0 + sink, size - 2.0, 1.6, Rgba::alpha(0, 0, 0, 150));
    } else {
        c.line(
            (cx - half + 1.5, cy - half + 1.2),
            (cx + half - 1.5, cy - half + 1.2),
            0.6,
            Cap::Flat,
            &Paint::Solid(Rgba::alpha(255, 255, 255, 50)),
        );
    }
}

/// Draws an analog knob at `angle` degrees of the knobs' travel (−135 at the minimum, +135 at the maximum)
pub fn draw_knob(c: &mut Canvas, knob: AnalogKnob, angle: i32, enabled: bool) {
    let (w, h) = knob.size();
    let center = (w / 2.0, h / 2.0);
    match knob {
        AnalogKnob::La2aLarge => bakelite(c, center, 21.0, 13.0, angle as f32, enabled),
        AnalogKnob::La2aSelector => {
            // Three positions over the travel: the selector stops at -50, 0 and +50 degrees
            let position = ((angle as f32 + 135.0) / 135.0).round().clamp(0.0, 2.0);
            bakelite(c, center, 18.0, 11.0, (position - 1.0) * 50.0, enabled)
        }
        AnalogKnob::Urei1176Large => aluminium(c, center, 24.0, 13.5, angle as f32, enabled),
        AnalogKnob::FairchildLarge => knurled(c, center, 32.0, angle as f32, enabled),
        AnalogKnob::DbxRed => capped(c, center, 13.0, Rgba::rgb(196, 38, 30), angle as f32, enabled),
        AnalogKnob::DbxBlue => capped(c, center, 13.0, Rgba::rgb(30, 92, 186), angle as f32, enabled),
        AnalogKnob::DbxGreen => capped(c, center, 13.0, Rgba::rgb(30, 128, 84), angle as f32, enabled),
        AnalogKnob::DbxXl => capped(c, center, 8.6, Rgba::rgb(34, 34, 36), angle as f32, enabled),
        AnalogKnob::PultecLarge => fluted(c, center, 26.0, angle as f32, enabled),
        AnalogKnob::Altec436Volume => fluted(c, center, 19.0, angle as f32, enabled),
        AnalogKnob::Ba6aDial => bakelite(c, center, 25.0, 14.0, angle as f32, enabled),
        AnalogKnob::Ba6aMeter => {
            let stop = ((angle as f32 + 135.0) / 67.5).round().clamp(0.0, 4.0);
            bakelite(c, center, 25.0, 14.0, -120.0 + 60.0 * stop, enabled)
        }
        AnalogKnob::Ba6aLimit => {
            let stop = ((angle as f32 + 135.0) / 135.0).round().clamp(0.0, 2.0);
            bakelite(c, center, 25.0, 14.0, (stop - 1.0) * 50.0, enabled)
        }
        AnalogKnob::SlamDial => slam_knob(c, center, 12.8, false, angle as f32, enabled),
        AnalogKnob::SlamThreshold => slam_knob(c, center, 10.0, true, angle as f32, enabled),
        AnalogKnob::SlamSc => {
            // A three-position toggle: 200 up, 100 in the middle, FLAT down (the value 2, 1, 0)
            let stop = ((angle as f32 + 135.0) / 135.0).round().clamp(0.0, 2.0) as usize;
            draw_slam_toggle(c, center, [2, 1, 0][stop], enabled);
        }
        AnalogKnob::SlamAttack => {
            // VF up, F in the middle, M down
            let stop = ((angle as f32 + 135.0) / 135.0).round().clamp(0.0, 2.0) as usize;
            draw_slam_toggle(c, center, [0, 1, 2][stop], enabled);
        }
        AnalogKnob::SlamRelease => {
            // Eleven stops, 27 degrees apart: 10 ms at -108 up to 2 s at 135, and CLIP at -135
            let stop = ((angle as f32 + 135.0) / 27.0).round().clamp(0.0, 10.0) as usize;
            let pointer = if stop >= 10 { -135.0 } else { -108.0 + 27.0 * stop as f32 };
            slam_knob(c, center, 10.0, false, pointer, enabled);
        }
        AnalogKnob::SlamLink => {
            // STEREO LINK up, DUAL MONO in the middle, BOTH & EXT down (the value 1, 0, 2)
            let stop = ((angle as f32 + 135.0) / 135.0).round().clamp(0.0, 2.0) as usize;
            draw_slam_toggle(c, center, [1, 0, 2][stop], enabled);
        }
        AnalogKnob::PultecBar => bar(c, center, 22.0, angle as f32, enabled),
        AnalogKnob::Re201 => aluminium(c, center, 20.0, 12.5, angle as f32, enabled),
        AnalogKnob::Re201Mode => aluminium(c, center, 30.0, 19.0, angle as f32, enabled),
        AnalogKnob::FenderBrown => capped(c, center, 15.0, Rgba::rgb(104, 62, 36), angle as f32, enabled),
        AnalogKnob::EhxDark => capped(c, center, 21.0, Rgba::rgb(36, 40, 56), angle as f32, enabled),
        AnalogKnob::Distressor => dial(c, center, 28.0, angle as f32, enabled),
        AnalogKnob::ApiLarge => api_knob(c, center, 16.5, angle as f32, enabled),
        AnalogKnob::ApiSmall => api_knob(c, center, 12.0, angle as f32, enabled),
        AnalogKnob::ApiConcGain => api_conc_gain(c, (CONC_GAIN_CENTER.0, CONC_GAIN_CENTER.1), CONC_R, angle as f32, enabled),
        AnalogKnob::ApiConcFreq => api_conc_disc(c, center, CONC_R, Some(angle as f32), enabled),
        AnalogKnob::Api2500Big => {
            // Seven positions: the travel's seven stops, 35 degrees apart about the top
            let stop = ((angle as f32 + 135.0) / 45.0).round().clamp(0.0, 6.0);
            api_fluted(c, center, 12.5, -105.0 + 35.0 * stop, Rgba::rgb(14, 14, 16), 0.68, enabled)
        }
        AnalogKnob::SslBlue => ssl_knob(c, center, angle as f32, enabled),
        AnalogKnob::SslBlueRatio => {
            let stop = ((angle as f32 + 135.0) / 135.0).round().clamp(0.0, 2.0);
            ssl_knob(c, center, (stop - 1.0) * 50.0, enabled)
        }
        AnalogKnob::Api2500Small => api_fluted(c, center, 10.0, angle as f32, Rgba::rgb(138, 160, 200), 0.62, enabled),
        AnalogKnob::Api2500Thresh => api_fluted(c, center, 10.0, -(angle as f32), Rgba::rgb(138, 160, 200), 0.62, enabled),
        AnalogKnob::Api2500Red => api_fluted(c, center, 9.5, angle as f32, Rgba::rgb(0xd8, 0x32, 0x3a), 0.68, enabled),
        AnalogKnob::Api2500Blue => api_fluted(c, center, 9.5, angle as f32, Rgba::rgb(0x2f, 0x6f, 0xd6), 0.68, enabled),
        AnalogKnob::Neve73Cap => {
            crate::neve73::draw_cap(c, center, 12.0, crate::neve73::on_face(angle as f32, 60.0, 300.0), enabled)
        }
        AnalogKnob::Neve73Hf => crate::neve73::draw_cap_skirted(
            c,
            center,
            20.0,
            15.0,
            crate::neve73::on_face(angle as f32, 60.0, 300.0),
            enabled,
        ),
        AnalogKnob::Neve73RingLow => {
            crate::neve73::draw_ring(c, (19.0, 19.0), 17.0, crate::neve73::RED, Some(crate::neve73::on_face(angle as f32, 120.0, 210.0)), enabled)
        }
        AnalogKnob::Neve73RingMid => {
            crate::neve73::draw_ring(c, (19.0, 19.0), 17.0, crate::neve73::BLUE, Some(crate::neve73::on_face(angle as f32, 120.0, 270.0)), enabled)
        }
        AnalogKnob::Neve73RingHigh => {
            crate::neve73::draw_ring(c, (19.0, 19.0), 17.0, crate::neve73::RED, Some(crate::neve73::on_face(angle as f32, 180.0, 120.0)), enabled)
        }
        AnalogKnob::Neve73Wing => {
            crate::neve73::draw_wing(c, center, 17.5, crate::neve73::BLUE, crate::neve73::on_face(angle as f32, 90.0, 210.0), enabled)
        }
        AnalogKnob::FairchildPointer => pointer(c, center, 20.0, angle as f32, enabled),
        AnalogKnob::FairchildMode => {
            // Two positions, 40 degrees either side of upright
            let right = angle > 0;
            pointer(c, center, 20.0, if right { 40.0 } else { -40.0 }, enabled);
        }
        AnalogKnob::Urei1176Small => aluminium(c, center, 12.5, 7.5, angle as f32, enabled),
        AnalogKnob::GatesInput => aluminium(c, center, 44.0, 29.0, angle as f32, enabled),
        AnalogKnob::GatesOutput => aluminium(c, center, 40.0, 26.0, angle as f32, enabled),
        AnalogKnob::NeveThreshold
        | AnalogKnob::NeveLimitThreshold
        | AnalogKnob::NeveRecovery
        | AnalogKnob::NeveGain
        | AnalogKnob::NeveRatio => {
            // The travel the unit's dial has, in place of the full 270 degrees
            let half = match knob {
                AnalogKnob::NeveThreshold => 120.0,
                AnalogKnob::NeveLimitThreshold => 165.0,
                AnalogKnob::NeveRecovery => 72.5,
                AnalogKnob::NeveGain => 75.0,
                _ => 63.0,
            };
            neve_knob(c, center, angle as f32 / 135.0 * half, enabled, knob == AnalogKnob::NeveRecovery)
        }
        AnalogKnob::Trim => {
            let (cx, cy) = center;
            c.fill_circle(cx, cy, 10.5, &Paint::Solid(Rgba::rgb(18, 19, 21)));
            c.fill_circle(
                cx,
                cy,
                8.0,
                &Paint::Radial {
                    cx: cx - 3.0,
                    cy: cy - 3.5,
                    radius: 13.0,
                    stops: vec![
                        (0.0, Rgba::rgb(230, 232, 233)),
                        (0.5, Rgba::rgb(150, 154, 156)),
                        (1.0, Rgba::rgb(80, 83, 86)),
                    ],
                },
            );
            let (p, q) = (polar(center, angle as f32, 6.6), polar(center, angle as f32 + 180.0, 6.6));
            c.line(p, q, 1.8, Cap::Flat, &Paint::Solid(Rgba::rgb(35, 36, 38)));
        }
    }
}

/// The SLAM!'s black knob seen from the front: a glossy black cylinder (its skirt serrated when `serrated`), the white
/// bar of its pointer over the top face at `angle`
fn slam_knob(c: &mut Canvas, center: (f32, f32), r: f32, serrated: bool, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    let dim = if enabled { 1.0 } else { 0.6 };
    shadow(c, cx, cy, r, 0.9);
    let shade = |v: u8| Rgba::rgb(v, v, v);
    if serrated {
        let teeth = 18;
        let mut pts = Vec::with_capacity(teeth * 4);
        for k in 0..teeth {
            let base = 360.0 * k as f32 / teeth as f32;
            for (da, rr) in [(0.0, 0.9), (4.0, 1.0), (10.0, 1.0), (14.0, 0.9)] {
                pts.push(polar(center, base + da, r * rr));
            }
        }
        c.fill_polygon(&pts, &Paint::Solid(shade(20)));
        for k in 0..teeth {
            let a = 360.0 * k as f32 / teeth as f32 + 7.0;
            c.line(polar(center, a, r * 0.72), polar(center, a, r * 0.98), 0.5, Cap::Flat, &Paint::Solid(Rgba::alpha(190, 190, 195, 70)));
        }
    } else {
        c.fill_circle(cx, cy, r, &Paint::Solid(shade(16)));
        c.arc(cx - r + 0.5, cy - r + 0.5, 2.0 * r - 1.0, 100.0, 80.0, 0.8, Cap::Round, Rgba::alpha(255, 255, 255, 60));
    }
    // The top face: darker at the rim, a soft sheen up left
    let top = r * 0.86;
    c.fill_circle(
        cx,
        cy,
        top,
        &Paint::Radial {
            cx: cx - top * 0.35,
            cy: cy - top * 0.45,
            radius: top * 1.7,
            stops: vec![(0.0, shade((52.0 * dim) as u8)), (0.5, shade((20.0 * dim) as u8)), (1.0, shade(7))],
        },
    );
    // The pointer: a white bar from near the middle to the rim, with a faint shadow
    let (p0, p1) = (polar(center, angle, r * 0.12), polar(center, angle, r * 0.82));
    c.line((p0.0 + 0.5, p0.1 + 0.7), (p1.0 + 0.5, p1.1 + 0.7), 1.7, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    let ink = (236.0 * dim) as u8;
    c.line(p0, p1, 1.5, Cap::Flat, &Paint::Solid(Rgba::rgb(ink, ink, (ink as f32 * 0.97) as u8)));
}

/// The SLAM!'s three-position toggle: a hexagonal nut and a chrome lever; `position` 0 up, 1 in the middle (the lever
/// toward the viewer: a ball), 2 down
pub fn draw_slam_toggle(c: &mut Canvas, center: (f32, f32), position: usize, enabled: bool) {
    let (cx, cy) = center;
    let alpha = if enabled { 255 } else { 150 };
    let nut: Vec<(f32, f32)> = (0..6).map(|k| polar(center, 30.0 + 60.0 * k as f32, 6.4)).collect();
    c.fill_polygon(&nut.iter().map(|p| (p.0 + 0.7, p.1 + 1.2)).collect::<Vec<_>>(), &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    c.fill_polygon(
        &nut,
        &Paint::Linear {
            x0: cx - 6.0,
            y0: cy - 6.0,
            x1: cx + 6.0,
            y1: cy + 6.0,
            stops: vec![(0.0, Rgba::alpha(214, 216, 218, alpha)), (0.5, Rgba::alpha(126, 130, 134, alpha)), (1.0, Rgba::alpha(176, 180, 184, alpha))],
        },
    );
    let chrome = |y: f32| Paint::Radial {
        cx: cx - 1.0,
        cy: y - 2.0,
        radius: 9.0,
        stops: vec![(0.0, Rgba::alpha(250, 250, 250, alpha)), (0.5, Rgba::alpha(165, 169, 172, alpha)), (1.0, Rgba::alpha(88, 92, 96, alpha))],
    };
    match position {
        1 => {
            c.fill_circle(cx + 0.5, cy + 1.0, 3.4, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
            c.fill_circle(cx, cy, 3.4, &chrome(cy));
            c.fill_circle(cx - 0.9, cy - 1.0, 0.9, &Paint::Solid(Rgba::alpha(255, 255, 255, 220)));
        }
        p => {
            let tip = (cx, if p == 0 { cy - 8.0 } else { cy + 8.0 });
            c.line((cx + 1.2, cy + 1.6), (tip.0 + 1.4, tip.1 + 2.0), 3.4, Cap::Round, &Paint::Solid(Rgba::alpha(0, 0, 0, 80)));
            c.line((cx, cy), tip, 2.8, Cap::Round, &chrome(cy));
            c.fill_circle(tip.0, tip.1, 2.3, &chrome(tip.1));
            c.fill_circle(tip.0 - 0.7, tip.1 - 0.7, 0.8, &Paint::Solid(Rgba::alpha(255, 255, 255, 220)));
        }
    }
}

/// A toggle switch's chrome bat lever out of its bushing at `center`, up or down
pub fn draw_toggle(c: &mut Canvas, center: (f32, f32), up: bool) {
    let (cx, cy) = center;
    let tip = (cx, if up { cy - 12.5 } else { cy + 12.5 });
    // Its shadow on the panel, falling down right
    c.line((cx + 1.4, cy + 1.8), (tip.0 + 1.6, tip.1 + 2.2), 3.6, Cap::Round, &Paint::Solid(Rgba::alpha(0, 0, 0, 70)));
    let chrome = Paint::Radial {
        cx: cx - 1.6,
        cy: (cy + tip.1) / 2.0 - 3.0,
        radius: 12.0,
        stops: vec![(0.0, Rgba::rgb(245, 246, 246)), (0.5, Rgba::rgb(160, 164, 166)), (1.0, Rgba::rgb(90, 94, 96))],
    };
    c.line(center, tip, 3.0, Cap::Round, &chrome);
    c.fill_circle(tip.0, tip.1, 2.6, &chrome);
    c.fill_circle(tip.0 - 0.8, tip.1 - 0.8, 0.9, &Paint::Solid(Rgba::alpha(255, 255, 255, 200)));
}

/// A moving-coil meter's needle from its pivot at `angle` degrees (0 upright), seen between radii `from` and `to`,
/// with its shadow on the face
pub fn draw_needle(c: &mut Canvas, pivot: (f32, f32), angle: f32, from: f32, to: f32) {
    let (p, q) = (polar(pivot, angle, from), polar(pivot, angle, to));
    c.line((p.0 + 1.3, p.1 + 1.8), (q.0 + 1.3, q.1 + 1.8), 1.0, Cap::Round, &Paint::Solid(Rgba::alpha(60, 45, 20, 70)));
    c.line(p, q, 0.9, Cap::Round, &Paint::Solid(Rgba::rgb(20, 20, 22)));
}

/// A needle for a black meter face: white, with a faint shadow
pub fn draw_needle_white(c: &mut Canvas, pivot: (f32, f32), angle: f32, from: f32, to: f32) {
    let (p, q) = (polar(pivot, angle, from), polar(pivot, angle, to));
    c.line(p, q, 0.9, Cap::Round, &Paint::Solid(Rgba::rgb(250, 250, 248)));
}

/// A VU meter's movement (ANSI C16.5: 99 % of the way in 300 ms, overshooting by about 1 %): its needle's deflection
/// (0 to 1 of the scale) after `history`, the readings (deflections, 0 to 1) and their ages in milliseconds, oldest
/// first. The surface draws again each frame from the panel's history, so the movement starts at rest at its oldest
/// reading
pub fn vu_ballistics(history: &[(f32, f32)]) -> f32 {
    let Some(&(first_age, first)) = history.first() else { return 0.0 };
    // A second-order movement: 2.3 Hz, damped at 0.81
    let (omega, zeta) = (2.0 * std::f32::consts::PI * 2.3, 0.81);
    let (mut x, mut v) = (first, 0.0f32);
    let mut age = first_age;
    for &(a, target) in &history[1..] {
        let mut dt = ((age - a) / 1000.0).max(0.0);
        age = a;
        // Small steps, for stability whatever the frames' spacing
        while dt > 0.0 {
            let h = dt.min(0.004);
            let acc = omega * omega * (target - x) - 2.0 * zeta * omega * v;
            v += acc * h;
            x += v * h;
            dt -= h;
        }
    }
    x.clamp(-0.05, 1.08)
}
