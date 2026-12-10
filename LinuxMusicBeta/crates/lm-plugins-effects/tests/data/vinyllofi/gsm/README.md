Golden data for `src/vinyl_lofi/gsm.rs`, produced by the C reference (libgsm from
`legado/plugins/LadspaEffect/swh/ladspa/gsm/`) compiled as the swh build compiles it
(`-O2 -DNDEBUG -fPIC -DPIC`, private.h defaults: SASR, USE_FLOAT_MUL, FAST, WAV49 defined;
gsm_create defaults, so the run-time `fast` and `wav_fmt` options are 0).

Input: 8000 samples at 8 kHz (50 frames), an integer formula documented in the test
`test_input` of gsm.rs (also reproduced by the harness `gen.c`).

Harness command lines (S = the gsm source directory above):

    cc -O2 -o gen gen.c && ./gen in.i16
    cc -O2 -g -DNDEBUG -fPIC -DPIC -w -I$S -o run run.c $S/add.c $S/code.c $S/decode.c \
       $S/gsm_create.c $S/gsm_decode.c $S/gsm_destroy.c $S/gsm_encode.c $S/gsm_option.c \
       $S/long_term.c $S/lpc.c $S/preprocess.c $S/rpe.c $S/short_term.c $S/table.c
    ./run in.i16 p1 1      # one encode+decode pass per block
    ./run in.i16 p2 2      # two passes per block (second encodes the first's output), one handle

Files: frames.bin (50 x 33 bytes, p1_frames.bin), decoded.i16 (8000 little-endian i16,
p1_decoded.i16), frames2.bin (100 x 33 bytes, block-major: pass 1 then pass 2 of each block,
p2_frames.bin), decoded2.i16 (final output of pass 2, p2_decoded.i16).
