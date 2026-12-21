# Progresso do nucleo GL independente: F8 (texto na janela CLAP)

Data: 19/12. Fase F8 de `docs/plano-nucleo-gl-independente.md`. Marco: a janela do plugin mostra texto desenhado pelo
atlas do `lm-gl-core-gl`, com um teste offscreen. Decisoes de cada passo em `docs/decisoes-automaticas.md` (linhas de
19/12 com "F8"). Sem knobs, faders, mouse nem ligacao com parametros (F9).

## Fonte e rasterizador

- Os paineis do app usam `Menlo` (`crates/lm-gui/src/pages/mixing/ssl.rs`, `mixing.rs`, `screens/about.rs`) e
  `.SystemUIFont`. Menlo e fonte da Apple e nao existe no repositorio nem no Linux. Nenhum `.ttf` ou `.otf` esta no
  repositorio do app.
- Fonte usada: FiraMono-Medium.ttf, licenca SIL Open Font License 1.1 (`tools/clap-strip/assets/FiraMono-LICENSE`).
  Copiada do crate `cosmic-text` 0.19.0 (pasta `fonts/`), que a distribui com a licenca.
- Rasterizador: `fontdue` 0.9.5 (MIT OR Apache-2.0 OR Zlib), Rust puro, so como dependencia de `tools/clap-strip`.

## O que foi feito

- `tools/clap-strip/src/text.rs` (novo): `Font` (carrega a fonte embutida com `include_bytes!`), `text_width` e
  `draw_label`. Cada glifo vai para o atlas como `AtlasKey::Glyph` (monocromatico) e e desenhado como um `MonoSprite`.
  A caneta e a linha de base sao arredondadas para pixel inteiro e o glifo e sempre rasterizado com subpixel 0.
  Layout simples: uma linha, avanco do fontdue, sem kerning.
- `tools/clap-strip/src/gui.rs`: a janela carrega a fonte uma vez (em `connect`) e desenha, sobre o quad do F7, 12
  linhas "NOME valor" (GAIN, DRIVE, PAD, HPF, LPF, COMP MODEL, COMP AMOUNT, GATE THRESHOLD, EQ ON, HF GAIN, LMF GAIN,
  LF GAIN) com `value_text` de `params.rs`. A lista de valores vem de `strip_lines(&Instance)` no `show` e no timer.
- `tools/clap-strip/src/lib.rs`: uma linha, `pub mod text;`. Audio, parametros e estado nao mudaram.
- `tools/clap-strip/tests/text_offscreen.rs` (novo): o teste do marco.
- `tools/clap-strip/Cargo.toml` e `Cargo.lock`: dependencia `fontdue`. Lock so do crate.

Nenhuma mudanca em `vendor/lm-gl-core` nem em `vendor/lm-gl-core-gl` (o caminho de glifos ja existia). Fora do crate:
raiz, `crates/lm-dsp`, `lm-gui`, `vendor/gpui-pre` intocados.

## Verificado

- `cargo test --release --test text_offscreen`: 1 de 1 passa. O teste desenha "GAIN" em branco num alvo offscreen de
  160x32 pelo `render_rgba`. Confere: a imagem nao e vazia; a caixa de tinta comeca perto do pen (x = 4), fica acima
  da linha de base (y = 24) e tem altura e largura minimas; a largura cabe no avanco medido; um segundo render com o
  mesmo renderer da os mesmos bytes; um renderer novo (contexto e atlas novos) da os mesmos bytes.
- `cargo test --release` completo do `tools/clap-strip` (com `--test-threads=1`): gui_window 3 passam, strip_clap 5
  passam, text_offscreen 1 passa. Sem warnings.
- Validador (`clap-validator validate` no `.clap` staged): 81 testes, 62 passed, 0 failed, 0 warnings, 19 skipped.
  Igual ao F7.
- Staged: `/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/clap-out/lm-channel-strip.clap`
  (copia do `liblm_clap_strip.so` do build release com `CARGO_TARGET_DIR=.../target-clap`). Sem cargo rodando no
  inicio nem no fim.

## Nao verificado

- O texto na tela real: nenhum pixel da janela foi lido de volta. O teste prova o caminho offscreen, que e o mesmo
  codigo de desenho (`render` e `present_window`), mas nao um screenshot da janela X.
- Um host real (Reaper ou outro) com a janela. Nada foi copiado para o Acer nem para o Mac.
- Acentos e caracteres fora do ASCII: a fonte os tem, mas o layout nao foi testado com eles.
- Escala de DPI: o texto e de 14 px fixos em pixels do dispositivo.

## Para F9 (knobs, faders, mouse, parametros)

- Mouse: o `pump` so trata expose e configure. Falta tratar `ButtonPress`, `MotionNotify` e `ButtonRelease`.
- Ligacao com parametros: os valores ja sao lidos do `Instance` (`strip_lines`). Falta escrever de volta com
  `set_value` e marcar `dirty`, pela mesma via do host (`clap.params`, `request_flush`).
- Pintor por controle (knob, fader, chave, medidor) sobre `lm_gl_core::Scene`, com a geometria dos paineis do app.
- Texto: a lista de 12 controles e provisoria. A tela de F9 deve decidir quais rotulos ficam e onde.
