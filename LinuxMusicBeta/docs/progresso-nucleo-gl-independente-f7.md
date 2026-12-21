# Progresso do nucleo GL independente: F7 (janela GL no plugin CLAP)

Data: 19/12. Fase F7 de `docs/plano-nucleo-gl-independente.md`. Primeiro marco: a janela abre, o contexto GL 3.3 e
criado, a janela e limpa com uma cor, um quad e desenhado e o quadro e apresentado. Sem knobs (F9) e sem texto (F8).
Decisoes de cada passo em `docs/decisoes-automaticas.md` (entradas de 19/12 com "F7").

## O que foi feito

- `vendor/lm-gl-core-gl/src/egl.rs`: `EglContext::new_window(xid, visual_id)` (contexto 3.3 core com superficie de
  janela) e `swap()`. A config EGL e a primeira cujo `NATIVE_VISUAL_ID` bate com o visual da janela. O display vem de
  `EGL_PLATFORM_X11_KHR` com display nulo (Mesa abre o `DISPLAY`).
- `vendor/lm-gl-core-gl/src/renderer.rs`: `GlCoreRenderer::new_window` e `present_window(scene, w, h, clear)`.
  `render()` agora recebe o alvo (FBO ou framebuffer padrao) e a cor de limpeza; `render_rgba` continua com preto e o
  mesmo FBO. Os 19 testes do backend passam sem mudanca.
- `tools/clap-strip/src/gui.rs` (novo): extensao `clap.gui` com API `x11`, floating e embedded; `clap.timer-support`
  para ler eventos e redesenhar (expose, resize). O visual e lido da janela com x11rb (`GetWindowAttributes`).
  Embedded: o plugin cria uma janela filha da janela do host, do tamanho do GUI, e desenha nela.
- `tools/clap-strip/src/lib.rs`: campo `gui` em `Instance` (None ate o `create`), `inst` visivel no crate, e as duas
  extensoes em `get_extension`. Audio (`process`), parametros e estado nao mudaram.
- `tools/clap-strip/tests/gui_window.rs` (novo): 3 testes pela ABI C (API x11, preferencia embedded, tamanho com
  limites, e o ciclo create / set_parent / show / hide / show / destroy numa janela pai nao mapeada).
- `tools/clap-strip/Cargo.toml`: dependencias `lm-gl-core`, `lm-gl-core-gl` (path) e `x11rb` 0.13. O `Cargo.lock` do
  proprio crate foi reresolvido. Raiz, `crates/lm-dsp`, `lm-gui`, `vendor/gpui-pre` intocados.
- `tools/clap-strip/README.md` e descricao dos dois plugins atualizados ("Window GUI in progress (F7)").

Desvio do plano: o plano pedia `RawWindowHandle::Xlib` com o visual preenchido. Os headers Xlib existem, mas o host
so entrega a XID, nao o `Display*`. Por isso o EGL abre o proprio display (plataforma X11, display padrao) e o visual
vem de x11rb. O resultado e o mesmo: a config EGL casa com o visual da janela.

## Verificado

- `cargo test --release` em `tools/clap-strip` (com `--test-threads=1`): 3 de `gui_window` e 5 de `strip_clap`
  passam. Os 5 testes de audio e de estado sao os mesmos de antes.
- Janela na pratica: o teste `embedded_window_opens_draws_and_closes_on_the_x_server` usou o X server de `DISPLAY=:0.0`
  deste PC, com pai nao mapeado (nada aparece na tela). Mesa Intel HD Graphics 4000 (IVB GT2), GL 4.2 core
  (`LM-GL-CORE: info: GL_RENDERER=...`). O contexto 3.3 foi criado, o quadro foi desenhado e apresentado (swap), e a
  janela foi destruida sem erro.
- Validador (`clap-validator validate` no `.clap` staged): 81 testes, 62 passed, 0 failed, 0 warnings, 19 skipped.
  A contagem e a mesma de antes: esta versao do validador nao tem testes de GUI (nao ha teste `gui-*` na lista).
- `cargo tree -e normal` do `lm-clap-strip`: 0 linhas com gpui.
- Staged: `/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/clap-out/lm-channel-strip.clap`
  (build release com `CARGO_TARGET_DIR=.../target-clap`). Nenhum `cargo` estava rodando no inicio nem no fim.

## Nao verificado

- Um host real (Reaper ou outro) abrindo a janela embedded ou floating. Nada foi copiado para o Acer nem para o Mac.
- O aspecto da janela: nenhum pixel foi lido de volta nem comparado. O teste so prova que o contexto e criado e que o
  quadro e apresentado sem erro. A cor de limpeza e do quadro (`CLEAR`, `QUAD` em `gui.rs`) sao valores de teste.
- Janela flutuante (`show` sem `set_parent`): o caminho existe (janela filha da raiz) mas nao foi exercido no teste,
  para nao abrir janela na tela do usuario.
- Redimensionamento e escala de DPI: `can_resize` e false e `set_scale` devolve false. `set_size` reconfigura a janela,
  sem teste.
- Hosts sem `clap.timer-support`: a janela so redesenha em `show`/`set_size`, nao em expose.
- Comportamento com outro driver de GPU (o teste foi com Mesa Intel).

## Para F8 (texto) e F9 (knobs e faders)

- F8: um rasterizador de glifos (fontdue ou similar) que produz `AtlasKey::Glyph` no nucleo; o atlas e o
  `GlCoreRenderer::atlas()` ja existem. Falta o layout minimo de texto.
- F9: pintor por painel sobre `lm_gl_core::Scene` (knob, fader, chave, medidor, rotulo), com eventos de mouse no
  `pump` da janela (hoje o `pump` so trata expose e configure) e a ligacao com os parametros (`set_value` e
  `dirty`, a mesma via do host).
