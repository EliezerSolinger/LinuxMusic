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
- [ ] Base comum restante: o ruído próprio dos circuitos (térmico dos resistores, das válvulas), a histerese dos
      transformadores, o FET, a célula VCA; medir o custo em tempo real com a máquina livre
- [ ] Teletronix LA-2A
  - [x] Circuito do esquema S-1014-1J (`spice/la2a.cir`, `spice/la2a-sidechain.cir`); ponto de operação perto das
        tensões do esquema; distorção, resposta e ganho contra o manual (o ganho máximo fica em 42,2 dB, 1,2 dB acima
        dos 40 +- 1 dB do manual); o T4 (`analog/t4.rs`): painel EL e fotocélula com armadilhas, calibrados contra o
        manual, a Figura 1 e a tese de Stroe (`lm-dsp/tests/la2a.rs`)
  - [x] Unidades com tolerâncias, modo econômico (a 0,25 dB do circuito, umas 10 vezes mais barato), par estéreo com os
        terminais 6 ligados (um circuito de sidechain com as duas unidades), plugin `la2a` (o pad do jumper J1: GAIN 50
        dá ganho unitário), painel 3U fiel (frente e fundo)
  - [ ] O ruído (75 dB abaixo de +10 dBm no manual), quando o ruído próprio entrar na base
- [ ] UREI 1176LN
- [ ] Empirical Labs Distressor (EL8-X)
- [ ] Fairchild 670
- [ ] dbx 160A/160X
- [ ] dbx 166XL/166xs
- [ ] dbx 266XL/266xs
- [ ] Os compressores da faixa de canal da mesa sobre os motores novos
- [ ] Pultec EQP-1A
- [ ] Pultec MEQ-5
- [ ] Pultec EQH-2
- [ ] Pultec HLF-3C
- [ ] dbx 231/1231
- [ ] Roland RE-201 Space Echo
- [ ] EMT 140
- [ ] Reverb de mola
- [ ] Electro-Harmonix Memory Man
