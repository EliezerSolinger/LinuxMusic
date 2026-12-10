//! Vinyl and Lo-Fi: the GSM 06.10 full-rate speech codec (RPE-LTP, 13 kbit/s), ported bit for bit
//! from libgsm as the swh LADSPA set builds it.
//!
//! Copyright 1992, 1993, 1994 by Jutta Degener and Carsten Bormann, Technische Universitaet
//! Berlin. Any use of this software is permitted provided that this notice is not removed and
//! that neither the authors nor the Technische Universitaet Berlin are deemed to have made any
//! representations as to the suitability of this software for any purpose nor are held
//! responsible for any defects of this software. THERE IS ABSOLUTELY NO WARRANTY FOR THIS
//! SOFTWARE.
//!
//! LGPL/GPL terms as the source: distributed under the program's GPL-2.0-or-later.
//!
//! Departures: none beyond Rust idioms (fixed arrays instead of pointers into the state, the
//! frame packer written as a bit writer/reader instead of the unrolled byte shuffles; the
//! static scratch array of the C coder is a local, it is never read before being written).
//!
//! Variant flags (private.h of the swh copy, which the compiled `gsm_1215.so` uses): `SASR`
//! (`>>` on signed values is an arithmetic shift), `USE_FLOAT_MUL` and `FAST` defined, `WAV49`
//! defined, `LTP_CUT` not defined, `NDEBUG` (no asserts). The plugin calls only `gsm_create`,
//! so the run-time options are at their defaults: `fast = 0` (the float, properly scaled
//! autocorrelation and LTP search, with `f32` accumulation in the C's order and no fused
//! multiply-add, and the integer short-term filters), `wav_fmt = 0` (the plain 33-byte
//! GSM 06.10 frame, magic 0xD). The GSM_MULT, GSM_MULT_R, GSM_ADD, GSM_SUB, GSM_L_ADD macros
//! of private.h are used (not the add.c functions); where the C stores a macro result in a
//! `word` the value is truncated to 16 bits, as here.
//!
//! As in the plugin, one state serves both the encoder and the decoder (they share the
//! `dp0`, `LARpp` and `j` fields exactly as `struct gsm_state` does).

const MIN_WORD: i32 = -32768;
const MAX_WORD: i32 = 32767;
const MIN_LONGWORD: i32 = i32::MIN;
const MAX_LONGWORD: i32 = i32::MAX;
const GSM_MAGIC: u8 = 0xD;

const GSM_NRFAC: [i32; 8] = [29128, 26215, 23832, 21846, 20165, 18725, 17476, 16384];
const GSM_FAC: [i32; 8] = [18431, 20479, 22527, 24575, 26623, 28671, 30719, 32767];
const GSM_DLB: [i32; 4] = [6554, 16384, 26214, 32767];
const GSM_QLB: [i32; 4] = [3277, 11469, 21299, 32767];

/// GSM_ADD: saturating 16-bit add.
#[inline]
fn add(a: i32, b: i32) -> i32 {
    (a + b).clamp(MIN_WORD, MAX_WORD)
}

/// GSM_SUB: saturating 16-bit subtract.
#[inline]
fn sub(a: i32, b: i32) -> i32 {
    (a - b).clamp(MIN_WORD, MAX_WORD)
}

/// GSM_ABS on a word.
#[inline]
fn abs(a: i32) -> i32 {
    if a < 0 { if a == MIN_WORD { MAX_WORD } else { -a } } else { a }
}

/// GSM_MULT_R macro: no word truncation here, the caller stores it where the C does.
#[inline]
fn mult_r(a: i32, b: i32) -> i32 {
    (a * b + 16384) >> 15
}

/// GSM_MULT macro.
#[inline]
fn mult(a: i32, b: i32) -> i32 {
    (a * b) >> 15
}

/// gsm_mult (add.c): GSM_MULT with the MIN_WORD * MIN_WORD guard. Used by the LTP gain search.
#[inline]
fn gsm_mult(a: i32, b: i32) -> i32 {
    if a == MIN_WORD && b == MIN_WORD { MAX_WORD } else { (a * b) >> 15 }
}

/// GSM_L_ADD macro: saturating 32-bit add.
#[inline]
fn l_add(a: i32, b: i32) -> i32 {
    if a < 0 {
        if b >= 0 {
            a + b
        } else {
            let u = ((-(a + 1)) as u32).wrapping_add((-(b + 1)) as u32);
            if u >= MAX_LONGWORD as u32 { MIN_LONGWORD } else { -(u as i32) - 2 }
        }
    } else if b <= 0 {
        a + b
    } else {
        let u = (a as u32).wrapping_add(b as u32);
        if u >= MAX_LONGWORD as u32 { MAX_LONGWORD } else { u as i32 }
    }
}

/// gsm_norm: left shifts needed to normalise a (nonzero) 32-bit value.
#[inline]
fn norm(a: i32) -> i32 {
    if a < 0 {
        if a <= -1_073_741_824 {
            return 0;
        }
        return (!a as u32).leading_zeros() as i32 - 1;
    }
    (a as u32).leading_zeros() as i32 - 1
}

/// gsm_asr on a word, result truncated to a word as the C return type does.
#[inline]
fn asr(a: i32, n: i32) -> i32 {
    if n >= 16 {
        -((a < 0) as i32)
    } else if n <= -16 {
        0
    } else if n < 0 {
        (a << -n) as i16 as i32
    } else {
        a >> n
    }
}

/// gsm_asl on a word.
#[inline]
fn asl(a: i32, n: i32) -> i32 {
    if n >= 16 {
        0
    } else if n <= -16 {
        -((a < 0) as i32)
    } else if n < 0 {
        asr(a, -n)
    } else {
        (a << n) as i16 as i32
    }
}

/// gsm_div: 15-bit fractional division, 0 <= num <= denum.
fn div(num: i32, denum: i32) -> i32 {
    if num == 0 {
        return 0;
    }
    let mut l_num = num;
    let mut d = 0i32;
    for _ in 0..15 {
        d <<= 1;
        l_num <<= 1;
        if l_num >= denum {
            l_num -= denum;
            d += 1;
        }
    }
    d
}

/// One GSM 06.10 codec state (encoder and decoder together, as one `gsm_create()` handle).
#[derive(Clone, Debug)]
pub struct Gsm {
    dp0: [i16; 280],
    z1: i16,
    l_z2: i32,
    mp: i16,
    u: [i16; 8],
    larpp: [[i16; 8]; 2],
    j: usize,
    nrp: i16,
    v: [i16; 9],
    msr: i16,
}

impl Default for Gsm {
    fn default() -> Self {
        Gsm::new()
    }
}

impl Gsm {
    /// Fresh state, as `gsm_create` makes it (all zero, `nrp` = 40).
    pub fn new() -> Gsm {
        Gsm { dp0: [0; 280], z1: 0, l_z2: 0, mp: 0, u: [0; 8], larpp: [[0; 8]; 2], j: 0, nrp: 40, v: [0; 9], msr: 0 }
    }

    /// Back to the state of [`Gsm::new`] without allocating.
    pub fn reset(&mut self) {
        *self = Gsm::new();
    }

    /// `gsm_encode`: 160 samples (13-bit data in the high bits) into one 33-byte frame.
    pub fn encode(&mut self, samples: &[i16; 160], frame: &mut [u8; 33]) {
        let mut larc = [0i16; 8];
        let mut nc = [0i16; 4];
        let mut bc = [0i16; 4];
        let mut mc = [0i16; 4];
        let mut xmaxc = [0i16; 4];
        let mut xmc = [0i16; 52];
        self.coder(samples, &mut larc, &mut nc, &mut bc, &mut mc, &mut xmaxc, &mut xmc);
        pack(&larc, &nc, &bc, &mc, &xmaxc, &xmc, frame);
    }

    /// `gsm_decode`: one 33-byte frame into 160 samples. A frame whose magic nibble is not 0xD
    /// is refused by the C (returns -1) and `out` is left untouched.
    pub fn decode(&mut self, frame: &[u8; 33], out: &mut [i16; 160]) {
        if (frame[0] >> 4) & 0x0F != GSM_MAGIC {
            return;
        }
        let mut larc = [0i16; 8];
        let mut nc = [0i16; 4];
        let mut bc = [0i16; 4];
        let mut mc = [0i16; 4];
        let mut xmaxc = [0i16; 4];
        let mut xmc = [0i16; 52];
        unpack(frame, &mut larc, &mut nc, &mut bc, &mut mc, &mut xmaxc, &mut xmc);
        self.decoder(&larc, &nc, &bc, &mc, &xmaxc, &xmc, out);
    }

    // ---------------------------------------------------------------- encoder (code.c)

    #[allow(clippy::too_many_arguments)]
    fn coder(
        &mut self,
        s: &[i16; 160],
        larc: &mut [i16; 8],
        nc: &mut [i16; 4],
        bc: &mut [i16; 4],
        mc: &mut [i16; 4],
        xmaxc: &mut [i16; 4],
        xmc: &mut [i16; 52],
    ) {
        let mut so = [0i16; 160];
        // e[0..5] and e[45..50] stay zero: the weighting filter reads them as padding.
        let mut e = [0i16; 50];

        self.preprocess(s, &mut so);
        self.lpc_analysis(&mut so, larc);
        self.short_term_analysis_filter(larc, &mut so);

        for k in 0..4 {
            let dp = 120 + 40 * k;
            self.long_term_predictor(&so[k * 40..k * 40 + 40], dp, &mut e, &mut nc[k], &mut bc[k]);
            let mut xm = [0i16; 13];
            rpe_encoding(&mut e, &mut xmaxc[k], &mut mc[k], &mut xm);
            xmc[13 * k..13 * k + 13].copy_from_slice(&xm);
            // Update of the reconstructed short term residual: dpp lives at dp[0..40] already.
            for i in 0..40 {
                self.dp0[dp + i] = add(e[5 + i] as i32, self.dp0[dp + i] as i32) as i16;
            }
        }
        self.dp0.copy_within(160..280, 0);
    }

    /// 4.2.0 .. 4.2.3 preprocessing: downscale, offset compensation, preemphasis.
    fn preprocess(&mut self, s: &[i16; 160], so: &mut [i16; 160]) {
        let mut z1 = self.z1;
        let mut l_z2 = self.l_z2;
        let mut mp = self.mp;
        for k in 0..160 {
            let sx = (((s[k] as i32) >> 3) << 2) as i16;
            let s1 = (sx as i32 - z1 as i32) as i16;
            z1 = sx;
            let mut l_s2 = (s1 as i32) << 15;
            let msp = (l_z2 >> 15) as i16;
            let lsp = l_z2.wrapping_sub((msp as i32) << 15) as i16;
            l_s2 = l_s2.wrapping_add(mult_r(lsp as i32, 32735));
            let l_temp = (msp as i32).wrapping_mul(32735);
            l_z2 = l_add(l_temp, l_s2);
            let l_temp = l_add(l_z2, 16384);
            let msp = mult_r(mp as i32, -28180) as i16;
            mp = (l_temp >> 15) as i16;
            so[k] = add(mp as i32, msp as i32) as i16;
        }
        self.z1 = z1;
        self.l_z2 = l_z2;
        self.mp = mp;
    }

    /// 4.2.4 .. 4.2.7 LPC analysis (float, properly scaled autocorrelation).
    fn lpc_analysis(&mut self, s: &mut [i16; 160], larc: &mut [i16; 8]) {
        let mut l_acf = [0i32; 9];
        autocorrelation(s, &mut l_acf);
        reflection_coefficients(&l_acf, larc);
        transformation_to_lar(larc);
        quantization_and_coding(larc);
    }

    /// 4.2.8 .. 4.2.10 short term analysis filtering of the whole frame.
    fn short_term_analysis_filter(&mut self, larc: &[i16; 8], s: &mut [i16; 160]) {
        let cur = self.j;
        self.j ^= 1;
        let prev = self.j;
        let lar_cur = decode_lars(larc);
        self.larpp[cur] = lar_cur;
        let lar_prev = self.larpp[prev];
        for (range, kind) in SEGMENTS {
            let rp = interpolate(&lar_prev, &lar_cur, kind);
            analysis_filter(&mut self.u, &rp, &mut s[range.0..range.1]);
        }
    }

    /// 4.2.11 .. 4.2.12 long term predictor for one sub-segment. `dp` is the index of dp[0]
    /// in `dp0`; the estimate dpp is written over dp[0..40] (the C passes dpp == dp).
    fn long_term_predictor(&mut self, d: &[i16], dp: usize, e: &mut [i16; 50], nc_out: &mut i16, bc_out: &mut i16) {
        let (nc, bc) = ltp_parameters(d, &self.dp0, dp);
        *nc_out = nc as i16;
        *bc_out = bc as i16;
        let bp: i32 = match bc {
            0 => 3277,
            1 => 11469,
            2 => 21299,
            _ => 32767,
        };
        for k in 0..40 {
            let dpp = mult_r(bp, self.dp0[dp + k - nc as usize] as i32) as i16;
            self.dp0[dp + k] = dpp;
            e[5 + k] = sub(d[k] as i32, dpp as i32) as i16;
        }
    }

    // ---------------------------------------------------------------- decoder (decode.c)

    #[allow(clippy::too_many_arguments)]
    fn decoder(
        &mut self,
        larcr: &[i16; 8],
        ncr: &[i16; 4],
        bcr: &[i16; 4],
        mcr: &[i16; 4],
        xmaxcr: &[i16; 4],
        xmcr: &[i16; 52],
        s: &mut [i16; 160],
    ) {
        let mut wt = [0i16; 160];
        for j in 0..4 {
            let mut erp = [0i16; 40];
            rpe_decoding(xmaxcr[j] as i32, mcr[j] as i32, &xmcr[13 * j..13 * j + 13], &mut erp);
            self.long_term_synthesis(ncr[j] as i32, bcr[j] as i32, &erp);
            wt[j * 40..j * 40 + 40].copy_from_slice(&self.dp0[120..160]);
        }
        self.short_term_synthesis_filter(larcr, &wt, s);
        self.postprocessing(s);
    }

    /// 4.3.2 long term synthesis filtering; drp is dp0[120..160].
    fn long_term_synthesis(&mut self, ncr: i32, bcr: i32, erp: &[i16; 40]) {
        let nr = if !(40..=120).contains(&ncr) { self.nrp as i32 } else { ncr };
        self.nrp = nr as i16;
        let brp = GSM_QLB[(bcr & 3) as usize];
        for k in 0..40 {
            let drpp = mult_r(brp, self.dp0[120 + k - nr as usize] as i32) as i16;
            self.dp0[120 + k] = add(erp[k] as i32, drpp as i32) as i16;
        }
        // Update of the reconstructed short term residual dp[-120..-1].
        self.dp0.copy_within(40..160, 0);
    }

    fn short_term_synthesis_filter(&mut self, larcr: &[i16; 8], wt: &[i16; 160], s: &mut [i16; 160]) {
        let cur = self.j;
        self.j ^= 1;
        let prev = self.j;
        let lar_cur = decode_lars(larcr);
        self.larpp[cur] = lar_cur;
        let lar_prev = self.larpp[prev];
        for (range, kind) in SEGMENTS {
            let rp = interpolate(&lar_prev, &lar_cur, kind);
            let (a, b) = range;
            synthesis_filter(&mut self.v, &rp, &wt[a..b], &mut s[a..b]);
        }
    }

    /// Deemphasis, truncation and upscaling.
    fn postprocessing(&mut self, s: &mut [i16; 160]) {
        let mut msr = self.msr as i32;
        for x in s.iter_mut() {
            let tmp = mult_r(msr, 28180) as i16 as i32;
            msr = add(*x as i32, tmp);
            *x = (add(msr, msr) & 0xFFF8) as i16;
        }
        self.msr = msr as i16;
    }
}

// -------------------------------------------------------------------- LPC (lpc.c)

/// 4.2.4 autocorrelation, USE_FLOAT_MUL variant: the scaled samples go through `f32`
/// products truncated to integers, exactly as the C does.
fn autocorrelation(s: &mut [i16; 160], l_acf: &mut [i32; 9]) {
    let mut smax = 0i32;
    for &x in s.iter() {
        let t = abs(x as i32);
        if t > smax {
            smax = t;
        }
    }
    let scalauto = if smax == 0 { 0 } else { 4 - norm(smax << 16) };
    let mut fs = [0f32; 160];
    if scalauto > 0 {
        let factor = 16384 >> (scalauto - 1);
        for k in 0..160 {
            s[k] = mult_r(s[k] as i32, factor) as i16;
            fs[k] = s[k] as f32;
        }
    } else {
        for k in 0..160 {
            fs[k] = s[k] as f32;
        }
    }
    *l_acf = [0; 9];
    for i in 0..160 {
        let sl = fs[i];
        for k in 0..=i.min(8) {
            l_acf[k] = l_acf[k].wrapping_add((sl * fs[i - k]) as i32);
        }
    }
    for a in l_acf.iter_mut() {
        *a = a.wrapping_shl(1);
    }
    if scalauto > 0 {
        for x in s.iter_mut() {
            *x = ((*x as i32) << scalauto) as i16;
        }
    }
}

/// 4.2.5 Schur recursion with 16 bit arithmetic.
fn reflection_coefficients(l_acf: &[i32; 9], r: &mut [i16; 8]) {
    if l_acf[0] == 0 {
        *r = [0; 8];
        return;
    }
    let temp = norm(l_acf[0]);
    let mut acf = [0i32; 9];
    let mut p = [0i32; 9];
    let mut kk = [0i32; 9];
    for i in 0..9 {
        acf[i] = (l_acf[i].wrapping_shl(temp as u32) >> 16) as i16 as i32;
    }
    kk[1..8].copy_from_slice(&acf[1..8]);
    p.copy_from_slice(&acf);
    for n in 1..=8usize {
        let t = abs(p[1]);
        if p[0] < t {
            for x in r.iter_mut().skip(n - 1) {
                *x = 0;
            }
            return;
        }
        let mut rn = div(t, p[0]);
        if p[1] > 0 {
            rn = -rn;
        }
        r[n - 1] = rn as i16;
        if n == 8 {
            return;
        }
        let t = mult_r(p[1], rn) as i16 as i32;
        p[0] = add(p[0], t);
        for m in 1..=(8 - n) {
            let t = mult_r(kk[m], rn) as i16 as i32;
            p[m] = add(p[m + 1], t);
            let t = mult_r(p[m + 1], rn) as i16 as i32;
            kk[m] = add(kk[m], t);
        }
    }
}

/// 4.2.6 reflection coefficients to log area ratios.
fn transformation_to_lar(r: &mut [i16; 8]) {
    for x in r.iter_mut() {
        let mut t = abs(*x as i32);
        if t < 22118 {
            t >>= 1;
        } else if t < 31130 {
            t -= 11059;
        } else {
            t -= 26112;
            t <<= 2;
        }
        *x = (if *x < 0 { -t } else { t }) as i16;
    }
}

/// 4.2.7 quantization and coding of the LARs.
fn quantization_and_coding(lar: &mut [i16; 8]) {
    const P: [(i32, i32, i32, i32); 8] = [
        (20480, 0, 31, -32),
        (20480, 0, 31, -32),
        (20480, 2048, 15, -16),
        (20480, -2560, 15, -16),
        (13964, 94, 7, -8),
        (15360, -1792, 7, -8),
        (8534, -341, 3, -4),
        (9036, -1144, 3, -4),
    ];
    for (x, &(a, b, mac, mic)) in lar.iter_mut().zip(P.iter()) {
        let mut t = mult(a, *x as i32) as i16 as i32;
        t = add(t, b);
        t = add(t, 256);
        t >>= 9;
        *x = (if t > mac {
            mac - mic
        } else if t < mic {
            0
        } else {
            t - mic
        }) as i16;
    }
}

// ------------------------------------------------------------- short term (short_term.c)

/// 4.2.8 decoding of the coded log area ratios.
fn decode_lars(larc: &[i16; 8]) -> [i16; 8] {
    const P: [(i32, i32, i32); 8] = [
        (0, -32, 13107),
        (0, -32, 13107),
        (2048, -16, 13107),
        (-2560, -16, 13107),
        (94, -8, 19223),
        (-1792, -8, 17476),
        (-341, -4, 31454),
        (-1144, -4, 29708),
    ];
    let mut out = [0i16; 8];
    for i in 0..8 {
        let (b, mic, inva) = P[i];
        let mut t1 = (add(larc[i] as i32, mic) << 10) as i16 as i32;
        t1 = sub(t1, b * 2);
        t1 = mult_r(inva, t1) as i16 as i32;
        out[i] = add(t1, t1) as i16;
    }
    out
}

/// The four interpolation segments of a frame: (start, end) sample ranges and coefficient set.
const SEGMENTS: [((usize, usize), u8); 4] = [((0, 13), 0), ((13, 27), 1), ((27, 40), 2), ((40, 160), 3)];

/// 4.2.9.1 interpolation then 4.2.9.2 LARp to reflection coefficients.
fn interpolate(prev: &[i16; 8], cur: &[i16; 8], kind: u8) -> [i16; 8] {
    let mut rp = [0i16; 8];
    for i in 0..8 {
        let (p, c) = (prev[i] as i32, cur[i] as i32);
        let lar = match kind {
            0 => {
                let t = add(p >> 2, c >> 2);
                add(t, p >> 1)
            }
            1 => add(p >> 1, c >> 1),
            2 => {
                let t = add(p >> 2, c >> 2);
                add(t, c >> 1)
            }
            _ => c,
        };
        rp[i] = lar_to_rp(lar);
    }
    rp
}

fn lar_to_rp(lar: i32) -> i16 {
    let f = |t: i32| -> i32 {
        if t < 11059 {
            t << 1
        } else if t < 20070 {
            t + 11059
        } else {
            add(t >> 2, 26112)
        }
    };
    if lar < 0 {
        let t = if lar == MIN_WORD { MAX_WORD } else { -lar };
        (-f(t)) as i16
    } else {
        f(lar) as i16
    }
}

/// 4.2.10 short term analysis filtering (integer version).
fn analysis_filter(u: &mut [i16; 8], rp: &[i16; 8], s: &mut [i16]) {
    for x in s.iter_mut() {
        let mut di = *x as i32;
        let mut sav = di;
        for i in 0..8 {
            let ui = u[i] as i32;
            let rpi = rp[i] as i32;
            u[i] = sav as i16;
            let zzz = mult_r(rpi, di) as i16 as i32;
            sav = add(ui, zzz);
            let zzz = mult_r(rpi, ui) as i16 as i32;
            di = add(di, zzz);
        }
        *x = di as i16;
    }
}

/// 4.3.3 short term synthesis filtering (integer version).
fn synthesis_filter(v: &mut [i16; 9], rrp: &[i16; 8], wt: &[i16], sr: &mut [i16]) {
    for (w, out) in wt.iter().zip(sr.iter_mut()) {
        let mut sri = *w as i32;
        for i in (0..8).rev() {
            let t1 = rrp[i] as i32;
            let t2 = v[i] as i32;
            let m = (if t1 == MIN_WORD && t2 == MIN_WORD { MAX_WORD } else { ((t1 * t2 + 16384) >> 15) & 0xFFFF })
                as i16 as i32;
            sri = sub(sri, m);
            let m2 = (if t1 == MIN_WORD && sri == MIN_WORD { MAX_WORD } else { ((t1 * sri + 16384) >> 15) & 0xFFFF })
                as i16 as i32;
            v[i + 1] = add(v[i] as i32, m2) as i16;
        }
        v[0] = sri as i16;
        *out = sri as i16;
    }
}

// ------------------------------------------------------------- long term (long_term.c)

/// 4.2.11 LTP lag and gain, the properly scaled USE_FLOAT_MUL variant (`fast` = 0).
/// Returns (Nc, bc). `dp` indexes dp[0] in `dp0`; the history is dp[-120..-1].
fn ltp_parameters(d: &[i16], dp0: &[i16; 280], dp: usize) -> (i32, i32) {
    let mut dmax = 0i32;
    for &x in d.iter().take(40) {
        let t = abs(x as i32);
        if t > dmax {
            dmax = t;
        }
    }
    let temp = if dmax == 0 { 0 } else { norm(dmax << 16) };
    let scal = if temp > 6 { 0 } else { 6 - temp };

    let mut wt = [0f32; 40];
    for k in 0..40 {
        wt[k] = ((d[k] as i32) >> scal) as f32;
    }
    let mut hist = [0f32; 120]; // hist[i] = dp[i - 120]
    for i in 0..120 {
        hist[i] = dp0[dp - 120 + i] as f32;
    }

    // Cross-correlation for every lag 40..=120. The C accumulates nine lags at a time in
    // separate f32 sums, each in order k = 0..39, with one rounding per product and one per
    // sum; doing the lags one by one gives the same value for every lag, and the strict `>`
    // keeps the first maximum in increasing lag order.
    let mut l_max = 0i32;
    let mut nc = 40i32;
    for lambda in 40..=120usize {
        let mut sum = 0f32;
        for k in 0..40 {
            let e = wt[k] * hist[120 + k - lambda];
            sum += e;
        }
        if sum > l_max as f32 {
            l_max = sum as i32;
            nc = lambda as i32;
        }
    }

    l_max = l_max.wrapping_shl(1);
    l_max >>= 6 - scal;

    let mut l_power = 0i32;
    for k in 0..40 {
        let lt = (dp0[dp + k - nc as usize] as i32) >> 3;
        l_power = l_power.wrapping_add(lt * lt);
    }
    l_power = l_power.wrapping_shl(1);

    if l_max <= 0 {
        return (nc, 0);
    }
    if l_max >= l_power {
        return (nc, 3);
    }
    let t = norm(l_power);
    let r = (l_max.wrapping_shl(t as u32) >> 16) as i16 as i32;
    let s = (l_power.wrapping_shl(t as u32) >> 16) as i16 as i32;
    let mut bc = 0;
    while bc <= 2 {
        if r <= gsm_mult(s, GSM_DLB[bc]) {
            break;
        }
        bc += 1;
    }
    (nc, bc as i32)
}

// ------------------------------------------------------------------- RPE (rpe.c)

/// 4.2.13 .. 4.2.17 RPE encoding. `e` is the 50-entry work array: the residual lives in
/// e[5..45] on entry and the reconstructed long term residual replaces it on exit.
fn rpe_encoding(e: &mut [i16; 50], xmaxc: &mut i16, mc: &mut i16, xmc: &mut [i16; 13]) {
    let mut x = [0i16; 40];
    weighting_filter(e, &mut x);
    let (xm, m) = rpe_grid_selection(&x);
    *mc = m as i16;
    let (mant, exp, xmaxc_v) = apcm_quantization(&xm, xmc);
    *xmaxc = xmaxc_v as i16;
    let mut xmp = [0i16; 13];
    apcm_inverse_quantization(xmc, mant, exp, &mut xmp);
    let mut ep = [0i16; 40];
    rpe_grid_positioning(m, &xmp, &mut ep);
    e[5..45].copy_from_slice(&ep);
}

/// 4.2.13 weighting filter (11 taps, H[2] = H[8] = 0 skipped as in the C).
fn weighting_filter(e: &[i16; 50], x: &mut [i16; 40]) {
    for k in 0..40 {
        let t = |i: usize, h: i32| e[k + i] as i32 * h;
        let l_result = 8192 >> 1;
        let sum = t(0, -134)
            + t(1, -374)
            + t(3, 2054)
            + t(4, 5741)
            + t(5, 8192)
            + t(6, 5741)
            + t(7, 2054)
            + t(9, -374)
            + t(10, -134);
        let l_result = (l_result + sum) >> 13;
        x[k] = l_result.clamp(MIN_WORD, MAX_WORD) as i16;
    }
}

/// 4.2.14 RPE grid selection: returns the 13 down-sampled values and the grid Mc.
fn rpe_grid_selection(x: &[i16; 40]) -> ([i16; 13], i32) {
    let mut em = 0i32;
    let mut mc = 0i32;
    for m in 0..4usize {
        let mut l_result = 0i32;
        for i in 0..13usize {
            let l_temp = (x[m + 3 * i] as i32) >> 2;
            l_result += l_temp * l_temp;
        }
        l_result <<= 1;
        if m == 0 || l_result > em {
            // For m = 0 the C starts from EM = L_result unconditionally.
            if m == 0 {
                em = l_result;
            } else {
                mc = m as i32;
                em = l_result;
            }
        }
    }
    let mut xm = [0i16; 13];
    for i in 0..13 {
        xm[i] = x[mc as usize + 3 * i];
    }
    (xm, mc)
}

/// 4.2.15 xmaxc to exponent and mantissa.
fn xmaxc_to_exp_mant(xmaxc: i32) -> (i32, i32) {
    let mut exp = 0i32;
    if xmaxc > 15 {
        exp = (xmaxc >> 3) - 1;
    }
    let mut mant = xmaxc - (exp << 3);
    if mant == 0 {
        exp = -4;
        mant = 7;
    } else {
        while mant <= 7 {
            mant = mant << 1 | 1;
            exp -= 1;
        }
        mant -= 8;
    }
    (exp, mant)
}

/// 4.2.15 APCM quantization: fills xMc, returns (mant, exp, xmaxc).
fn apcm_quantization(xm: &[i16; 13], xmc: &mut [i16; 13]) -> (i32, i32, i32) {
    let mut xmax = 0i32;
    for &v in xm.iter() {
        let t = abs(v as i32);
        if t > xmax {
            xmax = t;
        }
    }
    let mut exp = 0i32;
    let mut temp = xmax >> 9;
    let mut itest = 0i32;
    for _ in 0..=5 {
        itest |= (temp <= 0) as i32;
        temp >>= 1;
        if itest == 0 {
            exp += 1;
        }
    }
    let temp = exp + 5;
    let xmaxc = add(xmax >> temp, exp << 3);
    let (exp, mant) = xmaxc_to_exp_mant(xmaxc);
    let temp1 = 6 - exp;
    let temp2 = GSM_NRFAC[mant as usize];
    for i in 0..13 {
        let mut t = ((xm[i] as i32) << temp1) as i16 as i32;
        t = mult(t, temp2) as i16 as i32;
        t >>= 12;
        xmc[i] = (t + 4) as i16;
    }
    (mant, exp, xmaxc)
}

/// 4.2.16 APCM inverse quantization.
fn apcm_inverse_quantization(xmc: &[i16], mant: i32, exp: i32, xmp: &mut [i16; 13]) {
    let temp1 = GSM_FAC[mant as usize];
    let temp2 = sub(6, exp);
    let temp3 = asl(1, sub(temp2, 1));
    for i in 0..13 {
        let t = (((xmc[i] as i32) << 1) - 7) as i16 as i32;
        let t = (t << 12) as i16 as i32;
        let t = mult_r(temp1, t) as i16 as i32;
        let t = add(t, temp3);
        xmp[i] = asr(t, temp2) as i16;
    }
}

/// 4.2.17 RPE grid positioning: ep[Mc + 3i] = xMp[i], zeros elsewhere (Mc in 0..=3).
fn rpe_grid_positioning(mc: i32, xmp: &[i16; 13], ep: &mut [i16; 40]) {
    *ep = [0; 40];
    let mc = (mc & 3) as usize;
    for i in 0..13 {
        ep[mc + 3 * i] = xmp[i];
    }
}

/// Decoder side: xmaxc and the 13 coded samples to the 40 residual samples.
fn rpe_decoding(xmaxcr: i32, mcr: i32, xmcr: &[i16], erp: &mut [i16; 40]) {
    let (exp, mant) = xmaxc_to_exp_mant(xmaxcr);
    let mut xmp = [0i16; 13];
    apcm_inverse_quantization(xmcr, mant, exp, &mut xmp);
    rpe_grid_positioning(mcr, &xmp, erp);
}

// ---------------------------------------------------------------- frame packing

/// Parameter bit widths in frame order after the 4-bit magic: LARc, then per sub-segment
/// Nc, bc, Mc, xmaxc and the 13 xMc.
const LAR_BITS: [u32; 8] = [6, 6, 5, 5, 4, 4, 3, 3];

struct BitWriter<'a> {
    out: &'a mut [u8; 33],
    pos: usize,
}

impl BitWriter<'_> {
    fn put(&mut self, value: i32, bits: u32) {
        for b in (0..bits).rev() {
            let bit = ((value >> b) & 1) as u8;
            let byte = self.pos >> 3;
            let shift = 7 - (self.pos & 7);
            self.out[byte] = (self.out[byte] & !(1 << shift)) | (bit << shift);
            self.pos += 1;
        }
    }
}

struct BitReader<'a> {
    inp: &'a [u8; 33],
    pos: usize,
}

impl BitReader<'_> {
    fn get(&mut self, bits: u32) -> i16 {
        let mut v = 0i32;
        for _ in 0..bits {
            let bit = (self.inp[self.pos >> 3] >> (7 - (self.pos & 7))) & 1;
            v = (v << 1) | bit as i32;
            self.pos += 1;
        }
        v as i16
    }
}

fn pack(
    larc: &[i16; 8],
    nc: &[i16; 4],
    bc: &[i16; 4],
    mc: &[i16; 4],
    xmaxc: &[i16; 4],
    xmc: &[i16; 52],
    frame: &mut [u8; 33],
) {
    let mut w = BitWriter { out: frame, pos: 0 };
    w.put(GSM_MAGIC as i32, 4);
    for i in 0..8 {
        w.put(larc[i] as i32, LAR_BITS[i]);
    }
    for j in 0..4 {
        w.put(nc[j] as i32, 7);
        w.put(bc[j] as i32, 2);
        w.put(mc[j] as i32, 2);
        w.put(xmaxc[j] as i32, 6);
        for i in 0..13 {
            w.put(xmc[13 * j + i] as i32, 3);
        }
    }
}

fn unpack(
    frame: &[u8; 33],
    larc: &mut [i16; 8],
    nc: &mut [i16; 4],
    bc: &mut [i16; 4],
    mc: &mut [i16; 4],
    xmaxc: &mut [i16; 4],
    xmc: &mut [i16; 52],
) {
    let mut r = BitReader { inp: frame, pos: 4 };
    for i in 0..8 {
        larc[i] = r.get(LAR_BITS[i]);
    }
    for j in 0..4 {
        nc[j] = r.get(7);
        bc[j] = r.get(2);
        mc[j] = r.get(2);
        xmaxc[j] = r.get(6);
        for i in 0..13 {
            xmc[13 * j + i] = r.get(3);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SINE: [i32; 64] = [
        0, 98, 195, 290, 383, 471, 556, 634, 707, 773, 831, 882, 924, 957, 981, 995, 1000, 995, 981, 957, 924, 882,
        831, 773, 707, 634, 556, 471, 383, 290, 195, 98, 0, -98, -195, -290, -383, -471, -556, -634, -707, -773, -831,
        -882, -924, -957, -981, -995, -1000, -995, -981, -957, -924, -882, -831, -773, -707, -634, -556, -471, -383,
        -290, -195, -98,
    ];

    /// The golden input: 8000 samples (one second at 8 kHz).
    /// n-th sample: 8 * SINE[(3n) & 63] + 4 * SINE[(11n) & 63] + noise, where noise is
    /// ((state >> 16) & 0x7FF) - 1024 and state is the u32 LCG state = state * 1103515245 +
    /// 12345 (wrapping) started at 1 and advanced once per sample before use; from n = 4000
    /// the sum is doubled; n in 6000..6320 is digital silence; from n = 7200 the sum is
    /// multiplied by 4 and clipped to the i16 range.
    fn test_input() -> Vec<i16> {
        let mut state = 1u32;
        let mut v = Vec::with_capacity(8000);
        for n in 0..8000usize {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let noise = ((state >> 16) & 0x7FF) as i32 - 1024;
            let mut s = SINE[(n * 3) & 63] * 8 + SINE[(n * 11) & 63] * 4 + noise;
            if n >= 4000 {
                s *= 2;
            }
            if (6000..6320).contains(&n) {
                s = 0;
            }
            if n >= 7200 {
                s = (s * 4).clamp(-32768, 32767);
            }
            v.push(s as i16);
        }
        v
    }

    fn golden_i16(bytes: &[u8]) -> Vec<i16> {
        bytes.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
    }

    /// Runs `passes` encode+decode passes per block on one state, like the plugin.
    fn run(passes: usize) -> (Vec<u8>, Vec<i16>) {
        let input = test_input();
        let mut g = Gsm::new();
        let mut frames = Vec::new();
        let mut decoded = Vec::new();
        for block in input.chunks_exact(160) {
            let mut src = [0i16; 160];
            src.copy_from_slice(block);
            let mut dst = [0i16; 160];
            for p in 0..passes {
                let mut frame = [0u8; 33];
                let inp = if p == 0 { src } else { dst };
                g.encode(&inp, &mut frame);
                frames.extend_from_slice(&frame);
                g.decode(&frame, &mut dst);
            }
            decoded.extend_from_slice(&dst);
        }
        (frames, decoded)
    }

    #[test]
    fn one_pass_matches_the_c_reference() {
        let (frames, decoded) = run(1);
        let gf: &[u8] = include_bytes!("../../tests/data/vinyllofi/gsm/frames.bin");
        let gd = golden_i16(include_bytes!("../../tests/data/vinyllofi/gsm/decoded.i16"));
        assert_eq!(gf.len() / 33, 50);
        assert_eq!(gd.len(), 8000);
        assert_eq!(frames.len(), gf.len());
        for (i, (a, b)) in frames.chunks(33).zip(gf.chunks(33)).enumerate() {
            assert_eq!(a, b, "frame {i}");
        }
        for (i, (a, b)) in decoded.iter().zip(gd.iter()).enumerate() {
            assert_eq!(a, b, "decoded sample {i}");
        }
    }

    #[test]
    fn second_pass_matches_the_c_reference() {
        let (frames, decoded) = run(2);
        let gf: &[u8] = include_bytes!("../../tests/data/vinyllofi/gsm/frames2.bin");
        let gd = golden_i16(include_bytes!("../../tests/data/vinyllofi/gsm/decoded2.i16"));
        assert_eq!(gf.len() / 33, 100);
        assert_eq!(frames.len(), gf.len());
        for (i, (a, b)) in frames.chunks(33).zip(gf.chunks(33)).enumerate() {
            assert_eq!(a, b, "frame {i}");
        }
        for (i, (a, b)) in decoded.iter().zip(gd.iter()).enumerate() {
            assert_eq!(a, b, "decoded sample {i}");
        }
    }

    #[test]
    fn reset_equals_new_and_bad_frame_is_refused() {
        let input = test_input();
        let mut src = [0i16; 160];
        src.copy_from_slice(&input[..160]);
        let mut a = Gsm::new();
        let mut f1 = [0u8; 33];
        a.encode(&src, &mut f1);
        a.encode(&src, &mut [0u8; 33]);
        a.reset();
        let mut f2 = [0u8; 33];
        a.encode(&src, &mut f2);
        assert_eq!(f1, f2);

        let mut bad = f1;
        bad[0] = (bad[0] & 0x0F) | 0x00;
        let mut out = [1234i16; 160];
        let mut g = Gsm::default();
        g.decode(&bad, &mut out);
        assert!(out.iter().all(|&x| x == 1234));
    }
}
