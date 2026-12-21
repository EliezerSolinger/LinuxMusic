# Progresso: gpui proprio

## G1 - instrumentacao por fase e linha de base

### O que foi adicionado

Modulo novo `vendor/gpui-pre/src/frame_stats.rs`, registrado em `vendor/gpui-pre/src/gpui.rs:12` (`pub mod frame_stats;`). Estado guardado em `OnceLock<bool>` (lido uma vez); com `LM_FRAME_STATS` ausente, cada ponto de medicao faz so uma leitura atomica e um desvio. Contadores sao `AtomicU64` (sem alocacao por quadro); a cada 5 s, `tick()` imprime uma linha `LM-FRAME:` no stderr com medias por quadro desenhado.

Pontos de medicao:

- `vendor/gpui-pre/src/window.rs:1970`: quadro pulado pelo pacer de limitacao (`note_skipped`).
- `vendor/gpui-pre/src/window.rs:2024`: `tick()` no callback de quadro (imprime o resumo).
- `vendor/gpui-pre/src/window.rs:2027`: quadro sem dirty (`note_skipped`).
- `vendor/gpui-pre/src/window.rs:2046`: quadro desenhado (`note_drawn`).
- `vendor/gpui-pre/src/window.rs:3657` e `:3811`: tempo total de `Window::draw`.
- `vendor/gpui-pre/src/window.rs:3697`: primitivas da cena (quads, shadows, paths, underlines, mono/poly sprites) e hitboxes, apos `draw_roots`.
- `vendor/gpui-pre/src/window.rs:3930-3933`: `request_layout` da raiz.
- `vendor/gpui-pre/src/window.rs:3934-3972`: `prepaint` (inclui prompt, tooltip, deferred).
- `vendor/gpui-pre/src/window.rs:3975-4005`: `paint`.
- `vendor/gpui-pre/src/view.rs:489` e `:506`: views e componentes nomeados que rodaram `render` (`views_rebuilt`).
- `vendor/gpui-pre/src/taffy.rs:67`: cada no criado no taffy (`taffy_nodes`).
- `vendor/gpui-pre-linux/src/linux/x11/window.rs:1294`: requisicoes de quadro que chegam a plataforma (`platform_requests`).

Nao foram tocados `crates/lm-gui`, `crates/lm-gui-plugins` nem git.

### Como ligar

```
T=/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/target-gl/release
DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent DISPLAY=:0 PATH=$T:$PATH LM_RENDERER=gl LM_FRAME_STATS=1 prlimit --rtprio=0 $T/linuxmusicbeta --in-process 2> frame.log
```

Formato da linha: `LM-FRAME: window_s=5.0 drawn=N skipped=M platform_requests=K per_drawn_frame: draw_us= request_layout_us= prepaint_us= paint_us= views_rebuilt= taffy_nodes= hitboxes= quads= shadows= paths= underlines= mono_sprites= poly_sprites=`. Tempos em microssegundos; contagens sao medias por quadro desenhado (com `drawn=0`, as medias saem 0 e vale o total de `skipped`/`platform_requests`).

### Linha de base (build release, 19/12, PC de teste, GL, Mesa HD4000)

Build: `CARGO_TARGET_DIR=.../target-gl cargo build --release -p lm-gui-app -p lm-headless --offline` terminou em 31m50s com carga de 13 (sem erros; um aviso `missing_docs` em `note_drawn`).

Execucao: app iniciado pelo comando acima, PID 334172; parado por PID (SIGTERM) ao fim. Nada foi clicado nem digitado. Log: `/tmp/claude-1000/s/826436309002/scratchpad/frame.log`.

CPU do processo (`/proc/<pid>/stat`, utime+stime, janelas de 20 s):

| Estado | Janela (s apos inicio) | CPU |
|---|---|---|
| (a) ociosa, nada tocando | ~33 a 53 | 23,0 % de um nucleo |
| (b) mesmo estado, 30 s depois | ~83 a 103 | 23,0 % |

`ps -o pcpu` (media de vida do processo): 30,1 % em (a) e 26,5 % em (b).

Linhas LM-FRAME:

- Primeira janela (inicio, com desenho): `drawn=127 skipped=161 platform_requests=289`; por quadro desenhado: `draw_us=11604`, `request_layout_us=2994`, `prepaint_us=4537`, `paint_us=3380`, `views_rebuilt=28.8`, `taffy_nodes=371.6`, `hitboxes=105.9`, `quads=435.3`, `shadows=4.0`, `paths=155.2`, `underlines=0`, `mono_sprites=956.6`, `poly_sprites=12.9`.
- Janelas seguintes (ociosas, 21 linhas no total): `drawn=0 skipped=300 platform_requests=300` em todas (60 requisicoes de quadro por segundo, nenhuma desenhada). Medias por quadro = 0.

Leitura: em repouso o gpui nao desenha nada (0 quadros em 5 s), portanto o custo de 23 % de um nucleo esta fora de `draw`/`prepaint`/`paint`: nas 60 requisicoes por segundo (callback de quadro e pacer) e/ou no bombeamento do `Core` (`analise-cerimonia-gpui.md` cita 100 Hz). Nao foi possivel separar essas duas fontes com esta instrumentacao.

### O que nao foi verificado

- Estados Mixagem parada, Mixagem tocando, Piano roll e Configuracoes (so repouso foi medido).
- Custo por quadro com interacao (o pedido foi nao tocar no app).
- `present()` e a submissao GL nao foram medidos separadamente; montagem/ordenacao da cena nao foi medida.
- Custo zero quando `LM_FRAME_STATS` esta ausente: garantido por construcao (um atomico por ponto), nao medido por A/B.
- A soma das fases nao foi conferida contra o tempo total do quadro.
- Um so PC, uma sessao; a CPU veio de janelas de 20 s, sem repeticao.
- O `vendor/` nao esta versionado no git, entao nao ha diff; copias de antes da edicao ficaram no scratchpad.

## G2 - quem pede quadros e trabalho morto

### Quem pede os quadros em repouso

Medido na mesma janela de 5 s do G1 (`LM-FRAME`): `drawn=0 skipped=300 platform_requests=300`. Ou seja: 300 requisicoes por janela de 5 s (60 por segundo), nenhuma desenhada. O pedido do brief (300 por 20 s, cerca de 15 por segundo) nao bate com o log; segui o log.

- Origem: o timer de atualizacao do X11, `vendor/gpui-pre-linux/src/linux/x11/client.rs:2057` (`start_refresh_loop`), na taxa de atualizacao do monitor pelo xrandr (`client.rs:1958-2034`). Enquanto a janela esta visivel, ele chama `window.refresh(...)` a cada periodo sem perguntar se algo mudou. Esse caminho tambem processa eventos X (`client.rs:2064`), por isso nao foi removido.
- Do lado da janela: `vendor/gpui-pre/src/window.rs:1889-2043`. Com `should_draw` falso (nada sujo, sem callbacks de proximo quadro, sem `force_render`) nao ha draw, so `note_skipped`. Repouso: `has_frame_demand` falso.
- Do app: nada pediu quadro em repouso. `drawn=0` em todas as janelas do G1 e depois da mudanca. Os pedidos do app (`cx.notify`, `on_next_frame`) nao disparam.
- `crates/lm-gui/src/core.rs:140` (`on_pump`): roda a cada 10 ms (`core.rs:79-95`, ~100 Hz). So chama `tell` (notify) quando `redraw`, `midi_changed`, erro, mudanca de estado, ou meters nao zerados (`core.rs:183-205`). Em repouso nenhum desses ocorre (confirmado por `drawn=0`).
- `crates/lm-gui-plugins/src/pace.rs:73-108` (`again`): so roda dentro de `render`; em repouso nao roda.
- `crates/lm-gui/src/workspace.rs`: nao roda sem draw.

Conclusao: o custo ocioso (23 a 25% de um nucleo) nao esta no draw nem nos pedidos do app. Esta no timer de 60 Hz do X11 mais o pump de 100 Hz do `Core`. Nao consegui separar as duas fontes: `perf` nao abre eventos (`perf_event_paranoid=4`, sem sudo). Essa separacao fica para G2 parte 2.

### Medicao do repouso (processo `linuxmusicbeta --in-process`, sem clique, parado por PID)

CPU por `/proc/<pid>/stat` (utime+stime), janelas de 20 s, 1 tick = 10 ms. Carga = `/proc/loadavg` 1 min no inicio e no fim.

| Versao | Janela | Ticks/20 s | CPU | Carga 1 min |
|---|---|---|---|---|
| antes (1a execucao, stderr perdido) | 30 s e 60 s apos inicio | 455, 470 | 22,8 %, 23,5 % | 0,85 e 0,88 |
| antes (2a execucao, log completo) | 30 s e 60 s apos inicio | 467, 506 | 23,4 %, 25,3 % | 0,87 e 0,65 |
| depois (2 janelas, carga baixa) | 30 s e 60 s apos inicio | 494, 475 | 24,7 %, 23,8 % | 1,73 e 0,99 |

Excluida: uma execucao "depois" com carga 1 min de 10,6 (469, 466 ticks), fora do criterio de carga abaixo de 2.

Nao houve mudanca mensuravel: a faixa antes (455 a 506) cobre a faixa depois (475 a 494). Era o esperado, porque as edicoes nao estao no caminho ocioso.

Log do depois (`LM_FRAME_STATS`): 19 linhas `LM-FRAME`, todas `drawn=0 skipped=300 platform_requests=300`.

### Edicoes (cada uma em separado; backup do estado anterior no scratchpad, pasta `bak/`)

1. `crates/lm-gui-plugins/src/panel.rs:3452` e `:3495`: `format!` do selector de menu (`menu-...`) e de combo (`choice-...`) movido para dentro do closure de `debug_selector`. Em release o selector e descartado, entao o resultado e igual e falta a alocacao.
2. `crates/lm-gui-plugins/src/panel.rs:3376-3392`: os divs vazios (absolutos, sem pintura, sem handler) que existem so para o selector de teste foram envolvidos em `if cfg!(any(test, debug_assertions))`. Builds de teste continuam com eles; release nao os cria. Eles sao `GenericContainer` (fora da arvore de acessibilidade, verificado em `vendor/gpui-pre/src/window/a11y.rs` e `elements/div.rs:2574`).
3. `crates/lm-gui/src/core.rs:230` (antes): `std::env::var("LM_BENCH_DRAG")` lido uma vez em `Core::new` (campo `bench_drag_key`). Esse codigo so roda com `LM_BENCH=drag` (o `bench_drag` retorna antes); em repouso nao havia custo. Edicao de higiene, nao de repouso.

Nao mexi em: taxa de 30 Hz (`pace.rs:24`), `View::cached`, timer do X11, pump de 100 Hz, layout, cores ou comportamento.

### Comparacao de capturas (`recording_shots`)

- Antes: `LM_SHOTS=.../shots-before`, 15 PNG, arvore antes das edicoes.
- Depois: `LM_SHOTS=.../shots-after`, 15 PNG, arvore depois das edicoes.
- Nomes iguais. Bytes diferentes em 15 de 15 (metadado do PNG). Pixels decodificados (PIL, RGBA): 15 de 15 identicos (`scratchpad/cmp_shots.py`). Diferenca visivel: nenhuma.
- Resultado do teste: `ok. 1 passed` antes e depois.

### Testes

- `cargo test --release -p lm-gui --offline --lib`: 94 passaram, 0 falharam.
- Build release (`cargo build --release -p lm-gui-app -p lm-headless --offline`): terminou em 20m42s, sem erro.
- `cargo check -p lm-gui` apos as edicoes: ok (so avisos que ja existiam).

### O que nao foi verificado

- Estados com Mixagem, Piano roll e Configuracoes (so repouso).
- Perfil por funcao (sem `perf`): a atribuicao entre timer X11 e pump do `Core` e por leitura de codigo.
- Capturas dos paineis de plugin (`lm-gui-plugins`) nao foram comparadas: o teste de capturas do `lm-gui` nao as cobre; as edicoes em `panel.rs` mexem so em selectors de teste e em alocacao.
- Custo de `thermal_state`/`power_mode` por pedido: lido no codigo (`vendor/gpui-pre/src/app.rs:1834`, `vendor/gpui-pre-linux/src/linux/platform.rs:546-552`), nao medido.
- Um processo `lm-headless serve --daemon` (PID 180861, nao meu) rodava na mesma maquina; nao foi tocado.
- Sem commit, sem push, nenhuma alteracao em `Cargo.toml`, `Cargo.lock` ou nos crates proibidos.

## Redesenho sob demanda no X11 (G3, 19/12)

### A mudanca (fork X11, timer mantido)

- `vendor/gpui-pre-linux/src/linux/x11/client.rs:2060`: o timer de 60 Hz (`start_refresh_loop`) so chama `window.refresh(...)` se `window.frame_pending.replace(false)` for verdadeiro. O timer continua e segue chamando `process_x11_events` (`client.rs:2071`), entao os eventos X seguem na mesma taxa.
- `vendor/gpui-pre-linux/src/linux/x11/window.rs:402`: campo `frame_pending: Rc<Cell<bool>>` em `X11WindowStatePtr`; `:1067` inicia em `true` (primeiro quadro sempre sai).
- `window.rs:1819-1824`: `frame_waker()` e `schedule_frame()` do X11 passam a marcar `frame_pending`. O gpui ja chama esses ganchos quando a janela fica suja (`set_dirty`, `invalidate_view`), em `on_next_frame`, em `wake_platform` e na re-tentativa de quadro limitado. Antes, o X11 nao os implementava (retorno padrao `None` e no-op), por isso dependia 100% do timer.
- Nada em `vendor/gpui-pre/src/window.rs` mudou. Backups da versao anterior: `scratchpad/bak-g3/`.
- O caminho de Expose (`client.rs:806`, `refresh` direto com `require_presentation`) e o redimensionamento (`bounds_changed` -> `refresh`, marca sujo) nao mudaram.

### Quem depende do pedido incondicional (lido no codigo)

- Animacoes: `Window::request_animation_frame` -> `on_next_frame` -> `wake_platform`, cobertas. `crates/lm-gui-plugins/src/pace.rs:73-108` (`again`) depende desse caminho: se nao ha quadro pedido, nao ha quadro (comentario do proprio arquivo); a cobertura e o mesmo `on_next_frame`.
- Pump do `Core` (`crates/lm-gui/src/core.rs:140`): chama `notify` so com mudanca, e `notify` marca sujo, entao aciona o waker.
- Cursor piscando: nao encontrei nenhum piscar de cursor em `crates/lm-gui` nem em `vendor/gpui-pre/src`; nada a cobrir.
- Pedido por entrada rapida (`high_rate_input`, `vendor/gpui-pre/src/window.rs` ~1944): mantinha apresentacao por um instante apos entrada rapida, mesmo sem mudanca. Agora so ha quadro quando algo fica sujo (a entrada ja suja). Pode mudar o comportamento de apresentacao durante arrasto continuo: nao verificado (ver abaixo).

### Medicao do repouso (mesmo procedimento do G2; `scratchpad/idle-measure.sh`)

| Versao | Janela | Ticks/20 s | CPU | Carga 1 min (inicio / fim) | Linhas LM-FRAME |
|---|---|---|---|---|---|
| antes (binario G2, 09:14) | 30-50 s e 50-70 s | 493, 484 | 24,6 %, 24,2 % | 1,92 / 1,20 | 13: `drawn=0 skipped=300 platform_requests=300` |
| depois (binario G3, 09:39) | 30-50 s e 50-70 s | 488, 443 | 24,4 %, 22,1 % | 1,86 / 1,28 | 0 (nenhum pedido de quadro) |

- Resultado: os pedidos de quadro caem de 300 por janela de 5 s para zero, mas o consumo de CPU ocioso nao caiu (faixa antes 24,2 a 24,6 %, depois 22,1 a 24,4 %, dentro do ruido do G2).
- Amostra por thread (depois, 20 s, leitura de `/proc/<pid>/task/*/stat`, nao salva em arquivo): `lm-lead` 171 ticks (cerca de 8,5 % de um nucleo), `lm-audio-dummy` 84 (4,2 %), `lm-midi-seq` 66 (3,3 %), thread principal `linuxmusicbeta` 53 (2,6 %), `lm-midi-raw-out` 43, `lm-render-0` 40, `Timer` 18.
- Conclusao: a premissa do brief (o timer de 60 Hz do X11 causa os 23 %) nao se confirma. O custo ocioso esta nas threads do motor (`lm-lead`, `lm-audio-dummy`, `lm-midi-seq`, `lm-midi-raw-out`), fora do X11. A mudanca e correta e fica (menos acordadas sem trabalho), mas nao resolve a meta de repouso.

### Capturas (`recording_shots`)

- `LM_SHOTS=scratchpad/shots-g3`, 15 PNG, comparados com `scratchpad/shots-after` (o conjunto do G2) por `cmp_shots.py` (python3 -I, RGBA): 15 de 15 com pixels identicos. Nenhuma diferenca, nem em medidores animados.

### Testes

- `cargo test --release -p lm-gui --offline --lib`: 94 passaram, 0 falharam.
- `cargo test -p lm-gui --offline --lib recording_shots -- --nocapture --test-threads=1`: 1 passou (34,6 s).
- `cargo check -p lm-gui-app --offline`: ok.
- `cargo build --release -p lm-gui-app -p lm-headless --offline`: terminou em 20 min, sem erro. O `lm-headless` (PID 180861, de outro usuario) nao foi tocado nem reconstruido.

### O que nao foi verificado

- Comportamento interativo (clique, digitacao, arrasto, redimensionar com o mouse, janela escondida e reaberta): nao testado. xdotool nao esta instalado, e o brief pede nao clicar nem digitar. Por isso o redesenho por entrada e a apresentacao apos entrada rapida nao foram observados.
- Contagem de LM-FRAME por redesenho disparado por interacao: nao medida (o teste de capturas roda fora do X11 e nao escreveu LM-FRAME porque `LM_FRAME_STATS` nao estava ligado nele).
- Subclock da GPU durante arrasto continuo (efeito do `high_rate_input`): precisa de teste humano.
- Hoje a mudanca nao reduz o consumo ocioso. Se o teste humano mostrar regressao, reverter com os backups em `scratchpad/bak-g3/`.
- Proximo passo sugerido: medir por thread e por funcao nas threads `lm-lead`, `lm-audio-dummy` e `lm-midi-seq` (fora do escopo deste G3).

## G4-preliminar - gasto em repouso nas threads do motor (19/12)

### Reversao do G3

- Restaurados `vendor/gpui-pre-linux/src/linux/x11/client.rs` e `window.rs` a partir de `scratchpad/bak-g3/` (sao a versao anterior ao G3). `cmp` confirma: iguais aos backups.
- `grep -n frame_pending vendor/gpui-pre-linux/src/linux/x11/*.rs`: nenhuma linha. Nenhum codigo do G3 restante.
- G2 mantido (panel.rs, core.rs).
- `cargo check -p lm-gui-app` (target-gl): ok.
- O binario em disco ainda e o do G3 (09:39). Nao foi reconstruido: a medicao abaixo usa esse binario, e o G3 ja mostrou que nao muda o gasto ocioso. O binario sera reconstruido se houver mudanca no passo 6.

### Qual driver de audio o app escolhe (fato)

- Padrao: `crates/lm-session/src/prefs.rs:26` (`audio.system` = `alsa` no Linux).
- Selecao: `crates/lm-session/src/prefs.rs:337-359` (`device_setup`) converte as preferencias em `DeviceSetup`; `crates/lm-gui-app/src/main.rs:135` aplica ao `SessionConfig`.
- Preferencia deste PC (`~/.config/linuxmusic/preferences.json`): `system` = `alsa`, `output` = `hw:CARD=PCH,DEV=3`.
- Abertura e fallback: `crates/lm-session/src/session.rs:657-735` (`Session::new`). Se o ALSA falha, o erro vira aviso e a sessao abre o Dummy (`session.rs:~700` e `:~725`). Dummy tambem e o padrao de testes (`session.rs:182`).
- Causa real neste PC: `~/.local/share/LinuxMusicBeta/logs/errors.log` com `io.device.not_found device="hw:CARD=PCH,DEV=3"`. `aplay -l` lista `PCH` dispositivo 3 como "HDMI 0" (nao verificado se ha saida HDMI conectada). Por isso a thread `lm-audio-dummy` existe, e nao `lm-audio-alsa`.
- Variaveis de ambiente: `LINUXMUSIC_CONFIG` e `LINUXMUSIC_DATA` escolhem pastas, nao o driver. O driver vem so de `audio.system` e `audio.output` nas preferencias.

### Pacing do driver Dummy (fato)

- `crates/lm-io/src/dummy.rs:300`: em `Pace::RealTime` (padrao, `dummy.rs:104`), cada periodo chama `sleep_until` (`dummy.rs:377-383`) ate o instante do periodo. O periodo e o bloco de `audio.block` (padrao 256 frames, `prefs.rs:29`), cerca de 5,3 ms a 48 kHz (taxa nao conferida no dispositivo).
- O loop dorme. Nao e busy loop. Os cerca de 4% dele sao o custo do callback por periodo (render do motor), nao espera girando.
- Hipotese do brief (Dummy em loop) NAO confirmada.

### Outras threads (leitura de codigo)

- `lm-lead`: `crates/lm-render/src/anticipate.rs:101-125` (`run`). Quando nao ha saida de lead (`renderer.rs:574-582`, `lead_room` = `usize::MAX`), o caminho normal renderiza um bloco de `LEAD_BLOCK` = 2048 frames (`crates/lm-session/src/anticipation.rs:31`) e repete sem dormir nem estacionar. O `park_timeout(400 us)` (`anticipate.rs:116`) so roda quando o anel esta cheio. Por isso ha girar sem pausa quando o motor esta ocioso. Os 8% medidos mostram que o render leva tempo, mas o mecanismo exato nao foi perfilado (sem `perf`).
- `lm-midi-seq`: `crates/lm-io/src/mididev.rs:519`. Timeout de 1 ms quando ha fontes de saida (`outputs` ou `sysex_outputs` nao vazios), o que acorda cerca de 1000 vezes por segundo.
- `lm-midi-raw-out`: `crates/lm-io/src/mididev.rs:634-637`. Sem evento na fila, `wait` = 1 ms (`park_timeout`), tambem cerca de 1000 vezes por segundo.

### Medicao do repouso (PID 366957, `--in-process`, sem clique, parado por PID)

- Janela de 20 s, `/proc/<pid>/task/*/stat` (1 tick = 10 ms). Carga 1 min: 1,83 no inicio, 1,13 no fim.
- Total: 479 ticks = 24% de um nucleo.

| Thread | Ticks/20 s | CPU |
|---|---|---|
| lm-lead | 161 | 8,1% |
| lm-audio-dummy | 77 | 3,9% |
| lm-midi-seq | 61 | 3,1% |
| linuxmusicbeta (principal) | 54 | 2,7% |
| lm-midi-raw-out | 44 | 2,2% |
| lm-render-0 | 39 | 2,0% |
| Timer | 18 | 0,9% |

- O app foi parado por PID (366957). O `lm-headless` PID 180861 (outro usuario) nao foi tocado.

### Causa provavel

- Nao e o driver Dummy. Ele dorme em tempo real. As maiores fontes ociosas sao `lm-lead` (sem pausa no caminho normal sem saida de lead) e os dois loops MIDI que acordam a cada 1 ms.
- Os 24% reais sao CPU do motor, nao do X11, e continuariam no Acer se o ALSA abrir (ali a thread seria `lm-audio-alsa`, `alsa.rs:298`, e as outras tres continuam).

### Correcao possivel (nao aplicada)

- `lm-lead`: estacionar (por exemplo 1-2 ms) quando `lead_room()` for `usize::MAX` e nao houver nada na fila. Arquivo `crates/lm-render/src/anticipate.rs`, que e uma das pastas proibidas. Risco: medio (atrasa comandos de transporte se a espera for longa; o ramo de comando ja existe).
- `lm-midi-seq` e `lm-midi-raw-out`: subir o timeout de 1 ms quando nao ha evento pendente (por exemplo 5-10 ms). Risco: latencia de MIDI raw; precisa de teste com dispositivo MIDI.
- Dummy: nenhuma mudanca justificada.
- Para o PC de teste: trocar `audio.output` por um PCM que abra (ex.: `hw:CARD=PCH,DEV=0`) muda a thread para ALSA. Nao foi feito: e preferencia do usuario.

### Mudancas de codigo nesta etapa

- Apenas a reversao do G3 (dois arquivos restaurados, ver acima). Nenhuma mudanca no driver nem nos loops. Nenhum diff novo.

## Lead thread em repouso (G4, 19/12)

### Mudanca

- `crates/lm-render/src/anticipate.rs` (o caminho do brief, `crates/lm-session/src/anticipate.rs`, nao existe; o lead engine esta em lm-render):
  - `run`, linhas ~124-128: quando `renderer.lead_room() == usize::MAX` (nenhum anel de saida de lead) e nao ha comando de transporte pendente (`sent <= epoch`), a thread faz `park_timeout(1 ms)` e volta ao topo do laco. Sem anel nao ha bloco a entregar.
  - `LeadEngine::send`, linha ~180: `waker.unpark()` apos cada envio bem-sucedido, para que Play/Stop/Locate acordem a thread na hora (a sessao espera o `epoch` em `crates/lm-session/src/anticipation.rs:155`).
  - `LeadEngine::stop`, linha ~206: `waker.unpark()` antes do `join`, para o desligamento nao esperar o teto de 1 ms.
  - Campo novo `waker: std::thread::Thread`, criado a partir do `JoinHandle` no spawn.
- O caminho com anel (`lead_room() < block` e o ramo de renderizacao normal) nao mudou. `renderer.rs` nao foi editado: o `lead_room` em `renderer.rs:574-582` continua igual.
- Decisao registrada em `docs/decisoes-automaticas.md` (linha de 19/12, G4 lead).

### Testes

- `cargo check -p lm-session --offline`: ok (4 avisos de `missing-debug-implementations`/`unused`, ja existentes em `anticipation.rs`; nenhum no arquivo alterado).
- `cargo test --release -p lm-session --offline --lib`: 68 passed, 0 failed, exit 0.
- `cargo test --release -p lm-session --offline --test anticipation`: 4 passed, 0 failed, exit 0.

### Gasto em repouso (lm-lead e demais threads, 20 s por janela, 1 tick = 10 ms)

Medido com `/proc/<pid>/task/*/stat` (utime+stime), `--in-process`, sem clique, parado por PID. Percentual = ticks / 2000.

Antes (binario de 09:39, sem a mudanca), carga 1 min 1,43 a 1,30:

| Thread | CPU |
|---|---|
| lm-lead | 8,4% |
| lm-audio-dummy | 3,8% |
| lm-midi-seq | 3,3% |
| linuxmusicbeta (principal) | 2,7% |
| lm-midi-raw-out | 2,1% |
| lm-render-0 | 1,7% |
| Timer | 0,9% |
| Total | 25,4% |

Depois (binario reconstruido as 10:48, com a mudanca), carga 1 min 1,69 a 1,12:

| Thread | CPU |
|---|---|
| lm-midi-seq | 3,6% |
| lm-audio-dummy | 2,9% |
| linuxmusicbeta (principal) | 2,7% |
| lm-lead | 2,3% |
| lm-midi-raw-out | 2,2% |
| Timer | 0,9% |
| Total | 16,8% |

- O `lm-lead` caiu de 8,4% para 2,3%. Os demais ficaram na mesma faixa (variacao de medicao).
- Primeira tentativa de medicao usou divisor errado (200 em vez de 2000) e foi corrigida antes de registrar. Os numeros acima ja estao corrigidos.
- Logs: `/tmp/claude-1000/s/826436309002/scratchpad/park-before.log` e `park-after.log`.

### Nao verificado

- Som de reproducao ao vivo: o PC de teste cai no driver Dummy (`hw:CARD=PCH,DEV=3` nao abre), entao nao ha saida de audio real para ouvir.
- Latencia de MIDI: nao medida; `lm-midi-seq` e `lm-midi-raw-out` nao foram alterados.
- Acer: nao testado.
- Comportamento com anel de lead presente (playback com anticipation ativa e nos rodando): o caminho nao mudou, mas nao foi reproduzido em execucao.
- Avanco do playhead do lead engine enquanto nao ha anel: agora ele so avanca quando o laco renderiza. Se um anel de saida aparecer depois, o ponto de partida pode diferir do anterior. Nao foi verificado.
- Ao vivo nao houve clique nem digitacao no app; o app foi parado pelo PID 373524 (primeira medicao) e 381841 (segunda), ambos iniciados por mim. PID 180861 nao foi tocado.


## Verificacao do playhead do lead (19/12)

### Resposta

Antes da correcao, nao: o lead nao comecava na posicao do transporte quando o anel aparecia durante o repouso.

- O anel recebe a origem no `swap_program` do renderer: `renderer.rs` (bloco "A ring that is new to this engine", por volta de 934-940) chama `begin_epoch`, que grava `base` = frames ja escritos (`lead.rs:118-124`). Os frames do anel comecam na posicao atual de `self.transport.position` do renderer do lead, sem recalculo.
- A posicao so avanca em `render` (`renderer.rs:696-704`, `self.transport.position += n`) e em comandos Play/Locate. Sem render, a posicao fica parada no ultimo comando.
- `LeadReader::read` (`lead.rs:183`) le sequencialmente a partir de `base`; o lado vivo nao compara posicao. Um atraso na criacao do anel vira deslocamento de audio.
- O lado vivo anda com o device, desde o Play. Com a thread dormindo, o lead ficava em P + 1 bloco enquanto o transporte andava: o teste `ring_created_while_playing...` falhou com 1024 frames de posicao contra 2404 frames dormidos.
- O comportamento antigo (renderizar em rajada sem anel) nao foi medido. Pelo codigo, ele ia para a frente em velocidade de CPU, bem alem do transporte.

Outros dependentes do avanco ocioso: `LeadEngine::blocks()`, `queued()` e `primed()` (`anticipate.rs`) nao tem uso fora de `lm-render/src/anticipate.rs` (grep em `crates/`). `primed(epoch, frames)` e usado pela sessao em `lm-session/src/anticipation.rs:155` (`release`); depende de o lead renderizar, nao da posicao. Nao verifiquei `Renderer::position()` em `lm-session`.

### Bug achado no caminho: installs presas no repouso

Antes da correcao, a thread sem anel fazia `park_timeout(1 ms)` sem chamar `render`. Installs so sao recebidas dentro de `render` (`renderer.rs:649`). Um anel instalado durante o repouso nunca era aplicado (o teste `ring_created_while_stopped...` falhou com 1 bloco renderizado e `flowing` falso).

### Mudancas em `crates/lm-render/src/anticipate.rs` (`run`)

1. Ramo sem anel (por volta de 130-160): renderiza um bloco de 0 frames antes de dormir, para pegar installs e comandos (mesmo padrao do ramo de anel cheio, 107-121).
2. Enquanto toca sem anel, o lead renderiza um bloco a cada `block_time` (1024 frames = 21,3 ms a 48 kHz), em tempo real: variaveis `due`, `paced` e `block_time` (106-108, 154, 176-177). Parado, continua dormindo 1 ms; Play/Locate acordam a thread como antes.
   - Consequencia: a posicao do lead acompanha o relogio dentro de um bloco. Custo: tocando sem anel, o lead renderiza em tempo real (antes, em rajada).

### Testes

Novo arquivo `crates/lm-render/tests/lead_park.rs`, dois testes:
- `ring_created_while_stopped_starts_at_the_located_sample`: Locate 96000, 50 ms sem anel, anel criado. Primeiro frame = 96000 e sequencia correta. Passa.
- `ring_created_while_playing_starts_at_the_transport_position`: Locate 96000 + Play, 50 ms sem anel, anel criado. Primeiro bloco em 99072 (3072 frames apos o Locate), com 2402 frames dormidos e 2510 decorridos. Limites: `moved >= slept - 1` e `moved <= elapsed + 1024`. Passa.

Resultado de `cargo test --release -p lm-render --offline` (ultima execucao, depois da correcao): lib 54 passed (1 ignored, ja ignorado antes), engine 29, it 12, lead 4, lead_park 2, lookahead 23, midimap 11, note_chain 4, stream 3, 0 failed.

### Nao verificado

- Posicao do comportamento antigo (nao rodei o codigo antigo).
- `lm-session` (anticipation, lib): nao rodei nesta rodada.
- Audio real: sem device ao vivo; o alinhamento foi medido so no lead, sem o lado vivo.
- CPU com a nova pacing (o numero da secao anterior vale para a versao sem pacing).
- A carga do sistema estava em 6,06 (1 min) quando a primeira build comecou, um pouco acima do limite de 6 combinado.
- Acer e Mac: nao tocados.

## Medicao de repouso apos a correcao da thread lead (19/12)

### Build

- Comando: `CARGO_TARGET_DIR=.../linuxmusic-build/target-gl cargo build --release -p lm-gui-app -p lm-headless --offline`.
- Resultado: sucesso (exit 0), `Finished release in 28m 20s`. Log: `/tmp/claude-1000/s/826436309002/scratchpad/build-idle-final.log`.
- Load no inicio da build (11:11): 0,92 (1 min), 3,37 (5 min), 6,15 (15 min). A build rodou com load de 10 a 14.

### Carga antes de medir

- Ao fim da build (11:40): 13,35 (1 min).
- Antes da janela 1 (depois de esperar): 1,81 (1 min), 9,09 (5 min), 11,05 (15 min).
- Fim da janela 2: 1,06 (1 min), 7,23 (5 min), 10,24 (15 min). Os valores de 5 e 15 min ainda carregam a build.

### Execucao

- `linuxmusicbeta --in-process`, `LM_RENDERER=gl`, `prlimit --rtprio=0`, PID 396468. Log: `/tmp/claude-1000/s/826436309002/scratchpad/idle-final.log`.
- Mesa Intel HD Graphics 4000 (IVB GT2), GL 4.2 core, contexto 3.3 core, 1600x980, vsync ligado. Primeiro frame desenhado e trocado sem erro.
- Espera de 30 s, sem clique nem digitacao.

### CPU total (utime+stime de /proc/PID/stat, CLK_TCK=100, 20 s por janela, 2000 ticks = 100%)

| Janela | Ticks | % CPU |
|---|---|---|
| 1 | 518 | 25,9% |
| 2 | 495 | 24,8% |

Comparacao: a medicao anterior (antes da correcao, nota de 19/12) dava total 16,8% e lead 2,3%. Esta medicao esta mais alta, mas com outra build e outra carga do sistema; nao sei se a diferenca vem da correcao ou de outra coisa.

### Threads (`ps -L -o tid,pcpu,comm`, fim da janela 2, top 8)

| TID | %CPU | Thread |
|---|---|---|
| 396487 | 8,5 | lm-lead |
| 396468 | 5,0 | linuxmusicbeta (principal) |
| 396488 | 4,1 | lm-audio-dummy |
| 396500 | 3,2 | lm-midi-seq |
| 396499 | 2,1 | lm-midi-raw-out |
| 396486 | 1,9 | lm-render-0 |
| 396498 | 1,7 | lm-worker-5 |
| 396478 | 0,8 | Timer |

Obs.: o `ps -L` mostra a media desde o inicio da thread (inclui o startup), nao a janela. Por isso o lm-lead aparece com 8,5% e nao mostra o repouso isolado.

### Nao verificado

- Delta por thread dentro de cada janela (so temos a media de vida do `ps`).
- Repouso do lm-lead isolado: o numero de 8,5% inclui o startup e a fase de render inicial.
- Se a diferenca para a medicao anterior (16,8% -> 25%) vem da correcao (renderizar 0 quadros antes de dormir), de outra mudanca ou da carga residual; nao rodei a build anterior para comparar.
- Sem dispositivo de audio real (driver falso, lm-audio-dummy).
- MIDI (lm-midi-seq e lm-midi-raw-out, ~5%) e driver falso ainda estao ativos no repouso.
- Acer e Mac: nao tocados.
- Nenhum arquivo de codigo foi editado; a app foi parada pelo PID 396468, o PID 180861 nao foi tocado.

## Pausa ociosa do lead em 50 ms (19/12, tentativa revertida)

### Mudanca tentada (revertida; os arquivos estao identicos aos de antes)

- `crates/lm-render/src/anticipate.rs`: pausa sem anel e parado passava de 1 ms para 50 ms (constante `IDLE_PARK`, linha ~151 no rascunho); novo `LeadEngine::install` que faz `waker.unpark()` depois de `EngineControl::install`.
- `crates/lm-session/src/anticipation.rs:304` e `:392`: chamavam `lead.engine.control().install(...)`, trocados por `lead.engine.install(...)`.
- Caminhos de trabalho novo (levantamento): `send` e `stop` ja faziam unpark. Installs (`EngineControl::install`, chamado por `lm-session/src/anticipation.rs`) NAO faziam, e `control()` expoe `install` publicamente, sem unpark. Transporte passa por `send`. Desligamento passa por `stop`. Parametros sao escritas atomicas lidas no render.
- Rascunhos salvos em `/tmp/claude-1000/s/826436309002/scratchpad/anticipate.rs.new` e `anticipation.rs.new`.

### Testes

- `cargo check -p lm-render -p lm-session --offline`: ok (avisos ja existentes).
- `cargo test --release -p lm-render --offline`: lib 54 ok, engine 29 ok, it 12 ok; `tests/lead.rs` 3 de 4, falha `a_parameter_edit_on_an_anticipated_node_is_heard_within_the_anticipation` (linha 432, `before` com zeros desde a primeira amostra). Como a falha ocorre, o cargo parou e `lead_park.rs` e os demais nao rodaram.
- Mesmo teste, 5 rodadas com a mudanca (50 ms): falha em todas. Com a pausa de 1 ms e o wrapper: falha. Com o arquivo original: passa (2 de 2 rodadas da suite `lead`, 4 de 4).
- Diagnostico parcial: a saida do lado vivo e zero desde a primeira amostra, com `primed` verdadeiro quase de imediato. Nao identifiquei a causa; a variante de 1 ms com o mesmo codigo tambem falha, entao a pausa de 50 ms nao e a unica causa.

### Nao feito

- Medicao de CPU do lm-lead (passo 4): nao rodada, porque os testes falharam.
- `lead_park.rs` e o restante da suite com a mudanca: nao rodados.
- Som, MIDI e Acer: nao verificados.
- Nenhum processo do app foi iniciado; PID 180861 nao foi tocado.

## G2 parte 2 - cached e trabalho morto no Workspace (19/12)

Resultado: nenhuma mudanca de codigo. Nenhuma view entrou em `cached()` e nao houve trabalho morto removido, porque a analise (abaixo) mostrou que o ganho seria desprezivel ou que a cache exigiria observers que anulam o ganho. Como o codigo nao mudou, nao houve rebuild, nova medicao nem nova comparacao de capturas: o binario de 11:40 (mesmo do G1/G2) e o que foi medido e testado.

### Medicao antes (binario release de 11:40, `LM_FRAME_STATS=1`, sem clique)

Carga (`uptime`) no inicio de cada rodada: 1,25 (1 min) e 3,37 (1 min, no fim da rodada de reproducao). Parado por PID; o PID 180861 nao foi tocado.

- Composicao (padrao), inicio: primeira janela de 5 s com `drawn=129`, por quadro `draw_us=12756`, `request_layout_us=2489`, `prepaint_us=5244`, `paint_us=4283`, `views_rebuilt=28.8`, `taffy_nodes=371`, `quads=435`, `mono_sprites=957`. Depois, repouso: 21 janelas com `drawn=0 skipped=300`.
- Mixagem parada (`LM_PAGE=mixing`, sem bench), 60 s: CPU de 555 ticks em 20 s (27,7 % de um nucleo; `/proc/<pid>/stat`). Janelas de 5 s: inicio com `draw_us` de 64 a 118 mil (abertura da tela), depois rajadas de 1 a 25 quadros por janela com `draw_us` de 4,5 a 5,3 mil, `views_rebuilt=10-13`, `taffy_nodes=201-204`, `quads=226-231`.
- Mixagem tocando (`LM_PAGE=mixing LM_BENCH=play LM_BENCH_SECS=30`, o proprio modo de teste do app, sem clique), janelas em regime (apos o inicio): `drawn=162-180` por 5 s (~33 quadros/s), por quadro `draw_us=10875-14390`, `request_layout_us=2091-3044`, `prepaint_us=3050-3805`, `paint_us=4726-6665`, `views_rebuilt=10.5-13`, `taffy_nodes=205-259`, `hitboxes=54-62`, `quads=231-324`, `mono_sprites=257-302`.

Os numeros de inicio (janelas com 100 ms por quadro) ficam fora do regime: a tela ainda esta montando.

### Por que nao usar `cached()` (lido no codigo)

- `Workspace::render` (`crates/lm-gui/src/workspace.rs:940`) e a raiz. A barra (`render_bar`), o transporte (`transport::render`) e as abas (`render_tabs`) sao funcoes que devolvem elementos, nao views: nao ha o que cachear sem transformar cada uma em `Entity` (refatoracao maior, fora deste passo).
- As paginas (`composition`, `mixing`) sao views, mas leem `Core` (meters, posicao de transporte) a cada quadro. `View::cached` (`vendor/gpui-pre/src/view.rs`, `cached()`) so pula a reconstrucao se a view nao estiver suja; para ficar correta, teria de observar o `Core` (`cx.observe`) e ser notificada a cada `tell`, que e exatamente o que hoje faz o Workspace re-renderizar. Ou seja: a cache nao cortaria nada durante a reproducao, onde o custo esta (`views_rebuilt` 10-13 por quadro).
- Pela regra do gpui, `window.refresh()` (usado pelo timer do X11) anula a cache. Com o timer de 60 Hz, a cache seria descartada de qualquer modo.
- Nenhuma tela estatica foi achada que fique aberta no padrao: Configuracoes, Piano roll e Navegador so abrem com clique (nao medidos).

### Trabalho morto no Workspace: julgado e nao removido

- `workspace.rs:968-976`: `format!("{}/{}")` da chave do projeto e `to_string` de duas strings por quadro. Existe porque e a comparacao com `project_key`. Pode virar comparacao sem alocacao, mas o custo e de poucos microssegundos por quadro (ordem de 0,01 % do `draw_us` medido).
- `workspace.rs:983-990` (`status` clone e `dynamic_key`): so roda quando `!crate::menus::in_window()`; `in_window()` (`menus.rs:252`) e constante `true` fora do macOS. Nao roda no Linux: nao ha custo.
- `workspace.rs:1028` (`prefs` clone): copia o `Value` de preferencias por quadro. Nao pode ser emprestado: `render_bar(&prefs, cx)` precisa de `cx` mutavel enquanto `core.read(cx)` esta ativo. Trocar por `Rc` exige mexer em `Core`/`port` (fora de escopo).
- `workspace.rs:992-995` (`set_tooltips`/`set_note_names`): globais, uma escrita cada por quadro. Barato.
- `workspace.rs:1066-1190` (aprox.): 54+ `cx.listener` por render. Cada um e um `Box` pequeno; criar uma vez exigiria guardar os handlers em campos e reescrever o `key_context`. Custo estimado: dezenas de alocacoes pequenas por quadro, frente a ~11 ms de `draw`. Nao medido isoladamente.
- O painel de plugin (`panel.rs:3375-3396`, `format!` de id em `:3333`) ja foi tratado no G2 parte 1.

### Testes

- `cargo test --release -p lm-gui --offline --lib` (CARGO_TARGET_DIR do HD externo, sem mudancas): `94 passed; 0 failed`.
- Capturas (`recording_shots`) nao foram refeitas: nenhum arquivo de codigo mudou, entao a comparacao com o G2 seria identica por construcao.

### O que nao foi verificado

- Comportamento interativo (cliques, teclado, foco, docks): nao testado; nada foi clicado.
- Configuracoes, Piano roll, Navegador, Automacao, Passos: nao medidos (so se abrem com clique).
- Custo de CPU durante a reproducao: so custo por quadro (LM-FRAME) foi medido; o total de CPU em reproducao nao foi medido.
- Efeito de qualquer cache: nao existe, porque nada foi cacheado.
- Quanto custariam os 54 listeners e o `prefs` clone em microssegundos: estimativa, nao medicao.

### Proximo passo que valeria a pena (nao feito)

Transformar a barra e o transporte em views pequenas, cada uma observando so o dado que le (por exemplo, `Core` telemetry filtrado), e so entao `cached()`. Ganho provavel: a parte de chrome de `views_rebuilt`; a Mixagem continua dinamica durante a reproducao. Isto e refatoracao de `workspace.rs`, `transport.rs` e `ui`, com risco visual; fica como proposta, sem rebuild.

## Mixagem parada: o que redesenha (19/12, sem mudanca de codigo)

Resultado: a causa das rajadas de 4,5-5 ms NAO foi achada com certeza. Descobri duas coisas: (a) os gatilhos de redesenho do proprio app ficam em silencio com a Mixagem parada, e (b) a maior parte dos 23-27% de CPU ociosa nao e desenho da GUI, e sim threads do motor e de MIDI. As rajadas apareceram uma vez, com o binario de 11:40; nas cinco medicoes seguintes (binario de 12:45) nao apareceram.

### Gatilhos lidos (codigo)

- `crates/lm-gui/src/core.rs` `on_pump` (~linha 140-230): redesenha se `redraw`, `midi_changed`, `errors`, ou `changed` (com `state_changed`); ou, na faixa de 30 Hz, se `changed`, `notify_waits` ou `shown` com algum valor > 0.
- `crates/lm-gui/src/view.rs:101` `meter_fill`: pico <= 0,001 (-60 dB) vira 0. Ruido perto de -110 dB nao muda `shown`, e `shown` so guarda valores > 0 (`core.rs` `advance_meters`).
- `crates/lm-remote/src/client.rs:1611-1628` (`levels_same`, `meters_same`, EPS 1e-3): ruido abaixo de -60 dB e ignorado no cliente remoto. No modo `--in-process` esse caminho nao e usado; quem decide e `crates/lm-session/src/session.rs:2080` (`changed` so muda com a posicao ou `playing`).
- `crates/lm-gui/src/workspace.rs:1014` `pace::again` roda so com `animate` (`position.playing` ou `bench.view`), toasts ou `save_flash`. Com a Mixagem parada, `animate=false`; ha 1 toast fixo, mas ele nao arma o temporizador (nenhum quadro depois dos 5 primeiros segundos).
- `crates/lm-gui/src/pages/mixing.rs` (`render`, `read_engine`, `peak_db`): le medidores, relogio de clip e gonio a cada quadro, mas so e chamado quando o Workspace redesenha; nao dispara nada.
- A Mixagem nao chama `pace::again` (`grep` nas chamadas: so workspace, composition, automation, steps, effect_picker, piano_roll, instrument, panel, zynface).
- Caminho externo que redesenha: `vendor/gpui-pre-linux/src/linux/x11/client.rs:670` (Expose vira `windows_to_refresh`) e `vendor/gpui-pre-linux/src/linux/x11/window.rs:1287` (`refresh` chama o callback de quadro e marca `force_render`). Eventos de janela de outros programas (Expose, foco, ponteiro) entram por ai. Nao verificado.

### Evidencia (`LM_FRAME_STATS=1`, `LM_PAGE=mixing --in-process`, sem clique)

- Binario de 11:40, 60 s (run mix-idle3): CPU do processo 1420 ticks em 60 s (23,7 %). Janelas de 5 s: `drawn=57, 0, 0, 6, 13, 14, 30, 6, 12, 4, 3, 0, ...`. Rajadas entre 15 s e 60 s apos a abertura, depois repouso.
- Binario de 12:45 (com LM-WHY), 90 s, tres rodadas (`why1`, `why2`, `why3`): so a primeira janela desenha (`drawn=50-52`); depois `drawn=0 skipped=300` em todas as janelas. Carga inicial 6,3, 2,7 e 1,4.
- Binario de 12:45, 60 s com CPU por thread (`why4`): processo 2,5 % na thread principal (154 ticks), `lm-lead` 14 % (507, `crates/lm-render/src/anticipate.rs:88`), `lm-audio-dummy` 4,5 % (267, `crates/lm-io/src/dummy.rs:227`), `lm-midi-seq` 3,2 % (192, `crates/lm-io/src/mididev.rs:699`), `lm-midi-raw-out` 2,2 % (130, `crates/lm-io/src/mididev.rs:576`), `lm-render-0` 1,9 % (115). Soma de ~23 %.
- LM-WHY (ocioso, sem rajada): `changed=false`, `shown=0`, `midi_act=0`, `animate=false` em todos os quadros depois do inicio. Nenhum gatilho do app disparou.

Conclusao sobre o numero de 27,7 %: ele e CPU do processo inteiro. Na maior parte, sao threads de motor e MIDI (engine), nao desenho da GUI. Desenho ocioso medido: ~0 quadros/s depois do inicio.

### Mudanca de codigo

Nenhuma no resultado. Adicionei prints `LM-WHY` temporarios em `core.rs` (`on_pump`, funcao `lm_why`) e `workspace.rs` (`render`), compilei (build de 29 min, 12:45) e medi. Depois removi os prints dos dois arquivos (conferido com grep: nenhum `LM-WHY` nos fontes). O binario em `target-gl/release` (12:45) ainda contem esses prints (so logam com `LM_WHY=1`); reconstruir ou nao e decisao do usuario, porque a fonte ja esta limpa. Nao houve correcao, entao nao houve comparacao de CPU antes/depois nem de capturas.

### Testes

Nenhum teste rodado (sem mudanca liquida de codigo). `cargo test --release -p lm-gui --offline --lib` continua com 94 testes (medido na rodada anterior).

### O que nao foi verificado

- A origem das rajadas de 11:40: nao reproduzida em cinco rodadas. Hipotese nao confirmada: Expose ou eventos de ponteiro de outras janelas (caminho em `vendor/gpui-pre-linux`). Para confirmar seria preciso contar Expose/motion no X11 (instrumentar o vendor, sem mexer no motor).
- Se o toast fixo (`toasts=1` na Mixagem parada) causa algo fora da janela de 90 s: nao medido por mais tempo.
- Mixagem tocando, outras telas, interacao: fora do escopo.

### Proximo passo proposto (nao feito)

1. Medir o motor em ocioso: `lm-lead` (`crates/lm-render/src/anticipate.rs:88`) a 14 % e o maior custo; qualquer mudanca la e de engine, so depois de entender o teste `a_parameter_edit`. Proposta, sem edicao.
2. Se as rajadas voltarem, contar Expose e motion por janela no X11 antes de mexer na GUI.

## Diagnostico do teste a_parameter_edit (19/12)

Somente leitura do codigo. Nenhuma edicao de fonte, nenhum build, nenhum commit.

### O que o teste espera

- `crates/lm-render/tests/lead.rs:388-448`. A thread do teste instala o programa do lead com `install_new(lead.control(), ...)` (`lead.rs:402`), depois o programa vivo com `lead_input` (`lead.rs:404-410`). O teste nunca chama `LeadEngine::send` nem `LeadEngine::install`, e nunca manda Play. Os sinais que ele usa sao `lead.primed` e o proprio audio vivo.
- O primeiro bloco ouvido (`lead.rs:431-432`) precisa ser todo 1.0 (o `Constant` do lead, passando por `Gain`). O teste falha com zeros desde a primeira amostra.
- O gate do `heard` (`lead.rs:420`) espera `lead.primed(0, consumed + k)` ate `PATIENCE` (20 s, `lead.rs:19`). Depois do prazo, ele segue em frente mesmo sem o gate ter passado, e entrega o que o anel tiver (zeros se estiver vazio).

### O que o wrapper faz

- Nao ha wrapper no caminho do teste: `install_new` (`crates/lm-render/tests/common/mod.rs:455-461`) chama `install` (`common/mod.rs:60-62`), que chama `EngineControl::install` direto. Nao ha `unpark`.
- `lead.primed` (`crates/lm-render/src/anticipate.rs:223-226`) le `status.epoch >= epoch` e `status.primed >= frames`.
- `status.primed` e escrito pela thread do lead em `anticipate.rs:121`, `:141` e `:169`, sempre com `renderer.lead_primed()`.
- `Renderer::lead_primed` (`crates/lm-render/src/renderer.rs:597-605`) devolve `u64::MAX` quando o programa nao tem anel de saida (`unwrap_or(u64::MAX)`, linha 604). Ou seja: "sem anel" significa "nada a esperar" para o gate.

### Mecanismo (lido no codigo)

1. Logo apos `install_new`, o anel ainda nao existe no renderer do lead. Ele so aparece quando a thread do lead chama `render` (`renderer.rs:649`: `while let Some(install) = self.installs.receive()`). Enquanto isso, a thread esta no ramo sem anel (`anticipate.rs:~137-151`): renderiza 0 quadros, grava `status.primed = lead_primed() = u64::MAX` (`anticipate.rs:141`), e dorme.
2. Se a thread gravou `MAX` antes do install, `primed(0, n)` vira `true` para qualquer `n`. O gate do `heard` (`lead.rs:420`) passa de imediato.
3. O vivo le o anel, que ainda esta vazio, e sai zero. O teste ve zeros em `before` (`lead.rs:432`).
4. A janela termina quando a thread acorda, pega o install (no proximo `render` de 0 quadros) e grava `status.primed` com o anel de fato (0 quadros, `anticipate.rs:169`, `u64::MAX` nao aparece mais). Dai em diante o gate espera de verdade.

O tamanho da janela e o tempo de dormir da thread no ramo sem anel. Esse tempo e o que a mudanca de pausa altera:
- Versao atual (`anticipate.rs:146`, pausa de 1 ms com o lead parado): a janela tem no maximo ~1 ms apos o install, e pode ser ou nao ser maior que o tempo que o teste leva ate o primeiro `heard`. Pelo que li, nao ha garantia; o teste passa por margem de tempo (inferencia, nao medida).
- Rascunho de 50 ms (`scratchpad/anticipate.rs.new`, `IDLE_PARK`, linha ~151 do rascunho): a janela chega a ~50 ms, e o teste perde a corrida em todas as rodadas. Isso bate com o relato em "Pausa ociosa do lead em 50 ms" (falha em 5 de 5 rodadas).

### Resposta as perguntas

- O teste depende de a thread rodar em laco apertado? Nao. Com anel, a thread renderiza sem dormir enquanto ha espaco (`anticipate.rs:~166-180`) e dorme 400 us so com o anel cheio (`anticipate.rs:123`). O teste nao depende disso.
- O teste depende de um unpark de uma chamada que a mudanca removeu? Nao. O caminho do teste (`EngineControl::install`) nunca teve unpark, nem antes nem depois. O que o teste depende e de a thread pegar o install antes do primeiro gate, e isso depende da duracao da pausa sem anel.
- Falha de verdade deterministica? A falha com 50 ms vem do relato anterior (5 de 5 rodadas), nao foi reproduzida nesta leitura.

### Proposta de correcao (sem implementar)

Teste apenas, a opcao recomendada. `crates/lm-render/tests/lead.rs`, antes do primeiro `heard` em `lead.rs:431`: esperar o anel fluir, com prazo, como ja faz `crates/lm-render/tests/lead_park.rs:59-70` (`while !lead.primed(0, BLOCK) || !reader.flowing()`). O `reader` vem de `lead.link(2)` (`lead.rs:393`) e ja esta em escopo. Exemplo:

```rust
let until = Instant::now() + PATIENCE;
while !reader.flowing() {
    assert!(Instant::now() < until, "the lead engine never rendered into the ring");
    std::thread::sleep(Duration::from_micros(200));
}
```

Isso cobre o caso: "nada a esperar" (`MAX`) deixa de valer, porque o teste so comeca depois de o anel estar escrevendo. O teste continua provando a intencao (edicao de parametro ouvida dentro da antecipacao).

Impacto no playback real: nenhum com a correcao so de teste. O engine nao muda.

Ressalva que e engine (nao implementada aqui): para a pausa de 50 ms ser segura no playback real, o install no lead precisa acordar a thread (o wrapper `LeadEngine::install` com `waker.unpark()` do rascunho). Sem isso, um anel instalado em repouso pode ficar ate 50 ms sem ser pego, e o vivo le zeros nesse intervalo. Isso e mudanca de comportamento de engine e fica para decisao separada. `primed` devolver `MAX` sem anel e o contrato atual de `lead_primed` (`renderer.rs:604`) e nao deve mudar sem revisar `lm-session/src/anticipation.rs`.

### Nao verificado

- Build e execucao do teste nesta sessao: nao rodados (tarefa so de leitura).
- A corrida com 1 ms: a afirmacao de que ela e so probabilistica e inferencia; nao medi.
- Playback real e Acer/Mac: nao tocados.

## Correcao do teste a_parameter_edit (19/12, 13:20)
- Causa (diagnostico anterior): primed() e verdadeiro antes do lead pegar o install; o teste lia o anel vazio.
- Correcao so no teste: crates/lm-render/tests/lead.rs, antes de "let before = heard(", espera lead.blocks() > 0 com prazo PATIENCE.
- Resultado: `cargo test --release -p lm-render --test lead --test lead_park`: lead 4/4, lead_park 2/2.
- Motor intocado. Pausa de 50 ms na thread lead continua pendente: exige que o install acorde a thread (LeadEngine::install), e so depois medir CPU.

## Pausa de 50 ms com unpark no install (19/12)

### Mudancas

- `crates/lm-render/src/anticipate.rs:25`: constante `IDLE_PARK` = 50 ms.
- `crates/lm-render/src/anticipate.rs:152`: pausa sem anel e parado (`!is_playing()`, `lead_room()==usize::MAX`) passa de 1 ms para `IDLE_PARK`. Os caminhos com anel (`:111-128`, 400 us com anel cheio) e tocando sem anel (`:153-160`, passo de um bloco de 21,3 ms, espera de 1 ms em `:157` ate o passo) ficam iguais.
- `crates/lm-render/src/anticipate.rs:213-218`: novo `LeadEngine::install`, que chama `EngineControl::install` e depois `waker.unpark()`.
- `crates/lm-render/src/anticipate.rs:134`: comentario do ramo atualizado (quem acorda a thread).
- `crates/lm-session/src/anticipation.rs:304` e `:392`: `lead.engine.control().install(...)` trocado por `lead.engine.install(...)`.
- Ja existentes (nao mexi): `send` (`anticipate.rs:230`) e `stop` (`:255`) fazem unpark. Transporte passa por `send`; desligamento, por `stop` (e `Drop`).
- Parametros: escritos direto nos `ParamSlots` atomicos (`control_ref().params()`), sem wrapper. Nao acordam a thread; so sao lidos no render, que ja acontece com anel ou com install.

### Testes (em ordem, um cargo por vez)

1. `cargo check -p lm-render -p lm-session --offline`: ok. Avisos ja existentes (`anticipation.rs:109` `Commands` sem uso).
2. `cargo test --release -p lm-render --offline`: ok, tudo verde. lib 54, engine 29, it 12, lead 4, lead_park 2, lookahead 23, midimap 11, note_chain 4, stream 3. Log: `/tmp/claude-1000/s/826436309002/scratchpad/t50-render.log`.
3. `cargo test --release -p lm-session --offline --lib anticipation`: filtro sem casos (0 testes). Rodado `--lib` inteiro: 68 de 68 ok.
4. Build release (`lm-gui-app`, `lm-headless`): ok, 26 min 17 s, `linuxmusicbeta` de 13:49 (com as mudancas).

### CPU do lm-lead (ociosa, `LM_RENDERER=gl`, `--in-process`, PID 435269, parado por PID)

Medido por delta de `utime+stime` das threads `lm-lead` em `/proc/<pid>/task/*/stat`, depois de 20 s de aquecimento:

- Janela 1 (20 s): lm-lead 170 ticks = 8,50 %; processo inteiro 24,70 %. Load inicio 1,44 / fim 1,29 (1 min).
- Janela 2 (20 s): lm-lead 160 ticks = 8,00 %; processo inteiro 23,45 %. Load inicio 1,29 / fim 1,35 (1 min).

Sem baseline antigo medido nesta rodada (nao ha binario de antes com a mesma janela). A medicao anterior de lm-lead ocioso foi 14 % (ver "Mixagem parada" acima). Nao comparado diretamente: condicoes (carga, janela) diferentes.

Log da execucao: `/tmp/claude-1000/s/826436309002/scratchpad/app50.out` (sem panic; primeiro quadro desenhado). O app foi parado pelo proprio PID. PID 180861 (lm-headless) nao foi tocado.

### Nao feito / nao verificado

- Som ao vivo, MIDI e Acer/Mac: nao verificados. Nada foi clicado nem digitado.
- Latencia real de install com o lead parado (pela medicao, so o caminho de wrapper foi testado pela suite; nao medi o tempo ate o primeiro bloco depois de um install real na sessao).
- Nenhum commit; backups das versoes anteriores em `/tmp/claude-1000/s/826436309002/scratchpad/bak50/`.

## Logs com codigos (19/12)

Tabela: docs/codigos-log.md. Arquivo: `logs/flow.log` da pasta de dados, rotacao em 1 MiB (`flow.log.1`), linhas de no maximo 160 caracteres, so em eventos.

- Funcao unica: `lm_base::trace::line(codigo, texto)` e `trace::base(path)` (so o nome do arquivo), em `crates/lm-base/src/trace.rs`. Arquivo ligado em `lm-gui-app` e `lm-headless` no inicio.
- Contagem de pontos de log por prefixo: UI 4, CFG 1, ERR 3, IMP 9, PRJ 4, TRK 4, SRV 13. Total 38 pontos.
- Arquivos alterados: crates/lm-base/src/trace.rs (novo), crates/lm-base/src/lib.rs, crates/lm-gui/Cargo.toml (lm-base passa de dev-dependency para dependency; crate do proprio workspace, sem dependencia externa nova), crates/lm-gui/src/core.rs, crates/lm-gui/src/servers.rs, crates/lm-gui/src/workspace.rs, crates/lm-gui/src/screens/files.rs (so linhas de log; a logica de wait_length e a do lead ficaram iguais), crates/lm-session/src/port.rs, crates/lm-session/src/session.rs, crates/lm-remote/src/client.rs, crates/lm-remote/src/server.rs, crates/lm-gui-app/src/main.rs, crates/lm-headless/src/main.rs.
- Nao tocados: lm-render, lm-audio*, lm-io (device, record, mididev), callbacks de audio, paint/render/prepaint, pump de 100 Hz.
- Resultados: `cargo check -p lm-gui -p lm-session -p lm-remote --offline` ok (sem erro novo); `cargo check -p lm-gui-app -p lm-headless --offline` ok; `cargo test --release -p lm-gui --offline --lib`: 94 passed.
- Erros: Core::fail grava ERR-001 com a chave (cancelados nao). Erros de sessao ja iam para errors.log via notices; nao foi auditado cada `let _ =` do programa (ficou fora).
- Nao verificado: a escrita real de logs/flow.log em execucao; a rotacao; o Acer; volume de linhas em uso real (CFG-001 e UI-010 podem repetir em arrasto de controle ou repeticao de tecla, a confirmar).

## Verificacao da importacao e dos logs (19/12)

- Testes: `cargo test --release -p lm-gui --offline --lib`: 94 passed. `cargo test --release -p lm-io --offline --test it`: 25 passed (o modulo `resources` tem 11, os de importacao).
- Regressao do desistir da duracao: `an_import_whose_length_never_comes_gives_up_with_a_notice` em `crates/lm-gui/src/tests_remote.rs`. Um `FakePort` com os picos da copia em espera (`regenerate` por 1 h) faz `wait_length` esgotar as 1200 esperas; o teste confere que o aviso da mensagem aparece e que nenhuma faixa e criada. Passa com `cargo test -p lm-gui --offline --lib an_import_whose_length` (build debug: o modulo `tests_app` so existe com debug_assertions, por isso nao conta nos 94 da release). Nao restruturei o codigo.
- Log de fluxo (lido, nao executado): `logs/flow.log` em `prefs::data_dir()` (`~/.local/share/LinuxMusicBeta/logs/` sem `LINUXMUSIC_DATA`), definido em `lm-gui-app` e `lm-headless` ao iniciar. A rotacao ocorre antes de cada linha: ao passar de 1 MiB (1 << 20) o arquivo vai para `flow.log.1` (substitui o anterior). A linha pode passar do limite em no maximo uma linha; cada linha corta em 160 caracteres. Sem `set_file` a linha e descartada.
- Tempo de `import_file` (release, este PC, sonda temporaria, arquivo gerado de 30 s estereo float32):
  - 44,1 kHz para projeto 48 kHz (converte): 7,05 s
  - 48 kHz para projeto 44,1 kHz (converte): 6,13 s
  - 44,1 kHz para projeto 44,1 kHz (copia): 0,14 s
  - 48 kHz para projeto 48 kHz (copia): 0,14 s
  Gerar o WAV levou 0,16 s. Conclusao: a conversao de 30 s leva cerca de 7 s aqui; o limite de 60 s nao foi atingido por esta etapa. O prazo de `wait_length` comeca depois da operacao de importacao, na espera dos picos; esse tempo nao foi medido.
- Limpeza: `clean_import_leftovers` e chamado na abertura do projeto (`crates/lm-session/src/session.rs:3662`), entao o `.import-*.tmp` deixado no Acer deve ser removido ao abrir o projeto.
- Nao verificado: a importacao no Acer (sem ssh e sem app); o tempo de carga dos picos no Acer; a escrita real de `flow.log` em execucao e a rotacao na pratica; o motivo exato da falha relatada (o aviso agora aparece, mas o caminho que causou a desistencia no Acer nao foi reproduzido).

## Faixa de importacao com clipe em carregamento (19/12)

- Antes: `add_audio_track` so rodava quando a duracao estava pronta, entao o arquivo nao aparecia enquanto convertia, e uma falha parecia que nada aconteceu.
- Agora: `import_audio_in` (`crates/lm-gui/src/screens/files.rs`) cria a faixa e o item na hora (`add_loading_track`: item `kind audio`, `loading: true`, sem `lanes`, um compasso pela tabela de tempo). A faixa entra em ordem na chamada, por isso o `Batch` e o `settle_ticket` foram removidos.
- `wait_length` chama `fill_item` quando o comprimento chega (insere a lane com a fonte, fixa `length`, `loading: false`) ou `mark_failed` quando falha ou esgota o prazo (`error` com o codigo: `io.import.*`, ou `io.import.length_timeout`). A faixa fica nos dois casos.
- Esquema (`crates/lm-doc/src/schemas.rs`): os campos `loading` (bool) e `error` (texto) do item sao opcionais, sem mudar a versao.
- Desenho (`crates/lm-gui/src/pages/composition.rs`): item em carregamento mostra "carregando"; com erro, "erro: <codigo>" (textos em `locales/pt-BR/composition.txt`). A mensagem `io.import.length_timeout` agora diz que o clipe ficou com erro.
- Teste `an_import_whose_length_never_comes_gives_up_with_a_notice` (`tests_remote.rs`): agora confere que a faixa e mantida e que o item tem `error` = `io.import.length_timeout`, em vez de "nenhuma faixa".
- Nao coberto: o arrastar de arquivo sobre uma faixa existente (`browser_drop.rs`, `audio_on_track`) continua como antes. Desfazer enquanto carrega pode deixar a marcacao apontando para um item que nao existe mais (o `report` mostra o erro).
- Nao verificado: rodar o app, o Acer, a aparencia do clipe em carregamento.

## F4: lm-gl-renderer como adaptador sobre lm-gl-core / lm-gl-core-gl (19/12)

- Feito: `GlRenderer` (vendor/lm-gl-renderer/src/facade.rs) escolhe entre o adaptador (src/adapter.rs: converte a `gpui::Scene` para a cena do nucleo, `CoreAtlas` implementa `PlatformAtlas` por delegacao ao `GlAtlas` do nucleo, mantem superficie EGL, vsync, perda de contexto/`recover`, `GpuSpecs`, pulo de quadro identico) e o renderer antigo (src/renderer.rs, `LegacyGlRenderer`), por `LM_RENDERER=gl-old`. O antigo NAO foi removido: o gate passou uma vez so.
- Arquivos: vendor/lm-gl-renderer/src/{adapter.rs,facade.rs,lib.rs,renderer.rs (renomeado; slice_bytes/hash_bytes pub(crate))}, vendor/lm-gl-renderer/Cargo.toml (lm-gl-core e lm-gl-core-gl passam de dev-dependencies a dependencies, por path; o Cargo.lock raiz ganha esses dois pacotes path), vendor/lm-gl-core-gl/src/{renderer.rs (from_loader, draw_external, draw_to_target, read_target, set_text_params, gl_strings; render recebe o atlas e `premultiplied`),atlas.rs (insert_anonymous, remove_tile + 1 teste)}, vendor/gpui-pre/src/color.rs (`BackgroundKind`, `Background::kind()`), vendor/gpui-pre/src/scene.rs (`PaddedBool32::get`). Aditivo; API usada pelos CLAP mantida.
- Gate (HD reiniciou no meio; baseline regenerada): recording_shots (debug, 2560x1600) com `LM_RENDERER=gl-old` duas vezes e com o adaptador uma vez. 8 estaticos: sha256 iguais ao manifesto de baseline-capturas-f0.md (422da94d, 019ed849, fe091302 x6) e 0 pixels diferentes entre antigo e novo (PNG decodificado). Os 7 ao vivo diferem entre execucoes, como ja documentado.
- Testes: `cargo test --release -p lm-gui --offline --lib`: 94 passed. lm-gl-core-gl: 20 passed (15 unit + 5 offscreen); lm-gl-core 33 (nao mexido).
- Smoke release (`linuxmusicbeta`, DISPLAY :0.0, 25 s, parado por PID): adaptador e antigo mostram "first frame drawn and swapped ok (1366x713...)" e nenhum erro LM-GL; LM-GL-STATS presente nos dois.
- Nao verificado: Acer, macOS/Windows, recuperacao de contexto perdido (codigo portado, sem teste), tempo de CPU da conversao por quadro (nao medido), transparencia (LM_GL_TRANSPARENT), gradiente Oklab/padroes (viram cor solida; o app nao usa). `examples/core_parity.rs` agora compara adaptador com o nucleo (paridade trivial); nao reexecutado. Segunda passada do gate (para remover o renderer antigo) nao feita.

## B3 e B1
Feitos na rodada seguinte: ver "F4 segunda passada", "B3" e "B1" mais abaixo.

## Aviso de dispositivo de audio e desfazer na importacao (19/12)

- Aviso: `device_fallback_notice` (`crates/lm-session/src/session.rs`) levanta o aviso `audio.device.fallback` (args `wanted`, `used`=dummy, `reason`=chave do erro) quando o dispositivo escolhido nao abre ou nao liga e a sessao segue no Dummy; linha de log `CFG-010`. A mensagem pt-BR esta em `locales/pt-BR/errors-session.txt`. O dispositivo escolhido e as preferencias nao mudam.
- Teste: `crates/lm-session/tests/it/device_fallback.rs` (aviso levantado com um dispositivo ALSA que nao existe; nao levantado com o Dummy).
- Desfazer: `fill_item`, `mark_failed` e a desistencia por prazo (`files.rs`) conferem `item_exists`; se o item sumiu, descartam em silencio (`IMP-030`), sem erro e sem recriar a faixa. Teste `an_undo_while_an_import_loads_drops_its_late_result_quietly` (`tests_remote.rs`).
- Nao verificado: o app real, o Acer, o aviso na tela com o PC (hw:CARD=PCH,DEV=3).

## F4 segunda passada (20/12)

- Capturas estaticas com o adaptador (renderer padrao do teste), duas execucoes de `recording_shots` (debug, 2560x1600): execucao 1 com o codigo da B3 (`shots-b3a`), execucao 2 com B3+B1 (`shots-b3b`). Os 8 estaticos (01, 05, 10 a 15): sha256 iguais ao manifesto da baseline (422da94d, 019ed849, fe091302 x6) e `cmp` byte a byte igual aos PNG da baseline (`shots-old1`): 0 pixels de diferenca nas duas execucoes. Os 7 ao vivo nao entram (variam).
- Custo do adaptador por quadro, release, Mixagem tocando (`LM_PAGE=mixing LM_BENCH=play`, `LM_FRAME_STATS=1`, janela de 20 s de CPU apos 15 s): a maquina estava com carga de 6 a 14 e com limitacao termica (`idle_inject` a 39 %), nao abaixo de 2. Resultado: sem diferenca mensuravel acima do ruido.
  - Binario antes de B3/B1 (carga 9 a 14): CPU em 20 s (1 nucleo = 2000 ticks) adaptador 1167 e 1116, antigo 1206; `draw_us` por quadro adaptador 695, 619, 619, 777 mil; antigo 605, 569, 715, 847 mil (quadros de 5 a 9 por janela, a maquina estava saturada).
  - Binario depois (carga 7 a 9): CPU adaptador 1205, antigo 1224; `draw_us` medio de 3 janelas adaptador 131 mil, antigo 166 mil. Mesma cena nos dois: 3679 quads, 848 paths, 2696 mono, 15 poly, 2079 nos, 11 views.
  - Conclusao honesta: a conversao do adaptador nao aparece acima do ruido (as diferencas vao nos dois sentidos conforme a carga). O custo da conversao isolado nao foi medido (precisaria de contador proprio). Carga nao ficou abaixo de 2 em momento nenhum.
- `LM_RENDERER=gl-old` mantido (nao removido; Acer pendente). Com `PolychromeSprite` maior (120 bytes) o antigo roda (stride por `size_of`; teste de tamanho atualizado para 120) mas ignora a transformacao de sprites policromaticos.
- Nao verificado: Acer; custo isolado da conversao; carga baixa.

## B3: transformacao em PolychromeSprite (20/12)

- Fork gpui-pre: `PolychromeSprite.transformation` (campo novo, identidade por padrao: `vendor/gpui-pre/src/scene.rs:767`); `Window::paint_image_transformed` (matriz em pixels de dispositivo), `paint_image_rotated` (gira em radianos no sentido horario sobre o centro do sprite ja alinhado ao pixel) e `paint_image_inner` (`vendor/gpui-pre/src/window.rs:5337`, `:5361`, `:5381`; enum `ImageTransform` em `:1212`); `paint_image` e `paint_emoji` seguem com identidade.
- Nucleo: `PolySprite.transformation` (`vendor/lm-gl-core/src/primitives.rs`), instancia policromatica de 96 para 128 bytes (`POLY_WORDS` 32: matriz em i6, translacao em i7; `vendor/lm-gl-core-gl/src/pack.rs`), 8 atributos (`renderer.rs`), shader `poly.glsl` aplica a transformacao como o mono (`apply_transform`), recorte tambem no espaco transformado. Um sprite transformado nao aplica a mascara de cantos arredondados (o SDF vive no espaco sem transformacao): documentado no campo.
- Adaptador: `vendor/lm-gl-renderer/src/adapter.rs` converte o campo. Renderer antigo: so o teste de tamanho (120). wgpu: `shaders.wgsl` (struct, vertice transformado, SDF so com identidade) e `shaders_webgl.wgsl` (stride 30 palavras, `read_transformation`). NAO compilados nem testados (a crate wgpu nao esta no build do Linux): risco aberto para o Acer se ele usar wgpu.
- Item dinamico migrado: o indicador dos knobs `Styled` (uma linha sobre a arte do plugin; quadrado e centrado; usado por kicker, cmtorgan, compressor, freeboy, monstro, etc.). Antes: uma imagem por grau inteiro (`draw_knob` com o angulo, `panel.rs` `control_image`). Agora: uma imagem com a linha a 0 grau, em cache, e o `paint` gira com `paint_image_rotated` (`crates/lm-gui-plugins/src/panel.rs`: `rotates_as_sprite`, `cache_image`, tupla de imagens com `Option<f32>`). `LM_KNOB_SPRITE=0` volta ao caminho antigo para comparar. Contador `panel::IMAGES_RASTERIZED`.
- Testes: lm-gl-core 36 passed (33 + 3 novos: identidade, 90 graus de um tile 2x2, translacao); lm-gl-core-gl 23 passed (16 unitarios + 7 offscreen; novos: `poly_matrix_sits_in_the_last_two_attributes`, e na GPU real (Mesa HD4000) o tile 2x2 a 1:1 gira 90 graus e translada, pixel a pixel); lm-gui-plugins (debug) 219 passed, 2 falhas que nao tem a ver com a mudanca (`wip_page`: permissao negada ao gravar arquivo; `every_text_has_its_translation`: textos de outros paineis sem traducao pt-BR), com o teste novo `a_styled_knob_turns_without_new_images` passando.
- Antes/depois (teste, debug, kicker, knob `gain`, 151 valores em todo o curso): antes (`LM_KNOB_SPRITE=0`) 151 imagens rasterizadas, 101 ms; depois 0 imagens, 86 ms (inclui layout e desenho do painel no teste). Nao ha LM_FRAME_STATS para essa pagina: o app nao abre um painel de plugin por variavel de ambiente; os numeros sao do teste, nao do app.
- Gate: capturas estaticas identicas (ver "F4 segunda passada"), teste do nucleo, comparacao antes/depois: cumprido. Visual do knob girado em tela nao conferido a olho: a linha girada e reamostrada (bilinear) e nao rasterizada de novo, entao fica um pouco mais suave que a versao por grau; nao ha comparacao de pixels.
- Nao verificado: Acer, wgpu, macOS, aparencia do knob girado em tela (so a matematica e o teste de GPU), knobs Styled nao quadrados ou fora do centro (caem no caminho antigo por `rotates_as_sprite`).

## B1: superficie retida em uma tela estatica (20/12)

- Escolha: a tela de Configuracoes (modal) vira `AnyView::cached(estilo)` no `Workspace::render` (`crates/lm-gui/src/workspace.rs:1232`, `cached_settings` em `:1268`; o estilo repete o tamanho de `modal_size(window, 1040, 720)`). O mecanismo e o `View::cached` do fork (`vendor/gpui-pre/src/view.rs`): sem notificacao da propria view, a arvore de elementos nao e reconstruida e as primitivas pintadas sao reaproveitadas. `LM_CACHE_SETTINGS=0` desliga.
- Invalidacao: a view nao e invalidada ao ler o `Core`; por isso `Settings` guarda `Reads` (preferencias, status, taxa do projeto, gravando, placas de entrada: `crates/lm-gui/src/screens/settings.rs:307`, `read_core` `:449`, `refresh_reads` `:463`) e o observador do `Core` chama `cx.notify()` so quando algum muda (identidade do no, depois igualdade). Os eventos da propria tela ja chamam `cx.notify()`.
- Medicao (release, Mixagem tocando com Configuracoes aberta: `LM_PAGE=mixing LM_BENCH=play LM_OPEN=Settings`, carga 6 a 7, com limitacao termica): cache ligado: `views_rebuilt=11`, `taffy_nodes=2079`; desligado: `views_rebuilt=30`, `taffy_nodes=2248` (a diferenca, 19 views e 169 nos, e exatamente a tela). `draw_us` por quadro (media de 3 janelas de 5 s): ligado 150 mil e 162 mil, desligado 171 mil e 203 mil (queda de 12 % a 20 %, com ruido grande por causa da carga). CPU em 20 s: ligado 1217 e 1230, desligado 1229. Mesmas contagens de quads (3679), paths (848), mono (2696): primitivas iguais.
- Gate: capturas estaticas identicas (0 pixels; as 8 da baseline na execucao `shots-b3b`, ja com B1); `cargo test --release -p lm-gui --lib`: 94 passed; no debug, os testes de Configuracoes (`settings_*`, `keymap_tests`, paleta) e `recording_shots`: 13 passed.
- Testes em debug da suite inteira do lm-gui (feita antes da B1, so com B3): 266 passed, 16 failed (efeito/explorador, canais da mesa, gravacao, dialogo remoto); nao investigados a fundo: nao tocam sprites; podem ser do outro agente (lm-session) ou ja existentes em debug (so `cfg(debug_assertions)`); a suite release segue em 94.
- Nao verificado: o cache em uso real (clicar, digitar, mudar de pagina com o mouse; teclado nos campos), hover/foco dentro da pagina cacheada fora dos testes, a pagina de Configuracoes com Core notificando 30 Hz com gravacao ativa, outras telas candidatas (Workspace chrome nao tentado: le telemetria).

## Triagem das falhas dos testes de debug (20/12)

Medicao: `cargo test --offline -p lm-gui --lib` em debug (CARGO_TARGET_DIR do HD externo): 282 testes, 265 passam e 17 falham (o refator tinha medido 266/16; o conjunto muda entre execucoes). Toggles testados (juntos e um a um nos 4 testes de mesa/menu): `LM_RENDERER=gl-old`, `LM_KNOB_SPRITE=0`, `LM_CACHE_SETTINGS=0`: nenhum muda o resultado. Os testes de lm-gui usam a plataforma de teste do gpui (sem GL), entao o renderer nem e exercitado; nenhum deles toca sprite girado nem a tela de Configuracoes.

| Teste | Veredito | Causa | Correcao |
|---|---|---|---|
| tests_record::a_musician_records_a_take_and_edits_it, a_musician_overdubs_through_the_interface | a (flaky) | falham na suite inteira (carga, relogio real do audio), passam sozinhos/em grupo pequeno; com os 3 toggles falharam 2 de novo, passam isolados em outras execucoes | nenhuma |
| tests_record::the_audio_arm_menu..., the_header_names_the_input_device..., the_pre_roll_and_the_count_in... (este so falhou na 1a execucao) | a (flaky) | idem: passam isolados | nenhuma |
| tests_interactive::the_mixer_creates_channels_for_all_the_tracks | a (flaky) | falhou na suite, passa isolado (esperou 3 canais, viu 2: tempo) | nenhuma |
| tests_app::the_interface_redraws_on_change_and_at_the_pace | a (carga) | "6 vezes em 10 s": conta de quadros em tempo real, falha com a maquina carregada | nenhuma |
| tests::desk_keys, renaming_a_channel, mixer_zoom::faders_and_names_are_hit_at_each_zoom | a (pre-existente, causa raiz so parcial) | na janela de teste (1920x1080) a mesa tem as tiras de y=110 a 1100: os nomes dos canais ficam em y=1072 e o clique no nome nao leva o foco a pagina (`has_focus` falso), entao as teclas nao chegam; independe dos toggles | nao corrigido: layout da mesa, fora do escopo (nao e sprite, renderer nem Configuracoes) |
| tests::strip_menu, the_track_menu_stays_inside_the_window, the_add_track_buttons_stay_reachable_with_many_tracks | a | "menu is drawn" / botao fora da tela: mesma familia (layout da mesa/composicao no tamanho da janela de teste) | nao corrigido |
| tests::effect_picker::swap_opens..., the_instrument_explorer_makes..., the_midi_effects_explorer_adds..., instrument_shots::every_instrument_of_the_explorer..., tests_app::the_real_program_makes_music_saves_and_reopens | a | o explorador e uma janela propria (`open_window` + `gpui_component::Root`): `effect_picker::current` nao acha a janela depois do clique; falha igual com os 3 toggles; nao toca o renderer | nao corrigido (causa na abertura da segunda janela da plataforma de teste, nao investigada a fundo) |
| tests_app::remote_files::the_dialog_cannot_be_walked_out_of_the_places | a | o servidor deveria recusar um caminho fora dos lugares e nao recusou (1 contra 0): nada a ver com sprite/Configuracoes (lm-remote/servers, mexidos em 19/12 14:16) | nao corrigido |
| lm-gui-plugins: wip_page | c | gravava num caminho fixo do Mac (`/private/tmp/claude-501/...`): permissao negada | corrigido: padrao agora `std::env::temp_dir()/lm-instkit-pics` (LM_RACK_FACES continua mandando) |
| lm-gui-plugins: every_text_has_its_translation | b/dados | 10 textos de paineis (gates_sta_level, ssl_bus_comp) sem pt-BR | corrigido: 10 linhas no fim de locales/pt-BR/panels.txt (e o unico locale que existe) |
| lm-gui-plugins: a_styled_knob_turns_without_new_images (so em execucao paralela: "4 images") | b (teste nosso, de hoje) | o contador `IMAGES_RASTERIZED` era global e outros testes em paralelo rasterizam imagens | corrigido: contador `thread_local` (panel.rs e tests.rs) |

Resultado de lm-gui-plugins depois: 221 passed, 0 failed. Nenhuma regressao de hoje (F4, B3, B1) encontrada nas falhas do lm-gui; as de causa nao fechada estao marcadas "a" por nao dependerem de nenhum toggle nem do caminho de desenho.

## Causas das 17 falhas de lm-gui (20/12)

A triagem anterior so provou que os toggles novos nao mudavam as falhas. Aqui cada grupo foi investigado (teste isolado, eprintln temporario, restaurado) ate a causa. Resultado: 3 bugs reais de produto (importacao remota, mesa maior que a janela, menu de faixa maior que a estimativa) e 2 suposicoes erradas de teste.

| Teste(s) | Causa raiz | Correcao | Evidencia |
|---|---|---|---|
| remote_files::the_dialog_cannot_be_walked_out_of_the_places | NAO era falha de restricao de caminho: o servidor recusa (`files::readable`, `remote.project.outside`). Bug real de produto: `import_audio_in` criava a faixa "carregando" com `Core::report`, que so devolve o item quando o apply e imediato; num core remoto o apply responde depois (`Pending::Waiting`), entao o item vinha `None`, a importacao NUNCA era pedida ao servidor e a faixa ficava carregando para sempre (qualquer importacao de arquivo do servidor ou upload num cliente remoto). O teste so contava faixas, entao o teste de importacao feliz (linha 400) tambem passava sem importar | `Core::apply_kept/take_applied` (resposta do apply guardada); `add_loading_track` devolve `Made::Item` ou `Made::Waiting`; `finish_import` roda quando o item e conhecido. Testes: o de importacao feliz espera nenhum item `loading`; o do caminho fora dos lugares espera o item com `error` e sem `loading` | eprintln: "no item" e nenhum `expect` do import; depois da correcao `tests_app::remote_files` 7/7 |
| 5 testes do explorador (swap_opens..., the_instrument_explorer_makes..., the_midi_effects_explorer_adds..., instrument_shots, the_real_program_makes_music) | nao era a segunda janela: o clique em "+ Instrument track" em t=0 depois de `open_real` nao chegava ao botao (botao desenhado, `add_track` nunca chamado; `open_for` nunca chamado). A interface so responde depois dos primeiros pumps do relogio de teste; sozinho o teste passava, dois em paralelo falhavam (0,3 s) | `open_real` avanca 12 x 50 ms do relogio de teste antes de devolver | 2 testes em paralelo falhavam sempre; com `advance_clock(600 ms)` antes do clique passam; suite effect_picker 12/12 |
| tests::desk_keys, renaming_a_channel, mixer_zoom::faders_and_names..., strip_menu, the_add_track_buttons_stay_reachable_with_many_tracks | bug real de produto: a mesa e a composicao dimensionavam a pagina por `CHROME_H` (transporte + abas = 82), mas no Linux a janela tem ainda a barra de menus propria (`menus::BAR_H` = 24, `in_window()`): a pagina comeca em y=106 e a mesa acabava 20 px abaixo da janela (1100 numa janela de 1080; 788 em 768), com os nomes das tiras (y=1072 em 1080, 768 em 768) fora da tela | `workspace::chrome_h()` (inclui a barra quando existe) usado em `mixing.rs` e `composition.rs` (`view_h`). Teste novo `the_mixer_strips_end_inside_the_window_at_each_screen_size` (1920x1080, 1366x768, 1280x720) | medido: antes desk y=110..1100 (1080) e 110..788 (768); depois 110..1076 e 110..764; nome da tira em y=745 no 1366x768 (visivel, 9,5 px de altura de caixa; nao foi gerado PNG) |
| tests::the_track_menu_stays_inside_the_window | duas causas: o teste clicava a faixa mais baixa mesmo parcialmente fora da janela (linha em y=798 de 800); e bug real: o menu da faixa estimava a altura em `n*22+8` mas as linhas mediam 23 e a borda soma 2, entao o grampo para dentro da janela falhava (menu acabava em 821 de 800) | linhas com altura fixa `ROW_H`=22 e estimativa `n*ROW_H+10`; o teste escolhe a faixa mais baixa vista inteira | falhava com "menu ends inside the window" (bounds 330+491), passa |
| tests_record (2 grandes + 3 de menu/pre-roll), the_mixer_creates_channels_for_all_the_tracks, the_interface_redraws_on_change_and_at_the_pace | dependentes de carga, sem causa de produto: sao de tempo real (dispositivo Dummy em tempo real, esperas de 20 s). Passam sozinhos (7/7 em 22 s) e falham em pontos diferentes a cada execucao quando a maquina esta saturada (10 loops de CPU: 2 a 4 de 7 falham em linhas diferentes) | `open_session` assenta o relogio como `open_real`; o teste dos canais repete o clique ate a faixa existir (com prazo); o teste de ritmo espera 3 s sem notificacoes antes de medir | NAO fechado: sob saturacao os testes de gravacao continuam falhando (ver abaixo) |
| tests::settings_device_applies_at_once | aparecia so na suite (256 em vez de 512): flaky de carga; passa 3 de 3 isolado | nenhuma | - |

Medicao da suite: com o paralelismo padrao a maquina (11 GB, 8 nucleos, termica) entra em swap (o processo chegou a 6,3 GB; `every_effect_of_the_real_session...` leva 257 s sozinho e 575 MB), a suite nao terminou em 50 min; com `RUST_TEST_THREADS=4` termina.

Contagem final (debug, `RUST_TEST_THREADS=4`): 280 passam, 3 falham (tests_record::a_musician_records_a_take_and_edits_it, a_musician_overdubs_through_the_interface, the_pre_roll_and_the_count_in_take_free_values), contra 265 / 17 antes; as 3 passam isoladas (tests_record 7/7 em 22 s). Release: 94 passam. Hipotese nao provada para as 3: durante a suite ha ate 24 sessoes reais vivas (threads lm-lead/lm-audio, 6,5 GB, 340 % de CPU) com so 4 testes rodando: sessoes de testes que ja acabaram nao sao encerradas, e isso disputa a CPU com os testes de gravacao (tempo real). Verificar o encerramento da `Session` no fim de cada teste. Verificacao da mesa em 1366x768 feita por limites de layout (nao ha PNG).

## Importacao em lote remota, vazamento de sessoes e falhas restantes (20/12)

**A. Ordem da importacao em lote.** `add_loading_track` usava `index = contagem de faixas do projeto local`. Num core remoto o projeto local so mostra a faixa quando a resposta do servidor chega, entao N arquivos de um lote pegavam o mesmo indice e cada insercao entrava antes das anteriores: ordem invertida (medido: take 4, 3, 2, 1, 0). Correcao: `Core::end_track_index` (maximo entre as faixas mostradas e o proximo indice ainda em voo) e `track_in_flight`/`track_settled`; no core local nada muda (apply imediato). Os caminhos usam a mesma funcao: select-all do navegador e o dialogo (`import_paths`/`import_server_paths`), a soltura no arranjo (`composition.rs` -> `import_paths`) e a soltura do navegador (`browser_drop::drop_entry` -> `import_audio_from`/`import_server_paths`) terminam todos em `import_audio_in`. Testes (tests_remote.rs): `a_batch_import_on_a_remote_core_keeps_the_order_of_the_files` (5 arquivos de 10/8/6/3/1 s, o mais longo responde por ultimo: 5 faixas, nomes na ordem, fonte e comprimento proprios, sem erro, nenhuma carregando; falhava antes da correcao), `a_failed_file_in_a_remote_batch_does_not_stop_the_others` (o do meio invalido mostra o erro, os outros 4 importam) e `a_batch_import_on_a_local_core_keeps_the_order_of_the_files`. Limite: a ordem de chegada dos comprimentos nao e controlada pelo teste (servidor real); o teste vale para qualquer ordem.

**B. Vazamento de sessoes.** Nao e do produto: `Session`, `LocalPort` e `LeadEngine` encerram no Drop (sonda: criar, pumpar 50x e largar a porta deixa so as threads do teste). Causa: o App de teste do GPUI nunca e desmontado (`quit` da plataforma de teste e vazio e a macro nao chama `TestAppContext::quit`), entao o `Core` e a sessao ficavam vivos ate o fim da execucao. Correcao no harness: `tests_app::close_with_the_test` (registrada nos 4 abridores) larga a porta ao fim da thread do teste ou na abertura do proximo (`Core::close_port`, so em teste). Tambem: o global do dialogo de arquivos guardava o `Core` forte (`filedialog::install`), agora fraco. Evidencia (effect_picker::the_*, 1 thread, antes -> depois): threads 30 -> 12, lm-lead 3 -> 1 (crescia 1, 2, 3 a cada teste), RSS 740 -> 910 MB e subindo -> estavel. Suite completa com threads padrao (8): termina em ~10,5 min (antes nao terminava em 50 min), sem lm-lead acumulado (1 a 5, os 5 sao testes simultaneos). RSS do processo ainda chega a ~6 GB com poucas sessoes: nao e sessao (13 threads, 1 lead) e sim o pico de testes pesados; sem swap relevante (444 MB). Nao investigado.

**C. Falhas restantes.** Sao de tempo real/carga, sem estado compartilhado: com a suite completa 4 falhas (settings_device_applies_at_once, os dois de gravacao, e meu teste remoto com arquivos de 30 s sob carga). Correcoes: clique repetido com prazo em `settings_device_applies_at_once`; `click` de tests_record espera o item desenhado (10 s); divisao repetida ate existir; 400 ms de quadros antes de ler `item_point` apos redo/undo; prazo de `run_until` 20 -> 60 s; arquivos do teste de lote menores. Resultado final no relatorio.

## Build release e importacao de ponta a ponta (20/12)

- Build: `CARGO_TARGET_DIR=.../linuxmusic-build/target-gl cargo build --release -p lm-gui-app -p lm-headless --offline`, exit 0, 24m38s (perfil release + debuginfo). `linuxmusicbeta` 500.049.560 bytes, `lm-headless` 161.359.352 bytes. Disco com 17 GB livres; o HD externo nao falhou.
- Cenario: `linuxmusicbeta` sem `--in-process` (inicia `lm-headless serve --daemon --socket`, modo cliente/servidor como no Acer), com `LINUXMUSIC_DATA`, `LINUXMUSIC_CONFIG` e `LINUXMUSIC_SOCKET` em `scratchpad/e2e`, DISPLAY=:0.0. Entrada real por xdotool (Ctrl+I, cliques, Ctrl+A). Capturas em `scratchpad/e2e/*.png`.
- 5 WAVs float32 estereo 48 kHz (3, 8, 15, 25, 40 s): importados pelo dialogo "Importar (MIDI, audio)" -> "Deste computador..." (dialogo GTK do sistema), seleciona tudo, Importar. Log: `IMP-020 import batch n=5`, 5 `IMP-010`, 5 `TRK-001 loading=true` (indices 0..4, na ordem do dialogo, t5..t1), 5 `IMP-012 import length ok` com samples 1920000/1200000/720000/384000/144000 (= 40/25/15/8/3 s a 48 kHz). Tudo terminou em ~0,7 s apos o clique (a primeira captura, a 0,7 s, ja mostrava as 5 faixas com forma de onda; o estado "carregando" das 5 nao foi capturado). `autosave.json`: 5 faixas; 5 .wav + 5 .peaks em `audio/` com os tamanhos certos. `errors.log`: so o aviso de ALSA (`alsa.link_unsupported`, fallback para dummy), nenhum erro de importacao.
- Caso lento: WAV 44,1 kHz de 60 s no projeto de 48 kHz: `IMP-010` 239,639 -> `IMP-012` 256,635 = 17,0 s (o clipe ficou "carregando" nas capturas ate ~15 s, depois com a forma de onda; samples=2880000 correto). A faixa aparece na hora, o clipe enche 17 s depois (a medida antiga de ~7 s era sem a GUI/outra carga). A GUI nao travou.
- Observacoes: (1) numa primeira execucao a janela de Configuracoes abre sozinha por cima do app. (2) Um Enter no dialogo GTK com o caminho de uma PASTA (autocomplete deixou `/t` no fim) produziu `IMP-020 import batch n=1` sem nenhuma faixa e sem erro visivel nem no log: importar uma pasta/caminho nao-audio falha em silencio (nao e o caso real do Acer, mas e um erro engolido).
- Nao exercitado: arrastar e soltar, o navegador interno do app (so lista a pasta de projetos do servidor; o campo de caminho e uma barra de migalhas, nao aceitou digitacao), reproducao de audio, o Acer.

## Importacao silenciosa de pasta e caminho invalido (20/12)

- Causa: `files::import_paths` descartava `Kind::Other` com `{}` (arquivo nao-audio, caminho inexistente: sem faixa, sem aviso), e uma pasta sem `projeto.json` era tratada como projeto (`project.open`) sem nenhum retorno visivel. O dialogo proprio do app ja entra na pasta com Enter; quem devolve o caminho da pasta e o dialogo GTK do sistema, que o app nao controla.
- Correcao (`screens/files.rs`): `refused` checa antes (inexistente -> `io.import.missing`; pasta que nao e projeto -> `io.import.is_folder`); `Kind::Other` -> `io.import.unsupported` (tambem na importacao da biblioteca, `import_server_paths`). `reject` mostra o aviso (Core::fail, ERR-001) e loga `IMP-024`. Todo lote termina com `IMP-023 n= noticed=`: cada arquivo vira faixa (carregada ou com erro) ou aviso. Mensagens pt-BR em `locales/pt-BR/errors-session.txt`.
- Teste: `tests_remote::a_folder_a_missing_path_and_a_text_file_are_refused_with_a_notice` (pasta, inexistente, .txt e um wav bom: so o wav vira faixa, 3 avisos com o texto certo, faixas + avisos = tamanho do lote).
- Janela de Configuracoes na primeira execucao: comportamento intencional (`lib.rs`, `build_workspace`: `first_run` abre `Screen::Settings`); nada alterado.

## Build release final (20/12)
- `cargo build --release -p lm-gui-app -p lm-headless --offline` saiu 0 em 19m01s.
- linuxmusicbeta 500075264 bytes (12:56:26); lm-headless 161359352 bytes (11:45:48, sem mudanca). sha256 em linuxmusic-build/release-final.txt (linuxmusicbeta 3cf7cbb9a772).
- `strings` encontra io.import.is_folder (2 ocorrencias). Smoke com dados isolados: abriu, primeiro quadro ok, Preferencias > Audio visivel; processos encerrados.

## Medicao de CPU em repouso (20/12)

### Condicoes
- Binarios finais de `linuxmusic-build/target-gl/release` (linuxmusicbeta 500075264 B, lm-headless 161359352 B). Nada compilado, nenhum cargo rodando.
- Carga (1 min) no inicio: 5,47; esperei ate 1,85 (13:00) e comecei a medir com 0,72-1,88; fim das janelas 0,8 a 4,3 (a de Mixagem terminou com 4,29: o proprio GUI usa ~45 %). CPU termicamente limitada por `idle_inject` (~39-40 % em todos os 8 nucleos, intel_powerclamp): todos os numeros sao RELATIVOS, de tempo de CPU consumido por thread (delta utime+stime em /proc/<pid>/task/*/stat, 60 s, % de um nucleo).
- Modo real cliente/servidor (`LINUXMUSIC_SOCKET` proprio; GUI + lm-headless filho, parados por PID depois). Dados/config novos: a janela de Configuracoes abriu sozinha (primeira execucao, 40-45 s de espera) e foi fechada com xdotool Escape; so entao medi (8 s depois). Capturas em `scratchpad/idle/s0.png` (Configuracoes), `s1.png` (Composicao), `s2.png` (Mixagem), `s3.png` (in-process). Dispositivo: ALSA caindo em dummy:dummy (sem som neste PC).

### (a) Composicao, parado, cliente/servidor
GUI (PID 240618) total 6,20 %: lm-midi-raw-out 1,87; lm-client-midi 1,78; main (linuxmusicbeta) 1,28; Timer 0,70; lm-midi-seq 0,12; Worker-0..3 ~0,07 cada.
lm-headless (PID 240621) total 17,03 %: lm-lead 5,98; lm-audio-dummy 3,02; lm-midi-seq 2,73; lm-midi-raw-out 1,85; main 1,53; lm-render-0 1,15; lm-disk 0,53; lm-remote-unix 0,22.
**Soma dos dois processos: 23,2 % de um nucleo.**

### (b) Mixagem, parado, cliente/servidor
GUI total 47,24 % (thread principal 45,09; midi-raw-out 0,80; client-midi 0,75). lm-headless total 13,28 % (lm-lead 3,92; audio-dummy 3,50; main 1,82; render-0 1,45; midi-seq 1,07; midi-raw-out 0,77; lm-disk 0,32). Soma 60,5 %. A Mixagem parada redesenha continuamente (ja registrado como "Mixagem parada redesenha em rajadas").

### (c) `--in-process`, Composicao parada (um processo, PID 241929)
Total 19,05 %: lm-lead 5,95; lm-audio-dummy 3,02; lm-midi-seq 2,92; main 2,22; lm-midi-raw-out 1,97; lm-render-0 1,32; Timer 0,70; lm-disk 0,53; Workers ~0,1.

### Veredito contra a linha de base (25 % antes; lead 8-14, dummy 4,5, midi-seq 3,2, raw-out 2,2, main 2,5)
- Alvo de ~2 % NAO foi atingido: 19-23 % na Composicao, 60 % na Mixagem. Ganho real e pequeno (25 -> 19-23 %); numeros com a CPU limitada e nao comparaveis em absoluto com a linha de base (condicoes diferentes, sem a mesma janela).
- lm-lead: 8-14 % -> ~6 %, queda real mas ainda o maior; esperado ~0,5 % com park de 50 ms, entao o park de 50 ms NAO esta sendo o caminho dominante (ver abaixo). lm-audio-dummy ficou em 3,0 (era 4,5); lm-midi-seq 2,7-2,9 (era 3,2); raw-out 1,9 (era 2,2), e em cliente/servidor ha um segundo par (GUI: raw-out 1,87 + client-midi 1,78), ou seja o MIDI total e ~6,5 %.
- Maiores restantes: (Mixagem) main do GUI 45 %; (Composicao) lm-lead, lm-audio-dummy, lm-midi-seq, depois os 1 ms de MIDI (raw-out x2, client-midi).

### Por que as 3 maiores acordam e menor mudanca (nao implementado)
1. **lm-lead** (`crates/lm-render/src/anticipate.rs:105-160`): parado e sem anel deveria dormir `IDLE_PARK` (50 ms, `:152`), mas o ramo de "sem espaco para um bloco" (`:105-122`) acorda a cada 400 us (`park_timeout(400us)` em `:121`) sempre que ha anel de fronteira com `lead_room() < block` e nenhum comando pendente; com um anel cheio (nada o le parado) a thread renderiza um bloco vazio a cada 400 us = 2500 vezes/s. Isso explica ~6 % mesmo com o park de 50 ms. Menor mudanca segura: nesse ramo, quando `!renderer.is_playing()`, usar `IDLE_PARK` em vez de 400 us (comandos/install ja dao unpark). Nao e constante unica: exige a condicao e teste (a_parameter_edit/lead_park).  Hipotese a confirmar contando wakeups (nao medido).
2. **lm-audio-dummy** (`crates/lm-io/src/dummy.rs:253-263`, `sleep_until`): driver falso em tempo real, acorda a cada periodo (bloco 256 a 48 kHz = 5,33 ms, ~188/s) e renderiza o motor inteiro. E a forma do dispositivo (relogio), nao desperdicio; so some com dispositivo real (no Acer tera driver real) ou ao pausar o dispositivo dummy quando nao ha nada tocando (mudanca de projeto, nao trivial). Menor mudanca: bloco dummy maior (4096 = 85 ms) para teste, via configuracao, sem codigo.
3. **lm-midi-seq** (`crates/lm-io/src/mididev.rs:518-519`): `client.read(timeout)` com 1 ms quando ha fontes de saida (`self.outputs` ou `sysex_outputs` nao vazios, sempre, pois o renderizador registra a sua), senao 50 ms; o comentario diz que e para olhar os aneis sem ninguem acordar a thread. O `MidiWaker` existe (`:752`) mas o renderizador nao o usa em todo push. Menor mudanca: dar `waker.wake()` a quem empurra para o anel (renderizador/sessao) e subir o timeout para 50 ms; exige teste de latencia do MIDI ao vivo (por isso nao e uma constante segura de uma linha).
Tambem: lm-midi-raw-out (`mididev.rs:634`, `park_timeout(1 ms)` com fila vazia) e lm-client-midi (`crates/lm-gui-app/src/clientmidi.rs:16`, `POLL` = 1 ms) acordam 1000 x/s; o raw-out nao recebe unpark no `push` (`mididev.rs:451`, `:881`), entao subir o 1 ms vira latencia de ate o novo valor em toda nota; o client-midi faz polling do ALSA local (sem fila com espera). Nenhum e uma constante provadamente segura.

### Item 4 (constante de uma linha)
Nenhuma proposta provadamente segura. Candidatas, todas dependentes de teste de latencia do MIDI (mididev.rs:634 `from_millis(1)`; clientmidi.rs:16 `POLL`; anticipate.rs:121 400 us) e documentadas acima. Nada alterado em crates/.

### Nao medido
Tocando; contagem de wakeups por segundo (so CPU); GPU; Acer/Mac; ganho do 50 ms contra binario anterior (nao ha binario antigo); repeticao das janelas (uma janela de 60 s por caso).

## Menos acordadas em repouso (lead e MIDI) (20/12)

### Passo 1: lm-lead (feito)
- `anticipate.rs`, ramo "sem espaco no anel": parado (`!is_playing()`) espera `IDLE_PARK` (50 ms) em vez de 400 us; tocando segue 400 us. Comando de transporte, install e stop ja dao unpark (e comando pendente desvia deste ramo), entao nada espera os 50 ms.
- Novo teste `crates/lm-render/tests/lead_start.rs` (anel cheio, parado; 30 vezes Play/Stop; tempo ate `primed(epoca+1, bloco)`). ANTES da mudanca: mediana 107 us, p90 209 us, max 254 us. DEPOIS: mediana 104 us, p90 165 us, max 586 us (maquina com carga 12; um outlier). Sem regressao de latencia.
- Testes: `cargo test --release -p lm-render` tudo verde (lead 4/4, lead_park 2/2, lead_start 1/1, a_parameter_edit dentro de lead); `lm-session --lib` 68/68.
- Efeito colateral aceito: com o transporte parado, um parametro editado num no antecipado so e aplicado ate 50 ms depois se nada mais acordar a thread (nenhum teste detectou).

### Passo 2: MIDI (feito, com back-off em vez de espera por dado)
- `lm-midi-raw-out` (`mididev.rs`): dorme ate o proximo evento ficar devido (maximo `RAW_IDLE` 50 ms, antes 1 ms); a thread do sequenciador e `set_raw_outputs` dao unpark a cada push. Teste `raw_latency::raw_event_is_written_promptly` (200 eventos, arquivo comum como dispositivo): ANTES (1 ms, sem unpark) mediana 166 us, p99 1,24 ms, max 6,3 ms; DEPOIS mediana 63 us, p99 0,50 ms, max 1,02 ms.
- `lm-midi-seq`: timeout de leitura com fontes de saida: 1 ms enquanto houve MIDI (entrada ou saida) nos ultimos 100 ms; 10 ms depois. Evento de entrada acorda a leitura na hora (volta a 1 ms). Latencia adicional limitada: o primeiro evento de SAIDA depois de uma pausa >100 ms espera ate 10 ms ate a thread olhar o anel (o renderizador nao acorda a thread; eventos levam `at` com antecedencia, mas nao medi). Nao ha teste (exige ALSA seq com destino).
- `lm-client-midi` (`clientmidi.rs`): `run` agora usa o trait `Forward`; espera 1 ms enquanto ativo (100 ms), 10 ms depois. Testes: ativo, 200 eventos: mediana 0,91 ms, p99 1,09 ms (como antes: o laco e o mesmo a 1 ms); primeiro evento apos pausa: mediana 6,8 ms, max 12,0 ms (limite IDLE_POLL 10 ms + jitter). Esse e o custo de latencia: ate ~10 ms no primeiro evento depois de uma pausa (o carimbo do evento e o original).
- Testes: lm-io 21+3+25+11 verdes; lm-gui-app clientmidi 3/3.

### Passo 3: medicao (20/12) - INCONCLUSIVA para CPU, conclusiva para acordadas
- Binarios copiados para `scratchpad/bin2` (lm-headless com as mudancas; linuxmusicbeta de 14:08 tambem as inclui). Composicao parada, cliente/servidor, mesmas condicoes da medicao anterior (Escape na janela de Configuracoes).
- O outro agente compilou sem parar: carga de 1 min ficou em 14-17 durante todo o periodo (nunca < 2 em ~1 h), com CPU limitada por idle_inject; o CPU por thread fica inflado e NAO e comparavel com os 23,2 % anteriores (soma medida 24,1 % sob carga 16: lm-audio-dummy 8,1 em vez de 3,0, que nao foi alterado, mostra a inflacao).
- Medida independente da carga: acordadas por segundo (voluntary_ctxt_switches, 60 s). Depois: lm-lead 19/s (antes ~2500/s pelo ramo de 400 us), lm-midi-raw-out 22/s (GUI e headless; antes ~1000/s), lm-client-midi 92/s (antes ~1000/s), lm-midi-seq do headless 168/s (antes ~1000/s), lm-midi-seq do GUI 42/s.
- Pendente: o lm-lead ainda mostrou 7,2 % de CPU com so 19 acordadas/s (~3,8 ms por acordada sob carga): o render de 0 quadros do ramo parado parece caro; investigar. Repetir a janela de CPU com a maquina quieta.

## Mixagem: custo da thread principal (20/12)

- Cena: release, cliente/servidor (socket proprio, dados temporarios, `LM_PAGE=mixing LM_TRACKS=8 LM_FRAME_STATS=1`; `LM_TRACKS=n` e novo em `lib.rs`), parado, sem sinal. Maquina com carga 7 a 14 (outro agente compilando) e limitacao termica: os tempos sao so relativos. Scripts em `scratchpad/mx/run.sh`.
- Passo 1, medido: in-process parado NAO redesenha (skipped=300 por 5 s). No cliente/servidor a Mixagem parada redesenha sem parar: antes (`LM_CACHE_STRIPS=0`) `taffy_nodes=5650`, `views_rebuilt=5`, `quads=9143`, `draw_us` 360 a 1200 mil (request_layout 53-210 mil, prepaint 99-390 mil, paint 183-630 mil), GUI main 32-40 % de um nucleo. A reconstrucao das faixas dominava layout e prepaint.
- Passo 3, feito: `pages/mixing/strip_cache.rs`: cada faixa normal e de retorno e uma entidade `StripView` em `AnyView::cached`, invalidada por `StripKey` (no do canal e das preferencias no Core, estado da pagina, rota da selecionada, valores vivos quantizados). O master fica sem cache. `LM_CACHE_STRIPS=0` desliga. Depois: `taffy_nodes=422`, `views_rebuilt=5`, `draw_us` 100 a 250 mil (mesma carga), prepaint 11-20 mil, paint ainda 95-190 mil (replay de 9143 quads/2245 paths; nao investigado). GUI main 28-46 % (CPU nao caiu de forma medivel por causa do redesenho continuo + carga).
- Passo 2, NAO atingido: o cliente remoto marca `changed` em ~80 % dos pumps (instrumentacao temporaria, removida): frames de display (~45/s, variam >1e-3 mesmo em silencio), load (>0,04) e meters; mixer em repouso segue redesenhando (alvo 0-2 views_rebuilt nao cumprido). Filtro de display/load no `lm-remote` testado e revertido (nao ajudou). Proximo passo: logar quais campos do display variam (provavel contador/relogio no quadro do rack) e filtrar no servidor ou no leitor da pagina.
- Bug achado e corrigido: `cx.notify` dentro do draw so vale no quadro seguinte (faixa velha por um quadro); `Window::mark_dirty_this_frame` novo no fork (`vendor/gpui-pre/src/window.rs`). Os numeros acima foram medidos ANTES dessa correcao (binario sem ela); a contagem de nos nao depende dela.
- Gates: capturas estaticas (Composicao; nao exercitam a Mixagem) 8/8 `cmp` identicas a baseline (antes da correcao do vendor, nao repetido); `cargo test -p lm-gui --lib` debug 287 passed (a primeira rodada tinha 1 falha, `an_inserts_extra_output_is_sent_to_a_channel`, causa: o bug acima); release 94 passed.
- Nao verificado: release final com a correcao do vendor (numeros novos), hover/foco dentro das faixas em cache em uso real, Mixagem tocando com audio (medidores vivos reconstroem a faixa), Acer.

## Quadros de medidor em silencio e CPU em repouso (final) (20/12)

### A. Por que a Mixagem parada redesenhava (causa achada, corrigida)
Instrumentacao temporaria (removida) no `pump` do cliente remoto mostrou 3 causas somadas:
1. `RemotePort::pump` tratava TODO frame que nao era de telemetria (incluindo cada frame de display, ~10 nos x 30 Hz) como mudanca (`before.is_none_or(..)` dava `true`). O filtro anterior ("same_display") nao ajudou porque os frames nao sao iguais bit a bit.
2. Os frames de display do rack variam em silencio por ruido: correlacao +-0,015 em torno de 0 (indice 5), pontos do goniometro ~1e-6, loudness momentaneo (LUFS_M) em -103 dB oscilando 0,2 dB (idx 134), BUS_GR NaN/0. Corrigido em `lm-remote/src/client.rs`: `display_same`/`display_first_diff` comparam so o que a interface mostra (tolerancia por campo: correlacao 0,05; goniometro 2e-3; loudness 0,05 dB e tudo abaixo de -70 LUFS e silencio; demais 1e-2; NaN igual a NaN; outros tipos 1e-3). O frame mostrado so troca quando muda de forma visivel (sem deriva). Um frame de display so conta como mudanca se isso acontecer (`display_moved`).
3. `load` da telemetria alternava 0,08 <-> 1,2 a cada frame (30 Hz) em motor parado: (a) o renderizador contava na carga o bloco de 0 quadros do lead (orcamento de 1 amostra, 20,8 us), corrigido em `lm-render/src/renderer.rs` (`if frames > 0`); (b) sobra ruido de escalonador (idle_inject) no motor vivo: `same_telemetry` ignora o `load` quando o transporte esta parado (`idle_load`); tocando/gravando segue contando.
- Testes novos (lm-remote): `display_noise_tests::silence_is_not_a_change` (100 frames de silencio = 0 mudancas; nivel real, contador de clip, loudness que aparece e outro tamanho = mudanca) e `a_stopped_engines_load_is_not_a_change`.
- Nao muda o que a interface mostra quando algo muda de verdade; muda so o que conta como mudanca.

### B. GUI em repouso (cliente/servidor, parado, sem sinal, LM_FRAME_STATS=1, janelas de 5 s, depois de assentar)
- Mixagem (LM_PAGE=mixing LM_TRACKS=8): ANTES 25 a 36 quadros por 5 s (5 a 7 por s), views_rebuilt=5, draw 110 a 160 ms por quadro. DEPOIS: drawn=0 (skipped ~301) em todas as janelas apos a primeira (a primeira janela desenha 7 quadros do assentamento).
- Composicao (pagina inicial, Configuracoes fechada com Escape): DEPOIS drawn=0 por 5 s em todas as janelas. ANTES: nao medi com LM_FRAME_STATS (a Composicao nao era o caso redesenhando).
- Obs.: o numero intermediario (1 quadro por s) vinha de frames de display (correlacao) e de loudness; sumiu com a tolerancia.

### C. lm-lead (nao alterado)
- 19 acordadas/s (park 50 ms), ~45 ticks de CPU por 20 s = 2,2 % => ~1,2 ms por acordada. O bloco de 0 quadros (`render(frames: 0)`) e barato (~25 us, medido pela "carga" 1,2 do item A.3); NAO e o custo.
- Medido com `strace -f -k` do lm-headless (rodando como filho): em cada acordada o lead chama `Renderer::pass` e da jobs aos workers do pool (3-4 `futex wake` por acordada). O motor vivo continua a ler o anel de fronteira a cada bloco do dispositivo (188/s) mesmo com o transporte parado (`LeadReader::read`, anticipate/lead.rs), logo o anel nunca fica cheio parado: a cada 50 ms ha espaco para ~2400 quadros e o lead renderiza em tempo real o silencio do grafo antecipado. Esse e o trabalho (lead 2,1 % + lm-render-0 1,2 %).
- Pular exige: (1) o lead saber que o grafo esta ocioso (parado, sem comando/instalacao/MIDI ao vivo, ultimos N quadros escritos exatamente zero) e escrever zeros no anel sem rodar `pass` (novo `Renderer::skip_silent`), ou (2) o motor vivo nao ler o anel parado. Ambos mexem no contrato do anel/caudas de efeitos (reverb), com risco de perder cauda/MIDI ao vivo; nao implementado nesta rodada (sem ganho provado seguro e cada build custa ~30 min). Gate (lead 4/4, lead_park 2/2, lead_start 1/1) so se aplicaria a essa mudanca.

### E. CPU em repouso por thread (release final; 60 s; % de um nucleo; cliente/servidor; Configuracoes fechada com Escape)
Maquina: carga 1 min no inicio 1,5 a 2,9 (o proprio app e o idle_inject inflam; esperei ate 160 s sem passar de 2), `idle_inject` ~43 % em todos os 8 nucleos (intel_powerclamp), logo os numeros sao relativos, como antes.

| Thread | Composicao | Mixagem |
|---|---|---|
| GUI main (linuxmusicbeta) | 0,93 | 1,30 |
| GUI Timer | 0,75 | 0,85 |
| GUI lm-client-midi | 0,22 | 0,23 |
| GUI lm-midi-seq | 0,13 | 0,15 |
| GUI outras (Workers) | ~0,5 | ~0,65 |
| **GUI total** | **2,50** | **3,18** |
| lm-headless lm-audio-dummy | 3,22 | 2,97 |
| lm-headless lm-lead | 2,18 | 2,12 |
| lm-headless main | 1,28 | 1,68 |
| lm-headless lm-render-0 | 1,20 | 1,20 |
| lm-headless lm-midi-seq | 0,55 | 0,78 |
| lm-headless lm-disk | 0,50 | 0,60 |
| lm-headless lm-remote-unix | 0,22 | 0,25 |
| **lm-headless total** | **9,20** | **9,72** |
| **Soma** | **11,7** | **12,9** |

- Antes: 23,2 % (Composicao) e 60,5 % (Mixagem). Agora 11,7 % e 12,9 %: a Mixagem caiu ~79 % (main do GUI de 45 % para 1,3 %); a Composicao ~50 %.
- Alvo de 2 %: NAO atingido (11-13 %). Tres maiores restantes: (1) lm-audio-dummy 3,0-3,2 %: o dispositivo dummy em tempo real acorda a cada bloco de 256 (~188/s) e renderiza o motor vivo inteiro; some com dispositivo real/pausa do dummy parado; (2) lm-lead 2,1-2,2 % + lm-render-0 1,2 % (ver C: renderiza silencio em tempo real porque o motor vivo drena o anel); (3) GUI main + Timer 1,7-2,2 % (Timer = pump de 10 ms do Core/relogio do gpui, ~100 acordadas/s; main ainda trata esses pumps).
- Nao medido: tocando, in-process, Acer, repeticao das janelas.

### F. Verificacao final do release-final2 (21/12)
- lm-gui lib: release 94 passed; debug 287 passed (RUST_TEST_THREADS=4, ~9 min, nenhuma falha/flaky). Nenhum codigo alterado nesta etapa.
- Real (cliente/servidor, Mixagem, Play ~20 s com um clipe de 550 Hz): medidores se movem (LUFS M -13,8; TP -10,4; goniometro e VUs; capturas em scratchpad/m1/play1-3.png); tocando 66 a 131 quadros por 5 s; parado, drawn=0 (skipped ~300) por 5 s. A mudanca de display_same/idle_load nao suprime o movimento real.
- Nao verificado: medidores de multiplas faixas com 8 faixas tocando, Acer.

## Paint da Mixagem e renderer gl vs gl-old (21/12)
- Cena: release-final2, cliente/servidor, LM_TRACKS=8, LM_FRAME_STATS/LM_GL_STATS, Play (espaco) ou parado, 30 s. Carga da maquina ~9-10 e CPU estrangulada: so valem as razoes. As rodadas se sobrepuseram em parte e um GUI orfao meu (gdb) rodou ate o meio da matriz, entao os valores absolutos de CPU sao pessimistas.
- Mixagem tocando: 13-24 quadros/5 s, draw 165-325 ms, paint 130-260 ms (alta variacao pela carga), 9143 quads, 2245 paths, 5076 mono; GUI ~43-44 % de um nucleo (gl e gl-old iguais), servidor 34-45 %. Parada (gl e gl-old) e Composicao parada: 0 quadros/5 s, GUI 2,7-4 %.
- Composicao tocando: 85-100 quadros/5 s, draw 24-44 ms, paint 10-18 ms, 544 quads, GUI ~37 %, igual nos dois.
- gl vs gl-old: sem diferenca de CPU/tempo de quadro mensuravel (o tempo esta no gpui, antes do renderer); RSS pico Mixagem 210 vs 202 MB, Composicao 142 vs 142 MB. Portanto o renderer novo nao e mais leve nem mais pesado; o "60 % em repouso" nao reproduz (parado: 3-4 % do GUI).
- Onde vai o paint: amostragem com gdb (SIGUSR1 + bt da thread principal, 72 amostras): ~50 % em `Scene::replay` -> `insert_primitive` -> `BoundsTree::insert` (`find_max_ordering` 27/72), mais clone de Primitive/Path e drop de AnyElement. As StripView em cache so poupam layout/prepaint; o replay refaz a ordem de todas as primitivas a cada quadro (~6 us cada no CPU estrangulado).
- Corte tentado (laco no lugar de iterator no `find_max_ordering`): sem ganho (ratio 1,12 em teste A/B), revertido. Caminho real: replay sem recalcular a ordem (ordem relativa em cache por view ou camada propria para as faixas/medidores) ou nao redesenhar a faixa inteira por medidor; nao feito (muda z-order; exige gate de pixels).
- Testes lm-gui release (94) e capturas estaticas nao rodados: nenhum codigo ficou alterado. Instrumentacao: nenhuma no codigo (so scripts em scratchpad/pf).
