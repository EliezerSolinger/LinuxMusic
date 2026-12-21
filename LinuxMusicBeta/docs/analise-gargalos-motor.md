# Analise de gargalos do motor (lado nao-UI)

Escopo: lm-session, lm-dsp, lm-render, lm-port, lm-remote (wire/server/client), lm-io, lm-sampler, lm-plugin-host, lm-sys-*, lm-plugins-*.
Nenhum arquivo existente foi alterado. O unico codigo novo e o harness `tools/perf-probe/` (crate fora do workspace, com `[workspace]` proprio, dependencias por caminho).

## Como foi medido (e o que isso vale)

- Maquina: Intel i7-3612QM 2,1 GHz (4 nucleos, 8 threads), 11,5 GB de RAM. **Maquina compartilhada**: outro agente compilava em paralelo; `uptime` durante as medicoes marcou load average de 8 a 24. Todo tempo absoluto abaixo esta inflado e ruidoso. Para cada medida ha mediana e minimo/maximo (7 a 9 repeticoes, ou 3 a 5 execucoes do processo). Valores relativos (um plugin contra outro) sao mais confiaveis que absolutos.
- Build: `CARGO_TARGET_DIR=/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/target-perf cargo build --release --offline` dentro de `tools/perf-probe` (perfil release, thin LTO, `debug=0`). Binario: `$CARGO_TARGET_DIR/release/perf-probe`.
- Modos do probe: `plugins`, `dsp`, `telemetry`, `clone`, `session N`, `remote N`, `idle`, `kit KEY`, `reopen N`. Variavel `PROBE_WORKERS=n` muda `SessionConfig.workers`.
- Alocacao: o probe instala `lm_sys_memtrap::Trap` como allocator global (conta bytes pedidos na thread). Ressalva: a chamada `Bench::run` aloca um `Vec` de referencias por bloco (`outputs*16` bytes); esse valor foi subtraido. Uma alocacao menor que isso por bloco ficaria escondida.
- Nao medido: tudo que exige perf/sudo, a CPU fraca (AMD E1-1200 do Acer), `lm-headless serve` como processo separado, GPU/UI.

## 1. Seguranca de tempo real do callback

### Caminho
`Backend` (jack.rs / alsa.rs / dummy.rs / coreaudio.rs) -> `DeviceCallback` em `lm-io/src/device.rs:194` -> `Renderer::render` em `lm-render/src/renderer.rs:626` -> `run_level` (`renderer.rs:2668`) -> `run_job` (`exec.rs`) -> `Processor::process` de cada no.

### Resultado
Por leitura (grep de `vec!`, `Vec::new`, `with_capacity`, `to_vec`, `format!`, `collect`, `clone`, `Box::new`, `String`, `.lock()`, `println`, `sleep`, `recv`) em renderer.rs, exec.rs, handoff.rs, event.rs, lead.rs, stream.rs, lookahead.rs, modulation.rs, telemetry.rs, processor.rs, device.rs, jack.rs, alsa.rs, record.rs, remote.rs, dummy.rs, edge.rs: **nenhuma alocacao, lock bloqueante, IO ou sleep por buffer no caminho normal**. Os achados fora disso:

| Local | O que e | Quando roda |
|---|---|---|
| `renderer.rs:467-521` (`Renderer::new`) | todos os `vec!`/`with_capacity` do renderer (buffers, taps, `pending`, `live`, `report.spans`) | uma vez, na criacao |
| `renderer.rs:2394,2396,2647` | `.clone()` de `Range<i64>`/`Range<u32>` | por bloco, sem heap |
| `renderer.rs:2672-2719` (`run_level`) | laco com `spin_loop()` esperando workers; saida por prazo de 1 s (`WORKER_DEADLINE`, linha 71) | por bloco, so quando ha worker ocupado |
| `exec.rs:198-215` e `exec.rs:173` | worker: ate 4096 iteracoes de spin, depois `park()` | thread worker, por nivel do grafo |
| `exec.rs:201` | `while let Err(Full)` no push do resultado | worker; laco curto |
| `renderer.rs:649,830-880,922-1010` (`install`, `swap_program`) | troca de programa; so `push` em listas de devolucao pre-alocadas; comparacao por iterador (itens R-2 e R-3 do `docs/varredura/audio-core.md` ja estao corrigidos: `renderer.rs:259` usa `sort_unstable_by_key`) | **so quando o grafo muda** |
| `lm-io/src/jack.rs:517-526` | `try_lock` do `Mutex<Engine>`; se ocupado, silencio | por ciclo, nao bloqueia |
| `lm-io/src/remote.rs:82-100` | `try_lock` do cartao remoto | por bloco, nao bloqueia |
| `lm-io/src/alsa.rs:713` | `thread::sleep(10 ms)` | **so** em recuperacao de suspend (PCM suspenso), na thread de audio |
| `panic.rs` (`report_panic`) | aloca ao reportar | so quando um plugin entra em panico |

Lacunas da leitura: `lookahead.rs` e `modulation.rs` so foram verificados por grep (sem ocorrencias fora de construtores); os plugins externos (VST3/CLAP/LV2/LADSPA) rodam em processo auxiliar (`lm-plugin-host`) com espera por `futex` com timeout (`lm-sys-ipc`), custo de troca de contexto por bloco por plugin externo: nao medido.

### Medicao de alocacao nos plugins (todos)
`perf-probe plugins`: 284 descritores (258 efeitos + 26 instrumentos; note-effects ignorados), estado padrao, 48 kHz, bloco 256. Instrumentos com acorde de 8 notas seguradas. Duas janelas sob o trap: as 20 primeiras (com notas ligando) e 20 blocos em regime. **Alocacao extra (bytes) = 0 em todos os 284, nas duas janelas.** Em C++ (NAM, Guitarix, Rubber Band) isso nao pega `new`/`malloc`; ha testes proprios com armadilha de heap C: `lm-sys-nam/tests/no_alloc.rs`, `lm-sys-guitarix/tests/no_alloc.rs`, `lm-sys-rubberband/tests/no_alloc.rs` (li, nao executei).

### lm-sys-memtrap: o que e e se detecta alocacao no callback
E um allocator global **para testes**: por thread, guarda o maior pedido e o total enquanto armado, e recusa (por unwind) um pedido acima de um teto. So e usado em `lm-session/tests/hostile_alloc.rs`, `hostile_params.rs` e `lm-io/tests/hostile_device.rs`, para impedir que um dispositivo/taxa hostil faca um plugin pedir GBs na construcao (bug "200 GB"). **Nao** detecta alocacao no callback.
A deteccao no callback e outra: `assert_no_alloc` (`contract_tests!` em `lm-plugin/src/testing/mod.rs`, `Bench::run(..., trap=true)`, `lm-sys-vst3/tests/instance.rs`, `lm-sys-jack/tests/server.rs`, `lm-io/tests/record.rs`). **Ela so existe em build debug** (o proprio `Cargo.toml` raiz diz que o release a remove; o macro tem `#[cfg(debug_assertions)]`). Em release nada vigia: a evidencia de zero alocacao vem desses testes em debug mais a minha medicao acima.

## 2. Custo por plugin

`perf-probe plugins` (CPU de uma thread; ns por bloco de 256 quadros; 100% = 5,33 ms; mediana de 7 repeticoes x 200 blocos). **Efeitos incluem ~20 us do gerador de sinal de teste** (efeito mais barato = 20 000 ns = 0,37%). Reproduzir: `perf-probe plugins [filtro]`.

Visao geral: 16 de 26 instrumentos e 35 de 258 efeitos passam de 5% de um nucleo do i7 (estado padrao); 166 efeitos passam de 1%.

Instrumentos (8 notas): xpressive 70,3% (3 751 us), monstro 57,0%, organic 40,8%, chaososc 30,3%, nes 28,1%, baixo-lm 25,4%, cmtphasemod 23,8%, watsyn 22,3%, freeboy 22,2%, sid 14,2%, tripleoscillator 12,0%, cmtanalogue 9,0%, mallets 8,4%, zyn 6,2%.
Efeitos: bd2 46,8% (circuito analogico), amplifikation 26,9%, dynacomp 24,6%, gx-ampstack 22,2%, neve1073 18,3%, ce2 15,7%, dd3 15,5%, neve1084 13,8%, emt140 13,2%, calf-equalizer30band 11,4%, gx-bossds1 10,9%, neve33609 10,2%, re201 10,0%, fairchild670 9,5%.
Reverbs: platereverb 6,3%, springreverb 3,4%, reverbsc 2,6%, roomreverbs 2,0%, calf-reverb 1,2%, gx-freeverb 1,2%. Pitch/vocoder: gx-smbpitchshift 5,9%, calf-vocoder 5,5%, granularpitchshifter 1,6%.
Spread: os minimos/maximos por plugin estao no log do probe (maioria dentro de 10%, alguns com maximo 2x a mediana por contencao da maquina).

### Convolucao (`perf-probe dsp`, 1 canal, IR sintetica, `lm-plugins-ampandir/src/convolver.rs`)
Particionamento uniforme de 256 quadros: custo linear no tamanho do IR.

| IR | particoes | ns/bloco (mediana) | % de um nucleo |
|---|---|---|---|
| 0,1 s | 19 | 34 999 | 0,66 |
| 0,5 s | 94 | 101 878 | 1,91 |
| 1 s | 188 | 150 394 | 2,82 |
| 2 s | 375 | 306 409 | 5,75 |
| 4 s | 750 | 717 295 | 13,45 |
| 8 s | 1500 | 1 534 879 | 28,78 |

Estereo dobra. Cerca de 0,96 us por particao por bloco (~1 ns por bin complexo). Memoria dos espectros do IR: 5,9 MB para 8 s mono (0,74 MB por segundo). Construcao: 34 ms para 8 s. Ja o `ampandir` padrao mede 2,5% e `gx-ir` 1,2% (IR de teste curto).

### NAM (`perf-probe dsp`, modelos de teste de `lm-sys-nam/tests/data`, 2 a 12 KB)
lstm 201 us/bloco (3,8%), wavenet 272 us (5,1%), slimmable_wavenet 386 us (7,2%). Sao modelos minusculos; um .nam real (WaveNet padrao) e muito maior: **custo real nao medido** (hipotese: facilmente dezenas de % de um nucleo na CPU fraca).

### Rubber Band, reamostragem, oversampling
Rubber Band so aparece no stretch offline (`lm-io/src/stretch.rs`, `render_stretch`), fora do callback. `lm-session/src/resample.rs` e renderizacao offline. Oversampling esta dentro dos blocos medidos (ex.: amplifikation, gx-ampstack); custo isolado: nao medido.

### Custo fixo do motor
`perf-probe session N` com N faixas tripleoscillator (4 notas cada, Dummy device em tempo real, `load` = tempo do pior bloco / tempo do bloco, mediana dos frames): 1 faixa 0,040; 8 faixas 0,051; 32 faixas 0,085; 64 faixas 0,10 a 0,18. Ou seja, **~4% de um nucleo so com a mesa/master padrao e uma faixa**. Divisao desse custo base: nao medida. Experimento de workers com 64 faixas (`PROBE_WORKERS=0/1/2/6`, 2 execucoes cada): load 0,17/0,18; 0,095/0,15; 0,18/0,13; 0,10/0,18. **Inconclusivo** na maquina compartilhada.

## 3. Telemetria servidor -> cliente

### Formato (`lm-remote/src/wire.rs:208 telemetry_to`)
Binario little-endian, sem JSON. Cabecalho fixo de 42 bytes (quadros, host time u64, taxa, flags, xruns, contagem de marcas, contagem de entradas, dispositivos, `load` f32, contagem de meters) + 8 B por marca de xrun (maximo 64) + 4 B por entrada (maximo 256) + dispositivos + **19 bytes por meter estereo** (id 9 B, 2 B de canais/dead, pico u16 e rms u16 por canal; 8 canais = 43 B).

### Frequencia
O cliente pede `telemetry_hz` (GUI ate 60 Hz; ferramentas ate 10 Hz, `server.rs:1474-1484`). O servidor roda no `pump` (10 ms, `PUMP_PERIOD`), gera o quadro uma vez para todos os clientes que pedem tudo (`server.rs:1077-1115`), clona o `Vec` por cliente e monta uma segunda copia (`body`) sem o host time para comparar com o anterior. Um quadro igual ao anterior com transporte parado nao e enviado (exceto 1 por segundo).

### Tamanhos e custo (medidos, `perf-probe telemetry`, meters estereo, HashMap sintetico)

| meters | bytes/quadro | codificar us (mediana) | decodificar us | MB/s a 60 Hz |
|---|---|---|---|---|
| 1 | 69 | 0,9 | 0,6 | 0,004 |
| 16 | 354 | 4,8 | 5,5 | 0,021 |
| 64 | 1 266 | 26,8 | 19,1 | 0,076 |
| 256 | 4 914 | 203 | 211 | 0,295 |
| 1024 | 19 506 | 599 | 533 | 1,17 |
| 2048 | 38 962 | 1 380 | 1 436 | 2,34 |
| 2048 (8 canais) | 88 114 | 3 539 | 2 776 | 5,29 |

### Sessao real (`perf-probe remote N`: Session + LocalPort + Server em socket Unix + RemotePort, 60 Hz pedidos, 3 s)
- 8 faixas (29 meters, quadro 625 B): parado 29 646 B/s, tocando 30 660 B/s. `server.pump` mediana 23 us (max 248); `client.pump` 11 us.
- 64 faixas (197 meters, quadro 3 817 B): parado 176 221 B/s, **tocando 182 182 B/s**. `server.pump` mediana 34 a 38 us (max 118 a 205); `client.pump` 23 a 30 us.
- Snapshot inicial: 70 727 B (8 faixas) e 204 090 B (64 faixas); conexao + snapshot 55 a 73 ms.

### Correcao aplicada (19/12)
No servidor (`lm-remote/src/wire.rs`, `server.rs`): niveis de meter abaixo de -90 dB vao como -90 dB (`METER_FLOOR_DB`), `load` em passos de 1% (`quantize_load`) e um quadro de projeto parado conta como igual se so o host time ou o `load` (ate 0,08) mudaram (`telemetry_unchanged`); continua 1 quadro por segundo. Medido com `tools/perf-probe` (`telemetry_volume N s`, mesmo fluxo de telemetria codificado pelo codificador antigo e pelo novo, regra do servidor, 60 Hz, payload sem cabecalho de quadro): 8 faixas parado 32 741 -> 3 341 B/s; 64 faixas parado 186 991 -> 39 661 B/s; tocando sem mudanca (37 465 e 228 331 B/s). Origem do ruido de -110 dB continua nao identificada (pico minimo visto -110,3 dB parado, -115,6 dB tocando).

### Achado: o "parado e igual, nao envia" nunca dispara
O teste do repositorio (`lm-remote/tests/it/bandwidth.rs`) exige menos de 3 000 B/s ocioso, mas usa um core falso com meters constantes. Com a sessao real o projeto **parado** manda quase o mesmo que tocando. Medido com `perf-probe idle` (300 quadros consecutivos, projeto parado): 181 a 192 dos 299 quadros diferem do anterior; `load` assume 144 a 161 valores distintos (f32 cru); e, mesmo forcando `load=0`, os quadros continuam diferindo porque os meters oscilam em -98 a -118 dBFS (`m0: pico -98,6 dB, rms -110,8 dB`; demais meters -109 a -110 dB pico) e a quantizacao do wire e fina (144 dB / 65 534 passos, 0,0022 dB). Origem do ruido de -110 dB no motor: nao identificada (hipotese: ruido de modelagem analogica ou dither no master). Com uma placa real o piso de ruido da entrada produziria o mesmo efeito.

## 4. Memoria

Medido com `perf-probe session N` (VmRSS de `/proc/self/status`): processo vazio 8,6 MB; apos `Session::new` 31 MB; 1 faixa apos settle 52 MB; 8 faixas 58 MB; 32 faixas 79 MB; 64 faixas 100 a 114 MB. `reopen 32` terminou com 115 MB. Custos estaticos: `TelemetryFrame` aloca `max_nodes * 72 B` + `max_params * 4 B` (padrao 2048/16384: 213 KB; `headless`: 1024/8192: 106 KB), e e clonado a cada pump: **5,4 us (106 KB) a 10,3 us (213 KB) por clone** (`perf-probe clone`), irrelevante.

### Kits de bateria (formato `kit`, `lm-plugins-sampler/src/source.rs`)
Cada kit AVL e lido inteiro e decodificado para f32 residente (`avl::import`, sem plano de streaming; soundfont e gig tem `stream_plan`, o kit nao). Medido com `perf-probe kit KEY`, um processo por kit, base 21 MB de RSS:

| kit | arquivo sf2 | pedido total ao allocator | maior pedido unico | RSS apos / pico |
|---|---|---|---|---|
| black-pearl | 19,4 MB | 55,9 MB | 18,5 MB | 78 MB |
| blonde-bop | 31,4 MB | 90,1 MB | 29,9 MB | 83 MB / pico 113 MB |
| buskmans-holiday | 44,5 MB | 127,6 MB | 42,5 MB | 109 MB / **pico 152 MB** |

Extrapolando (nao medido): 4 kits carregados juntos passam de 400 MB; numa maquina de 3,6 GB isso pesa, e o pico transitorio (arquivo inteiro em memoria + decodificado) e ~3x o arquivo.
Audio de faixa: itens com mais de 30 s tocam do disco (`lm-io/src/reader.rs`, P-32); itens curtos ficam em f32 (4 B/amostra, 30 s estereo 48 kHz = 11,5 MB cada). Pico de projeto grande com muitos itens curtos: nao medido. Construcao de plugins pesados: vibed 52 MB, xpressive 31 MB, freeboy 11,7 MB, calf-reversedelay 11,8 MB, zyn 10,4 MB, watsyn 10,9 MB, tripleoscillator 6,4 MB (`perf-probe plugins`, coluna build_MB).

## 5. Tempo de partida

- `Session::new` (headless): 35 a 180 ms (mediana ~130 ms sob carga); `create` de projeto 19 a 114 ms; edicao de 32 faixas 617 a 705 ms (documento, sem som).
- **Primeiro settle: 1,7 s quando a maquina estava mais livre, 3,5 a 4,5 s sob load alto**, quase independente do numero de faixas (1, 8, 32 e 64 faixas dao tempos parecidos). O rastro (`session 8`) mostra um unico passo travado de ~1,27 s no inicio (todas as 20 construcoes esperando) e outro de ~0,3 s. Causa lida: tabelas globais band-limited (`lm-dsp/src/oscillator.rs:348 prepare_wave_tables`, `band_limited_wave::prepare`) geradas na primeira construcao, bloqueando as outras. Construcao isolada medida: tripleoscillator 715 ms, watsyn 1 362 ms, sid 381 ms, **lb302 6 117 ms** (a primeira que constroi as tabelas de `band_limited_wave`), ce2 102 ms, neve1084 101 ms.
- Reabrir projeto ja salvo, com as tabelas quentes no processo: 124 ms (8 faixas), 154 ms (32 faixas); `save` 15 a 16 ms.
- Partida do processo `lm-headless serve`: nao medida (nao foi compilado).

## Ranking dos gargalos (impacto numa maquina fraca)

Nota: segundo `docs/streaming-audio.md` o Acer (AMD E1-1200, 2 nucleos Bobcat 1,4 GHz) e o **cliente**; o motor roda num i7. Para o Acer contam telemetria, redes e UI; para quem roda o motor contam os itens de CPU/memoria.

| # | Gargalo | Evidencia | Correcao | Tamanho/risco |
|---|---|---|---|---|
| 1 | Sintetizadores pesados em estado padrao (xpressive 70%, monstro 57%, organic 41%, chaososc 30%, nes 28%, baixo-lm 25%) e efeitos analogicos (bd2 47%, neve*, ce2, dd3) | medido (i7, carga alta) | otimizacao por plugin com os gates de fidelidade de `docs/otimizacao-prompt.md` | pequena por plugin, risco de mudar o som |
| 2 | Convolucao uniforme: custo linear no IR (4 s = 13,5% por canal) | medido | particionamento nao-uniforme (cabeca pequena + particoes grandes) | **decisao de projeto**, mexe no determinismo/latencia |
| 3 | Telemetria ociosa sem deduplicacao: 30 KB/s (8 faixas) a 176 KB/s (64 faixas) parado | medido | quantizar `load`, truncar meters abaixo de ~-90 dB para 0 antes de `quantize` (wire.rs:194), ou histerese de 0,1 dB; formato inalterado | **pequena e segura**, so cliente/servidor |
| 4 | Primeira construcao gera tabelas globais: settle de 1,7 a 4,5 s; lb302 6 s; numa CPU fraca provavelmente varias vezes mais (hipotese) | medido | aquecer as tabelas em thread de fundo na partida, ou assar em tempo de compilacao | pequena |
| 5 | Kits AVL decodificados inteiros: pico 152 MB para um kit de 44 MB | medido | usar o `stream_plan` ja existente para sf2 tambem no caminho `kit` | media, **decisao** (latencia de disco no primeiro golpe) |
| 6 | Custo ocioso do pump (158 us com 1 faixa a 320 us com 64; a 100 Hz = 1,6 a 3% de um nucleo) e carga base do motor (~4%) | medido; atribuicao dentro do pump nao medida (o clone do frame custa so 5 us) | perfilar com instrumentacao (nao ha perf) antes de mexer | desconhecido |
| 7 | NAM: modelos de teste ja custam 4 a 7%; modelos reais maiores | medido so com modelos pequenos | benchmark com .nam real; considerar ratio de reamostragem/menor modelo | nao medido |
| 8 | Workers: `DISPATCH_MIN_NS`=3 us manda quase todo no a worker e a thread de audio faz `spin_loop` esperando (renderer.rs:2672-2719) | experimento inconclusivo; risco na CPU de 2 nucleos (`workers = cores-2` com minimo 1 no daemon) | medir na maquina alvo antes de mudar | hipotese |

## O que ficou sem medicao

CPU fraca (tudo e numa i7 compartilhada, fatores para o Bobcat sao hipoteses), perf/profiling dentro do `pump`, NAM real, oversampling isolado, plugins externos (helper + futex), partida de `lm-headless serve`, projeto grande com muitos itens de audio, tamanho dos quadros de display (30 Hz por display, `wire.rs:368`, depende de cada plugin), custo de JSON nas mensagens de edicao (`messages` ficou em 0 B/s em ocioso e tocando), `docs/varredura/*.md` ja tem outros achados de qualidade (nao reproduzidos aqui).
