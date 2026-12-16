//! Throwaway mixing audit: measurements through the real engine (offline export)
mod common;
mod mixaudit;
use mixaudit::*;
use lm_state::{NodeId, ROOT, Value};

const FREQS: [f32; 11] = [30.0, 60.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 12000.0, 16000.0];
const SEG: f32 = 0.5;

/// response (dB, relative to `base`) of a channel at each freq of FREQS
fn response(r: &mut Rig, name: &str) -> Vec<f32> {
    let (l, _) = r.render(name);
    FREQS.iter().enumerate().map(|(k, f)| seg_level(&l, k, SEG, *f)).collect()
}
fn row(v: &[f32]) -> String {
    FREQS.iter().zip(v).map(|(f, d)| format!("{f:.0}Hz={d:+.1}")).collect::<Vec<_>>().join(" ")
}
fn rel(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(x, y)| x - y).collect()
}

#[test]
fn a1_channel_strip_response() {
    let mut r = Rig::new("a1", true);
    let c = r.chan("ch", false, &[]);
    r.mono("sweep", &steps(&FREQS, 0.05, SEG), c);
    let base = response(&mut r, "base");
    report("a1.base(abs dB, -26dBFS tone, mono ch centre)", row(&base));
    // trim
    r.putf(c, &["trim"], 6.0);
    let t = response(&mut r, "trim6");
    report("a1.trim+6", row(&rel(&t, &base)));
    r.putf(c, &["trim"], 0.0);
    // gain stage drive
    for d in [0.0, 0.5, 1.0] {
        r.putf(c, &["rack", "tube", "drive"], d);
        let t = response(&mut r, "drive");
        report(&format!("a1.tube.drive={d} (default .25)"), row(&rel(&t, &base)));
    }
    r.putf(c, &["rack", "tube", "drive"], 0.25);
    // pad
    r.putb(c, &["rack", "tube", "pad"], true);
    let t = response(&mut r, "pad");
    report("a1.pad", row(&rel(&t, &base)));
    r.putb(c, &["rack", "tube", "pad"], false);
    // HPF
    r.putb(c, &["rack", "filters", "highPassIn"], true);
    for hz in [100.0, 350.0] {
        r.putf(c, &["rack", "filters", "highPass"], hz);
        let t = response(&mut r, "hpf");
        report(&format!("a1.hpf={hz}"), row(&rel(&t, &base)));
    }
    r.putb(c, &["rack", "filters", "highPassIn"], false);
    r.putb(c, &["rack", "filters", "lowPassIn"], true);
    r.putf(c, &["rack", "filters", "lowPass"], 3000.0);
    let t = response(&mut r, "lpf");
    report("a1.lpf=3000", row(&rel(&t, &base)));
    r.putb(c, &["rack", "filters", "lowPassIn"], false);
    // EQ bands
    for (k, v) in [("hfGain", 12.0), ("hmfGain", 12.0), ("lmfGain", 12.0), ("lfGain", 12.0), ("hfGain", -12.0), ("lfGain", -12.0)] {
        r.putf(c, &["rack", "eq", k], v);
        let t = response(&mut r, "eq");
        report(&format!("a1.eq {k}={v}"), row(&rel(&t, &base)));
        r.putf(c, &["rack", "eq", k], 0.0);
    }
    // EQ bypass at flat: null vs base
    r.putb(c, &["rack", "eq", "on"], false);
    let t = response(&mut r, "eqoff");
    report("a1.eq.on=false", row(&rel(&t, &base)));
    // all sections in, flat: transparency
    r.putb(c, &["rack", "eq", "on"], true);
    r.putb(c, &["rack", "transformer", "on"], true);
    let t = response(&mut r, "xfmr");
    report("a1.transformer on", row(&rel(&t, &base)));
}

/// compressor and gate transfer: input steps (dBFS) -> output (dBFS)
fn transfer(r: &mut Rig, name: &str, levels: &[f32], f: f32) -> Vec<(f32, f32)> {
    let seg = 0.8f32;
    let mut x = Vec::new();
    for l in levels {
        x.extend(sine(f, from_db(*l), seg));
    }
    // replace the source track: new rig per call is simpler; the caller passes a rig with a track already
    let _ = x;
    let (l, _) = r.render(name);
    levels
        .iter()
        .enumerate()
        .map(|(k, lv)| {
            let a = sl(&l, k as f32 * seg + 0.55, (k + 1) as f32 * seg - 0.02);
            (*lv, db(tone(a, f)))
        })
        .collect()
}

fn dyn_rig(name: &str, levels: &[f32], f: f32) -> (Rig, NodeId) {
    let mut r = Rig::new(name, true);
    let c = r.chan("ch", false, &[]);
    let mut x = Vec::new();
    for l in levels {
        x.extend(sine(f, from_db(*l), 0.8));
    }
    r.mono("steps", &x, c);
    (r, c)
}

#[test]
fn a2_compressor_and_gate_transfer() {
    let up = [-50.0f32, -40.0, -30.0, -20.0, -10.0, -6.0, -3.0, -0.5];
    // centre pan mono: the equal-power pan puts -3.01 dB on each side
    let (mut r, _c) = dyn_rig("a2", &up, 1000.0);
    let base = transfer(&mut r, "base", &up, 1000.0);
    report("a2.base (in -> out dBFS)", format!("{base:?}"));
    drop(r);
    for (amt, ratio, model) in [(0.5, 0.5, "ssl"), (1.0, 1.0, "ssl"), (1.0, 0.0, "ssl"), (0.5, 0.5, "")] {
        let (mut r, c) = dyn_rig("a2c", &up, 1000.0);
        r.putf(c, &["rack", "dynamics", "compAmount"], amt);
        r.putf(c, &["rack", "dynamics", "compRatio"], ratio);
        if !model.is_empty() {
            r.put(c, &["rack", "dynamics", "compModel"], Value::text(model));
        }
        let t = transfer(&mut r, "comp", &up, 1000.0);
        let gr: Vec<String> = t.iter().zip(&base).map(|(a, b)| format!("{:+.1}", a.1 - b.1)).collect();
        drop(r);
        report(&format!("a2.comp amount={amt} ratio={ratio} {model} gain-change per input step"), gr.join(" "));
    }
    // each compressor model at amount .7 ratio .6
    for m in ["ssl", "api2500", "dbx160", "urei1176", "la2a", "fairchild670", "gates-sta-level", "altec436", "rca-ba6a"] {
        let (mut r, c) = dyn_rig("a2m", &up, 1000.0);
        r.putf(c, &["rack", "dynamics", "compAmount"], 0.7);
        r.putf(c, &["rack", "dynamics", "compRatio"], 0.6);
        let ok = r
            .s
            .document_mut()
            .transact(lm_base::Label::new("t"), |e| {
                e.set(c, &[lm_state::PathStep::key("rack"), lm_state::PathStep::key("dynamics"), lm_state::PathStep::key("compModel")], Value::text(m))
            })
            .is_ok();
        if !ok {
            report(&format!("a2.model {m}"), "not a valid model id".into());
            drop(r);
            continue;
        }
        settle(&mut r.s);
        let t = transfer(&mut r, "m", &up, 1000.0);
        let gr: Vec<String> = t.iter().zip(&base).map(|(a, b)| format!("{:+.1}", a.1 - b.1)).collect();
        drop(r);
        report(&format!("a2.model {m} amount .7 ratio .6"), gr.join(" "));
    }
    // gate / expander
    for (thr, range, exp) in [(-30.0, 40.0, false), (-20.0, 40.0, true), (-10.0, 20.0, false)] {
        let (mut r, c) = dyn_rig("a2g", &up, 1000.0);
        r.putf(c, &["rack", "dynamics", "gateThreshold"], thr);
        r.putf(c, &["rack", "dynamics", "gateRange"], range);
        r.putb(c, &["rack", "dynamics", "gateExpander"], exp);
        let t = transfer(&mut r, "gate", &up, 1000.0);
        let gr: Vec<String> = t.iter().zip(&base).map(|(a, b)| format!("{:+.1}", a.1 - b.1)).collect();
        drop(r);
        report(&format!("a2.gate thr={thr} range={range} expander={exp}"), gr.join(" "));
    }
    // dynamics.on=false
    let (mut r, c) = dyn_rig("a2off", &up, 1000.0);
    r.putf(c, &["rack", "dynamics", "compAmount"], 1.0);
    r.putf(c, &["rack", "dynamics", "compRatio"], 1.0);
    r.putb(c, &["rack", "dynamics", "on"], false);
    let t = transfer(&mut r, "off", &up, 1000.0);
    let gr: Vec<String> = t.iter().zip(&base).map(|(a, b)| format!("{:+.1}", a.1 - b.1)).collect();
    report("a2.dynamics.on=false (comp full)", gr.join(" "));
}

#[test]
fn b1_pan_polarity_mono_solo_mute() {
    let mut r = Rig::new("b1", true);
    let x = sine(1000.0, 0.25, 1.0);
    // mono channel pan law
    let c = r.chan("mono", false, &[]);
    r.mono("t", &x, c);
    let mut out = Vec::new();
    for p in [-1.0, -0.5, 0.0, 0.5, 1.0] {
        r.putf(c, &["pan"], p);
        let (l, rr) = r.render("pan");
        out.push(format!("pan{p:+.1}: L={:+.2} R={:+.2}", db(tone(sl(&l, 0.2, 0.9), 1000.0) / 0.25), db(tone(sl(&rr, 0.2, 0.9), 1000.0) / 0.25)));
    }
    report("b1.mono channel pan law (dB re source amplitude)", out.join(" | "));
    // stereo channel, L=R source
    r.putb(c, &["stereo"], true);
    let mut out = Vec::new();
    for p in [-1.0, -0.5, 0.0, 0.5, 1.0] {
        r.putf(c, &["pan"], p);
        let (l, rr) = r.render("pan");
        out.push(format!("pan{p:+.1}: L={:+.2} R={:+.2}", db(tone(sl(&l, 0.2, 0.9), 1000.0) / 0.25), db(tone(sl(&rr, 0.2, 0.9), 1000.0) / 0.25)));
    }
    report("b1.stereo channel (L=R source) pan law", out.join(" | "));
    r.putf(c, &["pan"], 0.0);
    // stereo channel mono switch with out-of-phase stereo source: need new tracks; use two-channel approach
    drop(r);

    // polarity: two channels same tone, one inverted
    let mut r = Rig::new("b1p", true);
    let a = r.chan("a", true, &[]);
    let b = r.chan("b", true, &[]);
    r.mono("ta", &x, a);
    r.mono("tb", &x, b);
    let (l, _) = r.render("sum");
    let s0 = tone(sl(&l, 0.2, 0.9), 1000.0);
    r.putb(b, &["phaseInvert"], true);
    let (l, _) = r.render("inv");
    let s1 = tone(sl(&l, 0.2, 0.9), 1000.0);
    report("b1.polarity", format!("sum in phase {:.2} dB re 0.25, inverted {:.1} dB (null depth {:.1} dB)", db(s0 / 0.25), db(s1 / 0.25), db(s1) - db(s0)));
    // time offset by 1 sample on one: is the null ruined? (info only)
    r.putb(b, &["phaseInvert"], false);
    // mute / solo semantics
    let tone_l = |l: &[f32]| db(tone(sl(l, 0.2, 0.9), 1000.0));
    r.putb(a, &["mute"], true);
    let (l, _) = r.render("muteA");
    report("b1.mute A", format!("{:.1} dB (single ch = {:.1})", tone_l(&l), db(s0 / 2.0)));
    r.putb(a, &["mute"], false);
    r.putb(a, &["solo"], true);
    let (l, _) = r.render("soloA");
    report("b1.solo A", format!("{:.1} dB", tone_l(&l)));
    r.putb(b, &["solo"], true);
    let (l, _) = r.render("soloAB");
    report("b1.solo A+B", format!("{:.1} dB", tone_l(&l)));
    r.putb(a, &["mute"], true);
    let (l, _) = r.render("soloAB_muteA");
    report("b1.solo A+B with A muted", format!("{:.1} dB (REAPER: mute wins -> B only {:.1})", tone_l(&l), db(s0 / 2.0)));
    r.putb(a, &["mute"], false);
    r.putb(a, &["solo"], false);
    r.putb(b, &["solo"], false);
    // track-level mute/solo vs channel
    let tracks: Vec<NodeId> = r.s.document().root().get("tracks").unwrap().items().filter_map(|t| t.get("id").and_then(Value::as_text).and_then(|x| NodeId::parse(x).ok())).collect();
    r.putb(tracks[0], &["solo"], true);
    let (l, _) = r.render("tsoloA");
    report("b1.TRACK solo on track A (channel solo untouched)", format!("{:.1} dB (A only would be {:.1})", tone_l(&l), db(s0 / 2.0)));
    r.putb(tracks[0], &["solo"], false);
    r.putb(tracks[1], &["mute"], true);
    let (l, _) = r.render("tmuteB");
    report("b1.TRACK mute B", format!("{:.1} dB", tone_l(&l)));
    r.putb(tracks[1], &["mute"], false);
    // track solo + channel solo on different
    r.putb(tracks[0], &["solo"], true);
    r.putb(b, &["solo"], true);
    let (l, _) = r.render("tsoloA_csoloB");
    report("b1.track-solo A + channel-solo B", format!("{:.1} dB (silent = no one passes; both = {:.1})", tone_l(&l), db(s0)));
    r.putb(tracks[0], &["solo"], false);
    r.putb(b, &["solo"], false);
    // mono sum of out-of-phase stereo through a stereo channel with the `mono` switch
    drop(r);
    let mut r = Rig::new("b1m", true);
    let c = r.chan("st", true, &[]);
    let xl = sine(1000.0, 0.25, 1.0);
    let xr: Vec<f32> = xl.iter().map(|v| -v).collect();
    r.audio("oop", &xl, &xr, c);
    let (l, rr) = r.render("oop");
    report("b1.out-of-phase stereo through stereo channel", format!("L={:.1} R={:.1}", db(tone(sl(&l,0.2,0.9),1000.0)), db(tone(sl(&rr,0.2,0.9),1000.0))));
    r.putb(c, &["mono"], true);
    let (l, rr) = r.render("oopmono");
    report("b1.same with mono switch", format!("L={:.1} R={:.1} dB (cancels: expected very low)", db(tone(sl(&l,0.2,0.9),1000.0)), db(tone(sl(&rr,0.2,0.9),1000.0))));
    // master mono?
    r.putb(c, &["mono"], false);
    r.putf(lm_doc::MASTER, &["rack", "stereo", "width"], 0.0);
    let (l, rr) = r.render("oopwidth0");
    report("b1.master width 0 on oop source", format!("L={:.1} R={:.1}", db(tone(sl(&l,0.2,0.9),1000.0)), db(tone(sl(&rr,0.2,0.9),1000.0))));
}

#[test]
fn c1_sends_returns_tails() {
    let mut r = Rig::new("c1", true);
    let src = r.chan("src", false, &[]);
    let rev = r.chan("Reverb Ret", true, &[("return", Value::bool(true)), ("fx", Value::int(1))]);
    let dly = r.chan("Delay Ret", true, &[("return", Value::bool(true)), ("fx", Value::int(2))]);
    r.insert(rev, 0, "platereverb", 1, &[("decay", 3.0), ("level", 0.0)]);
    r.insert(dly, 0, "delay", 1, &[("delayTime", 0.25), ("feedback", 0.4)]);
    // a kick-like click train (short burst) so tail/delay taps are visible
    let mut x = vec![0.0f32; SR];
    for i in 0..2400 { x[i] = (i as f32 * 100.0 * TAU / SR as f32).sin() * 0.5 * (1.0 - i as f32 / 2400.0); }
    r.mono("burst", &x, src);
    let (l0, _) = r.render("dry");
    report("c1.dry export", format!("frames {} (source 1.0 s + 2.0 s tail) rms 0.5-3s {:.1} dB", l0.len(), db(rms(sl(&l0, 0.5, 3.0)))));
    // fx send post fader, amount 0.5 to reverb
    r.putf(src, &["fx1"], 1.0);
    let (l, _) = r.render("rev");
    let tail = |l: &[f32], a: f32, b: f32| db(rms(sl(l, a, b)));
    report("c1.reverb return: levels", format!("0-0.5s {:.1}  1.0-1.5s {:.1}  2.0-2.5s {:.1}  2.9-3.0s {:.1}  frames {} ({:.2}s)", tail(&l,0.0,0.5), tail(&l,1.0,1.5), tail(&l,2.0,2.5), tail(&l,2.9,3.0), l.len(), l.len() as f32/SR as f32));
    let last = l.len() - 4800;
    report("c1.tail end", format!("last 100ms rms {:.1} dB (is the tail cut hard? last 10 samples peak {:.2e})", db(rms(&l[last..])), peak(&l[l.len()-10..])));
    // return level knob: fx amount 0.5 -> -6 dB
    r.putf(src, &["fx1"], 0.5);
    let (l2, _) = r.render("rev05");
    report("c1.fx1 0.5 vs 1.0", format!("{:+.2} dB (expect -6.02)", db(rms(sl(&l2,1.0,2.0))) - db(rms(sl(&l,1.0,2.0)))));
    // pre vs post: fader down to -inf
    r.putf(src, &["fx1"], 1.0);
    r.putf(src, &["volume"], 0.0);
    let (lp, _) = r.render("post_f0");
    r.putb(src, &["fxPre1"], true);
    let (lq, _) = r.render("pre_f0");
    r.putf(src, &["volume"], 0.5);
    let (lh, _) = r.render("pre_f05");
    r.putf(src, &["volume"], 1.0);
    let (lf, _) = r.render("pre_f1");
    report("c1.FX send pre/post", format!("post@fader0: {:.1} dB; pre@fader0: {:.1}; pre@0.5 {:.1}; pre@1.0 {:.1} (pre must be equal across faders)", db(rms(sl(&lp,0.0,1.0))), db(rms(sl(&lq,0.0,1.0))), db(rms(sl(&lh,0.0,1.0))), db(rms(sl(&lf,0.0,1.0)))));
    r.putb(src, &["fxPre1"], false);
    r.putf(src, &["volume"], 1.0);
    // delay return taps
    r.putf(src, &["fx1"], 0.0);
    r.putf(src, &["fx2"], 1.0);
    let (ld, _) = r.render("delay");
    let taps: Vec<String> = (0..6).map(|k| format!("{:.1}", db(peak(sl(&ld, 0.03 + 0.25 * k as f32, 0.03 + 0.25 * (k + 1) as f32 - 0.01))))).collect();
    report("c1.delay taps peak dB per 250ms window (delay 0.25 s fb 0.4)", taps.join(" "));
    // generic channel send (aux bus) pre/post
    r.putf(src, &["fx2"], 0.0);
    let aux = r.chan("Aux Bus", true, &[]);
    let sid = {
        let mut id = None;
        r.s.document_mut().transact(lm_base::Label::new("t"), |e| { id = Some(e.insert(src, "sends", 0, Value::object([("to", text_id(aux)), ("amount", real(1.0)), ("pre", Value::bool(true))]))?); Ok(()) }).unwrap();
        settle(&mut r.s);
        id.unwrap()
    };
    r.putf(src, &["volume"], 0.0);
    let (la, _) = r.render("aux_pre_f0");
    report("c1.generic send pre, source fader 0", format!("{:.1} dB (pre must ignore fader)", db(rms(sl(&la,0.0,0.1)))));
    r.putb(sid, &["pre"], false);
    let (la, _) = r.render("aux_post_f0");
    report("c1.generic send post, fader 0", format!("{:.1} dB", db(rms(sl(&la,0.0,0.1)))));
    // mute with pre send
    r.putb(sid, &["pre"], true);
    r.putf(src, &["volume"], 1.0);
    r.putb(src, &["mute"], true);
    let (la, _) = r.render("aux_pre_mute");
    report("c1.source muted, pre send to aux", format!("{:.1} dB (REAPER: mute also mutes sends)", db(rms(sl(&la,0.0,0.1)))));
}

fn fx_chan(r: &Rig, n: i64) -> NodeId {
    r.s.document().root().get("mixer").and_then(|m| m.get("channels")).unwrap().items()
        .find(|c| c.get("fx").and_then(Value::as_int) == Some(n))
        .and_then(|c| c.get("id").and_then(Value::as_text).and_then(|x| NodeId::parse(x).ok())).unwrap()
}

fn burst_at(off: f32, total: f32) -> Vec<f32> {
    let mut x = vec![0.0f32; (total * SR as f32) as usize];
    let o = (off * SR as f32) as usize;
    for i in 0..2400 { x[o + i] = (i as f32 * 100.0 * TAU / SR as f32).sin() * 0.5 * (1.0 - i as f32 / 2400.0); }
    x
}

#[test]
fn c2_returns_wet_only() {
    let mut r = Rig::new("c2", true);
    let dead = r.chan("dead", true, &[("mute", Value::bool(true))]);
    let src = r.chan("src", false, &[]);
    r.route_channel(src, dead);
    let rev = fx_chan(&r, 1);
    let dly = fx_chan(&r, 2);
    let ri = r.insert(rev, 0, "platereverb", 1, &[("decay", 3.0)]);
    let _di = r.insert(dly, 0, "delay", 1, &[("delayTime", 0.25), ("feedback", 0.5)]);
    r.mono("burst", &burst_at(0.5, 1.5), src);
    r.putf(src, &["fx1"], 1.0);
    let (l, _) = r.render("rev");
    let w = |a: f32, b: f32| db(rms(sl(&l, 0.5 + a, 0.5 + b)));
    report("c2.reverb wet only, burst at 0.5 s (decay 3 s); t after burst", format!("0-0.1: {:.1}  0.1-0.3: {:.1}  0.5-0.7: {:.1}  1.0-1.2: {:.1}  1.5-1.7: {:.1}  2.0-2.2: {:.1}  2.8-3.0: {:.1} dB; frames {} ({:.2}s)", w(0.0,0.1), w(0.1,0.3), w(0.5,0.7), w(1.0,1.2), w(1.5,1.7), w(2.0,2.2), w(2.8,3.0), l.len(), l.len() as f32 / SR as f32));
    report("c2.pre-burst leak (0.0-0.45 s)", format!("{:.1} dB; muted dead bus leak at start: first 10 ms peak {:.4}", db(rms(sl(&l,0.0,0.45))), peak(sl(&l,0.0,0.01))));
    r.putf(src, &["fx1"], 0.5);
    let (l2, _) = r.render("rev05");
    report("c2.fx1 0.5 vs 1.0", format!("{:+.2} dB (expect -6.02)", db(rms(sl(&l2,0.6,1.1))) - db(rms(sl(&l,0.6,1.1)))));
    r.putf(src, &["fx1"], 1.0);
    let mut o = Vec::new();
    for (pre, vol) in [(false, 1.0), (false, 0.5), (false, 0.0), (true, 1.0), (true, 0.5), (true, 0.0)] {
        r.putb(src, &["fxPre1"], pre);
        r.putf(src, &["volume"], vol);
        let (l, _) = r.render("pp");
        o.push(format!("{}@{vol}: {:.1}", if pre { "PRE" } else { "post" }, db(rms(sl(&l, 0.55, 1.1)))));
    }
    report("c2.FX1 return level 0.55-1.1 s vs fader/pre-post", o.join(" | "));
    r.putb(src, &["fxPre1"], false);
    r.putf(src, &["volume"], 1.0);
    r.putf(src, &["fx1"], 0.0);
    r.putf(src, &["fx2"], 1.0);
    let (ld, _) = r.render("delay");
    let taps: Vec<String> = (0..6).map(|k| format!("{:.1}", db(peak(sl(&ld, 0.5 + 0.24 + 0.25 * k as f32, 0.5 + 0.30 + 0.25 * k as f32))))).collect();
    report("c2.delay taps peak dB near 0.25,0.5.. after burst (fb 0.5 => -6 dB each)", taps.join(" "));
    let i = first_above(sl(&ld, 0.45, 1.5), 0.05).unwrap_or(0);
    report("c2.delay first tap offset after burst start", format!("{:.2} ms (expected 250)", i as f32 / 48.0 - 50.0));
    r.putb(ri, &["bypass"], true);
    r.putf(src, &["fx2"], 0.0);
    r.putf(src, &["fx1"], 1.0);
    let (lb, _) = r.render("revbyp");
    report("c2.reverb insert bypassed", format!("0.5-1.1 s {:.1} dB", db(rms(sl(&lb, 0.5, 1.1)))));
}

#[test]
fn c3_tube_drive_extreme() {
    let mut r = Rig::new("c3", true);
    let c = r.chan("ch", false, &[]);
    let fr = [200.0f32, 1000.0, 2000.0, 4000.0, 8000.0];
    r.mono("s", &steps(&fr, 0.02, 0.5), c);
    for d in [0.6, 0.75, 0.9, 1.0] {
        r.putf(c, &["rack", "tube", "drive"], d);
        let (l, _) = r.render("d");
        let v: Vec<String> = fr.iter().enumerate().map(|(k, f)| format!("{f:.0}Hz={:.1}", seg_level(&l, k, 0.5, *f))).collect();
        let nan = l.iter().any(|x| !x.is_finite());
        report(&format!("c3.drive={d} (-34 dBFS tone)"), format!("{} peak={:.2} nan={nan}", v.join(" "), peak(&l)));
    }
}


fn tracks_of(r: &Rig) -> Vec<NodeId> {
    r.s.document().root().get("tracks").unwrap().items().filter_map(|t| t.get("id").and_then(Value::as_text).and_then(|x| NodeId::parse(x).ok())).collect()
}
fn add_send(r: &mut Rig, from: NodeId, to: NodeId, port: Option<&str>, amount: f64, pre: bool) -> NodeId {
    let mut f = vec![("to", text_id(to)), ("amount", real(amount)), ("pre", Value::bool(pre))];
    if let Some(p) = port { f.push(("port", Value::text(p))); }
    let mut id = None;
    r.s.document_mut().transact(lm_base::Label::new("t"), |e| { let n = e.find(from).and_then(|c| c.get("sends").map(Value::len)).unwrap_or(0); id = Some(e.insert(from, "sends", n, Value::object(f.clone()))?); Ok(()) }).unwrap();
    settle(&mut r.s);
    id.unwrap()
}
fn t1k(l: &[f32], a: f32, b: f32) -> f32 { db(tone(sl(l, a, b), 1000.0)) }

#[test]
fn d1_buses_folders_vca_parallel() {
    // 4 coherent channels -> bus
    let mut r = Rig::new("d1", true);
    let bus = r.chan("Bus", true, &[]);
    let x = sine(1000.0, 0.05, 1.5);
    let mut chs = Vec::new();
    for k in 0..4 {
        let c = r.chan(&format!("c{k}"), true, &[]);
        r.route_channel(c, bus);
        r.mono("t", &x, c);
        chs.push(c);
    }
    let (l, _) = r.render("bus4");
    let one = db(0.05);
    report("d1.4 coherent channels -> bus (L)", format!("{:.2} dB = single {:+.2} dB (expect +12.04)", t1k(&l, 0.3, 1.2), t1k(&l, 0.3, 1.2) - one));
    r.putf(bus, &["volume"], 0.5);
    let (l, _) = r.render("bus4h");
    report("d1.bus fader 0.5", format!("{:+.2} dB re bus unity (expect -6.02)", t1k(&l, 0.3, 1.2) - one - 12.04));
    r.putf(bus, &["volume"], 1.0);
    // VCA on 2 of them
    for c in &chs[..2] { r.put(*c, &["vca"], Value::int(1)); }
    r.putf(lm_doc::MASTER, &["vca1"], 0.5);
    let (l, _) = r.render("vca");
    report("d1.VCA1 0.5 on 2 of 4 channels", format!("{:.2} dB (expect 2*0.5+2 = 3.0 => +9.54 vs single {:+.2})", t1k(&l, 0.3, 1.2), t1k(&l, 0.3, 1.2) - one));
    r.putb(lm_doc::MASTER, &["vcaMute1"], true);
    let (l, _) = r.render("vcam");
    report("d1.VCA1 muted", format!("{:+.2} dB vs single (expect +6.02 for the other 2)", t1k(&l, 0.3, 1.2) - one));
    r.putb(lm_doc::MASTER, &["vcaMute1"], false);
    drop(r);

    // VCA vs FX send
    let mut r = Rig::new("d1v", true);
    let dead = r.chan("dead", true, &[("mute", Value::bool(true))]);
    let src = r.chan("src", false, &[]);
    r.route_channel(src, dead);
    r.mono("b", &burst_at(0.5, 1.5), src);
    r.putf(src, &["fx1"], 1.0);
    let (l0, _) = r.render("novca");
    r.put(src, &["vca"], Value::int(2));
    r.putf(lm_doc::MASTER, &["vca2"], 0.5);
    let (l1, _) = r.render("vca");
    r.putb(lm_doc::MASTER, &["vcaMute2"], true);
    let (l2, _) = r.render("vcamute");
    report("d1.VCA 0.5 on channel with post FX1 send", format!("send level {:+.2} dB (post-fader send follows VCA: expect -6.02); VCA muted: {:.1} dB", db(rms(sl(&l1,0.5,0.6))) - db(rms(sl(&l0,0.5,0.6))), db(rms(sl(&l2,0.5,0.6)))));
    drop(r);

    // track-level volume / folder
    let mut r = Rig::new("d1f", true);
    let c = r.chan("c", true, &[]);
    let t = r.mono("t", &x, c);
    let (l, _) = r.render("base");
    let base = t1k(&l, 0.3, 1.2);
    r.putf(t, &["volume"], 0.5);
    let (l, _) = r.render("tvol");
    report("d1.track volume 0.5", format!("{:+.2} dB (expect -6.02)", t1k(&l, 0.3, 1.2) - base));
    r.putf(t, &["volume"], 1.0);
    // folder track as parent
    let mut f = None;
    r.s.document_mut().transact(lm_base::Label::new("t"), |e| { f = Some(e.insert(ROOT, "tracks", 0, Value::object([("name", Value::text("Folder")), ("folder", Value::bool(true))]))?); Ok(()) }).unwrap();
    settle(&mut r.s);
    let f = f.unwrap();
    r.put(t, &["parent"], text_id(f));
    let (l, _) = r.render("folder_unity");
    report("d1.child of folder, folder unity", format!("{:+.2} dB", t1k(&l, 0.3, 1.2) - base));
    r.putf(f, &["volume"], 0.5);
    let (l, _) = r.render("folder_half");
    report("d1.FOLDER volume 0.5 (REAPER: folder fader scales children)", format!("{:+.2} dB", t1k(&l, 0.3, 1.2) - base));
    r.putf(f, &["volume"], 1.0);
    r.putb(f, &["mute"], true);
    let (l, _) = r.render("folder_mute");
    report("d1.FOLDER mute", format!("{:.1} dB (child level {:.1})", t1k(&l, 0.3, 1.2), base));
    r.putb(f, &["mute"], false);
    r.putb(f, &["solo"], true);
    let (l, _) = r.render("folder_solo");
    report("d1.FOLDER solo (child not soloed itself)", format!("{:.1} dB (REAPER: soloing a folder solos its children)", t1k(&l, 0.3, 1.2)));
    drop(r);

    // parallel compression + latency/comb of rack
    let mut r = Rig::new("d1p", true);
    let a = r.chan("dry", true, &[]);
    let b = r.chan("crush", true, &[]);
    let sig = steps(&FREQS, 0.05, SEG);
    r.mono("a", &sig, a);
    r.mono("b", &sig, b);
    r.putf(b, &["volume"], 0.0);
    let (la, _) = r.render("dryonly");
    r.putf(b, &["volume"], 1.0);
    let (l_flat, _) = r.render("sum_flat");
    let v: Vec<String> = FREQS.iter().enumerate().map(|(k, f)| format!("{f:.0}={:+.2}", seg_level(&l_flat, k, SEG, *f) - seg_level(&la, k, SEG, *f))).collect();
    report("d1.parallel: two identical channels, sum vs one (expect +6.02 at every freq; deviations = phase/latency/tolerance differences)", v.join(" "));
    r.putf(b, &["rack", "dynamics", "compAmount"], 1.0);
    r.putf(b, &["rack", "dynamics", "compRatio"], 1.0);
    let (l_c, _) = r.render("sum_comp");
    let v: Vec<String> = FREQS.iter().enumerate().map(|(k, f)| format!("{f:.0}={:+.2}", seg_level(&l_c, k, SEG, *f) - seg_level(&la, k, SEG, *f))).collect();
    report("d1.parallel: B with comp amount 1 ratio 1", v.join(" "));
    // identical-rack null: invert B, compare residual
    r.putf(b, &["rack", "dynamics", "compAmount"], 0.0);
    r.putf(b, &["rack", "dynamics", "compRatio"], 0.0);
    r.putb(b, &["phaseInvert"], true);
    let (l_n, _) = r.render("null");
    let v: Vec<String> = FREQS.iter().enumerate().map(|(k, f)| format!("{f:.0}={:+.1}", seg_level(&l_n, k, SEG, *f) - seg_level(&la, k, SEG, *f))).collect();
    report("d1.null test: A + inverted B (identical settings) re A alone, dB (perfect null = -inf; analog tolerance leaves residual)", v.join(" "));
    rack_tol(&mut r, a, b);
    let (l_n2, _) = r.render("null_notol");
    let v: Vec<String> = FREQS.iter().enumerate().map(|(k, f)| format!("{f:.0}={:+.1}", seg_level(&l_n2, k, SEG, *f) - seg_level(&la, k, SEG, *f))).collect();
    report("d1.null test with tolerance off on both", v.join(" "));
}
fn rack_tol(r: &mut Rig, a: NodeId, b: NodeId) -> NodeId {
    // set tolerance.on false for both; return b (the last put targets b path ["on"]... done by caller)
    r.s.document_mut().transact(lm_base::Label::new("t"), |e| {
        e.set(a, &[lm_state::PathStep::key("rack"), lm_state::PathStep::key("tolerance"), lm_state::PathStep::key("on")], Value::bool(false))?;
        e.set(b, &[lm_state::PathStep::key("rack"), lm_state::PathStep::key("tolerance"), lm_state::PathStep::key("on")], Value::bool(false))
    }).unwrap();
    settle(&mut r.s);
    lm_doc::MASTER
}

fn kick(n: usize, at: &[f32]) -> Vec<f32> {
    let mut x = vec![0.0f32; n];
    for a in at {
        let o = (a * SR as f32) as usize;
        for i in 0..(0.12 * SR as f32) as usize {
            if o + i < n { let t = i as f32 / SR as f32; x[o + i] = (t * 60.0 * TAU).sin() * 0.8 * (-t * 25.0).exp(); }
        }
    }
    x
}

#[test]
fn e1_sidechain_kick_to_bass() {
    let mut r = Rig::new("e1", true);
    let bass = r.chan("Bass", true, &[]);
    let kch = r.chan("Kick", true, &[("volume", real(0.0))]);
    let comp = r.insert(bass, 0, "juicy-compressor", 2, &[("thresh", -20.0), ("ratio", 8.0), ("attack", 1.0), ("release", 120.0)]);
    let n = SR * 3;
    let b: Vec<f32> = (0..n).map(|i| (i as f32 * 55.0 * TAU / SR as f32).sin() * 0.05).collect();
    let kicks = [0.5f32, 1.0, 1.5, 2.0, 2.5];
    r.mono("bass", &b, bass);
    r.mono("kick", &kick(n, &kicks), kch);
    let (l0, _) = r.render("nosend");
    let lvl = |l: &[f32], a: f32, w: f32| db(rms(sl(l, a, a + w)));
    report("e1.no send: bass RMS (0.45-0.5)", format!("{:.2} dB", lvl(&l0, 0.45, 0.05)));
    add_send(&mut r, kch, comp, Some("sidechain"), 1.0, true);
    let (l1, _) = r.render("send");
    let wins: Vec<String> = [0.0f32, 0.02, 0.05, 0.1, 0.2, 0.3, 0.4].iter().map(|o| format!("+{:.0}ms:{:+.1}", o * 1000.0, lvl(&l1, 1.0 + o, 0.02) - lvl(&l0, 1.0 + o, 0.02))).collect();
    report("e1.sidechain GR (gain change in dB re no-send) after the 2nd kick", wins.join(" "));
    report("e1.between kicks (0.45-0.5 before kick)", format!("{:+.2} dB", lvl(&l1, 0.9, 0.08) - lvl(&l0, 0.9, 0.08)));
    // the key is the kick only if the send is pre-fader: with send post and kick fader 0 -> no key
    let sends: Vec<NodeId> = r.s.document().find(kch).and_then(|c| c.get("sends").cloned()).unwrap().items().filter_map(|s| s.get("id").and_then(Value::as_text).and_then(|x| NodeId::parse(x).ok())).collect();
    r.putb(sends[0], &["pre"], false);
    let (l2, _) = r.render("post");
    report("e1.same send POST-fader with kick fader at 0", format!("GR at +20ms {:+.1} dB (post-fader key follows the kick's fader)", lvl(&l2, 1.02, 0.02) - lvl(&l0, 1.02, 0.02)));
    // PDC: the kick key vs the bass: latency of compressor
    r.putb(sends[0], &["pre"], true);
    r.putf(bass, &["rack", "dynamics", "compAmount"], 0.0);
    // sidechain of the channel's own rack compressor: is there any external key option in the document?
    report("e1.rack dynamics schema keys", "compModel compAmount compRatio compSpeed compRelease compFast gate* (no key/sidechain field in schema)".into());
}

fn auto_point(tick: i64, v: f64, shape: Option<&str>) -> Value {
    let mut f = vec![("tick", Value::int(tick)), ("value", real(v))];
    if let Some(s) = shape { f.push(("shape", Value::text(s))); }
    Value::object(f)
}
fn add_auto(r: &mut Rig, owner: NodeId, param: &str, pts: Vec<Value>) -> NodeId {
    let mut id = None;
    r.s.document_mut().transact(lm_base::Label::new("t"), |e| {
        id = Some(e.insert(owner, "automation", 0, Value::object([("target", Value::object([("node", text_id(owner)), ("param", Value::text(param))])), ("points", Value::list(pts.clone()))]))?);
        Ok(())
    }).unwrap();
    settle(&mut r.s);
    id.unwrap()
}
fn dc(v: f32, secs: f32) -> Vec<f32> { vec![v; (secs * SR as f32) as usize] }

#[test]
fn f1_automation() {
    let mut r = Rig::new("f1", true);
    let c = r.chan("c", true, &[]);
    r.mono("dc", &dc(0.2, 2.0), c);
    // base DC level
    let (l, _) = r.render("base");
    let base = l[SR / 2];
    report("f1.DC 0.2 through channel (stereo, centre)", format!("out {:.5}", base));
    // step at tick 960 = 0.5 s = sample 24000
    let a = add_auto(&mut r, c, "volume", vec![auto_point(0, 1.0, None), auto_point(960, 0.25, Some("step"))]);
    let (l, _) = r.render("step");
    let t = l.iter().position(|v| *v < base * 0.6).unwrap_or(0);
    report("f1.fader automation, step at tick 960 (sample 24000)", format!("first sample below 60% at {} (delta {:+} samples = {:+.2} ms); level after {:.5} (expect {:.5})", t, t as i64 - 24000, (t as f32 - 24000.0) / 48.0, l[30000], base * 0.25));
    let trans: Vec<String> = (23995..24010).map(|i| format!("{:.4}", l[i])).collect();
    report("f1.step edge samples 23995..24010", trans.join(" "));
    // ramp 1 -> 0 from 0.5 s to 1.0 s (ticks 960..1920)
    r.putb(a, &["on"], false);
    let _ = add_auto(&mut r, c, "pan", vec![]);
    drop(r);
    let mut r = Rig::new("f1b", true);
    let c = r.chan("c", true, &[]);
    r.mono("dc", &dc(0.2, 2.0), c);
    add_auto(&mut r, c, "volume", vec![auto_point(0, 1.0, None), auto_point(960, 1.0, None), auto_point(1920, 0.0, None)]);
    let (l, _) = r.render("ramp");
    let mid = l[(0.75 * SR as f32) as usize] / base;
    let maxstep = l[(0.5 * SR as f32) as usize..SR].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs())) / base;
    report("f1.fader ramp 1->0 over 0.5..1.0 s", format!("gain at 0.75 s = {:.3} (linear value expect 0.5); max per-sample step {:.6} of full scale (ideal {:.6}); end {:.5}", mid, maxstep, 1.0 / 24000.0, l[SR + 100]));
    drop(r);
    // automation of the FX send: step 0 -> 1 at 0.5 s
    let mut r = Rig::new("f1c", true);
    let dead = r.chan("dead", true, &[("mute", Value::bool(true))]);
    let src = r.chan("src", true, &[]);
    r.route_channel(src, dead);
    r.mono("dc", &dc(0.2, 2.0), src);
    let first = r.s.document_mut().transact(lm_base::Label::new("t"), |e| e.insert(src, "automation", 0, Value::object([("target", Value::object([("node", text_id(src)), ("param", Value::text("fx1"))])), ("points", Value::list([]))])).map(|_| ()));
    report("f1.automate FX1 send on a channel whose fx1 was never set", format!("{:?}", first.as_ref().map_err(|e| format!("{:?}", e))));
    r.putf(src, &["fx1"], 0.0);
    add_auto(&mut r, src, "fx1", vec![auto_point(0, 0.0, None), auto_point(960, 1.0, Some("step"))]);
    let (l, _) = r.render("fxstep");
    report("f1.fx1 automation windows", format!("0.1-0.4: {:.1} dB  0.6-0.9: {:.1} dB  1.2-1.5 {:.1} dB", db(rms(sl(&l,0.1,0.4))), db(rms(sl(&l,0.6,0.9))), db(rms(sl(&l,1.2,1.5)))));
    let t = 24000 - 24000 + first_above(sl(&l, 0.4, 2.0), 0.05).unwrap_or(0) + 19200;
    report("f1.FX1 send automation, step 0->1 at sample 24000", format!("send starts at {} (delta {:+} samples); level after {:.4}", t, t as i64 - 24000, l[30000]));
    drop(r);
    // generic send amount: is a send automatable? target kinds
    report("f1.automation targets", "AutomationTarget.node references only track/channel/plugin/modulator ids: the amount of a generic send (sends[n].amount) has no node target -> not automatable; FX1-4 sends are (param fx1..fx4)".into());
}

#[test]
fn g1_inserts_order_bypass_pdc_master() {
    let up = [-40.0f32, -30.0, -20.0, -10.0, -3.0];
    let mk = |order: u8, bypass: bool| -> Vec<f32> {
        let mut r = Rig::new("g1", true);
        let c = r.chan("c", true, &[]);
        let mut x = Vec::new();
        for l in up { x.extend(sine(1000.0, from_db(l), 0.6)); }
        r.mono("s", &x, c);
        let (a, b);
        if order == 0 {
            a = r.insert(c, 0, "juicy-compressor", 2, &[("thresh", -30.0), ("ratio", 8.0), ("gain", 12.0)]);
            b = r.insert(c, 1, "juicy-limiter", 1, &[("ceil", -12.0)]);
        } else {
            b = r.insert(c, 0, "juicy-limiter", 1, &[("ceil", -12.0)]);
            a = r.insert(c, 1, "juicy-compressor", 2, &[("thresh", -30.0), ("ratio", 8.0), ("gain", 12.0)]);
        }
        if bypass { r.putb(a, &["bypass"], true); r.putb(b, &["bypass"], true); }
        let (l, _) = r.render("x");
        l
    };
    let lv = |l: &[f32]| -> String { up.iter().enumerate().map(|(k, d)| format!("{d}:{:.1}", db(tone(sl(l, k as f32 * 0.6 + 0.35, (k + 1) as f32 * 0.6 - 0.02), 1000.0)))).collect::<Vec<_>>().join(" ") };
    let o0 = mk(0, false);
    report("g1.order comp(+12 makeup)->limiter(-12 ceil), level per input step", lv(&o0));
    let o1 = mk(1, false);
    report("g1.order limiter->comp, level per input step", lv(&o1));
    let by = mk(0, true);
    let none = {
        let mut r = Rig::new("g1n", true);
        let c = r.chan("c", true, &[]);
        let mut x = Vec::new();
        for l in up { x.extend(sine(1000.0, from_db(l), 0.6)); }
        r.mono("s", &x, c);
        r.render("x").0
    };
    let n = by.len().min(none.len());
    let diff = by[..n].iter().zip(&none[..n]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    let at = by[..n].iter().zip(&none[..n]).position(|(a, b)| (a - b).abs() > 1e-4).unwrap_or(0);
    let late = by[..n].iter().zip(&none[..n]).enumerate().filter(|(_, (a, b))| (*a - *b).abs() > 1e-4).count();
    report("g1.levels bypassed", lv(&by));
    report("g1.levels no inserts", lv(&none));
    report("g1.bypass diff detail", format!("first differing sample {at} ({:.3}s), count >1e-4: {late}", at as f32 / SR as f32));
    report("g1.both inserts bypassed vs no inserts", format!("max sample difference {:.3e}; lengths {} vs {}", diff, by.len(), none.len()));
}

/// impulse positions through channels with / without a look-ahead limiter: PDC in the export
#[test]
fn g2_pdc() {
    let mut imp = vec![0.0f32; SR];
    imp[24000] = 0.4;
    for variant in 0..4 {
        let mut r = Rig::new("g2", true);
        let a = r.chan("A (limiter)", true, &[]);
        let b = r.chan("B (plain)", true, &[]);
        let lim = r.insert(a, 0, "juicy-limiter", 1, &[("ceil", 0.0), ("limitAttack", 5.0)]);
        match variant {
            1 => r.putb(lim, &["bypass"], true),
            2 => r.put(lim, &["state", "params", "truePeak"], real(0.0)),
            3 => r.putf(lim, &["state", "params", "limitAttack"], 20.0),
            _ => {}
        }
        r.mono("ia", &imp, a);
        let (la, _) = r.render("both");
        r.putf(b, &["volume"], 0.0);
        let (l_a, _) = r.render("a_only");
        r.putf(b, &["volume"], 1.0);
        r.putf(a, &["volume"], 0.0);
        // B has no source: add its own impulse
        drop(la);
        drop(r);
        let mut r = Rig::new("g2b", true);
        let a = r.chan("A (limiter)", true, &[]);
        let b = r.chan("B (plain)", true, &[]);
        let lim = r.insert(a, 0, "juicy-limiter", 1, &[("ceil", 0.0), ("limitAttack", 5.0)]);
        match variant {
            1 => r.putb(lim, &["bypass"], true),
            2 => r.putf(lim, &["state", "params", "truePeak"], 0.0),
            3 => r.putf(lim, &["state", "params", "limitAttack"], 20.0),
            _ => {}
        }
        r.mono("ia", &imp, a);
        r.mono("ib", &imp, b);
        let (both, _) = r.render("both");
        let pk = |x: &[f32]| { let m = peak(x); (x.iter().position(|v| v.abs() >= m * 0.999).unwrap_or(0), m) };
        let (pa, ma) = pk(&l_a);
        let (pb, mb) = pk(&both);
        // count distinct impulses in `both`
        let n_above = both.iter().filter(|v| v.abs() > 0.05).count();
        report(&format!("g2.variant {variant} (0 ATT 5ms+TP, 1 limiter bypassed, 2 TP off, 3 ATT 20 ms)"), format!("A alone impulse at {pa} (peak {ma:.3}); A+B together peak at {pb} (peak {mb:.3}); samples >0.05: {n_above} (aligned = 1-3; misaligned = two clusters); expected position 24000+chain"));
    }
}

#[test]
fn g3_master_limiter_ceiling() {
    let mut r = Rig::new("g3", true);
    let m = lm_doc::MASTER;
    let n = SR * 2;
    // program: a loud sine at fs/4.36 (inter-sample peaks) + kick transients + noise burst
    let prog: Vec<f32> = (0..n).map(|i| (i as f32 * 11025.0 * 0.99 * TAU / SR as f32).sin() * 0.9 + (i as f32 * 80.0 * TAU / SR as f32).sin() * 0.9).collect();
    let mut chans = Vec::new();
    for k in 0..4 { let c = r.chan(&format!("c{k}"), true, &[]); r.mono("p", &prog, c); chans.push(c); }
    let (l, rr) = r.render("nolimiter");
    report("g3.sum of 4 loud channels, no master limiter (float export)", format!("sample peak {:.2} ({:.1} dBFS) true peak {:.2}", peak(&l), db(peak(&l)), true_peak(&l)));
    let lim = r.insert(m, 0, "juicy-limiter", 1, &[("ceil", -1.0)]);
    let (l, rr2) = r.render("limiter");
    let s = &l[SR / 2..];
    report("g3.master Juicy Limiter ceil -1.0 dB (defaults: TP on)", format!("sample peak {:.2} dBFS, true peak {:.2} dBFS (L); R {:.2} dBFS", db(peak(s)), db(true_peak(s)), db(peak(&rr2[SR/2..]))));
    r.putf(lim, &["state", "params", "truePeak"], 0.0);
    let (l, _) = r.render("limiter_notp");
    let s = &l[SR / 2..];
    report("g3.same, TRUE PEAK off", format!("sample peak {:.2} dBFS, true peak {:.2} dBFS", db(peak(s)), db(true_peak(s))));
    r.putf(lim, &["state", "params", "truePeak"], 1.0);
    r.putf(lim, &["state", "params", "ceil"], 0.0);
    let (l, _) = r.render("limiter_0");
    let s = &l[SR / 2..];
    report("g3.ceil 0 dB, TP on", format!("sample peak {:.2} dBFS, true peak {:.2} dBFS", db(peak(s)), db(true_peak(s))));
    let _ = rr;
    // master fader above 0: after the limiter?
    r.putf(lim, &["state", "params", "ceil"], -1.0);
    r.putf(m, &["volume"], 1.5);
    let (l, _) = r.render("limiter_fader15");
    let s = &l[SR / 2..];
    report("g3.master fader +3.5 dB (1.5) with the limiter at -1 dB", format!("sample peak {:.2} dBFS true peak {:.2} dBFS (limiter before fader -> ceiling not respected)", db(peak(s)), db(true_peak(s))));
    r.putf(m, &["volume"], 1.0);
    // 16-bit export of an over-full mix
    r.s.document_mut().transact(lm_base::Label::new("t"), |e| e.remove(lim)).unwrap();
    settle(&mut r.s);
    let path = r.dir.join("pcm16.wav");
    let tgt = lm_session::export::ExportTarget { path: path.clone(), format: lm_sys_sndfile::WriteFormat::Wav(lm_sys_sndfile::Sample::Int16), range: None, tail: 0.5 };
    lm_session::export::export(r.s.export_job(), &tgt, &lm_base::Cancel::new(), &lm_base::Progress::new()).expect("export16");
    let (l16, _) = read_stereo(&path);
    let clipped = l16.iter().filter(|v| v.abs() >= 0.9999).count();
    report("g3.16-bit WAV export of a mix peaking at +6 dBFS (no limiter)", format!("peak {:.3}, {} samples at full scale (hard clipped silently? any notice: {:?})", peak(&l16), clipped, r.s.notices().keys()));
}

#[test]
fn h1_save_reopen_undo_export() {
    let folder;
    let keep;
    let before: (Vec<f32>, Vec<f32>);
    {
        let mut r = Rig::new("h1", false);
        let fx1 = fx_chan(&r, 1);
        r.insert(fx1, 0, "platereverb", 1, &[("decay", 2.0)]);
        let a = r.chan("A", false, &[("volume", real(0.7)), ("pan", real(-0.3))]);
        let b = r.chan("B", true, &[("volume", real(0.9))]);
        r.mono("a", &steps(&FREQS, 0.1, 0.2), a);
        r.mono("b", &sine(220.0, 0.1, 2.2), b);
        r.putf(a, &["fx1"], 0.4);
        r.putf(a, &["rack", "eq", "lmfGain"], 6.0);
        r.insert(b, 0, "juicy-compressor", 2, &[("thresh", -20.0)]);
        add_auto(&mut r, b, "volume", vec![auto_point(0, 1.0, None), auto_point(1920, 0.3, None)]);
        let (l1, r1) = r.render("one");
        let (l2, r2) = r.render("two");
        report("h1.render determinism (noise on, same session twice)", format!("identical: {}", l1 == l2 && r1 == r2));
        let _ = (l1, r1);
        r.s.save().expect("save");
        wait_ops(&mut r.s);
        folder = r.dir.join("mix");
        report("h1.project folder listing", format!("{:?}", std::fs::read_dir(&folder).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect::<Vec<_>>())));
        // undo/redo
        let hist = r.s.document().history_len();
        r.putf(a, &["volume"], 0.1);
        r.putf(a, &["volume"], 0.2);
        r.putf(a, &["volume"], 0.3);
        r.putf(a, &["pan"], 0.9);
        let h2 = r.s.document().history_len();
        let v = |r: &Rig| r.s.document().find(a).and_then(|n| n.get("volume").and_then(Value::as_real));
        report("h1.undo history", format!("4 single edits added {} history entries (volume now {:?})", h2 - hist, v(&r)));
        r.s.document_mut().undo().unwrap();
        r.s.document_mut().undo().unwrap();
        report("h1.after 2 undos", format!("volume {:?} (expect 0.2)", v(&r)));
        r.s.document_mut().redo().unwrap();
        report("h1.after 1 redo", format!("volume {:?} (expect 0.3)", v(&r)));
        r.putf(a, &["volume"], 0.7);
        let (c1, c2) = r.render("final");
        before = (c1, c2);
        r.s.save().expect("save");
        wait_ops(&mut r.s);
        r.s.close();
        keep = r.dir;
    }
    let _ = &keep;
    // reopen
    let dir2 = TempDir::new("h1b");
    let mut config2 = config(&dir2);
    config2.registry = lm_plugin::Registry::new(&lm_session::internal_descriptors()).unwrap();
    let mut s = lm_session::Session::new(config2).unwrap();
    let _id = s.open(folder.clone());
    wait_ops(&mut s);
    report("h1.notices", format!("{:?}", s.notices()));
    report("h1.open finished", format!("{:?}", s.take_finished().iter().map(|f| format!("{f:?}")).collect::<Vec<_>>()));
    settle(&mut s);
    report("h1.reopened", format!("tracks {} channels {} folder exists {}", s.document().root().get("tracks").map_or(0, Value::len), s.document().root().get("mixer").and_then(|m| m.get("channels")).map_or(0, Value::len), std::fs::read_dir(r_folder_probe(&dir2)).is_ok()));
    let probe: Vec<String> = s.document().root().get("mixer").and_then(|m| m.get("channels")).unwrap().items().filter(|c| c.get("name").and_then(Value::as_text) == Some("A")).map(|c| format!("A volume {:?} pan {:?}", c.get("volume"), c.get("pan"))).collect();
    report("h1.reopened A", format!("{probe:?} (saved: volume 0.7 pan -0.3; edited after save and closed without saving: volume 0.3 pan 0.9)"));
    let path = dir2.join("re.wav");
    lm_session::export::export(s.export_job(), &lm_session::export::ExportTarget::wav(path.clone()), &lm_base::Cancel::new(), &lm_base::Progress::new()).expect("export");
    let (l, r2) = read_stereo(&path);
    let same = l == before.0 && r2 == before.1;
    let diff = l.iter().zip(&before.0).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    report("h1.save/reopen/export vs export before save (the saved state)", format!("bit identical: {same}; len {} vs {}; max diff {:.3e}", l.len(), before.0.len(), diff));
}

fn r_folder_probe(d: &TempDir) -> std::path::PathBuf { d.0.clone() }

fn midi_track(r: &mut Rig, name: &str, plugin: &str, _ver: i64, notes: &[(i64, i64, i64)], to: NodeId) -> NodeId {
    let mut tr = None;
    for ver in 1..=12i64 {
    let res = r.s.document_mut().transact(lm_base::Label::new("t"), |e| {
        let n = e.find(ROOT).and_then(|x| x.get("tracks").map(Value::len)).unwrap_or(0);
        let inst = Value::object([("plugin", Value::text(plugin)), ("version", Value::int(ver)), ("state", Value::empty_object())]);
        let t = e.insert(ROOT, "tracks", n, Value::object([("name", Value::text(name)), ("instrument", inst)]))?;
        let end = notes.iter().map(|(_, s, l)| s + l).max().unwrap_or(960);
        let it = e.insert(t, "items", 0, Value::object([("kind", Value::text("midi")), ("length", Value::int(end))]))?;
        for (k, s, l) in notes {
            e.add_note(it, Value::object([("key", Value::int(*k)), ("start", Value::int(*s)), ("length", Value::int(*l)), ("velocity", Value::real(0.9)?)]))?;
        }
        tr = Some(t);
        Ok(())
    });
    if res.is_ok() { break; }
    }
    settle(&mut r.s);
    let t = tr.expect("a version fits");
    r.route_track(t, to);
    t
}

#[test]
fn i1_24_channel_session() {
    let mut r = Rig::new("i1", false);
    let secs = 6.0f32;
    let n = (secs * SR as f32) as usize;
    let rv = fx_chan(&r, 1);
    r.insert(rv, 0, "platereverb", 1, &[("decay", 2.5)]);
    let mut chans: Vec<(String, NodeId)> = Vec::new();
    let mut rng = 12345u32;
    let mut noise = move || { rng = rng.wrapping_mul(1664525).wrapping_add(1013904223); (rng >> 8) as f32 / 8388608.0 - 1.0 };
    // audio: kick, snare, hat, 2 toms, bass, 2 guitars, keys, 3 vox-like tones
    let kicks = kick(n, &[0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5]);
    let snare: Vec<f32> = (0..n).map(|i| { let t = (i % (SR)) as f32 / SR as f32; let on = (i / (SR / 2)) % 2 == 1; if on && t < 0.2 || (i % SR) >= SR / 2 && ((i % SR) - SR / 2) < 9600 { noise() * 0.5 * (-((i % (SR / 2)) as f32 / SR as f32) * 18.0).exp() } else { 0.0 } }).collect();
    let hat: Vec<f32> = (0..n).map(|i| { let p = i % (SR / 4); if p < 2400 { noise() * 0.2 * (-(p as f32 / SR as f32) * 60.0).exp() } else { 0.0 } }).collect();
    let bassl: Vec<f32> = (0..n).map(|i| (i as f32 * 55.0 * TAU / SR as f32).sin() * 0.3 + (i as f32 * 110.0 * TAU / SR as f32).sin() * 0.1).collect();
    let audio: Vec<(&str, Vec<f32>)> = vec![
        ("Kick", kicks.clone()), ("Snare", snare), ("Hat", hat), ("Tom 1", kick(n, &[1.0, 3.0, 5.0])), ("Tom 2", kick(n, &[1.25, 3.25, 5.25])),
        ("Bass DI", bassl), ("Gtr L", sine(196.0, 0.15, secs)), ("Gtr R", sine(247.0, 0.15, secs)), ("Keys", sine(330.0, 0.1, secs)),
        ("Vox 1", sine(440.0, 0.1, secs)), ("Vox 2", sine(523.0, 0.1, secs)), ("Vox 3", sine(659.0, 0.1, secs)),
    ];
    for (name, x) in &audio {
        let c = r.chan(name, false, &[]);
        r.mono(name, x, c);
        chans.push((name.to_string(), c));
    }
    let notes: &[(i64, i64, i64)] = &[(45, 0, 1800), (52, 1920, 1800), (57, 3840, 1800), (50, 5760, 1800)];
    for (name, plugin, ver) in [("Zyn 1", "zyn", 1), ("Zyn 2", "zyn", 1), ("Zyn 3", "zyn", 1), ("Zyn 4", "zyn", 1), ("Baixo LM 1", "baixo-lm", 9), ("Baixo LM 2", "baixo-lm", 9), ("Triple 1", "tripleoscillator", 2), ("Triple 2", "tripleoscillator", 2), ("Sine 1", "testsine", 2), ("Sine 2", "testsine", 2), ("Sine 3", "testsine", 2), ("Sine 4", "testsine", 2)] {
        let c = r.chan(name, false, &[]);
        midi_track(&mut r, name, plugin, ver, notes, c);
        chans.push((name.to_string(), c));
    }
    // sends to reverb on a few
    for k in [1usize, 8, 9, 12, 13] { r.putf(chans[k].1, &["fx1"], 0.3); }
    report("i1.session", format!("{} channels (+4 FX returns, master), tracks {}", chans.len(), tracks_of(&r).len()));
    let t0 = std::time::Instant::now();
    let (l, rr) = r.render("all");
    let wall = t0.elapsed().as_secs_f32();
    report("i1.export of 24 channels, 6 s + tail", format!("wall {:.2} s for {:.1} s of audio = {:.1}x realtime; peak L {:.2} dBFS R {:.2}; non-finite {}", wall, l.len() as f32 / SR as f32, l.len() as f32 / SR as f32 / wall, db(peak(&l)), db(peak(&rr)), l.iter().chain(rr.iter()).any(|x| !x.is_finite())));
    // solo each channel: its own contribution
    let mut lines = Vec::new();
    for (name, c) in chans.iter().filter(|(n, _)| n == "Baixo LM 1" || n == "Zyn 1" || n == "Hat") {
        r.putb(*c, &["solo"], true);
        let (l, _) = r.render("solo");
        let m = peak(&l);
        let at = l.iter().position(|v| v.abs() >= m * 0.999).unwrap_or(0);
        report("i1.solo peak position", format!("{name}: peak {:.3} at sample {at} ({:.3}s); first 3 samples {:?}; peak after 0.1 s {:.3}", m, at as f32 / SR as f32, &l[..3], peak(&l[4800..])));
        r.putb(*c, &["solo"], false);
    }
    for (name, c) in &chans {
        break;
        r.putb(*c, &["solo"], true);
        let (l, rr) = r.render("solo");
        lines.push(format!("{name}: peak {:.1} rms {:.1}", db(peak(&l).max(peak(&rr))), db(rms(&l[..SR * 5]))));
        r.putb(*c, &["solo"], false);
    }
    report("i1.each channel soloed (dBFS)", lines.join(" | "));
}

#[test]
fn c3b_gain_knob_map() {
    let mut r = Rig::new("c3b", true);
    let c = r.chan("ch", false, &[]);
    r.mono("s", &sine(1000.0, 0.01, 1.0), c);
    let mut o = Vec::new();
    for d in [0.0, 0.02, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.6, 0.7] {
        r.putf(c, &["rack", "tube", "drive"], d);
        let (l, _) = r.render("d");
        o.push(format!("{d}:{:+.1}", t1k(&l, 0.3, 0.9) - db(0.01) + 3.01));
    }
    report("c3b.GAIN knob (rack.tube.drive) -> gain dB at 1 kHz, -40 dBFS tone (pan -3 dB compensated)", o.join(" "));
    for m in ["flat", "4558", "tl072", "12ax7", "12ax7-hot"] {
        r.s.document_mut().transact(lm_base::Label::new("t"), |e| e.set(c, &[lm_state::PathStep::key("rack"), lm_state::PathStep::key("tube"), lm_state::PathStep::key("model")], Value::text(m))).unwrap();
        settle(&mut r.s);
        let mut o = Vec::new();
        for d in [0.25, 0.5] { r.putf(c, &["rack", "tube", "drive"], d); let (l, _) = r.render("d"); o.push(format!("{d}:{:+.1}", t1k(&l, 0.3, 0.9) - db(0.01) + 3.01)); }
        report(&format!("c3b.model {m}"), o.join(" "));
    }
}

#[test]
fn c3c_high_gain_hf() {
    let fr = [200.0f32, 1000.0, 2000.0, 3000.0, 4000.0, 8000.0, 12000.0];
    let mut r = Rig::new("c3c", true);
    let c = r.chan("ch", false, &[]);
    r.mono("s", &steps(&fr, 0.0003, 0.4), c);
    for d in [0.5, 0.7, 0.8, 0.9, 1.0] {
        r.putf(c, &["rack", "tube", "drive"], d);
        let (l, _) = r.render("d");
        let v: Vec<String> = fr.iter().enumerate().map(|(k, f)| format!("{f:.0}={:+.1}", seg_level(&l, k, 0.4, *f) - db(0.0003) + 3.01)).collect();
        report(&format!("c3c.drive {d}, tiny input (-70 dBFS: no clipping possible) gain dB"), v.join(" "));
    }
}

#[test]
fn c3d_overload_recovery() {
    // 4 kHz alone, overloading; then a quiet 200 Hz after it
    let mut x = sine(4000.0, 0.02, 0.5);
    x.extend(sine(200.0, 0.0003, 0.5));
    x.extend(sine(4000.0, 0.0003, 0.5));
    let mut r = Rig::new("c3d", true);
    let c = r.chan("ch", false, &[]);
    r.mono("s", &x, c);
    r.putf(c, &["rack", "tube", "drive"], 0.9);
    let (l, _) = r.render("d");
    let w: Vec<String> = (0..15).map(|k| format!("{:.1}", db(rms(sl(&l, k as f32 * 0.1, (k + 1) as f32 * 0.1))))).collect();
    report("c3d.drive .9: rms per 100 ms: [0-0.5 s 4k @ -34 dBFS (+52 dB gain => overload)] [0.5-1 s 200 Hz @ -70] [1-1.5 s 4k @ -70]", w.join(" "));
    let s0: Vec<String> = (0..6).map(|k| format!("{:.2}", peak(sl(&l, k as f32 * 0.01, (k + 1) as f32 * 0.01)))).collect();
    report("c3d.first 60 ms peak per 10 ms", s0.join(" "));
    r.putf(c, &["rack", "tube", "drive"], 0.5);
    let (l, _) = r.render("d2");
    let w: Vec<String> = (0..15).map(|k| format!("{:.1}", db(rms(sl(&l, k as f32 * 0.1, (k + 1) as f32 * 0.1))))).collect();
    report("c3d.drive .5 same signal", w.join(" "));
}

// ---------------------------------------------------------------- the song
struct Rng(u32);
impl Rng { fn n(&mut self) -> f32 { self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223); (self.0 >> 8) as f32 / 8388608.0 - 1.0 } }
fn hz(m: i32) -> f32 { 440.0 * 2f32.powf((m - 69) as f32 / 12.0) }
const BAR: usize = SR * 2;
const BARS: usize = 16;
const PROG: [[i32; 3]; 4] = [[57, 60, 64], [53, 57, 60], [48, 52, 55], [55, 59, 62]]; // Am F C G
const ROOTN: [i32; 4] = [33, 29, 36, 31];

fn env_note(x: &mut [f32], start: usize, len: usize, f: f32, amp: f32, saw: bool, att: f32, rel: f32) {
    for i in 0..len {
        if start + i >= x.len() { break; }
        let t = i as f32 / SR as f32;
        let ph = (t * f).fract();
        let w = if saw { (ph * 2.0 - 1.0) * 0.6 + (t * f * TAU).sin() * 0.4 } else { (t * f * TAU).sin() + 0.3 * (t * f * 2.0 * TAU).sin() };
        let e = (t / att).min(1.0) * (((len - i) as f32 / SR as f32) / rel).min(1.0);
        x[start + i] += w * amp * e;
    }
}
fn onepole(x: &mut [f32], fc: f32) { let a = 1.0 - (-TAU * fc / SR as f32).exp(); let mut y = 0.0; for v in x.iter_mut() { y += a * (*v - y); *v = y; } }

fn song_tracks() -> Vec<(&'static str, Vec<f32>, Vec<f32>)> {
    let n = BAR * BARS;
    let mut g = Rng(777);
    let mut out: Vec<(&'static str, Vec<f32>, Vec<f32>)> = Vec::new();
    let beat = SR / 2;
    let mut kickx = vec![0.0f32; n];
    let mut snare = vec![0.0f32; n];
    let mut hat = vec![0.0f32; n];
    let mut tom = vec![0.0f32; n];
    let mut perc = vec![0.0f32; n];
    for b in 0..BARS * 4 {
        let o = b * beat;
        if b / 4 >= 2 { // intro 2 bars without drums
            for i in 0..(0.25 * SR as f32) as usize { if o + i < n { let t = i as f32 / SR as f32; let f = 50.0 + 90.0 * (-t * 40.0).exp(); kickx[o + i] += (t * f * TAU).sin() * 0.9 * (-t * 12.0).exp() + if i < 200 { g.n() * 0.2 } else { 0.0 }; } }
            if b % 2 == 1 { for i in 0..(0.25 * SR as f32) as usize { if o + i < n { let t = i as f32 / SR as f32; snare[o + i] += (g.n() * 0.6 + (t * 190.0 * TAU).sin() * 0.5) * (-t * 18.0).exp(); } } }
            for h in 0..2 { let oo = o + h * beat / 2; for i in 0..(0.05 * SR as f32) as usize { if oo + i < n { let t = i as f32 / SR as f32; hat[oo + i] += g.n() * 0.35 * (-t * 90.0).exp() * if h == 1 { 0.7 } else { 1.0 }; } } }
        }
        if b % 16 == 15 { for k in 0..4 { let oo = o + k * beat / 4; for i in 0..(0.2 * SR as f32) as usize { if oo + i < n { let t = i as f32 / SR as f32; tom[oo + i] += (t * (110.0 - 12.0 * k as f32) * TAU).sin() * 0.7 * (-t * 14.0).exp(); } } } }
        if b >= 16 { let oo = o + beat / 4; for i in 0..(0.03 * SR as f32) as usize { if oo + i < n { perc[oo + i] += g.n() * 0.15 * (-(i as f32) / SR as f32 * 120.0).exp(); } } }
    }
    out.push(("Kick", kickx.clone(), kickx));
    out.push(("Snare", snare.clone(), snare.clone()));
    out.push(("Hat", hat.clone(), hat.clone()));
    out.push(("Tom", tom.clone(), tom));
    // overheads: decorrelated hat+snare leakage
    let oh_l: Vec<f32> = hat.iter().zip(&snare).map(|(h, s)| h * 0.6 + s * 0.3 + g.n() * 0.004).collect();
    let oh_r: Vec<f32> = hat.iter().zip(&snare).map(|(h, s)| h * 0.5 + s * 0.35 + g.n() * 0.004).collect();
    out.push(("OH L", oh_l.clone(), oh_l));
    out.push(("OH R", oh_r.clone(), oh_r));
    out.push(("Perc", perc.clone(), perc));
    // bass DI
    let mut bass = vec![0.0f32; n];
    for bar in 0..BARS { let r = hz(ROOTN[bar % 4]); for k in 0..4 { env_note(&mut bass, bar * BAR + k * beat, beat - 2000, if k == 3 { r * 1.5 } else { r }, 0.35, true, 0.005, 0.02); } }
    onepole(&mut bass, 900.0);
    out.push(("Bass DI", bass.clone(), bass));
    // guitars
    let mut gl = vec![0.0f32; n]; let mut gr = vec![0.0f32; n];
    for bar in 4..BARS { for k in 0..8 { for (j, m) in PROG[bar % 4].iter().enumerate() { env_note(&mut gl, bar * BAR + k * beat / 2, beat / 2 - 1500, hz(*m + 12) * (1.0 + 0.002 * j as f32), 0.07, true, 0.003, 0.03); env_note(&mut gr, bar * BAR + k * beat / 2 + 240, beat / 2 - 1500, hz(*m + 12) * (1.0 - 0.003 * j as f32), 0.07, true, 0.003, 0.03); } } }
    onepole(&mut gl, 3500.0); onepole(&mut gr, 3500.0);
    out.push(("Gtr L", gl.clone(), gl)); out.push(("Gtr R", gr.clone(), gr));
    // keys
    let mut keys = vec![0.0f32; n];
    for bar in 0..BARS { for m in PROG[bar % 4] { env_note(&mut keys, bar * BAR, BAR - 3000, hz(m), 0.08, false, 0.08, 0.3); } }
    out.push(("Keys", keys.clone(), keys));
    // vocal-like leads: vibrato formant-ish
    let melody = [69, 72, 76, 74, 72, 69, 67, 69];
    for (name, tr, amp, from) in [("Vox Lead", 12, 0.12f32, 4usize), ("Vox B1", 7, 0.07, 6), ("Vox B2", 4, 0.07, 6)] {
        let mut v = vec![0.0f32; n];
        for bar in from..BARS { for k in 0..4 { let m = melody[(bar * 4 + k) % 8] + tr - 12 * (tr == 12) as i32 * 0 - 12 + 12; let f = hz(m - 12 + if tr == 12 { 0 } else { 0 }) ; let st = bar * BAR + k * beat; let len = beat - 4000;
            for i in 0..len { if st + i < n { let t = i as f32 / SR as f32; let vib = 1.0 + 0.006 * (t * 5.5 * TAU).sin(); let ph = t * f * vib; let w = (ph * TAU).sin() + 0.5 * (ph * 2.0 * TAU).sin() + 0.35 * (ph * 3.0 * TAU).sin() + 0.2 * (ph * 5.0 * TAU).sin(); let e = (t / 0.03).min(1.0) * (((len - i) as f32 / SR as f32) / 0.08).min(1.0); v[st + i] += w * amp * e * 0.6; } } } }
        out.push((name, v.clone(), v));
    }
    // riser
    let mut rs = vec![0.0f32; n];
    for i in 0..BAR * 2 { let p = n - BAR * 2 + i; let t = i as f32 / (BAR * 2) as f32; rs[p] = g.n() * 0.15 * t * t; }
    onepole(&mut rs, 6000.0);
    out.push(("Riser", rs.clone(), rs));
    out
}

fn lufs_of(l: &[f32], r: &[f32]) -> (f64, f64, f64) {
    let mut m = lm_dsp::loudness::Loudness::new(SR as u32);
    m.process(l, r);
    (m.integrated(), m.range(), m.true_peak())
}
fn bar_notes(offset: i64, per_bar: impl Fn(usize) -> Vec<(i64, i64, i64)>, from: usize) -> Vec<(i64, i64, i64)> {
    let mut v = Vec::new();
    for bar in from..BARS { for (k, s, l) in per_bar(bar) { v.push((k + offset, bar as i64 * 3840 + s, l)); } }
    v
}

#[test]
fn m1_full_song_mix_master_export() {
    let out_dir = std::path::PathBuf::from("/Users/castrot1/Desktop/mix-audit");
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut r = Rig::new("m1", false);
    let tracks = song_tracks();
    let n = BAR * BARS;
    report("m1.song", format!("{} audio sources, {} bars, {:.1} s", tracks.len(), BARS, n as f32 / SR as f32));
    // buses
    let drums = r.chan("Drum Bus", true, &[("volume", real(0.9))]);
    let bassb = r.chan("Bass Bus", true, &[]);
    let music = r.chan("Music Bus", true, &[("volume", real(0.8))]);
    let voxb = r.chan("Vox Bus", true, &[]);
    let rev = fx_chan(&r, 1);
    let dly = fx_chan(&r, 2);
    r.insert(rev, 0, "platereverb", 1, &[("decay", 2.2), ("predelay", 25.0), ("lowcut", 200.0), ("level", -4.0)]);
    r.insert(dly, 0, "delay", 1, &[("delayTime", 0.375), ("feedback", 0.35)]);
    // per source: (bus, vol, pan, hpf, comp(amt,ratio), fx1, fx2)
    let plan = |name: &str| -> (NodeId, f64, f64, f64, (f64, f64), f64, f64) {
        match name {
            "Kick" => (drums, 0.85, 0.0, 30.0, (0.35, 0.5), 0.0, 0.0),
            "Snare" => (drums, 0.7, 0.0, 80.0, (0.4, 0.5), 0.35, 0.0),
            "Hat" => (drums, 0.35, 0.3, 300.0, (0.0, 0.0), 0.0, 0.0),
            "Tom" => (drums, 0.6, -0.2, 70.0, (0.0, 0.0), 0.2, 0.0),
            "OH L" => (drums, 0.45, -0.8, 200.0, (0.0, 0.0), 0.1, 0.0),
            "OH R" => (drums, 0.45, 0.8, 200.0, (0.0, 0.0), 0.1, 0.0),
            "Perc" => (drums, 0.4, 0.5, 400.0, (0.0, 0.0), 0.0, 0.0),
            "Bass DI" => (bassb, 0.8, 0.0, 30.0, (0.5, 0.5), 0.0, 0.0),
            "Gtr L" => (music, 0.7, -0.75, 100.0, (0.0, 0.0), 0.0, 0.0),
            "Gtr R" => (music, 0.7, 0.75, 100.0, (0.0, 0.0), 0.0, 0.0),
            "Keys" => (music, 0.55, 0.0, 120.0, (0.0, 0.0), 0.25, 0.0),
            "Vox Lead" => (voxb, 0.9, 0.0, 120.0, (0.5, 0.55), 0.3, 0.35),
            "Vox B1" => (voxb, 0.55, -0.4, 150.0, (0.3, 0.4), 0.3, 0.0),
            "Vox B2" => (voxb, 0.55, 0.4, 150.0, (0.3, 0.4), 0.3, 0.0),
            _ => (music, 0.3, 0.0, 60.0, (0.0, 0.0), 0.2, 0.0),
        }
    };
    let mut chans: Vec<(String, NodeId)> = Vec::new();
    let stems = out_dir.join("stems");
    std::fs::create_dir_all(&stems).unwrap();
    let chan_of_track = |r: &Rig, t: NodeId| -> NodeId {
        let to = r.s.document().find(t).and_then(|n| n.get("outputs").and_then(|l| l.at(0)).and_then(|o| o.get("to").and_then(Value::as_text).map(str::to_owned))).unwrap();
        NodeId::parse(&to).unwrap()
    };
    let mut import_ms = Vec::new();
    for (k, (name, l, rr)) in tracks.iter().enumerate() {
        // stems on disk, as a user would receive them (Perc at 44.1 kHz / 16 bit to exercise the conversion)
        let wav = stems.join(format!("{:02}-{}.wav", k + 1, name.replace(' ', "_")));
        let (rate, fmt) = if *name == "Perc" { (44_100u32, lm_sys_sndfile::Sample::Int16) } else { (SR as u32, lm_sys_sndfile::Sample::Float32) };
        let mut w = lm_sys_sndfile::Writer::create(&wav, lm_sys_sndfile::WriteSpec { format: lm_sys_sndfile::WriteFormat::Wav(fmt), rate, channels: 2 }, lm_sys_sndfile::Existing::Replace).expect("stem");
        let data: Vec<f32> = if rate == SR as u32 { l.iter().zip(rr).flat_map(|(a, b)| [*a, *b]).collect() } else { (0..(l.len() as f64 * 44100.0 / 48000.0) as usize).flat_map(|i| { let v = l[((i as f64) * 48000.0 / 44100.0) as usize]; [v, v] }).collect() };
        w.write_f32(&data).unwrap();
        w.close().unwrap();
        // the import path of the program (files::import_audio_from): import_file into the project store, then a new audio track with one item at tick 0
        let t0 = std::time::Instant::now();
        let imported = lm_io::import_file(&wav, r.s.project().folder.root(), SR as u32, &lm_base::Cancel::new(), &lm_base::Progress::new()).expect("import");
        import_ms.push((name.to_string(), t0.elapsed().as_millis()));
        let mut frames = 0u64;
        {
            let mut rd = lm_sys_sndfile::Reader::open(&wav).unwrap();
            frames += rd.info().frames as u64;
        }
        let secs = frames as f64 / rate as f64;
        let ticks = (secs * 1920.0).round() as i64;
        let mut tr = None;
        r.s.document_mut().transact(lm_base::Label::new("Import audio"), |e| {
            let idx = e.find(ROOT).and_then(|x| x.get("tracks").map(Value::len)).unwrap_or(0);
            let lane = Value::object([("source", Value::resource(lm_state::Resource::new("audio", &imported.key)?)), ("name", Value::text(*name))]);
            let item = Value::object([("kind", Value::text("audio")), ("name", Value::text(*name)), ("start", Value::int(0)), ("length", Value::int(ticks)), ("timebase", Value::text("audio")), ("lanes", Value::list([lane]))]);
            tr = Some(e.insert(ROOT, "tracks", idx, Value::object([("name", Value::text(*name)), ("items", Value::list([item])), ("color", Value::int((0x3366CC + (k as i64) * 0x0A0A10) & 0xFFFFFF))]))?);
            Ok(())
        }).expect("track");
        settle(&mut r.s);
        let t = tr.unwrap();
        r.s.run_action("mixer.create_channels_for_outputs", &Value::object([("track", text_id(t))])).expect("channel for the track");
        settle(&mut r.s);
        chans.push((name.to_string(), chan_of_track(&r, t)));
    }
    report("m1.import times (ms, 48 kHz float stems 32 s each; Perc is 44.1 kHz/16-bit)", import_ms.iter().map(|(n, m)| format!("{n}:{m}")).collect::<Vec<_>>().join(" "));
    let first_ch = r.s.document().find(chans[0].1).map(|c| format!("name {:?} stereo {:?} output {:?} volume {:?}", c.get("name"), c.get("stereo"), c.get("output"), c.get("volume"))).unwrap();
    report("m1.channel auto-created for a track", first_ch);
    report("m1.ids", format!("first channel id {:?}, bus ids {drums:?} {bassb:?} {music:?} {voxb:?}", chans[0].1));
    for (name, c) in &chans {
        let (bus, vol, pan, hp, (ca, cr), f1, f2) = plan(name);
        r.route_channel(*c, bus);
        r.putf(*c, &["volume"], vol);
        r.putf(*c, &["pan"], pan);
        r.putb(*c, &["rack", "filters", "highPassIn"], true);
        r.putf(*c, &["rack", "filters", "highPass"], hp.max(16.0).min(350.0));
        if ca > 0.0 { r.putf(*c, &["rack", "dynamics", "compAmount"], ca); r.putf(*c, &["rack", "dynamics", "compRatio"], cr); }
        if f1 > 0.0 { r.putf(*c, &["fx1"], f1); }
        if f2 > 0.0 { r.putf(*c, &["fx2"], f2); }
    }
    // MIDI instruments: instrument track as the explorer makes it (no version), a standard MIDI file written to disk, imported into the track
    let chord = |bar: usize| PROG[bar % 4].iter().map(|m| (*m as i64, 0i64, 3700i64)).collect::<Vec<_>>();
    let instruments: Vec<(&str, &str, NodeId, f64, f64, Vec<(i64, i64, i64)>)> = vec![
        ("Zyn Pad", "zyn", music, 0.5, -0.3, bar_notes(0, |b| chord(b), 0)),
        ("Zyn Pad 2", "zyn", music, 0.4, 0.3, bar_notes(12, |b| chord(b), 8)),
        ("Zyn Lead", "zyn", music, 0.4, 0.1, bar_notes(12, |b| vec![(PROG[b % 4][2] as i64, 0, 1800), (PROG[b % 4][1] as i64, 1920, 1800)], 8)),
        ("Baixo LM 1", "baixo-lm", bassb, 0.7, 0.0, bar_notes(0, |b| (0..4).map(|k| (ROOTN[b % 4] as i64 + 12, k * 960, 900)).collect(), 2)),
        ("Baixo LM 2", "baixo-lm", bassb, 0.5, 0.0, bar_notes(-12, |b| vec![(ROOTN[b % 4] as i64 + 12, 0, 3700)], 8)),
        ("Triple Arp", "tripleoscillator", music, 0.35, -0.5, bar_notes(12, |b| PROG[b % 4].iter().enumerate().flat_map(|(j, m)| (0..2).map(move |k| (*m as i64, (j as i64 + k * 3) * 480, 400))).collect(), 4)),
        ("Triple Pluck", "tripleoscillator", music, 0.3, 0.5, bar_notes(24, |b| vec![(PROG[b % 4][0] as i64, 0, 400), (PROG[b % 4][1] as i64, 1440, 400), (PROG[b % 4][2] as i64, 2880, 400)], 6)),
        ("Sub Sine", "testsine", bassb, 0.35, 0.0, bar_notes(-12, |b| vec![(ROOTN[b % 4] as i64 + 12, 0, 3700)], 4)),
        ("Sine Bell", "testsine", music, 0.15, 0.4, bar_notes(24, |b| vec![(PROG[b % 4][0] as i64, 960, 600)], 8)),
    ];
    let mut midi_ms = Vec::new();
    for (k, (name, plugin, bus, vol, pan, notes)) in instruments.into_iter().enumerate() {
        let before_n = r.s.document().root().get("tracks").map_or(0, Value::len);
        // SMF at 960 PPQ
        let mut ev: Vec<(i64, u8, u8, bool)> = Vec::new();
        for (key, st, len) in &notes { ev.push((*st, *key as u8, 90, true)); ev.push((*st + *len, *key as u8, 0, false)); }
        ev.sort_by_key(|e| (e.0, e.3));
        let smf = lm_smf::Smf { format: 0, ppq: 960, tracks: vec![lm_smf::Track { events: { let mut v = vec![lm_smf::Timed { tick: 0, event: lm_smf::Event::TrackName(name.to_string()) }]; for (tk, key, vel, on) in ev { v.push(lm_smf::Timed { tick: tk as u64, event: if on { lm_smf::Event::NoteOn { channel: 0, key, velocity: vel } } else { lm_smf::Event::NoteOff { channel: 0, key, velocity: 0 } } }); } v } }] };
        let path = stems.join(format!("midi-{:02}-{}.mid", k + 1, name.replace(' ', "_")));
        std::fs::write(&path, lm_smf::write(&smf)).unwrap();
        let t0 = std::time::Instant::now();
        r.s.run_action("midi.import", &Value::object([("path", Value::text(path.display().to_string())), ("at", Value::int(0))])).expect("midi.import");
        wait_ops(&mut r.s);
        midi_ms.push(format!("{name}:{}", t0.elapsed().as_millis()));
        let tr_now: Vec<(NodeId, Option<String>, usize)> = r.s.document().root().get("tracks").unwrap().items().skip(before_n).map(|t| (NodeId::parse(t.get("id").and_then(Value::as_text).unwrap()).unwrap(), t.get("name").and_then(Value::as_text).map(str::to_owned), t.get("items").map_or(0, Value::len))).collect();
        if k == 0 { report("m1.midi.import creates", format!("{tr_now:?}; notices {:?}", r.s.notices())); }
        let t = tr_now[0].0;
        // the instrument is chosen afterwards (swap_instrument: set the track's instrument node), as the instrument window does
        r.s.document_mut().transact(lm_base::Label::new("Swap the instrument"), |e| e.set(t, &[lm_state::PathStep::key("instrument")], Value::object([("plugin", Value::text(plugin)), ("state", Value::empty_object())]))).expect("instrument");
        settle(&mut r.s);
        r.put(t, &["name"], Value::text(name));
        r.put(t, &["color"], Value::int((0xCC6633 + k as i64 * 0x101010) & 0xFFFFFF));
        r.s.run_action("mixer.create_channels_for_outputs", &Value::object([("track", text_id(t))])).expect("channel");
        settle(&mut r.s);
        let c = chan_of_track(&r, t);
        r.route_channel(c, bus);
        r.putf(c, &["volume"], vol);
        r.putf(c, &["pan"], pan);
        chans.push((name.to_string(), c));
    }
    report("m1.midi.import ms", midi_ms.join(" "));
    report("m1.channels", format!("{} source channels + 4 buses + FX returns", chans.len()));
    // bus processing: rack comps, kick sidechain on music
    r.putf(drums, &["rack", "dynamics", "compAmount"], 0.3); r.putf(drums, &["rack", "dynamics", "compRatio"], 0.4);
    r.putf(voxb, &["rack", "eq", "hfGain"], 2.5);
    r.putf(music, &["rack", "eq", "lmfGain"], -2.0); r.putf(music, &["rack", "eq", "lmfFreq"], 400.0);
    let scomp = r.insert(music, 0, "juicy-compressor", 2, &[("thresh", -24.0), ("ratio", 3.0), ("attack", 5.0), ("release", 150.0)]);
    let kick_c = chans[0].1;
    add_send(&mut r, kick_c, scomp, Some("sidechain"), 1.0, true);
    // automation: vox lead ride, music bus lift in the last 4 bars
    let vl = chans.iter().find(|(n, _)| n == "Vox Lead").unwrap().1;
    add_auto(&mut r, vl, "volume", vec![auto_point(0, 0.9, None), auto_point(15360, 0.9, None), auto_point(15361, 1.1, None)]);
    add_auto(&mut r, music, "volume", vec![auto_point(0, 0.8, None), auto_point(3840 * 12, 0.8, None), auto_point(3840 * 12 + 1920, 0.95, None)]);
    // master chain: EQ, glue comp, limiter
    let m = lm_doc::MASTER;
    r.putb(m, &["rack", "dynamics", "on"], false);
    let eq = r.insert(m, 0, "eq", 1, &[]);
    for (k, v) in [("hpActive", 1.0), ("hpFreq", 28.0), ("highShelfActive", 1.0), ("highShelfFreq", 9000.0), ("highShelfGain", 1.5), ("peak2Active", 1.0), ("peak2Freq", 300.0), ("peak2Gain", -1.5)] { r.putf(eq, &["state", "params", k], v); }
    r.insert(m, 1, "juicy-compressor", 2, &[("thresh", -16.0), ("ratio", 2.0), ("attack", 30.0), ("release", 200.0), ("gain", 1.0)]);
    let lim = r.insert(m, 2, "juicy-limiter", 1, &[("ceil", -1.0), ("gain", 0.0), ("limitAttack", 2.0)]);
    let mut gain = 0.0f64;
    let mut best = None;
    for it in 0..5 {
        r.putf(lim, &["state", "params", "gain"], gain);
        let (l, rr) = r.render("master_try");
        let (li, lra, tp) = lufs_of(&l, &rr);
        report(&format!("m1.master iteration {it}"), format!("limiter GAIN {gain:+.1} dB -> LUFS-I {li:.2}, LRA {lra:.1}, true peak {tp:.2} dBTP, sample peak {:.2} dBFS, length {:.2} s", db(peak(&l).max(peak(&rr))), l.len() as f32 / SR as f32));
        best = Some((li, tp, l.len()));
        if (li + 14.0).abs() < 0.3 { break; }
        gain = (gain + (-14.0 - li)).clamp(-24.0, 24.0);
    }
    // final export
    let wav = out_dir.join("mixagem-final.wav");
    let _ = std::fs::remove_file(&wav);
    lm_session::export::export(r.s.export_job(), &lm_session::export::ExportTarget::wav(wav.clone()), &lm_base::Cancel::new(), &lm_base::Progress::new()).expect("final export");
    let (l, rr) = read_stereo(&wav);
    let (li, lra, tp) = lufs_of(&l, &rr);
    let corr: f64 = { let (mut a, mut b, mut c) = (0.0f64, 0.0f64, 0.0f64); for (x, y) in l.iter().zip(&rr) { a += (*x as f64) * (*y as f64); b += (*x as f64).powi(2); c += (*y as f64).powi(2); } a / (b * c).sqrt().max(1e-12) };
    report("m1.FINAL mixagem-final.wav", format!("LUFS-I {li:.2}, LRA {lra:.1} LU, true peak {tp:.2} dBTP (limiter ceiling -1.0), sample peak L {:.2} R {:.2} dBFS, length {:.2} s (song {:.1} s + 2 s tail), stereo correlation {corr:.2}, non-finite {}, DC L {:.5}", db(peak(&l)), db(peak(&rr)), l.len() as f32 / SR as f32, n as f32 / SR as f32, l.iter().any(|x| !x.is_finite()), l.iter().sum::<f32>() / l.len() as f32));
    // spectrum balance (octave band rms via goertzel at centres) and section levels
    let bands = [60.0f32, 120.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 12000.0];
    let sec = |a: f32, b: f32| -> String { bands.iter().map(|f| format!("{f:.0}:{:.0}", db(tone(sl(&l, a, b), *f)))).collect::<Vec<_>>().join(" ") };
    report("m1.tonal balance (tone dB at band centres), whole song", sec(8.0, 32.0));
    let lv: Vec<String> = (0..BARS).map(|b| format!("{:.1}", db(rms(&l[b * BAR..(b + 1) * BAR])))).collect();
    report("m1.rms per bar (dBFS)", lv.join(" "));
    report("m1.last", format!("{:?}", best));
    // save the project next to the export
    r.s.save_as(out_dir.join("projeto-mix")).expect("save project");
    wait_ops(&mut r.s);
    report("m1.project saved", out_dir.join("projeto-mix").display().to_string());
}
