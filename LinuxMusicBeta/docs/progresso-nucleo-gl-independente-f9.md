# Progresso do nucleo GL independente: F9 (controles na janela CLAP)

Data: 19/12. Fase F9 de `docs/plano-nucleo-gl-independente.md`. Marco: a janela do strip mostra os 40 parametros como
knobs, faders, chaves e seletores, o mouse os opera (arrastar, roda, duplo clique, clique) e cada mudanca vai ao host
como gesto e valor no proximo flush. Decisoes em `docs/decisoes-automaticas.md` (linhas de 19/12 com "F9").

## O que a janela faz

- Seis paineis, na ordem do pedido: INPUT (GAIN, DRIVE, PAD, REALISTIC), FILTERS (HPF, LPF, MONO BASS, freq, chaves),
  EQUALISER (quatro bandas em colunas: HF, HMF, LMF, LF; ganho em fader, frequencia em knob, Q ou BELL ou X3 ou /3; IN
  e SERIES no topo), COMPRESSOR (THRESHOLD, RATIO, RELEASE, MODEL, SPEED, F ATT), GATE (THRESHOLD, RANGE, RELEASE, MODE,
  F ATT, EXPAND) e OUTPUT (medidor).
- Cada controle mostra o rotulo e o texto do valor, vindo de `value_text` (o mesmo de `value_to_text` do host).
- Knob: arrasta na vertical (150 px = faixa toda), Shift = fino, roda = passo, duplo clique = padrao. Escala log para
  Hz e s, como os knobs do app. Fader: o mesmo, 146 px. Chave: clique liga/desliga. Seletor: clique avanca (com volta),
  roda anda. Medidor: duas barras L/R vazias com escala dB.
- Redesenho so em expose, redimensionamento, mudanca propria e mudanca do host (comparada com o ultimo quadro, no timer
  de 33 ms).

## Arquivos

- `tools/clap-strip/src/panel.rs` (novo): layout (posicoes dos 40 controles e das secoes), mapeamento valor/posicao
  (linear e log), `Input` (press, motion, release, wheel), `Action` (Begin, Set, End) e `Panel::handle`. Puro: sem X e
  sem GL.
- `tools/clap-strip/src/paint.rs` (novo): desenha o painel no `lm_gl_core::Scene`. Formas com `Quad` (cantos
  arredondados), texto com `draw_label` do F8.
- `tools/clap-strip/src/gui.rs`: eventos ButtonPress, ButtonRelease, MotionNotify e roda no `pump`; `apply` (valor no
  `Instance::set_value` e eventos de saida); `emit` (gesto e valor como eventos de saida); `request_flush` pelo
  `clap.params` do host; o timer compara os valores com o ultimo quadro.
- `tools/clap-strip/src/lib.rs`: `params.flush` escreve os eventos de saida pendentes. Audio (`process`), parametros e
  estado nao mudaram. O tamanho padrao vem do painel.
- `tools/clap-strip/tests/panel.rs` (novo, 9 testes), `tests/gui_window.rs` (o tamanho esperado passou a vir do painel).
- `tools/clap-strip/examples/window_check.rs` (novo): ferramenta manual. Abre a janela como um host (ponteiros C,
  janela pai neste X server), manda mouse real por XTEST, captura com `xwd` e converte com `xwd2png.py`.
- `tools/clap-strip/Cargo.toml`: `x11rb` com a feature `xtest` em `dev-dependencies` (so para o exemplo).
- `tools/clap-strip/README.md`: a nota de GUI.

Nao tocados: `crates/lm-dsp`, `crates/lm-gui`, `vendor/gpui-pre`, raiz `Cargo.toml` e `Cargo.lock`. Sem commit, sem
Acer, sem Mac.

## Verificado

- Build `cargo build --release` (CARGO_TARGET_DIR no HD externo): sem erros, sem avisos.
- `cargo test --release -- --test-threads=1` em `tools/clap-strip`: 20 testes passam (2 unitarios, 3 `gui_window`, 9
  `panel`, 5 `strip_clap`, 1 `text_offscreen`). O teste de arrasto: `drag_on_a_knob_changes_the_value_and_its_text`
  (um arrasto de 60 px no knob HPF pelo `Panel::handle`, que e o mesmo handler que o pump chama com os eventos X; o
  valor sobe, o texto muda de "16Hz" para outro, e o gesto e Begin/Set/End). Os outros testes cobrem: layout com os 40
  parametros uma vez e sem sobreposicao; fader em dB; duplo clique; chave e seletor; roda; clamp no minimo; fino com
  Shift.
- Mouse real (XTEST disponivel neste X server): o exemplo arrastou o knob HPF 60 px para cima com ButtonPress,
  MotionNotify e ButtonRelease reais. HPF foi de 16 Hz para 55 Hz; um parametro mudou. No flush seguinte o host
  recebeu gesto de inicio, 12 valores e gesto de fim. Antes, o pump so tratava expose e configure; agora tambem
  trata os eventos de mouse.
- Mudanca do host: um flush de entrada com COMP RATIO = 0.70 e GATE MODE = Kick; a janela redesenhou sozinha no timer
  (`after_host.png`).
- Validador `clap-validator validate` em `clap-out/lm-channel-strip.clap`: 81 testes, 62 passaram, 0 falharam, 0 avisos,
  19 pulados (igual a F7 e F8).
- Staged: `/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/clap-out/lm-channel-strip.clap`.

## Captura (o que se ve)

Screenshots em `/tmp/claude-1000/s/826436309002/scratchpad/shots/`: `before.png` (antes do arrasto), `after_drag.png`
(HPF em 55 Hz) e `after_host.png` (RATIO 0.70, GATE MODE Kick, mudados pelo host). Olhei os PNGs:

- O layout esta limpo: seis paineis, titulos, rotulos e valores legiveis, sem sobreposicao depois da correcao (o anel
  dos knobs batia nos rotulos; foi afastado).
- Os knobs mostram o anel de pontos acesos ate o valor e o ponteiro; faders mostram a barra azul e o cap; chaves
  acesas em ambar com "on"; seletores com o nome (DRIVE "4558 op-amp", MODE "Kick").
- Ha espacos vazios no COMPRESSOR e no GATE (o terceiro item fica sozinho). Nao corrigi; e so composicao.
- Na tela deste PC, a barra de tarefas cobre o fim da janela (a area OUTPUT). O X server daqui tem a barra; a janela
  tem 734 px de altura.
- O medidor e estatico: barras vazias e a legenda "level: static (the meter is not fed yet)".

## Nao verificado

- Um host real (Reaper ou outro) abrindo a janela embedded ou floating, e a automacao gravada por ele. So o validador
  e a ferramenta de janela falsa.
- Aparencia comparada com o app: o layout segue a ordem e os rotulos do app, mas nao foi comparado pixel a pixel
  (o app usa gpui, nao importado).
- Roda do mouse e duplo clique com X real: testados so em memoria; o arrasto foi o unico gesto real.
- Medidor com nivel real: nao ligado ao DSP.
- Escala de DPI e redimensionamento: continuam fora (`can_resize` false, `set_scale` false).
- Hosts sem `clap.timer-support`: sem timer nao ha pump, entao o mouse nao chega (como F7).
- Gesto no meio do processamento: os eventos de saida saem no flush. Se o host so chamar process, a automacao espera o
  proximo flush (o valor ja chega ao audio pela escrita atomica).
