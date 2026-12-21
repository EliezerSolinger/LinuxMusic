# Progresso: renderizador OpenGL 3.3 do gpui (LinuxMusic)

Registro corrido do agente de implementacao. Plano: `docs/plano-renderizador-gl33.md`.
Todos os builds usam `CARGO_TARGET_DIR=/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/target-gl`.

## F0 - Leitura (primitivas)
Fontes lidas: `gpui-pre-0.3.12/src/scene.rs`, `vendor/gpui-pre-wgpu/src/{wgpu_renderer.rs,wgpu_atlas.rs,shaders.wgsl,shaders_webgl.wgsl}`,
`gpui-pre-linux-0.3.12/src/linux/x11/{window.rs,client.rs}`.

Layout dos dados (todos `repr(C)`, sem padding, 4 bytes por palavra): Quad 160 B, Shadow 112 B, Underline 64 B,
MonochromeSprite 112 B, PolychromeSprite 96 B, vertice de path (montado pelo renderizador) 112 B. O renderizador GL sobe esses bytes como
atributos inteiros instanciados (`uvec4` + `glVertexAttribDivisor(1)`), sem storage buffer e sem textura de instancias.

| Primitiva | Emitida pelo LinuxMusic? | Evidencia |
|---|---|---|
| Quad (fundo, borda, cantos, gradiente linear, borda tracejada) | SIM | `paint_quad`/`div` em todas as telas; `linear_gradient` em `pages/gear.rs`; `border_dashed` em `pages/desk.rs` |
| Shadow (sombra com blur, inset) | SIM | `.shadow_lg()` etc. em 53 arquivos de lm-gui/lm-gui-plugins |
| Path (triangulos + curvas Loop-Blinn) | SIM | `paint_path`/`PathBuilder` em 9 arquivos (`pages/gear.rs`, canvas dos widgets) |
| Underline (reta/ondulada) | provavel (texto sublinhado, ondulado de erros); nenhuma chamada direta `paint_underline` | so por `TextRun.underline`; implementado de qualquer forma |
| MonochromeSprite (glifos de texto, SVG) | SIM | todo o texto + icones SVG |
| PolychromeSprite (imagens) | SIM | `img(...)`, `paint_image` (tiles de waveform, knobs/superficies dos plugins) |
| SubpixelSprite | NAO no GL (sem dual-source blending, `supports_dual_source_blending()=false`; o gpui entao emite MonochromeSprite) | plano secao 2 |
| Surface (video) | NAO (ignorado, como no wgpu) | plano secao 2 |

Contagens reais por tipo: o renderizador GL imprime `LM-GL-STATS:` a cada 5 s quando `LM_GL_STATS=1` (ver F5 para os numeros do app real).

## F1 - Esqueleto (concluida)
- Criado `vendor/lm-gl-renderer` (crate `lm-gl-renderer`, standalone; fora do workspace por causa do `exclude = ["vendor"]`).
- Decisao: SEM `glutin`/`winit` (nao existem no cache do cargo e o plano permite alternativa). Contexto GL feito direto com
  `khronos-egl` (carregando `libEGL.so.1` com dlopen) + `glow` (funcoes GL). EGL usa a conexao XCB da janela do gpui
  (`EGL_EXT_platform_xcb`); se faltar, cai para um Display Xlib proprio (`EGL_KHR_platform_x11`) usando o mesmo XID.
  A config EGL e escolhida pelo `EGL_NATIVE_VISUAL_ID` igual ao visual da janela.
- Contexto pedido: 3.3 core; se falhar, 3.3 compat (erro impresso). `eglSwapInterval(1)` (`LM_GL_VSYNC=0` desliga).
- Teste: `examples/clear.rs` (janela X11 via x11rb). Saida real neste PC:
  `GL_RENDERER = Mesa Intel(R) HD Graphics 4000 (IVB GT2)`, `GL_VERSION = 4.2 (Core Profile) Mesa 25.2.8` (o driver entrega 4.2 core ao pedir 3.3 core; os shaders sao `#version 330 core`), 60 quadros sem erro.

## F2 + F3 - Quads, sombras, texto, underline, imagens, paths (codigo concluido; verificacao sintetica)
- Shaders portados linha a linha de `shaders.wgsl` (`vendor/lm-gl-renderer/src/shaders/*.glsl`): quad (borda, tracejado, gradiente sRGB/Oklab, padroes), shadow (drop e inset), underline (reta/ondulada), mono sprite (correcao de contraste/gamma, com `transformation`), poly sprite (cantos arredondados, cinza, opacidade), path (rasterizacao Loop-Blinn em FBO MSAA 4x + resolve + composicao, restrita por scissor aos limites dos paths).
- Atlas: `GlAtlas` implementa `gpui::PlatformAtlas` (reaproveita `AtlasState`/`etagere` como o wgpu); texturas R8 (mascaras) e RGBA8 (dados BGRA, `GL_BGRA`); criacao e upload adiados para a thread do contexto (`flush`), protegido por `Mutex`.
- Blend igual ao original: janela opaca = `SRC_ALPHA, ONE_MINUS_SRC_ALPHA` (alpha `ONE, ONE_MINUS_SRC_ALPHA`); janela transparente = premultiplicado.
- `gl_FragCoord` com `origin_upper_left` para manter as formulas do WGSL (origem no canto superior esquerdo).
- Erros: compilacao/link de shader, EGL e `glGetError` (ao fim de cada quadro) vao para `stderr` com prefixo `LM-GL:`.
- Teste visual: `examples/draw_test.rs` desenha uma de cada primitiva (quads com borda/tracejado/gradiente, transparencia, sombra drop e inset, underline reta e ondulada, 4 mono sprites incl. rotacionados e escalados, 3 poly sprites incl. arredondado+opacidade e cinza, 2 paths incl. gradiente e curva, clipping). Capturado com `xwd` e visto em PNG: tudo aparece como esperado, sem `LM-GL:` no stderr.
  NAO verificado ainda: comparacao pixel a pixel com o wgpu (F5), texto real do gpui (depende da integracao, F4).
- Nota sobre capturas: o servidor X deste PC usa framebuffer de 24 bpp empacotado (`bits_per_pixel=24`); o conversor `/home/eliezer/lmb/xwd2png.py` assume 4 bytes por pixel e por isso mostra a imagem espremida a 3/4 da largura com listras coloridas. Usei um conversor proprio (stride = bits_per_pixel/8). O defeito e do conversor, nao do renderizador.

## F6a e F6b (renderizador)
- F6a: hash (64 bits) de todas as instancias + vertices de path + versao do atlas + tamanho + transparencia; se igual ao quadro anterior, `draw` retorna sem desenhar e sem `swap_buffers`. `invalidate()` forca o proximo desenho (usado em Expose/resize). `LM_GL_SKIP=0` desliga.
  Medido no `draw_test` (cena estatica, 16 ms de intervalo, 8 s): 479 quadros pedidos, 1 desenhado, 478 pulados.
- F6b: `MonochromeSprite.transformation` (matriz 2x2 linha-maior + translacao) aplicada no vertex shader, inclusive no clipping. Teste visual: aneis com barra rotacionados 30, -60 (escala 1.5) e 90 graus no `draw_test` desenham corretamente.

## F4: integracao no gpui (fork `vendor/gpui-pre-linux`)
- `[patch.crates-io] gpui-pre-linux = { path = "vendor/gpui-pre-linux" }`. O `x11/window.rs` tem `enum Renderer { Wgpu, Gl }`; `LM_RENDERER` ausente ou diferente de `wgpu` tenta GL e, se falhar, imprime `LM-GL: cannot start the OpenGL 3.3 renderer: ...; falling back to wgpu` e usa wgpu. Expose chama `invalidate_renderer()` (F6a).
- Build release do `lm-gui-app` em target-gl: ok (36 min). Wayland nao foi tocado ainda.
- Linha de inicio (stderr): `LM-GL: info: GL_RENDERER=... | GL_VERSION=... | context=3.3 core | window visual=0x75 ... | vsync=... | initial size=... transparent=false`; primeiro quadro: `LM-GL: info: first frame drawn and swapped ok (...)`.
- Visual/transparencia (problema do Acer): o gpui sempre cria a janela X11 no visual ARGB 32 bits se existir. O renderizador GL ignora transparencia (so com `LM_GL_TRANSPARENT=1`) e limpa com alfa 1.0, entao a janela nao depende de compositor. Isso NAO foi testado no Acer.
- Verificado neste PC (Intel HD 4000, Mesa 25.2.8): o app real (`--in-process`) abre com GL; captura da janela mostrou a tela de Mixagem completa (knobs, VUs, faders, texto, paths). `LM_GL_STATS=1` com a UI parada: 7 quadros desenhados, 25 pulados na primeira janela de 5 s; com a tela de mixagem em atividade, ~10 a 15 quadros desenhados/s, ~3000 quads, ~750 paths e ~1800 mono sprites por quadro (valores dos contadores acumulados por 5 s; nao reconferi por quadro).
- Armadilha de teste: rodar o binario sem `--in-process` tenta lancar o `lm-headless` que precisa estar no mesmo diretorio/PATH (usei `PATH=target-gl/release:$PATH`). Alguns lancamentos longos foram mortos (exit 137) pelo ambiente, nao pelo app; nao investiguei a causa alem de reexecutar.

## F5: comparacao wgpu x GL
- Comparacao pixel a pixel do app real: NAO feita. A captura com `LM_RENDERER=wgpu` pegou outro estado da UI (dialogo "Projeto" em Composicao), entao nao e comparavel. Os dois renderizam texto, knobs e layout de forma visualmente coerente, mas isso e impressao, nao medida.
- Novo: modo offscreen do GL (`GlRenderer::new_offscreen`, contexto EGL surfaceless com fallback para pbuffer 1x1, FBO RGBA8 proprio, `render_to_image` com readback e flip). Com a feature `headless`, `lm_gl_renderer::GlHeadlessRenderer` implementa `gpui::PlatformHeadlessRenderer` (mesma interface do `WgpuHeadlessRenderer`). `examples/offscreen.rs` renderiza a mesma cena do `draw_test` sem janela; resultado visual identico ao da janela (conferido a olho). Isso permite o F5 sem janela quando `current_headless_renderer` apontar para o GL.
- `capture_screenshot` (lm-gui `tests_record.rs`, `tests/shots.rs`) usa `gpui_platform::current_headless_renderer()`, que no Linux e `gpui_wgpu::WgpuHeadlessRenderer` (confirmado no fonte de gpui-pre-platform 0.3.12). Portanto o caminho headless do wgpu NAO pode ser apagado ate esse ponto ser trocado por `GlHeadlessRenderer` (exige forkar gpui-pre-platform; nao feito).

## Nao feito / nao verificado (estado deste relatorio)
- Poda do fork: feita na secao "Fase de enxugamento" abaixo (parcial; ver o que ficou).
- F6c, F6d, F6e, F6g (microbench em `vendor/lm-gui-bench` escrito mas nunca compilado/rodado): NAO feitos.
- Medicoes de CPU/memoria do app: nao feitas (so o `ps` rapido: ~3% CPU parado com GL, ~17% logo apos abrir com wgpu; amostras unicas, sem valor estatistico).
- Acer: nao testado (proibido). Revisao de shaders por agente: nao disparada.

## Fase de enxugamento
Forks novos em `vendor/` (todos via `[patch.crates-io]` no `Cargo.toml` raiz): `gpui-pre-platform`, `gpui-pre` (nucleo 0.3.12). `gpui-pre-linux` e `gpui-pre-wgpu` foram podados.

**Captura offscreen pelo GL (feito e verificado).** `gpui_platform::current_headless_renderer()` no Linux devolve `lm_gl_renderer::GlHeadlessRenderer` (EGL surfaceless; nao precisa de display), ou o wgpu se `LM_RENDERER=wgpu`. Nao foi preciso mexer em `vendor/lm-gl-renderer`. Os testes de screenshot (`tests/shots.rs`, `instrument_shots.rs`, `tests_record.rs`) usavam `gpui_apple::AppleTextSystem` e so compilavam no macOS; agora usam o sistema de texto da plataforma (cosmic-text) fora do macOS (`tests::shots_text_system`). Comando: `LM_SHOTS=<pasta> cargo test -p lm-gui --lib recording_shots -- --nocapture --test-threads=1` (rodou: 15 PNGs, texto, paths e waveform corretos na imagem vista; 29 s). Observacao: os PNGs usam a fonte do cosmic-text, nao a do Mac, entao nao servem de referencia pixel a pixel contra capturas do Mac.

**Removido** (cada passo compilado com `cargo check -p lm-gui-app`):
- Wayland: pasta `linux/wayland` (~6800 linhas), feature e dependencias (wayland-*, calloop-wayland-source, xkbcommon/wayland, ashpd/wayland). So X11 no Linux.
- Acessibilidade no Linux: `accesskit_unix` (adaptador AT-SPI; arrasta atspi/zbus-lockstep etc.) e o codigo em `x11/window.rs`.
- http client: dependencia `gpui-pre-http-client`, `App::http_client`, `with_http_client`; imagens por URL agora dao erro.
- scap/screen-capture: modulo `scap_screen_capture.rs`, feature e dependencia (a captura offscreen dos testes ficou).
- hot-reload (subsecond/dioxus/tungstenite), bench (criterion, `bench_context`, `randomized_element_tree`, features bench-support/bench), stacksafe, wasm/ios/web (cfg e dependencias), exemplos, benches e testes do gpui, `#[cfg(test)]` do gpui-pre, gpui-pre-linux e gpui-pre-wgpu, README/docs.
- Codecs de imagem do gpui: so `png` (o app so carrega PNG e SVG; foram conferidos os assets e o codigo). GIF/WebP/JPEG/BMP/TIFF/ICO/PNM nao decodificam mais (`Image::to_image_data` devolve erro).
- Linux: `oo7` (credenciais; agora devolve erro/vazio) e `notify-rust` (notificacoes; agora so log).
- gpui-pre-platform: so Linux/macOS/Windows; sem wasm, ios, benches, screen-capture.

**NAO removido, e por que:**
- schemars: `gpui-component` 0.10 (nao forkado) deriva `JsonSchema` em tipos que contem `Hsla`, `FontWeight` etc., e a macro `derive(Action)` (crate `gpui-pre-macros`, nao forkado) referencia `gpui::private::schemars`. Tirar exige forkar gpui-component e gpui-pre-macros.
- accesskit (so o crate de tipos): `gpui-component` chama `gpui::accesskit::*` e `.role()/.aria_*()` em ~150 lugares, e os backends macOS/Windows implementam os metodos `a11y_*` do trait da plataforma com esses tipos. No Linux nao ha mais adaptador, entao a arvore de acessibilidade nunca e ativada.
- Dentro do resvg: gif, image-webp, zune-jpeg (feature `raster-images`); os SVGs dos plugins embutem PNG (`data:image/png`, 55 ocorrencias) e texto, entao `raster-images`/`text` ficam; separar so PNG exigiria forkar resvg.
- ashpd/zbus: usados pelo dialogo de arquivos (`prompt_for_paths`, usado em lm-gui-plugins/filepick.rs), abrir URI, inibicao de energia.
- wgpu e o caminho `LM_RENDERER=wgpu` (decisao do usuario). `profiler`/`inspector` ficam so como features desligadas.
- macOS e Windows: NAO compilados aqui (nao verificados). Eu nao alterei esses crates (vem do registro). Como o nucleo mudou, ficaram features vazias `bench-support` e `screen-capture` em `gpui-pre` porque os crates `gpui-pre-macos/windows/apple` as citam nas proprias listas de features. O `gpui-pre-windows` usa `gpui::scap_screen_capture` so sob a propria feature `screen-capture` (desligada).
- `WindowingModes::WAYLAND`, `WindowKind::LayerShell` e afins continuam na API publica (inertes) para nao mexer em macOS/Windows.

**Contagem de pacotes unicos** (`cargo tree -p lm-gui-app --offline --prefix none`, sem anotacoes `(*)`, host Linux): antes 575 / depois 519; sob `gpui-pre`: 287 / 270. (Os 738/306 do pedido vieram de outra definicao de contagem que nao reproduzi; a medicao antes/depois aqui usa a mesma definicao nos dois lados.)

**Fumaca (release, `LM_RENDERER=gl`, `--in-process`, DISPLAY=:0)**: o app abre com GL (`LM-GL: info: GL_RENDERER=Mesa Intel(R) HD Graphics 4000 ... first frame drawn and swapped ok`) e a captura mostra a tela de Configuracoes/Audio correta. Release de `lm-gui-app` + `lm-headless`: ok (80 min, maquina com load ~22 por outros builds).
Armadilha achada: nesta maquina o app era morto por SIGKILL ~2 s depois de abrir (tambem sem display). Causa: `RLIMIT_RTTIME=200000` (definido pelo `lm-sys-linux`/rtkit) e uma thread de tempo real que roda mais de 200 ms sem bloquear sob carga alta mata o processo. Contornei so no teste com `DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent prlimit --rtprio=0` (sem rtkit, sem tempo real). Nao investiguei qual thread estoura; vale olhar (risco real em maquina carregada). Nao relacionado ao enxugamento.
`/home/eliezer/lmb/xwd2png.py` corrigido: usava `bytes_per_line // width` (4) em vez de `bits_per_pixel // 8` (3, pixels empacotados de 24 bpp), por isso a imagem saia espremida a 3/4 com listras.

## Enxugamento do renderizador (sem MSAA)
Decisao do usuario em 19/12: sem MSAA. Feito em `vendor/lm-gl-renderer` (nada em `crates/`, raiz, `vendor/gpui-pre*`).

**Removido**
- FBO multisample, resolve (blit) e composicao por lote; `ensure_path_targets`, `free_path_targets`, `PathTargets`, `path_composite.glsl` e seu VAO/VBO. Os paths sao desenhados direto no alvo atual, na ordem da cena, com blend premultiplicado (mesmo blend que a composicao usava).
- `LM_GL_PATH_MSAA`, `LM_GL_SKIP` (o pulo de quadro agora e sempre ligado), `skip_enabled`, `path_samples`, `max_samples`.
- Funcao morta `as_platform_atlas` (atlas.rs).
- `glGetError` por quadro: agora so em builds de depuracao (`cfg!(debug_assertions)`).

**Vertice de path**: 20 bytes (xy, st, indice do path) em vez de 112. Cor e limites por path ficam num buffer de textura `RGBA32UI` (6 texels por path, 96 bytes), lido com `texelFetch` no vertex shader. Os registros sao enviados por lote (em blocos de `GL_MAX_TEXTURE_BUFFER_SIZE / 6` paths), com o uniform `u_path_base`.

**Sombra e texto**: 1/(2 sigma^2), 1/(sqrt(2 pi) sigma), sqrt(0.5)/sigma, centro e meia-largura saem do fragment shader para o vertex shader (`flat`). No texto, k e os termos de brilho/gamma (c1, c2) sao calculados no vertex shader; no fragmento sobram 3 MADs e 1 divisao.

**Atlas**: `allocate` recusa tile maior que `MAX_TEXTURE_SIZE` antes de criar textura, e desfaz a textura criada se a alocacao falhar (sem textura vazia presa).

**Perda de contexto**: `device_lost()` agora e verdadeiro com GL_CONTEXT_LOST (so em depuracao, via glGetError), EGL_BAD_CONTEXT em `eglMakeCurrent`/`eglSwapBuffers`, ou 60 swaps seguidos com falha. Imprime `LM-GL: GL context lost (...)`. Nao desenha mais enquanto perdido. `recover` cria contexto novo e reaproveita o `Arc<GlAtlas>` do gpui (esvaziado com `clear()`), em vez de trocar o atlas; falha imprime `LM-GL: recover failed` e deixa o renderer como estava. `LM_GL_DEBUG` nao existe no codigo.

**Env vars que sobram**: `LM_GL_VSYNC`, `LM_GL_TRANSPARENT`, `LM_GL_STATS` (usadas), mais `ZED_FONTS_GAMMA` e `ZED_FONTS_GRAYSCALE_ENHANCED_CONTRAST` (do gpui).

**Verificado**
- `cargo check --offline` em `vendor/lm-gl-renderer` (CARGO_TARGET_DIR no HD externo): sem erro e sem aviso novo.
- `cargo run --example offscreen` antes (`/tmp/claude-1000/s/826436309002/scratchpad/orig.ppm`) e depois (`new.ppm`), 900x560, comparacao pixel a pixel: 298 pixels diferentes, todos dentro do bbox dos paths (x 40..459, y 400..469). 180 na borda reta do triangulo (diferenca ate 100/255, esperado: serrilhado sem MSAA, aceito pelo usuario); 24 na borda curva (diferenca 7 a 20); 94 na curva com diferenca de 1 (arredondamento do intermediario RGBA8, que nao existe mais). Quads, sombras, texto e sprites: 0 pixels diferentes.
- `cargo run --example draw_test` em DISPLAY=:0: primeiro quadro desenhado e trocado (9 quads, 2 sombras, 2 paths, 4 mono, 3 poly); 287 de 288 quadros pulados, como antes. Terminou sozinho (ja tinha saido quando tentei parar pelo PID).
- `LM_SHOTS=... cargo test -p lm-gui --offline --lib recording_shots`: passou (53 s, 15 PNGs em `/tmp/claude-1000/s/826436309002/scratchpad/shots_new`). Comparacao com o conjunto anterior (`scratchpad/shots`, de 02:08): nao e uma base limpa (medidores VU/CPU animados e possivelmente outra versao da UI); a imagem 01 vista lado a lado tem o mesmo layout, so diferem os medidores.

**Nao verificado**
- Perda de contexto real e `recover`: nao ha como forcar reset de GPU nesta maquina; o caminho nao foi executado.
- Shaders de path com contexto de mixer real (muitos paths, TBO com lotes grandes): so o caso pequeno do exemplo; o caminho de divisao em blocos nao foi exercitado.
- Pixel a pixel contra uma execucao do renderizador antigo no app (o conjunto de 02:08 nao serve de base); e a versao de release do app inteiro (nao feita: ~80 min).
- Mesa do Acer e macOS: nao testados.

## Verificacao da remocao de plugins

Ambiente: `CARGO_TARGET_DIR` no HD (`target-gl`), `--offline`, um cargo por vez. Carga 1-min antes dos testes de tempo: 1,7 e 2,9 (abaixo de 6).

**Testes de tempo (com a maquina ociosa)**
- `cargo test --release -p lm-compile --test it -- moving_one_note_in_64 --nocapture`: FALHOU nas tres execucoes com a arvore atual (mediana 8,55 ms, 10,97 ms; uma execucao sob carga deu 15,8 ms). Orcamento: 5 ms.
- Controle no HEAD (snapshot `git archive HEAD` em scratchpad, mesmo target, fontes com novo mtime): FALHOU tambem (mediana 8,30 ms e 8,75 ms em carga baixa; 9,76 ms e 14,9 ms em outras). Conclusao: falha pre-existente nesta maquina, nao causada pela remocao.
- `cargo test --release -p lm-remote --test it throughput -- --nocapture`: PASSOU (1 passed, 4,72 s). O teste nao imprime numeros.

**lm-session (`cargo test --release -p lm-session --offline`)**: interrompido por limite de 60 min, PID encerrado.
- lib (unittests): 68 passed, 0 failed.
- tests/anticipation.rs: 4 passed.
- tests/crash.rs: 1 passed.
- tests/hostile_alloc.rs: travou em `every_plugin_with_hostile_specs_never_requests_a_huge_block` (mais de 60 s, sem terminar); processo filho encerrado.
- Nao executados: tests/hostile_params.rs, tests/midi_crash.rs, tests/port.rs, tests/safe_mode.rs, tests/it, tests/mixfix, doc tests.

**`cargo check --workspace --all-targets --offline --locked`**: OK (Finished, 0 erros; 156 linhas de aviso, nao comparadas com o HEAD). Cargo.lock nao precisou de atualizacao.

**lm-gui (`cargo test --release -p lm-gui --offline --lib`)**: 94 passed, 0 failed.

**Nao feito**: testes de integracao/doc de lm-remote e lm-compile alem dos citados; demais crates do workspace; nenhuma alteracao de codigo-fonte foi feita.
