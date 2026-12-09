# Frontais de rack dos efeitos

Cada efeito do programa aparece na cadeia de efeitos como um **aparelho de rack**: um frontal desenhado por código,
entre as orelhas do móvel. Este documento é o guia de quem desenha um frontal (pessoa ou agente).

- O pacote que desenha: `crates/lm-gui-plugins/src/rackkit.rs` (leia o cabeçalho e as assinaturas públicas).
- Os frontais: `crates/lm-gui-plugins/src/panels/rack/<plugin>.rs`, um arquivo por efeito.
- Os modelos, para ler antes de começar: `bassbooster.rs` (analógico, 1U), `delay.rs` (digital com display e
  medidor vivo, 1U), `compressor.rs` (híbrido, 2U, modo rápido com VU e botões), `stereoenhancer.rs` (meia largura).
- A bancada: `crates/lm-rack-face-dev` (um binário por frontal em obra).

## 1. O que é um frontal

Um `PanelSpec` do tamanho de um aparelho de rack: `rack_size(unidades, RackWidth::Quarter | Half | ThreeQuarter | Full)`.
O rack é uma grade de 4 colunas de 190 px: 1/4 = 190 px, 1/2 = 380 px, 3/4 = 570 px e largura cheia = 760 px; cada
unidade (1U) tem 70 px de altura. Cada aparelho mantém o tamanho do seu frontal; um aparelho novo e pequeno (um gate,
um utilitário) pode ser feito em 1/4. O rack enche as linhas da esquerda para a direita na ordem da cadeia, sem
buracos: um aparelho que não cabe no que sobra da linha começa a próxima (as colunas que sobram viram painéis em
branco), e a linha tem a altura do aparelho mais alto. Coordenadas em pixels lógicos, origem no canto
superior esquerdo, y para baixo. As orelhas e os parafusos de fixação são do móvel: o frontal ocupa o retângulo
inteiro, sem margem para eles.

O arquivo tem sempre:

- `pub const ID: &str` com o id do plugin;
- uma função `fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>)` que pinta a placa inteira e toda a serigrafia;
- `pub static FACE: LazyLock<PanelSpec>` com `background: None`, `labels: vec![]`, `file_drop: None`,
  `view_backgrounds: &[]`, e em `controls`, **nesta ordem**: o fundo (`kit::backdrop`), os displays
  (`kit::readout`, `kit::live`), depois os knobs e as chaves.

Tudo que se mexe é um controle sobre um **parâmetro do plugin** (a chave exata do esquema do plugin). Texto, escalas,
janelas, molduras, parafusos decorativos, logotipo: tudo desenhado no fundo.

## 2. Quanto do efeito vai no frontal

- **Efeito pequeno** (até uns 8 a 10 parâmetros): todos os controles no frontal.
- **Efeito grande** (muitos parâmetros, curvas desenhadas, gráficos): o frontal é o **modo rápido**: os controles
  mais usados e a visualização (medidores, um display com os valores principais). O painel completo continua
  existindo e abre pelo botão que o móvel põe na orelha; não é assunto do frontal.
- A altura segue o conteúdo: 1U para poucos knobs em linha; 2U quando há medidor de ponteiro, display grande ou duas
  fileiras; 3U só para instrumentos de medição com tela. Meia largura para utilitários de 1 a 4 controles.

## 3. Regras de desenho (o que faz parecer um aparelho de verdade)

1. **Um aparelho, uma época, um fabricante imaginário.** Decida antes: década, tipo (estúdio, broadcast, hi-fi,
   pedaleira de rack, instrumento de laboratório, digital dos anos 80/90, boutique moderno) e mantenha tudo coerente
   com isso: acabamento da placa, tipo de knob, tipo de chave, tipo de mostrador, tipografia.
2. **Nome e modelo inventados.** Nunca o nome, o logotipo ou o número de modelo de um fabricante real. Um nome curto
   de marca imaginária e um modelo (ex.: "LOW END / BASS BOOSTER MODEL 3-B", "DDL-500 DIGITAL DELAY LINE").
3. **Legendas em inglês, em maiúsculas**, como serigrafia real: nome de cada controle, unidades, números de escala
   nos extremos, nomes de grupos sobre uma linha fina. Tamanhos típicos (altura da maiúscula): marca 11 a 14 em
   `text_bold`; nomes de controle 4 a 5,5; números e notas 3,5 a 4,5. Nada menor que 3,5.
4. **Analógico, digital ou híbrido, de propósito:**
   - analógico: knobs com escala impressa, chaves de alavanca ou basculantes, lâmpada piloto, VU de ponteiro; sem
     números digitais;
   - digital: display (LCD verde ou azul, fluorescente, LED vermelho de sete segmentos) mostrando os valores,
     encoders lisos, botões que acendem, barras de LED;
   - híbrido: knobs analógicos com medição em LED, ou um pequeno display entre controles clássicos.
5. **Só mostre o que existe.** Um medidor só se o plugin publica quadro vivo (`display: Some(...)` no descritor e
   `fn display` no processador: leia para saber o que cada posição do quadro contém). Sem quadro vivo, use o que os
   parâmetros permitem: um display com os valores, um desenho que muda com o knob (como o leque do Stereo Enhancer),
   ou só a lâmpada piloto. Nada de medidor falso parado.
6. **Agrupe e alinhe.** Controles da mesma função juntos, sob um nome de grupo; centros numa mesma linha de base;
   distância mínima entre centros de knobs: diâmetro + 26. Deixe respiro nas bordas (16 px) e nunca encoste legenda
   em knob: a legenda fica acima (y do topo ≥ 3) ou abaixo do knob, fora da sua caixa e da sua escala.
7. **Hierarquia.** O controle principal pode ser maior (40 a 48); os secundários 26 a 34. Em 1U o knob máximo é ~34.
8. **Cor com contenção.** Uma cor de placa, uma cor de serigrafia com bom contraste, no máximo uma cor de destaque.
9. **Variedade entre aparelhos.** Não repita a combinação placa + knob + mostrador de um dos modelos nem de um
   frontal já feito (veja a pasta e a tabela da seção 6). Na vida real cada fabricante tem o seu jeito.
10. **Detalhes que vendem:** uma plaqueta gravada, um número de série, um friso, uma janela rebaixada para o
    display, grades de ventilação, parafusinhos de plaqueta com fendas em ângulos diferentes. Com parcimônia: dois
    ou três, não todos.

## 4. O pacote (`rackkit`, importado como `kit`)

Placa e serigrafia (no `draw_face`):

- `kit::plate(c, w, h, Plate { color, finish })` com `Finish::{Brushed, Anodized, Enamel, Hammertone, Wrinkle}`;
- `kit::text` / `kit::text_bold(c, x, y_do_topo, "TEXTO", altura, cor, Align::{Left, Center, Right})`;
  `kit::text_width(s, altura)`; só maiúsculas, dígitos e `- + = / < > % # & . , : ' ( ) °`;
- `kit::scale(c, centro, raio, marcas, comprimento, cor)` e `kit::scale_labels(c, centro, raio, &["0", "5", "10"],
  altura, cor)`: a escala em volta de um knob (o curso vai de -135° a +135°); raio = diâmetro/2 + 4 a 6;
- `kit::rule(c, a, b, largura, cor)`, `kit::round_rect`, `kit::gradient_rect`, `kit::window` (janela rebaixada),
  `kit::vent`, `kit::screw(c, x, y, raio, ângulo_da_fenda)`;
- luzes fixas: `kit::led(c, x, y, raio, cor, nível)`, `kit::jewel(...)`.

Controles (em `controls`, posicionados pelo **centro**):

- `kit::knob("param", x, y, RackKnob::new(KnobKind::…, diâmetro, cor_do_corpo, cor_da_marca), passo_da_roda,
  "Nome", "unidade")`; tipos: `Pointer`, `Fluted`, `Skirted`, `Capped`, `Encoder`, `Dial`. Para um parâmetro de
  escala logarítmica acrescente `.log()`; para um seletor de campo de escolha, `.choices(&[chaves])`. O passo da
  roda é na unidade do parâmetro: cerca de 1/100 da faixa (1.0 para graus, Hz ou ms largos; 0.01 a 0.05 para
  parâmetros de 0 a 1; 0.5 para dB);
- `kit::switch("param", x, y, SwitchKind::{Lever, Rocker, LitButton, Slide, LedButton}, cor, "Nome")` para
  parâmetro de dois estados (0/1, `Scale::Stepped`).

- `kit::slider("param", x, y, w, h, SliderCap::{Bar, Ridged}, cor, "Nome")`: um **fader vertical** de verdade (arrasta,
  a roda, MIDI e automação, como qualquer controle), em um parâmetro de faixa qualquer; `(x, y)` é o canto
  superior esquerdo da caixa, `w` 15 e `h` 94 num equalizador gráfico. A caixa é todo o alcance da capa (o centro da
  capa anda de 8 px abaixo do topo a 8 px acima da base); a ranhura e a capa são desenhadas pelo próprio fader, a
  escala (números e linhas) é do fundo. Um clique põe a capa ali, e numa faixa simétrica há um engate no meio. Para
  um fader que edita um parâmetro ou outro conforme uma chave (o canal esquerdo ou o direito), use
  `kit::slider_surface(...)` com o seu `draw` (que chama `kit::draw_slider`) e o seu `drag` (que usa
  `kit::slider_value_at` e devolve os parâmetros que mexe): veja `graphiceq.rs`, com 31 deles.

Notas de quem já fez:

- `(cx.param)("chave")` e `cx.unit("chave")` devolvem `f64`; o desenho usa `f32` (`as f32`).
- `.choices(&[...])` é só para campo de escolha (não parâmetro); num parâmetro comum ele tira o controle do ar.
- `kit::seg7`: cada dígito ocupa cerca de 0,74 × a altura; cinco dígitos de 26 px são 96 px de largura.
- Em meia largura sobram uns 348 px úteis: marca + quatro knobs pequenos já é o limite.
- Em 1U cabe uma linha de legenda sob o knob (uma segunda só com knob de 26 e muito cuidado).
- Marcas já usadas (não repita): LOW END, DDL, WIDE, SOLARIS, KESTREL, NEXAR, HALDEN, VOSS, TAPLINE, AUREON,
  TELEMARK, KORTEX, DUNMORE, CALDER, QUELLIN, VANTEL, PYRAL, CORVANE, ORVELL, CALDWYN, BRANT, TARNOW.
- Um mostrador que lê **campo** (escolha, lista) em vez de parâmetro: `(cx.field)("chave")` dá o valor, e para
  redesenhar quando o campo muda é preciso preencher `field_reads` da superfície (veja `reading()` em
  `dualfilter.rs`). A bancada entrega campos vazios: o desenho precisa de um padrão para esse caso.
- O quadro vivo de cada plugin tem o seu formato (leia o `fn display`): picos lineares, níveis em dBFS ou séries
  longas com cabeçalho. O quadro inventado da bancada tem 12 valores de 0,2 a 0,6: uma tela que espera uma série
  longa aparece vazia no `-work.png`, e isso é esperado.
- `kit::vu` tem a escala de um VU: 0 VU fica a 71 % do curso; converta o seu nível para essa posição.
- Todos os 24 efeitos da tabela abaixo já têm frontal.

Mostradores (superfícies; canto superior esquerdo em x, y; a função recebe `cx.w`, `cx.h`):

- `kit::readout("id", x, y, w, h, &["params", "lidos"], draw)`: redesenha quando um parâmetro lido muda; dentro,
  `(cx.param)("chave")` dá o valor e `cx.unit("chave")` a posição de 0 a 1 no curso;
- `kit::live("id", x, y, w, h, &[], draw)`: redesenha a cada quadro; `cx.frame` é o quadro vivo do plugin,
  `cx.live(i, padrão)` um valor dele, `kit::held(cx, i, queda)` o valor com retenção, `cx.history` o passado;
- dentro deles: `kit::glass` + `kit::lcd_text` + `kit::seg7` + `kit::number` (displays; `Glass::{LcdGreen, LcdBlue,
  Vfd, LedRed, Amber}`), `kit::led_bar`, `kit::vu` (com `analogwidgets::vu_ballistics` para o movimento),
  `kit::meter_level(pico, faixa_dB)`, e o `Canvas` direto (`line`, `arc`, `fill_circle`, `fill_polygon`,
  `fill_rect`) para um desenho próprio.

Se faltar no pacote algo que o seu aparelho precisa (um tipo de knob, de chave, de mostrador), **não mexa no
`rackkit.rs`**: desenhe no seu próprio arquivo com o `Canvas` e descreva no relatório o que faltou.

## 5. Como trabalhar

1. Leia este guia, o cabeçalho e as assinaturas de `rackkit.rs`, e os quatro modelos.
2. Leia o plugin: `crates/lm-plugins-effects/src/<arquivo>.rs` (parâmetros, faixas, padrões, unidades, `Scale`,
   campos de escolha, quadro vivo) e, se existir, o painel atual em `crates/lm-gui-plugins/src/panels/` para saber
   o que cada controle faz.
3. Crie o seu arquivo `crates/lm-gui-plugins/src/panels/rack/<plugin>.rs` e a sua bancada
   `crates/lm-rack-face-dev/src/bin/<plugin>.rs` com uma linha:
   `lm_rack_face_dev::face_bench!("<plugin>", "../../../lm-gui-plugins/src/panels/rack/<plugin>.rs");`
4. Rode a bancada, sempre com o diretório de build compartilhado:
   `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl LM_RACK_FACES=<pasta de imagens> cargo run -q -p
   lm-rack-face-dev --bin <plugin>`. Ela lista os parâmetros do plugin, confere o frontal (tamanho, fundo,
   controles dentro da placa, parâmetros existentes, controles sobrepostos) e grava `<plugin>.png` (em repouso) e
   `<plugin>-work.png` (em uso), no dobro do tamanho.
5. **Abra as duas imagens e olhe** (ferramenta de leitura de arquivo). Critique como um designer de produto:
   legendas sobrepostas ou cortadas, texto encostado em knob, escalas tortas, grupos desalinhados, contraste fraco,
   espaço morto, cara de desenho em vez de aparelho. Corrija e rode de novo. No mínimo três rodadas.
6. Não registre o frontal em `panels/rack/mod.rs` nem edite nenhum outro arquivo: só os seus dois. Não faça commit.
7. Relatório final: o conceito do aparelho (época, tipo, marca e modelo inventados), o que foi para o frontal e o que
   ficou para o painel completo, os caminhos das duas imagens, e o que faltou no pacote, se faltou.

## 6. O caráter de cada aparelho

Para a coleção ficar variada como um rack de verdade, cada efeito já tem um caráter definido. Dentro dele, a
criatividade é livre.

| Plugin | Formato | Caráter |
|---|---|---|
| `flanger` (feito) | 1U | Efeito de rack anos 70: alumínio escovado, knobs com saia pretos, basculante, lâmpada âmbar ("SOLARIS FL-7") |
| `bassbooster` (modelo) | 1U | Broadcast anos 50: esmalte creme, knobs ponteiro, lâmpada piloto |
| `delay` (modelo) | 1U | Digital anos 80: preto anodizado, display fluorescente, encoders, barras de LED |
| `compressor` (modelo) | 2U, rápido | Estúdio anos 70: martelado azul-cinza, VU, botões que acendem |
| `stereoenhancer` (modelo) | 1U meia | Utilitário: esmalte vinho, um knob de alumínio |
| `deesser` | 1U | Dinâmica de estúdio anos 80: marrom anodizado, serigrafia dourada, LEDs vermelhos de redução, botões que acendem ("SIBILEX S-3") |
| `amplifier` | 1U meia | Amplificador de linha militar anos 60: cinza enrugado, knobs dial, plaqueta gravada |
| `bitcrush` | 1U | Sampler/lo-fi anos 80: bege de computador, dígitos LED vermelhos, botões que acendem |
| `crossovereq` | 1U | Crossover de PA anos 80: preto, knobs com capa colorida por banda, LEDs por banda |
| `dispersion` | 1U | Boutique moderno: anodizado roxo, knobs com saia, um LED, tipografia grande |
| `dualfilter` | 2U | Módulo de sintetizador anos 70: preto com serigrafia branca, knobs com capa colorida, basculantes |
| `dynamicsprocessor` | 2U, rápido | Processador digital anos 90: grafite, LCD verde com a curva, encoders |
| `eq` | 2U, rápido | Equalizador paramétrico digital: LCD azul com a resposta, encoders, botões por banda |
| `frequencyshifter` | 2U | Instrumento híbrido: azul-marinho, knobs de alumínio, display fluorescente em Hz |
| `granularpitchshifter` | 2U | Harmonizador digital anos 90: cinza claro, LCD azul, encoders, botões com LED |
| `lomm` | 2U, rápido | Compressor multibanda de masterização: preto, três medidores de LED por banda, poucos knobs |
| `multitapecho` | 1U | Eco digital multitap: champanhe escovado, display âmbar, encoders |
| `oscilloscope` | 3U, rápido | Osciloscópio de bancada: cinza enrugado, tela de fósforo verde, knobs dial |
| `reverbsc` | 1U | Reverb digital anos 80: dourado escovado, dígitos LED vermelhos, knobs com capa |
| `slewdistortion` | 2U, rápido | Distorção boutique: esmalte laranja, knobs ponteiro, lâmpada piloto grande |
| `spectrumanalyzer` | 3U, rápido | Analisador de espectro de laboratório: bege, tela âmbar, botões quadrados |
| `stereomatrix` | 1U meia | Matriz de broadcast: martelado verde, quatro knobs pequenos, legenda L/R |
| `vectorscope` | 2U, rápido | Monitor de fase de estúdio de TV: preto, tela verde redonda, pouca coisa mais |
| `waveshaper` | 1U | Saturador híbrido: esmalte amarelo, telinha âmbar com a curva, knobs com saia |
| `graphiceq` | 2U | Equalizador gráfico de 31 bandas do fim dos anos 70: prata anodizado, campo preto com 31 faders de verdade, knobs ribbed, botões que acendem, escada de LED de nível ocupando a esquerda ("TARNOW GQ-31") |
| `ampandir` | 2U, rápido | Pré de guitarra de rack: preto enrugado, knobs ponteiro creme, lâmpada piloto vermelha |
