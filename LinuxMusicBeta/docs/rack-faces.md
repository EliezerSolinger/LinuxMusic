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

- `kit::plate(c, w, h, Plate { color, finish })` com `Finish::{Brushed, Anodized, Enamel, Hammertone, Wrinkle, Tolex, WoodCheeks, DiamondPlate}`;
- `kit::text` / `kit::text_bold(c, x, y_do_topo, "TEXTO", altura, cor, Align::{Left, Center, Right})`;
  `kit::text_width(s, altura)`; só maiúsculas, dígitos e `- + = / < > % # & . , : ' ( ) °`;
- `kit::scale(c, centro, raio, marcas, comprimento, cor)` e `kit::scale_labels(c, centro, raio, &["0", "5", "10"],
  altura, cor)`: a escala em volta de um knob (o curso vai de -135° a +135°); raio = diâmetro/2 + 4 a 6;
- `kit::rule(c, a, b, largura, cor)`, `kit::round_rect`, `kit::gradient_rect`, `kit::window` (janela rebaixada),
  `kit::vent`, `kit::screw(c, x, y, raio, ângulo_da_fenda)`;
- luzes fixas: `kit::led(c, x, y, raio, cor, nível)`, `kit::jewel(...)`.

Controles (em `controls`, posicionados pelo **centro**):

- `kit::knob("param", x, y, RackKnob::new(KnobKind::…, diâmetro, cor_do_corpo, cor_da_marca), passo_da_roda,
  "Nome", "unidade")`; tipos: `Pointer`, `Fluted`, `Skirted`, `Capped`, `Encoder`, `Dial`, `Ribbed`, `ChickenHead` e os do repertório ampliado abaixo. Para um parâmetro de
  escala logarítmica acrescente `.log()`; para um seletor de campo de escolha, `.choices(&[chaves])`. O passo da
  roda é na unidade do parâmetro: cerca de 1/100 da faixa (1.0 para graus, Hz ou ms largos; 0.01 a 0.05 para
  parâmetros de 0 a 1; 0.5 para dB);
- `kit::switch("param", x, y, SwitchKind::{Lever, Rocker, LitButton, Slide, LedButton, BatToggle, SquareButton, Selector}, cor, "Nome")` para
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

### Repertório ampliado (época e tipo de aparelho)

Tudo abaixo é desenhado por código em `rackkit_extra.rs` e usado exatamente como o resto do pacote. Ver o conjunto:
`CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl LM_RACK_FACES=<pasta> cargo test -p lm-gui-plugins --lib
catalogue` grava `catalogue-{knobs,faders,switches,plates}-{0.7x,2x}.png` e `catalogue-{0.7x,2x}.png` (as quatro
páginas juntas; `rackkit_catalogue.rs`). Escolha pela época do aparelho (regra 1); não misture eras.

**Knobs** (`KnobKind`, sempre por `kit::knob` com `RackKnob::new(tipo, diâmetro, cor_do_corpo, cor_da_marca)`):

| Tipo | Evoca | Corpo / marca | Diâmetro |
|---|---|---|---|
| `Bakelite` | anos 60: baquelite, saia impressa 0 a 10 (fixa), calota que gira, miolo de latão ou alumínio | baquelite / miolo e ponteiro | 34 a 48 (números a partir de 34) |
| `ConsoleCap` | anos 70, mesa britânica: saia cinza serrilhada e capa colorida plana com linha branca | cor da capa / linha | 34 a 48 |
| `Knurled` | anos 70, hi-fi japonês: alumínio prata torneado, cilindro serrilhado, topo escovado, linha preta | alumínio / linha | 28 a 44 |
| `SoftTouch` | anos 80: borracha fosca (soft-touch), sem brilho, ponto claro | borracha / ponto | 26 a 44 |
| `RackCap` | anos 80/90, rack digital: capa plástica cinza com linha fina sobre colar com anel pressionado (encoder sem fim) | capa / linha | 24 a 36 |
| `TubeSkirt` | anos 50/60, aparelho a válvula: knob preto sobre saia que vira ponteiro branco pintado | preto / branco do ponteiro | 34 a 48 |
| `Jog` | anos 90, digital: roda grande translúcida fumê com covinhas e marca acesa | fumê / luz da marca | 44 a 60 |
| `Collet` | anos 70, estúdio: colar de metal sob capa colorida com fenda de chave | cor da capa / marca do colar | 18 a 30 |
| `Stepped` | chave rotativa: alça com ressalto e as posições impressas em volta (`RackKnob::new(...).steps(n)`, 2 a 16; as marcas ficam nos 5 px em volta) | alça / cor das marcas impressas | 26 a 40 |

Para um `Stepped` use um parâmetro em passos (`Scale::Stepped`) ou `.choices(...)` com `n` posições, e `steps(n)` igual.

**Faders** (`kit::slider_styled("param", x, y, w, h, SliderCap::…, SliderSlot::…, cor, "Nome")`; `kit::slider` segue
igual: ranhura simples):

| Capa (`SliderCap`) | Evoca | `cor` é | Alcance da capa |
|---|---|---|---|
| `Bar`, `Ridged` | (já existiam) equalizador gráfico / mixer | a capa | 8 px de cada ponta |
| `Console` | anos 70, mesa britânica de curso longo: capa escura com frisos e inserto colorido | o inserto | 13 px |
| `FlatAlu` | anos 80: capa plana de alumínio escovado com linha preta | o alumínio | 9 px |
| `Tall` | anos 90: capa alta cinza, afilada, com sulcos e linha branca | o cinza | 15 px |
| `Mini` | equalizador gráfico: capa preta miniatura com linha branca | o corpo | 6 px |

| Ranhura (`SliderSlot`) | Evoca | Largura mínima da caixa |
|---|---|---|
| `Plain` | ranhura preta fina (padrão) | capa |
| `Scaled` | ranhura preta com escala impressa nos dois lados (mesa) | 30 |
| `Recessed` | ranhura numa placa rebaixada com borda iluminada (rack) | 20 |
| `Lit` | faixa de LED acesa do início do curso até a capa (digital anos 90; a cor da luz é a `cor`, branco quente se escura) | capa |

Horizontais: `kit::hslider("param", x, y, w, h, HSliderCap::{Crossfader, Pan}, SliderSlot::…, cor, "Nome")`, mesmo
comportamento (arrasta, roda, MIDI, automação, engate no meio em faixa simétrica); `w` 100 a 130 e `h` 22 para um
crossfader, 100 e 22 para um pan. A caixa é todo o alcance (a capa anda de metade da sua largura da ponta).
Escala de uma capa: `cap.pad()`; para um fader próprio com `slider_surface` use `slider_value_padded(cx, key, y,
cap.pad())` e `draw_slider_styled`.

**Chaves** (`kit::switch`, parâmetro 0/1): `SwitchKind::BatToggle` (anos 60, alavanca chata de chrome com ponta
colorida; clicar em cima liga), `SwitchKind::SquareButton` (anos 80, botão com capa quadrada colorida que acende e
afunda), `SwitchKind::Selector` (seletor rotativo preto entre duas posições gravadas, `0` e `1`; para mais posições use
um knob `Stepped`).

**Lâmpadas e mostradores** (funções de desenho, no fundo ou num `readout`/`live`):

| Função | Evoca |
|---|---|
| `kit::neon(c, x, y, r, nível)` | lâmpada piloto neon laranja com eletrodos, em moldura cromada (rede elétrica, anos 50 a 70) |
| `kit::panel_lamp(c, x, y, r, cor, nível)` | lâmpada de painel vermelha/verde com porca serrilhada e gaxeta (anos 70 a 80), lente com degraus |
| `kit::needle_meter(c, x, y, r, deflexão, papel, legenda, lâmpada)` | medidor de ponteiro redondo pequeno (r de 14 em diante; os números 0/5/10 a partir de 22) |
| `kit::peak_pair(c, x, y, r, sinal, pico)` | par de LEDs sinal (verde) e pico (vermelho) |
| `kit::nixie(c, x, y, altura, "1250.7")` | tubos nixie (digitais dos anos 60/70): dígito de fio laranja, malha e pilha apagada |
| `kit::dot_matrix(c, x, y, "TEXTO", ponto, Glass)` | LCD de matriz de pontos 5x7 (anos 90), sobre um `kit::glass`; cada caractere ocupa 6 pontos de largura e 7 de altura |

**Placas**: `Finish::DiamondPlate` (chapa xadrez de alumínio, de piso de ônibus e caixa de estrada: losangos em relevo
em fileiras alternadas, escovado claro entre eles, luz no canto superior esquerdo; é uma textura agitada: ponha a
serigrafia em painéis serigrafados ou plaquetas rebitadas por cima, com `kit::round_rect`/`kit::screw`, para ficar
legível); `Finish::Tolex` (vinil granulado, a cor da placa é o tom; prata-acinzentado para aparelho tipo amplificador)
e `Finish::WoodCheeks` (cor da placa entre duas laterais de nogueira de `kit::WOOD_CHEEK` = 16 px, anos 70 de
sintetizador: deixe os controles longe delas); helpers `kit::tolex`, `kit::tolex_strip` (faixa com vivo e costura),
`kit::wood_cheeks(c, w, h, largura, cor)` (outra madeira) e `kit::stripe(c, x, y, w, h, cor, filetes)` (faixa de
serigrafia com filetes finos em cima e embaixo).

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

### Pedais (formato de pedal)

Um pedal de efeito (stompbox) é um aparelho de **1/4 de largura e 4U de altura** (190 x 280 px, `kit::PEDAL_SIZE`):
um suporte de pedalboard montado no rack, com o pedal em cima. Quatro unidades porque a caixa maior (a 125B) tem 192
px e, com os trilhos, a sombra e o espaço dos cabos, 3U (210 px) ficaria apertado. Tudo está em `rackkit_pedal.rs`
(`kit::Pedal`, `kit::PedalKind`, `kit::PedalFinish`, `kit::PedalKnob`, `kit::PedalSwitch`); a página `pedals` do
catálogo mostra todos os tipos e acabamentos, em duas fileiras (vizinhos formam uma cadeia).

- **O suporte**: trilhos em cima e embaixo (alumínio anodizado escuro, com os parafusos do rack), entre eles uma
  superfície preta de pedalboard em tubos, a sombra suave do pedal. A entrada fica à **direita** e a saída à
  **esquerda** (como nos pedais de verdade); cada lado tem um plugue com o seu pedaço de cabo, na mesma altura
  (`kit::PEDAL_JACK_Y`) em todos os pedais: dois pedais lado a lado na fileira ficam ligados pelo cabo.
- **Caixas** (`PedalKind`): `Small` 94x170 (1590B), `Standard` 104x192 (125B), `Compact` 100x176 (a forma moldada com a
  placa inclinada e o pad de borracha na metade de baixo, que é o pedal; até 3 knobs), `Mini` 76x156 (caixa pequena e
  fina), `Wide` 130x150 (a caixa larga de fuzz).
- **Acabamentos** (`PedalFinish`): `Powder(cor)` pintura em pó lisa, `Hammertone(cor)`, `Sparkle(cor)` (flocos de
  metal) e `Brushed` (alumínio nu escovado).
- **Peças**: pedal de pé 3PDT (arruela, porca, capa cromada), LED de estado em engaste cromado (`.led(cor)`), jack de
  alimentação DC na borda de cima, legendas "IN" e "OUT", mini chaves (`SwitchKind::MiniToggle`), e os knobs de pedal
  (`KnobKind::Davies` preto com saia e linha branca, `KnobKind::SilverRing` preto com anel de prata girado e `KnobKind::WhiteLine`
  preto serrilhado com linha branca; os knobs do resto do pacote servem também, `Knurled`, `Skirted`...).
- **Como fazer o frontal de um pedal**: declare um `const PEDAL: Pedal` (tipo, acabamento, nome grande; `.sub("...")`,
  `.ink(cor)`, `.led(cor)`, `.knobs(tipo_do_knob, corpo, marca, &[PedalKnob::new("param", "Nome", passo)])`,
  `.switches(&[PedalSwitch { param, name }])`), um `draw_face` que chama `PEDAL.draw(c)` e
  `PEDAL.panel(ID, draw_face)` como `FACE` (devolve o `PanelSpec` de 1/4 x 4U com o fundo e os controles já
  posicionados; `PEDAL.layout()` dá a posição de cada peça se for preciso desenhar algo mais). Os knobs são
  distribuídos sozinhos (1 ao centro, 2 em linha, 3 em triângulo, 4 em 2x2, 5 e 6 em duas fileiras; na caixa `Wide`
  em fila); a legenda de cada um vai acima dele, as mini chaves (até 2) ficam ao lado do pedal de pé.
  Veja `panels/rack/ts9pedal.rs`. Nome do pedal: inventado, nunca o de um fabricante.
- **O pedal de pé é o bypass**: como o POWER do rack, o centro do pedal de pé é `PEDAL.power()` e o plugin o entrega em
  `rack_power` (`lib.rs`: `"gx-ts9sim" => Some(panels::rack::ts9pedal::power())`); o rack põe o seu botão de bypass
  sobre a **área de clique** do pedal de pé (`PEDAL.power_area()` -> `rack_power_area`: centro e tamanho; no rack e na
  janela de zoom) e a unidade bypassada aparece escurecida. A área é 28 x 40 px em volta da chave 3PDT; na forma `Compact`
  é a placa inteira (o pedal se pisa em qualquer ponto dela).
- **O estado do bypass chega ao desenho**: `SurfaceCx::bypass` (preenchido pelo painel a partir do `bypass` do nó, e o
  desenho refaz quando ele muda). O LED do pedal acende com a unidade funcionando e apaga bypassada
  (`PEDAL.draw_state(c, !cx.bypass)`). Outros frontais podem usá-lo, p.ex. uma lâmpada POWER (la2a, maletomp e os
  Calf com `power`); por enquanto só o pedal usa.
- Um plugin com frontal de pedal (`kit::PEDAL_SIZE`) é a unidade no rack mesmo que tenha um painel do tamanho de um
  aparelho (`rack_pedal` em `lib.rs`); o painel completo abre pela orelha, como nos outros frontais.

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
