# Plano: nucleo GL independente do gpui (para os plugins CLAP)

Data: 19/12. Status: planejamento e inventario. Nenhum codigo alterado nesta etapa.

Objetivo: os plugins CLAP (`tools/clap-strip`, carregado no Reaper do Acer) precisam desenhar os paineis graficos da mesa sem o framework gpui. Hoje o renderizador GL (`vendor/lm-gl-renderer`) depende do gpui (`gpui-pre` 0.3.12, Cargo.toml do crate linha 19) e recebe o `Scene` do gpui. Este plano separa um nucleo sem gpui (lista propria de primitivas e atlas) de um adaptador fino que o app continua usando.

## 1. Inventario do que existe hoje

### 1.1 Arquivos de `vendor/lm-gl-renderer`

| Arquivo | Linhas | Papel |
|---|---|---|
| `src/renderer.rs` | 927 | `GlRenderer`: programas, VAOs, upload das instancias, desenho por lote, paths, offscreen |
| `src/atlas.rs` | 329 | `GlAtlas`: atlas de texturas GL, implementa `gpui::PlatformAtlas` |
| `src/egl.rs` | 320 | contexto EGL 3.3 sobre a janela X11 (XCB ou Xlib), contexto surfaceless |
| `src/lib.rs` | 49 | exports; `GlHeadlessRenderer` atras da feature `headless` |
| `src/shaders/*.glsl` | 963 (7 arquivos) | common, quad, shadow, underline, mono, poly, path_raster |
| `examples/clear.rs`, `draw_test.rs`, `offscreen.rs` | - | testes manuais (janela X11 e offscreen) |
| `examples/common/mod.rs`, `scene.rs` | - | janela X11 via x11rb; cena com uma de cada primitiva (171 linhas) |
| `Cargo.toml` | - | `gpui = { package = "gpui-pre", =0.3.12 }`, `raw-window-handle`, `glow`, `khronos-egl`, `etagere`, `image`; feature `headless = ["gpui/test-support"]` |

Crate fora do workspace (`exclude = ["vendor"]`), com `Cargo.lock` proprio.

### 1.2 Uso externo

- `vendor/gpui-pre-linux/src/linux/x11/window.rs`: enum `Renderer::Gl(lm_gl_renderer::GlRenderer)` (linha 19), `GlRenderer::new(&raw_window, GlSurfaceConfig)` (linha 863), e chamadas `update_transparency`, `set_subpixel_layout`, `max_texture_size`, `update_drawable_size`, `device_lost`, `recover`, `draw(scene)`, `needs_redraw`, `sprite_atlas()`, `gpu_specs`.
- `vendor/gpui-pre-platform/src/gpui_platform.rs` linhas 29 e 43: `GlHeadlessRenderer::new()` (feature headless).
- Nenhum uso em `crates/` (o app usa o renderizador so por essas duas vias).

### 1.3 Tipos gpui usados (contagem de nomes distintos)

Contagem feita por leitura de `src/` (renderer.rs, atlas.rs, lib.rs) e de `examples/`. "Dado" = estrutura de valores que pode virar tipo proprio sem mudar comportamento. "Comportamento" = trait, handle, estado ou funcao com logica do gpui.

**src/ (24 nomes distintos; 26 contando `Path` e `PathVertex`, alcancados por campos sem nome de tipo)**

| Tipo gpui | Onde (arquivo:linha) | Uso | Classe |
|---|---|---|---|
| `Scene` | renderer.rs:5-8, 418, 451, 596, 614, 695; lib.rs:5 | contenedor das listas (quads, shadows, underlines, mono/poly/subpixel sprites, surfaces, paths) | dado (container) |
| `Quad` | renderer.rs:6, 182, 601, 716-719 | primitiva; `size_of` == 160 (assert) | dado |
| `Shadow` | renderer.rs:6, 183, 602, 723-726 | primitiva; 112 bytes | dado |
| `Underline` | renderer.rs:6, 184, 603, 730-733 | primitiva; 64 bytes | dado |
| `MonochromeSprite` | renderer.rs:6, 185, 604, 737, 775 | sprite de glifo/icone; 112 bytes | dado |
| `PolychromeSprite` | renderer.rs:6, 186, 605, 741, 777 | sprite colorido; 96 bytes | dado |
| `Path`, `PathVertex` | renderer.rs:418-450 (campos `vertices`, `xy_position`, `st_position`, `color`, `clipped_bounds()`) | path (Loop-Blinn) | dado, mas `clipped_bounds()` e logica |
| `PrimitiveBatch` | renderer.rs:6, 713-758 | enum de lotes em ordem (`Scene::batches()`) | comportamento (ordenacao/agrupamento) |
| `Scene::batches()` | renderer.rs:713 | agrupa primitivas por tipo e ordem de desenho (`DrawOrder`) | comportamento |
| `Size`, `DevicePixels`, `size` | renderer.rs:6, 26, 149, 283; atlas.rs:14 | dimensoes | dado |
| `Background` | renderer.rs:434-435 | cor/gradiente do path, `repr(C)` de 72 bytes copiado por transmute | dado (layout de GPU) |
| `AtlasTextureId` | renderer.rs:765; atlas.rs:13 | identidade de textura do atlas | dado (identidade) |
| `AtlasKey`, `AtlasTile`, `AtlasTextureKind`, `Bounds`, `Point` | atlas.rs:12-14, 21-23, 88-100, 220-232 | chaves e retangulos do atlas | dado |
| `AtlasState`, `AtlasTextureList`, `AtlasBackend` | atlas.rs:13, 40-42, 112, 234-268 | estado do atlas gpui (listas, alocacao, remocao) | comportamento |
| `PlatformAtlas` | atlas.rs:14, 220; lib.rs:5 | trait: `get_or_insert_with`, `remove` (chamado a partir da pintura) | comportamento (trait) |
| `PlatformHeadlessRenderer` | lib.rs:5, 15-30 | trait do modo offscreen da feature `headless` | comportamento (trait) |
| `GpuSpecs` | renderer.rs:6, 315-324 | informacao de GPU reportada ao gpui | comportamento (adaptador) |
| `get_gamma_correction_ratios` | renderer.rs:7, 259 | funcao pura (ratios de contraste do texto, variavel `ZED_FONTS_GAMMA`) | dado/funcao pura; mover para o nucleo |

Contagem de comportamento em src/: 8 nomes (PlatformHeadlessRenderer, PlatformAtlas, AtlasBackend, AtlasState, AtlasTextureList, AtlasKey, GpuSpecs, PrimitiveBatch). Dados: 16. Borderline: `Scene`, `AtlasTile`, `AtlasTextureId`, `get_gamma_correction_ratios` (dados, mas acoplados ao atlas/cena do gpui).

**examples/ (15 nomes novos)**: `ImageId`, `RenderImageParams`, `RenderSvgParams` (chaves de imagem e SVG do atlas, comportamento), `BorderStyle`, `ContentMask`, `Corners`, `Edges`, `Hsla`, `TransformationMatrix`, `ScaledPixels`, `point`, `px`, `radians`, `linear_gradient`, `linear_color_stop` (dados e helpers). Em `examples/common/scene.rs` ha 28 itens importados. Os exemplos sao testes e nao entram no produto; servem de oraculo visual.

**Total no crate (src + examples): cerca de 39 nomes gpui distintos; em src/ 24 (8 de comportamento, 16 de dados).**

Outros pontos de acoplamento (nao gpui, mas que mudam a interface):
- `raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle}`: `renderer.rs:9, 122-140, 333, 366`; `egl.rs:12, 53-61`. Crate externo estavel, nao e gpui.
- Layout de memoria: os tipos sao copiados como bytes para os VBOs (`slice_bytes`, `transmute_copy`). Os `assert_eq!(size_of::<...>())` de renderer.rs:182-186 e 434 fixam o layout. Qualquer tipo proprio precisa de `#[repr(C)]` com o mesmo layout, ou o shader le lixo.

### 1.4 Contagem para lm-gui-plugins (somente nota, nao sera movido agora)

O pedido falava em 3 arquivos. A busca mostra 11 arquivos com `gpui` em `crates/lm-gui-plugins/src/`: assets.rs, filepick.rs, host.rs, image_cache.rs, lib.rs, pace.rs, panel.rs, raster.rs, thumbs.rs, zynface/mod.rs (10 fora de testes) e tests.rs (91 linhas de `use`/chamadas gpui, so testes). Nomes distintos de gpui nos 10 arquivos de producao: cerca de 50 (`App`, `Window`, `Entity`, `Context`, `Render`, `div`, `canvas`, `img`, `px`, `point`, `rgb`, `size`, `Bounds`, `Pixels`, `RenderImage`, `SvgRenderer`, `Hitbox`, `KeyBinding`, `actions!` e outros). Esses arquivos dependem da arvore de elementos do gpui (layout, eventos, text system) e nao sao o renderizador. O `raster.rs` (CPU) termina em `gpui::RenderImage`, que e o motivo do bloqueio registrado em `docs/decisoes-automaticas.md` (19/12).

## 2. Lado CLAP: o que o plugin precisaria

Estado de `tools/clap-strip`: crate proprio (`[workspace]` proprio), dependencias so `lm-dsp` e `clap-sys` 0.6.0. Sem GUI, sem gpui, sem raw-window-handle.

Como o renderizador abre o contexto hoje (`egl.rs`):
- Recebe `RawDisplayHandle` e `RawWindowHandle` de um `HasWindowHandle + HasDisplayHandle`. Cria o display EGL a partir da conexao XCB da janela (`EGL_PLATFORM_XCB_EXT`) ou, se faltar, abre um Display Xlib privado (`XOpenDisplay` via libloading) com `EGL_PLATFORM_X11_KHR`. Depois `eglCreateWindowSurface` na XID da janela, com a config cujo `NATIVE_VISUAL_ID` bate com o visual da janela.
- Aceita `(Xcb, Xcb)` e `(Xlib, Xlib)`; outras combinacoes falham com erro.
- Ha caminho sem janela (`new_headless`, EGL surfaceless / pbuffer), usado pelos testes offscreen. O plugin pode testar a pintura sem host.

O que o plugin precisa fornecer:
1. Extensao CLAP `clap_plugin_gui` com API `CLAP_WINDOW_API_X11`. Pelo CLAP, o host passa a XID da janela (`clap_window.x11`), nao uma conexao XCB. Logo o caminho usado sera o Xlib: o plugin tem de montar `RawWindowHandle::Xlib` com a XID e `RawDisplayHandle::Xlib` (o display pode ser nulo, porque o EGL abre o proprio).
2. O visual: `egl.rs` so acerta a config se `visual_id` vier preenchido no handle Xlib. O host nao informa o visual. O plugin deve consultar a janela (`XGetWindowAttributes`) e preencher `visual_id`; sem isso, a config e a primeira da lista e `eglCreateWindowSurface` pode falhar com BadMatch. Ponto de risco principal do lado CLAP.
3. Biblioteca `libEGL.so.1` e `libGL`/Mesa no sistema do Acer (ja usado pelo app; confirmar no Acer sem instalar nada).
4. Um ciclo de vida de GUI: `create`, `set_parent`, `show`/`hide`, `set_size`, `destroy`, e um timer de quadro (ou `on_main_thread`). Sem gpui, o plugin pinta ele mesmo.
5. Texto: o nucleo precisa de glifos ja rasterizados (atlas). Hoje o texto vem do sistema de texto do gpui (cosmic-text no Linux, CoreText no Mac). O plugin tera que trazer um rasterizador (ex.: fontdue ou ab_glyph) e um layout minimo. Isso e o maior custo do lado CLAP, maior que o renderizador.
6. Paineis: os paineis da mesa (`crates/lm-gui/src/pages/mixing/ssl.rs`, `pages/ssl.rs`) sao elementos gpui (`div`, `canvas`, `PathBuilder`). Para o plugin, cada painel precisa ser reescrito como um pintor sobre a lista do nucleo, com a mesma geometria. Nao ha reuso direto do codigo de layout.

## 3. Arquitetura alvo

Tres crates, todos fora do workspace principal como o `lm-gl-renderer` hoje:

```
vendor/lm-gl-core/        sem gpui, sem GL, sem EGL. Dependencias: bytemuck (opcional)
  primitivas repr(C): Quad, Shadow, Underline, MonoSprite, PolySprite, PathVertex, PathRec
  tipos de geometria e cor proprios: Rect, Point, Size, Corners, Edges, Rgba, Hsla, Background
  ContentMask, TransformationMatrix, DrawOrder
  Scene proprio (listas + ordem) e batches() proprio (mesma ordem do gpui)
  trait Atlas { get_or_insert(key, build) -> Tile; remove(key) }, AtlasKey, Tile, TextureKind
  get_gamma_correction_ratios (funcao pura)
  asserts de tamanho iguais aos de renderer.rs:182-186 e 434

vendor/lm-gl-backend/     GL 3.3 core + EGL. Depende de lm-gl-core, glow, khronos-egl, raw-window-handle
  shaders/*.glsl, egl.rs (sem mudanca de logica), renderer.rs (recebe lm_gl_core::Scene)
  GlAtlas implementa lm_gl_core::Atlas
  GlRenderer com a mesma API atual (new, draw, recover, render_to_image, ...)

vendor/lm-gl-renderer/   adaptador gpui (mantem o nome e a API para gpui-pre-linux e gpui-pre-platform)
  converte gpui::Scene -> lm_gl_core::Scene a cada quadro
  implementa gpui::PlatformAtlas delegando ao GlAtlas do backend
  mantem GlSurfaceConfig, GlRenderer, GlAtlas, GlHeadlessRenderer (feature headless), GpuSpecs
  examples/ continuam aqui (usam gpui para montar a cena de teste)
```

O CLAP depende de `lm-gl-core` e `lm-gl-backend` (nunca de `lm-gl-renderer`). Assim o `.so` nao puxa gpui.

Regra de layout: nenhum tipo novo muda o layout. Os tipos do nucleo sao `#[repr(C)]` com os mesmos campos e tamanhos, com asserts compilados. Se o conversor gpui -> nucleo copiar campo a campo, o custo por quadro sobe; medir com `LM-GL-STATS` antes e depois. Se houver ganho para ficar identico, usar `transmute` so quando os tamanhos baterem, com assert.

## 4. Fases e gates

Cada fase so passa com o gate verde. Gate de tudo: `cargo check` do crate tocado; nenhum `gpui` no grafo do nucleo (`cargo tree -p lm-gl-core -e normal | grep -c gpui` deve dar 0).

| Fase | Trabalho | Gate |
|---|---|---|
| F0. Base de referencia | Capturar as imagens de referencia antes de qualquer mudanca: `cargo run --example offscreen` (ppm) e `LM_SHOTS=<pasta> cargo test -p lm-gui --lib recording_shots -- --nocapture --test-threads=1`. Tornar a captura deterministica (medidores VU e CPU animados ficam fora: congelar o relogio ou um modo de teste) | Duas execucoes seguidas dao PNG/ppm identicos (diferenca 0) |
| F1. Nucleo de primitivas | Criar `vendor/lm-gl-core` com tipos proprios, `Scene` proprio e `batches()`. Ainda sem uso | `cargo check -p lm-gl-core`; testes de tamanho e de ordem de lotes; `cargo tree` sem gpui |
| F2. Atlas e trait | Definir `Atlas`, `AtlasKey` (glifo, imagem, svg), `Tile`, `TextureKind` no nucleo. Mover a logica de alocacao (etagere) para o backend | `cargo check` nos dois crates; teste de alocacao sem GL |
| F3. Backend GL | Mover `shaders/`, `egl.rs`, `renderer.rs` e `GlAtlas` para `lm-gl-backend`, consumindo `lm_gl_core::Scene`. Sem mudar shader nem logica | `cargo check -p lm-gl-backend`; `cargo run --example offscreen` no backend (exemplo novo, sem gpui) |
| F4. Adaptador gpui | `lm-gl-renderer` vira conversor gpui -> nucleo e implementa `gpui::PlatformAtlas` e `PlatformHeadlessRenderer` por delegacao. API publica igual | `cargo check -p lm-gl-renderer` (com e sem `headless`); `cargo check -p gpui-pre-linux`; examples `clear`, `draw_test`, `offscreen` rodam |
| F5. Paridade de pixels | Comparar a saida de F0 com a de F4 | ppm do offscreen e PNG do recording_shots com diferenca 0 em todos os pixels. Se houver diferenca, parar: o caso dos paths (AA) ja tem 298 pixels de diferenca registrados em `docs/progresso-renderizador-gl33.md`; a nova base sera a de F0, nao a antiga |
| F6. Smoke do app release | Build do `lm-gui-app` em release; abrir o app no X11 e conferir o log `LM-GL: info: first frame drawn and swapped ok` e a ausencia de `LM-GL:` de erro; uma sessao curta com troca de paginas | Log sem erro; sem regressao visual na mesa; `LM-GL-STATS` com contagens iguais |
| F7. Contexto CLAP | No `tools/clap-strip` (ou crate irmao `tools/clap-gl-probe`): abrir janela X11 de teste, passar `RawWindowHandle::Xlib` com visual preenchido e desenhar um quad, um path e um glifo com `lm-gl-backend` | Teste sem host: `cargo run` de sonda com o quadro desenhado (captura xwd). Validador `clap-validator` continua 62 passed |
| F8. Texto para o plugin | Rasterizador de glifos (fontdue ou similar) que produz `AtlasKey::Glyph` no nucleo; metricas simples | Teste: a sonda escreve um texto legivel; medir tempo de rasterizacao |
| F9. Paineis do plugin | Pintor por painel (ssl da mesa, VU, knobs) sobre o nucleo, mesma geometria dos paineis gpui | Comparacao visual com a captura do app (nao pixel a pixel: fonte e texto diferem); `cargo test` do plugin |
| F10. GUI no Reaper (Acer) | Copia em `~/lmb-test/clap/` e teste no Reaper so com pedido do usuario | Pedido explicito do usuario (regra do Acer) |

Gate da F5 e o unico que protege o caminho testado do app. F6 e manual (X11 real).

## 5. Ordem

1. Atlas e primitivas (F0, F1, F2): nada muda no app; so se cria o nucleo.
2. Backend (F3): move codigo, o app ainda usa o crate antigo.
3. Adaptador (F4, F5, F6): o unico ponto em que o app muda. Sem F5 verde, nao segue.
4. Pintor CLAP (F7, F8, F9): so depois que o backend roda sem gpui.

F10 fica fora do plano ate pedido do usuario.

## 6. Estimativa de tarefas de agente

Uma tarefa = um agente com escopo fechado, incluindo sua verificacao.

| Fase | Tarefas |
|---|---|
| F0 base de referencia | 2 |
| F1 nucleo de primitivas | 4 |
| F2 atlas e trait | 2 |
| F3 backend GL | 3 |
| F4 adaptador gpui | 3 |
| F5 paridade de pixels | 2 |
| F6 smoke do app | 1 (com verificacao manual do usuario) |
| F7 contexto CLAP | 3 |
| F8 texto | 3 |
| F9 paineis | 6 a 10 (um por grupo de paineis) |
| **Total ate F9** | **cerca de 30 a 35** |

A parte mais incerta e F9: depende de quantos paineis entram e de quanto o layout do gpui precisa ser reescrito.

## 7. Riscos

1. **Mudar o caminho testado do app (principal).** O app usa o renderizador so por `window.rs` e `gpui_platform.rs`. Qualquer diferenca de ordem de lotes, de AA de paths ou de copia de bytes aparece na mesa. Mitigacao: F0 antes de tudo, F5 com diferenca 0, asserts de tamanho.
2. **Custo da conversao por quadro.** Copiar cada primitiva do gpui para o nucleo custa CPU a cada quadro. Mitigacao: medir com `LM-GL-STATS` e, se preciso, usar o layout identico com transmute e assert.
3. **Ordem e recorte do gpui.** O `Scene` do gpui faz ordenacao por `DrawOrder`, recorte por `ContentMask` e culling por `BoundsTree`. O nucleo precisa reproduzir o que o adaptador ja entrega (ou o adaptador resolve antes de entregar). Se o nucleo fizer ordenacao propria, o resultado muda.
4. **Path AA.** O rasterizador de paths e por fragmento, sem MSAA (decisao do usuario de 19/12). Qualquer mudanca no shader muda as bordas curvas. Mitigacao: o shader nao muda nesta fase; a base e a de F0.
5. **Atlas de texto.** O atlas do nucleo precisa aceitar glifos de qualquer origem. No app, glifos vem do cosmic-text/gpui; no plugin, de outro rasterizador. Sao fontes e metricas diferentes: as capturas nao serao iguais entre app e plugin. Mitigacao: o teste de paridade do plugin e visual, nao pixel a pixel.
6. **Visual do X11 no CLAP.** Sem `visual_id` no handle Xlib, o EGL pode escolher config errada. Mitigacao: consultar o visual da janela (F7).
7. **Baseline instavel.** A comparacao de `recording_shots` de 19/12 nao foi limpa (medidores animados e versao de UI diferente, `docs/progresso-renderizador-gl33.md`). Sem F0 deterministica, F5 nao prova nada.
8. **Crates fora do workspace.** `vendor/` e excluido do workspace; cada crate novo precisa do proprio `Cargo.lock` e de `CARGO_TARGET_DIR` no HD externo (builds de `lm-gui-app` levam 15 a 40 min).
9. **Escopo do CLAP.** Os paineis sao gpui inteiro (layout, eventos, texto). Reescrever a mesa no nucleo e um projeto de UI, nao so de renderizador.

## 8. Itens em aberto (sem decisao nesta etapa)

- Nome final dos crates (`lm-gl-core`, `lm-gl-backend`) e se o backend fica dentro de `lm-gl-core` com feature `gl`.
- Se o `Scene` do nucleo substitui o do gpui dentro do adaptador ou so recebe a conversao.
- Biblioteca de rasterizacao de texto para o plugin (fontdue, ab_glyph ou outra).


## Relacao com o toolkit proprio (atualizado 19/12)
O nucleo GL sem gpui e a base comum de dois trabalhos:
- **Plugins CLAP (tools/clap-strip, tools/clap-master):** usam o nucleo e so os widgets que o painel precisa (knob, fader, chave, medidor, rotulo).
- **Toolkit proprio do app (docs/ideias-otimizacao.md, secao 3):** usa o mesmo nucleo e acrescenta layout, foco, campo de texto e entrada de teclado. A decisao de ir ate o fim do toolkit continua para depois de medir.
Ordem: nucleo (fases F0 a F5) -> widgets minimos para os plugins (F9) -> toolkit do app, so se as medicoes pedirem.
Os agentes de DSP dos masters nao criam widgets de interface; a GUI deles entra depois, em cima do nucleo.

## F0 base de referencia (19/12)
- Estado: a baseline nao esta estavel. Duas execucoes do `recording_shots` (debug, por causa de `debug_assertions`) dao
  15 de 15 PNGs diferentes (de 624 a 62716 pixels por arquivo). Detalhes e causas em `docs/baseline-capturas-f0.md`.
- Causas: medidores ao vivo (faixa 1, CPU e OUT, vindos do thread de audio real), take gravado (depende do tempo
  de parede) e relogio de transporte durante a gravacao. Nao achei aleatoriedade nem hover no caminho do teste.
- Mudancas: nenhuma no app e nenhuma no harness. Pendente: wrapper de `CorePort` no teste para congelar a
  telemetria (resolve os medidores) e relogio de audio simulado para o take (precisa de mudanca no lm-session).
- Verificacao: `cargo test --release -p lm-gui --lib` = 94 passed (sem mudanca de codigo).
- Gate de F0 (duas execucoes identicas) ainda nao passou; F5 nao pode provar nada enquanto isso.

## F0 (opcao A): base estatica (19/12)
- Escopo: so as capturas estaticas. Congelado no harness (`Frozen` em `tests_record.rs`): medidores, entradas e load
  da telemetria. Nenhuma mudanca no app.
- Estaticas: 8 (01, 05, 10 a 15). Ao vivo, fora da baseline: 7 (02, 03, 04a, 04, 06, 07, 08).
- Duas execucoes (`f0a-run1`, `f0a-run2`, debug): estaticos identicos em 8 de 8 (diferenca 0). Ao vivo difere em 7 de 7.
- Limitacao: 11 a 14 mostram o mesmo quadro da 10 (popover e menu nao abrem no offscreen). Item aberto.
- Baseline: `<scratchpad>/f0a-baseline` (8 PNG); manifesto com sha256 em `docs/baseline-capturas-f0.md`.
- `cargo test --release -p lm-gui --offline --lib`: 94 esperados (ver resultado no relatorio).
- Gate de F0 (duas execucoes identicas) passa so para o conjunto estatico. F5 compara contra esse conjunto.
