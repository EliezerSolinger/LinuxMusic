# Auditoria da mixagem (LinuxMusicBeta)

Escopo desta rodada: árvore estável `/private/tmp/claude-501/wt/mix-audit` (HEAD e9c163dea), renderização offscreen
com `crates/lm-gui/src/tests_mix_audit.rs::mix_audit_shots` (`LM_SHOTS=/Users/castrot1/Desktop/ui-checks/mix-audit`).
Eventos simulados no próprio gpui; nenhum input no sistema.

O que foi feito: sessão com 26 canais no documento real (2 retornos, 24 canais de mix com nomes de bateria, baixo,
guitarras, teclado, vozes, Baixo LM, sampler, efeito; faders, mute/solo, mono, Ø, envios para reverb e delay), página
Mixagem aberta pela ação `ShowMixing`, dois quadros renderizados. Não foram feitos: áudio (nenhum item de áudio nem
fonte de sinal nas faixas, então medidores e níveis não foram medidos), roteamento de sidechain, automação, grupos
de faders, export, undo, copiar/colar, salvar/reabrir e medições de latência/pan.

## Crítico

1. **O commit HEAD não compila (`lm-io`).** `crates/lm-io/src/disk.rs` usa `i.gaps`, `i.lags` e `t.lags`, mas as
   structs `OpenInput` e `OpenTake` não têm esses campos. Erros E0560/E0609/E0063. Na árvore principal há um
   `disk.rs` não commitado que declara os campos, mas ele depende de `RecordPlan::latency_of` (ausente no HEAD).
   Reprodução: `cargo test -p lm-gui --lib --no-run` na worktree. Esperado: compilar. Ocorrido: falha em lm-io.
   Para auditar, a worktree recebeu um shim local (campos adicionados e inicializados com vazio). Não é correção.

## Visual (medido na captura mix-01-desk-24ch.png, 1920x1080 lógico)

2. **Só ~16 tiras cabem na tela com 26 canais.** O desk rola na horizontal e não há visão geral (minimapa, lista de
   canais ou indicador de posição). Referência REAPER/SSL: lista ou miniatura de canais. Dado: a rolagem é
   horizontal e a ação "Próximo canal" é a única forma de achar os canais ocultos (não testada por clique).
3. **Nomes cortados na base da tira.** Aparecem "Tom" (de "Tom 3"), "Reverb Re...", "Delay Ret...". Sem tooltip
   visível com o nome completo nesta captura. Esperado: nome completo ou tooltip, como no REAPER.
   **Corrigido:** o nome completo sai no tooltip da tira (`gear::tip_text`); nomes com mais de 10 caracteres quebram em duas linhas (6,4u, em vez de cortar em 10 caracteres); corte só acima de 24. Captura: `ui-checks/mix-fixes/strips-1-3-100pct.png`.
4. **Legendas da seção DYNAMICS sobrepostas.** "THRESHOLD" e os valores "-20 ... 0" colidem com os rótulos "RATIO
   COMPRESS" e "RANGE EXPAND". Texto de 6-7 px, ilegível em 1080p.
   **Corrigido:** legendas de DYNAMICS postas abaixo dos valores das escalas (`s_put_legend`), seção ampliada de 177 para 200 unidades, botões de rota em 175. Captura: `ui-checks/mix-fixes/strips-1-3-100pct.png`.
5. **Escalas tipo 20/14/10/6/3 minúsculas.** Escala do medidor de gate/expander sem legibilidade.
   **Corrigido:** números 20/14/10/6/3 em 6,6u negrito, passo de 6,2u; F ATT descido para não cobrir o "3". Captura: `ui-checks/mix-fixes/strips-1-3-100pct.png`.
6. **Ø aceso em amarelo** nos canais "Kick Out" e "Snare Bottom" (fase invertida gravada). Bom, mas o botão é
   pequeno e não há diferença clara entre Ø ligado e o rótulo 48V/TRAFO vizinho.
   **Corrigido:** lâmpada acesa ao lado do Ø quando a fase está invertida (canal 3 em `ui-checks/mix-fixes/phase-ch3-inverted-100pct.png`); botão Ø com 10u de altura; PAD e +48V descidos e +48V alargado para não cortar o texto.
7. **Canais de retorno:** os botões PRE e os knobs de envio ficam apagados (correto), mas o texto "FX SENDS 1-4"
   aparece igual nos retornos e nos canais de mix, sem indicar que são retornos.
   **Corrigido:** canais de retorno com cabeçalho RETORNO ("Recebe os envios / dos canais") e sem linhas de envio nem PRE. Captura: `ui-checks/mix-fixes/strips-1-3-100pct.png`.
8. **Painel de efeitos à direita vazio** ("Sem efeitos") ocupa a altura toda; o botão "Adicionar Efeito" fica
   longe da área de trabalho. Não medido com efeito carregado.
   **Corrigido:** botão "Adicionar Efeito" dentro do rack vazio (`ef-add-empty`, em `screens/effect.rs`); o do rodapé permanece.
9. **Medidores zerados** (LUFS -101.2, TP -94.0, VU parados) porque não há sinal. Não é defeito, mas impede
   verificar o caminho de áudio.
10. **Master:** a escala 10/5/0/5/10/20/30/40/60/∞ não tem leitura numérica de dB no fader. Falta feedback
    numérico ao arrastar (conferir em tela com interação).
   **Corrigido:** readout "+0.0 dB" ao lado do VCA de cada canal e acima do fader master (estilo do medidor de pico). Não editável por digitação, como os demais medidores da mesa.

## Não verificável sem a tela ou sem áudio

- Ganho de entrada e HPF/EQ: o knob existe, mas valores e resposta só se confirmam com sinal.
- Compressor e gate: sem sinal não há GR; falta medir a atuação.
- Sidechain (kick → baixo), envios pre/pós, grupos/VCA, automação de fader e envio: não exercitados.
- Latência de plugins com lookahead (Juicy Limiter) e compensação dos caminhos paralelos: não medido.
- Lei de pan (constante, -3 dB) e soma dos barramentos: não medido.
- Solo-safe, copiar/colar configurações do canal, undo de movimentos de mix, salvar/reabrir, exportar a mix:
  não exercitados.
- Contagem de cliques e de teclas por tarefa: não medido (nenhuma tarefa completa foi executada).
- Tooltips, acentos pt-BR, foco após diálogos: não verificados nesta rodada.

## Capturas

- /Users/castrot1/Desktop/ui-checks/mix-audit/mix-01-desk-24ch.png
- /Users/castrot1/Desktop/ui-checks/mix-audit/mix-02-desk-meters-live.png (gerada, não revisada)

---

# Parte técnica: medições com áudio real (sessão offline, exportação)

Método: testes de sessão em `/private/tmp/claude-501/wt/mix-audit/LinuxMusicBeta/crates/lm-session/tests/mix_audit.rs`
(com `tests/mixaudit/mod.rs`), documento real, faixas de áudio sintéticas importadas, exportação offline em WAV float
a 48 kHz, medida por Goertzel, RMS, pico verdadeiro (4x) e `lm_dsp::loudness::Loudness`. Nenhuma entrada no sistema.
Reproduzir: `cargo test -p lm-session --test mix_audit -- --nocapture --test-threads=1` (cada linha `AUDIT ...`).
Esta parte invalida o item 9 e parte da seção "Não verificável" acima (áudio agora medido). O que não é possível sem
tela continua na seção acima e na parte interativa.

## Mix completo feito de ponta a ponta (24 canais, 32 s, 16 compassos)

- 15 stems de áudio escritos em `/Users/castrot1/Desktop/mix-audit/stems/` (Perc em 44,1 kHz/16 bit de propósito)
  importados por `lm_io::import_file` mais a mesma edição que `files::add_audio_track` faz; 9 trilhas MIDI
  (Zyn x3, Baixo LM x2, TripleOscillator x2, testsine x2) por arquivos .mid + ação `midi.import`; canais criados por
  `mixer.create_channels_for_outputs`; 4 barramentos (Bateria, Baixo, Música, Voz), envios FX1 (plate) e FX2 (delay),
  sidechain kick -> compressor do barramento Música, automação de fader, HPF e compressão no rack dos canais.
- Master: EQ (insert `eq`), Juicy Compressor (cola), Juicy Limiter (ceil -1 dB, ATT 2 ms). Sem o ganho do limitador:
  LUFS-I -19,40. Com GAIN +5,4 dB (2 iterações, à mão): **LUFS-I -14,00, LRA 6,3 LU, pico verdadeiro -2,42 dBTP, pico de
  amostra L -2,44 / R -3,08 dBFS, 34,00 s (32 s + 2 s de cauda fixa), correlação 0,97, DC 2e-5, sem não-finitos**.
- Arquivos: `/Users/castrot1/Desktop/mix-audit/mixagem-final.wav`, projeto em `/Users/castrot1/Desktop/mix-audit/projeto-mix`.
- Obstáculos para terminar a mixagem (viram itens abaixo): M-1, M-2, U-1, U-2, U-3, U-4, W-6, W-7. Tempo de importação:
  26-79 ms por stem de 32 s a 48 kHz; 587-750 ms a 44,1 kHz/16 bit (conversão de taxa, 20x mais lenta); `midi.import`
  31-286 ms. Exportação de 24 canais com Zyn/Baixo LM: 8 s de áudio em 1,86 s (4,3x tempo real).

## Resultado errado

- **W-1 Sobrecarga do estágio de ganho muda o canal por ~1,3 s.** Repro: canal mono, `rack.tube.drive` 0,9 (+52 dB), seno de
  4 kHz a -34 dBFS (satura). Esperado (SSL/REAPER): saturação/clip audível, sinal continua. Ocorrido: pico 0,17 nos primeiros
  10 ms e depois zero digital (-180 dB) por ~1,3 s, inclusive para um seno de -70 dBFS que viria depois; volta sozinho
  em ~1,4 s. Em ganho +60 dB com entrada de -70 dBFS (sem clip) a resposta é plana (+60,0 dB de 200 Hz a 12 kHz): o defeito
  é só na sobrecarga. Teste `c3d_overload_recovery`.
- **W-2 A exportação sai atrasada pela latência dos plugins.** **Corrigido:** o compilador calcula a latência da saída
  do master (`Compiled::output_latency`, a PDC até o master) e a exportação descarta esse tanto do início
  (`Latency::whole_output` em `lm-session/src/export.rs`). Teste `w2_export_is_on_the_timeline_with_plugin_latency`
  (impulso em 24000 exato, ATT 5 ms/TP, TP off, ATT 20 ms, bypass; sozinho e somado a B) e
  `w2_stems_of_channels_with_different_latency_line_up`. O caminho de tempo real usa os mesmos atrasos de feed da PDC
  (alinhamento por construção), mas não foi medido com dispositivo. Repro: canal com Juicy Limiter (ATT 5 ms, true peak ligado),
  impulso em 24000 amostras. Esperado: 24000 (REAPER compensa o início do render). Ocorrido: 24264 (+264 amostras, 5,5 ms);
  ATT 20 ms: 24984 (+984, 20,5 ms); limitador em bypass: 24000. A compensação entre canais funciona (impulsos de A e B
  coincidem, um só pico 0,80). Consequência: stems exportados de canais com latências diferentes não se alinham entre si.
  (Só o caminho offline foi medido; o tempo real não.) Teste `g2_pdc`.
- **W-3 Pasta de faixas não age sobre as filhas.** **Corrigido (VCA, não soma):** a pasta não soma áudio (como manda
  a `arquitetura-nova.md`: "somar é trabalho da mesa"); o volume da pasta e os das pastas acima multiplicam o ganho da
  faixa (`HostParam::factors` no `lm-render`, `PNode::gain_factors` no `lm-compile`), o mudo de uma pasta silencia as
  filhas e o solo de pasta solo as filhas. Teste `w3_folder_volume_mute_and_solo_act_on_their_children` (inclui pastas
  aninhadas: 0,5 × 0,5 = −12 dB). Automação do volume da pasta segue a mesma via (slot e curva). Repro: faixa `folder` com filha; volume da pasta 0,5, mute, solo.
  Esperado (REAPER): fader da pasta escala as filhas, mute silencia, solo isola as filhas. Ocorrido: +0,00 dB, filha segue
  audível (-26,1 dB igual), solo da pasta sem efeito. `d1_buses_folders_vca_parallel`.
- **W-4 Fairchild 670 com curva não monotônica.** Ganho (dB) por entrada -50/-40/-30/-20/-10/-6/-3/-0,5 dBFS, amount 0,7
  ratio 0,6: +19,6 +19,6 +13,6 +2,3 -10,0 -5,6 **+2,0 +1,3**. Acima de -6 dBFS a saída volta a subir. RCA BA-6A: -5,9 -6,3
  -6,9 -7,6 (quase sem taxa nos picos). `a2_compressor_and_gate_transfer`.
- **W-5 Teto do limitador não valia no pico verdadeiro.** **Corrigido (teto).** Medido com `w5_master_limiter_holds_the_true_peak_ceiling`
  (referência de 16 fases, 64 taps): ceil −1 dB, TP ligado: −0,964 dBTP antes, **−0,994 dBTP** depois. Causa medida: o
  estimador de 4x só lê 3 pontos entre amostras, e um pico que cai entre dois pontos da grade (até 0,17 dB para um tom perto
  de fs/4) não era visto; o `clamp` da saída não participava (pico de amostra exatamente no teto, sem clipe). Correção em
  `TruePeak` (`juicy_core.rs`): a grade de 4x passa a incluir o ponto 1/4 antes do centro e a próxima amostra, e cada
  máximo local da magnitude é refinado pelo vértice da parábola pelos três pontos vizinhos. A latência (24 amostras) não
  mudou. Testes do Juicy (`tests/juicy_limiter.rs`, unitários) passam. **Aberto:** com o fader do master acima de 0 (ganho
  depois do limitador) o pico exportado passa do teto: a ordem da cadeia está errada, não corrigido.
- **W-6 Exportação em 16 bit corta sem avisar.** **Corrigido:** o relatório da exportação traz `clipped` (amostras em
  fundo de escala ou acima) e a sessão mostra o aviso `session.export.clipped`; o TPDF vem ligado por padrão em 16 bits
  (`dither` ausente = ligado em 16 bits, desligado nos outros) e só se aplica quando a palavra diminui. Testes
  `w6_clipped_samples_are_counted` e `w6_export_tail_ends_at_silence_and_clipping_is_counted`.
  **Cauda com hiss (M-5):** o chiado do desk fica em torno de −91 a −81 dBFS e nunca chega a −90 de pico, então o corte a
  −90 batia no teto de 30 s (arquivo de 30,2 s). Agora (`TailTrim` em `export.rs`) a cauda termina no que vier primeiro: o
  último quadro acima de −90 dBFS, ou o último bloco de 100 ms acima do piso da própria cauda + 3 dB (piso = nível do
  último segundo, só se estável dentro de 3 dB e abaixo de −60 dBFS); o hiss continua ligado. Teste
  `w6_export_tail_ends_when_the_sound_decays_into_the_hiss`: reverb sobre rajada de 0,2 s, arquivo de 4,80 s (era 30,2 s). Mix com pico +6 dBFS (soma de 4 canais a +13,8 dBFS em float): WAV 16 bit
  com 81019 amostras em escala cheia, nenhum aviso (notices vazio), nenhum relatório de pico. Esperado: aviso de clip /
  relatório de pico, como o REAPER.
- **W-7 O knob COMPRESS adiciona make-up automático grande e não há make-up separado.** Ganho para sinais abaixo do limiar:
  amount 0,5/ratio 0,5: +7,2 dB; amount 1/ratio 1: +23,9 dB (e -16 dB no pico). Em paralelo (canal A seco + B esmagado) a soma
  fica +10 a +13 dB acima do seco em todas as frequências. Para comparar antes/depois é preciso reajustar o volume.

## Funcionalidade ausente

- **M-1 Solo-safe não existe** **Corrigido:** campo `soloSafe` no canal (ligado por padrão nos retornos FX). Um solo
  nunca silencia um canal solo-safe. Modelo único de solo: o solo de faixa e o de canal se somam (a faixa soloada e os
  canais que ela alimenta tocam com os canais soloados), e nenhuma combinação deixa tudo mudo. Testes
  `m1_track_solo_and_channel_solo_add_up` e `m1_solo_safe_return_is_not_silenced_by_a_solo`.
  Escolha de mudo × envio pré-fader (convenção SSL): o mudo do canal corta a saída pós-fader e os envios pós-fader; o
  envio pré-fader continua soando (é tomado antes do fader, como nas auxiliares de monitor do SSL). O solo corta os
  pré-fader dos canais não soloados. Mantido como estava; documentado aqui. (nenhum campo no esquema; não há como manter retorno/barramento audível sob solo). Solo por canal
  mantém os destinos do canal soloado (bom) e solo + mute no mesmo canal: mute vence (bom).
- **M-2 Automação limitada.** **Corrigido (envios FX):** um envio ausente vale 0, então ele é automatizável desde o
  início (`param_exists` em `lm-doc/src/rules.rs`). Teste `m2_fx_send_is_automatable_before_it_is_ever_set`.
  Pendente: a quantidade do envio genérico (`sends[n].amount`) ainda não é alvo de automação. O envio FX1-4 só é automatizável depois de ter sido movido uma vez (campo ausente ->
  `doc.automation.no_such_param`); a quantidade de um envio genérico (`sends[n].amount`) não é alvo de automação. O degrau
  é exato (amostra 24000, delta 0) mas é um degrau duro em um passo (0,1993 -> 0,0498), que clica; rampa linear ok
  (ganho 0,498 em 0,75 s, passo máximo igual ao ideal 4,2e-5).
- **M-3 O compressor do rack do canal não tem entrada de sidechain externa** (só inserts: Juicy, noise gate, etc.). Via insert
  funciona: kick -> compressor do baixo, redução -12,6 dB no ataque do kick, -8,7 dB em +50 ms, -3,5 dB em +100 ms,
  -0,5 dB em +200 ms; sem sinal de chave entre os kicks: -0,01 dB. Envio pós-fader com fader do kick em 0 não dá chave (esperado).
- **M-4 O master não tem EQ no rack** (tube, estéreo, compressor de barramento, trafo). Foi preciso inserir o plugin `eq`.
- **M-5 Sem normalização/alvo de loudness na exportação** **Parcial:** o pedido da exportação já tinha
  `normalize: lufs` (padrão -14 LUFS-I). A cauda agora é cortada no silêncio (−90 dBFS) com teto de 30 s
  (`TAIL_CAP_SECONDS`), no lugar dos 2 s fixos, mas **não termina** com o desk ligado: o canal tem um piso constante de
  cerca de −81 dBFS (rms) desde o primeiro segundo (medido, teste `w6_export_tail_ends_at_silence_and_clipping_is_counted`,
  que falha com 30,5 s). Causa no caminho de canal do desk (analógico), não identificada. Pedido: decidir se o limiar é
  relativo ao piso do desk ou se o piso some em silêncio digital. (não achado no caminho de sessão): o ajuste para -14 LUFS foi por
  tentativa (ganho do limitador +5,4 dB, 2 renders). Cauda da exportação fixa em 2 s no alvo padrão (reverb de 3 s é cortado:
  -59 dB em +2,0 s, -68 dB no fim).
- **M-6 A exportação respeita o solo ativo**: com um canal em solo o arquivo sai só com ele, sem aviso. Sem opção "ignorar solo".

## Usabilidade

- **U-1 Dois canais por faixa.** **Corrigido:** `mixer.create_channels_for_outputs` cria um canal por saída, sem o
  canal de grupo extra: faixa com uma saída vira um canal com o nome da faixa ("Kick"); faixa com várias saídas (kit de
  bateria) vira um canal por porta ("Kick kick"). Testes em `tests/arrange.rs`
  (`a_track_with_one_output_gets_one_strip_named_after_it`). `mixer.create_channels_for_outputs` cria "Kick" (saída m:0) e "Kick main" (saída para o
  barramento); 15 faixas viraram 30 tiras (24 faixas = 48). O sinal da faixa vai no "main". A tira "pai" parece vazia
  (não verifiquei se carrega algo). Nomes com sufixo " main" em inglês.
- **U-2 `midi.import` com `track` não importa na faixa indicada.** **Corrigido:** com `track`, as notas e itens do
  arquivo entram na faixa indicada (ela mantém instrumento e lugar na mesa; nenhuma faixa nem canal novo). Volume e pan
  do arquivo não são aplicados nesse caso. Teste `u2_midi_import_into_the_chosen_track`. Cria uma faixa nova (nome do arquivo, "MIDI 1") sem
  instrumento e deixa a faixa de instrumento criada antes com 0 itens. Resultado silencioso até trocar o instrumento por outra
  etapa. Só `at` é usado pelo código. Obstáculo real para o fluxo "criar instrumento, depois importar MIDI".
- **U-3 Retornos FX 1-4 nascem vazios.** **Corrigido em parte:** os quatro retornos nascem vazios, mas com nome que diz
  para que servem ("FX 1 (reverb, vazio)", "FX 2 (delay, vazio)", "FX 3 (vazio)", "FX 4 (vazio)"). Tentou-se carregar
  `platereverb` e `delay` por padrão; **desfeito**: com entrada zero eles põem cerca de −73 dBFS nos dois lados do master
  (medido), o que quebra o teste de canal `trim_mono_phase_swap_and_the_pre_faders`. Um segundo retorno com o mesmo número
  é recusado pela regra `fx_returns` (erro `doc.fx.duplicate`, nada muda). Teste
  `u3_fx_returns_have_defaults_and_a_duplicate_is_refused`. Pendente: o ruído dos plugins de reverb e delay com entrada zero
  (defeito do plugin, não do retorno). O envio FX1 a 1,0 soma o próprio sinal seco de volta até o usuário carregar um reverb
  no retorno. Dois retornos marcados com o mesmo `fx` n: o segundo é ignorado sem aviso (só o primeiro conta).
- **U-4 Escalas dos knobs sem referência em dB.** GAIN (`rack.tube.drive`): 0 = -137 dB, 0,02 = -66, 0,05 = -42, 0,1 = -24,
  0,15 = -13, 0,2 = -6, **0,25 = 0 dB (padrão)**, 0,3 = +4, 0,5 = +20, 0,7 = +36, 1,0 = +60 dB (80 dB por unidade, linear em dB
  acima de 0,25). HPF vai só de 16 a 350 Hz (valor 400 é rejeitado, e 350 Hz a 18 dB/oit tira 15 dB já em 200 Hz). Limiar do
  gate não é em dBFS (limiar -10: fecha abaixo de ~-35 dBFS).
- **U-5 Mute/solo/pré-envio.** Mute do canal não corta envio pré-fader (-19,9 dB continua no aux); REAPER corta. Há solo de faixa e
  solo de canal independentes: solo de faixa A + solo de canal B -> silêncio total.
- **U-6 Canais iguais não anulam.** Tolerância de componentes ligada por padrão: A + B invertido, mesmo ajuste -> resíduo -48,7 dB
  (-154 dB com TOL desligado). Esperado em A/B de fase; deve ficar visível (TOL aparece como botão pequeno).
- **U-7 Fase/mono medidos corretos** (ver abaixo), mas o "Ø" e "MONO" ficam em botões minúsculos (ver parte visual).

## Visual (captura nova)

- `/Users/castrot1/Desktop/ui-checks/mix-audit/mix-01-desk-24ch.png` revisada: a 14ª tira (Tom 3) aparece cortada
  ("Tor") na borda direita do desk; escalas de fader sem leitura numérica; seção DYNAMICS com legendas coladas.

## Medido e correto (nada a fazer)

Trim +6,0 dB exato; PAD -20,0; HPF 18 dB/oit (-3,0 dB na frequência, 100 Hz: 30 Hz -31,5 dB, 60 Hz -13,5); LPF 3 kHz (4 kHz -6,2;
8 kHz -17,1); EQ HF +12 em 8 kHz (+5,9 no canto, +12,3 em 16 kHz), LMF +12 em 1 kHz (+11,9), LF +12 (+12,2 em 30 Hz); EQ em
bypass exato 0,0; transformador -0,2 dB em 16 kHz. Pan canal mono: -2,91 dB cada lado no centro, pan 0,5: -0,59/-8,24;
pan total: zero no outro lado; canal estéreo é balanço (0 dB no centro). Mono (soma) de fonte fora de fase cancela -180 dB;
inversor de fase: -43 dB (tolerância, não perfeito). Barramento: 4 canais coerentes +12,00 dB, fader do barramento 0,5: -6,06 dB;
fader de faixa 0,5: -6,02; VCA 0,5 em 2 de 4 canais: +9,51 dB (esperado +9,54), VCA mute remove; VCA escala o envio pós-fader
(-6,02). Envio FX 0,5: -5,98 dB; PRE ignora o fader (-30,9 dB com fader 1,0/0,5/0), pós segue (-36,8 / -81 dB); envio genérico
pré com fader 0: -19,9 dB. Delay: primeira repetição em 250,38 ms, cada repetição -6,0 dB (fb 0,5). Reverb plate: decaimento
contínuo. Ordem de inserts muda o resultado (comp->limitador -14,0 dB vs limitador->comp -15,1 dB em -3 dBFS); bypass dos
dois inserts igual ao sem inserts. Salvar/fechar/reabrir/exportar: bit a bit idêntico (com hiss ligado); duas exportações
seguidas idênticas; um passo de undo por edição (4 edições = 4 passos; undo/redo corretos); edições não salvas sobrevivem ao
fechar (autosave do diário). Todos os 24 canais (áudio, Zyn, Baixo LM, TripleOscillator, testsine) soam; sem NaN.

## Não verificável aqui (continua precisando da tela ou do tempo real)

Medidores (VU/LUFS ao vivo, balística), compensação de latência em tempo real (só o export offline foi medido), tooltips, acentos
pt-BR, contagem de cliques, importação por arrastar/soltar e diálogos (a parte interativa tem outro módulo), clique em degrau de
automação ao vivo.

## Sessão interativa (continuação do Haiku, concluída)

**O que foi feito:** uma sessão de mixagem inteira pela interface, sem tocar na tela nem no teclado reais: projeto novo com nome, 24 stems (2 pelo diálogo de importação, 22 por arrastar e soltar), MIDI guia, renomear e colorir faixas, pasta "Bateria", 2 faixas de instrumento pelo explorador (Baixo LM e ZynAddSubFX), 4 canais novos na mesa e o roteamento deles, gestos de mesa (ganho, HPF, LPF, EQ, dinâmica, fader), solo/mudo, envios, inserts pelo explorador (Reverb no retorno FX 1, Juicy Compressor no baixo, EQ na voz), cadeia do master (EQ, Juicy Compressor, Juicy Limiter com teto −1 dB), exportação pela tela de exportação, salvar, fechar (abrindo outro projeto) e reabrir comparando o estado.

**Exportação:** `/Users/castrot1/Desktop/mix-audit/mixagem-interativa.wav` (WAV 24 bits, 44,1 kHz, estéreo, 20,0 s; pico −0,996 dBFS, loudness −9,9 LUFS segundo o relatório da tela). Uma primeira exportação, com o teto do limitador ainda em 0 dB, deu pico +0,004 dBFS: o teto −1 só entrou depois de girar o botão (ver item 7).

**Capturas:** `~/Desktop/ui-checks/mix-interactive/` (50 PNG, do `00-abertura` ao `39-click-campo-nome`; o nome diz o passo).

### Como o harness foi consertado (por que o Haiku travou)

- **Causa do bloqueio (artefato do harness, não do app):** o Haiku mandava `window.dispatch_event(KeyDown{prefer_character_input: true})`. No GPUI de teste só `Window::dispatch_keystroke` (gpui `window.rs`, `dispatch_keystroke`) entrega o `key_char` ao `InputHandler` do campo em foco; `dispatch_event` de um `KeyDown` cru não passa por ali, então as letras viravam atalhos. Além disso a janela headless começa inativa e, sem o `Root` do gpui-component, a tecla Tab não anda entre campos.
- **Solução:** dois passes sobre a mesma sessão. **Passo 1** `a_mix_session_through_the_interface` (`#[gpui::test]`, `TestAppContext`, `Workspace` real dentro de `Root`, janela ativada, `LocalPort`/`Session` reais no dispositivo Dummy): botões achados por `debug_bounds`, texto por `simulate_input` (InputHandler), diálogo nativo por `simulate_path_prompt_response`, arrastar e soltar por `FileDropEvent` (precedido de um movimento do ponteiro, senão o primeiro drop depois de um diálogo nativo se perde no TestPlatform), roda do mouse por `ScrollEvent`, e o explorador (janela própria) por um `VisualTestContext::from_window`. Cada gesto vira uma linha em `/private/tmp/claude-501/s/854307269177/scratchpad/mix-interactive-ops.txt`. **Passo 2** `the_session_replayed_for_screenshots` reexecuta essas linhas no renderer headless (pixels reais, fontes Apple, `dispatch_keystroke`) e tira as capturas, inclusive da janela do explorador. Limites do passo 2: é uma reexecução (tempos de carregamento diferentes: por isso algumas capturas pegam um estado de carregamento), o diálogo nativo vira um drop dos mesmos arquivos, e a ordem de importação de vários arquivos de uma vez varia.
- **Comandos:** `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/mix-audit-target cargo test --jobs 2 -p lm-gui --lib a_mix_session -- --ignored --nocapture` e depois `... the_session_replayed -- --ignored --nocapture`. Código: `crates/lm-gui/src/tests_mix_interactive.rs` (worktree `/private/tmp/claude-501/wt/mix-audit`). Log bruto: `/private/tmp/claude-501/s/854307269177/scratchpad/mix-interactive-findings.txt`.

### Ações por tarefa

Contagem: 629 eventos simulados no total (cada caractere digitado conta 1); 497 gestos (cada linha digitada conta 1). Eventos por passo: novo projeto 59 (a maior parte é texto), importar 2 stems pelo diálogo 2, importar 22 por soltar 22, MIDI 1, nomear/colorir 4 faixas 77 (rolagem para achar a linha incluída), pasta Bateria com 8 faixas 35, 2 instrumentos pelo explorador 17, criar 4 canais e rotear 61, gestos de mesa em 4 canais 47, solo/mudo 4, envios 6, 3 inserts 39, cadeia do master 44, teto do limitador 11, automação 9, exportar 64, salvar/fechar/reabrir 57, teste 48 kHz 49, atalhos soltos 24. Mixar de verdade as 26 faixas pediria ~180 ações só para criar canais (item 5).

### Os três achados do Haiku: reais ou do harness?

| | Achado do Haiku | Veredito | Evidência |
|---|---|---|---|
| (a) | teclas digitadas viram atalhos; o campo não mostra foco ao abrir | **Metade harness, metade app.** Ao abrir, o campo Nome **tem** foco: digitar sem clicar entra no campo e a captura mostra anel de foco e cursor. O "não entra texto" do Haiku era `dispatch_event` cru. **Mas** clicar com o mouse no campo Nome e digitar faz as teclas virarem atalhos (reproduzido nos dois contextos). | `01a-digitado-sem-clicar.png` (texto entra, foco visível); `39-click-campo-nome.png` e log: após clicar no campo e digitar "s", avisos `arrange.split.outside` (o atalho de dividir). Na tela de exportação os campos Pasta/Nome também não ganham foco por clique: a letra "r" disparou "Nenhuma faixa armada para gravar". Só dá para preencher por Tab (7 Tabs até a Pasta, passando pelos 4 formatos, Dither e Loop). Causa não isolada; o campo recebe foco na construção, o clique não o mantém. |
| (b) | toasts mostram `arrange.split.outside`, `doc.path.unknown_field` | **Real.** Os textos não existem em nenhuma tabela pt-BR e `tr()` devolve a própria chave. Visto também: `doc.gesture.closed` e `session.project.untitled` (Cmd-S num projeto sem pasta). | `39-click-campo-nome.png`, `34-outro-projeto.png`. Varredura estática: 575 chaves em `Error::new("...")` nos fontes (fora de testes), 546 sem linha em `crates/lm-gui/locales/pt-BR/*.txt`. Além disso `{track}` aparece cru em "A faixa {track} está armada sem entrada" (o `Err` de `session.rs:3011` não leva o argumento). |
| (c) | projeto novo a 48 kHz com stems a 44,1 kHz | **Padrão 48 kHz é real (fricção); a conversão está certa, mas invisível.** Um stem de 16 s importado num projeto a 48 kHz virou arquivo de 768 000 quadros (48 kHz, 16,00 s, RF64 float) em `audio/`; no projeto a 44,1 kHz o arquivo fica a 44,1 kHz. O clipe tem 30 720 ticks nos dois projetos, ou seja a mesma duração. Nenhum aviso diz que houve conversão. | `37-projeto-48k-stem-44k.png`; arquivos em `~/Desktop/mix-audit/Teste 48k/audio/` e `Mix Audit Interativo/audio/`. |

### Achados novos (todos com captura ou número no log)

| Sev. | Passo | Esperado | Observado | Captura |
|---|---|---|---|---|
| alto | 7 pasta | com muitas faixas ainda dá para adicionar pasta/faixa | os botões "+ Instrumento / + Áudio / + Pasta" ficam sob a última faixa, a 4 px depois de `content_h`, e a rolagem para em `content_h - view_h` (`composition.rs:638` e `:963`): com 26 faixas o "+ Pasta" fica em y=913 numa janela de 900, inalcançável. Contorno usado: reduzir a altura das faixas com Cmd+roda. | `09a-fim-da-lista.png` |
| alto | 9 e 10 mesa | uma faixa importada tem canal na mesa | as 24 faixas de áudio e as 2 de instrumento vão direto ao master e **não têm canal**; só os 4 retornos e as 2 faixas MIDI importadas aparecem. Para mixar é preciso Shift+Insert, F2 para nomear e 2 cliques no Roteamento por faixa (~7 ações cada). Não há "criar canais para todas as faixas" (só para saídas múltiplas). | `16-mixer.png`, `18-roteamento.png` |
| alto | 16 automação | modo Touch/Write mais mover o fader tocando grava pontos | tocando (posição 27 136 amostras, pico do master 0,77) e movendo o fader da voz por 2,5 s em Touch (e antes em Write), o documento não ganhou nenhum ponto (256 antes e depois). Estático: `ParamSlots::touch` só é chamado nos testes (`lm-render/src/params.rs`); nenhuma chamada em `lm-session`/`lm-gui`. Provável gesto do fader não alimentar o gravador (não provado no app real). | `29-automacao-escrita.png` |
| alto | 15 limitador | digitar o valor do teto no popup "Alterar valor" | o popup do rack não recebe as teclas: digitar "-1" desceu o fader do master 1 dB (atalho de mesa), Enter e Esc não o fecham (só o botão OK), e ele começa com "0.0" sem selecionar tudo (digitar acrescenta). O popup é cortado pela unidade (Cancelar/OK pela metade). O teto só mudou arrastando o botão. | `27a-valor-do-teto.png`, `28-limitador-teto.png` |
| alto | 19 reabrir | Cmd-O e Cmd-N funcionam sempre | logo depois de criar ou abrir um projeto os atalhos não fazem nada até um clique na janela (Cmd-O não abriu a lista de recentes) | `35-abrir-recentes.png` |
| médio | 5, 6 menu da faixa | o menu cabe na janela | o menu abre no ponteiro e não se reposiciona: clicando numa faixa da metade de baixo, "Cor sorteada" ficou em y=1121/1211 numa janela de 900 | `11-pasta-com-bateria.png` |
| médio | 5, 6 menu da faixa | textos em pt-BR | sem tradução: "Clone this track", "Remove this track", "Clear this track", "Enter the folder above", "Leave the folder" | `07`/`11-pasta-com-bateria.png` |
| médio | 3, 4 importação | a ordem das faixas segue a dos arquivos | vários arquivos de uma vez entram na ordem em que terminam de importar; 5 execuções deram 5 ordens diferentes (contornado soltando um arquivo por vez) | `05-import-midi.png` |
| médio | 10 roteamento | todas as faixas roteáveis | para "Baixo DI" a lista de canais (`pick-56-140`) não apareceu depois de clicar na saída; as outras três foram roteadas | `19a-roteamento-baixo.png` |
| médio | 10 mesa | a mesa mostra o canal selecionado | com 4 canais novos a tira do primeiro sai da janela à esquerda (x=-20) e nem a roda nem a seta para a esquerda a trazem; os botões dela ficaram inalcançáveis (os gestos no "Bumbo" não rodaram) | `21-mesa-depois-dos-gestos.png` |
| médio | 1 diálogo | taxa padrão coerente com o material | padrão 48 kHz; o ajuste a 44,1 kHz é um clique, mas nada avisa que o material tem outra taxa | `01-novo-projeto-dialogo.png` |
| baixo | 8 explorador | plural correto | "1 unidades"; a busca "Baixo" mostra o chip "Porte LADSPA" que não tem relação com o resultado | `14-cartao-Baixo-LM.png` |
| baixo | 4 aviso | o aviso some sozinho | "2 faixas importadas do arquivo MIDI" continuou na tela por todos os passos seguintes das capturas | `08-cores.png` |

### Correções da sessão interativa

Todos corrigidos; os testes de regressão estão em `crates/lm-gui/src/tests_interactive.rs` (sessão real dentro do `Root`), `crates/lm-gui/src/tests.rs` (fim do arquivo), `crates/lm-session/tests/{arrange,midi,port}.rs`.

| Achado | Corrigido | Como |
|---|---|---|
| (a) clicar num campo e digitar vira atalho | **Corrigido** | Causa: o fundo escuro (`scrim`) dos modais não bloqueava o mouse; o clique no campo passava para a página de baixo, cujo `on_mouse_down` devolve o foco às teclas de atalho. O `scrim` agora faz `occlude()` (vale para todo diálogo e para o seletor de arquivos). Teste `a_click_on_the_name_field_focuses_it`. |
| (b) textos de erro sem pt-BR | **Corrigido** | 547 chaves de `Error::new` ganharam texto em `locales/pt-BR/errors-{session,doc,io,remote}.txt` (registrados em `ui/i18n.rs`). `{track}` cru: o erro de gravação sem faixa reusava a chave do aviso por faixa; agora é `session.record.all_refused`. Teste `every_error_key_has_a_portuguese_text` varre o código (fora de testes) e falha por chave sem texto. Menus "Clone this track"... e "1 unidades" (agora "1 unidade") traduzidos. |
| (c) 44,1 kHz em projeto a 48 kHz | **Corrigido** | Aviso `session.import.converted` ("convertido de {from} Hz para {to} Hz") uma vez por lote de importação. Teste `a_rate_conversion_on_import_is_announced_once_per_batch`. |
| Pasta/Faixa inalcançáveis com muitas faixas | **Corrigido** | A rolagem vertical agora cobre a faixa dos botões (`ADD_ROW_H`, `composition.rs`). Teste `the_add_track_buttons_stay_reachable_with_many_tracks`. |
| Faixas importadas sem canal | **Corrigido** | Ação `mixer.create_channels_for_tracks` (um canal por saída que vai direto ao master, um passo de desfazer), botão "Canais para todas as faixas" na tira "+" da mesa e ação "Create channels for all the tracks" na paleta. Decisão: importar **não** cria canal sozinho (as faixas continuam indo ao master até o usuário pedir; 24 stems não enchem a mesa sem aviso). Testes `channels_for_all_the_tracks_in_one_undo_step`, `the_mixer_creates_channels_for_all_the_tracks`. |
| Fader em Touch/Write não gravava | **Corrigido** | `Session::apply_params`: parâmetro que muda com um gesto de documento aberto (fader da mesa e do rack) segura o slot (`ParamSlots::touch`) e solta quando o gesto termina; o renderizador então reporta os valores tocados à automação. Testes `a_fader_gesture_in_{write,touch}_mode_writes_automation`. |
| Popup "Alterar valor" | **Corrigido** | Contexto de teclas `TextEntry PanelEntry` no painel enquanto o campo está aberto (atalhos de tecla simples desligados), Esc e Selecionar tudo como ações do painel, texto inicial selecionado (digitar substitui), Enter aplica; o clique que abre o campo não devolve o foco à página (`stop_propagation`); caixa centrada no tamanho com zoom do painel e compacta. Teste `the_value_entry_of_a_rack_knob_takes_the_keys`. |
| Cmd-O/Cmd-N sem efeito após abrir projeto | **Corrigido** | O foco ficava num campo que a tela deixou de desenhar (a janela Projeto continua aberta mostrando o estado). `Workspace::render` agora detecta foco fora da árvore desenhada e devolve o foco ao shell (dois renders seguidos, para não roubar o foco de um campo recém-aberto). Teste `the_shortcuts_work_right_after_opening_a_project`. |
| Menu da faixa fora da janela | **Corrigido** | `menu_box_h` limita o menu ao retângulo da página. Teste `the_track_menu_stays_inside_the_window`. |
| Ordem de vários arquivos | **Corrigido** | `files::Batch`: as faixas são criadas na ordem dada, qualquer que seja a ordem em que as importações terminam. Teste `files_dropped_together_make_their_tracks_in_the_given_order`. |
| Roteamento do baixo sem lista de canais | **Não reproduzido; reforçado** | Com 11 faixas a lista abre. Causa provável: a lista abre abaixo da área visível da rolagem. A tela agora rola até a lista ao abrir (`ScrollHandle`). Teste `the_channel_list_of_a_low_track_appears_in_the_routing`. |
| Tira fora da janela à esquerda | **Corrigido** | `select_channel`, `add_channel` e as setas gravavam o campo morto `scroll` (anterior ao pan novo); agora `reveal_strip` ajusta o pan da mesa. Teste `selecting_a_channel_out_of_view_pans_the_desk_to_it`. |
| Aviso "2 faixas importadas" não some | Não alterado | Fora da lista pedida. |

### O que funcionou (sem achado)

Digitar direto num diálogo recém-aberto; diálogo nativo de importação (2 arquivos) e MIDI (2 faixas); arrastar e soltar um arquivo por vez (22 faixas); renomear com duplo clique, F2 na mesa; paleta de cores (uma faixa ganhou 0x957F47); pasta arrastada pela alça e 8 faixas dentro pelo menu "Entrar na pasta de cima"; explorador de instrumentos e de efeitos (busca e cartão); gestos de mesa em Caixa, Baixo e Voz (drive 0,25→0,47, HPF 16→28 Hz, HF 0→+5,2 dB, LMF 0→−3,9 dB, compressor, fader +6,8 / −12 dB); solo e mudo da voz; envios pelos botões FX (campo `fx1` 0→2,81 na voz); inserts em retorno, faixa e master; teto do limitador −1 dB (arrastando) e exportação com pico −0,996 dBFS; Cmd-S; reabrir pela lista de recentes devolveu o projeto igual (29 faixas, 8 na pasta, volumes, inserts e teto idênticos).

### Não confirmado

Pan por arrasto (campo sem leitura nas tiras novas); automação do fader com o app real (ver item de automação); se o clique que não foca campo de diálogo acontece com o mouse de verdade (a mesma rota de código foi exercitada nos dois contextos de teste, mas é evento simulado).

---

## Para a sessão dos analógicos

Estes itens são de `crates/lm-dsp/src/{circuit,analog}`, `strip_units.rs`, `dynamics.rs` e `crates/lm-plugins-analog`,
que a outra sessão possui. Não foram alterados aqui. Reprodução: `crates/lm-session/tests/mix_audit.rs` na worktree
`/private/tmp/claude-501/wt/mix-audit` (testes `c3d_overload_recovery`, `a2_compressor_and_gate_transfer`,
`d1_buses_folders_vca_parallel`, `d1.null test`), com `cargo test -p lm-session --test mix_audit -- --nocapture
--test-threads=1` e as linhas `AUDIT ...`.

1. **W-1 Sobrecarga do estágio de ganho muda o canal por ~1,3 s (rack.tube.drive 0,9).** Canal mono, drive 0,9 (+52 dB),
   seno de 4 kHz a −34 dBFS. Medido: pico 0,17 nos primeiros 10 ms, depois zero digital (−180 dB) por ~1,3 s, também
   para um seno de −70 dBFS que vem depois; volta sozinho em ~1,4 s. Esperado: saturação audível, o sinal continua.
   Em +60 dB com entrada −70 dBFS (sem clipe) a resposta é plana (+60,0 dB de 200 Hz a 12 kHz): o defeito é só na
   sobrecarga. Teste `c3d_overload_recovery`.
2. **W-4 Fairchild 670 com curva de ganho não monotônica.** Ganho (dB) por entrada −50/−40/−30/−20/−10/−6/−3/−0,5 dBFS,
   amount 0,7, ratio 0,6: +19,6 +19,6 +13,6 +2,3 −10,0 −5,6 **+2,0 +1,3**. Acima de −6 dBFS a saída volta a subir.
   Teste `a2_compressor_and_gate_transfer`.
3. **W-7 COMPRESS: make-up automático grande e sem controle separado.** Ganho abaixo do limiar: amount 0,5/ratio 0,5 →
   +7,2 dB; amount 1/ratio 1 → +23,9 dB (e −16 dB no pico). Está em `dynamics.rs` (`makeup = settle(...)`, `makeup_db`).
   Pedido: make-up correto para a unidade modelada, documentado, ou controle explícito. Não mexido aqui.
4. **U-6 Canais iguais não anulam com a tolerância ligada.** A + B invertido com o mesmo ajuste: resíduo −48,7 dB
   (−154 dB com a tolerância desligada). A tolerância padrão de componentes (`rack.tolerance`) é do analógico. Pedido:
   decidir se o padrão é zero, ou se o resíduo deve ser mostrado no botão TOL. Teste `d1.null test`.

## Pendente (não fechado nesta rodada)

- Envio genérico (`sends[n].amount`) automatizável (M-2, resta a parte genérica).
- W-5 (teto no pico verdadeiro) corrigido, resta a ordem do fader do master; M-5 (cauda até o silêncio) corrigido (cauda termina no piso estável do desk).
- Testes que falham nesta rodada e não foram isolados: `freeze_channel` (3 testes de latência e liberação de processadores),
  `midi` (`a_mackie_control_against_a_simulated_surface`, `feedback_follows_every_change_without_echo`: o eco de volume da
  faixa não sai). Não verificado se vêm das mudanças desta rodada ou das alterações em andamento de `lm-render`/`lm-compile`.
- Medidas de tempo real (dispositivo) da PDC e do clipe de exportação na tela.
- Itens de ordem de solo com o solo-safe em canais que não são retornos (só o campo existe).

