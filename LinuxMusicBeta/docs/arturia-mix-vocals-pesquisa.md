# Pesquisa: processador de voz "tudo em um" (estudo do Arturia Mix VOCALS) e proposta própria

Data: 2026-12-15. Só pesquisa; nada foi implementado. Tudo abaixo é resumido com palavras próprias. Nome, logotipo,
layout e presets da Arturia NÃO serão copiados: o nosso plugin terá nome, rosto e presets próprios (seção 5).

Legenda de confiança: **LIDO** = dito pela Arturia (página do produto ou manual oficial v1.0.0);
**INFERIDO** = deduzido de resenhas, do contexto ou de como a técnica costuma ser feita; **DESCONHECIDO** = não foi possível determinar.

## 1. Fontes

| Fonte | URL (limpa, sem parâmetros de rastreio) | Situação |
|---|---|---|
| Página do produto (visão geral) | https://www.arturia.com/products/software-effects/mix-vocals/overview | Lida (módulos, formatos, requisitos, preço). Sem faixas de valores. |
| Aba de recursos / downloads | https://www.arturia.com/products/software-effects/mix-vocals/resources | Lida: lista manuais (v1.0.0, 6 idiomas), instaladores, 1 vídeo (só incorporado, sem URL direta), demo. |
| **Manual do usuário (EN) v1.0.0** | https://www.arturia.com/api/download/products/mix-vocals/manual/mix-vocals_Manual_1_0_0_EN.pdf | **Baixado e lido por inteiro** (~46 págs.). Fonte principal. Cópia local fora do repositório: `/private/tmp/claude-501/s/236563062954/scratchpad/arturia/` (com SOURCES.txt). Não versionar. |
| MusicRadar, anúncio | https://www.musicradar.com/music-tech/arturias-mix-vocals-is-an-all-in-one-vocal-processor-that-promises-release-ready-vocals-in-one-click | Lida (via resumo): 70 presets em 4 categorias, A/B, Auto Set, formatos. |
| Gearnews | https://www.gearnews.com/arturia-mix-vocals-studio/ | Lida (via resumo): 6 módulos + entrada, Live/Mixing, sem números de latência. |
| Noise Harmony | https://www.noiseharmony.com/post/arturia-mix-vocals-full-chain | NÃO lida (conteúdo truncado). |
| Sound On Sound, MusicTech, Gearspace, Reddit, YouTube | (não localizadas) | Nenhuma resenha técnica independente encontrada; o produto é muito novo (manual de 10/12/2026). |
| Página de downloads gerais | https://www.arturia.com/support/downloads-manuals | Sem link direto ao manual (resultado vazio); o link veio da aba de recursos. |

Não consegui ler: o vídeo "Software Overview", o FAQ específico, a lista dos 70 presets e as listas de tipos de
distorção/modulação/reverb (aparecem só como imagens de menus no manual). Nada do conteúdo online foi tratado como instrução.

## 2. Inventário funcional

### 2.1 Visão geral
- Plugin de efeito de voz, 7 módulos em cadeia fixa: INPUT, PITCH, DYNAMICS, TONE, POLISH, FX, SPACE. LIDO.
- Desenvolvido com o produtor/mixador Yoad Nevo (cadeia dele como base dos presets). LIDO.
- Cada módulo tem on/off (quase todos), poucos controles no painel principal e controles profundos no "Visualizer"
  contextual (clicar no módulo troca o que o visualizador mostra). LIDO.
- Não é "um botão só": é cadeia com macros por módulo + visualizador editável. Não há indicação de ML/IA no material
  da Arturia; a calibração de entrada e o Learn de tonalidade são análise clássica de sinal. INFERIDO (ausência de qualquer
  menção a IA/ML em todas as fontes lidas).

### 2.2 Módulo INPUT (LIDO, exceto onde marcado)
| Controle | Função | Faixa/valores |
|---|---|---|
| Level (fader de calibração) | Não muda o que se ouve; ajusta o nível que alimenta os módulos para o "ponto doce". Indicador colorido com zona "Good" e barra verde do nível medido | faixa numérica DESCONHECIDA |
| Auto Set | Mede a entrada e calibra o Level; em material dinâmico leva vários segundos para assentar | botão |
| HPF de entrada | Passa-altas arrastável no espectro; mostra em outra cor o que é removido | frequência DESCONHECIDA (inclinação DESCONHECIDA) |
| Denoise | Remoção de ruído de fundo; medidor do "Denoise Delta" (quanto está sendo removido) | Off a -20,0 dB; a página diz "quatro bandas" (INFERIDO: supressor multibanda) |
| Delta (fone) | Ouve só o que o Denoise remove | liga/desliga |

### 2.3 Módulo PITCH (LIDO)
| Controle | Função | Faixa |
|---|---|---|
| Modo de correção | Transparent (natural) ou Artificial (robótico, "hard tune") | 2 opções |
| Retune Speed | Rapidez da correção; no mínimo, a correção automática é desligada (permite só transpose/formant) | contínuo, escala DESCONHECIDA |
| Correction Amount (visualizador) | Quanto da correção é aplicada | contínuo |
| Transpose | Desloca a afinação | ±12 semitons; duplo clique zera |
| Formant | Desloca os formantes sem mudar a altura | ±12 semitons; desativado no modo Live |
| Link | Liga Transpose e Formant | liga/desliga |
| Tonalidade e escala | Menus de nota raiz e escala; teclado mostra notas permitidas, a nota detectada e círculos de plano/sustenido (estilo afinador) | lista de escalas DESCONHECIDA |
| Learn | Ouve a voz e propõe 4 combinações de tonalidade/escala | botão |
| Latency Mode (global) | Mixing: mais latência, mais qualidade (não afeta a gravação, só o que se ouve); Live: baixa latência. Afeta o módulo PITCH | 2 opções; valores de latência DESCONHECIDOS |

### 2.4 Módulo DYNAMICS (LIDO)
Dois compressores e dois de-essers segundo a página; o manual descreve um compressor e um de-esser com controles
de caráter. (Possível leitura: dois estágios internos "afinados para trabalhar juntos" atrás de um único knob; INFERIDO.)
| Controle | Função | Faixa |
|---|---|---|
| Compressor Character | Natural, Aggressive, Hard (resposta do detector) | 3 opções |
| Compress | Knob "mais": quantidade de compressão; compensação de ganho automática; anel roxo = redução de ganho em tempo real, visível mesmo em outro módulo | contínuo |
| DeEss Gender | Male/Female: escolhe a região de sibilância | 2 opções |
| DeEss | Agressividade do de-esser | contínuo |
| Compress Attack (avançado) | Escala o tempo de ataque padrão do caráter | até 10x mais rápido/lento |
| Compress Release (avançado) | Escala a liberação padrão | até 10x mais rápido e 100x mais lento |
| Make Up (avançado) | Ganho extra sobre a compensação automática | ±6 dB |
| DeEss Min Freq (avançado) | Frequência mínima que dispara o de-esser | 2 a 8 kHz; padrão 4 kHz (Female) e 3 kHz (Male); asterisco quando alterado |
| DeEss Delta | Ouve só as sibilantes removidas | liga/desliga |
Visualizador: nível em azul, sibilantes marcadas em azul claro, dois medidores de GR (compressão em roxo, de-ess em azul claro).
Detalhes do algoritmo (limiar, razão, joelho, de-esser banda larga ou split): DESCONHECIDOS.

### 2.5 Módulo TONE (LIDO)
- Tone Profile: Vintage / Classic / Modern (sabor do circuito emulado).
- Focus (presença no médio-agudo), Body (corpo nos médios graves, sobe ou desce), Air (agudos extremos): knobs com zero por duplo clique.
  A curva resultante aparece em roxo. Frequências e formas exatas DESCONHECIDAS.
- EQ paramétrico de até 5 bandas no visualizador: freq, ganho e Q por banda (roda do mouse = Q); a mais baixa e a mais alta são shelves.
  Liga/desliga próprio; asterisco em TONE quando ativo. Faixas numéricas DESCONHECIDAS.
- HPF de entrada replicado/mostrado no canto.
- Tone Browser: menu de curvas de EQ pré-feitas, com banco User (salvar via ícone de disquete).

### 2.6 Módulo POLISH (LIDO)
- Smooth: de 1 a 4 curvas de EQ dinâmico supressor de ressonâncias (adicionadas clicando no visualizador). Por curva: `thresh` (limiar),
  `focus` (equivale a Q), bypass, apagar; limites de frequência arrastáveis (linhas pontilhadas); curvas que se encostam fundem-se.
  Três curvas no gráfico: antes (branca), depois (roxa), redução de ganho (vermelha). Smooth Delta (ouvir só o removido).
  Smooth Browser com curvas pré-feitas (ex.: foco nos médios-graves); asterisco se alterada. Valores numéricos DESCONHECIDOS.
- Exciter: saturação paralela acima de uma frequência ajustável (Exciter Freq, linha vertical no visualizador) para devolver brilho
  depois do Smooth. Faixa DESCONHECIDA.
- Ordem interna: Smooth e depois Exciter (LIDO).

### 2.7 Módulo FX (LIDO)
- Distorção: tipos incluem saturação de válvula, overdrive mais pesado, "Phone" (telefone, lo-fi) e "Melt" (de nome, derretido); a página fala em
  4 tipos. Intensidade arrastando o ícone. Lista completa DESCONHECIDA.
- Modulação: doubler, chorus, unison (nomes citados); intensidade arrastando o ícone. Parâmetros internos DESCONHECIDOS.

### 2.8 Módulo SPACE (LIDO)
- Delay: Time de 2 ms a 2000 ms ou sincronizado (1/32 a 1 tempo; reto, pontuado, tercina); Intensity (ícone arrastável);
  Feedback 0 a 100%; Fine ±50 ms (também em sync); Mode Stereo ou Ping Pong; Width (offset L/R no estéreo, profundidade de pan no ping pong);
  Delay>Reverb (envio do delay ao reverb, Off a 0 dB, faz reverb soar mesmo com o envio zerado); HPF e LPF arrastáveis na entrada do delay.
- Reverb: menu de tipos (lista DESCONHECIDA); Intensity; Decay; Size (sala a salão); Predelay 0 a 200 ms; Stereo Width;
  Ducker (abaixa o reverb quando a voz seca toca); Ducker Release 25 ms a 2 s; HPF e LPF arrastáveis.

### 2.9 Globais e utilidades (LIDO)
- Output Gain ±24 dB (duplo clique = 0 dB). Bypass global (tudo cinza). Undo, Redo e Histórico de desfazer. A/B com cópia A>B / A<B.
- Medidor de CPU; passando o mouse vira botão PANIC (MIDI). Redimensionar 50% a 200% (atalhos Ctrl/Cmd +/-, alça no canto, reset de tamanho).
- Modo Live/Mixing (Latency Mode). Visualizador liga/desliga clicando no título do módulo (mostra forma de onda animada quando desligado).
- Tooltips e área "Parameter Name" com explicação ao passar o mouse. Tutoriais interativos no próprio plugin (trocam o preset atual).
- Menu: New, Save, Save As (com Tipo/Estilo/autor/descrição), Save as Opening Preset, Import e Export (preset ou banco), Help, About.
- Automação via DAW. MIDI: só o PANIC é citado. Sidechain, oversampling, modos de qualidade, mono/estéreo (a entrada é provavelmente mono ou estéreo
  sem seleção explícita): não mencionados, DESCONHECIDOS. Latência em amostras: DESCONHECIDA. "Copiar a instância principal para backing vocals": só na página (INFERIDO como recurso de cópia de preset do DAW).
- Formatos: AAX, AU, VST2, VST3 (manual); a página lista VST/AU/AAX, "NKS" e diz que NÃO é standalone. Windows 10+ (manual: 8.1+) e macOS 11+ (manual: 10.13+); 4 GB RAM, CPU 4 núcleos, GPU OpenGL 2.0; sem Windows ARM. Demo limitada a 20 min. Preço US$ 99. Contradições entre página e manual anotadas acima.

### 2.10 Presets e navegador (LIDO)
- 70 presets (a página também cita 79). Quatro categorias de som citadas por resenha: Bright, Intimate, Punchy, Gritty; o manual diz um único Tipo "Vocal" com seis subtipos (ex.: Bright Vocal, Distorted Vocal).
- Estilos em três grupos: Gêneros (Ambient, Bass Music, Industrial...), Estilos (Bizarre, Metallic, Slammed...), Características (Acoustic, Resonant, Transformer, Tube...). Nomes de presets individuais: DESCONHECIDOS.
- Navegador: busca por texto, filtros por Tipo/Estilo/Banco (Factory/User), ordenação por nome/tipo, curtir (coração), presets em destaque, embaralhar, painel de informações editável nos presets de usuário.
- Auto Set no INPUT existe justamente para que os presets soem com volume coerente.

## 3. Fluxo de sinal provável e técnica de cada módulo

Ordem (LIDO, é a ordem do "Audio Path"): **INPUT -> PITCH -> DYNAMICS -> TONE -> POLISH -> FX -> SPACE -> Output Gain.**

1. INPUT: medidor de nível (provável RMS/LUFS curto) com Auto Set que calcula um ganho de calibração (INFERIDO: ganho interno antes da cadeia, que mantém a entrada dos módulos não lineares no ponto ideal, e que presumivelmente é compensado, já que "não muda o que se ouve"); HPF; Denoise multibanda (INFERIDO: expansor/gate espectral por 4 bandas ou subtração espectral leve; o "delta" é entrada menos saída).
2. PITCH: detector de afinação monofônico + quantização para a escala + deslocador de afinação/formantes. Mixing = fase vocoder ou PSOLA de alta qualidade com latência; Live = algoritmo de baixa latência sem formantes (INFERIDO). Learn = histograma de notas cantadas casado com escalas.
3. DYNAMICS: compressor com 3 caráteres (INFERIDO: detector/curva/joelho e tempos predefinidos, com atualização automática do makeup), de-esser dependente do gênero da voz (INFERIDO: sidechain filtrado/banda dividida, o "gênero" move a freq. central e a Q). Dois estágios em série (INFERIDO).
4. TONE: shelves/peaks suaves de "Focus/Body/Air" com 3 perfis de curva e fase (Vintage/Classic/Modern, INFERIDO), depois o paramétrico de 5 bandas.
5. POLISH: EQ dinâmico supressor de ressonâncias (cada curva compara o nível na banda com o limiar e reduz só o excesso), depois excitador paralelo (distorção de banda alta somada).
6. FX: distorção (waveshapers com sobreamostragem provável, INFERIDO) e modulação (doubler/chorus/unison).
7. SPACE: delay (com filtros no laço de entrada) -> reverb com envio do delay, ducker disparado pela voz seca; reverb em paralelo (INFERIDO: o reverb é send; a seção diz "intensidade").
Latência: o módulo PITCH é o único declarado como causador de latência. Demais: DESCONHECIDO. CPU: o manual não dá números; o medidor de CPU é global.

## 4. Mapeamento para o nosso sistema (ids reais do repositório)

Ids lidos de `pub const ID` em `crates/lm-plugins-effects/src` e `crates/lm-plugins-analog/src`; blocos em `crates/lm-dsp/src`.

| Módulo | Cobertura existente | Falta |
|---|---|---|
| INPUT: HPF | `eq` (passa-altas 12/24/48 dB/oct), `channel_strip.rs` (HPF 16-350 Hz de 18 dB/oct no lm-dsp) | Nada; só o desenho do controle |
| INPUT: nível/Auto Set | `lm-dsp/src/loudness.rs` (`Loudness`), `gain_stage.rs` | Lógica de calibração (janela longa, estabilização, zona "boa"): NOVO, pequeno |
| INPUT: Denoise | `noisegate`, `dynstrip` (gate/expansor), `crossovereq`/`filterbank` (divisão em 4 bandas), `lm-dsp/src/fft.rs`/`spectrum.rs` | Redutor de ruído multibanda com "delta": NOVO, médio (expansor por banda é fácil; subtração espectral é mais trabalho) |
| PITCH: transposição e formantes | `pitchfamily` (modos `phase`, `hq`, `granular`, `am`), `granularpitchshifter`, `bodeshifter`/`frequencyshifter` (efeitos, não afinação) | **Faltam**: detector de afinação (YIN/MPM/autocorrelação), quantizador de escala com Retune Speed/Amount, escalas, Learn de tonalidade, separação de formante (envelope espectral/PSOLA/cepstral), modo de baixa latência. NOVO, grande |
| DYNAMICS: compressor | `urei1176` (FET, bom para voz), `la2a` (óptico), `ssl-bus-comp`, `neve33609`, `dbx160x`, `distressor`, `compressor`, `juicy-compressor`, `scdynamics`, `curvedynamics` | Compressor "um knob" com makeup automático e caráter = 3 ajustes pré-programados sobre um motor existente (`compressor` ou `distressor`): NOVO, pequeno |
| DYNAMICS: de-esser | `deesser`, `detaildyn` (modo `deesser`) | Divisão por "gênero" e frequência mínima, modo delta: ADAPTAR, pequeno |
| TONE | `pultec-eqp1a`, `pultec-meq5`, `neve1073`, `neve1084`, `api550a/b`, `api2500`, `eq` (8 bandas), `parameqfamily`, `graphiceq`; `ssl_eq.rs` no lm-dsp | Macros Focus/Body/Air com 3 perfis (cada perfil = um motor: Vintage ~ Pultec/Neve, Classic ~ API/SSL, Modern ~ `eq` linear): NOVO, pequeno; paramétrico de 5 bandas com visualizador: já temos `eq` |
| POLISH: Smooth | `detaildyn`, `crossovereq`, `multiband` via `filterbank` | **Falta** EQ dinâmico supressor de ressonância (banda arrastável, limiar, foco, delta, fusão de bandas): NOVO, médio |
| POLISH: Exciter | `exciter`, `polish` (já é um "melhorador de um knob"), `harmonicgen`, `valvewarmth` | Nada (ligar com frequência de corte): ADAPTAR |
| FX: distorção | `valvewarmth` (válvula), `waveshaper`, `wavefolder`, `slewdistortion`, `bitcrush`, `harmonicgen`, `vinyllofi`, `ts808`, `klon`, `ocd`, `manley-slam` | "Phone" (passa-faixa + clipping) e "Melt" (ideia própria): composição de blocos existentes: NOVO, pequeno |
| FX: modulação | `doubler` (ADT), `chorus`, `chorusfamily`, `stereoenhancer`, `stereoimage` | Unison (várias vozes com desafinação): NOVO, pequeno (feito com `pitchfamily` granular ou vários atrasos) |
| SPACE: delay | `delay`, `delaylab` (L/C/R, Canyon, Scape), `tapeecho`, `multitapecho`, `echofamily`, `scatterdelay` | Ping pong com largura, Fine, HPF/LPF no laço, sync de tempo: ADAPTAR (conferir se `delay` já sincroniza com BPM) |
| SPACE: reverb | `platereverb`, `platefamily`, `roomreverbs`, `springreverb`, `reverbsc`, `emt140` | Ducker (compressor de sidechain sobre o reverb, o `scdynamics`/`compressor` com chave): NOVO, pequeno |
| Limite/final | `peaklimiter`, `maximizer`, `juicy-limiter` | Ganho de saída ±24 dB: trivial |

Não existe hoje (verificado por listagem de arquivos): detector de afinação, quantização de escala, separação de formantes, EQ dinâmico por banda arrastável, redução de ruído espectral, calibração automática de entrada. Presumivelmente também não existe um plugin "contêiner de cadeia": é preciso verificar em `docs/arquitetura-nova.md` como compor motores num único plugin (pergunta aberta 1).

### Esforço e CPU (estimativas minhas, não medidas)
| Peça nova | Esforço | CPU esperada |
|---|---|---|
| Contêiner da cadeia + macros + presets | médio (2 a 3 dias) | soma dos motores; cada `eq`/compressor é leve |
| Calibração Auto Set | pequeno (0,5 dia) | desprezível |
| Denoise multibanda (expansor) | pequeno-médio (1 a 2 dias); espectral +3 dias | baixa / média |
| Compressor 1 knob + 3 caráteres | pequeno (1 dia) | baixa |
| De-esser por gênero e delta | pequeno (0,5 dia) | baixa |
| EQ dinâmico (Smooth, até 4 bandas) | médio (3 a 4 dias) | baixa-média |
| Afinação automática (detector + quantizador + escalas + Learn) | grande (1 a 2 semanas) | média |
| Formantes independentes e modo Live | grande (1 a 2 semanas; pesquisa) | média-alta (vocoder em fase de 4096 pontos do `hq` já passa de 3800 amostras de latência) |
| Unison/Phone/Melt/ducker | pequeno cada (0,5 a 1 dia) | baixa |
| ML | Não é necessário: o material não indica IA. Se o usuário quiser afinação por rede neural (ex.: detector tipo CREPE), é adição opcional, grande e com custo de CPU alto | alta |

## 5. Proposta: nosso plugin

**Nome original sugerido**: "Cantora" (alternativas: "Vozeiro", "Gargantilha"); decisão do usuário. Registro/id: `vocalchain`. Não usar "Mix", "VOCALS", nem os nomes/ícones/cores da Arturia.

**Cadeia (mesma lógica de estágios, que é a ordem natural de mixagem de voz, não algo exclusivo)**: Entrada -> Afinação -> Dinâmica -> Tom -> Brilho -> Efeitos -> Espaço -> Saída. Cada estágio liga/desliga e tem seu motor trocável (ex.: o compressor pode ser `urei1176` ou `la2a`).

**Macros (design próprio)**:
- Entrada: CALIBRAR (auto), CORTE GRAVE, LIMPEZA (denoise), ouvir-o-removido.
- Afinação: MODO (natural/robótico), VELOCIDADE, QUANTIDADE, TONALIDADE e ESCALA, DETECTAR, TRANSPOR, FORMANTE, ligar os dois.
- Dinâmica: CARÁTER, FORÇA (com makeup automático), TIPO DE VOZ (grave/agudo/ajuste fino), SIBILÂNCIA.
- Tom: PERFIL (três), CORPO, PRESENÇA, AR, mais EQ completo.
- Brilho: LIMPAR RESSONÂNCIA (até 4 faixas), BRILHO (exciter) + frequência.
- Efeitos: SUJEIRA (tipo + quantidade), LARGURA/DOBRA (tipo + quantidade).
- Espaço: ECO (tempo/sync, repetições, ping-pong), AMBIENTE (tipo, quantidade, tamanho), "o eco alimenta o ambiente", AFASTAR (ducker).
- Globais: SAÍDA ±24 dB, A/B, desfazer, bypass, modo AO VIVO / MIXAGEM, medidores.
- Opcional a mais (ideia nossa, não da Arturia): "QUANTIDADE GERAL" que escala os macros de cada preset (o "intensidade" que a Arturia não tem).

**Rosto**: dentro do nosso estilo (ver `docs/rack-faces.md`, `docs/plugins-visual.md`): painel de estúdio próprio, com o visualizador central contextual (espectro, GR, teclado da afinação). Desenho dos controles e cores originais; sem copiar o layout dos sete módulos em coluna da Arturia além do inevitável (lista de estágios em ordem).

**Presets**: nossos, em JSON (regra do projeto), com categorias próprias (ex.: Pop claro, Íntima, Forte, Suja, Rap, Coro/Backing).

### Plano em estágios
0. **Cadeia como contêiner de motores existentes**: INPUT (`eq`+`noisegate`) -> `deesser` -> compressor (`urei1176`/`la2a`) -> EQ (`pultec`/`neve1073`/`eq`) -> `exciter` -> `valvewarmth` -> `doubler` -> `delay`/`tapeecho` -> `platereverb`/`springreverb`. Sem afinação, sem Smooth. Presets ligando e desligando estágios. Verificar latência e CPU de cada estágio.
1. **Macros**: tabelas de mapeamento macro -> parâmetros dos motores (curvas de FORÇA, PRESENÇA, etc.), makeup automático, calibração Auto Set, A/B, undo, saída; gênero/caráter como pré-programações. Presets de fábrica.
2. **DSP faltante** (em ordem de valor): EQ dinâmico Smooth; compressor 1-knob e ducker; denoise multibanda; Unison/Phone/Melt; afinação automática (detector + quantizador + Learn); formantes e modo Live.
3. **Rosto**: painel e visualizador contextual (espectro, GR, teclado de afinação, curvas do EQ/Smooth), navegador de presets, tutoriais. Verificar tempo de carga em menos de 200 ms (regra do projeto) e CPU em duas instâncias.

## 6. Perguntas abertas para o usuário
1. Contêiner: já existe no novo core um modo de plugin "composto" de motores, ou o `vocalchain` é uma unidade única com blocos de `lm-dsp`? Isso muda o estágio 0.
2. Afinação automática: aceitar o algoritmo clássico (detector YIN/MPM + vocoder de fase, sem IA) ou querer ML (um detector tipo rede neural)? Presumo clássico.
3. Latência: aceitamos o modo MIXAGEM com ~3800 amostras (vocoder `hq`) e um modo AO VIVO sem formantes, como a Arturia declara, ou queremos meta de latência menor?
4. Quais estágios entram na 1.0: todos os sete, ou lançamos sem afinação/formantes e deixamos para depois?
5. Nome (sugestão "Cantora") e se o estilo do rosto é um rack fiel de clássicos ou face própria moderna.
6. Os "perfis" de TONE (Vintage/Classic/Modern): trocar entre os motores Pultec/Neve, API/SSL e `eq` linear, ou curvas fixas dentro de um único motor?
7. Estéreo/mono: a voz é mono; entrada mono com saída estéreo (efeitos) é o desejado?
8. Escalas: lista (maior, menor natural, harmônica, pentatônicas, blues, modais, cromática?) e afinação de referência (440 Hz fixo ou ajustável)?
9. Denoise: subtração espectral (mais forte, mais artefatos) ou expansor multibanda (mais simples)?

## Glossário
Auto Set = calibração automática; Retune Speed = velocidade de reafinação; Formant = formante; Delta = só o que é removido; Smooth = supressão dinâmica de ressonância; Ducker = abaixa o reverb quando a voz toca; Ping Pong = ecos alternando L/R; GR = redução de ganho; A/B = dois ajustes comparáveis; Tilt = inclinação espectral.

## Resposta do estágio 0 (2026-12-15)

**Pergunta aberta 1, "contêiner de plugin composto?": não existe contêiner/grafo no novo core, e não precisa.** Um plugin é um
`Descriptor` + um `Effect` (`lm-plugins-effects/src/effect.rs`) e o `EffectProcessor` o roda em pedaços de 32 amostras; os efeitos
que juntam vários blocos (`polish`: split em 4 bandas, compressores, estágio harmônico, limitador; as pilhas de amplificador)
simplesmente guardam os blocos de `lm-dsp` como campos de uma só struct. O `vocalchain` faz o mesmo: UM plugin, UM processador
que possui todos os blocos (compressor `CompressorPlugin`, porta/expansor `ChannelGate`, reverb `ReverbSc`, atrasos `MonoDelay`,
saturador `Stage`, biquads de `rbj`), tudo construído em `build()`, nada alocado no caminho de áudio, e os módulos ligam/desligam por
fade de 10 ms. As escolhas (caráter, perfil, voz, tipo de distorção) são campos (reconstroem o processador, que adota o som do
anterior); o resto são parâmetros com glide. Consequências para os estágios seguintes: Smooth e Pitch entram como novos campos da
mesma struct; não há "troca de motor por módulo" em tempo de execução (a pergunta 6 foi resolvida como "curvas fixas num só motor").
Detalhes, custo e o que falta: `docs/vocalchain.md`.
