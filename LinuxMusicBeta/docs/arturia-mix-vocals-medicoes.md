# Medições caixa-preta do Arturia Mix VOCALS 1.0.0 (VST2, macOS x86_64 sob Rosetta)

Data: 2026-12-15. Objetivo: transformar os itens DESCONHECIDO de `docs/arturia-mix-vocals-pesquisa.md` em MEDIDO, só para
replicar as FUNÇÕES com projeto original nosso. Nada do binário, de presets ou de recursos foi lido; nada daqui vai para o produto.

**Resumo honesto: o plugin carrega e processa sem ativação (sem recusa, sem silêncio, sem ruído de demo em 60 s), MAS pela API VST2,
num host sem interface, vários módulos não respondem aos parâmetros (EQ de 5 bandas, Tone/Body/Focus/Air, Exciter, Denoise, Reverb,
e os "amounts" de Compress, Smooth Amount, Distortion e DeEss agem só como liga/desliga). Não dá para saber, só por caixa-preta, se
isso é (a) limite do modo não ativado/trial, (b) mapeamento de macros que só roda com a interface aberta, ou (c) outro mecanismo.
Recomendação: o usuário instalar e ativar o trial de 30 dias no Arturia Software Center e repetir os scripts (seção 9).**

## 1. Método

- Host: `vsthost.c` (cópia ampliada do host da pesquisa do Amplifikation, x86_64 via Rosetta, 48 kHz, blocos de 512). Modo `batch`: uma
  instância, vários trabalhos; cada trabalho = suspend, volta TODOS os 2214 parâmetros ao padrão, aplica os parâmetros do trabalho,
  resume, pré-roll de silêncio (0,5 s; 3-4 s nos testes com delay/reverb), processa o sinal, mede o tempo de parede de cada `processReplacing`.
- Só VST2 público: `effGetParamName/Display/Label`, `setParameter/getParameter`, `processReplacing`. Tentativas extras de diagnóstico,
  todas dentro da API: esperar tempo real após set (2 s), aplicar o parâmetro com o áudio já rodando, `effEditIdle`, abrir o editor
  (`effEditOpen`) numa janela Cocoa sem laço de eventos. Nenhuma mudou os resultados abaixo.
- Análise em Python (numpy/scipy): função de transferência por cruzamento espectral com ruído branco, degraus de nível em seno/ruído rosa
  (RMS dos últimos 0,4 s de cada degrau, compensando a latência de 2655 amostras), varreduras de tons, impulsos, harmônicas.
- "A0" = estado de referência transparente: Dynamics, Tone, Polish, FX, Space desligados e EQ em bypass. A0 mede 0,000 dB de ganho a 1 kHz
  e harmônicas abaixo de -150 dB (linear). O padrão de fábrica também mede ganho 0,000 dB (-80 dB de diferença para A0 em sinal de voz).
- Dados brutos (CSV): `/private/tmp/claude-501/s/236563062954/scratchpad/mixvocals-re/` (`disp.tsv`, `info.txt`, `influence_iso.csv`,
  `lhs.csv`, `comp_static.csv`, `s3.out` ... `s7.out`). Os WAV/f32 grandes são apagados ao fim.

## 2. Licença e carregamento (MEDIDO)

Carrega (`CFBundle`, entrada `VSTPluginMain`), `flags=0x231`, 2 entradas, 2 saídas, 0 programas VST2 (não expõe lista de presets ao host),
`initialDelay=2656`, uniqueID `4d697856`. Mensagens no stderr, inofensivas: "Unload failed / Load failed: 5: Input/output error ...
launchctl bootout" (tentativa de falar com um serviço launchd, que falha sem privilégio) e, ao encerrar sem `effClose`, uma exceção
`mutex lock failed`. Processamento: 60 s de ruído rosa a -20 dBFS sem nenhum trecho mudo, sem modulação de nível (variação de ganho
entre janelas de 0,5 s: 0,006 dB). Nenhuma contornada de licença foi tentada.

## 3. Parâmetros expostos (MEDIDO: nome, padrão e escala vêm do próprio plugin)

2214 parâmetros: 85 de áudio (tabela), 49 MPE (`MPE_PitchBend/Aftertouch/Brightness_0..15`, `MPE_GlobalBrightness`) e 2080 "MIDI CC helper".
Observação: **não existe parâmetro de Auto Set nem de A/B** no VST2 (só a UI); o parâmetro 2 "Calibration" (-24..+24 dB) é o que
existe de ganho de entrada para a dinâmica (seção 5).

Mapeamentos (rótulo devolvido pelo plugin em 21 pontos; tudo 0..1 normalizado): Output Level e Calibration lineares -24..+24 dB;
HPF 20 Hz a 1 kHz exponencial (20*50^v); Denoise "-70 a -20" (passos de 5 por 0,1, unidade sem rótulo); EQ freq 20 Hz a 20 kHz
exponencial (centros padrão 150, 300, 1000, 3000, 5000 Hz), ganho +-14 dB linear, Q 0,1 a 20 linear (padrão 0,707); Compress Attack
-10..+10 % e Release 0..100 % (macros, sem ms); Makeup +-6 dB; DeEss 0..200 %, DeEss Min Freq 2 a 8 kHz exponencial; Smooth
Threshold -50..0 dB por banda (4 bandas), Focus 0..100 %; Exciter Freq 100 Hz a 20 kHz; tipos (discretos): Compressor
Character Aggressive(0..0,3)/Hard(0,4..0,6)/Natural(0,7..1); DeEss Type Male/Female (corte em 0,5); Tone Profile
Vintage/Classic/Modern; Distortion Type Tube/Transistor/Overdrive/Melt/Phone; Voices Type Doubler/Chorus/Unison; Delay Rate Type
Time/Sync Straight/Sync Triplet/Sync Dotted; Delay Mode Stereo/Ping Pong; Pitch Mode Transparent/Artificial; Scale Major,
Minor, HarmMinor, MeloMinor, Mixolydian, Dorian, Phrygian, PentaMaj, PentaMin, Chromatic, Custom; Delay Time Unsynced 2 ms a 2 s
(curva exponencial), Synced 1/32..1; Delay HP/LP, Reverb HP/LP 20 Hz a 20 kHz exponencial; Delay/Reverb Send -70..0 dB (curva
logarítmica, 0,5 = -15 dB); Reverb Size 50..150 %, Width 0..200 %, Decay 0..100 %, Pre-delay 0..200 ms; Ducker 0..100 %, Release 25 ms a 2 s;
Transpose e Formant +-12 st lineares (2,4 st por 0,1); Delay Fine +-50 ms; Delay Stereo Width e Ping Pong Width 0..100 %.


| # | Nome (VST2) | valor em 0 | 0,5 | 1 |
|---|---|---|---|---|
| 0 | On/Off | Active | Bypassed | Bypassed |
| 1 | Output Level | -24.0 dB | 0.000 dB | 24.0 dB |
| 2 | Calibration | -24.0 dB | 0.000 dB | 24.0 dB |
| 3 | Input Filter HPF | 20.0 Hz | 142 Hz | 1000 Hz |
| 4 | Denoise | -70.0 | -45.0 | -20.0 |
| 5 | Pitch On/Off | Off | On | On |
| 6 | Root Note | C | F# | B |
| 7 | Scale | Major | Dorian | Custom |
| 8 | Pitch Correction Mode | Transpar | Artifici | Artifici |
| 9 | Pitch Correction Amount | 0.000 % | 50.0 % | 100 % |
| 10 | Pitch Retune Speed | 0.000 | 50.0 | 100 |
| 11 | Pitch Shift Transpose | -12.0 st | 0.000 st | 12.0 st |
| 12 | Formant Shift Amount | -12.0 st | 0.000 st | 12.0 st |
| 13 | Dynamics On/Off | Off | On | On |
| 14 | Compressor Character | Aggressi | Hard | Natural |
| 15 | Compress | 0.000 % | 50.0 % | 100 % |
| 16 | Compressor Attack | -10.0 % | 0.000 % | 10.0 % |
| 17 | Compressor Release | 0.000 % | 50.0 % | 100 % |
| 18 | Compress Makeup | -6.00 dB | 0.000 dB | 6.00 dB |
| 19 | DeEss Type | Male | Female | Female |
| 20 | DeEss | 0.000 % | 100 % | 200 % |
| 21 | DeEss Min. Freq | 2000 Hz-kHz | 4000 Hz-kHz | 8000 Hz-kHz |
| 22 | Tone On/Off | Off | On | On |
| 23 | Tone Profile | Vintage | Classic | Modern |
| 24 | Body | -100 % | 0.000 % | 100 % |
| 25 | Focus | 0.000 % | 50.0 % | 100 % |
| 26 | Air | -100 % | 0.000 % | 100 % |
| 27 | EQ 5 Bands Bypass | Off | On | On |
| 28 | EQ Band Gain 1 | -14.0 dB | 0.000 dB | 14.0 dB |
| 29 | EQ Band Gain 2 | -14.0 dB | 0.000 dB | 14.0 dB |
| 30 | EQ Band Gain 3 | -14.0 dB | 0.000 dB | 14.0 dB |
| 31 | EQ Band Gain 4 | -14.0 dB | 0.000 dB | 14.0 dB |
| 32 | EQ Band Gain 5 | -14.0 dB | 0.000 dB | 14.0 dB |
| 33 | EQ Band Freq 1 | 20.0 Hz-kHz | 968 Hz-kHz | 20000 Hz-kHz |
| 34 | EQ Band Freq 2 | 20.0 Hz-kHz | 968 Hz-kHz | 20000 Hz-kHz |
| 35 | EQ Band Freq 3 | 20.0 Hz-kHz | 968 Hz-kHz | 20000 Hz-kHz |
| 36 | EQ Band Freq 4 | 20.0 Hz-kHz | 968 Hz-kHz | 20000 Hz-kHz |
| 37 | EQ Band Freq 5 | 20.0 Hz-kHz | 968 Hz-kHz | 20000 Hz-kHz |
| 38 | EQ Band Q 1 | 0.100 | 10.1 | 20.0 |
| 39 | EQ Band Q 2 | 0.100 | 10.1 | 20.0 |
| 40 | EQ Band Q 3 | 0.100 | 10.1 | 20.0 |
| 41 | EQ Band Q 4 | 0.100 | 10.1 | 20.0 |
| 42 | EQ Band Q 5 | 0.100 | 10.1 | 20.0 |
| 43 | Polish On/Off | Off | On | On |
| 44 | Smooth Amount | 0.000 % | 50.0 % | 100 % |
| 45 | Smooth Band 1 Threshold | -50.0 dB | -25.0 dB | 0.000 dB |
| 46 | Smooth Band 1 Focus | 0.000 % | 50.0 % | 100 % |
| 47 | Smooth On / Off 1 | Off | On | On |
| 48 | Smooth Band 2 Threshold | -50.0 dB | -25.0 dB | 0.000 dB |
| 49 | Smooth Band 2 Focus | 0.000 % | 50.0 % | 100 % |
| 50 | Smooth On / Off 2 | Off | On | On |
| 51 | Smooth Band 3 Threshold | -50.0 dB | -25.0 dB | 0.000 dB |
| 52 | Smooth Band 3 Focus | 0.000 % | 50.0 % | 100 % |
| 53 | Smooth On / Off 3 | Off | On | On |
| 54 | Smooth Band 4 Threshold | -50.0 dB | -25.0 dB | 0.000 dB |
| 55 | Smooth Band 4 Focus | 0.000 % | 50.0 % | 100 % |
| 56 | Smooth On / Off 4 | Off | On | On |
| 57 | Exciter Amount | 0.000 % | 50.0 % | 100 % |
| 58 | Exciter Freq | 100 Hz-kHz | 1414 Hz-kHz | 20000 Hz-kHz |
| 59 | Effect On/Off | Off | On | On |
| 60 | Distortion Amount | 0.000 % | 50.0 % | 100 % |
| 61 | Distortion Type | Tube | Overdriv | Phone |
| 62 | Voices Amount | 0.000 % | 50.0 % | 100 % |
| 63 | Voices Type | Doubler | Chorus | Unison |
| 64 | Space On/Off | Off | On | On |
| 65 | Delay Rate Type | Time | Sync Tri | Sync Dot |
| 66 | Delay Time Unsynced | 2.00 ms | 366 ms | 2000 ms |
| 67 | Delay Time Synced | 1/32 | 1/4 | 1 |
| 68 | Delay Feedback | 0.000 % | 50.0 % | 100 % |
| 69 | Delay Fine | -50.0 ms | 0.000 ms | 50.0 ms |
| 70 | Delay Stereo Width | 0.000 % | 50.0 % | 100 % |
| 71 | Delay Ping Pong Width | 0.000 % | 50.0 % | 100 % |
| 72 | Delay Mode | Stereo | Ping Pon | Ping Pon |
| 73 | Delay HP Freq | 20.0 Hz | 590 Hz | 20000 Hz |
| 74 | Delay LP Freq | 20.0 Hz | 590 Hz | 20000 Hz |
| 75 | Reverb Send | -70.0 dB | -15.0 dB | -0.000 dB |
| 76 | Reverb Width | 0.000 % | 100 % | 200 % |
| 77 | Reverb Decay | 0.000 % | 50.0 % | 100 % |
| 78 | Reverb Size | 50.0 % | 100 % | 150 % |
| 79 | Reverb Pre-Delay | 0.000 ms | 36.5 ms | 200 ms |
| 80 | Reverb HP Freq | 20.0 Hz | 590 Hz | 20000 Hz |
| 81 | Reverb LP Freq | 20.0 Hz | 590 Hz | 20000 Hz |
| 82 | Delay Send | -70.0 dB | -15.0 dB | -0.000 dB |
| 83 | Ducker | 0.000 % | 50.0 % | 100 % |
| 84 | Ducker Release | 25.0 ms | 385 ms | 2000 ms |

## 4. Quais parâmetros respondem (MEDIDO, varredura de influência)

Para cada parâmetro: 5 valores (0, 0,25, 0,5, 0,75, 1) sobre mistura de voz sintética + ruído em 3 níveis, módulo isolado e ligado, diferença
RMS contra o valor-base. Tabela completa: `influence_iso.csv`. Resultado:

| Responde de forma contínua | Responde só como liga/desliga (qualquer valor > 0 igual) | Sem efeito algum em nenhum valor |
|---|---|---|
| Output Level (exato), HPF, Compressor Attack e Release, Smooth Threshold das bandas 1 e 2 (3 e 4 só em parte), DeEss Min Freq, Delay Time/Feedback/Fine/HP/LP/Stereo Width/Send, Reverb Size (mínimo) | Compress (0 = sem compressor), Smooth Amount, DeEss amount, Distortion Amount, Compressor Character, DeEss Type, Tone Profile, Delay Mode | EQ 5 bandas (gain/freq/Q x5, liga/bypass), Tone Body/Focus/Air, Exciter Amount/Freq, Denoise, Reverb Send/Decay/Width/Pre-delay/HP/LP, Ducker, Compress Makeup, Calibration sem dinâmica ligada |

Reprodutibilidade: com Space e pitch desligados o plugin é determinístico (diferença entre execuções -240 a -145 dB). Delay e Voices
e Pitch deixam estado (caudas) entre trabalhos e/ou usam modulação aleatória; por isso os testes deles usam pré-roll de 3-4 s e Pitch NÃO foi
medido (seção 10).

## 5. Ganho, entrada e saída (MEDIDO)

- Output Level: ganho exato -24,000, -18,000, -12,000, -6,000, 0,000, +6,000 ... +24,000 dB nos 9 pontos 0..1 (erro < 0,001 dB), em A0 e no padrão.
- Calibration: ganho 0,000 dB em A0 e no padrão para os 9 valores: NÃO é ganho de áudio direto; é um trim de entrada do Compressor
  (seção 6): sobe o nível visto pelo detector e o plugin compensa, de modo que o ganho em regime abaixo do limiar fica 0 dB.
- Bypass (On/Off em 0,5+): ganho 0 dB, atraso zero de processamento de módulos mas a latência de reporte permanece 2656.
- Estéreo: processamento duplo-mono independente (entrada só L: saída só L, só R: só R; L e R iguais: iguais; R invertido preserva a fase).
  Mono (mesma coisa nos dois canais) sai nos dois. O Delay no modo Stereo repete no mesmo canal (sem cruzar); no modo Ping Pong o eco 1 sai
  no L (0,035), o 2 no R, o 3 no L, o 4 no R, com metade da amplitude do modo Stereo (0,069 -> 0,035) e queda de 0,45 por repetição.
- Latência: 2656 amostras reportadas; impulso medido 2655-2656 amostras (55,3 ms a 48 kHz) com QUALQUER módulo ligado (dyn, tone, eq,
  polish, fx, pitch ligado, denoise): a latência é fixa, não muda com o modo. A resposta ao impulso em A0 tem pico de 0,10 para 0,5 de
  entrada, enquanto no padrão o pico é 0,49: a cadeia transparente tem dispersão de fase (passa-tudo/linear-phase parcial); o RMS e o ganho em
  regime são idênticos. (Não investiguei a origem.)
- Sample rate: só 48 kHz testado nesta rodada; variável `SR` do host existe, mas não foi rodada (tempo).
- CPU em 512 amostras a 48 kHz (Rosetta, M-series): bypass 0,012 ms; A0 0,14 ms; padrão 0,27 ms; tudo ligado (comp, smooth 4 bandas,
  FX, delay, reverb, pitch) 1,1 ms médio, 1,4 ms máximo (10,7 ms de orçamento): cerca de 10 % de um núcleo no pior caso.

## 6. HPF de entrada (MEDIDO)

Função de transferência com ruído branco, 9 valores 0..1 (fc = 20*50^v): corte de 2ª ordem, inclinação medida 10-13 dB/oitava
(entre fc/4 e fc/2), -5 dB em fc, -24 dB em fc/4 (v >= 0,125). Em v=0 (20 Hz) não há atenuação útil acima de 10 Hz. Equivale a um
2º ordem (12 dB/oit) com Q em torno de 0,6 a 0,7 e fc efetivo cerca de 10 % acima do rótulo.

## 7. Compressor / Dynamics (MEDIDO)

Condições: A0 + Dynamics ligado, seno de 1 kHz em degraus de -60 a 0 dBFS (5 dB, 1,5 s).

| Character | Comportamento estático |
|---|---|
| Aggressive (padrão) | **Nenhuma redução de ganho em nenhum nível nem Calibration (-12..+12 dB)**, com seno estacionário e com rajadas. (Pode ser um modo que só age sobre transientes que o seno não excita; não medido.) |
| Hard (0,4..0,6) | curva suave de joelho largo (ver tabela), ratio local sobe com o nível |
| Natural (0,7..1) | igual a Hard dentro de 0,1 dB em estático (diferença só dinâmica?) |

Ganho (dB) em Natural, seno 1 kHz, por Calibration (nível de entrada em dBFS nas colunas):

| Calibration | -30 | -25 | -20 | -15 | -10 | -5 | 0 |
|---|---|---|---|---|---|---|---|
| -12 dB | 0 | 0 | 0 | 0 | 0 | -0,28 | -1,15 |
| -6 dB | 0 | 0 | 0 | -0,01 | -0,41 | -1,39 | -2,96 |
| 0 dB | 0 | 0 | -0,04 | -0,56 | -1,66 | -3,34 | -5,61 |
| +6 dB | 0 | -0,10 | -0,73 | -1,95 | -3,75 | -6,13 | -9,10 |
| +12 dB | -0,18 | -0,93 | -2,26 | -4,18 | -6,68 | -9,76 | -13,43 |

Leitura: limiar efetivo em torno de -20 dBFS a Calibration 0 (joelho muito largo, ~20 dB), e ele se desloca exatamente com Calibration (cada
+6 dB de Calibration desloca a curva 6 dB para a esquerda; ela não é simplesmente a mesma curva): ratio local ~1,5:1 entre -10 e -5 dBFS,
~1,8:1 acima, e ~3,7:1 nos últimos 5 dB com Calibration +12. Ruído rosa a 0 dBFS RMS: -6,2 dB (mesma curva). Detecção por nível de pico/RMS
não foi separada.

- **Compress (0..1): é liga/desliga** (0 = módulo sem efeito; 0,01 e 1 dão curvas idênticas a 0,01 dB). **Makeup: sem efeito** (testado 0, 0,25, 0,75, 1).
- Attack (macro -10..+10 %) com rajada de -40 para -6 dBFS (Calibration +12): GR nos primeiros 4 ms de 4,2 dB (att 0), 1,6 dB (0,5),
  0,2 dB (1,0) até chegar a 9 dB em regime: o macro desliza o ataque de muito rápido (sub-ms a poucos ms) para alguns ms.
- Release (0..100 %) após a rajada (GR inicial 9 dB; ganho residual lido 50 ms/200 ms/1 s depois): rel 0: 1,0 / 0,2 / 0 dB (constante ~20 ms);
  rel 0,5: 6,5 / 2,3 / 0 dB (~150 ms); rel 1: 8,9 / 8,5 / 6,2 dB (~1,2 s).
- Calibration só afeta o ganho de entrada da dinâmica.

## 8. De-esser, Smooth (dynamic EQ), distorção, delay, reverb

**De-esser** (Dynamics ligado, seno de 1 a 16 kHz, -20 e -6 dBFS: resultados idênticos): o efeito NÃO depende do nível (mesmas curvas a -20 e
-6 dBFS) e não varia com DeEss amount acima de ~0,5 (saturado). A redução é de **12,7 dB constantes** em toda a faixa acima do corte, com
transição suave: ds_f=0 (2 kHz): -2,6 dB a 1,9 kHz, -12 dB a 2,9 kHz; ds_f=0,5 (4 kHz): -1,4 dB a 3,7 kHz, -12 dB a 5,6 kHz; ds_f=1 (8 kHz):
-5,6 dB a 8,3 kHz, -12 dB a 10,8 kHz; cai de volta (-8 dB a 14 kHz, -0,5 dB a 16 kHz): um passa-faixa de cerca de 2-3 oitavas de largura, não
um shelf. Male e Female diferem: Female em ds_f=0 e ds=0,5 coincide com Male em ds_f=0,5 (Female desloca o corte para cima, ~1 oitava).
Como o tom estacionário já dispara a redução máxima, a lei dinâmica (limiar, ratio, tempos) NÃO foi caracterizada.

**Smooth** (Polish ligado, Amount=1, tons de 80 Hz a 16 kHz, -20 dBFS; ganho por frequência, banda isolada pelo Threshold):
banda 1 (graves/corpo): reduz de ~150 Hz a ~700 Hz, centro ~250-450 Hz, profundidade -41 dB a Threshold -50 dB; banda 2: ~1,5 a 6 kHz,
centro ~2,7 kHz, -39 dB; banda 3: ~4,5 a 7,5 kHz (centro ~6 kHz, -23 dB, Focus não muda); banda 4: pequena, -5 a -6 dB perto de 7,3 kHz.
Threshold -25 dB (0,5) dá -6 a -7 dB na banda 1 e -3 a -4 dB na banda 2; Threshold -15 dB (0,7) já não reduz um tom de -20 dBFS. Focus em 1,0 estreita a banda 1
(de -41 para -27 dB nas bordas) e deslocou a banda 2 (centro ~2,2 kHz). Com On/Off das bandas 2 a 4 as curvas saíram idênticas entre si: o
isolamento por banda não funcionou para essas três (os On/Off 2-4 parecem não agir, ou as bandas 2-4 compartilham estado): INCERTO.
Smooth Amount só liga/desliga.

**Distorção (FX, 1 kHz a -12 dBFS, harmônicas H2..H5 em dB re fundamental):** Amount sem efeito (0,05 = 0,5 = 1,0 idênticos); só o tipo muda.
Tube: ganho +0,36 dB, H2 -47,6, H3 -56,8, H4 -103, H5 -74. Transistor: ganho -5,16 dB, H2 -40,8, H3 -11,9, H4 -45,8, H5 -22,5 (muito
distorcido, ímpares fortes). Overdrive: ganho -0,98 dB e harmônicas abaixo de -130 dB (linear neste nível). Melt: ganho -0,98 dB, harmônicas < -145 dB.
Phone: ganho 0 dB, H2 -75,9, H3 -85,5 (provavelmente só filtro de banda estreita). Os rótulos de tipo ficam em faixas de 0,2 do parâmetro.

**Delay:** impulso L, Send 0 dB, modo Stereo: primeiro eco a 38,6 ms (v 0,1), 154,8 ms (0,3), 366,5 ms (0,5), 752,2 ms (0,7), 1455 ms (0,9):
confere com o rótulo exponencial 2 ms a 2 s; amplitude do 1º eco 0,069 para impulso de 0,5 (-17,2 dB: Send 0 dB tem ganho de -17 dB por eco); com
Feedback 0,5 os ecos seguintes caem 0,45 (0,069, 0,031, 0,017: ~-6,9 dB por repetição = fator 0,45, não 0,5); Feedback 1,0 em
rótulo 100 %. Estéreo: dual-mono no modo Stereo, alternando L/R no Ping Pong (Ping Pong Width inativo nos valores medidos). HP/LP do delay
agem (LP em 0 elimina o eco; HP alto atenua 2,3 a 2,6 dB).
**Reverb:** NENHUMA cauda medida em nenhum Decay/Size/Send (impulso: só o sinal seco; energia total -18,7 dB constante). O reverb
é inerte neste estado (seção 4).

## 9. Interações e amostra Latin-hypercube (MEDIDO, 150 estados)

150 estados aleatórios (LHS, semente 7) dos 74 parâmetros de áudio (sem pitch e voices), sobre a mistura de voz; métricas contra o padrão:
variação de nível, de fator de crista, da fração de energia < 250 Hz e > 4 kHz e da faixa dinâmica de 50 ms. Tabela completa em `lhs.csv`.
Média/desvio: nível -3,95 / 15,4 dB (dominado por Output Level), crista -0,3 / 4,0 dB, graves -7,6 / 9,0 dB, agudos +1,95 / 5,1 dB,
faixa dinâmica -3,4 / 5,4 dB. Correlações de postos mais fortes: nível: Output (0,92), Ducker Release (0,37); graves: HPF (-0,83); agudos: HPF (0,68);
crista: Output (-0,46), HPF (0,43); faixa dinâmica: Output (-0,31), Calibration (-0,30), Delay Send (-0,30), Comp Release (0,29). Ou seja, o acoplamento
real entre módulos observável é: Output/Calibration entram no comportamento da dinâmica, e HPF domina o balanço espectral; nenhum acoplamento
EQ/Tone/Exciter/Reverb aparece porque esses módulos não respondem.
Cobertura das interações pedidas: Compress x nível, Calibration x nível x Character x Attack x Release (feito, seção 7); De-esser freq x tipo x amount x nível
(feito); Smooth threshold x focus x banda (feito); Delay time x feedback x mode (feito); Delay feedback x filtros (só pontos isolados); Reverb size x decay (feito: sem efeito).
NÃO cobertos: Focus x Body x Air, Denoise x nível de ruído, Auto Set, Transpose x Formant, correção de afinação x glissando (os quatro primeiros porque os parâmetros não agem;
o último por tempo).

## 10. Inventário: DESCONHECIDO -> MEDIDO / ainda desconhecido

| Item do inventário | Estado |
|---|---|
| Lista de parâmetros, faixas, padrões | MEDIDO (seção 3) |
| HPF de entrada (corte/inclinação) | MEDIDO: 20 Hz a 1 kHz exponencial, 2ª ordem ~12 dB/oit |
| Latência | MEDIDO: 2655-2656 amostras fixas (55,3 ms a 48 kHz) |
| Compressor: curva estática | MEDIDO (Hard/Natural; Aggressive sem GR estático); Calibration = trim de entrada |
| Compressor: tempos | MEDIDO parcialmente (ordem de grandeza do release; ataque sub-ms a ms) |
| Compressor: detector | DESCONHECIDO |
| Makeup / Compress amount | MEDIDO: não agem pela API (liga/desliga) |
| De-esser: frequência, profundidade | MEDIDO: faixa 2-8 kHz, -12,7 dB fixos no estacionário; lei dinâmica DESCONHECIDA |
| Smooth: bandas | MEDIDO parcialmente: 4 bandas ~(150-700 Hz), (1,5-6 kHz), (4,5-7,5 kHz), pequena em ~7 kHz; thresholds -50..0 dB |
| Distorção: tipos | MEDIDO por tipo em 1 nível; Amount inerte |
| Delay: faixas, feedback, filtros, ping-pong | MEDIDO |
| Reverb: RT60, pre-delay, ducker | NÃO MEDIDO: inerte pela API |
| EQ 5 bandas, Tone (Vintage/Classic/Modern), Body/Focus/Air, Exciter, Denoise | NÃO MEDIDO: inertes pela API |
| Auto Set | NÃO MEDIDO: não é parâmetro VST2 |
| Pitch (Transpose, Formant, Retune, latência, modos) | NÃO MEDIDO: saída não determinística entre execuções e tempo esgotado |
| Estéreo | MEDIDO: dual-mono, sem acoplamento L/R |
| Taxa de amostragem | NÃO MEDIDO (só 48 kHz) |
| CPU | MEDIDO |

## 11. O que o usuário deve fazer

Instalar o plugin e ativar o trial de 30 dias no Arturia Software Center (passo do usuário; não foi contornado nada). Depois, com o plugin
ativado, rodar de novo `s0c.py` (varredura de influência) e os demais scripts da pasta de trabalho
`/private/tmp/claude-501/s/236563062954/scratchpad/mixvocals-re/` apontando `bundle.txt` para o `.vst` instalado em
`/Library/Audio/Plug-Ins/VST`: se EQ, Tone, Exciter, Denoise e Reverb passarem a responder, as seções 4, 7 e 8 devem ser refeitas
(o host e as análises estão prontos). Se continuarem inertes, a única via restante de caixa-preta é conduzir a interface real do plugin
(automação por clique), o que fica a critério do usuário.
