# Revisao do renderizador OpenGL 3.3 (lm-gl-renderer): eficiencia e seguranca

Escopo: `vendor/lm-gl-renderer/src/{egl,renderer,atlas,lib}.rs`, `src/shaders/*.glsl`, uso em `vendor/gpui-pre-linux/src/linux/x11/window.rs`.
Tipos da cena: `gpui-pre-0.3.12/src/scene.rs`. Revisao somente de leitura: nada foi compilado nem executado.
Convencao: toda afirmacao cita arquivo:linha reaberto nesta revisao, ou vem marcada "hipotese". Nenhum numero de desempenho foi medido: "nao medido" e estimativas sao marcadas como tal.
Alvo: Radeon HD 7310 (r600, VLIW5, memoria compartilhada ~8,5 GB/s estimado para DDR3-1066 de canal unico, hipotese) e Intel HD 4000.

## Resumo (8 linhas)

1. Nao achei nada de severidade alta que um `Scene` real do gpui consiga disparar; os 3 problemas de robustez mais relevantes sao vazamentos e travas silenciosas (B1 a B3).
2. O maior custo provavel na GPU fraca e o pipeline de paths: cada lote `Paths` limpa, resolve (blit MSAA 4x) e compoe uma regiao igual a UNIAO dos paths, que no mixer (~750 paths espalhados) tende a ser a janela inteira (A1).
3. O vertice de path tem 112 B e repete 72 B de cor em CADA vertice; a CPU o reconstroi todo quadro ANTES do hash e ainda o hasheia e o sobe (A2).
4. Ha troca de programa, 5 uniforms e re-apontamento de atributos por lote; o numero de lotes por quadro nao foi medido (A3).
5. Shaders de sombra e de texto fazem por fragmento contas que dependem so da instancia (exp, sqrt, divisoes, brilho/contraste) e podem ir para o vertex shader (A4, A5).
6. `glGetError` ao fim de cada quadro (renderer.rs:548) deve ser so de depuracao (A7); nao ha `glFinish` nem `glReadPixels` no caminho normal.
7. Atlas: uma imagem maior que o limite deixa uma textura vazia de tamanho maximo alocada para sempre (B1); alvos de path vazam handles a cada quadro se a alocacao falhar (B2).
8. Perda de contexto nao e detectada (`device_lost` sempre falso) e `recover` esta quebrado para quando for ligado (B3).

## A. Eficiencia (ordem por ganho esperado na GPU fraca)

### A1. Paths: clear + resolve MSAA + composicao por lote, na uniao dos paths (ganho esperado: alto; nao medido)
- Cada `PrimitiveBatch::Paths` roda `draw_paths` (renderer.rs:798-801, 838-920): troca para o FBO MSAA (869), `clear` com scissor (871), desenha, `blit_framebuffer` de resolve (890), volta ao FBO da janela (892), `buffer_data_u8_slice` novo do buffer de composicao (915) e um draw de composicao (918).
- O scissor e a uniao dos `clipped_bounds` de todos os paths do lote (850-860, 868). Os paths do lote tem `order` diferentes (cada `paint_path` recebe uma ordem propria, ver `BatchIterator` em scene.rs:172-190), logo cai no ramo "uniao" (897-906): compoe UM retangulo igual a uniao, com blend, mesmo onde a textura e transparente. Com paths espalhados (knobs, VUs, waveforms em todo o mixer) a uniao ~ janela inteira.
- Estimativa (nao medido): janela 1366x768, MSAA 4x RGBA8 = ~16,8 MB de clear + ~16,8 MB lidos no resolve + ~4 MB escritos + ~4 MB lidos/misturados na composicao = ~40 MB de trafego por lote de paths. Se a memoria for ~8,5 GB/s e compartilhada com a CPU, isso e ~5 ms por lote no melhor caso. Varios lotes por quadro estouram o orcamento de 16 ms.
- Correcao sugerida, em ordem de custo: (a) medir lotes `Paths` por quadro (o contador `stats.batches` e acumulado, nao por quadro; imprimir lotes por tipo por quadro); (b) clear/resolve/composicao por path (ou por grupo de paths proximos) em vez da uniao global, quando a uniao for muito maior que a soma das areas; (c) default `LM_GL_PATH_MSAA=2` ou 1 na GPU fraca (renderer.rs:237-242 ja aceita), e deixar a cobertura analitica de Loop-Blinn fazer o antialias de curvas; (d) mesclar lotes de paths vizinhos separados apenas por primitivas que nao os sobrepoem (exige logica propria no CPU).

### A2. Vertice de path: 112 B, cor repetida por vertice, reconstruido antes do hash (ganho: medio-alto; nao medido)
- `build_path_vertices` (renderer.rs:480-507) escreve 28 palavras por vertice, das quais 18 sao a cor `Background` inteira (501) e 4 sao os limites do path (497-500), iguais para todos os vertices do path. So 4 palavras (xy, st) variam.
- Roda em TODO `draw`, antes da checagem de pulo de quadro (523 vs 527-532): quadro pulado ainda paga a expansao e depois o hash dos `path_words` (653).
- Dados reais do app (docs/progresso-renderizador-gl33.md, F4): ~750 paths por quadro no mixer; com ~24 vertices por path (estimativa) sao ~2 MB de vertices contra ~0,7 MB de todos os quads e sprites juntos (3000 x 160 B + 1800 x 112 B, contagens do proprio doc). Ou seja, paths dominam bytes copiados, hasheados e enviados.
- Correcao: vertice de 16 a 20 B (xy, st, indice do path) e os dados do path (limites + cor) uma vez por path em um buffer de textura (TBO, core desde GL 3.1, funciona em r600) lido por `texelFetch` no vertex shader; ou hashear `scene.paths` direto (PathVertex e `repr(C)`, scene.rs:931-938) e so expandir apos falha do hash.

### A3. Lotes e mudancas de estado por quadro (ganho: medio; nao medido)
- Por lote: `use_program` + 5 chamadas de uniform (renderer.rs:710-721: viewport, premultiplied, gamma, contraste, sampler), `bind_vertex_array`, `bind_buffer` e 4 a 10 `vertex_attrib_pointer_i32` (724-739), bind de textura em sprites (831), mais o draw. Os uniforms por quadro nao mudam entre lotes; nem sequer ha comparacao com o programa anterior.
- O re-apontamento por lote e necessario porque nao ha `glDrawArraysInstancedBaseInstance` no 3.3 (so extensao). Alternativas: dados de instancia em TBO + `gl_InstanceID + u_first` (um uniform), ou UBO unico por quadro com viewport/gamma/contraste.
- Estimativa (nao medido): se o mixer gerar centenas de lotes (quads, texto e paths se intercalam na ordem de desenho), a CPU gasta dezenas de microssegundos por lote no Mesa r600, na ordem de milissegundos por quadro num Bobcat a 1,4 GHz. Primeiro medir lotes por quadro.

### A4. Sombra: contas constantes por instancia dentro do loop por fragmento (ganho: medio em telas com `shadow_lg`; nao medido)
- shadow.glsl:272-276: 4 iteracoes por fragmento, cada uma chama `blur_along_x` (common.glsl:138-143: `sqrt`, 2 `erf2`) e `gaussian` (126-128: `exp`, `sqrt`, 2 divisoes). `erf2` faz 2 divisoes (135). Numa VLIW5 so uma unidade (slot t) faz transcendentes/rcp: estimativa ~20 operacoes na unidade t por fragmento (nao medido).
- Itens constantes por instancia que podem ir ao vertex shader como `flat`: `1/(2*sigma^2)`, `1/(sqrt(2*pi)*sigma)`, `sqrt(0.5)/sigma`, `half_size`, `center`. Isso tira `sqrt(2*pi)`, 2 divisoes de `gaussian` e a divisao por `sigma` do caminho por fragmento. A parte que depende do fragmento (start/end do clamp em y, linhas 264-267) nao pode sair.
- Quando `corner_radius == 0`, `sqrt(max(0, corner^2 - delta^2))` (common.glsl:140) e sempre 0 e pode ser pulado; o raio vem de `pick_corner_radius` por fragmento, mas a condicao so diverge se os 4 raios forem diferentes.
- Sombra tambem e desenhada por baixo de elementos opacos (margem de 3*blur dos dois lados, shadow.glsl:222-226): sobreposicao nao evitavel sem depth.

### A5. Sprite monocromatico (texto): brilho/contraste por fragmento (ganho: pequeno a medio; mais fragmentos que qualquer outro tipo)
- mono.glsl:43 chama `apply_contrast_and_gamma_correction(sample, v_color.rgb, u_contrast, u_gamma_ratios)` (common.glsl:199-204). `light_on_dark_contrast`, `color_brightness`, `g.x*b+g.y` e `g.z*b+g.w` (193-197) dependem so de `v_color` (flat) e uniforms: podem ser 3 floats `flat` calculados no vertex shader (k, c1, c2). Sobra por fragmento: `alpha*(k+1)/(alpha*k+1)` (1 divisao) e 3 MADs.
- A amostra e lida antes do teste de clip (mono.glsl:42 vs 44): irrelevante na pratica (poucos fragmentos recortados).
- Fragmentos de alfa 0 (cantos vazios da caixa do glifo) ainda fazem blend; um `discard` quando `alpha_corrected == 0` pouparia leitura/escrita do framebuffer. Hipotese: o ganho depende de a r600 matar a escrita antes da ROP; nao medido.

### A6. Clip por fragmento (`discard` + varying `v_clip`) em vez de recorte na geometria (ganho: pequeno a medio)
- Todos os shaders de instancia interpolam `v_clip` (vec4) e fazem `discard` (quad.glsl:408, mono.glsl:44, poly.glsl:176, shadow.glsl:250, underline.glsl:326). Para quads, sombras, poly sprites e underlines (sem `transformation`) basta intersectar `bounds` com `mask` no vertex shader, mantendo o `v_bounds` original para o SDF. Reduz preenchimento de itens parcialmente recortados (listas com scroll) e remove 4 interpolacoes por fragmento. gpui ja descarta primitivas totalmente recortadas (hipotese: `insert_primitive`; nao reaberto). Mono sprite com transformacao exige mais cuidado.

### A7. `glGetError` por quadro (ganho: pequeno no Mesa, risco de sync em outros drivers)
- renderer.rs:548 (`check_errors("frame")`) roda a cada quadro desenhado; usa `get_error` (371). No Mesa o estado de erro e local do contexto e nao espera a GPU; porem com `mesa_glthread` ligado (hipotese: nao e default no r600) ou em drivers proprietarios ele sincroniza com o driver. Recomendacao: so em depuracao (`cfg!(debug_assertions)` ou `LM_GL_DEBUG=1`), ou so nos primeiros N quadros e a cada ~120. Nao ha `glFinish`, `glReadPixels` ou `glFlush` no caminho de janela (a unica `read_pixels` e a offscreen, renderer.rs:632, fora do caminho normal). O unico ponto de espera por quadro e `eglSwapBuffers` com vsync (egl.rs:220), esperado.

### A8. Hash de pulo de quadro: custo versus ganho (ganho liquido: positivo; custo nao medido)
- `hash_scene` (renderer.rs:643-658) passa ~1 MB (estimativa: 480 KB quads + 200 KB sprites + paths) por um hash de 64 bits com cadeia serial `rotate/xor/mul` (999-1009): ~1 multiplicacao dependente por 8 B. Estimativa (nao medida): 125 mil iteracoes x ~6 ciclos = ~0,5 ms num Bobcat a 1,4 GHz.
- Ganho: quando o hash bate nao ha clear, draw, resolve nem swap (528-532). Medido no `draw_test`: 478 de 479 quadros pulados (progresso F6a); no app real 25 pulados contra 7 desenhados numa janela de 5 s com UI parada. Enquanto o app redesenha continuamente (animacoes), o hash e custo puro.
- Melhoria barata: 4 faixas independentes no loop (ILP, ~3x mais rapido, estimativa), e hashear antes da expansao dos paths (A2).

### A9. Envio das instancias (ganho: pequeno a medio)
- upload_instances (renderer.rs:660-691): todo quadro `buffer_data_size(capacity, STREAM_DRAW)` (684, orfaniza, correto contra espera da GPU) e depois 1 a 6 `buffer_sub_data` (687). Cada orfanizacao aloca um novo BO na GTT (memoria do sistema na UMA); o Mesa tem cache de BOs, entao o custo real e hipotese, nao medido.
- Capacidade: `next_power_of_two().max(64K)` (680), so cresce, nunca encolhe. Um quadro de pico de 3 MB deixa 4 MB orfanizados em todo quadro seguinte. Sugestao: crescer em passos de 256 KB, ou `glMapBufferRange(INVALIDATE_RANGE | UNSYNCHRONIZED | WRITE)` com anel de 3 quadros.
- Uma copia unica da cena para a GPU (sem copia intermediaria): bom.
- Composicao de paths: `buffer_data_u8_slice` por lote (915) e um `Vec<f32>` por lote (898): custo menor, mas troca de buffer a cada lote.

### A10. FBO MSAA dos paths: memoria e realocacao (ganho: memoria e picos de latencia)
- Alocado preguicosamente no primeiro lote de paths, no tamanho exato da janela (renderer.rs:385-461, 845), e realocado em TODA mudanca de tamanho (387-391) durante um arrasto de redimensionamento (so quando ha path no quadro). Memoria: MSAA 4x RGBA8 = 16 B/pixel + resolve 4 B/pixel: ~21 MB a 1366x768, ~42 MB a 1920x1080 (conta propria, nao medida). Nunca liberada apos o ultimo path.
- Sugestao: arredondar o tamanho para cima (multiplos de 128 ou 256 px) e usar viewport/scissor no subretangulo (a composicao em path_composite.glsl:57 usa `u_viewport` como tamanho da textura, entao e preciso passar o tamanho real da textura como uniform).
- Nada e reservado na GPU na inicializacao alem do contexto: atlas, buffer de instancias e alvos de path sao preguicosos (renderer.rs:251, 253; atlas.rs:150-177).

### A11. Atlas: envio de pixels (ganho: pequeno; so ocorre ao inserir tiles novos)
- Cada tile novo e copiado (`bytes[..expected].to_vec()`, atlas.rs:244) e depois enviado com `tex_sub_image_2d` em `GL_BGRA`/`UNSIGNED_BYTE` para textura `RGBA8` (atlas.rs:162-165, 187-203). Nao ha troca de canais na CPU. Hipotese: o Mesa converte BGRA para o formato nativo da textura na CPU; alternativas sem conversao: `GL_UNSIGNED_INT_8_8_8_8_REV` ou enviar como RGBA e usar `GL_TEXTURE_SWIZZLE_R/B` (core 3.3). Nao medido.
- Uma texturas de 1024x1024 por tipo e o piso (atlas.rs:284): 1 MB (R8) e 4 MB (RGBA8) cada.

### A12. Variantes de shader (ganho: baixo a medio, hipotese)
- O quad tem 11 varyings `flat`/smooth (quad.glsl:330-340) para tratar gradientes, padroes e tracejado; quase todo quad e solido. Uma variante `solid` (sem gradiente, sem tracejado) escolhida quando a cena inteira nao tem gradiente (varredura barata no CPU) reduz interpolantes e pressao de registradores. Hipotese de ganho; nao medido.
- Custos por fragmento sem tracejado/gradiente: ja ha saida antecipada para quad reto sem borda (quad.glsl:421-425) e para o miolo (457-460). `atan` so no tracejado arredondado (543). Oklab/`pow` so no vertex shader e so para gradiente (common.glsl:220-239, `prepare_gradient_color` chamado em quad.glsl:359 e path_raster.glsl:92): 4 vertices por instancia, nao por fragmento. Bom.

### A13. Sobreposicao e blend (observacao)
- Sem teste de profundidade; blend sempre ligado (renderer.rs:752); tela cheia opaca por baixo e blendada. Usar a ordem de desenho como profundidade para quads opacos e uma refatoracao grande: so avaliar se a medicao mostrar sobreposicao alta. O clear inicial (755) ja e rapido.
- Precisao: `highp` default em GLSL desktop; a r600 so tem fp32, entao `mediump` nao daria ganho.

## B. Seguranca e robustez (ordem por severidade)

Nenhum item abaixo e alto: nada que o gpui emita hoje leva a leitura fora dos limites nem a escrita arbitraria. Itens "baixo" dizem por que.

### B1. MEDIO. Textura vazia de tamanho maximo vaza no atlas
- atlas.rs:270-281 (`allocate`) chama `push_texture` (283-312) quando nada cabe; a textura e criada com `min(tile, MAX_TEXTURE_SIZE)` (286-289) e inserida na lista ANTES de a alocacao do tile ser tentada (280). Se o tile e maior que o limite, a alocacao falha (retorna erro, 238), mas a textura continua na lista com `live_atlas_keys == 0`. `remove` (250-266) so libera textura quando um tile e removido; nenhum caminho remove essa. `flush` (146-179) cria a textura no GL.
- Cenario: o app pinta uma imagem (waveform/arte) com lado > MAX_TEXTURE_SIZE (r600 costuma ser 16384): vira uma textura RGBA de ate 16384x16384x4 = 1 GiB (R8: 256 MiB) permanente. Em 3,6 GB compartilhados isso derruba o sistema ou gera `GL_OUT_OF_MEMORY` (so logado, renderer.rs:376). Imagens gigantes dependem do app: marcar como medio (hipotese quanto a ocorrencia real; o mecanismo esta no codigo).
- Correcao: antes de `push_texture`, se `size.width > max || size.height > max`, retornar erro sem criar textura; e liberar textura que ficou vazia depois de uma alocacao falha.
- Tambem: tile valido porem grande cria textura exatamente do tamanho do tile (286-289), ate 1 GiB para imagens de 16384x16384; sem teto de memoria total do atlas.

### B2. MEDIO. `ensure_path_targets` vaza texturas/FBOs a cada quadro quando falha
- renderer.rs:411-417: se `create_framebuffer` falha, retorna `false` sem apagar `tex`. renderer.rs:420-425: se o FBO de resolve fica incompleto, retorna `false` sem apagar `fbo` nem `tex` e sem gravar em `self.path_targets`. `draw_paths` chama `ensure_path_targets` a cada lote (845); a cada tentativa cria objetos novos que ninguem apaga.
- Cenario: janela maior que `GL_MAX_TEXTURE_SIZE`/`MAX_RENDERBUFFER_SIZE` (o limite em `WM_SIZE_HINTS` e so uma dica, window.rs:884-890, um WM de tiling ou span multi-monitor ignora) ou `GL_OUT_OF_MEMORY` em RAM compartilhada: o FBO fica incompleto e o vazamento cresce 1 textura + 1 FBO por lote por quadro. Efeito: handles e memoria do driver crescem sem limite; os paths nao aparecem.
- Correcao: apagar `tex` e `fbo` nos retornos antecipados; validar `width/height <= min(MAX_TEXTURE_SIZE, MAX_RENDERBUFFER_SIZE)` antes de alocar; lembrar a falha por tamanho para nao retentar a cada quadro.

### B3. MEDIO. Sem deteccao de perda de contexto; `recover` esta quebrado
- `device_lost()` sempre devolve `false` (renderer.rs:347-349) e `needs_redraw()` tambem (351-353). Nao se pede contexto robusto (egl.rs:137-140, 145-148): um reset da GPU (r600 e conhecida por `kernel rejected CS`, hipotese) deixa a janela congelada ou preta; so ha mensagem do driver no stderr. Isso contraria "nunca uma janela preta silenciosa".
- `recover` (renderer.rs:360-366) cria um `GlRenderer` NOVO com atlas NOVO (254) e troca com `std::mem::replace`; a janela mantem o `Arc<dyn PlatformAtlas>` antigo (window.rs:77-78 expoe `sprite_atlas()`; gpui guarda a referencia), entao tiles novos iriam para o atlas antigo e os sprites sumiriam. `GlAtlas::clear` (atlas.rs:210-217) existe e nao e usado (grep). Alem disso o `Drop` do renderer antigo (936-943) faz `make_current` do contexto velho e deixa o novo nao corrente (o `draw` corrige em 535-540).
- Hoje inalcancavel (`device_lost` e falso), por isso medio e nao alto; vira alto ao ligar a deteccao sem consertar o `recover`.
- Correcao: pedir `EGL_EXT_create_context_robustness` com `LOSE_CONTEXT_ON_RESET`, consultar `glGetGraphicsResetStatus` a cada ~60 quadros, e no `recover` reaproveitar o `Arc<GlAtlas>` chamando `clear()`.

### B4. BAIXO-MEDIO. Caminhos de erro do EGL vazam; display nunca terminado
- egl.rs:185 (`surface.map_err(...)?`) e 187-188 (`make_current ... ?`) retornam erro depois de `create_context` (155) sem `destroy_context`/`destroy_surface`. `Drop` de `EglContext` (239-249) so existe para o struct pronto. O codigo cai para wgpu (window.rs:864-870), mas o contexto vaza ate o fim do processo.
- egl.rs:38-49: `XlibDisplay` fecha o `Display*` no drop, inclusive no erro; o `EGLDisplay` ja inicializado (97) continua referenciando-o. Mesmo no sucesso, `eglTerminate` nunca e chamado (246). Hipotese: se a conexao X for fechada e outra aberta no mesmo endereco (o comentario de window.rs:987-990 cita troca de modo de video), o Mesa pode devolver o `_EGLDisplay` antigo em cache, com ponteiro para conexao liberada. Nao reproduzido.
- Correcao: guardas RAII em `new()` (contexto/superficie) que desfazem no erro; contagem de referencias por conexao para chamar `eglTerminate` ao soltar o ultimo renderer.

### B5. BAIXO. Truncamentos de inteiros
- renderer.rs:684 (`instance_capacity as i32`), 687 (`offsets[i] as i32`), 735, 881-884 (`base as i32`). Exigem >2 GiB de dados de instancia em um quadro (13 milhoes de quads ou ~19 milhoes de vertices de path): nao ocorre com gpui real. Se ocorresse, vira `GL_INVALID_VALUE`/draw fora do buffer. Baixo. Correcao: `i32::try_from` com saida antecipada.
- atlas.rs:236: `w as usize * h as usize * bpp` pode estourar em teoria com i32::MAX, mas `bytes.len() >= expected` precisa de memoria equivalente e a alocacao falha antes (280). Baixo.
- renderer.rs:854-857: `f32 as i32` e saturante em Rust (NaN vira 0) e depois `clamp`; seguro.

### B6. BAIXO. NaN, zero e infinito nos shaders
- Nao ha loops de limite dinamico nem `texelFetch`/indexacao de array nem buffers de armazenamento: o unico loop e `for i < 4` constante (shadow.glsl:272). Sem risco de laco infinito nem de leitura fora dos limites em GLSL.
- Divisoes por zero produzem inf/NaN sem travar: `t=(t-pct0)/(pct1-pct0)` com paradas iguais (common.glsl:265); `fmodf(x, pattern_period)` com `width=interval=0` (275-285) e `x/size` com `size=0` no xadrez (289-293); `bounds.size.x/y` com tamanho 0 no gradiente (250-252, mas sem fragmentos, pois a caixa e vazia); `dash_velocity == 0` (quad.glsl:398) so em pixels sem borda. Efeito: pixels pretos ou transparentes naquele primitivo. O gpui permite `pattern_slash`/`checkerboard`/gradiente com paradas iguais; o app (so `linear_gradient` e `border_dashed` segundo progresso.md) hoje provavelmente nao. Baixo: apenas visual.
- Posicoes NaN/inf nos vertices: o GL descarta ou recorta; sem acesso a memoria. Baixo.
- Correcao: `max(abs(pct1-pct0), 1e-6)`, e precalcular `1/(pct1-pct0)` no vertex shader.

### B7. BAIXO. Variaveis de ambiente
- Lidas uma vez na criacao (renderer.rs:133, 227-242, 257, 267, 269; window.rs:858) e, para `LM_GL_TRANSPARENT`, a cada `update_transparency` (renderer.rs:294), chamado so em mudanca de aparencia (window.rs:379-385), nao por quadro. Nenhuma leitura de arquivo no caminho quente.
- Valores invalidos caem no padrao (`parse().ok()`/`unwrap_or`). `ZED_FONTS_GAMMA=nan` e inofensivo: `round() as usize` satura para 0 e `clamp(10,22)` (platform.rs:1739). `ZED_FONTS_GRAYSCALE_ENHANCED_CONTRAST=inf` passa por `.max(0.0)` e gera texto ilegivel (NaN no shader): so o proprio usuario controla; baixo. `LM_GL_PATH_MSAA` e limitado por `MAX_SAMPLES` (241). `LM_RENDERER`/`LM_GL_SKIP` so escolhem caminho. `libEGL.so.1`/`libX11.so.6` sao carregados por nome (egl.rs:69, 254), sujeitos a `LD_LIBRARY_PATH`: o mesmo risco de qualquer programa dinamico.

### B8. BAIXO. Outros
- hash_scene nao inclui `path.order` (renderer.rs:483-505 monta `path_words` sem ele, 653). Cena que mude so a ordem de um path em relacao aos outros (e nao mude nenhuma ordem de quad/sprite) seria pulada; como as ordens sao numeros sequenciais unicos do gpui, mudar a posicao relativa muda as dos vizinhos tambem. Baixo; incluir `order` custa 1 palavra.
- `mix(vec3, vec3, bvec3)` (common.glsl:52, 59) e `mix` com booleano: so e GLSL 4.50 ou `GL_EXT_shader_integer_mix` (hipotese de memoria); compilou no Mesa 25.2 (progresso F1), mas nao foi testado no Mesa do Debian 13 do Acer. Se falhar no link, `Program::new` retorna erro (renderer.rs:949-959) e o app cai para wgpu com mensagem. Trocar por `mix(a, b, vec3(cutoff))` elimina a duvida.
- Textura de composicao com filtro LINEAR (renderer.rs:403-404) e scissor menor que o FBO: ate 0,5 px de borda pode misturar conteudo velho fora da uniao. Visual, baixo (hipotese).
- Reuso de indice de textura do atlas (atlas.rs:258-259, `free_list`): um lote pintado antes de uma remocao pode apontar para a textura nova de outro tamanho (`texture()` em 127-131 so confere existencia). Efeito visual de um quadro. Baixo.
- `slice_bytes` e uma funcao segura generica que reinterpreta qualquer `T` (renderer.rs:994-997): e privada e so usada com tipos `repr(C)` sem padding (scene.rs:533-541, 553-565, 572-586, 709-720, 747-758 todos com `pad` explicito e enums `repr(C)`), entao sem leitura de bytes nao inicializados hoje. Torna-la `unsafe fn` ou exigir `bytemuck::Pod` (a dependencia ja existe) evita regressao futura.
- Offscreen: `render_to_image` aloca `w*h*4` (renderer.rs:627) apos `ensure_offscreen` validar `0 < w,h <= max_texture_size` (573-578); ate 1 GiB so em teste. `PACK_ALIGNMENT=1` (631) correto. `UNPACK_ALIGNMENT=1` no atlas (166, 192). Nao e caminho de producao.

### Lista de blocos `unsafe` (arquivo:linha, invariante, vale?)
| Local | Invariante | Vale? |
|---|---|---|
| atlas.rs:137/141 (`flush`) | contexto GL corrente na thread | Sim: so chamado em renderer.rs:544 (apos `make_current` 534-540) e 616 (610-612) |
| egl.rs:41-48 (`XlibDisplay::drop`) | `ptr` veio do `XOpenDisplay` da mesma lib | Sim; ver B4 sobre o `EGLDisplay` que ainda o referencia |
| egl.rs:69, 270 (dlopen libEGL) | biblioteca fica carregada enquanto a instancia vive | Sim (o `DynamicInstance` a retem); `Drop` descarrega no erro, risco baixo |
| egl.rs:78, 89 (`get_platform_display`) | `conn`/`xd.ptr` validos | Sim durante a chamada; `conn` e a conexao viva do gpui (window.rs:987-990 garante a ordem do drop) |
| egl.rs:176-184 | ponteiro para o XID no formato da plataforma, liberado com o mesmo tipo | Sim; o Mesa le o XID na criacao e nao guarda o ponteiro (hipotese de implementacao) |
| egl.rs:253-262 | `XOpenDisplay(NULL)` e simbolos corretos | Sim; erros tratados |
| egl.rs:274, 278 | plataforma sem display nativo / `DEFAULT_DISPLAY` | Sim |
| renderer.rs:150 | contexto corrente; loader devolve ponteiros validos | Sim (egl.rs:187 ou 301-306); `proc_address` pode devolver nulo e glow entao falha ao chamar; so funcoes core 3.3 sao usadas |
| renderer.rs:153, 185, 394, 466, 543, 585, 616, 629, 677, 695, 712, 726, 745, 767, 774, 781, 806, 827, 835, 865, 876, 911, 948, 978/980 | contexto corrente e objetos GL do mesmo contexto | Sim dentro de `draw`/`render_offscreen` apos `make_current`; `ensure_path_targets` e `free_path_targets` so sao chamados dai |
| renderer.rs:371 (`get_error`) | contexto corrente | Sim (init, apos desenho) |
| renderer.rs:489 (`transmute_copy` de `Background`) | `Background` e `repr(C)` de 18 palavras de 4 B sem padding | Sim: asserts de tamanho (487) e `pad: u32` explicito, enums `repr(C)` (color.rs:745-765); leitura de bytes sempre inicializados |
| renderer.rs:629-633 (`read_pixels`) | `raw` tem exatamente `w*h*4` | Sim (ensure_offscreen 573-578, `PACK_ALIGNMENT=1`) |
| renderer.rs:687 (`buffer_sub_data`) | `offsets[i] + len <= capacity` | Sim: capacidade >= soma dos trechos alinhados a 16 (671-684); truncamento a i32 so acima de 2 GiB (B5) |
| renderer.rs:765-767, 833-835 (draw de lote) | `range` dentro das secoes enviadas | Sim: lotes saem de `scene.batches()` e os vetores enviados sao os da propria cena; atributos leem ate `stride` por instancia, dentro de `total` |
| renderer.rs:886 (`draw_arrays`) | `vertex_count` vertices existem a partir de `base` | Sim: `path_vertex_starts` tem `len+1` entradas (484, 506) |
| renderer.rs:996 (`from_raw_parts`) | `T` sem padding | Sim para todos os usos (ver B8) |
| examples/common/mod.rs:58, 67 | handles validos | So em exemplos |

Pixels do atlas: `tex_sub_image_2d` recebe `data` com exatamente `w*h*bpp` bytes (atlas.rs:236-245) e retangulo dentro da textura (tile vem do alocador da propria textura, 85-100). `generation` evita enviar para textura reutilizada (183-185). Sem acesso fora dos limites no envio.

## O que verifiquei e esta correto
- Tamanhos e layout das instancias: `size_of` de Quad/Shadow/Underline/Mono/Poly conferidos por assert (renderer.rs:178-182) e os offsets do GLSL batem com a ordem dos campos de scene.rs (quad.glsl:344-370, mono.glsl:19-25, poly.glsl:149-154, shadow.glsl:209-216, underline.glsl:304-306).
- Estrutura de erro de compilacao/link: erros vao ao stderr e viram `Err`, com queda para wgpu (renderer.rs:949-959, 978-991; window.rs:864-870). Nao ha `unwrap` em caminho de erro de GL no caminho normal; `expect` restantes sao invariantes locais (534, 862).
- Sem panic atravessando FFI: nenhuma callback de C chama Rust (o loader de simbolos e chamado de Rust para Rust, renderer.rs:150).
- Contexto: `is_current` + `make_current` a cada quadro (535-540) cobre mudanca de thread; falha vira mensagem e retorno sem desenhar. Destruicao: `destroy`/`Drop` soltam o contexto com o `EglContext::drop` (egl.rs:239-249), o que libera todos os objetos GL. O renderer e descartado antes da janela (window.rs:987-990).
- Recriacao/redimensionamento: so os alvos de path sao recriados e a versao antiga e liberada (renderer.rs:391, 463-477) quando a alocacao tem sucesso. Superficie EGL de X11 acompanha a janela (hipotese de comportamento do Mesa; nao testado no Acer).
- Quadro pulado: o hash so e gravado depois de `swap_buffers` bem-sucedido (559), `Expose`/resize/transparencia invalidam (282-300, 356-358, window.rs:87-89).
- Sem leitura de arquivo nem de ambiente no caminho por quadro; `maybe_print_stats` so faz `Instant::elapsed`.
- Zero ou tamanho negativo de janela: `draw` retorna cedo (514-520). Tile de tamanho zero/negativo: `expected` usa `max(0)` e o alocador recusa (atlas.rs:236, 86).
- `GL_MAX_TEXTURE_SIZE` limita o tamanho das texturas do atlas (atlas.rs:285-289) e o tamanho do alvo offscreen (renderer.rs:574-578).
- Nao existe `glFinish`, `glFlush` nem `glReadPixels` no caminho de janela. Nao ha mais de um bind de textura por lote de sprite.
- Mudanca de estado de blend: restaurada apos paths (801); `premultiplied` so com `LM_GL_TRANSPARENT=1` e visual com alfa (renderer.rs:257, 742).
- Derivadas de `dFdx/dFdy` do path ficam antes do `discard` (path_raster.glsl:113-115), correto para fluxo nao uniforme.
- Gradiente, Oklab e conversoes sRGB ficam no vertex shader (4 vertices por instancia), com resultado `flat`: bom para a GPU fraca (quad.glsl:359-370, path_raster.glsl:88-98).
- Precisao/conversoes de textura: sampler `LINEAR` sem mipmaps; `texture()` sem derivadas implicitas problematicas; atlas mono em `R8` (1 B/pixel).

## Perguntas em aberto
1. Quantos lotes por tipo (`Quads`, `Mono`, `Paths` ...) ha por quadro no mixer? `stats.batches` (renderer.rs:760) soma e nao separa; sem isso A1 e A3 nao se ordenam com certeza.
2. O app pinta imagens (waveform, arte) maiores que 4096 ou 16384 em algum lado? Define se B1 e real. Existe teto de tamanho de imagem no lado do app?
3. A GPU do Acer e o Mesa do Debian 13 aceitam `mix(..., bvec)` em `#version 330`, `layout(origin_upper_left)` e atributos inteiros instanciados? So testado no Mesa 25.2 da Intel.
4. Em que ritmo o app pede quadros novos com a UI parada (animacoes, medidores)? Define se o hash (A8) compensa; no mixer o proprio progresso.md relata 10 a 15 quadros desenhados por segundo.
5. `MAX_TEXTURE_SIZE` e `MAX_RENDERBUFFER_SIZE` reais da HD 7310 e se existe limite de MSAA diferente de 4 amostras no r600 para renderbuffer RGBA8.
6. gpui descarta primitivas totalmente recortadas antes da cena? (afeta A6; nao reaberto).
7. Ha mais de uma janela por conexao X (janelas de plugin)? Define se o `eglTerminate` de B4 precisa de contagem de referencias.
