/* A per-note driver for the cmt `organ` LADSPA plugin (one copy = one voice), for the A/B tests of the native port.

 *   organ-drive <cmt.so> <rate> <out.f32> <frames:gate:freq:velocity>... [index=value ...]

 Each segment runs `frames` samples with the gate, frequency and velocity given (gate > 0 is on), in blocks of 256
 frames (the last block of a segment is shorter), so a control change takes effect at a block boundary, as in any
 LADSPA host. The other control ports take the values given as `index=value` (the port index as the plugin declares
 it: 4 Brass, 5 Flute, 6 Reed, 7..12 the harmonics 16', 8', 5 1/3', 4', 2 2/3', 2', 13..16 the low envelope (attack,
 decay, sustain, release), 17..20 the high one); the rest keep the LADSPA default (0). Output: mono f32.

 Note: the port names in organ.cpp are swapped against the code: port 5 is named "Reed" but the code reads it as the
 flute switch, and port 6 is named "Flute" but drives the reed table. Indices are used here for that reason.

 Build: cc -O2 -o organ-drive organ-drive.c -ldl   (on macOS: cc -O2 -o organ-drive organ-drive.c)
 */
#include <dlfcn.h>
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

#define BLOCK 256
#define MAX_SEG 4096

int main(int argc, char **argv) {
    if (argc < 5) {
        fprintf(stderr, "usage: organ-drive <cmt.so> <rate> <out.f32> <frames:gate:freq:velocity>... [index=value...]\n");
        return 2;
    }
    void *lib = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!lib) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 1; }
    const LADSPA_Descriptor *(*get)(unsigned long) =
        (const LADSPA_Descriptor *(*)(unsigned long))dlsym(lib, "ladspa_descriptor");
    if (!get) { fprintf(stderr, "no ladspa_descriptor\n"); return 1; }
    const LADSPA_Descriptor *d = NULL;
    for (unsigned long i = 0; (d = get(i)); i++) if (!strcmp(d->Label, "organ")) break;
    if (!d) { fprintf(stderr, "no plugin labelled organ\n"); return 1; }

    float rate = (float)atof(argv[2]);
    unsigned long n = d->PortCount;
    float *ctl = calloc(n, sizeof(float));

    static long seg_frames[MAX_SEG];
    static float seg_gate[MAX_SEG], seg_freq[MAX_SEG], seg_vel[MAX_SEG];
    int segs = 0;
    long total = 0;
    for (int a = 4; a < argc; a++) {
        if (strchr(argv[a], '=') && !strchr(argv[a], ':')) {
            char *eq = strchr(argv[a], '=');
            *eq = 0;
            unsigned long idx = strtoul(argv[a], NULL, 10);
            if (idx >= n) { fprintf(stderr, "no port %s\n", argv[a]); return 2; }
            ctl[idx] = (float)atof(eq + 1);
            continue;
        }
        if (segs >= MAX_SEG) { fprintf(stderr, "too many segments\n"); return 2; }
        long f; float g, fr, v;
        if (sscanf(argv[a], "%ld:%f:%f:%f", &f, &g, &fr, &v) != 4) {
            fprintf(stderr, "bad segment %s\n", argv[a]);
            return 2;
        }
        seg_frames[segs] = f; seg_gate[segs] = g; seg_freq[segs] = fr; seg_vel[segs] = v;
        total += f;
        segs++;
    }
    float *out = calloc((size_t)total, sizeof(float));

    LADSPA_Handle hd = d->instantiate(d, (unsigned long)rate);
    /* the ports the plugin reads: audio out and the controls, each in its own slot */
    float out_slot[BLOCK];
    d->connect_port(hd, 0, out_slot);
    float gate = 0, freq = 0, vel = 0;
    d->connect_port(hd, 1, &gate);
    d->connect_port(hd, 2, &vel);
    d->connect_port(hd, 3, &freq);
    for (unsigned long p = 4; p < n; p++) d->connect_port(hd, p, &ctl[p]);
    if (d->activate) d->activate(hd);

    long at = 0;
    for (int s = 0; s < segs; s++) {
        gate = seg_gate[s]; freq = seg_freq[s]; vel = seg_vel[s];
        long left = seg_frames[s];
        while (left > 0) {
            long m = left < BLOCK ? left : BLOCK;
            d->run(hd, (unsigned long)m);
            memcpy(out + at, out_slot, (size_t)m * sizeof(float));
            at += m;
            left -= m;
        }
    }
    if (d->deactivate) d->deactivate(hd);
    d->cleanup(hd);

    FILE *fo = fopen(argv[3], "wb");
    if (!fo) { perror(argv[3]); return 1; }
    fwrite(out, sizeof(float), (size_t)total, fo);
    fclose(fo);
    fprintf(stderr, "%s: %ld frames, %d segments\n", d->Name, total, segs);
    return 0;
}
