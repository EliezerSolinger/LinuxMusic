# Analise: cerimonia do gpui para o aplicativo LinuxMusic

Investigacao somente de leitura. Nada foi compilado, executado ou medido. Regra do documento: toda afirmacao tem `arquivo:linha` reaberto, ou vem marcada como **hipotese**. Custo de CPU ou memoria que nao foi medido esta marcado **nao medido**. Estimativas de esforco estao marcadas **estimativa**.

Caminhos do gpui: `G/` = `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-pre-0.3.12/src/`. O `vendor/` do repositorio nao foi lido (outro agente o edita); o snapshot do registro e a base do fork. Caminhos do app: `crates/lm-gui`, `crates/lm-gui-plugins`, `crates/lm-gui-app`.

Documentos ja existentes e nao refeitos aqui: `docs/varredura-itens-dinamicos.md` (classificacao dos itens que se movem), `docs/plano-renderizador-gl33.md` (renderizador GL e fase F6), `docs/analise-arquitetura.md` (visao geral), `docs/cliente-leve.md` (pace, orcamentos de memoria).

## 0. Resumo

1. O gpui e imediato por construcao: cada `draw()` parte da raiz, reconstroi a arvore de elementos de toda view que nao e `cached`, refaz a arvore do taffy do zero, e remonta a `Scene` inteira (`G/window.rs:3937`, `G/window.rs:3743`, `G/view.rs:496-511`). O custo por quadro e proporcional ao que esta **visivel**, nao ao que **mudou**. O app nao usa `cached` em lugar nenhum (0 ocorrencias de `.cached(`).
2. Mesmo uma view cacheada nao evita o trabalho de cena: `reuse_paint` reinsere cada primitiva (clone + `BoundsTree::insert`) na cena nova (`G/window.rs:4310-4348`, `G/scene.rs:141-149`). Cache de view so corta request_layout/prepaint/paint; cena, ordenacao e upload continuam O(primitivas visiveis).
3. O app quase nao usa a camada de elementos do gpui como framework: **0** implementacoes de `Element` proprias e 0 de `request_layout` proprio; usa `div()` + `canvas()` + `paint_quad`/`paint_image`. Os 69 mil linhas de `lm-gui-plugins` tocam o gpui em apenas 10 arquivos (6,5 mil linhas); o painel de plugin ja e um widget retido "caseiro" (cache de imagem proprio, hit test proprio, um unico `canvas`).
4. Ha trabalho morto por quadro no proprio app: um `div` vazio por controle visivel em todo painel (`lm-gui-plugins/src/panel.rs:3375-3396`) que em release nao serve para nada (`debug_selector` e no-op, `G/elements/div.rs:920-924`), 54 ou mais ouvintes de acao reconstruidos a cada render do Workspace, e o bombeamento do `Core` a 100 Hz.
5. `gpui-component` (115,6 mil linhas, `lsp-types`, `ropey`, `markdown`, `notify`, `similar`, `rust-i18n` nas dependencias) e usado so para `Input`/`InputState`, `Root`, `Tooltip`, `Switch`, `Sizable`, `Theme` (40 linhas em 23 arquivos de producao).
6. O proximo passo de maior retorno nao e microotimizar o gpui: e dar ao app **primitivas retidas** (superficie que so redesenha ao invalidar, painel de layout fixo sem taffy, sprite parametrico) e cortar a dependencia de `gpui-component`. O nivel C (substituir elementos/layout/entidades) e viavel porque 64,6 mil das 114,8 mil linhas de producao da GUI nao tocam o gpui, mas e grande.

## 1. Pipeline por quadro

Ponto de entrada: `Window::draw` (`G/window.rs:3660`). Sequencia lida:

| Fase | Onde | Complexidade | Reaproveita entre quadros? | O que um desenho especializado evitaria |
|---|---|---|---|---|
| Raiz e arena | `G/window.rs:3937` `root.clone().into_any_element()`; arena de elementos de 1 MiB por chunk (`G/app.rs:1096`, `G/window.rs:338`) | O(1) | arena e limpa a cada quadro | nada relevante |
| request_layout | `G/element.rs:359-404` (`Drawable::request_layout`), `G/view.rs:496-511` | O(elementos de views nao cacheadas, TODAS, visiveis ou nao: cada `.child()` ja foi construido por `render`) | so views `cached` (nao usadas) pulam o `render` | reconstruir descricao de UI que nao mudou |
| `render()` das views | `G/view.rs:504-507`: view sem `cached_style` chama `render` a cada quadro | O(elementos construidos) | nao | idem |
| estilo por elemento | `Interactivity::compute_style_internal` (`G/elements/div.rs:3467`) e chamado em `request_layout` (`:2260`), `prepaint` (`:2353`, uso em `:2407`) e `paint` (`:2561`, uso em `:2578`): 3 vezes por `div` por quadro; cada vez `Style::default()` + `refine(base_style)` + refinamentos de hover/focus/active | O(divs) x3 | nao | resolver estilo uma vez, ou estilo pre-resolvido |
| texto: layout | `TextLayout::layout` (`G/elements/text.rs:633-761`): por no de texto, `window.text_style()` (recompoe a pilha inteira, `G/window.rs:2682-2688`), `vec![to_run]` na heap, closure `Box` + `Rc<RefCell>` e no taffy com contexto | O(nos de texto) | cache de forma (`LineLayoutCache`, 2 quadros) evita re-modelar, mas nao a montagem | rotulos pre-moldados |
| taffy | `G/taffy.rs:46-52` `clear()` a cada quadro; `request_layout` converte `Style` para `taffy::Style` por no (`G/taffy.rs:62-80`, `:450-`); `compute_layout` `:187-` | O(nos), arvore recriada do zero; cache interno do taffy nao sobrevive ao `clear` | nao | painel de layout fixo: posicoes ja conhecidas |
| prepaint | `G/element.rs:406-470`: cada elemento cria um `DispatchNode` (`push_node`, `G/key_dispatch.rs:166-176`; 3 `Vec` + opcoes por no, `:83-91`), hitbox condicional (`G/elements/div.rs:2441`, `should_insert_hitbox` `:2460`), `with_element_state` por id (chave `(GlobalElementId, TypeId)` clonada, `G/window.rs:7611`; `GlobalElementId` aloca `Arc<[ElementId]>`, `G/element.rs:220-250`) | O(elementos) | views `cached` copiam intervalos (`reuse_prepaint`, `G/window.rs:4244-4291`) | arvore de despacho enxuta |
| hitboxes | `Vec<Hitbox>` por quadro; `hit_test` varre de tras para frente **linear** (`G/window.rs:1169-1191`) a cada evento de mouse; todo ouvinte de mouse registrado e chamado em cada evento (`G/window.rs:6228-6245`) | O(hitboxes) e O(ouvintes) por movimento do mouse | nao | grade espacial ou lista fixa por painel |
| paint | `Div::paint` (`G/elements/div.rs:2561-`): `paint_quad` por fundo/borda; `paint_glyph` por glifo (`G/text_system/line.rs:735-742`, `G/window.rs:5109-5125`: `raster_bounds` + busca no atlas + `insert_primitive`) | O(primitivas) | `reuse_paint` reinsere | sprites/quads pre-montados |
| cena | `Scene::insert_primitive` (`G/scene.rs:87-139`): **uma** insercao em `BoundsTree` por primitiva (ordem z) e a primitiva e guardada **duas vezes** (vetor tipado e `paint_operations`) | O(P log P) hipotese para P primitivas (arvore R com `MAX_CHILDREN=12`, `G/bounds_tree.rs:11`, `:120-136`) | `replay` refaz tudo (`G/scene.rs:141-149`) | ordem z explicita pelo chamador, sem arvore |
| ordenacao | `Scene::finish` (`G/scene.rs:151-163`): 8 `sort_by_key`; `BatchIterator` reordena 8 candidatos por lote (`G/scene.rs:285-320`) | O(P log P) | nao | lista ja em ordem |
| fim de quadro | `self.text_system().finish_frame()`, `next_frame.finish`, troca `rendered_frame`/`next_frame` (`G/window.rs:3743-3750`); `record_entities_accessed` refaz mapas de invalidacao por entidade (`G/window.rs:3790`, `G/app.rs:1468-1494`) | O(entidades acessadas) com hash por entidade | nao | nao ha assinatura por quadro |
| apresentar | `platform_window.draw(&scene)` (`G/window.rs:3844`) | O(P) upload (renderizador novo: F6a) | nao | pular se cena igual (plano F6a) |

Medicao existente: o perfil citado pelo usuario (taffy e `BoundsTree::insert` no topo, ~6% de um nucleo parado) **e consistente** com a tabela, mas **nao foi reproduzido aqui**. Uma segunda fonte de CPU em repouso que nao e do gpui: `Core` acorda a cada 10 ms (`lm-gui/src/core.rs:79`) e a cada acordada le a variavel de ambiente `LM_PUMPSTATS` (`core.rs:145`) e, quando ha mudanca de porta, compara arvores com `state_changed` (`core.rs:272-283`). Qual fracao dos 6% e gpui e qual e bombeamento: **nao medido**.

### Quem manda redesenhar

`pace::again` pede o proximo quadro notificando `window.current_view()` (`lm-gui-plugins/src/pace.rs:96`); no `Workspace::render` isso e chamado em `workspace.rs:1014-1015`, logo a view notificada e o Workspace e, sem `cached` nas paginas, todo o conteudo visivel e reconstruido a 30 Hz enquanto toca (30 Hz: `pace.rs:24`).

Detalhe sobre `cached`: `mark_view_dirty` so sobe pelos nos que sao views (`G/window.rs:2479-2490`, `G/key_dispatch.rs:588-596`), e uma view so e re-renderizada se ela mesma (ou descendente) for notificada; ler o `Core` em `render` nao a invalida. Portanto adotar `cached` exige que cada view cacheada se inscreva (`cx.observe`) no que ela le. Alem disso `window.refresh()` liga `refreshing`, que desliga o reuso de qualquer view cacheada naquele quadro (`G/view.rs:557-558`; `refresh` chamado em eventos de mouse down/up de elementos com estilo `active`, `G/elements/div.rs:3306`, `:3327`). Ou seja, `cached` e util mas **fragil** como unica estrategia (hipotese de ganho: nao medido).

## 2. Camadas de abstracao e quanto o app as usa

Contagens em codigo de producao (excluidos `tests*`, `bench`): 298 arquivos, 114.772 linhas (lm-gui 54.695 linhas totais, plugins 69.296, app 1.038, incluindo testes). Comando: `grep -E` por arquivo; as contagens contam **linhas** que casam.

| Camada do gpui | Uso no app (linhas / arquivos de producao) | Exemplos | Leitura |
|---|---|---|---|
| `div()` + builder de estilo (`Styled`, `Refineable`) | `div()` 976 l / 45 a; `.child(` 1.396 l / 44 a; `.flex()` 481 l / 41 a | `lm-gui/src/workspace.rs:1043-1050` | uso intenso; a ceremonia de estilo e paga por elemento (secao 1) |
| `AnyElement` / `AnyView` | 161 l / 25 a; 27 l / 9 a | `workspace.rs:1017` `let page_view: AnyView` | dyn dispatch e caixa na arena; uso real e moderado |
| `Render` / `Entity` / `Context` | `impl Render for` 35 l / 26 a; `Entity<` 155 l / 33 a; `Context<` 837 l / 46 a; `cx.new(` 76 l / 26 a | `lm-gui/src/pages/composition.rs:598` | cerca de 26 views; o modelo entidade e usado como "objeto com estado + notificacao" |
| `cx.listener` | 710 l / 39 a | `workspace.rs:1066-1176` | cada um aloca uma closure por quadro |
| `cx.notify` | 549 l / 42 a | `core.rs:296` | disparo grosso: invalida uma view inteira |
| leitura de entidade | `.read(cx)`, `.update(cx` 823 l em lm-gui (contagem com testes) | `composition.rs:604-607` | cada leitura insere num `FxHashSet` sob `RefCell` (`G/app/entity_map.rs:287-293`) |
| Actions e keymap | `actions!` 7 invocacoes definindo 176 tipos (`actions.rs:14-216`, `menus.rs:118`); `on_action` 162 l / 11 a; `KeyBinding` 3 l | `actions.rs:731-760` `bind_keys`; `workspace.rs:1066-1176` | o app ja tem **registro proprio** (`REGISTRY`, `ActionDef`, `keymap/`, 2.815 linhas) e usa o gpui so como transporte tecla -> tipo -> closure |
| Foco | `FocusHandle` 32 l / 13 a; `track_focus` 14 l / 13 a; `key_context` 10 l / 9 a | `workspace.rs:1047` | uso modesto |
| Observer/subscription | `cx.subscribe` 36 l / 20 a; `cx.observe` 17 l / 11 a; `Subscription` 65 l | `workspace.rs:82` | uso modesto |
| Executores | `cx.spawn` 20 l / 12 a; `background_executor` 19 l | `core.rs:78-98` (timer de 10 ms), `pace.rs:98-109` (timer do pace) | so timers e tarefas pontuais |
| Inspector/profiler | 0 usos | - | codigo morto para o app; o inspector esta ligado em `debug_assertions` (`G/window.rs:3917-3921`, `G/elements/div.rs:2268-2281`) |
| `uniform_list`/`list` | 1 uso de `uniform_list(` em 1 arquivo | - | `G/elements/list.rs` + `uniform_list.rs` = 4.828 linhas quase sem uso |
| animacao do gpui | 0 usos de `with_animation` | o app tem `pace` proprio | `G/elements/animation.rs` 1.028 l sem uso (hipotese: so aparece em teste) |
| grid do taffy | `.grid(`/`grid_cols` 1 l / 1 a | - | taffy compilado com `grid`, `block_layout`, `float_layout` (`gpui-pre-0.3.12/Cargo.toml:527-535`) |
| svg | `svg()` 2 l / 2 a | plugins | `usvg`+`resvg` com `text` e `system-fonts` (`Cargo.toml:456-462`) por 2 usos |
| Menus nativos | integra com `Menu` (`menus.rs`, 501 linhas) | - | necessario so se houver barra nativa |
| `SharedString` | 232 l / 33 a | `ui/i18n.rs:61` `tr` devolve `&'static str` (sem alocacao) | o churn de `SharedString` e baixo onde o app internou; o resto e `format!` |
| `gpui_component` | 40 l / 23 a; `Input` 15 arquivos | `workspace.rs:1460` `gpui_component::init`; `Root::new` 6x | peso enorme por uso pequeno (secao 5) |

Custo por camada, **nao medido** exceto onde indicado:

- **Dyn dispatch e arena**: elementos vao para uma arena (`G/element.rs:652-661`), entao a alocacao e barata; o custo esta em `ElementObject` por no e nas fases com `mem::take` do estado (`G/element.rs:359-470`). Hipotese: baixo frente a estilo e taffy.
- **Entity/lease**: `read` e uma busca em `SlotMap` + `downcast_ref` + insercao em conjunto de acessados (`G/app/entity_map.rs:180-185`, `:287-293`). Hipotese: um `read(cx)` custa dezenas de ns; ha cerca de uma dezena por `render` de pagina.
- **Estilo `Refineable`**: `Style` tem ~35 campos incluindo `Vec<BoxShadow>`, `TextStyleRefinement` e `Option<GridTemplate>` (`G/style.rs:180-310`); `Style::default()` e `refine` 3x por `div` (secao 1). Tamanho em bytes: nao medido.
- **Interactivity**: cada `Div` carrega `Interactivity` com cerca de 50 campos, incluindo ~15 `Vec` de ouvintes (`G/elements/div.rs:2183-2243`); `Vec` vazio nao aloca, mas o tamanho do struct e pago em cada `div()`. nao medido.
- **Action/dispatch**: no `Workspace::render` ha 34 `on_action` (`workspace.rs:1066-1176`) mais `dynamic_actions` com 20 (`menus.rs:178-179`) e `screen_actions` (`workspace.rs:1087`): ao menos 54 closures alocadas e registradas por quadro, a 30 Hz tocando. nao medido.
- **Observer/notify**: cada quadro o `Window` desassina e reassina todas as entidades acessadas (`G/app.rs:1474-1494`). nao medido.
- **Executor**: threads de fundo = nucleos (`gpui-pre-linux .../linux/dispatcher.rs:33-36`) + thread de timer (`:55`); aceitavel.

## 3. Sistema de texto

Fluxo: `div().child("texto")` -> `SharedString: Element` (`G/elements/text.rs:328-376`) -> `TextLayout::layout` (`:633-761`) -> `shape_text` -> `LineLayoutCache` (`G/text_system/line_layout.rs:478-506`) -> `CosmicTextSystem::layout_line` (`gpui-pre-wgpu .../cosmic_text_system.rs:273-275`, usa `RwLock::write`) -> `ShapeLine::new(... Shaping::Advanced ...)` (`cosmic_text_system.rs:748-754`).

O que ha de bom: o cache de linhas guarda 2 quadros (`line_layout.rs:495-506`, `finish_frame` `:584-595`), entao um rotulo estavel nao e re-modelado a cada quadro; fundo e fonte do app sao poucos (`".SystemUIFont"` em `workspace.rs:1045`, `"Menlo"` em poucos pontos).

Custos que sobram **por quadro**, por rotulo, mesmo com cache de forma (todos **nao medidos**):
- montagem do no de texto (closure, `Rc`, `text_style()`, `vec` de runs) e no taffy com contexto (`text.rs:654-`).
- hash da chave de cache (texto + runs + tamanho) em `layout_line`/`layout_wrapped_line`.
- por glifo: `raster_bounds` e busca no atlas (`G/window.rs:5109-5125`) e uma insercao em `BoundsTree`.

O que um DAW com rotulos curtos nao precisa (hipotese de necessidade, a confirmar com os idiomas suportados): `Shaping::Advanced` para todo texto (cosmic-text oferece `Shaping::Basic`, nao verificado neste snapshot); `FontSystem::new()` carrega fontes do sistema inteiras (`cosmic_text_system.rs:132`); cadeia de fallback por run e `compute_run_spans` (`cosmic_text_system.rs:728`, `:1052`); `icu_segmenter` para quebra de linha (`G/text_system/line_wrapper.rs`) quando quase todo texto e `whitespace_nowrap`.

Simplificacoes possiveis, em ordem de risco crescente:
1. **Rotulos pre-moldados**: para texto estatico (nomes de botao, legenda), guardar a lista de glifos ja posicionados e emitir sprites direto. O painel de plugin ja faz algo parecido via `shape_line` + `line.paint` por texto (`panel.rs:3641-3686`), com recompilacao por quadro do `Vec<Txt>`.
2. **Texto numerico por atlas de digitos** (displays LCD e tempo: `varredura` A24, B7), sem passar pelo sistema de texto.
3. `Shaping::Basic` quando o texto e ASCII/Latin (hipotese).
4. Congelar o conjunto de fontes (embutir 1-2 fontes) em vez de varrer o sistema.

## 4. Memoria

Estado por janela e global, lido:
- `Window` mantem **dois** `Frame` (`rendered_frame`, `next_frame`, `G/window.rs:1254-1255`), cada um com `Scene` (8 vetores tipados + `paint_operations` com copia de cada primitiva, `G/scene.rs:41-53`, `:129-137`), arvore de despacho, `Vec<Hitbox>`, mapa `element_states` e lista de ouvintes de mouse (`G/window.rs:1041-1058`). Tamanho em regime: nao medido. `Quad` tem 8 campos incluindo `Background` e `Corners` (`G/scene.rs:535-544`); hipotese: da ordem de 100+ bytes por primitiva, duplicados.
- Arenas: 3 chunks de 1 MiB (`G/app.rs:1096` elementos, `:1097` eventos, `G/window.rs:338` thread-local); `Chunk::new` usa `alloc` sem inicializar (`G/arena.rs:40-52`), logo a residencia depende do uso real (hipotese). Crescem por chunk (`arena.rs:196-203`).
- Cache de linhas: dois quadros (`line_layout.rs:495-506`).
- Atlas: textura por tipo, tamanho minimo 1024x1024 e cresce ate o limite do dispositivo (`gpui-pre-wgpu .../wgpu_atlas.rs:189-199`). O renderizador GL novo decide isso; **nao lido**.
- **Duplicacao CPU+GPU das imagens dos paineis**: `ImageCache` guarda `RenderImage` RGBA na RAM com piso de 16 MB e teto de 128 MB (`lm-gui-plugins/src/image_cache.rs:18-25`) e o gpui mantem uma copia no atlas ate `drop_image` (`image_cache.rs:5-6` do proprio comentario). Em GPU integrada a copia compartilha RAM; no pior caso ~2x o orcamento (hipotese; nao medido). Tiles de forma de onda: `MAX_IMAGES=512` x 64 KB = 32 MB e descartam tudo ao estourar (`lm-gui/src/tiles.rs:26`, `:231`).
- Varias janelas: o app abre janelas separadas para efeitos/instrumento/zoom/picker (`workspace.rs:564`, `:1547`, `:1591`, `screens/effect_picker.rs:201`, `lib.rs:69`, `:178`); cada uma tem dois `Frame` e seu `Root` do `gpui_component`. Consumo por janela: nao medido.

O que poderia ser limitado numa maquina de 3,6 GB (todas **hipoteses**): teto unico de memoria de imagens (CPU+atlas) em vez de 128 MB + atlas livre; `Scene` sem `paint_operations` quando nao ha cache de view; um so `Frame` quando nao ha reuso entre quadros; arena de 256 KB em vez de 1 MiB; janelas secundarias que reusam o mesmo contexto.

## 5. Tempo de compilacao

Nao foi cronometrado (disco raiz quase cheio e outros agentes compilando; `cargo tree --locked` falha porque `Cargo.lock` esta desatualizado pelas edicoes de `vendor/`). O que esta lido:

- `gpui-pre` 0.3.12 tem 92.840 linhas; subconjuntos sem uso no app (contagens `wc -l`): profiler 7.847 (gated pela feature `profiler`, nao compila por padrao), bench+test 7.173 (gated), `list`+`uniform_list` 4.828, `gestures`+`spring` 3.161, animacao 1.028, a11y 1.200 (em remocao), inspector+overlay 699, hot reload 248. Quais deles entram no build de release: **nao verificado crate a crate**; os gated por feature nao entram.
- Proc macros: `gpui-pre-macros` 3.644 linhas; `styles.rs` (1.417 linhas) gera os metodos de `Styled` (centenas de funcoes por macro, `G/styled.rs`), `derive_action.rs` e `register_action.rs` geram registro com `inventory` para cada um dos 176 tipos de acao do app, `derive_inspector_reflection.rs`. `gpui-pre-derive-refineable` (548 linhas) gera `StyleRefinement` e `TextStyleRefinement` espelhando `Style`. Peso real em tempo: **nao medido**.
- Codigo generico pesado: o app escreve arvores de UI como cadeias `div().child(...).on_action(...)` retornadas por `impl IntoElement`; cada closure e um tipo distinto, de modo que cada `render` instancia tipos aninhados. Efeito no tempo de compilacao do `lm-gui` (54,7 mil linhas): hipotese, nao medido.
- Dependencias do `gpui-pre` (do `Cargo.lock`): accesskit, schemars, serde_json (so para `Action::build` e `JsonSchema` em `geometry.rs:3482`, `:3613`), regex (so `svg_renderer.rs:36`), chrono, image (com muitos codecs, `Cargo.toml:368-`), resvg/usvg com texto e fontes de sistema, icu_segmenter, taffy com grid/float/block, lyon, `gpui-pre-http-client` e reqwest (19,8 mil linhas em `gpui-pre-reqwest`). Os itens "schemars/serde_json/http" estao sendo removidos pelo usuario; os demais ainda nao.
- `gpui-component` 0.10: 115.601 linhas (`find src | wc -l`), dependencias incluem `lsp-types`, `ropey`, `markdown`, `notify`, `similar`, `rust-i18n`, `smol`, `core-text` (`Cargo.lock`, entrada `gpui-component`). O app usa so `Input`/`InputState` (15 arquivos), `Root` (6x), `Tooltip` (5x), `Switch` (1x), `Sizable`, `Theme::change`. Cortar essa dependencia e a unica mudanca de build com alvo claro e certo: tira todo o grafo acima; o ganho em segundos e **nao medido**.

Um fork enxuto pode pular: tudo gated; a11y; hot reload; list/uniform_list; gestures/spring; animacao; grid/float no taffy (feature flags); `schemars`/`serde_json`/`regex`; codecs de imagem nao usados; `resvg` texto/fontes de sistema.

## 6. O que no lm-gui e no lm-gui-plugins briga com o framework

Panorama: o app tem dois mundos (ja descrito em `docs/varredura-itens-dinamicos.md`): lm-gui desenha com `canvas(`+`paint_quad`/`paint_path` (50 `canvas(`, 101 `paint_quad`, 30 `paint_path` em 26 e 9 arquivos), lm-gui-plugins rasteriza em `Canvas` CPU e entrega uma imagem por controle (`lm-gui-plugins/src/panel.rs:2659-2685`).

Atritos concretos:

1. **O painel de plugin e um widget retido contra um framework imediato.** `PluginPanel::render` faz por quadro: `refresh_lists`, `refresh_waves`, `is_shown` por controle em um `Vec<bool>` (`panel.rs:3308`), monta `images` por controle com `control_image` (hash + busca, `:3318-3327`, `:2659`), `texts(cx)` (`:3329`) (`Vec<Txt>` com `String` por texto), e entrega tudo a um unico `canvas` (`:3363-3371`). Isso reimplementa dentro de um quadro imediato um grafo retido (cache por estado em `ImageCache`, `image_cache.rs`). Um `Surface` retido (secao 7) tornaria isso o caso comum.
2. **Trabalho morto por controle**: `panel.rs:3375-3396` adiciona um `div` absoluto vazio por controle visivel "for the tests and the accessibility tree"; em release `debug_selector` e no-op (`G/elements/div.rs:920-924`) e o `div` nao tem papel de a11y. Custo: no taffy + `DispatchNode` + `Interactivity` + estilo x3, por controle, por quadro. Em um painel com dezenas de controles e alguns paineis abertos isto soma; valor: nao medido. Tambem `format!("panel-{}", ...)` por quadro para o `id` (`panel.rs:3333`).
3. **Superficies `live` re-rasterizadas por quadro**: o hash inclui os dados de telemetria; cada quadro novo gera uma `RenderImage` de 0,3-1 MB marcada `transient` (`panel.rs:2969-2971`, `docs/cliente-leve.md` linhas 62-70). Medidores de agulha e barra (`rackkit.rs:800` `led_bar`, `:835` `vu`; `rackkit_extra.rs:1049` `needle_meter`) redesenham a face inteira para mover a agulha. E exatamente o caso do sprite parametrico.
4. **Atlas e cache duplicados** (secao 4): `drop_image`, `Stale`, `Orphans` (`image_cache.rs:1-12`, `panel.rs:3658-3661`) existem para consertar a vida das imagens no atlas do gpui.
5. **lm-gui nao cacheia nada entre quadros** (0 `.cached(`): a pagina de composicao refaz, a cada `render`, `self.tracks(cx)` (copia das faixas, `composition.rs:616`, `:310`), `layout(...)` de linhas (`:639`), `render_headers` e `render_timeline` (`:668-669`, `:1775-`) mesmo parada com um clipe selecionado. Tudo e O(faixas x itens visiveis) por quadro. Esse e o ganho de aplicativo mais direto, independente do gpui: separar "modelo de exibicao" (so recalcula ao mudar) de "pintura".
6. **`Workspace::render` faz mais do que montar elementos**: `format!` de chave de projeto por quadro (`workspace.rs:972`), clone de `status`/`preferences` (`:984`, `:1028`), chamadas de `set_tooltips`/`set_note_names` (globais) por quadro, e 54+ ouvintes de acao. Como `pace::again` notifica o Workspace, isso roda 30x/s tocando.
7. **Keymap duplicado**: o gpui tem arvore de despacho + predicados de contexto + tipos de acao; o app tem `REGISTRY` + `keymap/` + `mouse_defs.rs` (gestos de mouse tratados fora do gpui, `keymap/mod.rs:1-9`). Duas camadas para o mesmo conceito.
8. **`knob_face` (lm-gui/src/pages/ssl.rs:87-)**: um `canvas` por knob com varios `paint_quad` e `paint_path` (strokes de arco com 14 passos, `:126-127`) tesselados pelo lyon a cada quadro, para um objeto cujo unico dado variavel e o angulo do indicador (varredura A18).
9. **`tiles.rs`**: cache proprio de imagens da forma de onda com descarte total ao estourar (`tiles.rs:231`), em paralelo ao cache dos plugins.

O que o framework oferece e o app nao usa e que ja resolveria parte: `canvas()` com estado de prepaint (usado), `View::cached` (nao usado), tipo `Element` proprio (nao usado, 0 implementacoes), `Surface`/`PaintSurface` do gpui (`G/elements/surface.rs`; nao usado, e so macOS).

## 7. Proposta em tres niveis

Numeros de esforco sao **estimativa** de leitura de codigo. Ganhos em maquina fraca sao **hipotese** ate medir. "Arquivos afetados" conta arquivos de producao.

### Nivel A: remocoes cirurgicas e cache dentro do gpui e do app

O que muda:
- Remover o trabalho morto do app: os `div` por controle em `panel.rs:3375-3396`; `format!` de ids por quadro; `LM_PUMPSTATS` fora do laco do `Core` (`core.rs:145`).
- Tornar `Workspace::render` barato: mover o que so depende de estado mutavel para `observe`/`notify` (chave de projeto, menus nativos, preferencias) e registrar as acoes uma vez (ver B), nao por quadro.
- Usar `View::cached` nas paginas e telas que nao animam (browser, settings, picker) e em paineis de rack, com `cx.observe` explicito nos dados lidos (secao 1). Medir primeiro: o plano F6e ja pede isso (`docs/plano-renderizador-gl33.md` 11).
- Separar modelo de exibicao de pintura em `CompositionPage` (e `PianoRoll`, mixer): reconstruir `TrackView`/linhas so quando o documento ou a vista mudam (`composition.rs:616-669`).
- Dentro do gpui: `compute_style_internal` calculado uma vez por `div` (guardar o `Style` entre as fases); pular `with_element_state` para `div` sem estado; tirar `Style::default()` do caminho quente quando `base_style` e vazio; `GlobalElementId` sem alocar quando o caminho nao mudou; cena sem `paint_operations` quando nao ha `cached` (`G/scene.rs:129-137`); `finish_frame` do texto so se houve texto novo.
- Remover do fork o que o app nao usa: inspector, a11y (em curso), http client, schemars, list/uniform_list e animacao se nao usados; flags de taffy `grid`, `float_layout`, `block_layout` se confirmados sem uso (o app usa 1 `grid`).

Esforco (estimativa): pequeno (dias) para o app; pequeno a medio para os cortes no gpui.
Ganho esperado (hipotese): corta repeticao de trabalho por quadro, em especial no painel de plugin e no Workspace. Ordem de grandeza: nao medido.
Riscos: `cached` nao invalida sozinho ao ler o `Core` (precisa de observers) e e anulado por `window.refresh()` (`G/view.rs:556-557`); muda pouco a estrutura. Arquivos afetados: app ~6 (`workspace.rs`, `panel.rs`, `core.rs`, `composition.rs`, `piano_roll.rs`, `mixing.rs`); gpui: `elements/div.rs`, `element.rs`, `window.rs`, `scene.rs`, `taffy.rs`.

### Nivel B: substituir subsistemas por versoes do app

Subsistemas e substitutos:
1. **Camada retida** `Surface` (elemento unico do gpui, `impl Element`): conteudo desenhado so ao invalidar, guardado como lista de primitivas ou textura; um unico no de layout; `paint` reemite a lista guardada. Corresponde a F6c e substitui o par `ImageCache`+`control_image` nos plugins. Para valer na CPU, requer que `reuse_paint` deixe de reinserir primitiva por primitiva (guardar um bloco ja ordenado e copiar o intervalo). Hipotese de que esse e o ponto de maior ganho de CPU depois de nao reconstruir a arvore.
2. **Painel de layout fixo** (`FixedPanel`): filhos com retangulo absoluto conhecido; um no de layout so, sem taffy para os filhos, sem estilo flex. Cobre painel de plugin, mesa SSL, strips do mixer, transporte (`pages/gear.rs`, `pages/ssl.rs`).
3. **Sprite parametrico** (F6d): `PolychromeSprite`/`MonochromeSprite` com transformacao e opacidade por instancia; agulhas, knobs de corpo simetrico, playhead, preenchimento de medidor (itens A1, A9, A10, A13, A18-A20, B1-B4, B8, B9, B10 da varredura).
4. **Ordem z explicita**: aceitar uma ordem do chamador e pular `BoundsTree` quando o chamador diz "sem sobreposicao" (grade, notas, teclas do piano roll); mantem a arvore so no caminho geral.
5. **Texto**: rotulo pre-moldado (`Label` com lista de glifos cacheada), atlas de digitos para LCD, `Shaping::Basic` por padrao (secao 3).
6. **Acoes**: trocar `actions!` + `on_action` por um despachante unico que recebe `(id, argumento)` do registro proprio (`actions.rs`), com a tecla resolvida pelo `keymap/` do app; elimina 176 tipos, `inventory`, 162 `on_action`, e a arvore de despacho para teclas (foco e `key_context` ainda precisam de alguma coisa).
7. **Substituir `gpui-component`**: campo de texto proprio (linha unica; area de texto de `project.rs` e `Textarea`), `Tooltip`, `Switch`, `Root` (so camadas de overlay).

Esforco (estimativa): medio (semanas), por item: 1-3 medio cada; 4-5 pequeno-medio; 6 medio; 7 medio a grande (o campo de texto com IME/selecao/clipboard e o item caro).
Ganho (hipotese): corta os trabalhos O(visiveis) por quadro nos paineis e nos medidores; o ganho de memoria vem de menos imagens CPU. nao medido.
Riscos: formato de `Scene` e renderizador GL (outro agente) precisam concordar sobre a transformacao e sobre o bloco pre-ordenado; testes em `lm-gui` dependem do harness do gpui (16 arquivos, 916 linhas citam `TestAppContext`/`VisualTestContext`/`debug_selector`/`debug_bounds`; ~10 mil linhas de arquivos de teste). Arquivos de producao afetados: `gpui_component` 23; `on_action` 11 (as 162 linhas); `canvas(` 26; `cx.listener` 39 (mantidos se o contexto ficar).

### Nivel C: manter so janela, plataforma e renderizador; substituir elemento, layout e entidade

Manter do gpui: `gpui-pre-linux` (X11, entrada, janela), `gpui-pre-platform`, o renderizador GL novo, o atlas, o sistema de texto de cosmic-text, `Scene`/primitivas, cursor, clipboard, dialogos de arquivo. Substituir: `Element`/`Div`/`Styled`/`Refineable`, taffy, `Entity`/`Context`/`Window` com o modelo de lease, observers, arvore de despacho, `View`, `Action`.

Substituto: um toolkit retido pequeno para este DAW: arvore de widgets com tipos concretos (enum, sem `dyn` no caminho quente), `Style` compacto de poucos campos, layout por duas politicas (pilha linear e retangulo absoluto), flag de sujo por widget, cena construida so de widgets sujos e guardada por camada, eventos roteados por lista de retangulos, estado em structs simples (`Rc<RefCell>` ou ids) em vez de `Entity<T>`.

Esforco (estimativa): grande. Escopo de migracao medido: os 69 arquivos que `use gpui`: 59 em lm-gui (43,7 mil linhas) e 10 em lm-gui-plugins (6,5 mil linhas); fora do alcance estao 64,6 mil linhas de producao que nao tocam o gpui. Dentro do alcance: `div()` 976 linhas, `.child(` 1.396, `cx.listener` 710, `Context<` 837, `impl Render` 26 views, `gpui_component` 23 arquivos. Ordem de grandeza: reescrita de todas as telas de lm-gui (piano roll 3,5 mil, instrumento 3,3 mil, composicao 2,6+2,6 mil, mixer 2,3 mil) por mais um toolkit de widgets (campo de texto, menus, dialogos, listas com rolagem). **Estimativa: varios meses de uma pessoa.**
Ganho (hipotese): maior possivel (custo proporcional ao que mudou, memoria fixa e previsivel, compile time muito menor sem proc macros de estilo/acao nem `gpui-component`). nao medido.
Riscos: reescrever acessibilidade e foco, IME e campo de texto, menus nativos, arrastar-e-soltar, multi-janela; perda de testes baseados no harness do gpui; regressoes visuais (a captura de tela antes/depois do plano 11.2 mitiga). Caminho incremental sugerido (hipotese de menor risco): hospedar o toolkit novo dentro de gpui como **um** elemento (o nivel B1/B2 e exatamente isso) e migrar tela a tela; so remover o gpui quando a ultima sair.

## 8. Dez maiores fontes de cerimonia, por retorno esperado nas maquinas fracas

Ordem por retorno esperado (**hipotese**, nao medido) e custo de mudanca:

1. **Reconstrucao total da arvore a cada quadro** (render de toda view nao cacheada a partir da raiz, `G/window.rs:3937`, `G/view.rs:504-507`) combinada com `pace::again` notificando o Workspace (`pace.rs:96`). Mitigacao: nivel A (`cached` + observers + separar modelo de exibicao) e nivel B1 (`Surface`).
2. **Cena nao retida**: mesmo com cache de view, `replay` reinsere cada primitiva e a ordena de novo (`G/scene.rs:141-163`). Mitigacao: bloco pre-ordenado por camada (B1) e pular quadro com cena igual (F6a).
3. **taffy recriado do zero** (`G/taffy.rs:46-52`) com conversao de `Style` por no. Mitigacao: `FixedPanel` (B2), desligar grid/float/block (A).
4. **Custo por elemento**: `Style::default` + refine x3 (`G/elements/div.rs:2260`, `:2353`, `:2561`, `:3467`), `DispatchNode` por elemento (`G/element.rs:465`), `GlobalElementId` com `Arc` (`G/element.rs:220-250`), `Interactivity` de ~50 campos. Mitigacao: A (cachear `Style` entre fases), B/C.
5. **Trabalho morto no app por quadro**: divs placeholder dos controles (`panel.rs:3375`), ids com `format!` (`panel.rs:3333`), 54+ closures de acao e `format!`/clones no Workspace (`workspace.rs:972-1088`), `tracks()` por quadro (`composition.rs:616`), pump a 100 Hz com variavel de ambiente (`core.rs:79`, `:145`). Mitigacao: A, custo minimo.
6. **Ordem z por `BoundsTree` e primitiva duplicada** (`G/scene.rs:87-139`; `G/bounds_tree.rs:120-136`). Mitigacao: B4.
7. **Texto**: `shape_line`/`layout_line` por rotulo, hash por quadro, `raster_bounds`+atlas+`BoundsTree` por glifo, `Shaping::Advanced`, `FontSystem::new()` com fontes do sistema (`cosmic_text_system.rs:132`, `:748`; `G/window.rs:5109-5125`). Mitigacao: B5.
8. **`gpui-component`** para 1 campo de texto, `Root`, tooltip e `Switch` (115 mil linhas, grafo grande de dependencias; um `Root` por janela). Mitigacao: B7.
9. **Entidades e acoes**: insercao em conjunto por `read` (`G/app/entity_map.rs:287-293`), reassinatura por quadro (`G/app.rs:1468-1494`), 176 tipos de acao com registro `inventory` e dupla camada com o `REGISTRY` do app (`actions.rs:731-760`). Mitigacao: B6, C.
10. **Memoria**: dois `Frame` por janela com cena duplicada, tres arenas de 1 MiB, imagens dos paineis em CPU e atlas (ate 128 MB de piso-teto + atlas), uma `Root`+`Window` por janela secundaria. Mitigacao: B1 (menos imagens CPU) e limites unicos.

## 9. Decisoes que o usuario precisa tomar

1. **Nivel alvo**: A agora (barato, medir antes), B em seguida, e C so se medidas mostrarem que A+B nao bastam? Ou ja planejar C com migracao tela a tela sobre `Surface`?
2. **`gpui-component`**: autorizar a substituicao por um campo de texto, tooltip e `Root` proprios (nivel B7)? E o campo de texto precisa de IME e selecao completa ou basta teclado Latin com copiar/colar?
3. **Layout**: manter taffy (flex) para as telas de formulario e usar `FixedPanel` so nos paineis, ou remover taffy inteiro no longo prazo?
4. **Sistema de acoes**: aceitar trocar `actions!`/`on_action` por despachante unico por id (perde o `key_context` por tipo do gpui), ou manter o gpui para teclado?
5. **Texto**: o app suporta quais idiomas e escritas? Se so Latin, podemos usar `Shaping::Basic`, fontes embutidas e atlas de digitos; se houver CJK/arabe, o caminho avancado fica.
6. **Multi-janela**: janelas separadas para efeitos, instrumento, zoom e picker sao requisito, ou podem virar paineis flutuantes dentro da janela principal (corta `Window`+`Root`+`Frame` por janela)?
7. **Testes**: aceitar reescrever a parte dos ~10 mil linhas de teste de GUI que depende de `TestAppContext`/`debug_selector`, caso o nivel C va adiante?
8. **Medicao primeiro**: autorizar um microbenchmark (fora do disco raiz) que conte elementos, nos taffy, hitboxes e primitivas por quadro em tres cenas (repouso, tocando com mixer, tocando com piano roll) para substituir as hipoteses acima por numeros antes de escolher o nivel?
9. **Compatibilidade com o snapshot**: o fork vai parar de seguir o upstream de vez (a partir do que o usuario disse, sim); se confirmado, as regras do plano F6 sobre "diff pequeno" deixam de valer e podemos remover o que nao usamos sem cerimonia de documentacao.
