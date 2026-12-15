//! The analog units' A/B: each netlist of `spice/` run by [`lm_dsp::circuit::Circuit`] against ngspice running the
//! same text (with the same devices, `circuit::devices::spice_library`). It tests the model, not the time step: both
//! run finely ([`OVERSAMPLING`] times the case's rate; ngspice's steps at most as long, then interpolated on the
//! case's samples), so that both are near the continuous circuit's answer.
//!
//! The references are in `spice/refs`, made by ngspice when `LM_NGSPICE=1` (ngspice on the PATH); without it the
//! test compares against them, so that it runs where ngspice is not installed.

#![allow(clippy::print_stderr)]

use std::path::{Path, PathBuf};

use lm_dsp::circuit::{Circuit, devices::spice_library};
use lm_dsp::math::{log10, sin};

struct Case {
    name: &'static str,
    /// The netlist file in `spice/`
    netlist: &'static str,
    /// The probe compared
    probe: &'static str,
    rate: f64,
    /// Peak volts and Hz of the input sine
    amplitude: f64,
    frequency: f64,
    samples: usize,
    /// Compared from this sample on (the start's transient is the same in both, but not worth the time)
    from: usize,
    /// The worst difference allowed, dB under the probe's peak
    tolerance_db: f64,
    /// ngspice's tolerances: the tightest it converges with (a big circuit's hundreds of volts and microfarads do not
    /// leave the room in double precision that a small one's do)
    options: &'static str,
    /// Text replaced in the netlist first (a button pushed, a pot turned), and the DC volts of its other inputs (after
    /// the first, the sine)
    edits: &'static [(&'static str, &'static str)],
    dc: &'static [f64],
    /// ngspice's `.nodeset`, where its operating point would land on another of the circuit's (a class A stage's
    /// latched one, which the engine's supplies ramped up, as at power on, never reach)
    nodeset: &'static str,
}

const TIGHT: &str = "reltol=1e-7 abstol=1e-14 vntol=1e-10 chgtol=1e-18 trtol=1";
const BIG: &str = "reltol=3e-5 abstol=1e-12 vntol=1e-9";
/// With a shunt on every node (a transformer between two coupling capacitors floats at DC, which ngspice's operating
/// point cannot solve; the engine's gmin does) and tolerances that let its J109 followers' transient through
const SHUNTED: &str = "reltol=1e-3 abstol=1e-10 vntol=1e-6 rshunt=1e12 gmin=1e-10 itl4=200";
/// Where both simulators meet on a big circuit, from 8 times its rate up: ngspice's looser tolerance, and the slow
/// modes (a supply's 0.7 s, an output transformer's 4 Hz resonance) that a fine step puts next to 1 in the state
/// matrix's eigenvalues
const BIG_FLOOR: f64 = -75.0;

const CASES: &[Case] = &[
    Case {
        name: "triode-small",
        netlist: "triode.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.05,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "triode-clipping",
        netlist: "triode.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 4.0,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "core-saturating",
        netlist: "core.cir",
        probe: "out",
        rate: 48000.0,
        amplitude: 20.0,
        frequency: 30.0,
        samples: 9600,
        from: 0,
        tolerance_db: -80.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "diode-clipper",
        netlist: "clipper.cir",
        probe: "out",
        rate: 192000.0,
        amplitude: 2.0,
        frequency: 1000.0,
        samples: 3840,
        from: 0,
        tolerance_db: -80.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "pentode",
        netlist: "pentode.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 3.0,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "bjt",
        netlist: "bjt.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.005,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // Driven from rail to rail: the transistor saturating and cutting off, corners that neither simulator's steps
    // follow as closely
    Case {
        name: "bjt-clipping",
        netlist: "bjt.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.3,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "pnp",
        netlist: "pnp.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 3.0,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "jfet",
        netlist: "jfet.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 2.0,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The LA-2A's audio path, its cell dark, at its GAIN pot's middle: +10 dBm out, its nominal level
    Case {
        name: "la2a-audio",
        netlist: "la2a.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.045,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "la2a-audio-lows",
        netlist: "la2a.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.045,
        frequency: 40.0,
        samples: 9600,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // At its maximum output, +16 dBm, where its distortion rises (0.75 % in the manual)
    Case {
        name: "la2a-audio-hot",
        netlist: "la2a.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.09,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // Its sidechain driving the panel hard
    Case {
        name: "la2a-sidechain",
        netlist: "la2a-sidechain.cir",
        probe: "el",
        rate: 48000.0,
        amplitude: 0.3,
        frequency: 1000.0,
        samples: 2400,
        from: 0,
        tolerance_db: -80.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The 6386 remote-cutoff triode, a large swing through its curves (its gain falling as the grid goes negative)
    Case {
        name: "remote-triode",
        netlist: "remote-triode.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 8.0,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Fairchild 670's signal amplifier, its 6386s at rest (the control line at the ZERO bias), and with 10 dB of
    // gain reduction (the control at -52 V), where the remote cutoff bends the most
    Case {
        name: "670-audio",
        netlist: "fairchild670.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.5,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[-7.2],
        nodeset: "",
    },
    Case {
        name: "670-audio-limiting",
        netlist: "fairchild670.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 1.5,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[-52.0],
        nodeset: "",
    },
    // The Altec 436C: the signal path at rest (the 6BC8s' grids at the control line's rest), and driven hard so that
    // the 6AL5 conducts (its control line moving, the 6CG7s near their limit)
    Case {
        name: "altec436-audio",
        netlist: "altec436.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.01,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "altec436-compressing",
        netlist: "altec436.cir",
        probe: "control",
        rate: 96000.0,
        amplitude: 0.2,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The RCA BA-6A: the signal path at rest (6SK7 pair, 6J7 pair, 6V6-GT pair), and driven hard so that the 6H6
    // conducts and the control line moves
    Case {
        name: "rca-ba6a-audio",
        netlist: "rca-ba6a.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.005,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -65.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "rca-ba6a-limiting",
        netlist: "rca-ba6a.cir",
        probe: "control",
        rate: 96000.0,
        amplitude: 0.2,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -65.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // Its sidechain, AC THRESHOLD fully clockwise and DC THRESHOLD at the factory's, time constant 1: the 12AX7s'
    // crossover, the 6973s into T104, the bridge charging the time constants
    Case {
        name: "670-sidechain",
        netlist: "fairchild670-sidechain.cir",
        probe: "control",
        rate: 96000.0,
        amplitude: 3.0,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[
            ("R1a sa wa 50k", "R1a sa wa 1"),
            ("R3a wa ca 1", "R3a wa ca 50k"),
            ("R1b sb wb 50k", "R1b sb wb 1"),
            ("R3b wb cb 1", "R3b wb cb 50k"),
            ("R117a dc ctl 50k", "R117a dc ctl 80k"),
            ("R117b dc kc 50k", "R117b dc kc 20k"),
            ("RSR68 rp r68 1e12", "RSR68 rp r68 0.1"),
        ],
        dc: &[],
        nodeset: "",
    },
    // The Ibanez TS808's reference circuit: the clipping stage's diode pair at 1 kHz, a sine of 50 mV and of 400 mV
    // (the diodes just conducting, and driven hard), DRIVE at 200k, the tone and the volume at the middle
    Case {
        name: "ts808-clipping",
        netlist: "ts808.cir",
        probe: "clip",
        rate: 192000.0,
        amplitude: 0.05,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "ts808-driven",
        netlist: "ts808.cir",
        probe: "out",
        rate: 192000.0,
        amplitude: 0.4,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Klon Centaur's reference circuit: the clipper's node at 1 kHz, 50 mV and 400 mV, GAIN, TREBLE and OUTPUT at the middle
    Case {
        name: "klon-clipping",
        netlist: "klon.cir",
        probe: "clip",
        rate: 192000.0,
        amplitude: 0.05,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "klon-driven",
        netlist: "klon.cir",
        probe: "out",
        rate: 192000.0,
        amplitude: 0.4,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The MXR Phase 90's reference circuit: the four JFET all-pass stages and the mixer at 1 kHz with the gates held
    // (the LFO's input at DC) at -1.9 V and -1.75 V, 50 mV and 400 mV (the channel's curvature)
    Case {
        name: "phase90-low",
        netlist: "phase90.cir",
        probe: "out",
        rate: 192000.0,
        amplitude: 0.05,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[-1.9],
        nodeset: "",
    },
    Case {
        name: "phase90-high",
        netlist: "phase90.cir",
        probe: "out",
        rate: 192000.0,
        amplitude: 0.4,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[-1.75],
        nodeset: "",
    },
    // The Fulltone OCD's reference circuit: the clipper's node at 1 kHz, 20 mV and 200 mV, DRIVE at 1M (the circuit's own),
    // TONE and VOLUME at the middle, the switch at LP
    Case {
        name: "ocd-clipping",
        netlist: "ocd.cir",
        probe: "clip",
        rate: 192000.0,
        amplitude: 0.02,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "ocd-driven",
        netlist: "ocd.cir",
        probe: "out",
        rate: 192000.0,
        amplitude: 0.2,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Boss DD-3's analog filters (the input's anti-alias pair and the output's reconstruction pair), 6 kHz
    Case {
        name: "dd3-input-filter",
        netlist: "dd3.cir",
        probe: "ain",
        rate: 192000.0,
        amplitude: 1.0,
        frequency: 6000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "dd3-output-filter",
        netlist: "dd3.cir",
        probe: "dout",
        rate: 192000.0,
        amplitude: 1.0,
        frequency: 4000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Fulltone OCD's reference circuit: the clipper's node at 1 kHz, 20 mV and 200 mV, DRIVE at 1M (the circuit's own),
    // TONE and VOLUME at the middle, the switch at LP
    Case {
        name: "ocd-clipping",
        netlist: "ocd.cir",
        probe: "clip",
        rate: 192000.0,
        amplitude: 0.02,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "ocd-driven",
        netlist: "ocd.cir",
        probe: "out",
        rate: 192000.0,
        amplitude: 0.2,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Boss DD-3's analog filters (the input's anti-alias pair and the output's reconstruction pair), 6 kHz
    Case {
        name: "dd3-input-filter",
        netlist: "dd3.cir",
        probe: "ain",
        rate: 192000.0,
        amplitude: 1.0,
        frequency: 6000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "dd3-output-filter",
        netlist: "dd3.cir",
        probe: "dout",
        rate: 192000.0,
        amplitude: 1.0,
        frequency: 4000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Boss CE-2's audio path (the BBD a gain): the output at 1 kHz and the wet path's node at 4 kHz
    Case {
        name: "ce2-out",
        netlist: "ce2.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.05,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "ce2-wet",
        netlist: "ce2.cir",
        probe: "wet",
        rate: 96000.0,
        amplitude: 0.05,
        frequency: 4000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Boss BD-2's reference circuit: the clipper's node at 1 kHz, 200 mV, and the output at 400 mV, GAIN, TONE and LEVEL at the middle
    Case {
        name: "bd2-clipping",
        netlist: "bd2.cir",
        probe: "clip",
        rate: 192000.0,
        amplitude: 0.2,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "bd2-driven",
        netlist: "bd2.cir",
        probe: "out",
        rate: 192000.0,
        amplitude: 0.4,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Pultec EQP-1A, flat: the passive network, the push-pull amplifier and its feedback winding
    Case {
        name: "pultec-eqp1a",
        netlist: "pultec-eqp1a.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 3.0,
        frequency: 1000.0,
        samples: 9600,
        from: 2400,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Pultec MEQ-5, its low peak at 300 cps full
    Case {
        name: "pultec-meq5",
        netlist: "pultec-meq5.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 1.0,
        frequency: 300.0,
        samples: 9600,
        from: 2400,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[("RSLt3 lw lt3 1e8", "RSLt3 lw lt3 0.1"), ("RSLc1 lc lcc1 1e8", "RSLc1 lc lcc1 0.1")],
        dc: &[],
        nodeset: "",
    },
    // The Pultec MEQ-5 with its three sections in (the low peak at 500 cps, the mid dip at 1 kc, the high peak at 3 kc,
    // each pot at half): the resonances, the amplifier
    Case {
        name: "pultec-meq5-sections",
        netlist: "pultec-meq5.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 3.0,
        frequency: 1000.0,
        samples: 9600,
        from: 2400,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[
            ("RSLt3 lw lt3 1e8", "RSLt3 lw lt3 0.1"),
            ("RSLc2 lc lcc2 1e8", "RSLc2 lc lcc2 0.1"),
            ("RLBa a lw 1", "RLBa a lw 1250"),
            ("RLBb lw n1 2.5k", "RLBb lw n1 1250"),
            ("RSMt2 mq mt2 1e8", "RSMt2 mq mt2 0.1"),
            ("RSMc4 mc mcc4 1e8", "RSMc4 mc mcc4 0.1"),
            ("RMCa n2 mw 2.5k", "RMCa n2 mw 1250"),
            ("RMCb mw 0 1", "RMCb mw 0 1250"),
            ("RSHt1 hw ht1 1e8", "RSHt1 hw ht1 0.1"),
            ("RSHc2 hc hcc2 1e8", "RSHc2 hc hcc2 0.1"),
            ("RHBa n2 hw 1", "RHBa n2 hw 5k"),
            ("RHBb hw b 10k", "RHBb hw b 5k"),
        ],
        dc: &[],
        nodeset: "",
    },
    // The API 560 with its 1 kHz slider at +12 dB and its 250 Hz one at -12 dB: the resonators, the 2520, the transformer
    Case {
        name: "api560",
        netlist: "api560.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 3.0,
        frequency: 1000.0,
        samples: 9600,
        from: 2400,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[
            ("RA6 in w6 5k", "RA6 in w6 150"),
            ("RB6 w6 o 5k", "RB6 w6 o 9.85k"),
            ("RA4 in w4 5k", "RA4 in w4 9k"),
            ("RB4 w4 o 5k", "RB4 w4 o 1k"),
        ],
        dc: &[],
        nodeset: "",
    },
    // The API 550A with its low band a 100 Hz peak at +12 dB: the reciprocal branch round the 2520
    Case {
        name: "api550a",
        netlist: "api550a.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 3.0,
        frequency: 100.0,
        samples: 19200,
        from: 4800,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[
            ("RBa0 a bp0 1e8", "RBa0 a bp0 0.1"),
            ("RBm0 m bq0 1e8", "RBm0 m bq0 0.1"),
            ("RG0 bp0 g0 1", "RG0 bp0 g0 260.45"),
            ("RSLp0_3 g0 lk0p3 1e8", "RSLp0_3 g0 lk0p3 0.1"),
            ("RSCp0_3 x0 cc0p3 1e8", "RSCp0_3 x0 cc0p3 0.1"),
        ],
        dc: &[],
        nodeset: "",
    },
    // The API 550B with its high-mid band cutting 12 dB at 3 kHz and its high band boosting 6 dB at 10 kHz (peaks): both
    // branches on the one amplifier
    Case {
        name: "api550b",
        netlist: "api550b.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 3.0,
        frequency: 3000.0,
        samples: 9600,
        from: 2400,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[
            ("RCm2 m bp2 1e8", "RCm2 m bp2 0.1"),
            ("RCo2 ob bq2 1e8", "RCo2 ob bq2 0.1"),
            ("RG2 bp2 g2 1", "RG2 bp2 g2 260.45"),
            ("RSLp2_2 g2 lk2p2 1e8", "RSLp2_2 g2 lk2p2 0.1"),
            ("RSCp2_2 x2 cc2p2 1e8", "RSCp2_2 x2 cc2p2 0.1"),
            ("RBa3 a bp3 1e8", "RBa3 a bp3 0.1"),
            ("RBm3 m bq3 1e8", "RBm3 m bq3 0.1"),
            ("RG3 bp3 g3 1", "RG3 bp3 g3 929.76"),
            ("RSLp3_3 g3 lk3p3 1e8", "RSLp3_3 g3 lk3p3 0.1"),
            ("RSCp3_3 x3 cc3p3 1e8", "RSCp3_3 x3 cc3p3 0.1"),
        ],
        dc: &[],
        nodeset: "",
    },
    // The RE-201's BASS and TREBLE at their middles: the Baxandall network, the amplifier by its transconductance
    Case {
        name: "re201-tone",
        netlist: "re201-tone.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.5,
        frequency: 200.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Fender 6G15's driver (DWELL at its middle), driven into the 6V6's saturation, and its recovery and mixer
    Case {
        name: "6g15-driver",
        netlist: "fender6g15-driver.cir",
        probe: "coil",
        rate: 96000.0,
        amplitude: 0.2,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "6g15-recovery",
        netlist: "fender6g15-recovery.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.01,
        frequency: 1000.0,
        samples: 9600,
        from: 4800,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[],
        dc: &[0.0],
        nodeset: "",
    },
    // The dbx 160X's gain control: the detector's output swept through the threshold, the OverEasy curve's diodes
    // and the hard knee's rectifier
    Case {
        name: "dbx160x-easy",
        netlist: "dbx160x-control.cir",
        probe: "easy",
        rate: 48000.0,
        amplitude: 0.3,
        frequency: 50.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "dbx160x-hard",
        netlist: "dbx160x-control.cir",
        probe: "hard",
        rate: 48000.0,
        amplitude: 0.3,
        frequency: 50.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The 1176LN's input, gain reduction stage and preamplifier, its FET part on (the control at -1.25 V)
    Case {
        name: "1176-audio",
        netlist: "urei1176.cir",
        probe: "preamp",
        rate: 96000.0,
        amplitude: 0.15,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[-1.25],
        nodeset: "",
    },
    // Driven to where the FET's channel and the preamplifier bend
    // The MXR Dyna Comp's reference circuit: the CA3080's output node at 50 mV (the OTA in its tanh, the envelope falling),
    // and the output at 400 mV (the detectors discharging C10 hard), SENSITIVITY and OUTPUT at the middle
    Case {
        name: "dynacomp-ota",
        netlist: "dynacomp.cir",
        probe: "ota",
        rate: 96000.0,
        amplitude: 0.05,
        frequency: 1000.0,
        samples: 4800,
        from: 2400,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[],
        dc: &[0.0],
        nodeset: "",
    },
    Case {
        name: "dynacomp-driven",
        netlist: "dynacomp.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.4,
        frequency: 1000.0,
        samples: 4800,
        from: 2400,
        tolerance_db: -60.0,
        options: BIG,
        edits: &[],
        dc: &[0.0],
        nodeset: "",
    },
    Case {
        name: "1176-audio-hot",
        netlist: "urei1176.cir",
        probe: "preamp",
        rate: 96000.0,
        amplitude: 0.5,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[-1.25],
        nodeset: "",
    },
    // Its output amplifier into the transformer, at +16 dBu, and clipping (hard edges, which both simulators step over
    // finitely: as the bjt's clipping case)
    Case {
        name: "1176-output",
        netlist: "urei1176-output.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.3,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "v(vf)=25 v(brn)=30",
    },
    Case {
        name: "1176-output-clipping",
        netlist: "urei1176-output.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 1.2,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -65.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "v(vf)=25 v(brn)=30",
    },
    // The Neve 1073's equalizer and filter: HF boosted, LF boosted at 110 Hz, the mid at 1.6 kHz boosted, the 160 Hz filter in
    // (the clone's inductors, the amplifiers by their transconductance), at 1 kHz
    Case {
        name: "neve1073-eq",
        netlist: "neve1073-eq.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 1.0,
        frequency: 1600.0,
        samples: 9600,
        from: 2400,
        tolerance_db: -75.0,
        options: BIG,
        edits: &[
            ("RHa hf3 hw 5k", "RHa hf3 hw 1.5k"),
            ("RHb hw hf1 5k", "RHb hw hf1 8.5k"),
            ("RLa lf1 lw 25k", "RLa lf1 lw 8k"),
            ("RLb lw lf3 25k", "RLb lw lf3 42k"),
            ("RSLa0 lf1 la0 0.1", "RSLa0 lf1 la0 1e8"),
            ("RSLb0 lf3 lb0 0.1", "RSLb0 lf3 lb0 1e8"),
            ("RSLa2 lf1 la2 1e8", "RSLa2 lf1 la2 0.1"),
            ("RSLb2 lf3 lb2 1e8", "RSLb2 lf3 lb2 0.1"),
            ("RMa out1 mw 5k", "RMa out1 mw 1.2k"),
            ("RMb mw out2 5k", "RMb mw out2 8.8k"),
            ("RSM0 t mt0 0.1", "RSM0 t mt0 1e8"),
            ("RSM2 t mt2 1e8", "RSM2 t mt2 0.1"),
            ("RSBP hin bp 0.1", "RSBP hin bp 1e8"),
            ("RSA2 hin ca2 1e8", "RSA2 hin ca2 0.1"),
            ("RSB2 hout cb2 1e8", "RSB2 hout cb2 0.1"),
        ],
        dc: &[],
        nodeset: "",
    },
    // The same at 120 Hz, in the low shelf's and the filter's slopes
    Case {
        name: "neve1073-eq-low",
        netlist: "neve1073-eq.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 1.0,
        frequency: 120.0,
        samples: 19200,
        from: 9600,
        tolerance_db: -75.0,
        options: BIG,
        edits: &[
            ("RLa lf1 lw 25k", "RLa lf1 lw 8k"),
            ("RLb lw lf3 25k", "RLb lw lf3 42k"),
            ("RSBP hin bp 0.1", "RSBP hin bp 1e8"),
            ("RSA1 hin ca1 1e8", "RSA1 hin ca1 0.1"),
            ("RSB1 hout cb1 1e8", "RSB1 hout cb1 0.1"),
        ],
        dc: &[],
        nodeset: "",
    },
    // The 1073's input transformer core behind its source: saturating at 40 Hz
    Case {
        name: "neve1073-transformer",
        netlist: "neve1073-transformer.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 8.0,
        frequency: 40.0,
        samples: 9600,
        from: 2400,
        tolerance_db: -80.0,
        options: TIGHT,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // Its sidechain on 20:1, rectifying into C22
    Case {
        name: "1176-sidechain",
        netlist: "urei1176-sidechain.cir",
        probe: "gr",
        rate: 96000.0,
        amplitude: 1.5,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[("RS20 e bus 1e12", "RS20 e bus 0.1"), ("RT20 l3 mid 1e12", "RT20 l3 mid 0.1")],
        dc: &[],
        nodeset: "",
    },
    // The API 2500's THRUST filters (the reconstruction of the manual's graphs), its knees and its output transformer
    Case {
        name: "api2500-thrust-med-100",
        netlist: "api2500-thrust-med.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.1,
        frequency: 100.0,
        samples: 4800,
        from: 480,
        tolerance_db: -80.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "api2500-thrust-med-5000",
        netlist: "api2500-thrust-med.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.1,
        frequency: 5000.0,
        samples: 4800,
        from: 480,
        tolerance_db: -80.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "api2500-thrust-loud-100",
        netlist: "api2500-thrust-loud.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.1,
        frequency: 100.0,
        samples: 4800,
        from: 480,
        tolerance_db: -80.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "api2500-thrust-loud-5000",
        netlist: "api2500-thrust-loud.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.1,
        frequency: 5000.0,
        samples: 4800,
        from: 480,
        tolerance_db: -80.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "api2500-knee-hard",
        netlist: "api2500-control.cir",
        probe: "hard",
        rate: 48000.0,
        amplitude: 0.3,
        frequency: 50.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "api2500-knee-med",
        netlist: "api2500-control.cir",
        probe: "med",
        rate: 48000.0,
        amplitude: 0.3,
        frequency: 50.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "api2500-knee-soft",
        netlist: "api2500-control.cir",
        probe: "soft",
        rate: 48000.0,
        amplitude: 0.3,
        frequency: 50.0,
        samples: 4800,
        from: 0,
        tolerance_db: -80.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "api2500-output",
        netlist: "api2500-output.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 1.0,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "ssl-bus-level",
        netlist: "ssl-bus-control.cir",
        probe: "lvl",
        rate: 96000.0,
        amplitude: 2.0,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -68.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "ssl-bus-control",
        netlist: "ssl-bus-control.cir",
        probe: "ctl",
        rate: 96000.0,
        amplitude: 3.1623,
        frequency: 5000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -68.0,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    Case {
        name: "api2500-output-hot",
        netlist: "api2500-output.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 27.5,
        frequency: 30.0,
        samples: 9600,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[],
        nodeset: "",
    },
    // The Neve 33609/J's channel (board 11475, the 10640 and the transformers), the compressor out: the audio path at +4 dBu
    // through T2, the pad, the bridge, the followers, T1, the amplifier and T3
    Case {
        name: "neve33609-audio",
        netlist: "neve33609.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 1.5,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: -48.0,
        options: SHUNTED,
        edits: &[("RCIN w1 cin 0.1", "RCIN w1 cin 1e12")],
        dc: &[],
        nodeset: "",
    },
    // The compressor at 2:1 with its threshold at -20 dBu, an input 12 dB over it: the sidechain charging C13
    Case {
        name: "neve33609-compress",
        netlist: "neve33609.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.3,
        frequency: 1000.0,
        samples: 4800,
        from: 2400,
        tolerance_db: -32.0,
        options: SHUNTED,
        edits: &[("RTH th 0 1k", "RTH th 0 243"), ("RRAT rr 0 1k", "RRAT rr 0 433"), ("RRECC c13 vref 10k", "RRECC c13 vref 4.5k")],
        dc: &[],
        nodeset: "",
    },
    // The limiter alone (compressor out) driven well over its level: the splitter, the rectifier, TR11 and TR7, TR12 into C14
    Case {
        name: "neve33609-limit",
        netlist: "neve33609.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 4.0,
        frequency: 1000.0,
        samples: 4800,
        from: 2400,
        tolerance_db: -55.0,
        options: SHUNTED,
        edits: &[("RCIN w1 cin 0.1", "RCIN w1 cin 1e12"), ("RLIM pr i39 1k", "RLIM pr i39 400"), ("RRECL c14 vref 10k", "RRECL c14 vref 2.3k")],
        dc: &[],
        nodeset: "",
    },
    // The Gates Sta-Level's signal amplifier at rest and with 10 V on the control line (the 6386s bending), and its
    // delayed rectifier (the 6AL5s' conduction, the bias network's charge)
    Case {
        name: "gates-sta-level-audio",
        netlist: "gates-sta-level.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.002,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[0.0],
        nodeset: "",
    },
    Case {
        name: "gates-sta-level-audio-limiting",
        netlist: "gates-sta-level.cir",
        probe: "out",
        rate: 96000.0,
        amplitude: 0.05,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[-10.0],
        nodeset: "",
    },
    Case {
        name: "gates-sta-level-sidechain",
        netlist: "gates-sta-level-sidechain.cir",
        probe: "p",
        rate: 96000.0,
        amplitude: 60.0,
        frequency: 1000.0,
        samples: 4800,
        from: 0,
        tolerance_db: BIG_FLOOR,
        options: BIG,
        edits: &[],
        dc: &[0.0],
        nodeset: "",
    },
];

/// How much finer than the case's rate both run
const OVERSAMPLING: usize = 16;

fn spice_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("spice")
}

/// The netlist with its first input as a sine, the others at their DC volts
fn with_sine(netlist: &str, amplitude: f64, frequency: f64, dc: &[f64]) -> String {
    let mut inputs = 0;
    netlist
        .lines()
        .map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.first().is_some_and(|w| w.to_ascii_lowercase().starts_with("vin")) {
                inputs += 1;
                if inputs == 1 {
                    format!("{} {} {} DC 0 SIN(0 {amplitude} {frequency})\n", words[0], words[1], words[2])
                } else {
                    format!("{} {} {} DC {}\n", words[0], words[1], words[2], dc[inputs - 2])
                }
            } else {
                format!("{line}\n")
            }
        })
        .collect()
}

/// The case's netlist, edited
fn edited(case: &Case, netlist: &str) -> String {
    let mut text = netlist.to_string();
    for (from, to) in case.edits {
        assert!(text.contains(from), "{}: no {from}", case.name);
        text = text.replace(from, to);
    }
    text
}

fn probe_nodes(netlist: &str, probe: &str) -> (String, String) {
    for line in netlist.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.len() >= 3 && words[0] == "*@" && words[1] == "output" && words[2] == probe {
            return (words[3].to_string(), words.get(4).unwrap_or(&"0").to_string());
        }
    }
    panic!("no probe {probe}");
}

fn ngspice(case: &Case, netlist: &str) -> Vec<f32> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("spice");
    std::fs::create_dir_all(&dir).unwrap();
    let library = dir.join("library.lib");
    std::fs::write(&library, spice_library()).unwrap();
    let data = dir.join(format!("{}.data", case.name));
    let period = 1.0 / case.rate;
    let stop = period * (case.samples - 1) as f64;
    let (a, b) = probe_nodes(netlist, case.probe);
    let vector = if b == "0" { format!("v({a})") } else { format!("v({a},{b})") };
    let deck = format!(
        "* {name}\n.include {library}\n{body}.options method=trap {options}\n{nodeset}.control\ntran {period:e} {stop:e} 0 {step:e}\nlinearize {vector}\nset wr_singlescale\n\
         wrdata {data} {vector}\nquit\n.endc\n.end\n",
        name = case.name,
        options = case.options,
        nodeset = if case.nodeset.is_empty() { String::new() } else { format!(".nodeset {}\n", case.nodeset) },
        step = period / OVERSAMPLING as f64,
        library = library.display(),
        body = with_sine(netlist, case.amplitude, case.frequency, case.dc),
        data = data.display(),
    );
    let deck_path = dir.join(format!("{}.cir", case.name));
    std::fs::write(&deck_path, deck).unwrap();
    let out = std::process::Command::new("ngspice").arg("-b").arg(&deck_path).output().expect("ngspice");
    assert!(out.status.success(), "ngspice: {}", String::from_utf8_lossy(&out.stderr));
    let text = std::fs::read_to_string(&data).unwrap();
    let values: Vec<f32> = text
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            words.next()?.parse::<f64>().ok()?;
            words.next()?.parse::<f64>().ok().map(|v| v as f32)
        })
        .collect();
    assert_eq!(values.len(), case.samples, "{}: ngspice gave {} points", case.name, values.len());
    values
}

fn reference(case: &Case, netlist: &str) -> Vec<f32> {
    let path = spice_dir().join("refs").join(format!("{}.f32", case.name));
    // (LM_NGSPICE=1 makes every reference; LM_NGSPICE=name only the cases whose name contains it)
    let make = std::env::var("LM_NGSPICE").is_ok_and(|v| v == "1" || case.name.contains(&v));
    if make {
        let values = ngspice(case, netlist);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write(&path, bytes).unwrap();
        values
    } else {
        let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("{} (make it with LM_NGSPICE=1)", path.display()));
        bytes.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
    }
}

fn run(case: &Case, netlist: &str) -> Vec<f32> {
    let rate = case.rate * OVERSAMPLING as f64;
    let mut circuit = Circuit::from_text(netlist, rate).unwrap();
    let mut inputs = vec![0.0; 1 + case.dc.len()];
    inputs[1..].copy_from_slice(case.dc);
    if !case.dc.is_empty() {
        // (ngspice's operating point is the one with the DC inputs in)
        circuit.settle(&inputs).unwrap();
    }
    let probe = circuit.probe(case.probe).unwrap();
    let mut out = vec![0.0; circuit.probes()];
    (0..(case.samples - 1) * OVERSAMPLING + 1)
        .filter_map(|n| {
            let t = n as f64 / rate;
            inputs[0] = case.amplitude * sin(2.0 * std::f64::consts::PI * case.frequency * t);
            circuit.step(&inputs, &mut out);
            (n % OVERSAMPLING == 0).then_some(out[probe] as f32)
        })
        .collect()
}

#[test]
fn circuits_match_ngspice() {
    let mut failures = Vec::new();
    for case in CASES {
        // (LM_CASE=prefix: only the cases whose name starts so, to remake a few references)
        if std::env::var("LM_CASE").is_ok_and(|f| !case.name.starts_with(&f)) {
            continue;
        }
        let netlist = edited(case, &std::fs::read_to_string(spice_dir().join(case.netlist)).unwrap());
        let expected = reference(case, &netlist);
        let got = run(case, &netlist);
        // The probe's AC peak (a DC operating point is not signal)
        let mean = expected[case.from..].iter().map(|v| f64::from(*v)).sum::<f64>() / (case.samples - case.from) as f64;
        let peak = expected[case.from..].iter().map(|v| (f64::from(*v) - mean).abs()).fold(0.0, f64::max);
        let worst = expected[case.from..]
            .iter()
            .zip(&got[case.from..])
            .map(|(a, b)| f64::from(a - b).abs())
            .fold(0.0, f64::max);
        let db = 20.0 * log10((worst / peak).max(1e-20));
        eprintln!("{}: worst {db:.1} dB under the peak ({peak:.4} V)", case.name);
        if db > case.tolerance_db {
            failures.push(format!("{}: {db:.1} dB > {} dB", case.name, case.tolerance_db));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
