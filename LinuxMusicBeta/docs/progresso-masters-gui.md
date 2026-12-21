# Progresso: janelas GUI dos cinco masters (CLAP)

Data: 19/12. Cada um dos cinco plugins de masterizacao ganhou uma janela como a do channel strip (F9): knobs, faders,
chaves e seletores para todos os parametros, mouse (arrastar, roda, duplo clique), valores ligados ao host pelo mesmo
caminho (gesto, valor e flush) e o mesmo regime de redesenho (expose, resize, mudanca propria, mudanca do host no timer
de 33 ms). Decisoes em `docs/decisoes-automaticas.md` (linhas de 19/12 com "Masters GUI").

## Onde esta o codigo

- `tools/clap-master/src/ui/`: framework copiado de `tools/clap-strip` e tornado generico por `Kind`:
  - `panel.rs`: layout (linhas de secoes, grade de controles), mapeamento valor/posicao (linear e log), `Input`,
    `Action` e `Panel::handle` (o mesmo handler que o pump de X chama).
  - `paint.rs`: desenho no `lm_gl_core::Scene`.
  - `gui.rs`: janela X, extensao `clap.gui` (API x11), timer, eventos de saida no flush.
  - `text.rs`: FiraMono-Medium via fontdue (copia em `tools/clap-master/assets/`, OFL).
  - `specs.rs`: as cinco janelas (titulo, secoes, controles, rotulos e nomes das escolhas).
- `tools/clap-master/src/lib.rs`: extensoes `clap.gui` e `clap.timer-support`, campo `gui` na instancia, `pr_flush`
  emite os eventos de saida da janela. O audio (`process`, `engine.rs`, valores, estado) nao mudou.
- `tools/clap-master/examples/window_check.rs`: ferramenta manual. Abre cada janela como um host, arrasta um knob com
  XTEST, captura com `xwd` + `xwd2png.py` e manda uma mudanca de host.
- `tools/clap-master/tests/ui_windows.rs`: testes da janela (8).
- `tools/clap-strip` nao mudou (20 testes continuam passando).

## Por plugin

Janela e parametros (todos os controles do plugin aparecem uma vez):

- **lm-ssl-bus-comp** (8): secao COMPRESSOR com THRESHOLD (knob), RATIO (escolha 2:1, 4:1, 10:1), ATTACK (escolha 0,1 a
  30 ms), RELEASE (escolha 0,1 s a 1,2 s e AUTO), MAKE-UP (knob); SIDE-CHAIN com SIDE-CHAIN HP (knob); KEYS com COMP IN e
  STEREO LINK (chaves). Sem o medidor de compressao.
- **lm-pultec-eqp1a** (9): LOW com BOOST, ATTEN (knobs) e FREQ (escolha 20 a 100 Hz); HIGH com BOOST, ATTEN, FREQ
  (escolha 3 a 16 kHz) e ATTEN SEL (escolha 5, 10, 20 kHz); BANDWIDTH com BW (knob); POWER com IN (chave).
- **lm-peak-limiter** (6): LIMIT com DRIVE (knob) e CEILING (fader); TIMING com RELEASE (knob, escala log) e AUTO
  (chave); STEREO com STEREO LINK (knob); CHARACTER com CHARACTER (escolha clean, fet, diode). Sem medidor de reducao.
- **lm-maximizer** (12): LEVEL com CEILING e GAIN (faders) e KNEE (knob); RELEASE com RELEASE (knob, log) e AUTO REL
  (chave); MIX com WET e RESIDUE (knobs); DETAIL com DECAY (knob), TRUE PEAK, DITHER 16, LISTEN (chaves); MODE com MODE
  (escolha hard, scaling, lookahead, maximiser). Sem medidores.
- **lm-master-stereo** (4): STEREO com WIDTH (fader), MONO BASS (knob) e BASS FREQ (knob, log); AIR com AIR (fader).

## Verificado

- `cargo test --release` em `tools/clap-master`: 8 testes do plugin (entrada, contagens, faixas, DSP, estado) e 8 da
  janela (todos passam). Testes de arrasto, um por plugin, pelo `Panel::handle`: SSL THRESHOLD, Pultec LOW BOOST,
  Limiter RELEASE (log), Maximizer RELEASE (log), Master MONO BASS. Mais: fader e Shift (fino = um decimo), chave e
  escolha (clique e roda), e cada parametro aparece uma vez sem sobreposicao.
- Mouse real por XTEST (X server `DISPLAY=:0.0`, Mesa Intel HD Graphics 4000, GL 4.2 core), um knob por plugin:
  - SSL THRESHOLD: 0,00 dBu para 10,00 dBu (limite do arrasto); 1 parametro mudou.
  - Pultec LOW BOOST: 0,00 para 4,00.
  - Limiter RELEASE: 200,00 ms para 1261,91 ms.
  - Maximizer RELEASE: 0,51 s para 2,00 s (limite).
  - Master MONO BASS: 0,00 % para 40,00 %.
  Em cada um: gesto de inicio, valor e gesto de fim no flush seguinte.
- Mudanca do host (evento de entrada no flush): a janela redesenhou sozinha no timer (SSL RATIO 10:1, Pultec LOW FREQ
  100 Hz, Limiter CHARACTER diode, Maximizer MODE hard, Master WIDTH 150 %).
- Capturas (olhei os PNGs): `/tmp/claude-1000/s/826436309002/scratchpad/master-shots/`:
  `ssl-bus-comp.png`, `pultec-eqp1a.png`, `peak-limiter.png`, `maximizer.png`, `master-stereo.png` (depois do arrasto),
  e `<nome>_before.png` e `<nome>_after_host.png` de cada um.
  - Layout limpo em todas: titulo, secoes, rotulos e valores legiveis, sem sobreposicao de controles.
  - Master Stereo tinha o titulo sobreposto a linha de ajuda (janela de 454 px). Corrigido com largura minima de 600 px.
  - Pultec: a secao BANDWIDTH repetia o rotulo do knob; o knob virou BW.
  - Os seletores mostram nomes (ratio "4:1", frequencias em Hz/kHz), e o texto dos knobs e o do host.
- Validador `clap-validator validate` nos cinco `.clap` staged em
  `/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/clap-out/`
  (`lm-ssl-bus-comp.clap`, `lm-pultec-eqp1a.clap`, `lm-peak-limiter.clap`, `lm-maximizer.clap`, `lm-master-stereo.clap`):
  0 falhas em todos. Testes: 81 (master-stereo: 44), passaram 60 a 61 (master-stereo: 33), 19 (11) pularam. Avisos
  so de `process-audio-denormals` (ja documentado no README: aviso de lentidao, nao falha).
- Build com `CARGO_TARGET_DIR=.../target-clap-master` (um por feature, `scratchpad/build-master.sh`): sem erros.
- `tools/clap-strip`: `cargo test --release -- --test-threads=1` com DISPLAY: 20 passam (2, 3, 9, 5, 1).

## Nao verificado

- Um host real (Reaper ou outro) abrindo a janela, embedded ou floating, e a automacao gravada por ele.
- Comparacao com o app: o layout segue a ordem e os rotulos dos paineis do projeto, mas nao foi comparado pixel a
  pixel (os paineis do app usam gpui, que nao foi importado).
- Medidores: nao desenhados (SSL compressao; limiter e maximizer reducao de ganho). Nenhum nivel chega a janela.
- XTEST so com knobs. Chaves, escolhas e faders foram testados so em memoria (`Panel::handle`).
- Roda do mouse e duplo clique: so em memoria.
- Redimensionamento e escala de DPI: fora (`can_resize` falso, `set_scale` falso), como no strip.
- Escolhas mostram nomes na janela e numeros no texto generico do host (o valor e o mesmo; o `value_text` do host nao
  mudou para nao alterar o estado).
- O exemplo `window_check` usa janela override-redirect e posicao fixa (480, 60): o gerenciador de janelas deste PC
  emoldurava a janela e uma janela de terminal de tela cheia tomava o ponteiro. E ferramenta manual, fora do plugin.
- Variante mono de cada plugin: a janela e a mesma (o `.clap` tem os dois ids); so o estereo foi aberto.

## Medidores ao vivo nos plugins

Data: 20/12. Item 7 da fila (roteiro-mestre 5n): o nivel do audio chega a janela. Antes: medidor do strip estatico e sem
barra de reducao nos masters.

- Audio (`process`): por bloco (cada pedaco de ate 512 quadros), pico de entrada, pico e RMS de saida de L e R, e a
  reducao de ganho. Tudo em `AtomicU32` (bits de f32) em `meter::Shared`: pico com `fetch_max` (para f32 nao negativo a
  ordem dos bits e a dos numeros), RMS com `store`, leitura da janela com `swap(0)` (nenhum pico entre duas leituras se
  perde). Sem alocacao, lock ou chamada de sistema.
- Custo em process: uma passada extra de leitura sobre o bloco de saida (abs, comparacao, soma de quadrados, 2 canais) e
  outra sobre a entrada (abs, comparacao); cerca de 5 operacoes simples por amostra e canal, mais umas 10 operacoes
  atomicas por bloco. O audio escrito nao e tocado (os testes "max diff 0" contra o DSP seguem iguais).
- Reducao de ganho: strip `ChannelStrip::reductions()` (porta, compressor); SSL `SslBus::reduction(c)`; limiter e
  maximizer pelo frame de display do proprio Processor (`display_channel`, ja no descriptor), lido apos cada bloco.
  Nao foi preciso derivar de entrada e saida.
- Janela: o timer de 33 ms le os atomicos, aplica retencao de 300 ms e queda de 20 dB/s (`meter::Ballistic`) e so marca
  a janela para redesenho quando algum valor muda 0,5 dB. Em silencio abaixo de -90 dB e sem mudanca nao ha redesenho.
- Desenho: strip: barras L/R com RMS (linha fina), escala -60 a 0 dB e leitura de pico; barra de reducao (0 a 20 dB, da
  direita) no COMPRESSOR e no GATE. SSL e limiter: secao GAIN REDUCTION. Maximizer: IN, OUT e GR.
- Testes novos (strip e master, `meter.rs`, 5 cada): seno de amplitude conhecida (0,5 = -6,02 dBFS; RMS -9,03), NaN e
  fetch_max, retencao e queda, redesenho so em degrau visivel e silencio sem redesenho, escala monotona.
- Capturas (olhei os PNGs), `/tmp/claude-1000/s/826436309002/scratchpad/meter-shots/<plugin>/level_a.png`, `level_b.png`,
  `silence.png` (seno 997 Hz a -20 e a -3 dBFS por `process` numa thread em tempo real com a janela aberta): strip com
  COMP AMOUNT 0,8 e gate range 30: saida -17,4 / -15,8 dBFS, reducao do compressor 13,7 / 29,2 dB, gate 0,1 / 0,0 dB,
  em silencio gate 30 dB e saida -inf. SSL (threshold -15 dBu, 10:1): 14,7 / 30,0 dB. Limiter (drive 12 dB): 0,0 / 10,0
  dB (= -3 + 12 - (-1) ceiling). Maximizer (gain 12 dB): IN -20,0 / -3,0, OUT -8,0 / -1,0, GR 0,0 / 10,0 dB.
  As barras mudam entre os dois niveis; escala legivel; sem sobreposicao.

Nao verificado: Reaper ou outro host real (taxa de chamada do timer, janela embutida); o Acer; o custo medido em CPU
(so contado em operacoes); o Pultec e o master stereo nao tem medidor; o medidor de reducao enche so ate 20 dB (a leitura
numerica mostra mais).

## Tamanho da janela e textos de escolha

Data: 20/12. A janela do strip (1156 x 734) era cortada pela barra de tarefas; a tela do Acer provavelmente e pequena.

- Escala: o layout e o desenho ficam em pixels de design; `scale = min(largura/design_l, altura/design_a)`. `Painter` (paint.rs, strip e masters) multiplica retangulos, raios, bordas e fonte por `scale`; texto nunca abaixo de 9 px. `Panel::set_ui_scale` e o mouse (press, motion, release, roda) dividido pelo `scale`, entao o hit-test e a distancia de arraste seguem o tamanho.
- Padrao: `size_for_screen` = design reduzido (mesma proporcao) para no maximo 90% da altura e 98% da largura da tela, lida da raiz X em `Gui::connect`. Nesta tela (1366x768): strip 1089 x 691 (escala 0,94); os masters (606 a 772 de largura, ate 594 de altura) cabem e ficam no design.
- Redimensionar: `can_resize` true; `get_resize_hints` com proporcao fixa; `adjust_size` mantem a proporcao, minimo 60%, maximo 4096, estavel (ajustar duas vezes nao muda); `set_size` ajusta antes de aplicar.
- Textos do host: strip ja dava o nome (ex. DRIVE "4558 op-amp"). Masters: so as escolhas tinham nome; agora tambem SSL ratio ("10:1"), attack, release ("AUTO"), Pultec LOW/HIGH FREQ e ATTEN SEL ("100 Hz", "16 kHz") e switches ("off"/"on"), e `text_to_value` aceita o nome.
- Testes: strip 29 (25 + 4: escala/tamanho de tela, adjust_size, fit_scale, hit-test a 0,7; o teste de tamanho de gui_window foi atualizado), masters 26 (22 + 3 de escala em 3 tipos e 1 de nomes). Validator oficial: 0 failed nos 6 .clap (so o aviso de denormals do DSP, ja existente); .clap copiados para `linuxmusic-build/clap-out/`.
- Capturas (olhei os PNG), `/tmp/claude-1000/s/826436309002/scratchpad/size-shots/`: `strip_default` (1089x691), `strip_small` (forcado 800x500 -> 787x500, escala 0,68), `strip_large` (1300x740 -> 1165x740), `strip_meters/level_b.png` (medidores vivos a -3 dBFS no tamanho padrao), `master_small` (800x500 ajustado), `master_min` (minimo 60%: SSL 521x166, maximizer 463x356). Nada cortado, OUTPUT inteiro visivel, texto legivel (no minimo 60% fica pequeno mas lido). Arraste real XTest no knob HPF muda o parametro em todos os tamanhos (HPF 16 -> 59 Hz no padrao; a distancia em pixels de tela vale mais quando a escala e menor, como esperado).

Nao verificado: Reaper ou outro host real (janela embutida num pai com tamanho do host, `set_size` vindo do host); o Acer; X com varios monitores ou barra de tarefas diferente (so a altura total da tela e usada, 90% deixa folga para uns 70 px).
