# Varredura dos itens que se movem ou mudam com frequencia

Levantamento somente de leitura de `crates/lm-gui` e `crates/lm-gui-plugins` (sem `vendor/`, `target/`, testes). Nada foi compilado nem medido: todo custo de CPU abaixo e **nao medido**, e todo ranking e **estimativa** a partir da leitura do codigo.

## Resumo

- Existem dois mundos de desenho. **lm-gui** (paginas e telas) desenha direto com chamadas do gpui (`paint_quad`, `paint_path`, `canvas(`), zero `Canvas` CPU; a unica rasterizacao CPU e a das tiles de forma de onda (`tiles.rs`) e das tiras de gradiente (`ui/gradient.rs`). **lm-gui-plugins** nao usa `paint_quad`/`paint_path` nenhum: tudo e `Canvas` f32 (`raster.rs`) -> `RenderImage` -> `paint_image`, uma imagem por controle (`panel.rs:2659`, `panel.rs:3641`).
- Nos plugins, botoes/knobs/LEDs/toggles/sliders ja sao cacheados por estado (knob por grau inteiro, `panel.rs:2665`), entao rodar um knob rasteriza no maximo uma imagem por grau novo. O que **nao** e cacheado de forma util sao as superficies `live` (medidores, VU, escopios, espectro, graficos): ha 29 `live: true` literais e 80 chamadas `kit::live(`/`live("`; o hash inclui os valores do frame de telemetria, entao cada frame novo (ate 30 Hz) re-rasteriza o canvas inteiro e o cache so guarda a imagem por 1 frame (`transient`, `panel.rs:2969-2971`).
- Em varios medidores o que muda e so um parametro (angulo da agulha do VU, numero de segmentos acesos de uma escada de LEDs, brilho de uma lampada) e o resto da imagem (papel, escala, textos, bisel) e redesenhado junto a cada frame: `rackkit.rs:835` (`vu`), `rackkit.rs:800` (`led_bar`), `rackkit_extra.rs:1049` (`needle_meter`). Sao os melhores candidatos a `dinamico-parametrico`.
- Em lm-gui nada e cacheado entre frames (nenhum `.cached(` no codigo): a pagina de mixagem SSL, a timeline, o piano roll, a automacao e o step editor re-emitem todas as primitivas a cada frame de animacao. A agulha do VU, o playhead e o cursor sao apenas posicoes/angulos calculados na CPU a cada frame.
- Itens `dinamico-conteudo` reais (pixels mudam): espectro/waterfall, osciloscopio/vectorscope, historico rolante de limitador/graficos Calf, waveform de sampler, notas do piano roll, curvas de automacao. Para esses o caminho GPU e textura/buffer de dados com shader, nao transformacao.

## Como ler a tabela

Metodo: `Canvas` = raster CPU -> `RenderImage`; `quad` = `paint_quad`; `path` = `paint_path`; `canvas(` = elemento gpui de pintura direta; `div` = layout gpui de divs (sem pintura propria); `img` = imagem/PNG/SVG pronta.
Frequencia: telemetria/pace = 30 Hz (`crates/lm-gui-plugins/src/pace.rs:24`, `HZ`). "por frame" = a cada frame de animacao pedido por `pace::again`, que so e pedido enquanto algo anima (`workspace.rs:1015` quando toca; `panel.rs:3305/3315` quando ha superficie `live` ou medidor de fader mostrado).
Classes: `estatico`, `dinamico-parametrico` (so transform/opacidade/cor/posicao), `dinamico-conteudo` (pixels mudam).

Chave de cache dos plugins (valida para todas as linhas "plugin"): `ImageCache` por `(indice do controle, chave de estado ^ escala)` (`panel.rs:2961`), com orcamento 16-128 MB e 4096 entradas (`image_cache.rs:18-25`); entradas `transient` (superficies `live` e faders com medidor) so vivem 1 frame (`image_cache.rs:92`, `panel.rs:2969-2971`).

## Tabela de itens

### A. lm-gui (paginas e telas)

| # | Item | Funcao (arquivo:linha) | Metodo | O que muda / frequencia | Cache | Classe | Como GPU substituiria |
|---|---|---|---|---|---|---|---|
| A1 | Playhead da timeline | `pages/composition.rs:2292` (dentro do `canvas(` de `render_timeline`, `:1775`) | quad 1 px | posicao de reproducao interpolada (`pos.at(HostTime::now())`, `composition.rs:652`); por frame enquanto toca | cache not found (recalculado em `render`) | dinamico-parametrico | um quad com uniform de posicao x; hoje ja e 1 quad, o custo real e reconstruir a cena inteira ao redor. |
| A2 | Regua, ticks, grade, sombreado de compassos da timeline | `composition.rs:2217-2271` | quad (muitos) | scroll/zoom e tempo; a grade e recalculada a cada `render` | cache not found | dinamico-parametrico (translacao com scroll) | grade como padrao repetido em shader com offset/escala de scroll. |
| A3 | Itens (clips) com borda/fundo, fades, ganho, selecao | `composition.rs:2364` `paint_one` (`Paint::Item` `:2471`, `Paint::Edges` `:2418`) | quad + path (fades: path preenchido ate 24 passos) | scroll, zoom, edicao, selecao; path tem tesselacao lyon por frame | cache not found | dinamico-parametrico (posicao/tamanho) com fade = dinamico-conteudo ao editar | clip = quad instanciado com retangulo/cor por instancia; fade como textura de curva 1D ou SDF no shader. |
| A4 | Forma de onda das faixas (tiles) | `tiles.rs:263` `paint_wave`, raster em `tiles.rs:244` `rasterize` | `RenderImage` de pixels (RgbaImage manual) + `paint_image` | so ao pedir novo nivel/tile; scroll apenas move as imagens; zoom entre niveis estica na GPU (doc do modulo `tiles.rs:1-6`) | sim, por `(resource, level, tile, color)`, `MAX_IMAGES=512`, ao estourar descarta **todas** (`tiles.rs:229-233`) | estatico (conteudo) com transform parametrico | ja e o modelo alvo; melhorar so a politica de despejo (descarta tudo de uma vez). |
| A5 | Notas de clip na timeline (mini barras) | `composition.rs:2510` (`Body::Notes`) | quad | scroll/zoom/edicao | cache not found | dinamico-parametrico | instancias de retangulo (x, w, y, opacidade=velocity). |
| A6 | Curvas de automacao nas linhas da timeline e fade handles | `composition.rs:2400` (`Paint::Curve`) | path stroke + quad | edicao; scroll | cache not found | dinamico-conteudo (forma muda ao editar) | polilinha em buffer de vertices; scroll como transform. |
| A7 | Curva de tempo (lane de tempo) | `composition.rs:2272-2277` | path stroke | edicao; scroll | cache not found | dinamico-conteudo | idem A6. |
| A8 | Marcas xrun, loop, punch | `composition.rs:2229-2252, 2278-2288` | quad | evento / edicao | cache not found | estatico (entre eventos) | quads com transform de scroll. |
| A9 | Medidor de nivel da faixa (header) | `ui/widgets.rs:69` `meter` -> `:73` `paint_meter` (usado em `composition.rs:1425`) | quad 1 + ate 3 zonas | valor de meter suavizado (`core.rs:470` `advance_meters`) por frame enquanto toca | cache not found | dinamico-parametrico (altura da barra) | quad com gradiente fixo + uniform de altura/clip. |
| A10 | Knob generico (faixa, instrumento, efeito) | `ui/widgets.rs:89` `knob_face` (usos `composition.rs:1294`, `screens/instrument.rs:691`, `screens/effect.rs:607`) | quad + path | valor do parametro | cache not found | dinamico-parametrico (rotacao do ponteiro) | disco estatico + ponteiro rotacionado por uniform. |
| A11 | Piano roll: fundo, linhas de teclas, grade, marcas | `screens/piano_roll.rs:1901` `paint` (`:1908-1962`) | quad (centenas, 1 por linha de grade/tecla) | scroll, zoom, grade; por frame enquanto toca (`piano_roll.rs:2054`) | cache not found | dinamico-parametrico (scroll) | grade em shader com offset/escala. |
| A12 | Piano roll: notas | `piano_roll.rs:1852` `note` (loop em `:1985`) | quad arredondado por nota (+ path de pitch bend/MPE) | edicao, arrasto, selecao; opacidade = velocity | cache not found | dinamico-parametrico (posicao/tamanho/opacidade) | instancias de retangulo; bend/MPE continuam path (conteudo). |
| A13 | Piano roll: cursor de reproducao | `piano_roll.rs:2010` | quad 1 px | posicao por frame (`play_tick`, `:2039`) | cache not found | dinamico-parametrico | uniform de x. |
| A14 | Piano roll: teclado lateral e regua | `piano_roll.rs:2368` `render_keys`; regua dentro de `render_center` `:2457` (path do cursor `:2590`) | quad + path | scroll, teclas pressionadas | cache not found | dinamico-parametrico | idem A11. |
| A15 | Editor de automacao: grade e curva | `screens/automation.rs:1199` `paint`; `:1650` `render_center` | quad + path | edicao, scroll, cursor (`:1365` `pace::again` quando toca) | cache not found | dinamico-conteudo (curva) / parametrico (grade e cursor) | curva em buffer de vertices; grade como A11. |
| A16 | Step editor: celulas | `screens/steps.rs:531` `paint`; `:832` `render_group` | quad arredondado por celula visivel | edicao, passo em reproducao (`:630`) | cache not found | dinamico-parametrico (cor/opacidade por celula) | instancias com cor por instancia; passo atual = uniform de indice. |
| A17 | Teclado do instrumento, envelope DAHDSR, LFO | `screens/instrument.rs:3089` `paint_keys`, `:3114` `paint_envelope`, `:3142` `paint_lfo` | quad / path | tecla segurada (`:3205` anima 260 ms), parametros | cache not found | teclado: parametrico; envelope/LFO: dinamico-conteudo | teclas como quads com tint; curvas em buffer de vertices. |
| A18 | SSL (mesa 4000 G): knob | `pages/ssl.rs:87` `knob_face` (usado em `mixing/ssl.rs:388, 765, 871`; `ssl_master.rs:202`) | quad + path (11 ticks, arcos de 14 passos, gradientes) | travel do parametro (arrasto, automacao); nao quantizado | cache not found | dinamico-parametrico (so o indicador gira; corpo e escala sao estaticos) | corpo/escala estaticos em textura, indicador rotacionado por uniform. |
| A19 | SSL: fader (pequeno e grande) | `pages/ssl.rs:426` `fader` (`mixing/ssl.rs:841, 1073`; `ssl_master.rs:297`) | quad (12 sitios) | travel | cache not found | dinamico-parametrico (translacao vertical da capa) | trilho estatico + capa transladada por uniform. |
| A20 | SSL: VU analogico com agulha | `pages/ssl.rs:639` `vu_face` (`mixing/ssl.rs:354`, `ssl_master.rs:63, 113`) | quad + path (bisel, gradientes, 9 camadas de brilho, escala, agulha) | posicao da agulha, balistica em `mixing/ssl.rs:1376` `update_needles`; por frame enquanto toca | cache not found | dinamico-parametrico (so a rotacao da agulha) | face estatica em textura; agulha = linha/quad rotacionado por uniform. |
| A21 | SSL: goniometro e correlacao | `pages/desk.rs:94` `goniometer`, `:125` `correlation` | quad por ponto (ate N pontos) + path nos eixos | pontos de telemetria por frame | cache not found | goniometro: dinamico-conteudo; correlacao: parametrico | goniometro como buffer de pontos/textura de persistencia; correlacao = quad com largura uniform. |
| A22 | SSL: bobina do transformador, plain knob, marcador de grupo | `mixing/ssl.rs:908` `s_coil`, `desk.rs:45` `plain_knob`, `desk.rs:199` `group_marker` | path / quad | so ao mudar estado | cache not found | estatico (entre eventos) | textura estatica tintada. |
| A23 | Strip: LEDs de efeito, botoes, VCA, nome | `pages/mixing.rs:1218` `effect_leds`; muitos `div` em `mixing/ssl.rs` | div (sem pintura propria) | estado de slot | cache not found | estatico | n/a (cores por uniform se virar GPU). |
| A24 | Display de tempo/posicao (transporte) | `pages/gear.rs:351` `seg_text` (usos `transport.rs:558, 575, 594, 645, 659, 682`) | quad (7 segmentos x caracteres, mais os apagados fantasma) | texto muda com a posicao por frame enquanto toca | cache not found | dinamico-conteudo (digitos mudam) mas cada segmento e so liga/desliga | atlas de glifos 7 segmentos com uniform de digito, ou quad por segmento com cor por instancia. |
| A25 | Medidor LED CPU/OUT do transporte | `pages/gear.rs:455` `led_meter` (usos `transport.rs:846-847`) | div (10 divs) | `tele.load` e nivel master por frame | cache not found | dinamico-parametrico (quantos acesos) | N quads com cor por instancia ou barra com clip. |
| A26 | Glifos de botoes do transporte | `pages/gear.rs:57` `glyph` | path | so ao mudar cor/estado | cache not found | estatico | textura tintada. |
| A27 | Miniaturas de efeito (picker) e tiras de gradiente | `screens/effect_picker.rs:963` (`img`), `ui/gradient.rs:44` `strip` | `RenderImage` | estatico apos gerar (`effect_picker.rs:1163` anima enquanto gera) | sim: `thread_local STRIPS` por `(from,to,along)` (`gradient.rs:31`); miniaturas em `Pictures` | estatico | ja eficiente. |

### B. lm-gui-plugins: controles comuns de painel (todos `Canvas` -> `RenderImage`)

Desenho por controle em `PluginPanel::control_image` (`panel.rs:2659`), uma imagem por controle por frame; `paint` (`panel.rs:3641`) so emite `paint_image`.

| # | Item | Funcao | O que muda / frequencia | Cache | Classe | GPU |
|---|---|---|---|---|---|---|
| B1 | Knob LMMS (Dark28, Bright26, Small17, Vintage32, Styled) | `widgets.rs:352` `draw_knob` | angulo em graus inteiros (arrasto, automacao, roda) | sim: `style.cache_key ^ angulo ^ centro` (`panel.rs:2668-2670`); no maximo ~270 imagens por estilo | dinamico-parametrico | corpo (pixmap) fixo + linha/arco por uniform; arco do valor tambem pode ser SDF. |
| B2 | Knob Guitarix | `gxwidgets.rs:116` `draw_knob` | angulo | sim (mesma chave B1) | dinamico-parametrico | anel de LED depende do valor: shader com uniform de valor. |
| B3 | Knobs analogicos (bakelite, fluted, API, Neve, SSL...) | `analogwidgets.rs:901` `draw_knob` (corpos em `:180-648`) | angulo | sim (B1) | dinamico-parametrico, com ressalva: iluminacao esta embutida no corpo (`fluted` gira as estrias mas a luz e fixa), entao girar a imagem inteira seria fisicamente errado | corpo estatico + marca/estrias como camada rotacionada; luz como camada separada. |
| B4 | Knobs do rack (Pointer, Fluted, Knurled etc.) | `rackkit.rs:605` `draw_knob`; variantes `rackkit_extra.rs:91-440` | angulo | sim (B1) | dinamico-parametrico (mesma ressalva de luz) | idem B3. |
| B5 | Botao de pixmap, wave icons, toggle | `panel.rs:2677-2694`; `widgets.rs:1218` `draw_wave_icon`; `widgets.rs:1123` `draw_mute_button` | on/off (clique, `pressed`) | sim, chave `on` | estatico (2 estados) | duas texturas, escolha por uniform. |
| B6 | LED (check box LMMS) | `widgets.rs:1185` `draw_led` | `on` | sim, chave `on` | dinamico-parametrico (brilho/cor) | disco estatico com tint e glow por uniform. |
| B7 | LCD de numeros e LCD float | `widgets.rs:639` `draw_lcd`, `:582` `draw_lcd_float` | valor do parametro (texto) | sim, hash do texto (`panel.rs:2697-2718`) | dinamico-conteudo (digitos) | atlas de digitos + indices por uniform. |
| B8 | Slider pixmap | `panel.rs:2742-2757` (Kind::Slider) | valor | sim, chave y*4 | dinamico-parametrico (translacao) | quad transladado. |
| B9 | Fader LMMS com medidor L/R | `widgets.rs:1044` `draw_fader`; knob `:1094` | valor do fader e picos (a cada linha 1 px com `fill_rect`, `:1074-1080`) a 30 Hz; queda 1.07 por update (`panel.rs:2773-2776`) | hash de valor+picos*100, mas marcado `transient` (`panel.rs:2969`) | fader: parametrico; medidor: parametrico (altura do preenchimento com gradiente de cores por dB) | capa translada; barra = gradiente fixo + altura uniform. |
| B10 | Grafico editavel (forma de onda dos sintes) | `widgets.rs:763` `draw_graph` | amostras e cursor | sim, hash de todas as amostras + cursor | dinamico-conteudo | linha em buffer de vertices. |
| B11 | Combo/lista/edicao de texto | `widgets.rs:704` `draw_combo`; `panel.rs:2720-2757` | selecao/foco | sim | estatico | n/a. |
| B12 | Texto (labels, leituras, flutuante de valor) | `panel.rs:3664` (texto gpui) | leituras mudam com o valor | cache not found (texto e refeito a cada `render`; custo de shaping nao medido) | dinamico-conteudo | n/a (texto continua atlas de glifos). |
| B13 | Fundo do painel LMMS | `panel.rs:3360` `img(bg.gpui_image())` | nunca | gpui carrega PNG/SVG uma vez | estatico | ja eficiente. |

### C. lm-gui-plugins: superficies `live` (medidores, telas) e faces do rack

`SurfaceSpec.live=true` (`spec.rs:435`) significa "redesenhada todo frame". Hash inclui `frame`, historico, hover, zoom, parametros lidos (`panel.rs:2870-2900`).

| # | Item | Funcao | O que muda / frequencia | Cache | Classe | GPU |
|---|---|---|---|---|---|---|
| C1 | **VU analogico (agulha)** em faces de rack/analogicas | `rackkit.rs:835` `vu`; `rackkit_extra.rs:1049` `needle_meter`; agulha/balistica `analogwidgets.rs:1149/1165`; ex.: `panels/rack/compressor.rs:60` `draw_meter` (84x150), `rack/maletomp.rs:362` (96x170) | deflexao da agulha, a 30 Hz; balistica re-simula o historico (ate 6 s) a cada frame | nenhum util: chave inclui frame e historico, `transient` | dinamico-parametrico (so o angulo muda; papel, escala, 11 marcas com texto, arco, brilho e vidro sao identicos) | face em textura estatica, agulha rotacionada por uniform; balistica pode ser calculada na CPU em float (barato) e enviada como angulo. |
| C2 | **Escadas/barras de LED** | `rackkit.rs:800` `led_bar` (35 chamadas em 30 arquivos), `panels/rack/compressor.rs:77`, `rack/eq.rs:250`; Guitarix `gxwidgets.rs:369` `draw_meter` | numero de segmentos acesos a 30 Hz; `held()` (`rackkit.rs:1696`) mantem pico com queda por tempo | nenhum (transient) | dinamico-parametrico (N estados discretos) | segmentos como instancias com cor por instancia, ou barra apagada + barra acesa com clip por uniform. |
| C3 | Lampadas/LEDs de painel (reducao de ganho, clip, key) | `rackkit.rs:752` `led`, `:777` `jewel`; `rackkit_extra.rs:923` `neon`, `:985` `panel_lamp`, `:1153` `peak_pair`; ex.: `rack/peaklimiter.rs:209`, `rack/tremolo.rs:152` | nivel 0..1 (brilho) a 30 Hz | nenhum (transient) | dinamico-parametrico (opacidade/cor do glow) | disco estatico + glow por uniform de nivel. |
| C4 | Displays digitais/LCD/nixie/matriz de pontos | `rackkit.rs:956` `seg7`, `:943` `lcd_text`; `rackkit_extra.rs:1162` `nixie`, `:1283` `dot_matrix` | texto muda com leitura | nenhum se `live` | dinamico-conteudo (digitos) | atlas de glifos. |
| C5 | **Espectro e waterfall** | `panels/spectrumanalyzer.rs:273` `draw_spectrum` (540x200), `:392` `draw_waterfall` (540x170, 96x256=24576 `fill_rect` por frame); rack: `panels/rack/spectrumanalyzer.rs:150` `draw_screen` (456x142) | dados do espectro a 30 Hz | nenhum (transient) | dinamico-conteudo | espectro: buffer de vertices/textura 1D + shader; waterfall: textura 2D rolante (uma linha nova por frame) + paleta no shader. |
| C6 | Osciloscopio e vectorscope | `panels/oscilloscope.rs:40`, `panels/rack/oscilloscope.rs:93` (340x170), `panels/rack/vectorscope.rs:85`, `:157`, `panels/vectorscope.rs` | amostras a 30 Hz, janela rolante | nenhum | dinamico-conteudo | linha de vertices/pontos com persistencia em textura de acumulo. |
| C7 | Tela do limitador/compressor com historico rolante (hash inclui `epoch_ms()/6`, 1 px = 6 ms: re-rasteriza por frame) | `panels/rack/juicy_limiter.rs:372` `draw_screen` (420x176); EQ `panels/rack/eq.rs:173` `draw_display`; `rack/dynamicsprocessor.rs:192` | historico de ate 6 s (`panel.rs:2817-2845`), params | nenhum | dinamico-conteudo (mas a rolagem e translacao do historico) | textura de historico em anel com offset de scroll por uniform. |
| C8 | Graficos Calf (telas LCD, VU, LED, sliders, knobs) | `panels/calf/draw.rs:647` `draw` (knob `:321`, vumeter `:494`, led `:403`, screen `:256`, slider `:569`); graficos em `calf/graphs_*.rs` | valores de telemetria / parametros | sim, so para as figuras-fonte: `CACHE` de `RgbaImage` (`calf/draw.rs:27`, max 512); a superficie em si segue regra B/C | meter/LED: parametrico; telas: conteudo | idem C1/C2/C5. |
| C9 | Sampler: zonas, foto, waveform com peaks | `panels/sampler.rs:173` `draw_zones`, `:149` `draw_photo`, `:204` `draw_wave`; `sampler_wave.rs` | zonas ativas (`SURFACE_FADE`: redesenha a cada 33 ms enquanto a ultima mudanca e recente, `panel.rs:2894-2900`); waveform muda com zoom/janela | sim por hash (peaks, janela) quando parado | foto: estatico; zonas: parametrico (opacidade); waveform: conteudo | zonas = quads com alpha; waveform = tiles como A4. |
| C10 | Backdrops de face (placa, parafusos, textos, escalas) | `rackkit.rs:1670` `backdrop`; `rackkit.rs:139` `plate`; ex.: `panels/rack/compressor.rs:29` | nunca | sim, uma vez por escala (reads vazio, nao live) | estatico | ja eficiente. |
| C11 | Chaves, botoes iluminados, sliders do rack | `rackkit.rs:1094` `draw_switch`, `:1442` `draw_slider_styled`; `rackkit_extra.rs:618-697` faders; `rackkit.rs:1154` `switch_draw` | estado / valor | sim (superficie nao live: hash dos parametros lidos) | switch: estatico (2-3 estados); slider: parametrico (translacao) | texturas por estado; capa transladada. |
| C12 | Pedais (face do pedal, LED do footswitch) | `rackkit_pedal.rs:533` `enclosure`, `:734` `led` | on/off do LED; knobs como B4 | sim | estatico / parametrico | idem. |
| C13 | Zyn face (ZynAddSubFX) | `zynface/mod.rs:462` `render` (cena reconstruida todo frame, `zynface/layout.rs:16` `build`); prims `zynface/art.rs:378` `draw` | fase animada durante `building` (`:465`), arrasto, abas | sim, por prim: chave = hash do `Debug` do prim + tamanho + escala (`mod.rs:480-491`); a formatacao `format!("{:?}")` roda por prim por frame | estatico entre eventos; durante `building.active` conteudo | prims como quads/texturas, `phase` por uniform. |

### D. lm-gui-plugins: instrumentos (Baixo LM, `panels/baixo_lm.rs` e `instruments/`)

| # | Item | Funcao | O que muda | Cache | Classe | GPU |
|---|---|---|---|---|---|---|
| D1 | Palco com o desenho fotorrealista do baixo | `panels/baixo_lm.rs:269` `draw_stage` -> `(drawing_of(model).render)(scale)` (ex.: `instruments/jazz_bass.rs:60`, 9 modelos); kit em `rackkit_instruments.rs` (3146 linhas) | so ao trocar de modelo/escala | sim pela chave da superficie (`reads` com campo `model`); dentro de `render` nenhum cache encontrado (cache not found) | estatico | textura gerada uma vez; ja eficiente se a chave nao mudar. |
| D2 | Knobs do instrumento (cabecas shadeadas fisicamente) | `baixo_lm.rs:290` `draw_knob` (`Layer`: mascaras, plastico, metal) | valor do parametro, **nao quantizado** (hash dos bits do f64 em `panel.rs:2879-2882`) | cada valor distinto gera nova imagem; cache por chave sem limite de granularidade | dinamico-parametrico (rotacao do ponteiro) | corpo + ponteiro rotacionado por uniform; evitaria uma imagem pesada por valor arrastado. |
| D3 | Marcador de pluck (linha, alca, rotulo) | `baixo_lm.rs:458` `draw_pluck` | parametro `pluck_at`, arrasto | sim por hash | dinamico-parametrico (translacao x) | quad transladado + texto. |
| D4 | Chaves slide e segmentos | `baixo_lm.rs:316` `draw_switch`, `:544` `draw_segments` | estado | sim | estatico | texturas por estado. |

## Contagens por metodo

Comandos usados (rodados em `/home/eliezer/lmb/LinuxMusic/LinuxMusicBeta/crates`; `F1`=`$(find lm-gui/src -name '*.rs' -not -path '*test*' -not -name '*test*')`, `F2` igual para `lm-gui-plugins/src`; 77 e 217 arquivos):

```
grep -n 'Canvas::new(' $F        | wc -l
grep -n 'into_image()' $F        | wc -l
grep -n 'paint_quad(' $F         | wc -l
grep -n 'paint_path(' $F         | wc -l
grep -nE '(^|[^_a-zA-Z.])canvas\(' $F | wc -l
grep -nE '\bsvg\(\)' $F          | wc -l     # 0 nos dois
grep -n 'paint_image(' $F        | wc -l
grep -nE '\bimg\(' $F            | wc -l
grep -n 'RenderImage::new' $F    | wc -l
grep -nE 'fn [a-z_0-9<>]+\(.*(c|cv|canvas|out): &mut Canvas' $F2 | wc -l
```

| Metodo | lm-gui | lm-gui-plugins |
|---|---|---|
| `Canvas` CPU (`Canvas::new(`) | 0 | 36 (33 fora de `raster.rs`; as de `rackkit*_catalogue`, `thumbs`, `rackkit.rs:1731` `preview` e testes de pagina sao estaticas/ferramentas) |
| `Canvas` -> `RenderImage` (`into_image()` fora de `raster.rs`) | 0 | 4 (`panel.rs:2967`, `zynface/mod.rs:65`/`:485`, `thumbs.rs:99`) |
| funcoes que recebem `&mut Canvas` (sitios de desenho CPU) | 0 | 578 |
| `RenderImage::new` (raster CPU fora do `Canvas`) | 2 (`tiles.rs:257`, `ui/gradient.rs:65`) | 1 (`image_cache.rs:225`, so em teste do cache) |
| `paint_quad(` | 101 (maiores: `pages/ssl.rs` 28, `screens/piano_roll.rs` 25, `pages/composition.rs` 20, `screens/automation.rs` 11) | 0 |
| `paint_path(` | 30 (`ssl.rs` 5, `composition.rs` 5, `piano_roll.rs` 4, `automation.rs` 4, `gear.rs` 4) | 0 |
| `canvas(` (elemento gpui) | 33 (varios so medem bounds, ex.: `mixing.rs:2092, 2158`, `effect.rs:371`) | 4 (`panel.rs:3128, 3363`, `zynface/mod.rs:509`, `host.rs:190`; `panel.rs:3363` e `zynface` pintam as imagens; os outros so ouvem eventos) |
| svg / `paint_svg` | 0 | 0 de pintura direta; fundos `.svg` via `img(asset.gpui_image())` (`panel.rs:3360`, `assets.rs:28`) |
| `img(` / `paint_image(` | `img(` 4 (`effect_picker.rs:963`, `gradient.rs:76`, `icons.rs:343-344`); `paint_image` 1 (`tiles.rs:290`) | `img(` 2 reais (`panel.rs:3360, 3527`; os outros resultados sao metodo `p.img` do Calf); `paint_image` 2 (`panel.rs:3655`, `zynface/mod.rs`) |
| superficies `live` | n/a | 29 `live: true` + 80 chamadas `kit::live(`/`live("` em 57 arquivos (algumas fora do arquivo de `panels/rack/`) |

Observacao: `Canvas` e f32 premultiplicado de 16 bytes/pixel com cobertura analitica por pixel via closure (`raster.rs:114-162`); `into_image` converte tudo para BGRA 8 bits (`raster.rs:388-398`) e a imagem nova ainda sobe ao atlas do gpui e e descartada depois (`image_cache.rs` doc, linhas 3-9). Custo real: **nao medido**.

## Ranking dos 15 itens mais caros durante a reproducao (TUDO ESTIMATIVA, nao medido)

Criterio: frequencia de mudanca x custo de redesenho x instancias simultaneas possiveis.

1. **Espectro + waterfall** (C5): dois canvases grandes (540x200 e 540x170, em escala 2x sao ~1080x400 e 1080x340 pixels f32), o waterfall faz 24 576 `fill_rect` por frame, 30 Hz, 1 instancia por analisador aberto.
2. **Osciloscopio / vectorscope / telas de historico rolante** (C6, C7): canvases de ~340x170 a 420x176 re-rasterizados a 30 Hz; historico de ate 6 s re-percorrido por frame; varias faces podem estar abertas.
3. **VU analogico completo por frame** (C1): face com gradiente, 6 circulos de brilho, 11 marcas com texto, arcos e agulha refeitos so para mover a agulha; 84x150 e 96x170 logicos; 1 por unidade de rack de compressao aberta.
4. **Faces com varias superficies live ao mesmo tempo** (ex.: `rack/dynstrip.rs:133` 182x170; `rack/springreverb.rs:160-163` 4 superficies; `rack/platereverb.rs:256-261` 6): soma de varios canvases por frame.
5. **Escadas de LED** (C2): barato por instancia, mas 35 chamadas em 30 arquivos e 2 a 3 por face.
6. **Strips SSL na pagina de mixagem** (A18-A20): ~25 knobs (contagem por `s_put*`: input 1, dynamics 7, filters 4, eq 10, sends 3, mais pan) x ~24 primitivas cada, 2 faders, 1 VU, por strip visivel (`fit` strips, `mixing.rs:2063`); tudo re-emitido por frame, com tesselacao de paths (arcos de 14 passos). Escala com numero de canais visiveis.
7. **Piano roll** (A11-A13): uma quad por linha de grade/tecla + uma por nota visivel + path de bend/MPE, a 30 Hz enquanto toca; escala com notas visiveis e zoom out.
8. **Timeline** (A1-A8): grade, itens, fades (path), curvas, clips; `render` ainda reconstroi `tracks`, `layout`, lista `paint` a cada frame (`composition.rs:600-690`); escala com faixas x itens.
9. **Tela de limitador/EQ/dinamica** `rack/juicy_limiter.rs:372`, `rack/eq.rs:173` (parte de C7, listada separada por ter varias camadas de curva e grade).
10. **Faders com medidor LMMS** (B9): rasteriza o fader inteiro a cada atualizacao do pico com linhas de 1 px e `transient`; poucos por painel.
11. **Zonas/waveform do sampler** (C9): `SURFACE_FADE` a 33 ms enquanto recente; waveform grande.
12. **Knobs de instrumento Baixo LM** (D2): cada valor distinto arrastado cria uma imagem com `Layer` shadeado (mascara, plastico, metal) sem quantizar; custo por imagem maior que um knob normal, mas so durante arrasto/automacao.
13. **Graficos Calf e medidores Calf** (C8): telas LCD e meters live por face; 1 face por unidade.
14. **Editor de automacao e step editor** (A15, A16): quads/paths por frame enquanto toca, so quando a tela esta aberta.
15. **Zyn face em `building`** (C13): reconstrucao da cena + `format!("{:?}")` por prim por frame, mesmo com cache de imagens; pior durante a animacao de construcao.

Fora do ranking por nao ter medicao: texto dos paineis (B12) e o shaping de texto gpui do transporte; nao ha como ordena-los pelo codigo.

## Itens que ja sao eficientes

- Knobs, botoes, LEDs, toggles, sliders pixmap, LCD e combos de painel: cacheados por estado (`panel.rs:2659-2970`); um knob girando custa no maximo uma raster por grau novo e depois so `paint_image`.
- Backdrops de face (`rackkit.rs:1670`): rasterizados uma vez por escala.
- Fundos PNG/SVG (`panel.rs:3360`), miniaturas (`thumbs.rs`), tiras de gradiente (`ui/gradient.rs:31`), figuras-fonte do Calf (`calf/draw.rs:27`).
- Forma de onda das faixas (`tiles.rs`): tiles por `(resource, level, tile, color)`, scroll so move, zoom entre niveis estica na GPU.
- Playhead da timeline e do piano roll: um quad de 1 px; medidor de header: 1 canvas pequeno; medidor CPU/OUT do transporte: 10 divs.
- Orcamento de memoria do cache de imagens (`image_cache.rs`) e `pace::again` (30 Hz, parado com janela oculta, `pace.rs:73-90`), que evitam trabalho sem motivo.

## Perguntas em aberto (nao respondidas so pelo codigo)

1. Qual o custo real (ms/frame) de cada item? Nada foi medido; o ranking e inferencia estrutural. Existe `crates/lm-gui/src/bench.rs` e `core.bench` (`workspace.rs:999-1003`) que poderiam medir, mas nao foram rodados.
2. Quantos paineis de plugin ficam abertos ao mesmo tempo em uso real? Cada um e uma view propria com sua cena; o ranking assume "alguns".
3. Em lm-gui, uma view filha (mixing, composition) e reconstruida a cada frame quando o workspace chama `pace::again`, ou so quando ela propria e notificada? Nao ha `.cached(` no codigo, o que sugere reconstrucao total, mas o comportamento exato do gpui foi inferido, nao testado.
4. Quantos pixels fisicos tem um canvas live em uso real (escala do monitor)? Depende de `window.scale_factor() * zoom` (`panel.rs:3301`).
5. O custo do upload ao atlas e do `drop_image` por frame para cada imagem transient e relevante frente a rasterizacao? Nao ha como saber sem medir.
6. O quanto da iluminacao dos knobs "fluted/knurled/bakelite" (B3/B4) pode ser separado da rotacao sem mudar o visual aprovado? Depende de decisao de arte.
7. A telemetria entrega frames novos a 30 Hz exatamente, ou ha frames repetidos entre pacotes (um display parado "acerta o cache", `image_cache.rs:105`)? Nao verificado fora de `pace.rs`.
8. Contagem exata de faces/paineis de plugin (`panels/` tem ~65 arquivos de painel e `panels/rack/` 90) que usam cada tipo de superficie live foi estimada por grep de `live(`; alguns usam wrappers (`reading(`, `slider_surface`) que o grep nao separa.
