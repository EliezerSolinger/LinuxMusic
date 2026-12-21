# Plano detalhado: renderizador OpenGL 3.3 proprio para o gpui do LinuxMusic

Status: PLANO APROVADO PELO USUARIO. Implementacao delegada a um agente.
Substitui, para fins de implementacao, o rascunho `docs/plano-render-gl.md` (que fica como historico).

## 1. Por que
- Acer (AMD Radeon HD 7310 "Wrestler", Debian 13, Mesa): o renderizador do gpui (`gpui-pre-wgpu`, sobre `wgpu`) pede storage buffers em vertex shader, que essa placa nao tem (limite 0). Resultado medido: o Zed nao abre; o LinuxMusicBeta abre a janela mas ela fica PRETA, mesmo com `WGPU_BACKEND=gl` e com o caminho sem storage buffers ligado (`vendor/gpui-pre-wgpu`, ja alterado).
- O aplicativo nao instala nenhum logger, entao os erros de wgpu nao aparecem. Um renderizador proprio com erros visiveis e mais facil de depurar.
- Objetivo secundario: menos codigo, menos dependencias, sem overhead de abstracao. NAO prometemos menos CPU (o gasto em repouso medido veio do layout/redesenho do gpui, nao do wgpu).

## 2. Escopo
Dentro:
- Backend de desenho OpenGL **3.3 core** (GLSL `#version 330 core`) para o gpui no **Linux/X11**.
- Somente o que a interface do LinuxMusic usa.
- Contexto GL criado em cima da janela X11 que o proprio gpui ja cria (nada de GLFW/winit; a camada de plataforma do gpui continua dona da janela e dos eventos).
Fora (nao fazer):
- OpenGL 2.1, GLES, WebGL, Vulkan, Wayland (so X11 na primeira entrega), macOS/Windows.
- Antialiasing de subpixel (dual-source blending). Desenhar texto como sprite monocromatico.
- Surfaces de video (`PrimitiveBatch::Surfaces` ja e ignorado hoje).
- Tocar na camada de eventos/teclado/clipboard do gpui.

## 3. Estado do repositorio (ler antes de comecar)
- Raiz do projeto: `/home/eliezer/lmb/LinuxMusic/LinuxMusicBeta` (clone esparso; so a pasta LinuxMusicBeta).
- `Cargo.toml` raiz ja tem: `gpui_platform = {... features = ["font-kit", "x11"]}`, `exclude = ["vendor"]` e `[patch.crates-io] gpui-pre-wgpu = { path = "vendor/gpui-pre-wgpu" }`.
- `vendor/gpui-pre-wgpu` = copia de `gpui-pre-wgpu 0.3.12` com 2 alteracoes (limites WebGL2 quando storage buffers = 0; `uses_webgl_instance_data()` true no GL sem storage).
- Fonte original do `gpui-pre-linux 0.3.12` (plataforma Linux do gpui) esta em `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-pre-linux-0.3.12`. Sera copiado para `vendor/` (ver 5).
- ARQUIVOS COM INSTRUMENTACAO TEMPORARIA DE OUTRA TAREFA (nao mexer, nao apagar, nao commitar): `crates/lm-gui/src/core.rs`, `crates/lm-port/src/lib.rs` (modulo `dbg`), `crates/lm-remote/src/client.rs` (linhas `lm_port::dbg::hit`), `crates/lm-session/src/session.rs`. A correcao de tolerancia em `client.rs` (`meters_same`, `levels_same`, carga a 5%) e permanente.

## 4. O contrato que o renderizador precisa cumprir
O `gpui-pre-linux` usa `gpui_wgpu::WgpuRenderer` (em `src/linux/x11/window.rs` linhas ~274 e ~779) e `gpui_wgpu::GpuContext`/`CompositorGpuHint` (em `x11/client.rs`). O novo tipo `GlRenderer` deve oferecer a mesma superficie:

| Metodo (hoje em `WgpuRenderer`) | Papel |
|---|---|
| `new(gpu_context, &window, config, compositor_gpu) -> Result<Self>` | cria contexto GL 3.3 sobre o handle X11 da janela, compila shaders |
| `update_drawable_size(Size<DevicePixels>)` | redimensiona viewport/surface |
| `set_subpixel_layout(bool)` | pode ser no-op |
| `update_transparency(bool)` | alpha da janela; pode ser no-op na primeira entrega |
| `viewport_size()` | tamanho atual |
| `sprite_atlas() -> &Arc<...Atlas>` | implementa `gpui::PlatformAtlas` (ver 6.3) |
| `supports_dual_source_blending() -> bool` | sempre `false` |
| `gpu_specs() -> Option<GpuSpecs>` | nome do renderer GL (`glGetString(GL_RENDERER)`) |
| `max_texture_size() -> u32` | `GL_MAX_TEXTURE_SIZE` |
| `draw(&Scene) -> bool` | desenha um quadro; `true` se desenhou |
| `unconfigure_surface`, `replace_surface`, `destroy`, `device_lost`, `needs_redraw`, `recover` | ciclo de vida; GL: `device_lost` = false, `recover` = recriar contexto se preciso |

Os tipos de `Scene` e das primitivas vem de `gpui` (`gpui::Scene`, `PrimitiveBatch`, `Quad`, `Shadow`, `Path`, `Underline`, `MonochromeSprite`, `PolychromeSprite`, ...). Ler os structs reais no codigo do `gpui-pre` (`~/.cargo/registry/src/.../gpui-pre-0.3.12/src/scene.rs`) antes de escrever os shaders.

## 5. Arquitetura
1. **Novo crate** `vendor/lm-gl-renderer` (nome do pacote `lm-gl-renderer`), com `GlRenderer`, `GlAtlas`, `GlContext` e os shaders (`.glsl` embutidos com `include_str!`). Dependencias sugeridas: `glow` (funcoes GL), `glutin` (contexto GL a partir de handle de janela existente, sem assumir a janela), `raw-window-handle`, `anyhow`, `log`, `bytemuck`. Conferir versoes compativeis no `Cargo.lock` e preferir as que ja estao la.
2. **Fork do `gpui-pre-linux`** em `vendor/gpui-pre-linux` (copia da versao 0.3.12), com `[patch.crates-io] gpui-pre-linux = { path = "vendor/gpui-pre-linux" }`. Mudar so o x11: onde usa `WgpuRenderer`, usar `GlRenderer`. Remover a dependencia `gpui_wgpu` do x11 (Wayland pode continuar compilando com wgpu se a feature estiver desligada; so garantir que o build `x11` nao puxa wgpu).
3. **Selecao em tempo de execucao** (rede de seguranca): variavel `LM_RENDERER=wgpu|gl` (padrao `gl`). Se a criacao do contexto GL 3.3 falhar, registrar o erro com `eprintln!` E cair para o `WgpuRenderer` se ele ainda estiver compilado; senao sair com mensagem clara. A primeira entrega pode manter os dois compilados para comparar imagens.
4. **Erros visiveis:** toda falha de shader, framebuffer ou GL (`glGetError`, log de compilacao/link) deve ir para `stderr` com prefixo `LM-GL:`. Isso e requisito, nao opcional.

## 6. Desenho
### 6.1 Contexto
- Criar via `glutin` (EGL ou GLX) a partir do handle da janela X11 fornecido pelo gpui (`raw-window-handle`). Pedir contexto 3.3 core, profile core, double buffer. Se o driver so der compat, aceitar 3.3 compat e registrar.
- VSync: `swap_interval(1)` quando possivel; falha nao e fatal.
- Make-current na thread que chama `draw`.

### 6.2 Shaders (GLSL 330 core)
Portar de `~/.cargo/registry/src/.../gpui-pre-wgpu-0.3.12/src/shaders.wgsl` (e de `shaders_webgl.wgsl`, que ja evita storage buffers) uma passada por tipo, **uma instancia por desenho via instanced arrays** (`glVertexAttribDivisor`), nunca storage buffer:
1. Quad (retangulo com cantos arredondados, borda, fundo solido/gradiente se o gpui usar).
2. Shadow (sombra com blur).
3. Underline (reta/ondulada).
4. MonochromeSprite (glifos e icones em mascara de cobertura, cor do texto).
5. PolychromeSprite (imagens coloridas).
6. Path (triangulos ja tesselados pelo gpui; ler como o `Path` entrega vertices).
Cores em espaco linear ou sRGB exatamente como o shader WGSL faz (conferir para nao mudar o visual). Blending: premultiplied alpha, igual ao original.

### 6.3 Atlas
- Implementar `gpui::PlatformAtlas` (`get_or_insert_with`, `remove`, ...) com texturas GL 2D (formato R8 para mascaras, RGBA8 para cores), alocador de retangulos (o `etagere` e usado pelo original; reaproveitar se ja esta no lock), upload com `glTexSubImage2D`.
- Atlas separados por tipo (mono/poly) e por `texture_id` como o original agrupa os batches.

### 6.4 Quadro
- `draw(&Scene)`: limpar, para cada `PrimitiveBatch` na ordem da cena: escolher programa, subir as instancias num VBO (reuso/orphaning), `glDrawArraysInstanced` com um quad de 4 vertices triangle-strip.
- Clipping/content mask como o original faz (por instancia no shader).
- Nao reallocar buffers a cada quadro; crescer por potencias de 2.

## 7. Texto
Nao implementar texto: o gpui rasteriza glifos (cosmic-text) e entrega ao atlas. O renderizador so desenha MonochromeSprite e PolychromeSprite.

## 8. Fases e criterios de aceitacao
Cada fase termina com `cargo check` limpo do que foi mexido e um relato curto em `docs/progresso-renderizador-gl33.md`.
- **F0 (leitura, sem codigo):** listar todas as primitivas que o LinuxMusic realmente emite (instrumentar com um contador por tipo em `draw` do wgpu renderer vendorizado, OU ler `scene.rs`). Registrar em `progresso`. Entregavel: tabela primitiva -> usada ou nao.
- **F1 (esqueleto):** crate `lm-gl-renderer` compila; `GlRenderer::new` cria contexto 3.3 numa janela X11 de teste e limpa a tela com uma cor. Teste: um binario/exemplo em `vendor/lm-gl-renderer/examples/clear.rs` que abre uma janela X11 (usando a propria `x11rb` ou `glutin`+`winit` SO NO EXEMPLO) e imprime `GL_RENDERER`/`GL_VERSION`.
- **F2 (quads + texto):** Quad, Shadow, MonochromeSprite, atlas. Criterio: a tela de Configuracoes do LinuxMusicBeta desenha legivel neste PC (Intel HD 4000).
- **F3 (resto):** Underline, PolychromeSprite, Path. Criterio: o programa inteiro (composicao, mixagem, dialogos) desenha sem artefatos visiveis neste PC.
- **F4 (integracao):** fork do `gpui-pre-linux` usando `GlRenderer` por padrao; `LM_RENDERER` funcionando; build release de `lm-gui-app` com sucesso.
- **F5 (verificacao):** comparar capturas de tela wgpu x GL da mesma tela; registrar diferencas. NAO testar no Acer: quem testa la e o responsavel pelo projeto (ver 9).

Criterio final: no PC de desenvolvimento a interface desenha igual (diferencas pequenas de antialiasing aceitaveis) com `LM_RENDERER=gl`, sem erro `LM-GL:` em `stderr`.

## 9. Regras de trabalho (obrigatorias)
- **Disco:** o disco do sistema (`/`) tem menos de 3 GB livres. TODO build usa `CARGO_TARGET_DIR=/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/target-gl` (o HD externo; se `/media/eliezer/84468441-...` nao existir, PARAR e avisar; nao criar nada no `/`).
- **Um `cargo` por vez.** Compilacao completa do `lm-gui-app` leva 15 a 40 minutos. Preferir `cargo check -p lm-gl-renderer` e `cargo check -p gpui-pre-linux` ate a F4.
- **Nao fazer `git commit` nem `git push`.** Nao alterar `.git`.
- **Nao acessar o Acer (192.168.100.72) nem o Mac.** Nao instalar pacotes com sudo.
- Nao apagar nem alterar os arquivos com instrumentacao (lista na secao 3).
- Nao mexer em `crates/lm-dsp`, `crates/lm-plugins-*` etc.; tudo acontece em `vendor/` e, minimamente, em `Cargo.toml` (patches).
- Texto de codigo e comentarios em ingles (padrao do repositorio); documentos em portugues.
- Registrar progresso, decisoes e problemas em `docs/progresso-renderizador-gl33.md` ao fim de cada fase. Se bloqueado por uma decisao, anotar a pergunta no arquivo e seguir com a melhor escolha reversivel.

## 10. Riscos
- `glutin` nem sempre cria contexto a partir de uma janela X11 que ele nao criou: se falhar, usar `glx`/`egl` direto via `x11rb`+`khronos-egl`/`libloading` (EGL aceita `EGLNativeWindowType` = XID).
- Integracao com `PlatformAtlas`: o gpui chama o atlas de threads diferentes; usar `Mutex`.
- Diferenca visual em bordas/sombras: copiar as formulas do WGSL linha a linha.
- O Acer pode nao suportar nem GL 3.3 core em alguma configuracao de driver: nesse caso o criterio de aceitacao vai ser revisto.

## 11. Fase F6 - itens dinamicos e menos redesenho (pedido do usuario)
Ideia do usuario: o renderizador novo deve aceitar itens dinamicos/parametros, como a engine de um jogo ou o compositor de um navegador, para nao redesenhar na CPU o que so muda de transformacao ou estilo.

Fatos medidos/lidos que limitam o que o renderizador sozinho consegue:
- O gpui e imediato: a cada quadro a arvore de views refaz layout (taffy), ordena (BoundsTree) e monta uma `Scene`; so depois o renderizador desenha. O gasto em repouso que medimos (25-30% de um nucleo, hoje ~6%) estava nessas etapas de CPU, nao no desenho. Um renderizador novo NAO reduz isso por si so.
- O gpui ja tem `View::cached(style)` (`gpui-pre-0.3.12/src/view.rs`): uma view cacheada reaproveita o layout/pintura do quadro anterior enquanto nao for notificada. E a ferramenta para cortar layout/paint na CPU; usar em paineis estaticos (candidato: paineis de rack, desk, mixer) e medir.
- `MonochromeSprite` ja carrega `transformation: TransformationMatrix` (rotacao/escala). `PolychromeSprite` NAO tem transformacao nem rotacao. Os knobs custom sao imagens coloridas (PolychromeSprite) rasterizadas na CPU por angulo inteiro (cache em `lm-gui-plugins/src/widgets.rs` e `raster.rs`).

Entregas desta fase, em ordem de custo/beneficio:
- **F6a (so renderizador):** pular o desenho E o `swap_buffers` quando a `Scene` do quadro for identica a anterior (hash dos batches/instancias). Medir quantos quadros sao pulados em repouso.
- **F6b (so renderizador):** suportar `MonochromeSprite.transformation` no shader (necessario de qualquer forma). Escrever teste visual.
- **F6c (design, nao implementar sem decisao):** camadas retidas: um elemento marca uma regiao como "camada"; o renderizador desenha a camada numa textura (FBO) e a recompoe nos quadros seguintes ate ser invalidada. Escrever o desenho da API em `docs/progresso-renderizador-gl33.md`, com o ponto de integracao no gpui (precisa de um elemento custom e provavelmente de uma extensao da `Scene`).
- **F6d (design, nao implementar sem decisao):** rotacao de knobs na GPU. Exige adicionar transformacao ao `PolychromeSprite` (fork do `gpui-pre`) e so vale para knobs de corpo simetrico; knobs com luz/sombra embutida na imagem ficariam errados. Registrar a analise.
- **F6e (fora do renderizador, so investigar e relatar):** quais paineis podem usar `View::cached`, com numeros de CPU antes e depois, sem alterar comportamento.

### 11.1 Adendo (usuario, 19/12): itens que se mexem muito (ponteiros, VUs, playhead...)
O usuario lembrou que a DAW tem muitos itens em movimento constante (ponteiros, medidores, playhead). Achado no codigo:
- Os medidores de agulha (`lm-gui-plugins/src/rackkit_extra.rs:1049 needle_meter(c: &mut Canvas, ..., deflection, paper, ...)`, `analogwidgets.rs:1149 draw_needle`, `panels/rack/bodeshifter.rs:76 needle`) desenham a FACE INTEIRA e a agulha num `Canvas` por software (CPU) a cada valor novo. Quando a agulha se move, a CPU refaz a face toda. Isso e candidato forte a custo de CPU DURANTE A REPRODUCAO (em repouso o valor nao muda). NAO medido ainda; o agente deve medir antes de afirmar.
- Padrao a suportar no renderizador/cena: **face estatica retida + item dinamico com parametros**. Face = imagem rasterizada uma vez (cache); agulha = sprite separado cuja posicao/rotacao/escala vem de parametros por quadro (angulo, deslocamento), aplicados na GPU, sem rasterizar na CPU.
- Agulhas de cor unica podem usar `MonochromeSprite` (ja tem `transformation`). Agulhas coloridas/com sombra exigem `transformation` no `PolychromeSprite` (F6d).

Classificacao a usar na API de camadas (F6c): cada elemento declara `estatico` (so redesenha quando invalidado), `dinamico-parametrico` (muda so transformacao/opacidade/cor via parametros por quadro) ou `dinamico-conteudo` (precisa re-rasterizar). A meta e empurrar o maximo de itens de `dinamico-conteudo` para `dinamico-parametrico`.

Tarefa adicional F6g (investigacao, sem alterar comportamento): listar os itens que mais se mexem durante a reproducao (agulhas, medidores de barra, playhead, waveform) e, para cada um, dizer como e desenhado hoje (Canvas CPU, `paint_quad`, `paint_path`) e a que classe da classificacao acima pertence. Medir o tempo de CPU de uma agulha (`needle_meter`) por quadro com um microbenchmark simples.

### 11.2 Decisao do usuario (19/12): o gpui sera alterado de qualquer forma
O usuario decidiu que, como o gpui ja sera forkado, as extensoes de cena entram no escopo (deixam de ser "so desenho no papel").
- Fork necessario: alem de `gpui-pre-wgpu` (renderizador) e `gpui-pre-linux` (plataforma), tambem o crate NUCLEO `gpui-pre` 0.3.12 (`vendor/gpui-pre`, via `[patch.crates-io]`), porque `Scene`, `PolychromeSprite` e as chamadas de pintura (`Window::paint_*`) vivem la. Cuidado: o fork do nucleo e grande; copiar so apos o renderizador GL funcionar (F4), e manter o diff pequeno e documentado para facilitar atualizar o snapshot.
- Promovidas a implementacao (apos F5, nesta ordem): F6d (campo `transformation` em `PolychromeSprite` + API de pintura para passar rotacao/escala/offset por quadro, e uso nos shaders GL), depois F6c (camadas retidas em FBO com invalidacao), e so entao migrar os itens de maior custo da varredura (`docs/varredura-itens-dinamicos.md`) de `dinamico-conteudo` para `dinamico-parametrico`.
- Migrar item a item, cada um com captura antes/depois para garantir que o visual nao muda. Knobs/agulhas com luz ou sombra embutida na imagem NAO podem simplesmente girar: separar corpo (estatico) de indicador (parametrico) ou manter o cache por angulo.
- Regras da secao 9 continuam valendo (sem commit, sem Acer, build so no HD).
