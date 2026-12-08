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

- [ ] Base comum: o motor de circuito (válvulas nos níveis, transformadores com histerese, a célula óptica, o FET, a
      célula VCA), as tolerâncias congeladas, o crate `lm-plugins-analog` e o arnês do A/B contra o ngspice
- [ ] Teletronix LA-2A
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
