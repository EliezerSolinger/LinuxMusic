# Os aparelhos analógicos clássicos

Decisões do usuário de 08/12, em quatro rodadas de perguntas:

- **Os aparelhos:** compressores LA-2A, 1176LN, Distressor (EL8-X) e Fairchild 670; os dbx 160A/160X, 166XL/xs,
  266XL/xs e 231/1231; a Pultec EQP-1A, MEQ-5, EQH-2 e HLF-3C; os ecos e reverbs RE-201 Space Echo, EMT 140, mola e
  Memory Man.
- **Modelagem:** o circuito componente por componente, como a mesa SSL 4000 G (calibração em dBu, 0 VU = +4 dBu =
  -18 dBFS, ruído próprio), e um **modo econômico** comportamental. A chave é por instância e vale sempre, ao vivo e
  no export.
- **Nomes e painéis:** os nomes originais dos aparelhos e réplicas fiéis dos painéis, desenhados em vetor.
- **Referência do A/B:** a simulação no ngspice dos esquemas publicados, mais as especificações dos manuais.
- **Onde ficam:** cada aparelho é um plugin do crate `lm-plugins-analog`, usável em qualquer insert. Os compressores
  simplificados da faixa de canal da mesa passam a usar o mesmo motor de circuito.
- **Variação entre unidades:** tolerâncias sorteadas uma vez por instância e guardadas no projeto, com uma chave
  "unidade de referência".
- **Material de estudo:** fotos, manuais e esquemas baixados para uma pasta fora do repositório; nada disso vai no
  programa.

## Lista de tarefas

Cada aparelho fica pronto de ponta a ponta (circuito, modo econômico, A/B contra o ngspice, plugin, painel) antes do
próximo.

- [x] Motor de circuito (`lm-dsp/src/circuit`): netlist em subconjunto do SPICE, método DK com Newton só nas portas
      não lineares (triodos de Koren com corrente de grade, pentodos, diodos, núcleos saturando, resistores variáveis),
      ponto de operação DC; A/B contra o ngspice em `lm-dsp/tests/spice_ab.rs` (-91 a -140 dB nos circuitos
      pequenos, -77 a -85 dB no LA-2A, o piso dos dois simuladores num circuito grande)
- [x] Tolerâncias por unidade (`Netlist::toleranced`, `T4Params::unit`), sorteadas uma vez por instância e guardadas
      no projeto (`FieldSpec::drawn`, sorteio no `Edit::insert` do lm-doc); modo econômico genérico
      (`Circuit::linearize`); netlists juntáveis (`suffixed`, `join`) para as versões estéreo; o crate
      `lm-plugins-analog`; o estilo de botão `KnobStyle::Analog` e os desenhos vivos em `lm-gui-plugins/src/analogwidgets.rs`;
      painéis de rack pelo tamanho (`rack_size`, combinado com a sessão da mesa, que desenha o móvel)
- [x] Ruído próprio (09/12 e 10/12): `analog::noise` (fonte branca semeada, a mesma em toda renderização, própria de
      cada unidade; `white_sigma` dá a mesma densidade em qualquer taxa), no nível que o manual de cada aparelho dá,
      medido contra ele (`lm-dsp/tests/noise_floors.rs`): LA-2A -65 dBu (75 dB abaixo de +10 dBm); 1176 -77 dBu (S/N
      acima de 81 dB no limiar, 30 Hz a 18 kHz: um limite, tomado no nível de operação de +4 dBu); 670 -66 dBu (70 dB
      abaixo de +4 dBm); 160X -89 dBu (ruído equivalente de entrada, 20 Hz a 20 kHz); 166XL e 266XL -93 dBu (22 kHz).
      Sem ruído (sem especificação): os Pultec (a válvula do amplificador do EQP-1A e do MEQ-5 não tem número), os
      ecos e reverbs (o ruído deles é parte do som: o RE-201 e a fita, por exemplo)
- [x] Sobrecarga e distorção em nível alto (10/12): medidas contra os circuitos (que têm os núcleos dos transformadores
      saturáveis, o canal do FET e o estágio de saída) e levadas às equações. A histerese dos núcleos não aparece nas
      medidas: o 1176 distorce pelo FET (o sinal no dreno: sem compressão abaixo de ~30 mV, depois x/(1+p) com p da
      parte acima do joelho, medido com a fase do T1 tirada: `urei1176_fit.rs` `DRAIN_CURVE`; THD 0,17 / 1,2 / 2,6 %
      a -15 / -10 / -5 dBu contra 0,20 / 1,3 / 2,5 %; o limite da saída calibrado junto, 29 V ordem 4,6) e o LA-2A
      pelo estágio de saída (limite de 12,9 V, ordem 10: 8,4 % de THD a 2 V de entrada contra 7,1 %, 30 % contra 26 %
      bem acima; antes as equações não limitavam nada e chegavam a 61 V). Teste de cada um contra o circuito
- [x] Custo em tempo real (10/12, pelo plugin, estéreo, 48 kHz, % de um núcleo; entrada senoidal, estado padrão):
      LA-2A 1,0; 1176 3,4; 670 5,6; 160X 0,7; 166XL 1,0; 266XL 0,8; EQP-1A 3,0; MEQ-5 0,9; 231 0,2; RE-201 4,7;
      EQH-2 3,2; HLF-3C 0,3; EMT 140 9,7; mola 6G15 3,8; Memory Man 1,0; VX2000 0,3; MDX1400 0,6; Distressor 1,0.
      Todas juntas: cerca de 41 %. Os circuitos de referência, por canal: 670 51 %, LA-2A 28 %, EQP-1A 26 %,
      1176 19 % (`lm-dsp/tests/*_bench.rs`)
- [x] A mesa contra o que se especifica (10/12, `lm-dsp/tests/desk_specs.rs`): não há esquema publicado do EQ do 4000 G (só os
      manuais das emulações da Waves e da Brainworx), então a mesa é medida contra o especificado e travada em teste:
      a faixa neutra é plana; o passa-alta de 18 dB/oitava e o passa-baixa de 12 dB/oitava (Butterworth, -3,01 dB no
      botão, -18,1 dB uma oitava abaixo do passa-alta); os bells do G com reforço e corte espelhados (+18 dB no centro) e
      os shelves chegando ao ganho (+15,3 dB: o leve excesso que o manual descreve), a metade do ganho no botão; as chaves
      HMF x3 e LMF /3; o compressor SSL (limiar +10 a -20 dBu, ratio até infinito, release de 0,1 a 4 s: 90 % da volta em
      0,27 s e 9 s) e o gate (a faixa de 0 a 40 dB, fecha exatamente por ela). O que não dá para verificar sem o esquema
      (a interação entre as bandas do circuito, a distorção do EQ) fica como estava. Os números da Waves (±20 dB em Q 3,5,
      sem BELL no G) são do plugin, não do hardware: não foram adotados
- [x] Ibanez TS808 Tube Screamer (10/12), o primeiro dos pedais (TS808, Klon, OCD, BD-2, CE-2, Phase 90, Dyna Comp, DD-3,
      a pedido do usuário; a face de cada um é da sessão da mesa, no formato pedal). Pelo método dos clássicos: o circuito
      (`spice/ts808.cir`, o modelo LTSpice do Nash Reilly, que dá os valores do pedal: buffer de entrada, o estágio de
      clipagem com 4,7k + 0,047 µF para terra e 51k + DRIVE na realimentação com o par de 1N4148 e 51p em paralelo, o tone
      e o volume, o buffer de saída; op-amps como transcondutância de ganho 1e5 com GBW de 3 MHz, seguidores de emissor
      como transcondutâncias) é a referência, A/B contra o ngspice a -95 dB; por equações, a 2x: as redes passivas pelas
      equações nodais (`NetworkFilter`), o grampo de diodos resolvido a cada amostra (Newton no diodo e no capacitor de
      51 pF), o tone como uma função de transferência exata (um biquad) e o volume como rede. Contra o circuito: o nível
      até 0,37 dB e a distorção em 15 % (a 150 Hz, 1 e 4 kHz, de 10 mV a 0,6 V, cinco ajustes). 1,6 a 2,8 % de um núcleo
      por canal. Plugin `ts808` (params `drive`, `tone`, `level` e o pedal `engaged`, 0 a 1; 0,5, 0,5, 0,5 e ligado),
      mono por canal; sem ruído (o manual não dá número). O registro em `ALL` e o navegador vêm com a face
- [x] Klon Centaur (10/12), o segundo dos pedais. O circuito (`spice/klon.cir`, do esquema e da lista de peças do "Kloned
      Centaur" da PCB Guitar Mania: buffer de entrada, o pot de GAIN de duas seções, o caminho limpo fixo e o do pot, o
      estágio de ganho, o par de diodos de germânio 1N34A com R11, o somador, o tone/TREBLE e o volume; TL072 como
      transcondutância de ganho 1e5 e GBW 3 MHz) é a referência. Por equações, a 2x: as redes passivas (`NetworkFilter`,
      uma por fonte do somador, por superposição), o estágio de ganho como uma função de terceira ordem (o ganho finito
      do amplificador), o grampo resolvido a cada amostra (Newton), o somador, o tone (exato) e o volume como rede; o
      swing do amplificador em 7,5 V (o supply de 18 V; a referência não tem trilhos, então acima disso o swing decide).
      Contra o circuito: nível até 0,27 dB e distorção em 15 %. Plugin `klon` (params `gain`, `treble`, `level` e o pedal
      `engaged`, 0 a 1; 0,5, 0,5, 0,5 e ligado). O registro em `ALL` e o navegador vêm com a face
- [x] Boss CE-2 Chorus (10/12), com o BBD. O circuito (`spice/ce2.cir`, do esquema e da lista de peças do "Pork Barrel" da
      Madbean Pedals, clone do CE-2 cujos valores são os do pedal, sem o pot BLEND: buffer de entrada com C1, R2, R3 e o
      primeiro transistor; o pré-ênfase IC1_A com R5 || (R6 + C3) na entrada e R8 || C4 na realimentação, ganho 1 que sobe a
      5,7 nos agudos; o filtro de entrada do BBD, C8 R14 e R15 C9, R16 C10, R17 C11 com C10 ligado ao emissor do segundo
      transistor (bootstrap); o BBD MN3007; o filtro de saída, C13 R21, R22 C14, R23 C15 (bootstrap no terceiro transistor),
      R24 C16, e C17 R27; o somador/de-ênfase IC1_B com R9 R45 no caminho seco e R26 R46 no molhado, e R12 C7 R13 na saída;
      transistores 2SC945 no híbrido-pi, gm 13,9 mS, 4558 como transcondutância de ganho 1e5 e GBW 3 MHz) é a referência do
      caminho de áudio, A/B contra o ngspice a -114 e -85 dB (`ce2-out`, `ce2-wet`). O CE-2 não tem compander: o pré-ênfase e o
      de-ênfase são a redução de ruído. Por equações, a 2x: cada estágio como uma rede nodal com seguidores e amplificadores
      ideais (matriz invertida uma vez, trapézio nos capacitores), o BBD por baldes (512 períodos de clock, o sinal amostrado
      nos instantes do clock e retido, ganho 0,8 na carga de 56k, limite suave em 1,5 V), o clock do MN3101 como o oscilador
      RC (C21 carregado por R39 e pela corrente do LFO via Q4, R35 e D1, zerado por Q5 e D2: o período pela integral de
      C dV / I, de tabela), dividido por 2 como o chip, o LFO do esquema (IC4_A, o Schmitt com R30 R31, e IC4_B, o
      integrador com R33, C19 e o pot RATE: 0,32 a 3,56 Hz; triângulo de ±2 V) e o pot DEPTH com R34 C20. O atraso vai de
      2,9 a 4,3 ms com DEPTH no máximo (o oscilador a 236 kHz sem corrente do D1, até 372 kHz). Contra o circuito: o caminho
      estático (o BBD como ganho, sem atraso) até 0,20 dB de 60 Hz a 14 kHz; o atraso, o clock e o LFO por comportamento
      (`tests/ce2.rs`). Não verificado: o chip MN3101 e a faixa de excursão do TL062 não têm folha de dados lida aqui: o limiar
      do inversor (metade do supply), o nível de reset (0,75 V), a divisão por 2, o ganho de inserção do BBD (0,8) e o limite
      de 1,5 V são estimativas; o LFO no motor não roda (o comparador regenera mais rápido que qualquer passo), então
      `spice/ce2-lfo.cir` só no ngspice: a frequência 8 % acima das equações e o triângulo de ±1,86 V (as equações: ±2,05 V
      do comparador ideal), por causa do joelho dos grampos do modelo do TL062; sem ruído nem o tique do clock. Plugin `ce2`
      (params `rate`, `depth` e o pedal `engaged`, 0 a 1; 0,5, 0,5 e ligado), mono por canal, cada canal com o seu LFO. O
      registro em `ALL` e o navegador vêm com a face
- [x] Fulltone OCD (10/12), versão 3 (lista de peças da PCB Guitar Mania: R2 10k, R3 1M, R4 2k2, R9 39k, C1 22n, C2 68n,
      C3 220p, DRIVE 1M, TONE 10k, VOLUME 500k). O esquema do pedal é uma imagem que não se lê por máquina: a ligação dos
      estágios é reconstruída da lista de peças e das análises publicadas (Analog Is Not Dead), e isso é dito no código.
      O circuito (`spice/ocd.cir`): buffer de entrada (2N5088 como transcondutância), a primeira metade do TL082 não
      inversora (perna de ganho 2k2 + 68n, realimentação 10k + DRIVE com 220p), 39k em série para o clipper, dois MOSFETs
      BS170/2N7000 ligados como diodo (gate no dreno) em antiparalelo para o bias, a segunda metade com a perna de ganho 18k
      com o ramo do TONE (47n, 1k e o pot) e a realimentação de 22k, a chave HP/LP (LP: 1n sobre os 22k e o ramo em 1k; HP: sem
      o 1n, o ramo em 500 ohms), o volume e o seguidor 2N5457 (gm 3 mS). Aproximação dita: o MOSFET como diodo (joelho de
      2,1 V, o limiar a 1 mA, e 100 mV por década: IS 9,5e-24, N 1,68), pois o motor não tem FET; a lei quadrática acima do
      joelho não existe (os 39k mantêm a corrente abaixo de 0,1 mA); os trilhos como um grampo de diodos depois de cada
      op-amp (±2,6 V mais o diodo), não a saturação dentro da malha; o diodo 1N34A da versão 4 fica de fora (versão 3). Por
      equações, a 2x: redes passivas (`NetworkFilter`), o estágio 1 linear exato (trapézio no 220p e o polo do GBW), o nó do
      clipper por Newton (220p, o acoplamento de 100n em 510k e o par de MOSFETs), o estágio 2 como um biquad, o volume
      como rede. Contra o circuito (ngspice a -60 dB nos dois casos de `spice_ab`; o teste em `tests/ocd.rs`): nível até
      0,17 dB, distorção em 15 % (o harmônico até 20 kHz, nos dois), cinco ajustes com as duas posições da chave. Plugin
      `ocd` (params `drive`, `tone`, `level`, `hp` e o pedal `engaged`, 0 a 1; 0,5, 0,5, 0,5, LP e ligado). O registro em
      `ALL` e o navegador vêm com a face
- [x] MXR Phase 90 (10/12), versão script de 1974 (sem o resistor de realimentação da versão block). O circuito
      (`spice/phase90.cir`, com os valores do artigo DAFx24 "Wave digital model of the MXR Phase 90", que os toma do
      esquema da ElectroSmash: buffer de entrada com C1 0,01 µF, R1 10k e R2 470k; quatro estágios passa-tudo de
      primeira ordem, cada um um amp-op com R3 = R4 = 10k e C2 47 nF na entrada não inversora, com R5 24k em paralelo
      com o canal de um JFET 2N5952 (Vp -2,021 V, Idss 5,367 mA, lambda 4 m); o misturador soma a entrada e o quarto
      estágio, meio a meio, que é o notch; acoplamento de saída C3 47 nF com 150k, 22 Hz) é a referência, A/B contra o
      ngspice a -94 e -92 dB. O LFO é a segunda entrada do circuito (tensão de gate), porque a varredura varia no tempo.
      Por equações, a 2x: o JFET como resistor controlado por tensão, resolvido como o circuito o tem (a equação do nó
      do estágio, o trapézio do capacitor, R5 e a corrente do canal de Shichman-Hodges por Vgs e pela tensão do próprio
      nó, por Newton a cada amostra: a resistência segue o sinal além do LFO, daí a distorção par do canal), o buffer e
      o acoplamento como passa-altas, o misturador e o swing do amp-op (3,5 V). Contra o circuito (cinco gates de
      -2,2 a -1,7 V, 100 Hz a 3 kHz, 20 mV a 0,5 V): nível até 0,29 dB e distorção em 15 %; a varredura (LFO a 4 Hz,
      nível em janelas de 5 ms) até 0,5 dB. Plugin `phase90` (params `speed` e o pedal `engaged`, 0 a 1; 0,5 e ligado),
      mono por canal (um LFO por canal). Não resolvido, por não haver número publicado que eu tenha achado: a faixa de
      velocidade do LFO (aqui 0,2 a 5 Hz, exponencial) e a excursão do gate (aqui Vgs de -2,10 a -1,70 V, triângulo, que
      leva o notch de cerca de 330 Hz a 1,3 kHz); o estágio de saída (transistor PNP em emissor comum) é um misturador
      de ganho unitário e fase direta (o ganho de make-up dele não é publicado); R1/C1 na entrada seguem o artigo. O
      registro em `ALL` e o navegador vêm com a face
- [x] Boss DD-3 Digital Delay (10/12), um dos pedais. As partes analógicas por equações a partir do circuito
      (`spice/dd3.cir`: o acoplamento e o buffer de entrada, o filtro passa-baixa de entrada (anti-alias) e o de saída
      (reconstrução), cada um de dois estágios Sallen-Key de ganho 1, de quarta ordem perto de 7 e 6,4 kHz; os TL como
      transcondutância de ganho 1e5 e GBW de 3 MHz) é a referência, A/B contra o ngspice a -93 e -101 dB; por equações, a 4x
      (para as bandas altas dos filtros): as funções de transferência exatas dos estágios (bilinear com o corner
      compensado), o somador do feedback com o swing de 3,5 V, o compander em volta do conversor (compressor 2:1 e o
      expansor inverso, retificadores de ataque 3 ms e release 10 ms, as constantes nominais do NE570) e o conversor de 12
      bits (quantizador ideal, fundo de escala de 2 V) com o clock que o D.TIME muda (a memória é fixa por faixa: 12,5-50,
      50-200 e 200-800 ms, 1024, 4096 e 16384 palavras; girar o botão dobra o tom). Contra o circuito: o nível dos
      filtros até 0,27 dB (30 Hz a 12 kHz); o tempo do eco dentro de 1 ms em 100 a 780 ms; o nível do caminho com o
      compander em -0,17 dB, plano de 3 mV a 1 V; sinal/ruído+distorção de 35, 51 e 53 dB a 1 mV, 10 mV e 100 mV. A
      referência é só dos filtros: o esquema completo do DD-3 não está publicado onde o método alcançou, então os valores
      dos filtros são de projeto da topologia (peças E24, Butterworth), as constantes do compander são as nominais e o
      conversor é ideal (sem dither nem não linearidade diferencial: nada foi medido do pedal). F.BACK: o ganho de volta
      máximo é 0,8 (suposição: o overshoot de rajadas do compander soma uns 0,8 dB por passe, e acima disso o máximo
      cresce; com 0,8 as repetições se seguram). A seco sempre inteiro (E.LEVEL soma o atraso). Plugin `dd3` (params
      `e_level` 0 a 1, `f_back` 0 a 1, `d_time` 50 a 800 ms, e o pedal `engaged`; 0,5, 0,3, 300 e ligado), mono por canal.
      Fica de fora: a faixa de 12,5 a 50 ms existe no modelo mas o plugin oferece 50 a 800 ms; o modo Hold; o ruído do
      pedal. O registro em `ALL` e o navegador vêm com a face
- [x] Boss BD-2 Blues Driver (10/12), um dos pedais. O circuito (`spice/bd2.cir`, o esquema "Blues Driver 2 Clone" do
      gaussmarkov, cujos valores são os do pedal; o layout do Perf and PCB Effects Layouts confere: dois amplificadores
      operacionais discretos, cada um com o par de JFET (J201), o PNP (2N3906) e R7/R17 de 2,2 k, o GAIN de 250 k em duas
      seções na realimentação, o tone shaper passivo, o clipper de dois 1N914 para cada lado, a rede de TONE, o LEVEL, o
      TL071 com o reforço de graves (girador: 2N3904 com C18, C19, R21 a R23) e a saída) é a referência. Por equações,
      a 2x: três redes nodais (`Nodal`, em `bd2.rs`: resolvidas quando um botão se move, depois poucas multiplicações por
      amostra, com transcondutâncias e injeções de corrente), os transistores pelas suas equações (Ebers-Moll do PNP com
      o efeito Early, os dois diodos e o 2N3904 do girador), achados por Newton em tensões de junção com limite de passo,
      em cada amostra. Sem nenhum parâmetro ajustado: o par de JFET entra pela sua transcondutância no ponto de
      polarização (gm 1,07 e 1,57 mS, e a resistência de fonte comum de 4,7 k que dá peso 0,88 à porta da realimentação)
      e o polo vem do capacitor de Miller (C4, C11) do próprio circuito. Aproximações: o par de JFET é linear (o limite
      da corrente de cauda não está; quem satura é o PNP, por corte e por saturação), sem capacitâncias dos transistores
      além do Miller, o swing do TL071 um clip suave em 3,2 V depois do estágio (a referência não tem trilhos: acima de
      2 V na saída o teste não compara), a entrada sem o buffer do pedal (o esquema não o tem; o BD-2 de fábrica tem um
      de 1 M). Contra o circuito: nível até 0,10 dB e distorção em 15 % (a 150 Hz, 1 e 4 kHz, de 2 mV a 0,6 V, cinco
      ajustes); contra o ngspice, o nó do clipper a -109 dB e a saída a -99 dB. Plugin `bd2` (params `gain`, `tone`,
      `level` e o pedal `engaged`, 0 a 1; 0,5, 0,5, 0,5 e ligado). O registro em `ALL` e o navegador vêm com a face
      Estudo (15/12, NÃO está em uso: o plugin toca o modelo exato, por decisão do usuário): um modelo ajustado
      experimental, `Bd2::new_fitted` (só em `lm-dsp`, desligado por padrão, fora do plugin), para baixar o custo. Estrutura:
      o PNP deixa de ser resolvido por Newton nas junções; suas correntes (base e coletor) vêm de curvas estáticas medidas no
      motor do circuito (`tests/bd2_fit.rs` com `LM_FIT=1` gera `src/analog/bd2_fit.rs`: Q3 e Q6 do `bd2.cir` varridos em
      tensão emissor-base de 0,25 a 1,05 V, 321 nós de Hermite cúbico com inclinações por diferenças de 4ª ordem, ao longo da
      reta de carga de áudio do coletor: 2,0 k no primeiro estágio e 1,8 k no segundo, escolhidas por varredura do erro de
      nível; a carga de CC é 2,2 k). A malha do amplificador vira uma equação escalar (delta + zab a(x) + zcb c(x) = B, com
      os z da rede nodal, que já carregam o GAIN), resolvida pela tabela da inversa (Hermite em B, tensão e as duas
      correntes juntas, refeita quando um botão se move, sem alocar): sem exponencial e sem iteração. O clipper de diodos é
      a mesma ideia, exata (tabela de K(v) = v + z i(v), como o girador), com a corrente devolvida ao amplificador uma
      amostra depois (uma segunda passada não mudou nada). A rede nodal e o girador ficam como são (o girador já era
      tabela). Não é Wiener-Hammerstein: a realimentação fecha a malha em volta da não linearidade, então filtro, curva e
      filtro não a representam; a curva fica dentro da malha. Contra o circuito, na grade do teste (5 ajustes x 150 Hz,
      1 kHz, 4 kHz x 2 mV a 0,6 V; 75 casos): nível até 0,10 dB no exato e até 0,74 dB no ajustado (acima de 0,5 dB só nos
      casos saturados a 150 Hz, +0,52 a +0,74 dB; a 1 kHz até +0,45 dB; abaixo de 0,3 dB com o estágio fora da saturação);
      THD dentro de 25 % ou 1 ponto em todos os casos contados (maior diferença relativa 16 %, com 5,6 e 6,8 pontos a 4 kHz
      e 0,6 V, ganho 0,9 e 1, onde a THD é de 35 a 41 %); ESR contra o exato em guitarra sintética (serras com envelope e
      rajadas de ruído): padrão -57 dB (0,05 V) e -38 dB (0,3 V), GAIN 0 -61 e -48 dB, GAIN 0,75 -43 e -25 dB, GAIN 1 -27 dB
      (0,05 V) e -15,5 dB (0,3 V): a meta de -25 dB falha no GAIN máximo com sinal forte. Custo (`tests/bd2_study.rs` e
      `tests/bd2_bench.rs`, por canal a 48 kHz, máquina quieta): 383 a 482 ns por amostra no exato, 183 a 230 ns no
      ajustado (metade; o piso é a rede nodal, o 2x e o girador); no plugin, os 6,0 % de dois canais virariam cerca de 3 %
      (não medido no plugin: o ajustado não está lá). Onde desvia: a carga é um número só (a resistência de áudio do
      coletor), mas ela cai com a frequência (rede de TONE, Miller, realimentação), então na saturação o ajustado limita
      alto demais em baixas frequências (+0,7 dB a 150 Hz) e acerta a 4 kHz (+0,1 dB); a saturação (junção coletor-base
      direta) só entra pela reta de carga, não pela tensão do coletor de cada amostra. Conclusão: cumpre a THD e o custo, não
      cumpre o nível em 0,5 dB (0,74 dB) nem o ESR no ganho máximo; por isso fica só como opção de estudo
      Chave LOW LATENCY (15/12; campo `lowLatency`, "off" por padrão; a versão do estado sobe para 2): ligada, o plugin toca
      o modelo ajustado (`Bd2::with_low_latency`), a 2x como o exato; desligada, o som é idêntico bit a bit ao de antes (hash
      de quatro renders no teste). 1x foi medido e descartado: o ajustado a 1x ficou a -20 a -25 dB de ESR do exato e o
      aliasing (tom de 3,3 kHz a 0,6 V) subiu de -63 dB para -25 dB, por 0,08 ms a menos. Custo por canal a 48 kHz: 406 a
      469 ns por amostra desligada (1,9 a 2,3 % de um núcleo), 192 a 234 ns ligada (0,9 a 1,1 %): metade. Latência: o BD-2
      anunciava 0 mas os filtros de meia banda atrasam 4 amostras (0,083 ms); agora anuncia 4 nos dois modos (impulso
      medido). Desvio, ligada contra desligada (ESR com o atraso alinhado, frase de instrumento): ajuste padrão, 0,14 V
      -27,8 dB e 0,4 V -23,3 dB; GAIN 0, 0,4 V -30,4 dB; GAIN no máximo, 0,14 V -18,0 dB e 0,4 V -16,3 dB (a perda é essa:
      no ganho máximo com sinal forte o modelo ajustado se afasta); nível de um seno de 1 kHz de -40 a -12 dBFS: de -0,005
      a +0,47 dB. A troca de modo com o som rodando faz um fade de 15 ms entre as duas cadeias (sem clique). Face: a chave
      ainda não tem alavanca; o painel do BD-2 é `crates/lm-gui-plugins/src/panels/rack/bd2.rs` (a outra tarefa desenha).
- [x] MXR Dyna Comp (10/12), um dos pedais. O circuito (`spice/dynacomp.cir`, do esquema e dos valores do artigo DAFx-11
      "Analysis and Simulation of an Analog Guitar Compressor", de Kroening, Dempwolf e Zoelzer, o Dyna Comp script de 1975:
      o buffer Q1, as duas entradas do OTA (uma plana, a outra atrás do trimpot de 2k e da rede R5 C1 C5, que levanta os
      agudos), o CA3080 escrito em transistores (o diodo e o espelho de Iabc, o par diferencial, os espelhos PNP e o NPN que
      dão Iout = Ic5 - Ic4), o Q2 (seguidor e divisor de fase) com R8 C4 de carga, os dois detectores de pico (C8 e C7 com
      grampo de diodo e a base do Q5 e do Q4), C10 com R14 e o Q3 com o pot SENS e R11, que transformam os volts de C10 em
      Iabc; 2N3904 em todos; o OTA com beta 300 (NPN) e 100 (PNP, para o erro dos espelhos) e sem efeito Early) é a
      referência, A/B contra o ngspice a -98 dB (`dynacomp-ota`, `dynacomp-driven`; o ngspice só fecha o transiente com
      `reltol=3e-5`). Por equações, a 2x: a lei do OTA (a tanh do par com a corrente de cauda Iabc e os erros de beta dos
      espelhos), o nó de saída com o Q2 e os capacitores (Newton de 3 incógnitas por amostra, junto com o detector do Q4,
      porque a base do Q4 puxa do emissor do Q2), o detector do Q5 (Newton escalar, com o C8 em série com R12), C10 pela
      regra do trapézio, Iabc pela lei logarítmica do diodo, do transistor do espelho e do Q3 (com um atraso de uma amostra
      em relação ao C10: a banda da malha é bem menor que a taxa), e o Q1 como seguidor exponencial sobre a carga que a rede
      lhe dá (o Q1 corta nos picos negativos: sem isso a 2a harmônica do circuito, 11 % no emissor a 4 kHz com 1 V, não
      aparece). Contra o circuito, depois que o envelope assenta (2,5 s): nível até 0,13 dB (só no sinal de 5 mV; o resto
      em 0,03 dB) e distorção em 15 %, em quatro ajustes dos botões, 150 Hz, 1 e 4 kHz, de 5 mV a 1 V; o envelope (C10)
      em 2 mV ao longo de um burst de 0,5 s a 0,6 V entre trechos de 20 mV (ataque de poucos milissegundos, release de segundos), e o nível
      de saída dentro de 0,23 dB. A defasagem de uma ou duas amostras dos filtros de sobreamostragem desloca os primeiros
      milissegundos de um degrau, e o teste os pula; e a distorção só conta as harmônicas até 0,4 da taxa. Plugin
      `dynacomp` (params `output`, `sensitivity` e o pedal `engaged`, 0 a 1; 0,5, 0,5 e ligado), mono por canal. Não
      resolvido: o ruído do CA3080 (o manual não dá número), a resistência diferencial de entrada do OTA (que depende de
      Iabc: 0,3 % no nível) e a tensão de bias de 2,93 V tratada como constante (o circuito a tem com 18k e C6 de impedância).
      O registro em `ALL` e o navegador vêm com a face
- [ ] Base comum restante: o ruído térmico dos resistores e das válvulas onde o manual não dá número, a histerese
      dos transformadores (não mediu diferença no 1176 e no LA-2A; os núcleos do 670 são lineares no netlist)
- [x] Teletronix LA-2A
  - [x] Por equações (09/12): o atenuador (a fonte do transformador, R5, R6, R7, a célula, o pot de GAIN e o ramo do
        sidechain) pela sua álgebra resistiva a cada amostra, com a célula do momento; a ênfase (R37 com C12 no pot
        de PEAK REDUCTION) pela sua função de primeira ordem; as respostas do amplificador e do sidechain (até as
        placas da V3, delas à da V4) ajustadas ao circuito; da placa da V4 ao painel (C11, R8, o painel) pela rede
        passiva (`NetworkFilter`); a corrente do painel pela sua capacitância (i = C dv/dt); o clip da placa da V4
        (assimétrico) ajustado à luz do painel e depois à redução em malha fechada contra o circuito (8 pontos, 0,01
        dB). Medido do circuito: a resistência de fonte (11,6 k: o atenuador bate a 0,001 dB em toda a faixa da
        célula), o EMF (10,0 por volt), os ganhos (`la2a_fit.rs`, `tests/la2a_fit.rs`). Contra o circuito: nível e
        redução a 0,5 dB (quase sempre 0,05), COMPRESS e LIMIT, com e sem ênfase; uma rajada e o seu release a 0,7
        dB. 1,3 % de um núcleo. Estado versão 2, sem modo econômico. Lição: as medições por impulso de 1 s precisam
        das frequências nos bins (a tela da V4, 30 µF com 220 k, tem 6,6 s de cauda)
  - [x] Circuito do esquema S-1014-1J (`spice/la2a.cir`, `spice/la2a-sidechain.cir`); ponto de operação perto das
        tensões do esquema; distorção, resposta e ganho contra o manual (o ganho máximo fica em 42,2 dB, 1,2 dB acima
        dos 40 +- 1 dB do manual); o T4 (`analog/t4.rs`): painel EL e fotocélula com armadilhas, calibrados contra o
        manual, a Figura 1 e a tese de Stroe (`lm-dsp/tests/la2a.rs`)
  - [x] Unidades com tolerâncias, modo econômico (a 0,25 dB do circuito, umas 10 vezes mais barato), par estéreo com os
        terminais 6 ligados (um circuito de sidechain com as duas unidades), plugin `la2a` (o pad do jumper J1: GAIN 50
        dá ganho unitário), painel 3U fiel (frente e fundo)
  - [x] O ruído (09/12): -65 dBu na saída (75 dB abaixo de +10 dBm, o manual), branco na entrada do amplificador,
        o mesmo em toda renderização e próprio de cada unidade (`analog::noise`; `tests/la2a.rs`)
- [x] UREI 1176LN (Rev D, black face)
  - [x] Por equações (09/12): a ponte em T do INPUT e a magnetização do T1 como rede passiva (`NetworkFilter`: o corte
        de graves depende da posição do INPUT); as respostas até o dreno do FET, do pré-amplificador, do amplificador
        de saída e do sidechain até os retificadores (por razão) ajustadas ao circuito, a do T1 corrigida pela do
        circuito tocado com tons (o núcleo linearizado não é o que toca); a lei do estágio de redução (o nível contra
        a tensão de controle, medida em 211 pontos); o pot de OUTPUT pela sua fração; os retificadores pela equação do
        diodo (o D333 do netlist) com a resistência do ATTACK, C22 integrado entre a carga e o RELEASE até o repouso de
        cada razão (medido: o bias Q menos o que os diodos vazam); o medidor como o do circuito (o FET do medidor). A
        parte lenta (as duas velocidades do 1176: a rede do gate, os acoplamentos), a escala do ATTACK (limitada a 2x:
        o manual dá 20 a 800 µs), o ganho do sidechain e o de cada razão calibrados contra o circuito: assentado, na
        varredura dos testes e numa rajada com o seu release (`urei1176_fit.rs`, `tests/urei1176_fit.rs` em três
        etapas). Contra o circuito: assentado a 0,7 dB em todas as razões, release 56 ms a 1,09 s como o circuito, a
        rajada e o release a 1,0 dB. 1,9 % de um núcleo por canal. Estado versão 2, sem modo econômico
  - [x] Motor: transistores bipolares e FET de junção (Gummel-Poon básico, Shichman-Hodges, como os do ngspice);
        continuação nas amostras em que o Newton falha (um transistor saturando num transformador); linearização
        parcial (`Circuit::linearize_except`: o modo econômico mantém não lineares as peças pedidas)
  - [x] Circuito do esquema Rev D (`spice/urei1176.cir`: entrada em T com ponte, T1 UTC O-12, estágio de redução com
        o FET e o LN, pré-amplificador, OUTPUT de 250 k; `spice/urei1176-output.cir`: o amplificador de saída do 1108
        em classe A no T2; `spice/urei1176-sidechain.cir`: escada de razões, amplificador de controle, retificador de
        onda completa, ATTACK e RELEASE no C22). A/B contra o ngspice de -72 a -94 dB
  - [x] Contra o manual da UREI (`lm-dsp/tests/urei1176.rs`): ganho máximo 45,4 dB (45 +- 1); resposta +- 0,3 dB de
        20 Hz a 20 kHz; o Q bias pelo procedimento da fábrica (1 dB a menos em +5 dBu); razões 3,8, 7,3, 11 e 18,5:1
        de 10 a 20 dB acima do limiar; release de 59 ms a 1,06 s (63 %, especificação 50 ms a 1,1 s); THD abaixo de
        0,23 % limitando de 50 Hz a 15 kHz (< 0,5 %); sobrecarga de +20 dBu estável em todas as razões
  - [x] Unidades com tolerâncias (cada uma calibrada pelo seu Q bias), modo econômico (o FET e os diodos não lineares,
        à taxa do host: 4,5 % de um núcleo contra 18 %), par estéreo pelo 1176SA (as linhas de controle ligadas)
  - [x] Plugin `urei1176` (Dynamics; sem pad: com os dois botões ao meio-dia o ganho é -0,45 dB), painel 2U fiel
        (frente e fundo, da foto CC0 do Wikimedia; nomes do original: "1176LN PEAK LIMITER" e UREI), traduções.
        O INPUT segue as marcas do mostrador (48 dB a 0 dB, o batente desliga); apertar o botão de razão que já está
        dentro aperta os quatro (o "all buttons")
  - Diferenças conhecidas e o que foi deduzido:
    - O T2 (UA-5002) não tem dados publicados: as espiras deduzidas do circuito e do manual (secundário 1:1, enrolamento
      de emissor 1/10, terciário 0,87 do secundário, acoplamento 0,9999); o terciário pelo R28 é a realimentação.
    - O amplificador de controle segue a Figura 5 do manual da UA (topologia e valores) com o que a Rev D mostra
      diferente (R78 na escada, R38 e R47 do trilho desacoplado, C18 ao terra); o R83 (selecionado na fábrica) não
      está impresso.
    - Os limiares: 4:1 começa em -28 dBu (tabela: -30 +- 2; a Figura 3-1 do mesmo manual põe uns 3 dB acima); 8:1,
      12:1 e 20:1 em -23, -21 e -18 dBu, 3 a 6 dB acima da tabela (-26, -25, -24).
    - O ataque (de 42 a 250 us em dB de GR, de 52 us a 1,8 ms na tensão de controle) contra 20 a 800 us: o manual não
      diz como mede.
    - A troca de razão dá um tranco na linha de controle, como na Rev D (a Rev E pôs 10 M nas chaves contra isso).
    - O par estéreo custa 46 % de um núcleo (o sidechain junto cresce ao quadrado); a otimizar.
- [x] Empirical Labs Distressor EL8-X (09/12), por equações do comportamento do manual (empiricallabs.com; não há
      esquema publicado): INPUT, o gerador de distorção, o VCA, o HP de áudio (Bessel de 3ª ordem, -3 dB em 65 Hz,
      -12 em 30: medido -3,0 e -13,7), OUTPUT, bypass verdadeiro; o detector com HP e ênfase em 6 kHz, Link (soma: só,
      vê a metade), ATTACK 50 us–30 ms, RELEASE 50 ms–3,5 s. As oito curvas: 1:1, as parabólicas 2:1 (joelho de
      15 dB) e 3:1, 4:1, 6:1 (a razão subindo depois do joelho), 10:1 Opto (detector próprio, release em dois estágios
      e com memória, até uns 20 s), 20:1 e Nuke (parede: +10 dB a mais na entrada, 0,5 e 0,1 dB na saída; o release
      do Nuke "logarítmico"). Clean, Dist 2 (2ª harmônica crescendo com a compressão: 0,8 % a 10 dB) e Dist 3
      (saturação simétrica: 0,3 % a 4 dB, 4 % a 17 dB); os LEDs 1% THD e REDLINE pelo erro do gerador. EL8-X: Stereo
      Image Link (redução comum) e British Mode (curva nova no 1:1, tempos mais rápidos). Estimativas (o manual não
      dá): os limiares de cada curva, os ganhos dos knobs (INPUT 6 dB por número, OUTPUT 4, unidade no 5), o HP e a
      ênfase do detector, as leis da distorção. Plugin `distressor`, painel 1U (dials creme que giram com o knob)
- [x] Fairchild 670
  - [x] Motor: triodo de corte remoto (a 6386 como três seções de Koren em paralelo, ajustadas às curvas da GE: 6,8 %
        rms; a curvatura conferida pelo cascode da folha, 3ª harmônica 0,36 % contra 0,5 %), `M=` (válvulas em
        paralelo), a 6973 ajustada aos dados da RCA; transformadores ideais por giradores (acoplamento perto de 1 fica
        mal condicionado nos dois simuladores); Newton: grade limitada só para a condução, primeira tentativa de 16
        passos e preditor sem a parábola depois de uma quina
  - [x] Circuitos (`spice/fairchild670.cir`, `spice/fairchild670-sidechain.cir`) do esquema de 1959 (redesenhado)
        e do modelo de Raffensperger (DAFx 2012: os transformadores, a chave de tempos, o sidechain da figura 7);
        A/B contra o ngspice -81 a -111 dB
  - [x] Contra o manual (`lm-dsp/tests/fairchild670.rs`): ganho unitário no degrau 13 do INPUT (o manual: "aprox.
        10 dB"); 40 Hz a 15 kHz +-1 dB; as curvas 5 (limite em +10 dBm) e 3 (de fábrica: +6 dBm a +20) da figura
        "INPUT VS. OUTPUT CURVES"; release 0,11 / 0,31 / 0,88 / 1,74 s de τ nas posições 1 a 4 (o manual: 0,3 / 0,8 /
        2 / 5 s de recuperação, uns 3 τ), as automáticas mais longas com tom sustentado; LAT-VERT; sobrecarga estável
  - [x] Por equações (09/12): os circuitos ficam como referência (`Fairchild670Circuit`); toca `Fairchild670`:
        - o INPUT e o T101 (o secundário referido ao primário: exato para o transformador ideal; a capacitância nas
          grades, a do netlist e a das 6386, ajustada onde cai a ressonância do circuito, 117 pF) como rede passiva
          (`NetworkFilter`), a 4x (o push-pull perto do corte é não linearidade aguda: as harmônicas não podem dobrar);
        - o push-pull como mapa medido por tons (a linha contra a tensão grade-catodo, por controle, 51 linhas), o
          laço dos catodos (705 Ω com C101) e o T102 com sua indutância de magnetização e a condutância das placas
          (cada metade na tensão da sua grade: a metade que conduz segura os graves; medida por controle, o canto
          vai de 25 Hz em repouso a 129 Hz no corte), os agudos do T102 em seções;
        - o sidechain: banda de 20 kHz (4ª ordem, igual em toda taxa), a frente em seções, o ganho do AC THRESHOLD
          medido, a transferência das 12AX7 medida no pico de cada tom (como a ponte a vê) por AC e DC THRESHOLD (a
          fonte das grades muda com o AC), o acoplamento C103/C104 nas grades das 12BH7 que conduzem (a memória do
          nível), a traseira em seções, o limite das 6973, a ponte de germânio resolvida implícita com as constantes
          de tempo (exata: diodo por R + 1/A), a corrente que as 6973 dão;
        - calibrados no laço contra o circuito (`tests/fairchild670_fit.rs`, `LM_FIT=1`, `2`, `4`): ganho do
          sidechain, resistência da ponte, limite e ordem do 6973, condução das grades das 12BH7, corrente máxima, e
          o ganho por DC THRESHOLD (21 pontos); casos: varreduras a 1 kHz, AC na metade e INPUT 6 dB, rajada e
          release, varreduras a 110 Hz e o material de teste dos plugins (dente de serra).
        Contra o circuito: assentado a 0,2 dB (0,54 em DC 0,9 a +25 dBu), os primeiros 100 ms depois de cada degrau
        a 2,2 dB; 40 e 110 Hz como o circuito; igual em 44,1 a 192 kHz (tons a 0,08 dB). 2,8 % de um núcleo por
        canal (o circuito: 52 %); depois do corte da curva do 6973 (tabela em ordem geométrica) e da ponte (tabela
        da corrente, uma por constante de tempo): plugin estéreo 2,3 % em repouso e 2,5 % limitando forte (antes
        4,9 % e 6,7 %), erro das tabelas abaixo de 5e-9. Estado versão 2, sem modo econômico
  - [x] Plugin `fairchild670` (Dynamics; padrão: ganho unitário, a curva 3 de fábrica, constante 3), painel 8U fiel
        (das fotos CC BY 2.0 do Wikimedia: os dois medidores com METERING BAL/ZERO/BAL, INPUT GAIN em 20 degraus,
        THRESHOLD, TIME CONSTANT, a chave AGC; no fundo o DC THRESHOLD de cada canal e a unidade de referência),
        traduções
  - Diferenças conhecidas e o que foi deduzido:
    - Distorção: 3,3 % a +18 dBm sem limitar (o manual: < 1 %); o ponto de operação é o do artigo (ZERO -7,2 V,
      equilíbrio -3,1 V, 705 Ω), que o manual não dá.
    - O DC THRESHOLD: a rede de polarização do artigo dá ao potenciômetro mais curso do que o aparelho tem; as
      curvas 5, 3 e 4 do manual caem nos primeiros 45 % dele, e o curso foi mapeado nisso (`DC_SPAN`). A curva 4 sai
      5 a 9 dB abaixo nos níveis altos, e acima de +20 dBm as curvas descem um pouco (sobrecompressão).
    - Transformadores sem dados: T101 1:10,4 (o artigo: 1:9; o ganho do manual pede mais), dispersão de 1 mH e
      100 pF (as do artigo dão 11 dB de pico em 15 kHz), a dispersão do secundário com perdas (1 k: sem isso a 6386
      e a dispersão oscilam muito acima da banda); T104 com as relações do artigo e 20 H por meia primária.
    - O custo: 18 % de um núcleo por canal sem limitar, até ~80 % limitando forte (o sidechain em classe B e as 6973
      saturando: Newton de 4 passos e continuação em 5 % das amostras); o econômico pela metade. A otimizar.
- [x] dbx 160X (09/12: o 160X, que tem esquema publicado, no lugar do 160A; os chips dbx, o VCA 2150 e o RMS 2252,
      pelas equações das folhas de dados; o resto, op-amps e a rede de diodos do OverEasy, como circuito)
  - [x] Controle como circuito (`spice/dbx160x-control.cir`, do esquema do manual de serviço 5.2): o amplificador de
        limiar U104B, a curva OverEasy U104A com os diodos D107–D109, o retificador D110 e U105B, o retificador de
        precisão do joelho duro U105A; op-amps 4558 por macromodelo. A/B contra o ngspice -82 a -106 dB
  - [x] Os chips pelas folhas (`analog/dbx160x.rs`): o 2252 como média quadrática exponencial com τ = CT 0,0259 / IT
        (C150 10 µF, R195 1,69 M: 38,4 ms), o 2150 com o seu ganho exponencial (6,1 mV/dB) e a sua 2ª harmônica
  - [x] Contra o manual (`lm-dsp/tests/dbx160x.rs`): limiar de -40 a +20 dBu; razões 1:1, 2:1, 4:1, infinito e -1:1
        com 0,25 dB; OverEasy contra o joelho duro; OUTPUT GAIN até +20 dB; +25 dBu de saída; o par ligado. Custo
        4,4 % de um núcleo (o econômico, a curva estática tirada do próprio circuito, 0,2 %)
  - [x] Por equações (09/12, como os Pultecs): as curvas do controle (OverEasy, joelho duro) medidas do circuito
        de referência numa tabela (`dbx160x_fit.rs`, gerada por `tests/dbx160x_fit.rs`); o circuito rodado amostra a
        amostra fica a 0,001 dB da sua curva estática (não tem dinâmica própria no passo do detector). Sem circuito
        em tempo real e sem modo econômico (estado versão 2); 0,3 % de um núcleo. O 166XL e o 266XL leem a mesma
        tabela, sem resolver o circuito na primeira construção
  - [x] Plugin `dbx160x` (o mostrador de RATIO nas suas marcas, 1:1 a 10:1, ∞:1 e -1:1; um canal estéreo são duas
        unidades ligadas pelo SLAVE; cada instância é uma unidade com as suas tolerâncias, ou a de referência), painel 1U
        fiel à foto (Commons, CC0): os botões pretos, os knobs de tampa vermelha, azul e verde, os LEDs de limiar, as
        fileiras LEVEL e GAIN REDUCTION; atrás, o modo econômico e a unidade de referência
  - Deduzido: a entrada de 10 k do U105A vem da saída do U104B (a linha some no feixe do desenho; assim as duas curvas
    têm a mesma assíntota, 0,148 V/dB, como têm de ter); a placa de saída (RATIO, OUTPUT GAIN, o driver do VCA, esquema
    340275) não está publicada: a sua lei é a do manual; o ligamento estéreo como a soma das duas entradas nos
    detectores.
- [x] dbx 166XL (09/12: pelas especificações; a dbx não publicou esquema do 166XL nem do 266XL, e o do 166 original,
      no manual do usuário, está borrado demais para ler as peças)
  - `analog/dbx_xl.rs`, comum ao 266XL: o detector RMS verdadeiro com a média sobre a constante do ATTACK e a queda
    limitada pela taxa do RELEASE (12:00 = o detector clássico dbx, 34,7 ms e 125 dB/s, "a mesma resposta da linha
    160"; as pontas das especificações: 3 a 340 ms para 15 dB, 200 a 3 dB/s; AUTO = o clássico); a curva OverEasy
    tirada do circuito de controle do 160X (6 dB de compressão no limiar em infinito:1, como diz o manual do 166);
    o VCA V2; o gate 10:1, 60 dB, abrindo em menos de 500 µs e fechando em ritmo acelerado (30 ms a 3 s até 30 dB);
    CONTOUR (uma prateleira de uns 12 dB abaixo de 100 Hz no detector: dedução); PeakStop (um clipador suave depois
    do ganho de saída); STEREO COUPLE pela soma das potências. Testes contra as especificações (`tests/dbx_xl.rs`)
  - Plugin `dbx166xl` (os dois canais como no painel, STEREO COUPLE), painel 1U do desenho do manual (azul-marinho,
    as escalas ciano, as faixas das seções). O SC ENABLE está desenhado mas sem função: o plugin ainda não tem
    entrada de sidechain
  - Sem modo econômico: o modelo já custa pouco (não há circuito por amostra)
- [x] dbx 266XL (09/12: o mesmo motor; o expansor/gate com RATIO 1:1 a 4:1, dependente do programa, abrindo em
      menos de 100 µs; o medidor mostra o maior entre compressor e gate). Plugin `dbx266xl`, painel 1U cinza do
      desenho do manual
- [x] Pultec EQP-1A, por equações (09/12, a decisão do usuário: "o circuito para referência, por padrão emulado
      via equações depois de ter o resultado já medido"; "não precisamos dele em tempo real"): o que toca são as
      equações da própria rede passiva, a partir dos valores das peças (`analog/network.rs`: equações nodais, cada
      L e C o seu companheiro trapezoidal, resolvidas a cada mudança de controle num sistema de estados do tamanho
      das peças reativas; a 4x a taxa), mais o ganho do amplificador, o resto da resposta do circuito (uma seção, na
      banda de áudio) e o clip suave, medidos do circuito (`pultec_eqp1a_fit.rs`, gerado por
      `tests/pultec_eqp1a_fit.rs`). Contra o circuito: 0,3 dB de 30 Hz a 16 kHz, as seções juntas; o filtro contra a
      resposta analógica da rede, em 80 ajustes sorteados, 0,25 dB. 1,6 % de um núcleo (o circuito: 26 %). O
      circuito segue como referência (`EqP1aCircuit`, A/B no ngspice); o plugin perdeu o modo econômico (estado
      versão 2). (Tentados antes e abandonados: tabelas de biquads ajustados, que erram entre os pontos onde as
      seções interagem; e a função de transferência por raízes de polinômios, mal condicionada com polos de 1 Hz a
      1 MHz.)
- [x] Pultec EQP-1A, o circuito (09/12): o circuito do esquema reverso "Tubetec PE-1a" (gyraf.dk, a parte do filtro corrigida
      pelo original): a rede passiva Western Electric, o interestágio 1:2, o push-pull 12AX7/12AU7, o transformador de
      saída e o enrolamento de realimentação. Deduzidos: as indutâncias e relações dos transformadores, a realimentação
      (10 dB, ganho unitário), as derivações do indutor por frequência; os capacitores do corte de agudos somados
      (47n, 94n, 197n para 20, 10, 5 kc); OUT curto-circuita o corte de graves, mantendo a perda da rede plana. A/B
      contra o ngspice -118 dB; contra o manual (Manley): plano em 0,1 dB, boost de graves 15 dB, corte até 22 dB,
      boost de agudos 20 dB estreito e 15 largo, corte de agudos 14 a 16 dB. 4x sobreamostrado: 26 % de um núcleo
      (econômico 7 %). Plugin `pultec-eqp1a`, painel 3U da foto CC0 (uma EQP-1) com os controles da 1A
- [x] Os compressores da faixa de canal da mesa (10/12, decisão do usuário: trocar): os modelos dbx 160, 1176, LA-2A e
      Fairchild 670 do `ChannelCompressor` são os motores reais por equações (`lm-dsp/src/strip_units.rs`), no lugar dos
      comportamentais; os outros cinco (API 2500, SSL, Gates, Altec, RCA) entraram depois, pelo gancho (abaixo). Os controles da faixa
      (COMP, RATIO, velocidade, release) são levados aos do aparelho: 160X: THRESHOLD +12 a -38 dBu, RATIO 1:1 a infinito;
      1176: o botão do RATIO, INPUT pela atenuação que põe o limiar de 4:1 no da faixa (o motor tem o seu em -27,5 dBu, e
      OUTPUT para ganho unitário), ATTACK pela velocidade, RELEASE pela posição; LA-2A: PEAK REDUCTION pelo COMP, LIMIT na
      metade de cima do RATIO, GAIN 50 com o pad do jumper de 22,18 dB na frente (como o plugin); 670: INPUT GAIN pelo COMP,
      DC THRESHOLD pelo RATIO (o limitador no alto), TIME CONSTANT pela posição do release, soma e diferença limitadas
      (LAT-VERT: o 670 estéreo de verdade limita cada canal; este mantém a imagem). Onde o INPUT do aparelho acaba (o 1176
      depois de COMP 0,94; o 670 depois de uns 0,45) soma-se ganho digital na frente (o 670 até 8 dB: além o circuito dele
      também sai das curvas). O ganho de compensação vem de tabelas medidas nos motores (o ganho de uma senoide a +4 dBu
      RMS em regime, `strip_units_fit.rs`, feita por `tests/strip_units_fit.rs`, `LM_FIT=1`), de modo que o nível nominal
      sai onde entrou; os motores veem os níveis do aparelho (+4 dBu RMS é -18 dBFS de pico neles, de RMS na faixa: 3 dB).
      Teste: `tests/strip_units.rs` (nível nominal em todos os ajustes, sinal alto comprimido e medidor, mais COMP comprime
      mais, troca de modelo). O A/B com o programa antigo desses quatro foi para `INTENTIONAL` (soam diferente de
      propósito). O 670 foi recalibrado também para o drive mais quente (INPUT em 0 dB até +22 dBu: segue o circuito até o
      ponto onde ele próprio quebra).
  - [x] API 2500 na faixa (15/12): o quinto motor real, o do plugin `api2500` (`strip_units::Api2500Engine`): THRESH pelo
        COMP (+10 a -20 dBu), RATIO nas sete marcas (1,5:1 a infinito), ATTACK 0,3 / 3 / 30 ms pela velocidade, RELEASE
        50 ms a 3 s, KNEE MED, THRUST LOUD, TYPE OLD (o detector lê a saída: o API da faixa sempre foi o de realimentação),
        par ligado a 100 %, make-up AUTO do próprio 2500 (a faixa soma só o que passa dos 24 dB dele), sem o
        transformador (a faixa tem o seu). Os motores comportamentais continuam como reserva de cada modelo: nada saiu
        da lista de nove. GANCHO GENÉRICO: o trait `StripEngine` (set, reset, process, reduction) e a tabela `PLUGS`
        (`Plug`: a variante de `Real`, o `CompressorModel`, a fábrica, o ganho antes e o make-up depois); para ligar o
        SSL, o Gates, o Altec e o RCA: uma variante em `Real`, o `impl StripEngine` e uma linha em `PLUGS`
        (`real_of`, `set`, `process`, medidor e make-up seguem sozinhos). Testes: `strip_units.rs` (módulo `plugged`:
        mapa dos controles, redução em regime igual à equação do plugin, linhas da tabela, motor qualquer), `strip_units_alloc.rs`
        (sem alocar tocando nem ajustando).
  - [x] SSL, Gates Sta-Level, Altec 436C e RCA BA-6A na faixa (15/12): os quatro últimos modelos pelo gancho; os NOVE modelos
        do `ChannelCompressor` tocam agora o motor do aparelho (ids, ordem e valores salvos iguais; os motores
        comportamentais seguem no código como reserva, sem uso hoje). Cada `Real` tem `impl StripEngine` e linha em `PLUGS`
        (`SslEngine`, `GatesEngine`, `AltecEngine`, `RcaEngine`), dois canais por motor, os do SSL ligados (um detector, um
        controle do VCA) e os outros três independentes (aparelhos mono: um por lado). Mapeamentos, nos termos de cada um:
        - SSL: `ssl_bus::desk_settings` (THRESHOLD +10 a -20 dBu pelo COMP, RATIO 1 a infinito contínuo, ATTACK 1/10/30 ms
          pela velocidade e 0,1 ms com FAST ATT, RELEASE 0,1 a 4 s, make-up AUTO do próprio motor: sem tabela).
        - Gates Sta-Level (alisador de realimentação: a saída fica quase fixa, a redução é o quanto o INPUT passa do que ele
          segura): COMP vira INPUT 0,05 a 0,65 (o ganho do aparelho é 60 dB: acima de 0,65 o controle sai da tabela dos
          6386), RATIO vira o resistor R29 (0 = 12 k, cerca de 2:1; 1 = 47 k, 7:1), RELEASE vira R24 (fator 0,32 a 1,6
          sobre a recuperação de fábrica: a mesma lei do `release_for`), velocidade vira DUAL (FAST = só o primeiro ramo de
          tempo; NORM e SLOW = os dois, o de fábrica), OUTPUT 0,6 fixo, 6AL5 no soquete.
        - Altec 436C: COMP vira INPUT GAIN 0,2 a 1,0, RATIO vira o THRESHOLD (o P3: ratio e limiar são o mesmo
          potenciômetro; 0 = comprime de 0 dBm a 2:1, 1 = de +16 dBm a 4:1), RELEASE vira o P2 (0,3 a 1,3 s); a velocidade
          não tem correspondente (o ataque do 436C é fixo, 50 ms).
        - RCA BA-6A: COMP vira INPUT ATTEN 0,25 a 0,85, RATIO vira o bias do 6H6 (0,5 a 0: limita tarde e suave, ou desde o
          primeiro volt; o de fábrica, 0,17, fica em 0,66), velocidade vira a chave BALANCE-LIMIT (FAST = SINGLE, ataque 0,6
          ms e recuperação 0,33 s; NORM e SLOW = DUAL, com a de 2 s), OUTPUT 0,6; o BA-6A não tem botão de release, então o
          RELEASE da faixa não age nele.
        Ganho de compensação: o SSL e o API têm o automático do motor; os três variable-mu têm tabelas
        (`strip_units_fit_plugged.rs`, feita por `tests/strip_units_fit_plugged.rs`, `LM_FIT=1`: ganho de uma senoide a +4 dBu
        RMS em regime, RATIO a cada quarto, COMP a cada vigésimo, interpolação linear; os degraus de limiar deles são
        íngremes e com décimos o erro passava de 1 dB). Em regime a senoide sai no mesmo ganho em FAST/NORM/SLOW (os dois
        ramos só mudam o caminho até lá). Medidas (`strip_units.rs`, módulo `leveling`): redução em regime no nível nominal
        monótona em COMP e abrangendo 15 a 26 dB em todo RATIO (o SSL em RATIO abaixo de 0,4 é 2:1 e menos: 12 dB no máximo,
        pela matemática da própria curva); no nominal, em pontos fora da tabela e em outras velocidades e releases, o nível
        sai a menos de 0,7 dB do que entrou no Gates e no Altec (0,68 dB nos dois), 0,12 dB no RCA, e 1,2 dB no SSL, em que
        o detector do motor lê a senoide de 1 kHz 0,6 a 0,8 dB abaixo do que o make-up automático supõe no ataque NORM
        (calibrado em 3 ms: o nível sai quente na mesma medida; fica como o motor tem). A redução do SSL no medidor é a equação
        do plugin dentro de 0,8 dB. Dois bugs de motor achados e corrigidos no caminho: o medidor do Gates (`reduction`) dava 60 dB
        sempre (o estágio é inversor: tabela negativa), e o `reset` do Gates clonava os `Cascade` (alocava no áudio ao trocar
        para ele na faixa). Hashes de ouro regravados de propósito só nas linhas `comp ssl|gates-sta-level|altec436|rca-ba6a`
        e nas nove `strip all|pre_eq|split` (o compressor delas é o SSL); as outras, iguais bit a bit. `tests/ab.rs`
        (`INTENTIONAL`): comp-gates 0,842, comp-altec 1,962, comp-rca-dual 1,178, comp-model-change 5,404, comp-ssl 0,456,
        comp-ssl-fast 1,231 (maior diferença com o programa antigo, no começo do caso). Custo por faixa (estéreo = dois
        canais do motor, 48 kHz, % de um núcleo, `desk_bench`, máquina carregada, menor de quatro): SSL 0,06 para 0,67
        (o comportamental era só uma conta), Gates 2,67 para 2,57, Altec 2,57 para 3,0, RCA 3,23 para 2,78; Gates, Altec
        e RCA passam de 1,5 % por faixa (cerca de 1,3 a 1,5 % por canal do motor), como os comportamentais que
        trocaram; o Gates tem `with_low_latency` (equações a 2x em vez de 4x), mais barato mas altera o som um pouco, não
        aplicado; Altec e RCA já rodam a 2x e não têm modo mais barato.
  - [x] Custo da mesa (15/12, `tests/desk_bench.rs`, `cargo test --release -p lm-dsp --test desk_bench -- --ignored
        --nocapture`; `LM_BENCH_ONLY=texto`/`=nome exato` e `LM_BENCH_REPS` para pôr um `sample`): % de um núcleo a
        48 kHz estéreo e quantas faixas cabem em 50 %. Hashes de ouro das renderizações (`tests/desk_golden.rs`,
        `LM_GOLDEN=print`; `LM_GOLDEN_DUMP=dir` grava as amostras para medir uma mudança de som). Otimizações idênticas
        bit a bit: filtros e EQ em regime sem a rampa por amostra (`RampedBiquad::process_steady`, `SslEq::process_steady`),
        ganho do make-up e do bus não recalculado a cada amostra, última avaliação do circuito do tubo sem derivadas,
        especificação do ampop uma vez por bloco. O que não saiu de graça: tubo em modo circuito (pow/exp da `libm`, 27 a
        40 % de um núcleo por faixa), sobreamostragem 4x do estágio de ganho, compressores variable-mu comportamentais
        (log1p/expm1/exp por amostra). Candidatos que MUDAM o som (não aplicados): sobreamostragem 2x no estágio de ganho
        (tubo leve 0,50 para 0,23 %, circuito 27 para 14 %, ampop 0,22 para 0,12 %; mais aliasing em overdrive), cortar a
        corrente de grade abaixo de -1 V (cerca de -140 dB).
        Tubo em modo circuito, depois (15/12): as correntes de Koren por tabelas Hermite cúbicas (log(1+e^x)^ex em x, v^ex em
        sqrt(v); erro abaixo de 4e-7 da corrente de repouso), Newton partindo da extrapolação quadrática das três
        amostras anteriores e parando com passo abaixo de 4e-5 V na grade e 4e-4 V na placa (erro depois do passo abaixo
        de 1e-9 V), cerca de 1 a 2 iterações por amostra, sem `pow`/`exp` por amostra: 725 ns para 43 ns por amostra de
        4x (28 % para 1,7 % de um núcleo por canal estéreo, só o tubo). A versão exata fica como referência
        (`TubeStage::process_circuit_exact`, `use_exact_tube_circuit`); `tests/desk_golden.rs` confere o circuito contra
        ela por ESR (-145 a -158 dB) e as demais linhas continuam bit a bit. O ajuste dos parâmetros de Koren às folhas
        (não aplicado, o som não muda): `tests/triode_datasheet_fit.rs` com `LM_FIT=1`.
  - Blocos da mesa que seguem comportamentais, com o que há publicado: EQ (interação entre bandas, distorção do EQ: o
    manual do 4000 G dá frequências, faixas e ganhos, não o esquema; fica comportamental); pré (NE5534: ruído 3,5 nV/raiz Hz,
    GBW 10 MHz e slew 13 V/us são da folha de dados e já estão; a distorção contra o nível e a saturação são o
    joelho/trilho nosso: a folha dá THD+N a poucos níveis, não a curva); tubos (Koren ajustado: contra as folhas Philips,
    `tests/desk_published.rs`: 12AX7 gm +4 %, rp -14 %, mu -10 %, Ia -21 %; 12AU7 dentro de 13 %; 12AT7 até 31 %: a
    curva de Koren do 12AT7 é um meio-termo); transformadores (núcleo e saturação por equação nossa, sem esquema);
    compressores SSL/Gates/Altec/RCA e o bus (a folha do SSL G dá faixas e tempos, e o bus tem o detector do VCA 2252
    mas o circuito não é publicado).
- [x] Pultec MEQ-5 (09/12): as três seções passivas do esquema da gyraf.dk (LOW PEAK, MID DIP, HIGH PEAK) e o
      amplificador da EQP-1A, a realimentação de novo para ganho unitário (8 dB). Deduzidos: o par derivação/capacitor
      de cada frequência (a fiação das chaves do desenho não se lê par a par; os capacitores do MID DIP calculados para
      as frequências marcadas), as resistências dos indutores. A/B contra o ngspice -118 dB; picos de graves 11 dB,
      dip 11 a 12 dB, picos de agudos 8 dB (o manual: cerca de 10). Plugin `pultec-meq5`, painel 3U no estilo da EQP-1
  - Por equações (09/12, como a EQP-1A): a rede das três seções a partir das peças, normalizada no plano. O
    amplificador não entra: o da MEQ-5 é um classe A simples (12AX7, 6AQ5) sem esquema achado, e o do circuito de
    referência é o da EQP-1A (a proposta da gyraf): só a forma das seções é comparada, 0,15 dB. Estado versão 2,
    sem modo econômico
- [x] Pultec EQH-2 (09/12), por equações: sem esquema publicado. Pelas especificações da Pulse Techniques (1956):
      os graves idênticos aos da EQP-1A, pico de agudos em 3/5/8/10/12 kc de banda fixa até 18 dB, prateleira de
      corte fixa em 10 kc até 16 dB, o amplificador classe A single-ended da MEQ-5 (12AX7, 6AQ5: no máximo 0,15 % a
      +10 dBm). Portanto a rede passiva da EQP-1A (`analog::network` sobre os valores das peças) nessas posições, a
      BANDWIDTH fixa em 8,5 (a que dá os 18 dB: dedução), ATTEN SEL em 10 kc; o amplificador pela especificação
      (ganho unitário, 2ª harmônica de 0,15 % a +10 dBm, excursão até +24 dBm). Graves +14,5/-18,7 dB, picos 17,7 a
      19,2 dB. Plugin `pultec-eqh2`, painel 2U no traje da EQP-1
- [x] Pultec HLF-3C (09/12), por equações sobre a rede passiva exata (`analog::network`). O esquema (engenharia
      reversa de J. Erland, gyraf.dk) não pôde ser lido aqui (a GroupDIY bloqueia); o que se sabe: seções Butterworth
      em T de 500 Ω terminadas em 600, indutâncias de ~20 a 800 mH (corte de graves) e ~6,5 a 80 mH (corte de
      agudos), as posições OFF, 50…2000 cps e 15…1,5 kc, OFF. Peças de cada posição do protótipo de 3ª ordem
      (L = R/2ω dá exatamente os 800 e 20 mH citados), resistências dos indutores deduzidas; fonte e carga de 600 Ω,
      os 6 dB do divisor são a perda de inserção do aparelho passivo. Algumas fontes dizem 12 dB/oitava; as seções
      em T e as indutâncias citadas são de 3ª ordem, 18. Uma posição nova zera os estados (as chaves rotativas
      cortam a rede: o estado antigo não serve à rede nova); desde 09/12 sobre `NetworkFilter` (as equações nodais). Plugin `pultec-hlf3c`, painel 2U
- [x] API 2500 (14/12: o compressor estéreo de bus, com o BLEND/MIX e o transformador de saída da 2500+; id `api2500`).
      Fontes: os manuais da API (o da 2500, 2018, e o da 2500+, 23-01-09: controles, faixas, passos, o diagrama de blocos,
      os gráficos do THRUST e dos joelhos, a folha de especificações: máximo +32 dBu, 120 dB de sinal/ruído, ±0,5 dB de
      20 Hz a 50 kHz; o folheto da 2500: clipa em +28 dBu) e as folhas de dados da THAT (2252: 6,1 mV/dB, τ = CT 0,0259 /
      IT, 0 V em sqrt(IBIAS IT)/2,9; 2180/2181: 6,1 mV/dB, THD 0,0025 % a 0 dBV sem redução e 0,018 % a +10 dBV com 15 dB).
      O esquema não é publicado (a API o esconde; fóruns citam só a ideia): tudo entre os chips é reconstrução nossa e
      cada peça diz isso no código.
  - [x] Circuitos de referência (`spice/api2500-thrust-med.cir`, `-thrust-loud.cir`, `-control.cir`, `-output.cir`),
        op-amps por macromodelo como o 160X. THRUST: estágios inversores em cascata (R1 em paralelo com C1 na entrada,
        RF em paralelo com CF na realimentação: um zero e um polo logo acima) cujos cantos foram ajustados aos gráficos
        do manual: LOUD reta de 10 dB/década (-15 dB a 20 Hz, +15 dB a 20 kHz, 0 dB a 632 Hz) a 0,18 dB, 8 estágios; MED
        15 dB/década abaixo de 200 Hz e acima de 2 kHz, plano no meio, a 1,3 dB dos cantos desenhados (a reta idealizada
        do desenho não se faz com seções de 1ª ordem), 6 estágios. JOELHO: soma de retificadores de precisão de meia
        onda com limiares espalhados na largura do joelho (HARD 1 em 0; MED 4 em 6 dB; SOFT 4 em 12 dB: larguras lidas do
        desenho do manual, de grade sem escala, nossas), cada um com 1/N da inclinação: a inclinação sobe de 0 a 1, a
        assíntota encontra 0 no limiar. (Uma 1ª versão com diodo em série, a lei exponencial, deixava a inclinação
        acima do joelho 5 % abaixo de 1 aos 20 dB: a razão saía errada; abandonada.) SAÍDA: transformador 1:1
        (L = 2 H, fonte de 40 ohms, núcleo saturando a 0,35 V s, 10 k de carga) deduzido, a API não o publica; o 2520 é
        o clip de +28 dBu. A/B contra o ngspice (`tests/spice_ab.rs`, `LM_CASE=api2500`): THRUST -86 a -145 dB,
        joelhos -98 a -100 dB, saída -106 e -137 dB (depois dos primeiros 5 ms: o transitório do arranque difere
        alguns por cento entre os dois simuladores)
  - [x] Por equações (`analog/api2500.rs`): o 2252 como média quadrática exponencial (CT 1,3 µF, IT 6,7 µA: 5 ms,
        nossos), ATTACK e RELEASE como um RC depois dele (um passo de uma polo em dB: 6,1 mV/dB; τ = o rótulo da chave),
        o THRUST como seções bilineares pré-distorcidas em cada canto, o joelho em forma fechada, o VCA 2181 com o ganho
        exponencial e a 2ª harmônica da folha (cresce 0,23 por dB de redução), até 30 dB de redução (o manual), o
        transformador pelo fluxo (integral da tensão; a corrente de magnetização linear mais o cubo do elemento `CORE`).
        TYPE: NEW detector na entrada (inclinação (R-1)/R), OLD na saída do VCA, laço (R-1), COMBO o detector num VCA a
        meia redução (a raiz do ganho; 2(R-1)/(R+1)), de modo que RATIO dá a mesma inclinação de saída nas três (testes
        a 0,02 dB). LINK: cada canal com o seu detector, as tensões de controle misturadas (a 100 % os dois têm o mesmo
        ganho); SHAPE (FAST/SLOW/BOTH da 2500+) é nosso: suavização do termo cruzado. GAIN: manual 0 a +24 dB ou automático
        (o ganho que mantém +4 dBu na saída para +4 dBu na entrada, pela redução em regime de uma senoide de 1 kHz).
        BLEND: cruzado (X) ou paralelo (||), o make-up só no caminho comprimido (o diagrama não diz; nossa escolha).
        Ruído -88 dBu (120 dB abaixo de +32 dBu), 20 kHz. Contra o circuito: THRUST analógico 0,03 dB (discreto a 48 kHz
        0,6 dB até 8 kHz e 1,3 dB a 16 kHz: os polos de 20 kHz e acima do bilinear), joelhos 0,008 dB, transformador
        0,02 dB e 3ª harmônica a 0,1 dB (20 Hz a +28 dBu: 1,5 %). Contra o manual (`lm-dsp/tests/api2500.rs`): razões
        1,5 a 10:1 nas três topologias a 0,02 dB, INF segura o limiar, atraques 63 % em ~1 a 32 ms e releases a 5 % do
        rótulo, THRUST (50 Hz contra 8 kHz), link, ganho automático a 0,05 dB, mix, bypass, estabilidade do laço OLD com INF.
        Custo 0,6 a 0,7 % de um núcleo estéreo a 48 kHz (o plugin: 1,1 %)
  - [x] Plugin `api2500` (fora de `ALL`): chaves ratio 0 a 6 (1,5, 2, 3, 4, 6, 10, ∞), attack 0 a 6 (30 µs, 100 µs,
        300 µs, 1, 3, 10, 30 ms), release 0 a 6 (50, 100, 200, 500 ms, 1, 2 s, 6 = VARIABLE) com releaseVar 0 a 1
        (50 ms a 3 s), knee 0 a 2 (HARD, MED, SOFT), thrust 0 a 2 (NORM, MED, LOUD), type 0 a 2 (NEW, OLD, COMBO),
        link 0 a 6 (IND, 50 a 100 %), linkShape 0 a 2, manualGain (liga) e gain 0 a 24 dB, blend 0 a 2 (off, X, ||) e mix,
        in, bypass, transformer, meter 0 a 2 (GR, OUT, IN); threshold -20 a +20 dBu. Janela: GR, nível de entrada e de
        saída, LED de limiar por canal. Sem a entrada SIDE CHAIN externa (nenhum plugin analógico tem porta de sidechain
        ainda). A faixa de canal da mesa tem um "API 2500" COMPORTAMENTAL (`ChannelCompressor`, `dynamics.rs`): pode
        passar ao motor de verdade como fizeram o dbx, o 1176, o LA-2A e o 670 (`strip_units.rs`)
  - Face: 2U cheio (760 x 140), `panels/api2500.rs` e `assets-src/api2500/faceplate.py`, em vetor a partir do desenho
    do painel frontal nos manuais da API (o da 2500+, 23-01-09, seção 3.0, e o da 50th Anniversary, 19-07-18, que desenha
    as mesmas seções: legendas e posições). Não há foto de licença livre (a Wikimedia Commons só tem a unidade em tomadas
    amplas de racks), então nada foi copiado de foto: as proporções das seções ao longo da largura foram medidas do
    desenho, que é mais baixo que o 2U real (as alturas foram espalhadas pelos 2U), e a marca "api" não é reproduzida.
    COMPRESSOR (THRESH com a luz vermelha de limiar, ATTACK, RATIO, RELEASE e o botão VARIABLE), TONE (KNEE, THRUST e
    TYPE com as luzes), LINK (L/R LINK, SHAPE), OUTPUT (MANUAL make-up GAIN, GAIN vermelho, IN, BYP, BLEND, MIX azul),
    dois VU e o botão METER (GR, OUT, IN). Os botões de passos nas posições reais: ATTACK, RATIO, RELEASE e L/R LINK com
    sete posições de -105 a +105 graus (35 em 35, a 4ª em cima; o botão encaixa), THRESH girando ao contrário (+20 à
    esquerda), VARIABLE logarítmico de 50 ms a 3 s, GAIN (linear: as marcas do desenho não são uniformes, as daqui sim)
    e MIX contínuos. Ao vivo: os dois VU (balística de VU; 0 VU = +4 dBu; em GR o ponteiro cai de 0 VU pelos dB de
    redução, um canal em cada) e a luz de limiar; as luzes dos botões seguem os parâmetros. A 2500+ não tem as escadas
    de LEDs de redução de ganho da 50th (o VU é quem mostra GR). Não fiel: TYPE tem uma 3ª posição (COMBO, as duas luzes)
    que o aparelho (uma chave de duas) não tem; o aparelho não tem chave de TRANSFORMER nem de unidade de referência,
    que ficam no verso (botão no canto superior direito); a fonte é a do sistema (o aparelho usa a da API)
  - Deduzido: o esquema todo (THRUST, joelho, saída: acima); o τ do 2252 e os tempos dos botões como constantes de
    tempo; o COMBO; SHAPE; o ganho de make-up
    antes do BLEND. Não casa: o THRUST discreto a 48 kHz acima de 12 kHz; o TILT (parafuso de ajuste interno) e o
    SIDE CHAIN externo não existem.
- [x] dbx 231 (09/12, a Série 2: dois canais de 31 bandas). Por equações desde o início: a dbx não publicou esquema.
      Cada canal: INPUT GAIN de -12 a +12 dB; LOW CUT de 50 Hz a 12 dB/oitava (a tabela de especificações; a página de
      controles do manual diz 40 Hz e 18 dB/oitava); 31 picos de Q constante (1/3 de oitava entre os pontos 3 dB
      abaixo do pico a qualquer ganho de 6 dB ou mais: o Q sai do ganho, Q² = A²x²/((1-x²)²(A⁴-2)) em x = 2^(1/6);
      abaixo de 6 dB, o Q de 6), ±6 ou ±12 dB; EQ BYPASS só das bandas; teto de +21 dBu; LEDs de nível (-10, 0, +10,
      +18 dBu) e CLIP. As bandas a 2x abaixo de 88,2 kHz. Plugin `dbx231`, painel 2U do desenho do manual
- [x] Roland RE-201 Space Echo (09/12), por equações com o circuito de referência do que o esquema mostra:
  - Referência: o estágio BASS/TREBLE da placa OP-14B (notas de serviço de 1977-78), `spice/re201-tone.cir`; a rede
    Baxandall como desenhada, o amplificador pela transcondutância do Q8 (a fiação da base do Q9 não se lê com
    certeza no scan). A/B contra o ngspice -138 dB
  - Equações: duas prateleiras de 1ª ordem ajustadas juntas por mínimos quadrados ao circuito numa grade 11×11 dos
    controles (`LM_FIT=1` gera `re201_tone_table.rs`); dentro de 1,5 dB do circuito
  - A fita: cabeça 1 de 69 a 177 ms (os números da emulação da Universal Audio: não há medição publicada do aparelho),
    cabeças 2 e 3 o dobro e o triplo (Roland); a balística do motor medida por Downing e Terjesen (2016: 1,89 s e
    1,07 s); wow em ruído filtrado a 1 Hz (o corte que mediram) e flutter do cabrestante (0,15 % e 0,05 % a 6,5 Hz:
    estimativas); saturação na cabeça de gravação; banda de 100 Hz a 5 kHz por cabeça (estimativa: o artigo modela
    um passa-banda sem dar os cantos); INTENSITY até disparar, segurado pela fita; os 12 modos da tabela do esquema
  - A mola: `analog::spring`, três molas segundo Välimäki, Parker e Abel (2010) (allpasses esticados em laço,
    um caminho de agudos mais fraco), o captador a meia volta; trânsitos de 31 a 43 ms e decaimento de 2,2 s
    (estimativas do tanque curto da RE-201)
  - Plugin `re201` (mono: cada canal do insert a sua), painel no formato 4U da foto de domínio público: o VU e o
    PEAK LEVEL leem a entrada; os dois MIC VOLUME estão desenhados mas parados (o plugin tem uma entrada só)
- [x] EMT 140 (09/12), pelas equações da própria placa: síntese modal de uma placa de aço de 2 × 1 m × 0,5 mm
      apoiada nas bordas (os modos de flexão f = (π/2)√(D/ρh)((m/Lx)² + (n/Ly)²), 1,3 por Hz; acima de 600 Hz uma
      fração 600/f deles, escolhida por hash e mais alta pela raiz da inversa: ~3200 modos, 16 % de um núcleo); o
      excitador e os dois captadores (o 140 ST) pesando cada modo pelo seu lugar (estimativas); o amortecedor de 1 a
      5 s a 500 Hz (a faixa da EMT), os agudos mais curtos (T60/√(1+(f/4 kHz)²)) e os graves um pouco (estimativas);
      faixas do excitador e dos captadores 50 Hz a 12 kHz (estimativas). Medido: T60 1,00, 2,62 e 5,41 s a 1, 2,5 e
      5 s; correlação dos captadores 0,02. Plugin `emt140` (o motor do amortecedor a 1,5 s/s numa grade de 32
      amostras; MIX atrás, 1 = só a placa, como o aparelho); painel 2U: o aglomerado e as placas de módulo da foto
      (CC BY-SA), o medidor NACHHALLZEIT do controle remoto
- [x] Reverb de mola: o Fender Reverb 6G15 (09/12), o clássico com esquema publicado (o desenho do kit '64 da
      StewMac; a 6V6 dele é a 6AQ5 do motor, a mesma válvula). Por equações sobre as referências:
  - `spice/fender6g15-driver.cir` (as 12AT7 com o DWELL entre elas, a saída do 1º estágio na derivação da carga de
    placa, a 6V6 no transformador e na bobina do tanque: transformador 25 k:8 e bobina 1,25 mH deduzidos) e
    `-recovery.cir` (V1A, TONE, o seguidor do seco, MIXER; o nó do TONE com a fuga dos capacitores, sem a qual flutua).
    A/B contra o ngspice -98 e -105 dB
  - Excitação: ganho, dois passa-altas e um passa-baixas de 2ª ordem (a bobina refletida ressoando com a 6V6 perto
    de 11 kHz) ajustados em cada posição do DWELL (dentro de 0,7 dB), a saturação da 6V6 medida (dentro de 1,3 dB),
    a 4x a taxa. O tanque Accutronics 4AB3C1B (tipo 4: duas molas, decaimento médio) pelo `analog::spring` (agora
    com o K dos allpasses fracionário: a estrutura igual a qualquer taxa). V1A e V1B pelos Thévenin medidos nas redes
    exatas de TONE e MIXER (dentro de 0,06 dB do circuito). O MIXER do 6G15 não é um crossfade: o molhado entra por
    250 pF, e algo do seco passa no fim molhado, como no aparelho
  - Plugin `fender6g15`, painel no formato 3U da foto do aparelho do Dick Dale (CC BY 2.0): o tolex loiro, a placa
    marrom de controles, a tela cor de vinho
- [x] Electro-Harmonix Deluxe Memory Man (09/12), por equações: o esquema que circula é contestado (o Tourbus da
      MadBean, clone fiel, documenta peças e funcionamento). Pré LEVEL (-10 a +20 dB, unidade a 1/3 do curso, o ponto
      de calibração do Tourbus) com o teto do op-amp nos 24 V e o LED OVERLOAD; o compander NE570 pelas equações da
      folha (2:1 e 1:2, retificador de 22 ms); dois MN3005 (8192 estágios) por um modelo de baldes que amostra no
      próprio clock (as clocks baixas dos atrasos longos com aliasing e imagens, como o pedal), 30 a 550 ms; filtros
      de 4ª ordem a 3,5 kHz (estimativa); LFO no clock, chorus 0,6 Hz e vibrato 6 Hz, até 12 % (estimativas); FEEDBACK
      até disparar; BLEND. Plugin `memoryman`, painel do pedal em meio rack 4U da foto (CC BY-SA)
- [x] Behringer Ultravoice VX2000 (09/12), por equações: nem esquema nem especificações acessíveis (os sites de
      manuais bloqueiam acesso automático); as faixas dos controles são as marcações do painel (a vista frontal da
      Behringer), o funcionamento de cada seção estimado e escrito no código: entrada (ganho 10–60 dB mic, ±12 linha;
      LO CUT 2ª ordem 15–380 Hz; Ø; os 4580 até +21 dBu), expansor RMS (até 1:4, GATE 1:20), emulação de válvula
      (saturação assimétrica na banda acima do TUNING ou em tudo), compressor óptico (3:1 joelho suave, HARD 10:1,
      ataque 10 ou 1 ms, release em dois estágios 60 ms–1,5 s, OUTPUT, ENHANCER como prateleira dinâmica), EQ de voz
      (WARMTH no TUNING, PRESENCE em 3,5 kHz, ABSENCE corte estreito, BREATH prateleira em 10 kHz), de-esser
      (prateleira dinâmica no CUT FREQ), MASTER; todos os LEDs. Plugin `vx2000`, painel 1U da vista frontal
- [x] Behringer Autocom Pro MDX1400 (09/12), por equações: nem esquema nem especificações acessíveis; as faixas
      são as marcações do painel (a vista frontal da Behringer), o funcionamento estimado e escrito no código: por
      canal, expansor/gate (THRESHOLD OFF a +10 dB, 1:4, release FAST/SLOW), compressor/limitador (THRESHOLD -40 a
      +20, RATIO 1:1 a ∞:1 pelas marcas do botão, INTERACTIVE como joelho suave de 10 dB, ATTACK 0,1–200 ms,
      RELEASE 0,05–4 s ou AUTO pelo programa, SC FILTER passa-altas em 150 Hz no detector, OUTPUT ±20), enhancer
      (PROCESS: harmônicos da banda acima de 3 kHz), IN/OUT, I/O METER; COUPLE (o canal 2 segue o 1, redução
      comum). SC EXT/SC MON desenhados mas parados (sem side chain). Plugin `mdx1400`, painel 1U da vista frontal
- [x] API 550A (3 bandas) e 550B (4 bandas) (14/12): ids `api550a` e `api550b`, um motor (`analog::api550`) e dois plugins.
  Parâmetros do painel: por banda `…Frequency` (índice da chave, 0 a 6 nas duas), `…Gain` (dB nos passos do
  painel: 0, ±2, ±4, ±6, ±9, ±12; um valor no meio vai para o passo mais próximo) e, na primeira e na última banda,
  `lowShelf`/`highShelf` (PEAK/SHELF); a 550A tem ainda `bandPass` (o filtro passa-faixa de 50 Hz a 15 kHz); `in`
  (IN/OUT, liga; fora = fio). 550A: `lowFrequency` `lowGain` `lowShelf`, `midFrequency` `midGain`, `highFrequency`
  `highGain` `highShelf`, `bandPass`, `in`. 550B: `lowFrequency` `lowGain` `lowShelf`, `lowMidFrequency` `lowMidGain`,
  `highMidFrequency` `highMidGain`, `highFrequency` `highGain` `highShelf`, `in`. Campos `unit` e `reference` como os
  outros. Mono ou par estéreo casado.
    - Fontes (o que se leu e o que não): da API (folhetos `br550a.pdf` e `550b` do apiaudio.com) vêm: reciprocidade, "Proportional
      Q" (a largura de banda estreita nos extremos de reforço ou corte), o op-amp 2520, ±12 dB, 12 dB/oitava, as bandas 1
      e 3 (550A) e 1 e 4 (550B) com chave pico/prateleira, o filtro passa-faixa independente da 550A, e da 550B as
      frequências (grave 30, 40, 50, 100, 200, 300, 400 Hz; médio-grave 75, 150, 180, 240, 500, 700 Hz, 1 kHz; médio-agudo
      800, 1,5k, 3k, 5k, 8k, 10k, 12,5k; agudo 2,5k, 5k, 7k, 10k, 12,5k, 15k, 20 kHz), a entrada 18,5 kΩ, a saída abaixo de
      75 Ω, o clipping em +30 dBu a ±16 V, a resposta +0/-0,3 dB de 30 Hz a 20 kHz, o ruído < -98 dBu (20 Hz a 20 kHz) e a
      distorção máxima 0,07 % a +18 dBu. As frequências da 550A (CORRIGIDAS em 14/12: sete posições por banda, e não cinco) são as impressas no painel, na
      fotografia do fabricante (apiaudio.com, página da 550A, `api550a_apiaudio.jpg`): grave 30, 40, 50, 100, 200, 300,
      400 Hz; médio 0,2, 0,4, 0,6, 0,8, 1,5, 3, 5 kHz; agudo 2,5, 5, 7, 10, 12,5, 15, 20 kHz. A versão anterior vinha
      de um resumo de busca da tabela do manual do plugin da UAD, que trazia só cinco por banda (50 a 400; 400 a 5k; 5k a
      15k): estava errada. Os índices 0 a 4 antigos viram, por `upgrade_a_1` (estado versão 1 para 2), grave 2 a 6, médio
      1, 3, 4, 5, 6, agudo 1 a 5; o padrão passou a grave 3 (100 Hz), médio 4 (1,5 kHz), agudo 3 (10 kHz). Os passos de
      ganho (2, 4, 6, 9, 12 dB) estão no painel da fotografia e conferem com a tabela da UAD: o folheto da API só diz
      "cinco passos de reforço" e "15 pontos". O ESQUEMA DA API NÃO
      SE ACHOU (não é publicado legível): a topologia é a da descrição (um 2520 inversor, cada banda um ramo LC
      comutado, em paralelo com o resistor de entrada para reforçar e com o de realimentação para cortar); os valores
      das peças são dedução nossa. Também nossos: o resistor de referência R de 1 kΩ, o ramo de pico L = 3R/ω₀ e C =
      1/(3Rω₀) (Q 4,5 a 12 dB, 0,7 a 2 dB), indutores de Q 40 no centro, a prateleira grave um L (0,8R/ω) e a aguda um C
      (1/(0,667Rω)) sem sobressinal (a API faz uma pequena corcova na prateleira: não igualado), o passa-faixa como Butterworth de 2ª ordem
      (12 dB/oitava, 50 Hz e 15 kHz), os 2520 como estágio de 5e5 V/V a 3 MHz, o inversor de saída ideal. A entrada
      balanceada de 18,5 kΩ e o transformador de entrada/saída do console (o "2510" é um amplificador do console, não parte
      do módulo 550) não estão: o módulo 550 não tem transformador, e a entrada é de tensão.
    - Circuito: `spice/api550a.cir` e `spice/api550b.cir` (geradas por um script; refs ngspice em `spice/refs/`, casos
      `api550a` (grave 100 Hz pico +12 dB: -124 dB abaixo do pico, 11,9 V) e `api550b` (médio-agudo 3 kHz -12 dB com o agudo 10 kHz
      +6 dB, as duas bandas no mesmo amplificador: -95 dB abaixo do pico, 0,77 V) em `spice_ab.rs`). O 2520 em dois estágios: um
      de 5 mS em 20 kΩ cujos diodos antiparalelos (IS 3e-10) tiram o ganho de laço com o nível (a distorção "gentil
      sob esforço" que a API descreve), outro de 100 MΩ com o polo de 3 MHz; diodos no limite de ±16 V.
    - Equações (o que toca): o ganho das bandas é `(1 + soma dos reforços)/(1 + soma dos cortes)` com cada ramo `R/Zb` um
      biquad (bilinear a 4x a taxa, pré-distorcido no centro), o laço sem atraso resolvido algebricamente (um reforço
      olha a entrada, um corte a saída): as bandas se falam pelo amplificador comum, não em cascata. Passos exatos: o
      resistor série do ramo vale `R/(G-1)` (a resistência do indutor incluída), por isso o Q segue o ganho. Depois o
      limite do 2520, `v/(1+(|v|/16)^8)^(1/8)` ajustado à curva do circuito, o passa-faixa da 550A e o ruído -98 dBu.
      Tolerância por unidade: L e C de cada banda ±5 %.
    - Medidas (tests/api550.rs): equações contra o circuito sobre todas as posições (cada banda, cada frequência, +12 e -12
      dB, prateleiras): até 0,5 dB, até 0,8 dB nos picos de 15 a 20 kHz (os dois discretizados empenam o pico estreito); as
      combinações (reforços e cortes juntos) 0,5 dB; centro do pico na frequência marcada (4 %), ganho do centro igual ao
      passo (0,2 dB) em toda banda e frequência, reciprocidade exata (1e-6 dB), Q proporcional (a meio ganho em dB: 0,69
      a 2 dB, 1,39, 2,11, 3,23, 4,46 a 12; corte igual), prateleiras (+11,8 dB a uma década abaixo, 0,1 dB acima, 5 dB na
      frequência), passa-faixa (-16 dB a 20 Hz, -3 dB a 50 Hz e a 15 kHz), THD 0,034 % a +18 dBu (circuito 0,036 %; limite da
      folha 0,07 %), 40 V na entrada segura a 19,7 V, ruído -98,0 dBu, alinhamento +4 dBu = -18 dBFS.
    - Custo: 0,33 % de um núcleo parado, 0,70 % com todas as bandas ligadas, estéreo a 48 kHz (`tests/api550_bench.rs`).
    - Face: `panels/api550.rs`, arte em `assets-src/api550/faceplate.py` (vetor, ImageMagick). O módulo real é alto e
      estreito (1,5 pol x 5,25 pol, uma vaga da série 500); por decisão do usuário ele é desenhado na horizontal, como
      uma pessoa o poria num painel largo e baixo: Full x 2U (760 x 140 px), as duas unidades do mesmo tamanho, as bandas
      da esquerda para a direita. Por banda um seletor de FREQ (botão com as frequências impressas em volta, posições
      uniformes) e um botão GAIN (13 posições de -12 a +12 em passos de 2; o plugin arredonda para 0, 2, 4, 6, 9, 12,
      então 8 e 10 dão ambos 9 dB: a unidade real tem 11 posições); alavanca SHELF/PEAK nas bandas de baixo e de cima,
      alavanca BAND PASS (só na 550A) e botão IN com lâmpada. Sem medidor e sem verso (o módulo não tem). Fontes:
      apiaudio.com (páginas da 550A e 550B: dimensões, frequências, controles). NENHUMA fotografia de licença livre da
      frente do módulo se achou (no Commons só fotos de rack de longe, sem licença confirmada), então nada foi copiado
      nem traçado: a cor da placa (azul API), as capas pretas dos botões e a disposição das legendas são leitura nossa,
      não medida. Não igualado: os botões reais são CONCÊNTRICOS (frequência e ganho no mesmo eixo); aqui são dois botões
      separados por banda (decisão do usuário; cada escala fica legível); a cor e o tipo dos botões e a lâmpada do IN não
      foram conferidos com uma foto. "API" e os nomes são texto gravado, não o logotipo.
    - Não igualado: a THD do circuito sobe mais depressa que a do limite estático (1,2 % a 12 V na saída contra 0,43 %; 3,6 contra
      1,3 a 14 V; 6,2 contra 3,1 a 16 V), porque no circuito vem do ganho de laço e depende da frequência; o nível fica a 0,1 dB
      até 16 V; acima o circuito satura mais cedo e mais mole (1,2 dB a 30 V). A corcova da prateleira, a entrada bridging de
      18,5 kΩ, a fase (o circuito e as equações não invertem), as larguras reais da API (o Q de 4,5 a 12 dB é nosso), os
      passos de ganho da 550B (os da 550A), os dois passa-faixa em um filtro só: nada disso se pôde medir sem o esquema.
- [x] API 560, equalizador gráfico de 10 bandas (14/12): id `api560`; parâmetros `g31`, `g63`, `g125`, `g250`, `g500`,
  `g1k`, `g2k`, `g4k`, `g8k`, `g16k` (cursores em dB, -12 a +12, 0) e `in` (IN/OUT, liga; fora = bypass silencioso, 10 ms
  de fusão); campos `unit` e `reference` como os outros. Mono ou par estéreo casado.
    - Fontes (o que se leu e o que não): da API (apiaudio.com, "560 Graphic EQ in detail") vêm as especificações: bandas
      de oitava em 31, 63, 125, 250, 500 Hz e 1, 2, 4, 8, 16 kHz, ±12 dB, "Proportional Q" (larga nos ajustes pequenos,
      estreita nos grandes, igual em corte e reforço), 12 dB/oitava nos extremos, entrada 20 kΩ balanceada, saída abaixo
      de 85 Ω, op-amp 2520 e transformador de saída próprio, clipping acima de +28 dBu, THD máximo 0,05 % a +20 dBu,
      ruído -95 dBu (EQ fora) e -90 dBu (EQ dentro), resposta +0/-0,25 dB de 30 Hz a 20 kHz. O ESQUEMA NÃO SE ACHOU (a
      API não o publica; os desenhos de 1969 não estão na rede; a página do GroupDIY "API 560 Schematic??" recusou o
      acesso): a topologia é reconstruída pela descrição e pela família do circuito (o gráfico clássico de ressonadores
      L-C em série): o 2520 inversor (R1 de entrada e R2 de realimentação de 10 kΩ), cada cursor (10 kΩ) da entrada à
      saída do 2520 com o contato ligado por um ressonador série (R, L com a sua resistência, C) ao nó somador. No meio o
      ressonador puxa igual da entrada e da saída e nada faz; para cima soma à condutância da entrada (reforço), para
      baixo à da realimentação (corte): o corte é exatamente o inverso do reforço. A resistência do próprio contato
      amortece o laço, e é isso que dá o Q proporcional. Dedução nossa: o R de cada ressonador (1,3 kΩ com a resistência do
      indutor: 60 Ω vezes a raiz dos henries, como na MEQ-5), o Q de 2,4 (escolhidos para um cursor no fim do curso, os
      outros no meio, dar +12,5 dB numa oitava de largura a meio ganho), L e C dali, o estágio de entrada balanceado (não
      desenhado: uma entrada unitária), o transformador (1,5 H de magnetização, 1:1, 0,05 % de dispersão, carga de 10 kΩ,
      sem saturação do núcleo), o 2520 como estágio de 100 dB e 10 MHz.
    - Circuito: `spice/api560.cir` (ref ngspice em `spice/refs/api560.f32`, caso `api560` em `spice_ab.rs`: -118 dB
      abaixo do pico, cursores de 1 kHz em +12 e de 250 Hz em -12).
    - Equações (o que toca): o 2520 ideal resolve em forma fechada, `Vout = -(Gin Vin + sum I_k) / Gf`, com
      `I_k = F_k (Ga_k Vin + Gb_k Vout)` e `F_k = 1/(1 + G_k Z_k)` um passa-faixa por banda: dez biquads (bilineares,
      pré-distorcidos no centro da banda, a 4x a taxa atrás de filtros de meia banda) cuja laço sem atraso se resolve
      algebricamente; as bandas só se falam pela soma e pela saída, o que dá a interação entre vizinhas. Depois: o canto
      grave do transformador (4,2 Hz), o limite suave do 2520 (u/(1+u^6)^(1/6), tabela, a +28 dBu; THD 0,023 % a
      +20 dBu) e o ruído nos níveis da API. As marcas em dB dos cursores são o que a rede toda dá (o cursor sozinho, os
      outros no meio: leva em conta a carga dos vizinhos). Tolerância por unidade: L e C ±2 %, resistores ±1 %.
    - Medidas (tests/api560.rs): resposta plana (menos de 0,1 dB), +-12 dB no centro de cada banda (0,3 dB), pico a
      menos de 0,1 oitava do centro, marcas de -9 a +10 dB (0,3 dB), Q proporcional (largura a meio ganho 1,58 oitava a
      3 dB, 1,37 a 6, 1,00 a 12; reforço e corte iguais), interação (duas vizinhas a +12 dão mais de 3 dB a mais entre
      elas), equações contra o circuito até 0,16 dB (contínuo) e o filtro tocado até 0,3 dB até 12,5 kHz e 1,1 dB acima
      (extremos como todos a -12), canto de 30 Hz (-0,09 dB), ruído -90,0/-95,0 dBu, clip em +28 dBu.
    - Custo: 0,72 % de um núcleo, estéreo a 48 kHz (`tests/api560_bench.rs`).
    - Face: `assets-src/api560/faceplate.py`, `panels/api560.rs`; 2U largura inteira (760 x 140), o módulo da série 500
      (1,5 x 5,25 pol.) deitado por decisão do usuário: dez cursores verticais da esquerda para a direita (31 Hz a
      16 kHz, escala +12/+6/0/-6/-12 dB), chave IN com luz à direita; os cursores ligam em `g31`..`g16k` e a chave em
      `in`. Fontes: só a descrição da API (apiaudio.com); não se achou foto nem desenho livre da face do 560 (Commons
      não tem), então cor da chapa, estilo dos botões e posição exata das legendas NÃO são medidos da unidade; nada
      traçado de foto.
    - Não igualado: o 2520 e o transformador de saída são só o que a especificação diz (sem não linearidade do circuito;
      o limite e o THD vêm da especificação), sem saturação do núcleo; a mesma incerteza do esquema vale para valores,
      curvas dos cursores (a marcação "resolução melhor em ±4 dB" da API não se reproduz: o cursor é calibrado em dB) e
      larguras.
- [x] Neve 1073 e 1084 (14/12: o módulo de canal, microfone/linha com EQ LC; ids `neve1073` e `neve1084`, um motor
      (`analog::neve1073`, `Model::{N1073, N1084}`) com dois jogos de parâmetros e dois plugins, nomes originais como os
      outros aparelhos: "Neve 1073", "Neve 1084").
    - Fontes. Manual AMS Neve "1073 & 1084 User Manual", issue 5 (archive.org): entradas de microfone (300/1200 Ω, +20 a
      +80 dB em passos de 5) e de linha (10 kΩ, +20 a -10 dB), EQ, filtros, máximo >+26 dBu em 600 Ω, saída de 75 Ω, THD
      até 0,07 % de 50 Hz a 10 kHz a +20 dBu, ±0,5 dB de 20 Hz a 20 kHz e -3 dB em 40 kHz, ruído abaixo de -83 dBu, EIN
      melhor que -125 dBu a 60 dB; "1073 fullpak" (archive.org: só os títulos das placas BA283, BA284, BA211, B182 e as
      listas de peças truncadas, nenhum valor de EQ legível); o desenho da placa BA284 (Ben Mook: só a trilha, sem
      esquema). Os valores do EQ vêm do clone "Nyan 1073 EQ" (R.-A. Vettel, CC BY-SA 4.0; esquema KiCad e LTspice):
      a topologia e todos os resistores e capacitores, as indutâncias e resistências de enrolamento que ele toma das
      tabelas de indutores EQ da Sowter (mid: 2 H/85 Ω, 1,1 H/59, 450 mH/35, 200 mH/32 nas três frequências altas; filtro:
      10 H/1 k, 7 H/800, 3 H/490, 1,3 H/310). O clone troca os indutores por girators; o circuito de referência tem os
      indutores de volta. Os amplificadores do EQ (três BC184C cada na BA284; só o desenho da placa é público) são
      amplificadores inversores de ganho 1e5 e GBW de 10 MHz (transcondutância em 50 Ω com polo dominante).
    - Lido de esquema (do clone): a rede HF (R 620, C 22 n, pot 10 k, C 15 n), a LF de Baxandall (6,8 k, pot 50 k, 12 k,
      capacitores 200/100/47/15 n ao 12 k de retorno), o pico do mid (6,8 k, 8,2 k, 2,7 k, C 100 n a 2,42 n, pot 10 k), o
      filtro (C série, L em paralelo, C série; fonte 1,2 k, carga 5,1 k, a terminação de 5 k do manual).
    - Deduzido por nós: os passos do 1084 que o 1073 não tem (HF em 10/16 kHz: os três capacitores do HF escalados por
      12 k/f; HPF em 45/70/360 Hz: L e C do filtro escalados pela razão dos passos do clone; o LPF de 18 dB/oitava em 6 a
      18 kHz do 1084: Butterworth de 3ª ordem, o manual não dá o circuito; o "High Q": a resistência série do tanque (2,7
      k) a 20 %, com o curso do pot refeito para o mesmo pico; o ±12 dB: o curso do pot); os limites de cada ponta do
      curso dos pots (os do clone vão até o fim e dão 18,4 dB na LF, 17,2 na HF e 19,4 no mid; o painel marca ±16/±16/±18:
      o curso é calibrado para que a marca do fim seja o que o circuito dá lá; a HF no ganho a 12 kHz, a LF no platô, o mid
      no pico, por forma fechada); os transformadores (a Marinair não publica: lei do núcleo do motor, Lm 10 H, PHIS 0,05
      V s na entrada de microfone com 250 Ω; 20 H/0,25 na de linha com 600 Ω; 5 H/0,30 na saída com 75 Ω; a 3ª harmônica
      sobe para os graves como o ferro faz: 0,001 % a 200 Hz, 0,07 % a 50 Hz, 0,56 % a 25 Hz com 3 V no de microfone);
      os estágios classe A (limite suave x/(1+(x/L)^8)^(1/8), L 31 V no positivo e 28 V no negativo, ajustados ao manual,
      não a um circuito: não há esquema legível das BA283/BA284); a carga de 200 Ω que a chave de impedância faz no
      microfone (1200 Ω: -1,3 dB, 300 Ω: -4,4 dB); ruído (EIN -125 dBu a qualquer ganho; piso de saída -83 dBu).
    - O 1084 não tem "4 bandas": o manual (issue 5) dá três bandas (HF 10/12/16 kHz, mid 0,36 a 7,2 kHz com ±12/±18 dB e
      High Q, LF 35/60/110/220 Hz) mais HPF 45/70/160/360 Hz e LPF 18 dB/oitava 6/8/10/14/18 kHz. O 1073: HF fixa em
      12 kHz, mid ±18 dB de Q fixo, HPF 50/80/160/300 Hz, sem LPF.
    - Circuito: `spice/neve1073-eq.cir` (EQ e filtro, a cadeia toda de uma vez; chaves como resistores) e
      `spice/neve1073-transformer.cir` (o núcleo); refs ngspice `refs/neve1073-eq.f32`, `-eq-low.f32`, `-transformer.f32`
      (casos em `spice_ab.rs`): -125,1, -141,0 e -138,5 dB abaixo do pico. (O `spice_ab.rs` agora aceita
      `LM_NGSPICE=<parte do nome>` para refazer só as referências de um aparelho.)
    - Equações (o que toca): o `AmpNet`/`AmpFilter` do `analog::neve1073` resolvem a rede com amplificadores ideais
      (o nó inversor é terra virtual nas equações nodais) em espaço de estados a 4x a taxa: estágio A (HF e LF, 7 estados),
      estágio B (mid, 3) e o filtro (3); a perda de 1,2 k/5,1 k e o ganho dos amplificadores em 1 kHz são divididos (cada
      passo de ganho é exato). Tolerância por unidade: L e C ±5 % em três grupos (como a MEQ-5).
    - Medidas (`tests/neve1073.rs`): equações contra o circuito até 0,05 dB (10 casos; o pior, o HPF de 300 Hz, 0,33 dB
      pelo empenamento da bilinear em 192 kHz do circuito); HF +16,1/-17,1 dB em 12 kHz, LF platô +16,0 a +16,7 dB nos
      quatro passos, mid +18,0 dB no pico dos seis passos (pico a menos de 8 % da frequência marcada); HPF a -3 dB em 39,
      64, 136 e 271 Hz para os passos de 50, 80, 160 e 300 (o clone: o manual não diz se é -3 dB), 15 a 18 dB/oitava
      acima do fim da banda de passagem; ganho do microfone e da linha em cada passo dentro de 0,02 dB; EQ fora plano
      a 0,32 dB de 20 Hz a 20 kHz e -3,01 dB em 40 kHz; THD a +20 dBu: 0,062 % a 50 Hz, 0,008 % a 100 Hz, 0,002 % de 1 a
      10 kHz (o manual: no máximo 0,07 %), +26 dBu passa com 0,5 %; ruído de linha -82,6 dBu (o manual: -83 em 22 kHz)
      e EIN -125,1 dBu a 60 dB; o núcleo do transformador contra o motor de circuito (o mesmo núcleo: 1e-10 V).
    - Custo: 2,4 a 2,7 % de um núcleo, estéreo a 48 kHz (a máquina carregada; `tests/neve1073.rs` `cost`).
    - Chave LOW LATENCY (15/12; campo `lowLatency`, `off` por padrão, estado versão 2; vale para o 1073 e o 1084): ligada, a
      cadeia não linear roda a 2x a taxa em vez de 4x (um só estágio de meia banda): latência 5 quadros (0,10 ms) em vez de
      6 (0,125 ms), conferida com um impulso; CPU 0,9 a 1,05 % em vez de 2,1 a 2,4 % de um núcleo (estéreo, 48 kHz, 2,3x
      menos). Perda medida (`tests/neve1073.rs`, `low_latency_*`): linha limpa, ganho dentro de 0,003 dB até 10 kHz,
      -0,04 dB em 15 kHz, -0,09 dB em 18 kHz, resíduo (tudo que não é o tom) -98 dB nos dois modos; com +20 dB de ganho
      (saturando) o 15 kHz perde 0,25 dB e o resíduo sobe de -60 para -40 dB (o aliasing do limite suave e dos núcleos),
      10 kHz -0,06 dB e -34,6 para -33,6 dB. Desligada o som é idêntico bit a bit ao anterior. Mudar a chave sob som troca
      as unidades com um fade de 10 ms (as duas estruturas não trocam memória). Falta a chave na face
      (`panels/neve1073.rs`, `panels/neve1084.rs`).
    - Parâmetros do plugin: `source` (0 microfone, 1 linha), `micGain` (0 a 12: +20 a +80 dB), `lineGain` (0 a 6: -10 a +20
      dB), `micImpedance` (0 300 Ω, 1 1200 Ω), `eqIn`, `highGain`/`lowGain` (-16 a +16 dB), `midGain` (-18 a +18),
      `lowFrequency` (0 a 3), `midFrequency` (0 a 5), `highPass` (0 desligado, 1 a 4), `phase`, `output` (-40 a 0 dB); o 1084
      acrescenta `highFrequency` (0 a 2), `midRange` (0 ±18, 1 ±12), `midQ` e `lowPass` (0 desligado, 1 a 5). Estado
      versão 1, mais `unit` e `reference`. Fora do `ALL`.
    - Não igualado: os estágios de transistores (misturador/linha BA283 e os amplificadores da BA284), os transformadores
      da Marinair e os passos extras do 1084 (LPF, High Q, passos de HF e HPF) não têm esquema legível: são só o que o
      manual diz, sem circuito de referência próprio (a não linearidade vem do manual e do núcleo, o resto é o esquema do
      clone); a LF/HF/mid do clone dá 1,4 a 2,4 dB a mais no fim do curso do que o manual (o curso foi calibrado); o HPF
      do clone cai um pouco mais cedo que as marcas.
    - Face (14/12): painel fiel do módulo na posição horizontal (o 1073 e o 1084 do manual "1073 & 1084 User Manual",
      issue 5, AMS Neve, archive.org `neve_Neve_1073_1084_User_Manual_Issue5`, folhas de recall das págs. 10 e 12, e o
      manual do 1073N issue 1.4 do ams-neve.com para o tamanho 45 x 222 mm e a disposição horizontal): `assets-src/neve1073/faceplate.py`
      (um script para os dois), `panels/neve1073.rs`, `panels/neve1084.rs`, `neve73.rs` (botões). Half x 1U (380 x 70).
      Medido das folhas (sem foto, sem logotipo; só o texto "NEVE" gravado): posições dos botões ao longo do módulo,
      os pontos de cada anel (a cada 15 graus), as legendas, os símbolos, os botões EQL/PHASE (e Hi-Q). Desenhado ao vivo:
      o botão de ganho (uma só roda de 13 passos de microfone e 7 de linha, `source` segue a posição), os anéis de
      frequência, os botões de ganho do EQ (zero embaixo, 240 graus), a asa do HPF, o botão único de HPF/LPF do 1084
      (um filtro por vez, como no aparelho; o plugin tem os dois independentes: com os dois ligados por automação a
      face mostra o HPF), EQL, PHASE e Hi-Q. Atrás (o botão de virar): impedância do microfone, nível de saída (o do
      fader do console no aparelho), a chave de faixa do médio do 1084 (interna no aparelho) e a unidade de referência.
      Não fiel / não confirmado: (1) as cores não estão nas folhas (são desenho de linhas): cinza nos botões internos e
      azul no HPF vêm de descrições de resenhas, o vermelho do ganho e a atribuição vermelho/azul dos anéis não foram
      confirmados por foto livre (nenhuma foto livre do módulo no Wikimedia Commons); (2) as distâncias ao longo do
      módulo são esticadas 9 % (1,64 px/mm contra 1,5) para as legendas não se tocarem; (3) o 1084 mostra 0.36 kHz
      (o manual: 0.36 no texto, 0.35 na folha); (4) o Hi-Q fica acima do anel (na folha, entre os anéis); (5) o botão de
      virar fica no lugar do furo redondo da parte de baixo; (6) as legendas têm 3 a 3,4 px (o tamanho real, 1:1 a 1,5 px/mm).

- [x] Neve 33609/J (limitador/compressor estéreo, 14/12)
  - Fontes: manual técnico da AMS Neve, 33609/J Technical Handbook 527-149 issue 3 (2002), do site
    barryrudolph.com/recall/manuals/neve33609.pdf: **lido do esquema** (desenho EX11475 issue 3, placa 11475, a imagem
    do PDF): todos os valores da placa (T2/T1/T3 só como blocos; o padrão R47 a R49, R11, a ponte de diodos D14 a D17, os
    seguidores J109 TR16/TR17 com TR3/TR4, RV1, o limitador TR6/TR10/TR11/TR7/TR12/TR13, o compressor TR2/TR15/TR5/TR8/TR9,
    TR1 e o divisor R36/RV2/R45/R29/D10, as fontes R42/R43/R44/R9); o amplificador 10640 pelo desenho do seu esquema
    (R1 a R8, C1 a C6, D1 a D4, TR1/TR2 BC441/BC461; o IC1 é um amplificador operacional de dois estágios com
    compensação nos pinos 5 e 8: modelado como um G com polo em 100 Hz e saída presa nos trilhos); a especificação (ruído,
    nível de limite +4 a +15 dBu, ataque rápido 2 ms e lento 4 ms, recuperação do limitador 50/100/200/800 ms e AUTO 1
    1500 ms, AUTO 2 3000 ms, recuperação do compressor 100/400/800/1500 ms e AUTO 1 800 ms, AUTO 2 1500 ms, a tabela de razões
    1,5/2/3/4/5(6):1 com a mudança de saída por 10 dB de entrada, make-up 0 a 20 dB, distorção, resposta 20 Hz a 20 kHz
    ±0,5 dB). **Dedução nossa** (o manual não desenha): os resistores das chaves do painel (limiar de compressão, razão,
    make-up, nível de limite, recuperações, redes AUTO: a razão e o limiar foram achados contra a tabela do manual, o nível
    de limite contra o nível de saída com +20 dBu na entrada, a recuperação como 2,2 constantes de tempo de C13/C14,
    AUTO como um resistor lento e um rápido atrás de diodo), os enrolamentos dos transformadores (T2 1:0,5, T1 1:2, T3 2:1
    subindo, indutâncias e dispersão para a resposta plana; as marcas -6/-31/-25/-8 dB do desenho conferem até o T3,
    que aqui dá -6 dB no amplificador), o zener D12/D13 como diodo mais bateria de 2,1 V, o RV5 a 25 k, RV2 a 2,5 k,
    RV4 a 100 Ω, RV1 no meio, os modelos dos transistores (o BF do MJE371 em 12, achado para a faixa de razões da tabela) e
    um resistor de 100 MΩ no nó de saída do amplificador (o ponto de operação CC do solver precisa de um caminho).
  - Circuito `spice/neve33609.cir` (um canal inteiro, ~130 elementos; `*@ exact` nas chaves), a 4x a taxa do host na
    referência (a 2x a malha do limitador oscila no motor), refs ngspice `refs/neve33609-audio.f32`, `-compress.f32`,
    `-limit.f32` (casos em `spice_ab.rs`; opções `SHUNTED`: ngspice só resolve o transitório com tolerâncias folgadas e
    um shunt de 1 TΩ nos nós): -51,0, -35,3 e -58,7 dB abaixo do pico (a malha de realimentação do compressor amplifica as
    diferenças entre os dois simuladores).
  - Equações (o que toca), `analog::neve33609`: ganho de áudio = UNITY x make-up x a ponte de diodos em função da tensão de
    controle (tabela medida no circuito, `neve33609_fit.rs`, gerada por `tests/neve33609_fit.rs`) com a saída limitada
    (22,7 V de pico); a linha de controle (TR9/TR13/TR1/divisor) como tabela de C13 e C14 contra a tensão de controle; o
    compressor como as equações das peças: o amplificador de limiar (1 + R/Rth vezes 0,5175 e a saturação de TR15, C5 como
    passa-altas), C7/R59/D1 prendendo os picos negativos contra TR5 (nó resolvido por Newton, exponencial de TR5), a rede
    de razão (zener + 4 diodos + R26 + chave contra R60) em tabela explícita, TR8 carregando C13 por R31, a recuperação
    para a referência D11; o limitador: o divisor R39 e a chave, o separador de fase e o retificador (ganho 6,0 e
    deslocamento 0,30 V do circuito), TR11/TR7/D9 em tabela do circuito, TR12 carregando C14 por R28 (mais R30 no lento).
    Estéreo: a chave STEREO (RL3) liga as linhas de controle: aqui vale a maior das duas. Ruído -75 dBu (-55 dBu com o
    make-up em 20 dB).
  - Medidas (`tests/neve33609.rs`): tabela de razões do manual (mudança da saída por +10 dB, limiar -20): 6,83 / 5,10 /
    3,34 / 2,24 / 1,30 dB (manual 6,5/5/3,5 ±1, 2,5/1,5 ±0,5); make-up 0, 5, 10, 20 dB dentro de 0,1 dB; limiar do
    compressor (1 dB de redução) a 1 dB do marcado de -20 a +10; nível de limite com +20 dBu na entrada: 4,2 / 7,9 / 14,4
    dBu para as marcas +4 / +8 / +15; recuperações dentro de 5 % (2,2 constantes de tempo); AUTO cai rápido enquanto a
    redução é funda e devagar no fim; resposta do circuito 20 Hz a 20 kHz dentro de 0,26 dB; equações contra o circuito
    (6 pontos, 2:1 em -20 e limite +8): até 0,31 dB; ruído -74,2 e -54,2 dBu.
  - Custo: 1,6 a 1,7 % de um núcleo, estéreo a 48 kHz, compressor e limitador ligados (`tests/neve33609.rs` `cost`; a
    máquina carregada chegou a 3,7 %).
  - Chave LOW LATENCY (15/12; campo `lowLatency`, `off` por padrão, estado versão 2): ligada, a exponencial da ponte vira
    tabela (4x a resolução do ajuste, em ganho), o limite suave do estágio de saída usa raízes, o Newton do detector cai
    de 4 para 3 passos e o índice da rede de razão sai da tensão da junção (sem exp nem log). Latência 0 nos dois modos
    (o aparelho não tem filtro que atrase). CPU 1,0 % em vez de 1,8 a 2,3 % de um núcleo (estéreo, 48 kHz; só o DSP,
    `process`: 2,0x mais rápido). Perda medida (compressor 3:1, limitador ligado, degraus de -26 a -6 dBFS): erro da
    saída -59,5 dB (ESR) contra o modo exato, o pior desvio instantâneo da redução 0,15 dB (nos ataques), no regime
    0,01 a 0,02 dB; nível assentado de -30 a 0 dBFS igual a 0,001 dB. Desligada é idêntica bit a bit. O estado é o mesmo
    nos dois modos: trocar a chave não faz clique. Falta a chave na face (`panels/neve33609.rs`).
  - Parâmetros do plugin `neve33609` (por canal, o segundo com sufixo `2`): `c_threshold` (0 a 15: -20 a +10 dBu de 2 em 2;
    10), `c_ratio` (0 a 4: 1,5, 2, 3, 4, 6; 1), `c_recovery` (0 a 5: 100, 400, 800, 1500 ms, AUTO 1, AUTO 2; 1), `c_gain`
    (0 a 20 dB; 0), `c_in` (ligado), `l_threshold` (0 a 11: +4 a +15 dBu; 4 = +8), `l_recovery` (0 a 5: 50, 100, 200,
    800 ms, AUTO 1, AUTO 2; 1), `l_attack` (0 lento, 1 rápido), `l_in` (desligado); `stereo` (ligado), `bypass`. Estado
    versão 1, mais `unit` e `reference`. Fora do `ALL`.
  - Face: 2U cheio (760 x 140), `panels/neve33609.rs` e `assets-src/neve33609/faceplate.py`, desenhada em vetor a partir do
    diagrama do painel frontal do próprio fabricante (a "Recall Sheet", página 24 do mesmo handbook 527-149 issue 3, da
    AMS Neve; sem fotografia): as duas linhas de canal (LIMIT: threshold dBu em 12 posições +4 a +15, recovery ms em 6,
    LIMIT IN, attack fast/slow; COMPRESS: threshold dBu em 16 posições -20 a +10, recovery ms em 6 com α1/α2, gain,
    ratio em 5 posições 1.5:1 a 6:1, COMPRESS IN), as chaves iluminadas BY PASS/IN e MONO/STEREO (`bypass`, `stereo`),
    os dois medidores gain reduction 0 a 20 db escalonados e as chaves EXT/INT e POWER; os cursos de cada botão e os
    ângulos da escala foram medidos do diagrama. Ao vivo: os botões, os balancins, as chaves iluminadas e as duas agulhas
    (a redução de ganho de cada canal do quadro, com a balística de um medidor de bobina móvel; os quadrados médios do
    quadro não têm medidor no aparelho). Não fiel: a cor e o acabamento da placa (cinza escuro, escolha nossa, não
    conferida com foto do /J) e o logotipo da Neve (só o nome gravado em texto); EXT/INT e POWER não têm parâmetro e são
    arte fixa (INT e POWER acesos); os botões são nossos (capa escura de borda serrilhada com marca branca), o aparelho
    tem botões de outro desenho.
  - Não igualado: a razão do limitador (manual: 0,1 ±0,1 dB para +10 dB de entrada; aqui 1,6 dB por 10 dB com o limite em
    +8: a malha do circuito tem menos ganho que a do aparelho); o ataque do limitador (manual 2 ±1 ms rápido, 4 ±1 ms
    lento: o circuito dá 4 e 9 ms, as equações 5 e 10); o desenho não traz as chaves do painel nem os enrolamentos (acima);
    a resposta em frequência e a distorção (0,075 %/0,2 %/0,45 %) do circuito não foram medidas contra o manual além da
    resposta plana; a proteção de saída do 10640 (D3/D4 e os resistores de 3,3 Ω com o limite de corrente) não está no
    circuito; o ganho do estágio do limiar do compressor tem um fator achado (0,5175) e uma saturação (74 para 56 de ganho
    até +10 dBu na entrada) em vez de equações do estágio de TR2/TR15; a ligação estéreo vale a maior das duas linhas
    (o aparelho soma as correntes de TR1 nos dois divisores) e não foi confrontada com um circuito de dois canais.

## Chave LOW LATENCY: phaser e bassdrive (efeitos, 15/12)

Campo `lowLatency` (`off`/`on`, `off` por padrão; estado versão 2, a versão 1 sobe com `off`). Desligada o som é idêntico
bit a bit ao de antes. Mudar a chave sob som troca o processador (as conversões diferem) e o motor faz o fade da troca.
Faltam as chaves nas faces (`panels/rack/phaser.rs` e `panels/rack/bassdrive.rs`).

- **phaser** (KELVARD PS-12): ligada, a cadeia roda à taxa do motor em vez de 2x (sem o par de meia banda) e só as células
  até a derivação ouvida são calculadas. Latência 0 em vez de 4 quadros (0,083 ms; medida pela fase 300/600 Hz: 0,42 e
  4,17); CPU 0,6 a 1,3 % em vez de 2,4 % de um núcleo (estéreo, 48 kHz). Perda (varredura parada, MIX 100 %, tom
  -12 dBFS): ganho -0,006 dB; resíduo (harmônicas das células dobradas) igual até 3 kHz, 6 kHz -49,5 contra -46,9 dB,
  10 kHz -49 contra -58 dB, 15 kHz -32,5 contra -70 dB; com DRIVE 18 dB e sinal quente o 200 Hz muda 1,3 dB; com
  realimentação de 70 % o atraso de uma amostra do laço dobra: 8 estágios, o ganho muda +1,4 dB em 10 kHz e -4,5 dB em
  15 kHz.
- **bassdrive** (ROADWORTHY BD-3): ligada, os formatadores rodam a 2x (e o lado seco, para ficar alinhado) em vez de 8x.
  Latência anunciada 6 em vez de 8 quadros (o pico do clique nos cortes padrão: 6 e 8; nos cortes extremos 4 a 8 contra
  8 a 9; o all-pass do divisor é a maior parte); CPU 0,9 % em vez de 2,0 % de um núcleo (estéreo, 48 kHz). Perda (DRIVE
  30 dB nas bandas 2 e 3, tom -10 dBFS): ganho até 0,12 dB (3 kHz), resíduo (as harmônicas do formatador mais o que
  dobra) igual a 0,5 dB até 6 kHz; 10 kHz -14,5 contra -31 dB e 15 kHz -12 contra -27 dB (tubo/transistor; fuzz -14 contra
  -26 e -11 contra -24).

## Chave LOW LATENCY: limitadores, clipper, maximizer, polish e pitchfamily (efeitos, 15/12)

Campo `lowLatency` (`off`/`on`, `off` por padrão; estado com a versão seguinte, a anterior sobe com `off`; fixture
`v<N>-before-low-latency.json` de cada um). Desligada o som é idêntico bit a bit ao de antes (hashes de 2 s de saída, 19
casos, iguais antes e depois; e `off_is_the_state_without_the_field` em `tests/low_latency.rs`). Trocar a chave sob som
refaz o processador sem herdar a memória (`no_adopt`): o motor troca com a cauda do antigo. Medidas em
`crates/lm-plugins-effects/tests/low_latency.rs` (latência pelo clique, perda afirmada com margem; `LM_LL_CPU=1` imprime a
CPU). Faltam as chaves nas faces (`panels/rack/maximizer.rs`, `peaklimiter.rs`, `polish.rs`, `pitchfamily.rs`; os da Calf
(`calf-limiter`, `calf-multibandlimiter`, `calf-sidechainlimiter`, `calf-psyclipper`) têm a face de `panels/calf`, feita do XML do Calf: a chave é um campo a mais ali).
CPU em % de um núcleo, estéreo (mono no pitchfamily), 48 kHz, o menor de 8 corridas de 1 s (a máquina é compartilhada).

- **calf-limiter, calf-multibandlimiter, calf-sidechainlimiter**: ligada, o lookahead é no máximo 2 ms (o botão Lookahead
  vale até 2) e a sobreamostragem fica em 1x. Latência no padrão (lookahead 5, 4 e 4 ms): 239 -> 95, 383 -> 191 e
  383 -> 191 quadros (4,98 -> 1,98 ms; 7,98 -> 3,98 ms); com sobreamostragem 2x e 4x a de antes sobe 1 a 2 quadros e a de
  agora não muda. CPU: igual com 1x (0,12 / 0,80 / 0,87 %); com 2x cai 0,23 -> 0,12 %, 1,15 -> 0,80 % e 1,77 -> 0,88 %.
  Perda: o ganho chega ao limite em 2 ms, não em 4 ou 5: um grave quente (80 Hz, 1,5 de pico contra limite 0,5) tem
  distorção -49,9 contra -60,8 dB (limitador) e -27,0 contra -54,8 dB (multibanda e sidechain; com pico 0,9: -31 contra
  -59,5 dB). Abaixo de uns 2,5 ms o limitador não alcança a descida antes do pico de um grave e recorta (o limite de
  saída vale em ambos); a 3 ms o multibanda com pico 0,9 volta a -57 dB (e com 1,5 a -34 dB) e a latência fica em 287. Sem sobreamostragem os picos entre
  amostras não são vistos (a saída continua presa ao Limit).
- **maximizer**: ligada, o modo lookahead olha 4 pedaços de 0,5 ms (2 ms, não 5), o scaling corta a janela em 1/160 s
  (300 amostras, não 600) e o estágio de true peak interpola com 6 pontas e olha 3 amostras (6, não 12). Latência:
  lookahead 252 -> 102 (5,25 -> 2,13 ms), scaling 612 -> 306, hard 12 -> 6. CPU 0,20 -> 0,16 % (lookahead sem true peak;
  com true peak igual, 0,19 %). Perda: o true peak passa o teto em 0,079 dB, não 0,038 dB (seno a 0,3 da taxa, 1,3 de
  pico); grave quente de 80 Hz no lookahead -35,9 contra -48,8 dB; um 50 Hz limitado no scaling -17,4 contra -22,2 dB
  (meio ciclo maior que a janela). O satan (latência 15 no máximo) e o hard clip ficaram como estavam.
- **peaklimiter** (ALDERCOTT PL-9): ligada, o detector tem 32 pontas (16 amostras de atraso, não 32), o half-band do
  estágio de caráter 16 pontas por lado (16 de atraso, não 24) e o lookahead 1 ms (48, não 72). Latência 96 -> 64 quadros
  (2,00 -> 1,33 ms) nos três caráteres. CPU: clean 0,44 -> 0,29 %, fet 0,43 -> 0,38 %. Perda: quase nada nas medidas: true
  peak de 15 kHz +0,010 dB nos dois, de 19,3 kHz +0,034 contra -0,131 dB do teto; resto de um 15 kHz no diodo -18,2 contra
  -18,8 dB e de um 1 kHz no FET -17,1 nos dois; ganho de um 18 kHz pequeno no FET -0,003 contra -0,054 dB; grave quente de
  80 Hz -91,1 dB nos dois (o hold de 16 ms segura).
- **polish** (NORTHGATE Q-1): o mesmo detector e half-band do peaklimiter (mais um half-band por banda e por lado). Latência
  96 -> 64 quadros; o clique a 0 % é a árvore all-pass atrasada exatamente a latência (teste). CPU 1,13 a 1,19 -> 1,07 a
  1,13 % (a máquina estava com carga 14 a 21: a diferença está dentro do ruído; o custo é dos filtros e do tanh). Perda:
  ESR da saída ligada contra a desligada (alinhadas, 60 %) -41,2, -41,4 e -42,7 dB (punch, bright, loud); o muro de -1
  dBTP vale nos dois; resto de um 15 kHz no bright -20,2 contra -20,0 dB. A fase grave da árvore (group delay de 300
  amostras em 55 Hz) é do crossover e não encurta.
- **calf-psyclipper**: ligada, o quadro tem metade (128 amostras a 48 kHz, sobreposição 32) e as rodadas valem no máximo 8.
  Latência 256 -> 128 (5,33 -> 2,67 ms). CPU 1,76 -> 1,36 % (só o quadro: 1,76 -> 1,65 %; as rodadas 10 -> 8 dão o resto).
  Perda: a máscara tem a metade da resolução (bins de 375 Hz) e o pico chega a 0,518 do Clip Level 0,5 (0,502 antes; com 5
  rodadas 0,612: por isso 8); ESR da saída contra a de antes -21,0 dB (a distorção moldada é outra).
- **pitchfamily**: ligada e conforme o modo: `granular` (padrão) lê o anel mais perto da cabeça de escrita, em idade média
  fixa de 2048 amostras (42,7 ms) em vez de `anel - profundidade` (6972 a +4 semitons, 145 ms; 4007 na oitava); o som é o
  mesmo (a mesma linha mais forte e o mesmo nível a +4, -5 e +7 st: 547,9 Hz -16,7 dB; 332,1 Hz -10,4 dB; 655,8 Hz
  -12,5 dB), mas o intervalo para cima fica em 7 semitons (profundidade <= 2045, 51 % da taxa); `phase` 2048 -> 1024
  pontos (atraso 2048 -> 1024; a CPU quase igual: 1,27 -> 1,23 %), graves menos resolvidos: o resto de uma nota de 110 Hz
  sobe -19,4 -> -11,8 dB abaixo do tom; `hq` 4096/16x -> 2048/8x (atraso 4096 -> 2048; CPU 5,08 -> 2,47 %); `am` buffer no
  máximo 3 (anel 256, não 512). Achado: o que a chave desligada anuncia (1536, 3840, 256, 8013 menos a profundidade) é o
  `n - n/overlap` dos originais e a metade do anel; o atraso medido por correlação de ruído é 2048, 4096, 512 e 8012; a
  chave ligada anuncia o medido (1024, 2048, 256, 2048). Quem quiser consertar a desligada muda só o número anunciado.
- **gx-smbpitchshift** (Guitarix Detune): não ganhou a chave. O C++ já tem a escolha `smbPitchShift_latency` (high quality
  / low quality / realtime: o quadro da FFT 512, 256 ou 64 a 12 kHz) e ela já é um campo que refaz a unidade; a chave
  repetiria esse controle. Medido (impulso de ruído, 48 kHz, bloco 256): atraso real 4224, 2176 e 640 quadros (88, 45,
  13 ms), enquanto o plugin anuncia 256 nos três (só a FIFO do bloco). Proposta: anunciar o atraso real por ajuste e
  pôr "realtime" no ponto de partida de quem pede baixa latência; o som não muda.

- [x] Chave LOW LATENCY dos sete pedais e aparelhos pesados (15/12): o campo `lowLatency` ("off" por padrão, "on") baixa a
      latência e a CPU com os métodos mais leves; "off" é o som de antes, idêntico bit a bit (teste `low_latency_off_is_the_old_sound`,
      com os hashes de antes da chave). Trocar o modo tocando refaz o processador, que mantém as unidades velhas 15 ms e faz
      um fade cruzado (sem clique; o eco da fita do RE-201 e a cauda dos reverbs recomeçam vazios). Esquema com a versão
      seguinte e `upgrade` que põe "off" (fixture de cada versão anterior). Custo em % de um núcleo (estéreo, 48 kHz, estado
      padrão, `plugin_costs`) e latência em quadros, off -> on:
  - `dynacomp`: 2x -> 1x. CPU 3,39 -> 1,80 %; latência 4 -> 0 (0,083 ms -> 0); ESR com o atraso alinhado -25,5 dB (material
    do teste de custo) e -29,0 dB (frase de guitarra); curva de compressão a 1 kHz (-46, -26, -6 dBFS) dentro de 0,002 dB;
    perde o antialias: a dobra de um seno de 3,3 kHz (-12 dBFS) em 18,3 kHz fica a -83 dBc contra -134 dBc.
  - `ce2`: 2x -> 1x. CPU 2,16 -> 1,21 %; latência 4 -> 0; ESR -24,5 e -27,3 dB; nível dentro de 0,03 dB até 8 kHz e -0,25 dB
    a 12 kHz (o trapézio dos estágios a 48 kHz).
  - `dd3`: 4x -> 2x e o clipe do somador com uma potência em vez de potência, log e exp. CPU 2,32 -> 0,86 %; a latência
    anunciada continua 0 (o seco passa direto; o eco sai uma amostra mais cedo); ESR só do molhado -34,0 e -28,0 dB; nível
    dentro de 0,07 dB até 4 kHz, -0,41 dB a 8 kHz e -1,48 dB a 12 kHz (já 50 dB abaixo nos filtros do pedal).
  - `re201` e `fender6g15`: o tanque de molas leve (`Tank::light`: 30 e 6 estágios de dispersão por mola em vez de 60 e 12,
    com o coeficiente do all-pass esticado para o mesmo atraso nos graves, o comprimento do chirp); o 6G15 também roda o
    driver a 2x em vez de 4x. CPU RE-201 3,03 -> 1,98 %, 6G15 2,68 -> 1,71 %; latência 0 -> 0 (o seco passa direto). Perda
    (resposta a um impulso, espectro suavizado em terço de oitava de 100 Hz a 10 kHz): RE-201 1,00 dB de média (máx. 2,9),
    tempo de decaimento 1,98 s nos dois; 6G15 1,34 dB de média (máx. 7,6), decaimento 1,54 -> 1,80 s (as molas leves
    ecoam um pouco mais "em pico"); corrente da bobina do 6G15 dentro de 0,16 dB (200 Hz a 9 kHz, até 2 V).
  - `emt140`: um terço dos modos (1304 em vez de cerca de 3400: o desbaste passa de 600/f a 200/f acima de 200 Hz, os
    mesmos modos escolhidos pelo mesmo hash, a mesma lei de decaimento). CPU 3,30 -> 1,49 %; latência 0 -> 0 (o seco
    passa direto); espectro suavizado 2,3 dB de média (a placa cheia já tem essa dispersão), decaimento 2,26 -> 2,22 s.
  - `fairchild670`: o motor por equações a 2x em vez de 4x. CPU 2,45 -> 1,28 %; latência 5 -> 4 quadros; ESR -27,6 e -31,6 dB
    (atraso alinhado); nível a 1 kHz dentro de 0,05 dB em -30, -12 e -3 dBFS (a compressão não muda); 8 kHz +0,30 dB;
    dobras de um seno de 3,3 kHz (-3 dBFS) a -83 e -79 dBc contra -101 e -103 dBc.
  - As caras ainda precisam da chave: `crates/lm-gui-plugins/src/panels/rack/{dynacomp,ce2,dd3,re201,fender6g15,emt140,fairchild670}.rs`.

## SSL 4000 G, compressor de bus estéreo (15/12; id `ssl-bus-comp`)

- [x] Motor `lm-dsp/src/analog/ssl_bus.rs` (API documentada no topo do arquivo), plugin `ssl-bus-comp` (fora de `ALL`).
      Fontes: o manual do plugin UAD "SSL 4000 G Bus Compressor" (feito com a SSL: THRESHOLD +10 a -15 dB, RATIO 2, 4, 10,
      ATTACK 0,1, 0,3, 1, 3, 10, 30 ms, RELEASE 0,1, 0,3, 0,6, 1,2 s e AUTO "dependente do programa, em vários estágios",
      MAKE-UP 0 a +15 dB, sidechain "dominante"), a crítica da Sound On Sound do XLogic G-series (make-up -5 a +15 dB), a
      página e o manual do Bus Comp Classic (VCAs THAT 2181 no caminho do áudio, "um VCA no laço de realimentação do
      sidechain", +-5 dB a mais de THRESHOLD e MAKE-UP), o Bus+ (HP do sidechain de 12 dB/oitava, 0 a 300 Hz, e o RELEASE
      de 50 ms a 1,2 s) e a folha de dados do THAT 2181 (6,1 mV/dB). O ESQUEMA NÃO É PUBLICADO: os desenhos de clones
      que circulam não são verificáveis. Lido de fontes publicadas: os controles, passos e faixas, o VCA e sua constante.
      Reconstrução nossa (cada peça diz no código): retificador de onda completa, filtro de ondulação de 0,25 ms, log,
      joelho quadrático de 4 dB, ATTACK/RELEASE como RC (um polo cada sentido) sobre a redução em dB, AUTO como um par
      rápido (0,1 s) e lento (1,2 s, carga 0,5 s), o HP fixo de acoplamento de 20 Hz, a soma L+R no sidechain.
  - [x] Circuito de referência `spice/ssl-bus-control.cir` (retificador, ondulação, log, nível a 6,1 mV/dB com o
        limiar, erro por retificador de precisão, ATTACK 3 ms e RELEASE 0,3 s no capacitor de controle, com um buffer
        para a malha) e as equações: o nível sai a 6,117 mV/dB (cabe em 0,3 %), o ataque 63 % em 3,3 ms e a redução de
        10 dB acima a 4:1 sai 7,53 dB no circuito contra 7,50 nas equações; A/B contra o ngspice -71 e -73 dB
        (`spice_ab.rs`, `ssl-bus-level`, `ssl-bus-control`, tolerância -68 dB).
  - [x] Testes `lm-dsp/tests/ssl_bus.rs`: passos do manual, limiar (+10, -5, -15) e razões 2/4/10 (dentro de 0,8 dB),
        constantes de ataque (63 % em 0,27 a 30,8 ms) e de release (0,1 a 1,2 s: dentro de 1 %), AUTO (0,10 s depois de
        uma rajada de 50 ms, 1,3 s depois de 3 s), LINK, HP do sidechain, make-up manual e automático, mapeamento da mesa,
        ruído -85 dBu.
  - Desk (faixa de canal 4000 G, `CompressorModel::Ssl`): o MESMO motor, sem modo próprio. O VCA, o retificador, o log
    e o AUTO são os mesmos; só mudam os controles (contínuos em vez de chaves), e o motor já os aceita contínuos.
    `ssl_bus::desk_settings(&CompressorSettings)` mapeia COMP (+10 a -20 dBu), RATIO (1 a infinito), release 0,1 a 4 s,
    ataque 1/10/30 ms e FAST ATT 0,1 ms, com make-up automático (sem tabela); `SslBus::new(rate, None, 1)` por canal.
    A ligação em `strip_units.rs` está feita (15/12: `Real::Ssl`, `SslEngine`, dois canais ligados).
  - Plugin: threshold -15 a +10 dBu, ratio 0 a 2 (2:1, 4:1, 10:1), attack 0 a 5, release 0 a 4 (4 = AUTO), makeup -5 a
    +15 dB, sidechainHp 0 a 300 Hz (0 = desligado), link, in; janela: GR, níveis e LED de limiar por canal (oito `f32`).
    Custo: 0,35 a 0,39 % de um núcleo (estéreo, 48 kHz).
  - Não igual ao hardware: o detector lê a entrada (o real tem um VCA na malha do sidechain: a inclinação em regime é a
    mesma, o transitório não); graves leem mais quentes (a ondulação do retificador, 100 Hz lê o pico, +3 dB) e ataques
    lentos leem mais baixo, como um log depois de retificador, mas a calibração é a 1 kHz e os números de um 4000 G
    medido não foram comparados; o ruído (-86 dBu) é nosso, não da folha da SSL.
  - Face: 2U cheio (760 x 140), `panels/ssl_bus_comp.rs` e `assets-src/ssl-bus-comp/faceplate.py`, em vetor a partir da foto
    de produto do compressor G series (XLogic) da SSL (vista, nunca copiada: cores da chapa prata ~190,191,195, capas azuis
    ~55,110,165 sobre saias prateadas, botões de tecla âmbar, medidor preto "COMPRESSION" 0 a 20 dB, legendas em caixa alta
    cinza-escuro) e do painel do módulo G-COMP da série 500 (legendas dos passos). O nome do fabricante é só texto gravado,
    sem logotipo. Fotos de referência fora do repositório (scratchpad). Joias: THRESHOLD -15 a +10, ATTACK 6 passos, RATIO 3
    passos (-50, 0, +50 graus), RELEASE 5 passos com AUTO, MAKE-UP -5 a +15, HP do sidechain 0 a 300 Hz (nosso, no lugar do
    EXTERNAL SIDE-CHAIN e do AUTO FADE da unidade), teclas COMPRESSOR (`in`) e STEREO LINK (`link`, nossa); ao vivo: o
    ponteiro do medidor (redução do canal mais forte, balística de VU). Não fiel: sem a chapa escovada nem o relevo da
    moldura do medidor, a escala e as marcas dos botões menores que na foto, a seção AUTO FADE e a tecla EXTERNAL SIDE-CHAIN
    ausentes, a face do medidor sem o "dB" gravado em relevo; sem verso (o plugin não tem o transformador do 2500).

## Gates Sta-Level, amplificador de nivelamento (15/12; id `gates-sta-level`)

- [x] Motor `analog::gates_sta_level` (API no topo do arquivo: `GatesStaLevel::new/with_low_latency/set/process/reset/latency/
  reduction/control`, `GatesStaLevelSettings`, sem alocação; a faixa do desk pode usá-lo como o 670: COMP vira INPUT, RATIO
  (1,6:1 a 6:1) vira R29, RELEASE (fator) vira R24, velocidade vira `dual`), plugin `gates-sta-level` (nome
  `plugin.gates-sta-level.name`, fora de `ALL`), circuito de referência `spice/gates-sta-level.cir` e
  `spice/gates-sta-level-sidechain.cir`.
- Fontes (honestas): o manual e o esquema do "Auto-Level" da Harkins Radio (6/11/1959, projeto D. Harkins, desenho O. A. van
  Rosmalen; steampoweredradio.com), um amplificador do tipo Sta-Level (6386 variável-mu, 12AT7, 12AU7 em push-pull paralelo,
  retificador 6AL5): LIDOS dele os estágios, resistores e capacitores, a tabela de tensões, os dados técnicos (ganho 60 dB,
  linhas de 500 ohms, 30 a 15 000 Hz +-1 dB, ruído -70 dB abaixo de +25 dBm, tabela entrada/saída/compressão/distorção, razão
  até 6:1, 25 ms de ataque, recuperação de 2 s a 63 % e 9 s a 90 % com R de 3,3 M), a tabela do atraso R29 (15 k 2:1, 22 k 3:1,
  27 k 5:1 de fábrica, 39 k 6:1, 47 k 7:1) e a tabela do viés contra a redução (6 dB -2,8 V ... 25 dB -36 V). Os esquemas
  originais da Gates (manual no realoldiesradio, esquema do clone da groupdiy/xaudia) não abriram (403): a lista de válvulas de
  um clone DIY dá 6386, 12AT7, 2 x 6AQ5, 6AL5; mantivemos as 12AU7 da Harkins, cujos valores se leem. DEDUZIDOS: os
  transformadores T2 e T3 (relações, indutâncias), que R21 e R22 são os retornos dos cátodos 6AL5 ao barramento do atraso (a
  ponta não é legível; o manual diz que o atraso fica nos cátodos), o bypass de 1 uF do atraso, o 6AL5 como 12AU7 ligada em
  diodo, a alimentação de 100 V do V1 (o modelo da 6386 puxa 3 vezes a corrente do gráfico a 45 V).
- Controles do aparelho: INPUT e OUTPUT (potenciômetros no painel), medidor de redução (uma ponte nos catodos da 6386,
  lê para cima, 0-1 mA); por dentro R29 (RATIO), R23/R24 (RECOVERY), o ramo C11 R25 e o 6AL5 (tirá-lo deixa o amplificador
  linear: "leveling" desligado). Parâmetros: `input`, `output` (0 a 100), `ratio`, `recovery` (0 a 1), `dual`, `leveling`.
- Circuito x ngspice (`spice_ab.rs`): audio em repouso -97 dB, com 10 V no controle -103 dB, sidechain -82 dB sob o pico.
  Equações x circuito (`tests/gates_sta_level.rs`): nível de saída dentro de 0,05 dB de -50 a -20 dBm, 0,3 dB a -5 dBm;
  viés dentro de 0,1 V; sidechain isolado dentro de 0,3 V; THD por pico-mapa: fundamental dentro de 0,1 dB, mas as
  harmônicas pequenas (< 1 %) não casam dentro de 15 %.
- Contra o manual: ganho 61 dB, resposta plana 50 Hz a 15 kHz dentro de 0,3 dB (30 Hz -2 dB: os acoplamentos lidos têm canto em
  21 Hz, o manual diz +-1), tabela entrada/saída dentro de 2 dB, razão de fábrica 5,5:1 (4,0; 4,7; 5,5; 6,5; 7,2 para 15 k a
  47 k: o manual 2; 3; 5; 6; 7), viés contra redução 2 dB onde o manual dá 6 em -2,8 V e 20 dB em -24 V (acima de -30 V o
  modelo da 6386 corta), recuperação 2,00 s e 8,6 s (manual 2 e 9), ataque ~0,13 s a 63 % do viés final (o manual diz 25 ms
  de R23 C10: não casa), ruído -44,3 dBu na saída com os controles no máximo (-70 dB sob +25 dBm).
- Custo: 1,5 % de um núcleo estéreo a 48 kHz (0,6 % com LOW LATENCY, equações a 2x em vez de 4x).
- Face: 3U cheio (760 x 210, as 5 1/4 pol do livro de instruções IB-727 da Gates, 30/04/1956), `panels/gates_sta_level.rs` e
  `assets-src/gates-sta-level/faceplate.py`, em vetor medido de fotos da unidade (blog da Telos Alliance, "The Sta-Level
  turns 60", e historyofrecording.com; licenças não livres: usadas só para medir posições, tamanhos e legendas, nada
  copiado nem traçado) e do livro (acabamento "medium gloss gray with white lettering", medidor 0 a 40 dB com a linha
  pesada em 15). Frente: INPUT e OUTPUT (botões de saia preta com tampa de alumínio, mostrador 0 a 20), RECOVERY TIME
  (SINGLE em cima, DOUBLE embaixo, ligado a `dual`), medidor DB COMPRESSION (0 à direita, 40 à esquerda; a agulha lê a
  redução de ganho do quadro ao vivo, com a inércia de uma bobina móvel), pilot vermelho e chave POWER (a chave é o
  bypass do rack). O que o chassi real guarda dentro fica atrás do botão do canto inferior direito, que baixa o painel
  na dobradiça como o painel real: RATIO (R29), RECOVERY (R24), a 6AL5 no soquete (`leveling`) e a unidade de referência.
  O nome é texto gravado, sem arte do logotipo; a placa sob o medidor diz só GATES. Fora do desenho: um botão e uma porca
  que as fotos mostram nos cantos superiores (hardware não identificado, desenhados como tal).

## Altec Lansing 436C, amplificador compressor (15/12; id `altec436`)

- [x] Motor `analog::altec436` (API no topo do arquivo: `Altec436::new(taxa, canais)/set/process/reset/latency/reduction/
  control`, `Altec436Settings { gain, threshold, release }` de 0 a 1, sem alocação no caminho do áudio; a faixa do desk pode
  usá-lo como o 670: AMOUNT vira INPUT GAIN, o limiar vira THRESHOLD, RELEASE vira RELEASE), `Altec436Circuit` (o mesmo
  contrato rodando o circuito, a referência), plugin `altec436` (nome `plugin.altec436.name`, fora de `ALL`), circuito
  `spice/altec436.cir`, tubos novos em `circuit/devices.rs` (6BC8 de corte remoto parcial e 6CG7).
- Fontes (honestas): o manual da 436C (Altec CP 1/66, AL-1401-4, barryrudolph.com/recall/manuals/altec_436c.pdf) com o esquema
  8192-1 e a lista de peças. LIDOS: a topologia (T1 de entrada com secundário de tomada central e os potenciômetros P1A/B de 50 k
  como INPUT GAIN, V1 6BC8 em push-pull com R8 34 ohms no catodo comum e R3 R4 47 k de placa, C2 C3 22 nF e R5 R6 1 M para a
  6CG7 V2 com R7 220 ohms e T2 de saída, o 6AL5 V3 com C5 C6 22 nF, R10 R11 220 k, o atraso do P3 25 k e R15 270 k, o nó R12 33 k
  C4 1 uF na linha de controle, R9 270 k e P2 1 M de RELEASE), as tensões impressas (placas da V1 65 V em repouso e 285 V sob
  20 dB, 2,3 V em R7) e as especificações (ganho 42 dB de uma linha de 600 ohms em ponte, 30 a 15 000 Hz +-1,5 dB, ataque 50 ms,
  release 0,3 a 1,3 s a 63 %, limiar 0 a +16 dBm, razão 2:1 a 4:1, 30 dB de compressão, THD < 1,5 % a 25 dB, ruído -74 dB sob
  +24 dBm). O release sai do esquema (C4 por R12+R9+P2: 0,30 a 1,30 s), como o manual diz. DEDUZIDOS: os transformadores (as
  voltas de T1 pelo ganho, T2 de 8 k placa a placa para 600 ohms, indutâncias e dispersões pela faixa), as curvas da 6BC8 (sem
  folha: três seções de Koren ajustadas às tensões do esquema), a 6CG7 (os dados da 6FQ7 que ela divide), a resistência do 6AL5,
  a curva do potenciômetro de ganho.
- Controles do aparelho: INPUT GAIN, THRESHOLD e RELEASE TIME (os dois últimos por chave de fenda atrás do painel), o medidor de
  compressão (dB), o interruptor. Parâmetros: `gain` (0 a 10, 7,2), `threshold` (0 a 10, 0), `release` (0 a 10, 5). O quadro
  vivo da janela: a redução de cada canal (2 x f32).
- Face: 2U cheio (760 x 140), `panels/altec436.rs` e `assets-src/altec436/faceplate.py`, em vetor a partir das fotos e da folha do
  fabricante (manual AL-1401-4, sem foto de licença livre): verde escuro, VOLUME (entrada) com o anel de pontos, medidor DB
  COMPRESSION de 0 (direita) a 30 dB (ao vivo), RELEASE TIME e THRESHOLD como potenciômetros de fenda rente ao painel com os
  "shaft locks", fusível, lâmpada piloto e POWER. Só o texto do nome do fabricante, nunca a logo.
- Equações: T1 e T2 como redes passivas exatas (`network.rs`), os pares 6BC8 e 6CG7 como mapas das equações dos tubos resolvidos
  no início (tabelas compartilhadas, ~0,1 s na primeira instância, nunca na thread de áudio), o grid da 6CG7 conduzindo com o
  acoplamento carregando, e o sidechain resolvido a cada amostra (trapézio e Newton: os dois diodos do 6AL5 por tabela, o
  atraso seguindo o B+ de R13 C8b). Equações a 2x.
- Circuito x ngspice (`spice_ab.rs`): audio em repouso -94 dB, sidechain comprimindo -111 dB sob o pico. Equações x circuito
  (`tests/altec436.rs`): nível de saída dentro de 0,35 dB sobre os controles e níveis de -50 a 0 dBu de entrada (abaixo de
  +21 dBm de saída); THD dentro de um fator 2,2 (o alvo de 15 % NÃO foi atingido: 0,57 % x 0,47 % a 1 kHz, 0,8 % x 0,35 % a
  100 Hz); acima de +21 dBm (a saída de +24 dBm da 6CG7) o circuito satura mais forte (THD 13 % contra 3 %).
- Contra o manual: ganho 41 dB (42), resposta 30 Hz -0,5 dB e 15 kHz -0,9 dB (+-1,5), razão 2,06:1 no limiar baixo e 3,7:1 no
  alto (2:1 e 4:1), o joelho em ~0 dBm e em ~+16 a +20 dBm, ataque 50 ms (50), release 0,36 s e 1,6 s a 63 % (0,3 e 1,3: um
  pouco mais longo), compressão máxima 26 dB, THD 0,57 % a 21 dB (1,5 % a 25), ruído -49 dBu (-50).
- NÃO modelado: a saturação dos núcleos de T1 e T2, a corrente de grid da 6BC8, o desbalanceamento do par V1, as 436A/B (só a
  C, a do esquema que se achou).
- Custo: ~3 % de um núcleo estéreo a 48 kHz (melhor corrida de cinco, a máquina com carga 30).
- Face: ver a entrada da face quando existir.

## RCA BA-6A, amplificador limitador (15/12; id `rca-ba6a`)

- [x] Motor `analog::rca_ba6a` (API no topo do arquivo: `RcaBa6a::new(taxa, canais)/set/process/reset/latency/reduction/
  control/currents`, `RcaBa6aSettings { input, output, mode, bias }`, sem alocação no caminho do áudio; a faixa do desk pode
  usá-lo como o 670: AMOUNT vira `input`, a velocidade vira `mode` (SINGLE, DUAL), o limiar vira `bias`), `RcaBa6aCircuit` (o
  mesmo contrato rodando o circuito, a referência), plugin `rca-ba6a` (nome `plugin.rca-ba6a.name`, fora de `ALL`), circuito
  `spice/rca-ba6a.cir`, tubos novos em `circuit/devices.rs` (6SK7 em três seções `6SK7A/B/C`, 6J7, 6V6-GT).
- Fontes (honestas): o ÚNICO esquema achado é a Fig. 1 da RCA ("Circuit of the BA-6A limiting amplifier which has maximum
  gain of 54 db", 440 x 470 pixels, historyofrecording.com/RCA_BA-6A_Limiting_Amplifier.html): pequeno demais para ler todos os
  valores; o manual da RCA (Scribd, vintagedigital, waltzingbear) não abriu; e as válvulas NÃO são as 6BC8/6386 do pedido, são
  2 x 6SK7 (variável-mu, pentodos de corte remoto), 2 x 6J7, 2 x 6V6-GT, 6H6, OD3 e 5R4-GY (esquema e lista da RCA). LIDOS (legíveis):
  as válvulas e estágios, os cátodos de 170 ohms com 40 uF das 6V6, as cargas de placa de 100 k das 6J7, os acoplamentos de
  0,01 uF, as fugas de 470 k, o 6H6 com seus 10 k, 0,25 uF e 100 k, o divisor do DIODE BIAS (33 k e 15 k da regulada de 150 V,
  ajustável), 2,2 k com 40 uF, os atenuadores de entrada e saída, a chave BALANCE-LIMIT, o ganho de 54 dB; do texto da
  página: o ataque de 0,6 ms de SINGLE e a recuperação de cerca de 2 s de DUAL. RECONSTRUÍDOS (nossos): as relações e
  indutâncias dos três transformadores (ajustadas para os 54 dB), a polarização, as telas e a carga da 6SK7, as telas e
  cátodos das 6J7 (as leituras 56 k e 1,7 k deixavam a 6J7 em dois pontos de operação: 470 k e 3,9 k), as constantes de tempo
  da linha de controle (0,2 uF com 6,6 M dá 0,30 s em SINGLE; DUAL soma 1,2 uF: 2,0 s), a forma do corte remoto da 6SK7
  (sem folha: de memória, três seções ajustadas a 9,2 mA e gm 2,0 mA/V em 250/100/-3 V), a 6J7 (dados da RCA), a 6V6-GT (a
  6AQ5), a alimentação de 230 V, o ruído (-42 dBu, não publicado).
- Controles do aparelho: INPUT ATTEN, OUTPUT ATTEN, a chave BALANCE-LIMIT (BALANCE, SINGLE, DUAL) e o seletor do medidor (redução
  de ganho, corrente de cada tubo, balanço, filamento); por dentro o DIODE BIAS. Parâmetros: `input` (0 a 10, 6), `output`
  (0 a 10, 10), `mode` (0 BALANCE, 1 SINGLE, 2 DUAL; 1), `meter` (0 a 4; só a face), `bias` (0 a 10; 1,7: limita a partir de
  uns +13 dBm). O quadro vivo: redução (dB) e as correntes de catodo da 6SK7 e da 6V6 (mA), 3 x f32.
- Equações: T1, T2 e o transformador de saída como redes passivas exatas, os pares 6SK7 (três seções), 6J7 e 6V6-GT como mapas das
  equações dos tubos (telas e polarização resolvidas por linha de controle), a 6V6 com a grade conduzindo e o acoplamento
  carregando, o sidechain (6H6, atraso do DIODE BIAS, constantes de tempo SINGLE e DUAL) resolvido a cada amostra a 4x (trapézio e Newton),
  com banda de 12 kHz na entrada (o que faz uma borda limitada ler igual a 48 e 96 kHz). Equações a 2x.
- Circuito x ngspice (`spice_ab.rs`): audio em repouso -73 dB, limitando -69 dB sob o pico (tolerância -65: o pentodo e as
  tensões de tela divergem mais que os triodos). Equações x circuito (`tests/rca_ba6a.rs`): nível de saída dentro de 1,9 dB
  (zero em repouso; o joelho do limitador diverge: o sidechain da equação lê um pouco mais cedo); THD abaixo de 0,1 % no nível
  testado (o circuito 1 %: NÃO casa dentro de 15 %).
- Contra o publicado: ganho 54,3 dB (54), ataque 0,7 ms (0,6), recuperação SINGLE 0,30 s (nossa escolha, a pesquisa do programa
  diz 0,33) e DUAL 2,0 s (cerca de 2), limitação: 10 dB a mais de entrada dão menos de 3 dB de saída acima do joelho, resposta
  -1,7 dB a 50 Hz (o acoplamento de 0,01 uF com 470 k), plana até 15 kHz.
- NÃO modelado: a saturação dos núcleos, a corrente de grade exceto a das 6V6, o B+ sob compressão, os ajustes BAL. A e B
  (o par é casado), os outros pontos do medidor como circuitos (as correntes vêm das tabelas).
- Face: 5U cheio (760 x 350), `panels/rca_ba6a.rs` e `assets-src/rca-ba6a/faceplate.py`, em vetor medido da foto de duas BA-6A em
  rack (historyofrecording.com, sem licença livre) e da foto de um aparelho sem o painel (vintageking.com, só para medir): dois
  degraus verde-oliva, medidor DB GAIN REDUCTION (0 à direita, faixa vermelha CHECK, marca HEATER) na janela e duas lâmpadas
  vermelhas no painel de cima; embaixo os quatro botões pretos em anéis creme: INPUT, METER, BAL LIMIT, OUTPUT. Ao vivo: a
  agulha lê o quadro conforme o seletor (GR em dB, V1 e V2 relativas à corrente nominal com a faixa CHECK; BAL e FIL sem dado
  no quadro: a agulha fica na marca CHECK e na HEATER). A posição OFF da chave real não existe no plugin e não é desenhada; as
  legendas do seletor (GR, V1, V2, BAL, FIL) e as escalas 0 a 10 dos anéis são nossas (ilegíveis nas fotos), o DIODE BIAS é um
  trimpot na face (na unidade fica por dentro). Só o texto "RCA" e "BA-6A", nunca a logo.
- Custo: ~1,6 % de um núcleo estéreo a 48 kHz (tempo de CPU).
- Face: ver a entrada da face quando existir.

## Black Box Analog Design HG-2, gerador de harmônicos do bus (id `bad-hg2`)

- O nome: o produto é o HG-2 (o pedido escreveu HG-20; não existe). Há o HG-2MS, que na página do fabricante aparece como
  "HG-2MS Plugin": é a versão de plugin (com Brainworx), não o aparelho; o plugin implementa o aparelho estéreo.
- [x] Motor `analog::bad_hg2` (API no topo do arquivo: `Hg2::new(taxa, canais)/set/process/reset/vu_db/latency`,
  `Hg2Settings { trim_db, sat_on, saturation, sat_freq, alt, pentode, triode, air, output }`; tabelas de moldagem
  construídas em `new`, sem alocação nem libm no caminho do áudio), plugin `bad-hg2` (nome `plugin.bad-hg2.name`, fora de
  `ALL`), face `panels/bad_hg2.rs` com `assets-src/bad-hg2/faceplate.py`. Sem `spice/`: não há esquema publicado.
- Fontes. LIDO no manual (rev 3.6, cópia da KMR Audio, e a rev de 31 de fevereiro de 2016, cópia da Vintage King, ambas
  em PDF): os controles e as posições (PENTODE, TRIODE, SATURATION, OUTPUT, SAT. FREQ Low/Flat/High, IN/OUT, ALT TUBE, AIR,
  TRIM L/R de 0,4 dB no total, o medidor com VU, VU/PEAK e CENTER e sem escala); o caminho do sinal em texto (transformador
  de entrada, PENTODO, TRÍODO, atenuação passiva de saída, transformadores de saída; paralelo de saturação a partir do
  transformador de entrada, misturado ao sinal seco antes do pentodo); AIR "a partir de cerca de 10 kHz", inserido no
  estágio do triodo; ALT TUBE "voiced slightly more aggressively"; a ordem de ajuste (neutro: PENTODE às 12, TRIODE às 10-11,
  SATURATION e AIR desligados). Página do produto (blackboxanalog.com/hg-2): pentodo 6U8A; transformadores "custom"; o
  fabricante não publica nenhum número (ganho, resposta, THD, ruído, níveis, impedância). Tape Op (resenha): 3 RU, 26 lb,
  "no numbers anywhere on it". DIVERGÊNCIA: a rev 3.6 diz 12AT7 no paralelo; a de 2016 diz 12AX7, e a de 2016 diz
  transformadores de saída Cinemag (a rev 3.6 diz "custom"). Fusível: 4 A (rev 3.6), 5 A (2016).
- DEDUZIDO (nosso, sem medida): ganhos (PENTODE 0 a +14 dB, TRIODE 0 a +12 dB, OUTPUT -24 a 0 dB, SATURATION elevado ao
  quadrado), os trilhos (pentodo 1,2, triodo 1,0, 12AT7 0,8, alt com 6 dB a mais de excitação e curva mais assimétrica),
  as curvas (`y/(1+|y|^4)^(1/4)` com um termo z|z| de assimetria: inclinação 1 em zero, sem termo cúbico, joelho perto do
  trilho), os transformadores (HP de 15 Hz e 8 Hz, LP de 60 kHz e 50 kHz, e o resíduo de ferro só na banda abaixo de 120 Hz,
  com joelhos 3,0 e 1,6), SAT. FREQ (LP de 700 Hz e HP de 1,5 kHz, Q 0,707), AIR (prateleira de 10 kHz, +4 dB, inclinação 1),
  o VU (300 ms). O manual não diz nada disto em números.
- NÃO HÁ circuito de referência: o manual não traz esquema nem diagrama de blocos com valores, e o pedido de "circuito de
  referência" só se aplica onde existe esquema. Por isso não há A/B contra ngspice nem contra circuito. O que se testa são as
  afirmações do manual, em `crates/lm-dsp/tests/bad_hg2.rs`: harmônicos crescem com o PENTODE (THD em 1 kHz abaixo de 0,2 %
  limpo a -20 dBFS, 0,57 % depois da mudança de som, e mais de 10 vezes com o PENTODE no máximo a -12 dBFS; o PENTODE gera 2o harmônico, o TRIODO é mais ímpar, o ALT tem mais 2o, sem DC, ganho de pequenos sinais igual); a parte paralela soma nível (+5 %, no mínimo);
  SAT. FREQ Low tira os agudos do caminho paralelo (mede-se o que o caminho acrescenta: menos da metade do Flat a 5 kHz);
  ALT TUBE é mais agressivo (THD 20 % acima); os graves saturam antes (60 Hz com mais que o dobro de THD do que 2 kHz, em
  ajuste quente); AIR eleva 16 kHz entre 2,5 e 4,5 dB e não mexe em 1 kHz; TRIM mexe só um lado (0,2 dB); o VU lê o nível
  RMS (1,5 dB). Não testado: "o triodo satura de um jeito mais agradável" (qualitativo no manual; sem número, sem teste).
  Plugin: contrato (20 testes com a não-alocação), defaults batidos (`tests/data/bad-hg2/defaults.json`), nível de saída
  (24 dB pela faixa do OUTPUT), PENTODE (14 dB de ganho), saturação, canais, trim.
- Parâmetros do plugin: `trim_l`, `trim_r` (-0,2 a +0,2 dB), `sat_on` (IN/OUT, 0/1), `saturation` (0 a 10), `sat_freq`
  (0 LOW, 1 FLAT, 2 HIGH; 1), `alt` (0/1), `pentode` (0 a 10; 5), `triode` (0 a 10; 4), `air` (0/1), `output` (0 a 10; 6),
  `meter` (0 VU, 1 VU/PEAK, 2 CENTER; só a face). Quadro vivo: VU em dBFS de cada lado, 2 x f32.
- NÃO modelado: o ruído (o manual não traz número), a saturação de núcleo com histerese, o envelhecimento das válvulas, o BYPASS (é o bypass do host) e o POWER (o plugin está sempre ligado), a
  carga de saída. Não há mix úmido/seco: o aparelho não tem (nenhum no manual).
- MUDANÇA DE SOM, 15/12/2026 (os renders antigos não valem mais; os hashes de `bad_hg2_bitexact.rs` foram regravados): as
  curvas dos estágios eram `z|z|` dentro de um joelho, uma função ÍMPAR: só harmônicos ímpares (o 2o era zero), embora o
  manual diga que o PENTODE gera harmônicos "de ordem par" e o TRIODO "de terceira ordem". Agora cada estágio é a curva
  estática (tensão de grade -> tensão de placa, acoplada em AC, ganho de pequenos sinais 1) de um circuito de válvula
  resolvido UMA vez em `new` (tabelas `Shaper`, compartilhadas pelo processo; ~115 ms na primeira unidade, fora do
  caminho do áudio; sem libm por amostra): PENTODE = o pentodo da 6U8A, modelo novo `6U8A_P` (`circuit/devices.rs`) ajustado
  ao ponto das folhas de dados (GE 6U8A: 125 V, tela 110 V, -1 V: 9,5 mA, gm 5,0 mA/V; TungSol 6U8: 250 V, 110 V, 68 ohm:
  10 mA, gm 5,2; testes `tests/tube_6u8a.rs`: Ip, Is e gm a 2 %, rp +37 % e -27 %, porque as duas folhas são de tubos
  parecidos e não iguais; sem curvas de placa publicadas: a forma é a de Koren), 250 V, tela 110 V, -0,92 V (68 ohm),
  carga 10 k; o tubo da 6U8A é tetrodo de feixe, o expoente ficou em 1,5. TRIODO (o manual não diz qual válvula: DEDUZIDO)
  = 12AX7 (a do manual nas cópias de 2016 e do plugin, "dois 12AX7") polarizada quente (300 V, 330 ohm: os dois lados
  limitam parecido, mais ímpares; é o que o manual descreve: "terceira ordem, mais áspero"); caminho paralelo = 12AX7 a
  250 V, 1,5 k e, no ALT TUBE, a mesma 12AX7 polarizada fria (2,7 k: mais assimétrica, mais 2o e mais agressiva).
  DC: o pentodo tem um passa-altas de 3 Hz, a saída um de 2 Hz depois do ferro (o resíduo ímpar de uma onda assimétrica
  tem DC próprio): DC na saída abaixo de -115 dBFS. O ganho de pequenos sinais não mudou (-60 dBFS: igual; -40 dBFS: 0,05 dB).
  Medido, 1 kHz, harmônicos em dB re a fundamental (nível de entrada em dBFS; PENTODE/TRIODE em 0 a 10):
  | ajuste | entrada | H2 | H3 | H4 |
  | PENTODE 10, TRIODO 0 | -40 | -50,4 | -76,9 | -97 |
  | PENTODE 10, TRIODO 0 | -30 | -42,8 | -53,9 | -64 |
  | PENTODE 10, TRIODO 0 | -20 | -23,2 | -24,3 | -37 |
  | PENTODE 10, TRIODO 10 | -40 | -64,5 | -46,9 | -54 |
  | PENTODE 10, TRIODO 10 | -30 | -19,1 | -23,6 | -41 |
  | neutro (5 / 4) | -40 | -55,4 | -83,1 | -124 |
  | neutro (5 / 4) | -20 | -27,4 | -28,3 | -37 |
  | SATURATION 10, normal | -30 | -45,6 | -73,5 | -92 |
  | SATURATION 10, ALT | -30 | -38,2 | -65,5 | -79 |
  (antes: H2 = zero em todas as linhas; H3 -55 a -35 dB no pentodo, a -40 dBFS: -55.) Em resumo: o PENTODE é par até
  perto do limite (H2 domina H3 em 10 a 20 dB em níveis moderados) e vira ímpar ao limitar; o TRIODO polarizado quente
  é ímpar-líder quando o pentodo o empurra (os dois no 10 a -40 dBFS: H3 17 dB acima do H2); o caminho paralelo é par
  (H2 20 a 30 dB acima do H3), o ALT com 7 dB mais de H2. NOTA: a ideia de que o triodo é a válvula do 2o harmônico e
  o ALT TUBE a mais ímpar foi COMPARADA com o manual e o manual manda: pentodo par, triodo terceira ordem. Custo (estéreo,
  48 kHz): 0,38 % de um núcleo (antes ~0,3 %); o teste `cost` do plugin.
- Custo (antes da mudança de som): 0,22 % de um núcleo estéreo a 48 kHz (melhor de três, máquina carregada; meta 3 %).
- Face: 3U cheio (760 x 210). Legendas do manual; a cor da chapa, os botões e o medidor (30 segmentos ao vivo, sem escala)
  são escolhas do programa: NÃO medidos de foto (não houve foto usável aqui). A seletora METER é um seletor de três posições
  (o botão real cicla os mesmos três modos): um botão que cicla não passa no teste de um gesto, uma mudança. Teste de face
  (`tests::bad_hg2`) e de unidade de rack passam. O quadro do medidor foi conferido em PNG exportado do SVG; não há captura
  do gpui (a exportação de faces `LM_RACK_FACES` só percorre o rack).
- Em aberto: A/B com esquema (não há); face contra foto (falta uma foto livre do aparelho); a cópia do manual que diz 12AT7
  ou 12AX7 (divergência, nada decidido); o "tilt selector" do texto do manual (não existe no painel: é erro de texto).

## Black Box Analog Design HG-2, versão PLUGIN (Brainworx / Plugin Alliance; id `bad-hg2-plugin`)

- Duas variações do HG-2: `bad-hg2` é o APARELHO como o manual do fabricante descreve (esquema do plugin e do motor não
  mudam); `bad-hg2-plugin` é a versão de plugin ("HG-2 (plugin version)"), no mesmo motor `analog::bad_hg2`. O HG-2MS
  (`bad-hg2ms`) é o plugin de dois canais com M/S, TMT, filtros avançados etc.: outra entrada.
- [x] Motor: o MESMO `Hg2` do aparelho. Mudança aditiva: `Hg2Settings::air_amount` (dB do degrau de AIR; padrão 4,0 = o que o
  aparelho sempre teve; a saída do `bad-hg2` é idêntica bit a bit: `lm-dsp/tests/bad_hg2_bitexact.rs`, hashes gravados ANTES
  da mudança, conferidos também contra a versão do HEAD). O plugin usa também a extensão `Hg2Ext` (DENSITY como ganho antes do
  pentodo desfeito depois do triodo; CALIBRATION como prateleira de 6 kHz; o filtro do SAT. FREQ pela extensão, com os mesmos
  biquads do aparelho: LP 700 Hz e HP 1,5 kHz, 2a ordem, Q 0,707). Plugin `bad-hg2-plugin` (fora de `ALL`, esquema v1, 15
  parâmetros), face `panels/bad_hg2_plugin.rs` com `assets-src/bad-hg2-plugin/faceplate.py`.
- Fontes. LIDO: manual do plugin (Plugin Alliance, `files.plugin-alliance.com/products/black_box_analog_design_hg-2/..._manual.pdf`,
  e a cópia da Universal Audio; mesmo texto; baixados para fora do repositório com SOURCES.txt): o plugin tem, além do aparelho,
  INPUT GAIN contínuo de -12 a +12 dB ("trims gain for all active virtual tube circuits"), DENSITY de -100 % a +100 % ("adjusts the
  input gain and compensates by making a comparable adjustment to the output gain"), MIX de 0 a 100 % ("the dry signal is not
  affected by input gain"), CAL em 3 passos Dark / Norm / Bright (reflete a calibração interna do aparelho no agudo), AIR AMOUNT
  contínuo de 0 a 10 ("bring up post-saturation frequencies around 10 kHz"; no aparelho AIR é só liga/desliga com valor fixo),
  POWER/BYPASS ligados em sentidos opostos, desfazer/refazer de 32 passos e bancos A/B/C/D (do host/interface: NÃO
  implementados aqui), 38 presets (não portados). Os tubos: dois 12AX7 virtuais no paralelo (o aparelho: 12AT7 na rev 3.6),
  pentodo 6U8A e triodo em série entre transformadores modelados. Da imagem do plugin (dada pelo usuário): o layout da face,
  os dois medidores de barras entre os tubos e a chave VU/PPM. O manual do HG-2MS (mesmo desenvolvedor) diz que seus medidores
  de entrada e saída vão de -36 dBFS a 0 dBFS e são comutáveis entre VU e PPM.
- NÃO ENCONTRADO: nenhuma menção a sobreamostragem/qualidade, tolerância de componentes (isso é do HG-2MS, "TMT", 20 canais),
  curva de AIR em dB, passos de CAL em dB, balística do PPM, qual sinal os medidores do HG-2 (simples) mostram, nem latência.
  Por isso nada disso foi inventado como recurso: NÃO há seletor de qualidade nem tolerância; o plugin roda a taxa nativa
  (latência 0), como o aparelho do programa.
- DEDUZIDO (nosso): AIR AMOUNT mapeia 0 a 10 em 0 a +8 dB na prateleira de 10 kHz (5 = os +4 dB do aparelho, o mesmo mapa do
  HG-2MS); DENSITY +-12 dB de ganho antes do pentodo (desfeito depois do triodo: o nível pequeno é preservado, o sinal quente
  satura mais; a compensação é a do motor); CAL -1 / 0 / +1 dB em 6 kHz ("sutil", como no HG-2MS); INPUT GAIN e MIX por
  suavização de 5 ms; BYPASS é um fade de 5 ms para o sinal seco; os medidores leem a SAÍDA final: VU = 300 ms (média
  quadrática), PPM = subida de 5 ms e queda de 20 dB em 1,7 s (tipo IEC II aproximado). Quadro vivo: níveis esquerdo e direito em
  dBFS, 2 x f32; a face mostra -36 a 0 dBFS em 40 segmentos.
- Parâmetros: `bypass` (0/1; 0), `sat_on` (0/1; 0), `saturation` (0 a 10; 0), `sat_freq` (0 LOW, 1 FLAT, 2 HIGH; 1), `alt` (0/1; 0),
  `pentode` (0 a 10; 5), `triode` (0 a 10; 4), `air` (0/1; 0), `air_amount` (0 a 10; 5), `output` (0 a 10; 6), `input_gain`
  (-12 a +12 dB; 0), `density` (-100 a +100 %; 0), `mix` (0 a 100 %; 100), `cal` (0 DARK, 1 NORMAL, 2 BRIGHT; 1), `meter` (0 VU,
  1 PPM; só a face). Sem TRIM L/R (não aparece na imagem do plugin).
- Testes: contrato (defaults batidos em `tests/data/bad-hg2-plugin/defaults.json`, sem alocação), o padrão é o neutro do
  aparelho (mesma saída do `bad-hg2`), AIR AMOUNT escala a elevação em 16 kHz (0 -> 0 dB, 5 -> 2,5 a 4,3 dB, 10 -> o dobro do 5
  com 12 %), INPUT GAIN só no caminho processado, MIX, BYPASS, DENSITY (nível pequeno igual, quente mais saturado), CAL (+-1 dB),
  SAT. FREQ, canais; balística do VU (63 % em 300 ms, -3 dB em regime) e do PPM (rápido; -20 dB em 1,7 s) em `src/bad_hg2_plugin.rs`.
- Custo: 0,35 % de um núcleo estéreo a 48 kHz (SATURATION, AIR, DENSITY, MIX e PPM ligados; duas execuções; meta 3 %).
- Face: 3U cheio (760 x 210): a imagem dada tem proporção 1500 x 410 (3,66), a de uma chapa 3U, não 2U; seguiu-se a imagem. Texto
  gravado nosso, SEM o logotipo da Brainworx nem da Black Box (só o nome em texto como no `bad-hg2`). A tira de cima (INPUT, DENSITY,
  MIX, CAL) NÃO está na imagem: é nossa, no lugar do logotipo. Vivo: botões, lâmpadas, chaves, medidores de barras. Os
  desenhos vêm da imagem só olhada, nada decalcado.
- Não fiel: o aparelho real não tem nenhum destes extras; a curva do AIR AMOUNT, o CAL em dB, os tubos (12AX7 contra 12AT7) e
  os medidores do plugin real não são medidos; o desfazer/refazer, bancos A-D e presets ficam com o programa/host.

## Manley SLAM!, limitador estéreo com OPTO e FET (15/12; id `manley-slam`)

- [x] Motor `analog::manley_slam` (API no topo do arquivo: `ManleySlam::new(taxa, semente, canais)/set(&[esquerda, direita],
  link)/process/reset/reduction_elop/reduction_fet/out_peak_dbu`; `ManleySlamSettings` por seção; sem alocação no áudio, a
  biquad e os coeficientes calculados em `set`), plugin `manley-slam` (fora de `ALL`, versão 3 do esquema: 18 parâmetros, duas
  seções como o painel), face `panels/manley_slam.rs` com `assets-src/manley-slam/faceplate.py` (2U, 760 x 140), testes em
  `lm-dsp/tests/manley_slam.rs` (16) e `lm-plugins-analog/tests/manley_slam.rs` (19 de contrato e comportamento).
- Escopo: a linha LINE e os limitadores (INPUT, OPTO com seu SC HZ, FET com ATTACK e RELEASE e a posição CLIP, OUTPUT,
  estágio de saída, LIMIT esquerda e direita, STEREO LINK). FORA: o pré de microfone e a DI (60 dB, transformador de 2400
  ohms, phantom, fase, filtro de 100 Hz), a seleção e a atenuação dos VU (a face mostra a saída), a versão Mastering (cinco
  razões do OPTO, modos do FET, bypass de hardware).
- Fontes (honestas): o MANUAL do proprietário (rev. 4/21/11, Manley Labs, copiado do site da Adorama; o PDF não ficou no
  repositório) LIDO: a ordem do sinal (INPUT, OPTO, o FET que sente a saída depois do OUTPUT, o driver 6414W), os passos
  dos controles (SC HZ FLAT/100/200; ATTACK VF 0,1 ms, F 1 ms, M 10 ms; RELEASE de 10 ms a 2 s, CLIP; STEREO LINK, DUAL MONO,
  BOTH & EXT; LIMIT; o 'fora' em +26), a regra do link estéreo (com o jumper de fábrica, o STEREO LINK usa só os controles da
  ESQUERDA sobre a soma), as especificações (ataque do FET cerca de 100 us; ataque do OPTO cerca de 10 ms para 6 dB; liberação
  do OPTO 2,5 s; razão 10:1; razão do FET acima de 20:1; resposta de 5 Hz a 60 kHz; máximo +32 dBm, +30 dBm em 1 kohm; THD+N
  abaixo de 0,05 % em 1 kHz; faixa dinâmica 115 dB; impedância de saída 200 ohms; 20 dB de ganho máximo do limitador) e o
  CLIP ("um soft clip logo abaixo de +18 dBv"). A FIGURA do painel frontal (a página 8 do manual, desenho de linha do
  fabricante): layout dos dois conjuntos de controles (ESQUERDA e DIREITA, cada um com SOURCE, INPUT, OUTPUT, ELOP, FET,
  SC HZ, ATTACK, RELEASE e LIMIT LEFT/RIGHT), os dois VU, as duas escadas de LED, a placa com MANLEY e SLAM!, as chaves, e as
  legendas: ELOP e FET 6, 12, 20, 26 (que dão a escala do limiar); RELEASE 10, 25, 50, 75 ms, .1, .2, .5, 1, 1,5 e 2 s e DIST
  (o CLIP); ATTACK VF, F, M; SC HZ FLAT, 100, 200. Não há ESQUEMA impresso no manual, e não achamos esquema publicado: por isso
  NÃO HÁ netlist `spice/` nem A/B contra o ngspice para esta unidade (a regra das unidades com esquema). DEDUZIDOS (nossos):
  as constantes de tempo dos detectores (detector RMS de 5 ms; ataque de 20 ms, que dá 6 dB em 9,9 ms para um alvo de 18 dB,
  como a especificação), a liberação como o tempo de volta a 90 % (2,5 s do OPTO; a posição lida no dial), os joelhos (6 dB no OPTO, 2 dB no
  FET), a razão do FET 40:1, a escala entre os 6 e os 26 (interpolada entre as legendas), o ruído (-85 dBu em 20 kHz: os 115
  dB abaixo do máximo de +30 dBu), o estágio de saída (cortado em 36 V de pico, o máximo de +30 dBu), o CLIP (clip4 em 11,2 V
  de pico, o '+18 dBv'), o passa-alta de 5 Hz, a soma das duas metades na STEREO LINK e o maior dos dois na BOTH & EXT, e a
  bolha de 6 kHz (+4 dB, Q 1) do SC 200. Os dBm do manual são lidos como dBu (2 dB de diferença não modelada).
- Face (15/12, refeita sobre as fotos do fabricante: a imagem frontal da página do produto em manley.com, 3840 x 713, e as
  fotos da Thomann; só medidas, nada copiado nem embutido): placa de aço azul escovada (de #52667e em cima a #34445a embaixo; NÃO
  é roxa, o título do anúncio de segunda mão estava errado), dois painéis pretos escovados em forma de barril, 2U (19 x 3,5 pol,
  "occupies 2u" na página: a face já tinha o tamanho certo, 760 x 140), os botões pretos (INPUT e OUTPUT grandes sobre o anel
  aberto de marcas, ELOP e FET pequenos e serrilhados, RELEASE pequeno), SC HZ e ATTACK são CHAVES de alavanca cromadas de três
  posições (não botões: 200/100/FLAT e VF/F/M), os dois VU creme (escala 20 a 3 em VU e 0 a 100 em percentual, faixa vermelha 0 a 3)
  entre duas escadas de LED de 20 segmentos com uma coluna de seis lâmpadas, a placa preta com MANLEY e SLAM! gravados (texto em
  serifa fina, sem arte do logotipo), a lâmpada POWER vermelha, LED TRIM, STEREO LINK e GR/LED/PEAK (alavancas), os dois LIMIT
  (botões azuis de lâmpada), o VU select (GR, O/P, INPUT) e o atenuador do VU (0 dB, -3dB, -6 dB). RELEASE tem 11 posições nas
  fotos: CLIP, 10, 25, 50, 75 (mS), .1, .2, .5, 1, 1,5, 2 (Sec): batem com os 11 valores do plugin (0 a 9 mais CLIP). O SOURCE
  tem 5 posições (LINE, DI, MIC, MIC com fase invertida, MIC 100Hz); o plugin só tem a linha: desenhado fixo em LINE. SOURCE, VU
  select (no meio, O/P) e atenuador do VU (em 0 dB) são arte estática, não são parâmetros. O LIMIT esquerda e direita são um
  parâmetro cada (`limit`, `limit_r`). Controles que as fotos mostram e o plugin não tem: SOURCE (DI e microfone), o VU select e o
  atenuador, LED TRIM, e a posição MODE & RESET do G R/LED/PEAK (o plugin tem só PEAK e G R).
- Custo (plugin, estéreo, 48 kHz, `lm-plugins-analog/tests/manley_slam.rs::cost`): 0,18 a 0,36 % de um núcleo (meta: menos de 3 %).
- Pendências: o pré de microfone e a DI (e o SOURCE real); a versão Mastering; o VU select
  e o atenuador do VU (só na face); a integração com a mesa (não
  registrado em `ALL`, como as demais unidades novas).

## Black Box Analog Design HG-2 MS, a versão mid/side do HG-2 (id `bad-hg2ms`)

- É um PLUGIN (Brainworx com a Black Box Analog Design, distribuído pela Plugin Alliance); não existe aparelho. Reusa o motor
  do HG-2 (`analog::bad_hg2::Hg2`) em dois canais, Mid e Side (ou Left e Right com M/S desligado).
- [x] Motor `analog::bad_hg2ms` (`Hg2Ms::new(taxa)/set/process/reset/meters`, `Hg2MsSettings`, `ChannelSettings`, `Tmt`; só estéreo;
  nada de alocação nem libm no caminho do áudio), extensão aditiva `Hg2Ext` em `analog/bad_hg2.rs` (filtro SAT. FREQ de cinco
  tipos, DENSITY, CALIBRATION, SOLO e as tolerâncias; `Hg2::set_ext(None)` é o HG-2 de sempre, renders idênticos), plugin
  `bad-hg2ms` (38 parâmetros, esquema v1, nome `plugin.bad-hg2ms.name`, fora de `ALL`), face `panels/bad_hg2ms.rs` com
  `assets-src/bad-hg2ms/faceplate.py`. Sem `spice/`: não há esquema.
- Fontes. LIDO no manual do HG-2 MS (files.plugin-alliance.com/products/black_box_analog_design_hg-2ms/..._manual.pdf, 15 páginas),
  na página do produto (plugin-alliance.com/en/products/black_box_analog_design_hg-2ms.html), em Rekkerd e na resenha da Tape
  Op: por canal IN/OUT, SATURATION, SOLO (só a parte saturada; PENTODE, TRIODE, AIR, OUTPUT, MONO MAKER e STEREO WIDTH ficam sem
  efeito), SAT. FREQ com os tipos FLAT, HIGH PASS, LOW PASS, BANDPASS e BANDSTOP (FLAT mostra OFF), o segundo botão como
  inclinação 6/12/18/24/30 dB/oitava (passa-altas e passa-baixas) ou Q de 0,1 (mais largo) a 1 (mais estreito) (bandas),
  PENTODE, TRIODE, ALT TUBE (segundo par de 12AX7 do paralelo), AIR e AIR AMOUNT, OUTPUT passivo, BYPASS; globais: M/S (o canal
  esquerdo processa o Mid = soma, o direito o Side = diferença), DENSITY ("ajusta o ganho de entrada e compensa o de saída, mais
  denso e com o mesmo volume"), CALIBRATION Dark/Normal/Bright (três passos do trim interno de agudos do aparelho, "muito
  sutil"), MONO MAKER (20 Hz a 2 kHz: dobra para mono o processado na frequência e abaixo), STEREO WIDTH, PARALLEL MIX (100 % só o
  processado, 0 % só o original), OUTPUT de -12 a +12 dB, SOLO M e SOLO S na barra, medidores de entrada e saída VU/PPM de -36 a
  0 dBFS; TMT (20 canais, a instância nova começa no canal 1 "em ajuste plano", STEREO MODE: analógico usa dois canais adjacentes,
  digital o mesmo; RANDOM CHANNEL escolhe um canal livre da sessão), PARAMETER LINK (liga os valores dos canais: da interface).
- DEDUZIDO (o manual não diz): a faixa do SAT. FREQ (20 Hz a 20 kHz, da legenda da face), as fórmulas dos filtros (Butterworth
  por biquads RBJ, seção de primeira ordem nas ordens ímpares; banda: passa-faixa RBJ de pico 0 dB e notch, Q = o botão de 0,1 a
  1), DENSITY = +-12 dB de ganho antes do pentodo, desfeito depois do triodo, AIR AMOUNT = 0 a +8 dB na prateleira de 10 kHz
  (centro +4 dB = o HG-2), CALIBRATION = prateleira de 6 kHz de -1 / 0 / +1 dB, MONO MAKER = passa-altas Linkwitz-Riley de 4a
  ordem no Side (20 Hz = desligado), STEREO WIDTH escala o Side (0 a 400 %) antes do mono maker, a ordem global (canais,
  decodificação, WIDTH, MONO MAKER, PARALLEL MIX contra a entrada sem processar, OUTPUT; sem latência), medidores (VU 300 ms; PPM
  5 ms de subida e 20 dB em 1,7 s), BYPASS por canal com rampa de 10 ms, o modo padrão digital (o manual diz só canal 1 plano).
- TMT (nosso, pois os dados de canal da Brainworx não são publicados; a patente US 10.725.727 trata do método): o canal 1 é
  nominal; os demais sorteiam por hash inteiro do número (igual em toda plataforma e versão, como `tolerance.rs` na mesa) e
  variam: ganho do PENTODE e do TRIODE +-0,3 dB, ganho do paralelo +-0,5 dB, trim de entrada +-0,1 dB, o drive do DENSITY +-3 %
  e o corte do SAT. FREQ +-2 %. Em STEREO MODE analógico o segundo canal usa o número seguinte (19 e 20 como na figura; o 20
  dá a volta para o 1). RANDOM CHANNEL na face escolhe um número pelo relógio; a sessão (números livres) é do hospedeiro.
- Parâmetros (`m_` Mid/primeiro canal, `s_` Side/segundo): `in`, `sat` (0 a 10), `type` (0 a 4 na ordem do seletor, do canto
  inferior esquerdo ao direito: HIGH PASS, BANDPASS, FLAT, BANDSTOP, LOW PASS; 2), `freq` (20 a 20000 Hz, log; 1000), `qs` (0 a 1),
  `solo`, `pentode` (5), `triode` (4), `alt`, `air`, `air_amount` (5), `output` (6), `bypass`; globais `ms` (1), `analog`, `tmt`
  (1 a 20), `link`, `density` (-100 a 100 %), `calibration` (0 a 2; 1), `mono` (20 a 2000 Hz; 20), `width` (0 a 400 %; 100), `mix`
  (0 a 100 %; 100), `out` (-12 a 12 dB), `monitor` (0 desligado, 1 SOLO M, 2 SOLO S), `meter` (0 VU, 1 PPM). O quadro vivo:
  entrada E, D e saída E, D em dBFS, 4 x f32. Só estéreo: outras contagens de canais passam direto.
- Testes: `crates/lm-dsp/tests/bad_hg2ms.rs` (16: cada tipo de filtro passa o que o manual diz, os degraus de inclinação 6 a 30
  dB/oitava dentro de 4 + 2n dB, Q largo x estreito, SOLO só a saturação e sem efeito dos tubos, M/S, o PENTODE por canal +14 dB,
  DENSITY preserva o nível pequeno, MONO MAKER derruba o Side a 60 Hz em mais de 30 dB e não toca em 4 kHz, WIDTH +6,02 e +12,04 dB e
  zero = mono, MIX 0 = original, OUTPUT +-12 dB exatos, BYPASS, CALIBRATION sutil (menos de 3 dB), TMT determinístico, SOLO M/S, os
  medidores) e `crates/lm-plugins-analog/tests/bad_hg2ms.rs` (contrato com a não-alocação, defaults batidos, 10 de
  comportamento por controle, só estéreo, TMT).
- Custo: ~0,65 % de um núcleo estéreo a 48 kHz (melhor de 5 execuções, filtros, paralelo, mono maker e largura ligados).
- NÃO fiel / em aberto: nenhuma medida do aparelho nem do plugin (tudo acima de "deduzido" é nosso); INPUT GAIN (digital) e as A/B/C/D,
  desfazer e cópia/cola da barra não existem; PARAMETER LINK só guarda o estado (a ligação é da interface); a face não tem controle
  de SOLO M / SOLO S (o parâmetro `monitor` fica no editor genérico); com M/S desligado as letras M e S da face continuam (são L e
  R); a ordem do DENSITY (antes do pentodo, não de cada válvula) e se o SOLO mantém o nível do botão SATURATION são suposições.
- Face: 6U cheio (760 x 420: a janela do plugin é 1,72:1, o 6U cheio 1,81:1, o mais perto da grade), `panels/bad_hg2ms.rs` e
  `assets-src/bad-hg2ms/faceplate.py`, em vetor medido da figura da interface do plugin (Plugin Alliance; só olhada, nada
  traçado nem embutido) e das legendas do manual: duas faixas (Mid em cima, Side embaixo) com SATURATION, SAT. FREQ, Q, o seletor
  de cinco formas com os ícones, PENTODE, TRIODE, AIR AMOUNT, OUTPUT, lâmpadas IN/OUT, SOLO, ALT TUBE, AIR e BYPASS e a janela
  da válvula; a faixa dos medidores (INPUT e OUTPUT, duas barras de 40 segmentos vivas do quadro do plugin, botão VU/PPM);
  embaixo STEREO MODE (A/d em sete segmentos), os números TMT com as setas e RANDOM CHANNEL, PARAMETER LINK, M/S, DENSITY, o seletor
  CALIBRATION e MONO MAKER, STEREO WIDTH, PARALLEL MIX e OUTPUT. Os nomes "BRAINWORX" e "BLACK BOX ANALOG DESIGN" são texto
  gravado, nunca a logo. Imagem: `LM_RACK_FACES=<dir> cargo test -p lm-gui-plugins --lib bad_hg2ms` salva `bad-hg2ms.png` (os controles).
