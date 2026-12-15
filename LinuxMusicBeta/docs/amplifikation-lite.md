# Amplifikation Lite and Kuassa Lite

Two plugins share the amp measured from Kuassa's Amplifikation Lite (crate `lm-plugins-amplifikation`):

- `amplifikation`: the measured model as it was ported. Its samples are the legacy's to the float's last bits
  (`tests/ab.rs`, -90 dBFS null). It does not change.
- `kuassa-lite`: the same amp (parameters `input`, `gain`, `bass`, `middle`, `treble`, `presence`, `volume`, fields
  `channel`, `cabinet`, `ir`, the same rack face) on a lighter variant of the model, `AmpLiteDsp::lite`. It accepts a
  small loss of fidelity for less CPU. It reports the same latency as the original.

The three channel-fixed pedals (`kuassa-clean`, `kuassa-rhythm`, `kuassa-lead`) were removed: the channel is a field
of the amp.

## Where the original's time went

Profiled with throwaway timers on each part alone (48 kHz, 4 s of signal, blocks of 256, percent of one core), against
3.3 % for the whole model on the rhythm channel (the plugin costs 3.4 % in `plugin_costs`):

| part | alone |
|---|---|
| oversampling down filter, 192 taps, per stage (two stages; three on lead) | 0.58 % |
| oversampling up filter (4 phases of 48 taps), both stages | about 0.7 % together (the remainder: its loop could not be timed alone, the compiler dropped it) |
| the built-in cabinet's 256-tap head (serial f32 sum) | 0.60 % |
| the 160-tap decimation FIR between the stages (serial f64) | 0.36 % |
| the curves' `asinh` and table reads, per stage (4 per sample) | 0.11 % |
| the flux `tanh`, 4 per sample | 0.06 % |
| power-amp FIR (4096 taps) and cabinet tail, partitioned FFT | 0.08 % and 0.06 % |
| six biquads and the tone stack | 0.07 % and 0.01 % |

At engine rates other than 48 kHz the two libsamplerate converters (Medium) add about 0.7 points of a core.

The cost was latency-bound dot products, not arithmetic: every sum was one long dependency chain.

## What Lite changes

All of it on the same tables and the same filters (no copy of a table but the f32 layouts of the oversampling prototype):

- the oversampling filters, the decimation FIR and the cabinet head are 8-lane f32 dot products over double-ring
  histories (no history shifting);
- `asinh` of the curves is an exponent plus an odd series of the mantissa (error below 1e-10), with no libm call and no
  branches;
- the output transformer's flux (rhythm, lead) evaluates its `tanh` once per sample instead of four times; the clean
  channel has no flux term and skips it;
- tried and refused: cutting the oversampling prototype (160 taps: -54 dB ESR, 128: -45 dB), the power-amp response
  to 2048 taps and the cabinet to 1024 (-54 dB), and the Fastest converter at 44.1 kHz (about 2.6x instead of 2.2x
  at -27 dB worst case, with the cabinet off): the fidelity cost far more than the little they saved.

No allocation on the audio thread; the tables are built in `new()` (the contract tests' allocation trap passes).

## Measured

Percent of one core, stereo, blocks of 256, default state, best of 8 runs of 2 s on a guitar signal
(`cargo test --release -p lm-plugins-amplifikation --test lite_ab -- --ignored --nocapture`):

| rate | channel | original | Kuassa Lite | ratio |
|---|---|---|---|---|
| 48 kHz | clean | 3.15 % | 1.10 % | 2.87x |
| 48 kHz | rhythm | 3.15 % | 1.11 % | 2.84x |
| 48 kHz | lead | 4.14 % | 1.51 % | 2.74x |
| 44.1 kHz | clean | 3.85 % | 1.79 % | 2.15x |
| 44.1 kHz | rhythm | 3.92 % | 1.82 % | 2.16x |
| 44.1 kHz | lead | 4.79 % | 2.19 % | 2.18x |

At 44.1 kHz the converters (the same libsamplerate Medium as the original, kept for fidelity) are about 0.7 points of
the Lite's 1.8 %. The Fastest converter (`CONVERTER_LITE` in `lib.rs`) would bring it to about 2.6x, at -27 dB ESR on
rhythm with the cabinet off (-36 dB with it on): not taken. The timings came from a machine under load, so they are
noisy by a few percent.

Deviation from the original (`tests/lite_ab.rs`, 4 s of plucked notes and chords with noise, error-to-signal ratio in dB
and the largest sample difference in dB under the original's peak), worst of 9 states per channel (default, cabinet off,
INPUT 1.0 and 0.05, GAIN 1.0 and 0.05, INPUT and GAIN at 1.0, every knob at 1.0, scooped with presence at 1.0), the same
at 48 kHz and 44.1 kHz:

| channel | worst ESR | worst max | default state ESR |
|---|---|---|---|
| clean | -128 dB | -117 dB | -129 dB |
| rhythm | -66 dB (cabinet off) | -56 dB | -72 dB |
| lead | -65 dB (cabinet off) | -56 dB | -70 dB |

The clean channel differs only by f32 rounding. Rhythm and lead differ by the once-per-sample flux `tanh`. The test
asserts these numbers with 5 dB of margin.

## Chave LOW LATENCY (15/12)

Os dois plugins (`amplifikation` e `kuassa-lite`) têm o campo `lowLatency` (`off` por padrão; a versão do estado sobe para
2, com o `upgrade` que põe `off` nos estados antigos). Desligada, o som é idêntico bit a bit ao de antes (hashes de dez
renders no teste `low_latency_off_is_the_old_sound`; o `tests/ab.rs` e o `lite_ab.rs` não mudaram). Ligada, o modelo e
as curvas são os mesmos e os filtros lineares perdem o atraso (`AmpLiteDsp::with_options`, `src/minphase.rs`):

- o protótipo de sobreamostragem (192 taps, fase linear: 48 quadros por estágio, 96 no total, 144 no lead) vira de fase
  mínima, pelo método cepstral, com os mesmos 192 taps (cortar para 128 já levava a banda de rejeição de -80 para -40 dB);
- o FIR de decimação entre os estágios (160 taps, atraso de 34) e a resposta do amplificador de potência (4096 taps,
  atraso de 77) viram de fase mínima com a mesma magnitude;
- a convolução particionada da resposta de potência (um bloco de 256 quadros de atraso) ganha os primeiros 256 taps como
  soma direta, como o gabinete embutido já tinha: sem perda nenhuma (ESR -107 a -130 dB contra o desligado, alinhado), são
  256 quadros a menos. O gabinete externo (`ext`) ganha o mesmo: seu bloco de 256 quadros some.

Latência anunciada (48 kHz, quadros e ms): desligada 448 (9,3 ms; lead 496, 10,3 ms); ligada 14 (0,29 ms) na clean, 16
(0,33 ms) na rhythm, 19 (0,40 ms) no lead. O que um impulso mostra (atraso de grupo de 80 Hz a 5 kHz, gabinete desligado):
desligada 460,3 / 460,1 / 507,6 (a lista de 448 está 12 a 14 quadros curta, porque a resposta de potência atrasa 77 e não
os 64 contados; não mudei o número desligado, o teste de comportamento o fixa), ligada 13,0 / 12,1 / 17,9 (o teste exige
até 5 quadros de diferença do anunciado). Com o gabinete interno ligado o impulso mostra uns 42 a 55 quadros a mais nos
dois modos: é a resposta do próprio gabinete, que a convenção do plugin não conta.

O que se perde (medido com um sinal de guitarra de 3 s, notas e acordes, alinhado pelo melhor atraso; `tests/low_latency.rs`
imprime a tabela): a fase. A forma de onda deixa de bater (ESR entre -4 e +2 dB, sem sentido como medida: os filtros
mudaram de fase, não de magnitude) e a resposta de pequeno sinal tem a mesma magnitude (clean: diferença abaixo de 0,01 dB;
rhythm e lead até 1,1 dB abaixo de 1 kHz, porque as curvas reagem à fase). Níveis por banda da saída, ligada menos
desligada, de 100 Hz a 6 kHz: no máximo 0,3 dB (limite do teste 0,6); 6 a 10 kHz: 0,4 dB; 10 a 14 kHz: até 3,3 dB; 14 a 18
kHz: até 6,0 dB. Essas duas bandas altas são o que muda de verdade, o conteúdo de distorção e dobras acima de 10 kHz, que
depende da fase com que o sinal chega à curva. Com o gabinete interno, essas bandas estão 53 a 114 dB abaixo da banda mais
alta: inaudível. Com o gabinete desligado (a pior situação, rhythm com todos os botões em 1) elas estão a -22 e -27 dB e
ligada fica -1,5 e -6,0 dB mais baixa. Testado e descartado: manter o FIR de decimação ou a sobreamostragem como estão (as
duas mudam as bandas altas de qualquer jeito, em até 8 dB, e custam 34 a 96 quadros).

CPU (estéreo, 48 kHz, % de um núcleo, melhor de 8 execuções de 2 s, máquina quieta; `-- --ignored --nocapture`):
amplifikation clean 3,7 desligada e 3,8 ligada, rhythm 3,7 e 3,8, lead 4,8 e 4,8; kuassa-lite clean 1,5 e 1,6, rhythm 1,5
e 1,6, lead 1,9 e 2,0. A chave NÃO baixa a CPU nestes dois (sobe 2 a 7 %: os 256 taps da soma direta custam um pouco
mais que a primeira partição da FFT); o ganho é só de latência.

Outras taxas de amostragem: quando a engine não roda a 48 kHz, os dois conversores (libsamplerate, Medium) entram, e a
latência anunciada soma a almofada de 256 quadros do FIFO e os atrasos dos conversores. A almofada não depende do modo, então
a 44,1 kHz a latência ligada é 273 quadros no lead (6,2 ms; desligada 712, 16,1 ms) e fica acima dos 3 ms. A almofada é
de 256 por herança do legado; as medidas mostram folga (a 44,1 kHz o FIFO nunca desce de 163 quadros depois do
início), então ela poderia cair para uns 100 a 120, mas isso depende da taxa e não foi mudado aqui.

Face: a chave ainda não tem alavanca; os painéis são `crates/lm-gui-plugins/src/panels/amplifikation.rs` e
`crates/lm-gui-plugins/src/panels/rack/amplifikation.rs` (o `kuassa-lite` usa o mesmo painel de rack, `LITE_FACE`).
