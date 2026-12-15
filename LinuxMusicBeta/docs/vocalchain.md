# Vocalchain ("Cantora"): cadeia de voz tudo-em-um, estágio 0

Nome de trabalho `vocalchain` (nome de exibição provisório "Cantora"; o usuário ainda não confirmou). Pesquisa e motivação:
`docs/arturia-mix-vocals-pesquisa.md`. Desenho, nomes, controles e presets são nossos; replicamos a FUNÇÃO (cadeia fixa de sete
estágios com macros), não a aparência nem os nomes de ninguém.

Código: `crates/lm-plugins-effects/src/vocalchain.rs`. Testes: `crates/lm-plugins-effects/tests/vocalchain.rs`. Presets de fábrica
(JSON, só JSON): `crates/lm-plugins-effects/presets/vocalchain/*.json` (8). Defaults congelados:
`tests/data/vocalchain/defaults.json`. Sem rosto ainda: o editor genérico serve (rosto é o estágio 3).

## Estrutura

Um plugin, um processador. Entrada mono (a média dos dois lados; um canal mono entra nos dois lados), saída estéreo. Ordem:

`INPUT -> PITCH (vazio) -> DYNAMICS -> TONE -> POLISH -> FX -> SPACE -> OUTPUT`

Cada módulo tem um interruptor (`inOn`, `dynOn`, `toneOn`, `polishOn`, `fxOn`, `spaceOn`); ligar/desligar faz fade de 10 ms por amostra
(sem clique) e um módulo desligado é pulado (o SPACE e o dobrador do FX esquecem a cauda ao terminar o fade). Todos os parâmetros
contínuos deslizam (os 20 ms do `Knobs`); ganhos e fades andam amostra a amostra, então a saída é idêntica para qualquer tamanho de
bloco do host (teste `modules_do_not_depend_on_the_block_size` e o `block_sizes` do contrato). Latência: **4 amostras** (a
ida e volta do saturador 2x sobreamostrado; o lado seco do FX é atrasado igual; medido por teste). Custo: ver abaixo.

## Módulos, controles e faixas

Percentuais são 0 a 100 (os bipolares, -100 a 100). Nomes das chaves entre crases.

| Módulo | Controle (chave) | Faixa (padrão) | Motor existente |
|---|---|---|---|
| INPUT | `inGain` ganho de entrada | -24 a 24 dB (0) | ganho |
| | `hpfOn`, `hpf` passa-altas | 20 a 400 Hz log (80), 12 dB/oit | `lm_dsp::rbj::StereoBiquad` (biquad cookbook) |
| | `denoise` limpeza | 0 a 100 % (0): faixa de 0 a 20 dB | `lm_dsp::dynamics::ChannelGate` (modo expansor 2:1) |
| | `denoiseThreshold` | -70 a -20 dBFS (-50) | idem |
| PITCH | (nenhum) | slot vazio e desviado | ESTÁGIO 2 |
| DYNAMICS | `compress` força (um botão) | 0 a 100 % (35) | `lm_dsp::compressor::CompressorPlugin` |
| | campo `character` | natural, aggressive, hard | três tabelas de razão máxima/ataque/release/joelho/RMS/pico |
| | `makeUp` | -6 a 6 dB (0), somado ao make-up automático | idem |
| | `deEss` sibilância | 0 a 100 % (30) | de-esser próprio (ver abaixo) |
| | `deEssFreq` | 2 a 8 kHz log (4000) | idem |
| | campo `voice` | female (frequência x1), male (x0,75) | idem |
| TONE | `focus` presença | -100 a 100 % (0) = +-6 dB | bandas cookbook (as mesmas formas de `lm_dsp::eq`) |
| | `body` corpo | -100 a 100 % (0) = +-4 a 6 dB | idem |
| | `air` ar | -100 a 100 % (0) = +-5 a 8 dB | idem |
| | campo `profile` | vintage, classic, modern | três conjuntos fixos de curvas num só motor |
| POLISH | `bright` brilho (excitador paralelo) | 0 a 100 % (20) | curva de válvula `lm_dsp::character::Colour::Tube` |
| | `brightFreq` | 2 a 12 kHz log (5000) | idem |
| FX | `drive` saturação | 0 a 100 % (30) | `lm_dsp::character::Stage` (2x) |
| | campo `driveKind` | tube, transformer, tape, diode | cores do `Stage` |
| | `double` dobrador | 0 a 100 % (25) | duas cópias detunadas com linha fracionária própria |
| SPACE | `delayMix`, `delayTime`, `delayFeedback`, `delayWidth` | 0 a 100 % (0), 2 a 2000 ms log (250), 0 a 95 % (30), 0 a 100 % (30) | `lm_dsp::modulation_effects::MonoDelay` por lado |
| | `delayHpf`, `delayLpf` (retorno) | 20 a 2000 Hz (200), 1 a 20 kHz (6000) | biquads |
| | `delayToReverb` envio do eco ao reverb | 0 a 100 % (0) | soma na entrada do reverb |
| | `reverbMix`, `reverbDecay`, `reverbPredelay` | 0 a 100 % (15), 0 a 100 % (50), 0 a 200 ms (20) | `lm_dsp::reverb_sc::ReverbSc` (decay = realimentação 0,70 a 0,985) |
| | `reverbHpf`, `reverbLpf` (retorno) | 20 a 1000 Hz (150), 1 a 20 kHz (8000) | biquads |
| | `duck`, `duckRelease` | 0 a 100 % (40), 25 a 2000 ms log (300) | seguidor de envelope sobre a voz seca, ganho no retorno do reverb (até 18 dB) |
| OUTPUT | `output` | -24 a 24 dB (0) | ganho |

Como cada macro age:
- COMPRESS: limiar `-8 - 30 c` dBFS, razão `1 + (rmax - 1) c`, make-up automático = 0,8 x a redução que o compressor faz num sinal
  de -14 dBFS; `c = 0` é transparente. Caráter: natural (razão até 3, ataque 12 ms), aggressive (até 6, 4 ms), hard (até 12, 0,8 ms, detector de pico).
- De-esser: divisão Linkwitz-Riley na frequência; a banda acima ganha redução pelo quanto seu nível passa de `-18 - 24 a` dBFS, no máximo `18 a` dB.
- TONE: FOCUS/BODY/AIR são pico/pico/shelf alto nas frequências e larguras do perfil. Vintage: corpo 200 Hz, foco 2,8 kHz, ar shelf 8 kHz, +1,2 dB de peso em 100 Hz, topo rolado em 16 kHz.
  Classic: 250 Hz, 3,5 kHz, 10 kHz. Modern: 160 Hz, 4,5 kHz, 14 kHz (+8 dB máx.), corte de -1,5 dB em 400 Hz.

## O que NÃO foi reaproveitado dos motores prontos, e por quê

Os efeitos `deesser`, `exciter`, `platereverb`, `doubler`, `valvewarmth` são `Effect`s com a struct privada ao seu arquivo e com
a "caixa" embutida (chiado de fundo, latência própria): usá-los como bloco exigiria tornar públicos pedaços de arquivos de outros
agentes e traria chiado/latência indesejados numa cadeia de voz. No estágio 0 o de-esser e o excitador são pequenos blocos próprios
(Butterworth/LR4 + curva de válvula), e o reverb é o `ReverbSc` (em vez do plate). Estágio 1: decidir se extraímos o núcleo desses
efeitos para `lm-dsp` e trocamos (plate/spring/room como campo `reverbKind`).

## Medido (testes)

Cada módulo tem teste de comportamento: COMPRESS estreita a diferença entre fraco e forte (e os três caráteres se ordenam); o
de-esser corta 6 kHz em mais de 6 dB e não toca 500 Hz (e `male` age mais baixo); AIR sobe 12 kHz em mais de 4 dB (e negativo
baixa); BODY/FOCUS agem onde o perfil diz; os perfis diferem; BRIGHT sobe 8 kHz em mais de 3 dB sem tocar 300 Hz; DRIVE gera
harmônicos nas quatro cores; DOUBLE abre os dois lados; o eco volta no tempo pedido (+-3 amostras), com a realimentação certa;
a cauda do reverb cresce com DECAY (mais de 10 dB em 1 s); o predelay desloca o início; o ducker abaixa o retorno; DENOISE baixa um
chão de ruído em mais de 8 dB; OUTPUT é exato (+-0,02 dB); interruptores não geram degrau.
Custo (cadeia inteira ligada, estéreo, 48 kHz, release): cerca de 1,5 a 2,6 % de um núcleo (alvo < 5 %; o teste `cost` imprime).

## O que falta (estágios 1 a 3)

Estágio 1 (macros e calibração): **AUTO SET** (calibrar `inGain` a partir de uma medição longa de nível com `lm_dsp::loudness`: hoje
só há o ganho manual, `TODO(stage 1)` no código); macro de COMPRESS com escala de ataque/release (hoje fixos por caráter); ouvir o
removido (delta) do de-esser e do denoise; eco com ping-pong e sincronia de tempo (hoje: largura = o lado direito um pouco mais longo,
tempo em ms); tipo de reverb; "quantidade geral" que escala os macros; A/B e desfazer ficam com o host.
Estágio 2 (DSP novo): **PITCH** inteiro (detector de afinação, quantizador de escala, Learn, transposição e formantes, modo ao vivo;
o slot existe, desviado e sem parâmetros, `TODO(stage 2)`); **SMOOTH** do POLISH (EQ dinâmico supressor de ressonâncias, até 4 curvas);
denoise espectral/multibanda (hoje é um expansor de banda larga com limiar manual); Unison/Phone/Melt do FX.
Estágio 3: rosto, visualizador contextual (espectro, GR, teclado de afinação), navegador de presets, e medidores (o plugin ainda não
declara `display`: os valores de GR já existem na struct, `DeEss::gr`, `Space::duck_gr`).
Presets: 8 de fábrica nossos (`fala-limpa`, `pop-brilhante-feminina`, `grave-quente`, `rap-seco`, `locucao-radio`, `intimista`,
`refrao-aberto`, `suja-e-forte`); ajustados por conta própria e por medida, ainda sem ouvido: revisar de ouvido quando houver voz real.
