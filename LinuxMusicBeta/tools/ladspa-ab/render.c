/* A reference renderer for A/B tests of ports: runs one LADSPA plugin offline over a file of float samples.
 *
 *   render <library.so> <label> <rate> <in.f32> <out.f32> [--list] [--keyed] [port=value ...]
 *
 * in.f32: interleaved little-endian f32 frames, as many channels as the plugin has audio inputs (a 2-in plugin reads
 * L R L R...). out.f32: the same for its audio outputs. Control inputs take their LADSPA default unless given as
 * `index=value` or `name=value` (the port's name as the plugin declares it). `--list` prints the ports and exits.
 * `--keyed`: for a Calf module that has a sidechain (key) input the LADSPA wrapper does not expose (Calf's
 * `in_count` 4 with `ins_optional` 2: the compressors, gate, limiter, envelope filter): in.f32 then has 4 channels per
 * frame (L R keyL keyR), and the key is put into the module's own input pointers 2 and 3 (found through the
 * instance: the pointer array whose first two entries are the ports just connected). Without it, those inputs stay
 * unconnected (null), as in any LADSPA host, and the module must not be set to read them.
 * Runs in blocks of 256 frames. The LADSPA ABI is declared here by hand (it is tiny and frozen since 2000), as
 * lm-sys-ladspa does; no header is needed.
 *
 * Build: cc -O2 -o render render.c -ldl   (on macOS: cc -O2 -o render render.c)
 */
#include <dlfcn.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef float LADSPA_Data;
typedef int LADSPA_Properties;
typedef int LADSPA_PortDescriptor;
typedef int LADSPA_PortRangeHintDescriptor;
typedef struct { LADSPA_PortRangeHintDescriptor HintDescriptor; LADSPA_Data LowerBound, UpperBound; } LADSPA_PortRangeHint;
typedef void *LADSPA_Handle;
typedef struct _LADSPA_Descriptor {
    unsigned long UniqueID;
    const char *Label;
    LADSPA_Properties Properties;
    const char *Name, *Maker, *Copyright;
    unsigned long PortCount;
    const LADSPA_PortDescriptor *PortDescriptors;
    const char *const *PortNames;
    const LADSPA_PortRangeHint *PortRangeHints;
    void *ImplementationData;
    LADSPA_Handle (*instantiate)(const struct _LADSPA_Descriptor *, unsigned long);
    void (*connect_port)(LADSPA_Handle, unsigned long, LADSPA_Data *);
    void (*activate)(LADSPA_Handle);
    void (*run)(LADSPA_Handle, unsigned long);
    void (*run_adding)(LADSPA_Handle, unsigned long);
    void (*set_run_adding_gain)(LADSPA_Handle, LADSPA_Data);
    void (*deactivate)(LADSPA_Handle);
    void (*cleanup)(LADSPA_Handle);
} LADSPA_Descriptor;
#define P_INPUT 0x1
#define P_OUTPUT 0x2
#define P_CONTROL 0x4
#define P_AUDIO 0x8
#define H_BOUNDED_BELOW 0x1
#define H_BOUNDED_ABOVE 0x2
#define H_SAMPLE_RATE 0x8
#define H_LOGARITHMIC 0x10
#define H_INTEGER 0x20
#define H_DEFAULT_MASK 0x3C0
#define H_DEFAULT_MINIMUM 0x40
#define H_DEFAULT_LOW 0x80
#define H_DEFAULT_MIDDLE 0xC0
#define H_DEFAULT_HIGH 0x100
#define H_DEFAULT_MAXIMUM 0x140
#define H_DEFAULT_0 0x200
#define H_DEFAULT_1 0x240
#define H_DEFAULT_100 0x280
#define H_DEFAULT_440 0x2C0

static float default_of(const LADSPA_PortRangeHint *h, float rate) {
    float lo = h->LowerBound, hi = h->UpperBound;
    if (h->HintDescriptor & H_SAMPLE_RATE) { lo *= rate; hi *= rate; }
    int lg = h->HintDescriptor & H_LOGARITHMIC;
    float v = 0;
    switch (h->HintDescriptor & H_DEFAULT_MASK) {
    case H_DEFAULT_MINIMUM: v = lo; break;
    case H_DEFAULT_LOW: v = lg ? expf(logf(lo) * 0.75f + logf(hi) * 0.25f) : lo * 0.75f + hi * 0.25f; break;
    case H_DEFAULT_MIDDLE: v = lg ? expf(logf(lo) * 0.5f + logf(hi) * 0.5f) : lo * 0.5f + hi * 0.5f; break;
    case H_DEFAULT_HIGH: v = lg ? expf(logf(lo) * 0.25f + logf(hi) * 0.75f) : lo * 0.25f + hi * 0.75f; break;
    case H_DEFAULT_MAXIMUM: v = hi; break;
    case H_DEFAULT_0: v = 0; break;
    case H_DEFAULT_1: v = 1; break;
    case H_DEFAULT_100: v = 100; break;
    case H_DEFAULT_440: v = 440; break;
    default: v = (h->HintDescriptor & H_BOUNDED_BELOW) ? lo : 0; break;
    }
    if (h->HintDescriptor & H_INTEGER) v = roundf(v);
    return v;
}

int main(int argc, char **argv) {
    if (argc < 6) { fprintf(stderr, "usage: render <lib.so> <label> <rate> <in.f32> <out.f32> [--list] [--keyed] [port=value...]\n"); return 2; }
    void *lib = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!lib) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 1; }
    const LADSPA_Descriptor *(*get)(unsigned long) = (const LADSPA_Descriptor *(*)(unsigned long))dlsym(lib, "ladspa_descriptor");
    if (!get) { fprintf(stderr, "no ladspa_descriptor\n"); return 1; }
    const LADSPA_Descriptor *d = NULL;
    for (unsigned long i = 0; (d = get(i)); i++) if (!strcmp(d->Label, argv[2])) break;
    if (!d) { fprintf(stderr, "no plugin labelled %s\n", argv[2]); return 1; }
    float rate = (float)atof(argv[3]);
    unsigned long n = d->PortCount;
    float *ctl = calloc(n, sizeof(float));
    int list = 0, keyed = 0;
    for (unsigned long p = 0; p < n; p++) ctl[p] = default_of(&d->PortRangeHints[p], rate);
    for (int a = 6; a < argc; a++) {
        if (!strcmp(argv[a], "--list")) { list = 1; continue; }
        if (!strcmp(argv[a], "--keyed")) { keyed = 1; continue; }
        char *eq = strrchr(argv[a], '=');
        if (!eq) { fprintf(stderr, "bad argument %s\n", argv[a]); return 2; }
        *eq = 0;
        char *end; long idx = strtol(argv[a], &end, 10);
        int found = 0;
        for (unsigned long p = 0; p < n; p++)
            if ((*end == 0 && (unsigned long)idx == p) || !strcmp(d->PortNames[p], argv[a])) { ctl[p] = (float)atof(eq + 1); found = 1; }
        if (!found) { fprintf(stderr, "no port %s\n", argv[a]); return 2; }
    }
    if (list) {
        for (unsigned long p = 0; p < n; p++) {
            int pd = d->PortDescriptors[p];
            const LADSPA_PortRangeHint *h = &d->PortRangeHints[p];
            printf("%lu\t%s\t%s\t%s\tmin=%g max=%g default=%g%s%s\n", p, pd & P_AUDIO ? "audio" : "control",
                   pd & P_INPUT ? "in" : "out", d->PortNames[p], h->LowerBound, h->UpperBound, ctl[p],
                   h->HintDescriptor & H_LOGARITHMIC ? " log" : "", h->HintDescriptor & H_INTEGER ? " int" : "");
        }
        return 0;
    }
    int ins = 0, outs = 0;
    for (unsigned long p = 0; p < n; p++) {
        int pd = d->PortDescriptors[p];
        if (pd & P_AUDIO) { if (pd & P_INPUT) ins++; else outs++; }
    }
    int cols = ins + (keyed ? 2 : 0);
    FILE *fi = fopen(argv[4], "rb");
    if (!fi) { perror(argv[4]); return 1; }
    fseek(fi, 0, SEEK_END);
    long frames = ftell(fi) / (long)(sizeof(float) * (cols ? cols : 1));
    fseek(fi, 0, SEEK_SET);
    float *in = calloc((size_t)frames * (cols ? cols : 1), sizeof(float));
    if (fread(in, sizeof(float), (size_t)frames * (cols ? cols : 1), fi) == 0 && frames) { fprintf(stderr, "read failed\n"); return 1; }
    fclose(fi);
    enum { B = 256 };
    float bufs[64][B];
    float *out = calloc((size_t)frames * (outs ? outs : 1), sizeof(float));
    float *chosen_before = calloc(n, sizeof(float));
    memcpy(chosen_before, ctl, n * sizeof(float));
    LADSPA_Handle hd = d->instantiate(d, (unsigned long)rate);
    int ai = 0, ao = 0;
    int in_port[64], out_port[64];
    for (unsigned long p = 0; p < n; p++) {
        int pd = d->PortDescriptors[p];
        if (pd & P_AUDIO) {
            if (pd & P_INPUT) { in_port[ai] = (int)p; d->connect_port(hd, p, bufs[ai]); ai++; }
            else { out_port[ao] = (int)p; d->connect_port(hd, p, bufs[32 + ao]); ao++; }
        } else d->connect_port(hd, p, &ctl[p]);
    }
    (void)in_port; (void)out_port;
    if (keyed) {
        if (ins != 2) { fprintf(stderr, "--keyed wants a plugin with two audio inputs\n"); return 2; }
        /* the module's input pointer array: in the instance (a few words in), the array whose first two entries are
           the buffers connected above */
        float **arr = NULL;
        for (int w = 5; w < 12 && !arr; w++) { /* (after the vptr, module, metadata, ladspa pointers and the bool) */
            float **cand = ((float ***)hd)[w];
            if ((unsigned long)cand > 4096 && ((unsigned long)cand & 7) == 0 && cand[0] == bufs[0] && cand[1] == bufs[1]) arr = cand;
        }
        if (!arr) { fprintf(stderr, "cannot find the module's input pointers\n"); return 1; }
        arr[2] = bufs[2];
        arr[3] = bufs[3];
    }
    /* Some plugins (Calf) write each control's default into its location when it is connected: put the chosen
       values back after connecting */
    {
        if (d->activate) d->activate(hd);
        memcpy(ctl, chosen_before, n * sizeof(float));
        free(chosen_before);
    }
    for (long f = 0; f < frames; f += B) {
        long m = frames - f < B ? frames - f : B;
        for (int c = 0; c < cols; c++) for (long i = 0; i < m; i++) bufs[c][i] = in[(f + i) * cols + c];
        d->run(hd, (unsigned long)m);
        for (int c = 0; c < outs; c++) for (long i = 0; i < m; i++) out[(f + i) * outs + c] = bufs[32 + c][i];
    }
    if (d->deactivate) d->deactivate(hd);
    d->cleanup(hd);
    FILE *fo = fopen(argv[5], "wb");
    fwrite(out, sizeof(float), (size_t)frames * (outs ? outs : 1), fo);
    fclose(fo);
    fprintf(stderr, "%s: %ld frames, %d in, %d out\n", d->Name, frames, ins, outs);
    return 0;
}
