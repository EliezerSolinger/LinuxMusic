# Limitador de pico abaixo de ~21,3 kHz: causa, correcao e evidencia

## Causa

`crates/lm-plugins-effects/src/peak_limiter.rs`:

- `Dims::look` (linha 199) calcula o look-ahead como `max(round(1,5 ms x taxa), LOOK_MIN)`, com `LOOK_MIN = 32` (linha 154).
- O atraso do detector e `TAPS / 2 = 32` (`Dims::detector_delay`).
- Em `PeakLimiter::new`, `seen: vec![ceiling; look - delay]` (linha 519) fica com tamanho `look - delay`. Abaixo de ~21,3 kHz o look-ahead e 32, igual ao atraso do detector, entao o historico de tetos tem **tamanho zero**.
- Em `process`, a linha 577 lia `self.seen[self.sp]` sem checar: indice fora do vetor (panico, `index out of bounds: the len is 0 but the index is 0`). Se a leitura passasse, a linha seguinte faria `% self.seen.len()` por zero.

O limite de 22,05 kHz em `tools/clap-master/src/engine.rs` era o contorno desse mesmo bug.

## Correcao

`crates/lm-plugins-effects/src/peak_limiter.rs:576-587` (dentro de `process`): quando `self.seen` esta vazio, o teto lido e o teto deste instante (`self.ceiling`), que e exatamente o que o historico de tamanho `look - delay` daria com zero amostras de espera. Quando o historico existe, o codigo e o mesmo de antes (mesmas operacoes, mesma ordem).

Em 44,1 kHz e 48 kHz o historico tem 34 e 40 amostras, entao o ramo novo nunca roda e a saida nao muda.

`tools/clap-master/src/engine.rs`: o piso de 22,05 kHz (`MIN_CHAIN_RATE`, `chain_rate`) foi removido do limitador e do maximizer (`make`); o maximizer foi verificado com teste de taxas baixas (saida finita, quatro modos).

## Evidencia

### Antes (codigo original, copia em `/tmp/claude-1000/s/826436309002/scratchpad/peak_limiter_old.rs`)

- `tests/peak_limiter_rates.rs::a_loud_sine_is_held_under_the_ceiling_at_every_rate`: FALHOU com
  `peak_limiter.rs:577:41: index out of bounds: the len is 0 but the index is 0` (saida em `/tmp/claude-1000/s/826436309002/scratchpad/before_rates.txt`).
- Os hashes de 44,1/48 kHz foram tirados desse codigo (`GOLDEN` em `tests/peak_limiter_rates.rs`), antes da mudanca.

### Depois

- `cargo test --release -p lm-plugins-effects --offline --test peak_limiter_rates`: 3 de 3 passam (o teste dos hashes em 44,1 e 48 kHz, o teste do look-ahead e o teste de 8, 16, 22,05, 32, 96 e 192 kHz).
- Picos de saida (sinal senoidal de 1,8 de amplitude, drive 24 dB, teto -1 dBFS; NaN: nenhum em todas as combinacoes):

| taxa | clean 1/2 ch | fet 1/2 ch | diode 1/2 ch |
|---|---|---|---|
| 8 kHz | -1,00 | -1,00 | -1,00 |
| 16 kHz | -1,00 | -1,00 | -1,00 |
| 22,05 kHz | -1,03 | -1,19 | -1,25 |
| 32 kHz | -1,00 | -1,13 | -1,00 |
| 96 kHz | -1,02 | -1,03 | -1,00 |
| 192 kHz | -1,01 | -1,02 | -1,19 |

  Todos abaixo do teto (-1 dBFS), com folga de 0,1 dB.

- Hashes de 44,1 e 48 kHz (3 configuracoes x 3 caracteres x 2 taxas, estereo): iguais aos do codigo original.
- Suite completa `cargo test --release -p lm-plugins-effects --offline --no-fail-fast`: 137 binarios, 2878 testes passaram, 3 falharam (ver abaixo).
- Testes de `peak_limiter` (`tests/peak_limiter.rs`): 31 de 31 passam, incluindo `the_output_never_passes_the_ceiling`, `the_wall_holds_while_the_ceiling_moves`, `the_true_peak_stays_within_a_tenth_of_a_db`, `the_gain_comes_down_before_the_peak`, `the_look_ahead_is_the_reported_latency`, `link_ties_the_two_sides`, `it_holds_at_the_extremes`, `a_moved_knob_makes_no_click`, `auto_follows_the_programme`, `the_release_follows_its_knob`, `the_stage_is_flat_and_alias_free`, entre os demais.

### Falhas que nao sao deste bug

- `chorus_family::it_matches_its_ladspa_plugin_on_every_case`: residuo `tap_defaults -84,6 dB`. O chorus nao usa o limitador.
- `graphic_eq::the_solver_is_light_enough_for_the_audio_thread`: "far too heavy", teste de tempo. O equalizador grafico nao usa o limitador.
- `vocalchain::cost`: 13 % a 19 % do nucleo contra o limite de 5 %, teste de tempo. Medido com o codigo original e com o novo, nas mesmas condicoes: 8,7 % e 10,1 % (original), 12,9 % e 9,5 % (novo). Ou seja, ja falhava antes e a variacao e do ambiente.

## Testes adicionados

- `crates/lm-plugins-effects/tests/peak_limiter_rates.rs` (novo):
  - `the_golden_output_at_44_1_and_48_khz_is_unchanged`: compara a saida em 44,1 e 48 kHz com os hashes do codigo original (o codigo antigo nao pode mais ser executado).
  - `the_look_ahead_is_at_least_the_detector_delay_at_every_rate`.
  - `a_loud_sine_is_held_under_the_ceiling_at_every_rate`: 8, 16, 22,05, 32, 96 e 192 kHz; saida finita e pico no maximo do teto (+0,1 dB).

## Clap-master

Ver a secao "Verificacao (clap-master)" abaixo.

## Verificacao (clap-master)

- `cargo test --release` em `tools/clap-master` (com o piso de 22,05 kHz tirado do limitador e do maximizer): 16 de 16 passam (8 em `tests/clap_master.rs`, 8 em `tests/ui_windows.rs`).
- `cargo check -p lm-gui --offline`: passa.
- Maximizer: teste `the_maximiser_runs_finite_at_the_low_rates` (8, 16 e 22,05 kHz, quatro modos): saida finita, sem panico. So verifica finitude, nao o teto.
- Validador CLAP (os .clap): NAO rodado. O `clap-validator` do registro local (0.0.1) e uma biblioteca sem binario, e o validador real nao esta disponivel offline. Os 5 .clap nao foram validados por host; a cobertura e a suite do clap-master.
- Picos e NaN por taxa: ver a tabela acima (8, 16, 22,05, 32, 96 e 192 kHz).
