# Roteiro mestre (LinuxMusicBeta) - lido pelo despertador a cada ciclo

Atualizado: 19/12 (sessao do assistente). REGRA DE OURO: nunca parar. Se algo depende de decisao do usuario, escolher a melhor opcao (NAO precisa ser reversivel: decisao do usuario em 19/12), registrar em `docs/decisoes-automaticas.md` (data, pergunta, escolha, motivo) e seguir.

## 1. Alvo e restricoes
- Alvo de prova de fogo: Acer all-in-one (AMD E1-1200, Radeon HD 7310, 3,6 GB, Debian 13, X11). Dev: este PC (Intel HD 4000, X11). ARM/Metal ficam para depois.
- Disco `/` quase cheio: builds SO no HD `/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/` (target, target-gl, target-perf; ~38 GB livres). Se o HD sumir: parar builds e esperar; nao criar nada no `/`.
- Um `cargo` por vez por diretorio de target. Subagentes: Haiku 5.5 (decisao do usuario em 19/12; antes era Sonnet). Atribuicao de commits, se o usuario pedir: `Co-Authored-By: Claude Haiku 5.5 <noreply@anthropic.com>`.
- Instrumentacao temporaria a remover no fim (nao commitar): `lm-port/src/lib.rs` (mod dbg), `lm-remote/src/client.rs` (linhas `lm_port::dbg::hit`), `lm-gui/src/core.rs` (contadores), `lm-gui/src/lib.rs` (eprintln LM-DEBUG). A correcao `meters_same`/`levels_same` em client.rs e PERMANENTE. A correcao zbus em `lm-sys-linux/src/linux/reserve.rs` e permanente.

## 2. Limites que a autonomia NAO cobre (nunca perguntar nem esperar o usuario: se um limite bloquear um passo, pular para o proximo item da fila, anotar o bloqueio em decisoes-automaticas.md e seguir; tudo que nao for limite, decidir sozinho e ponto)
- Nao fazer `git commit`/`git push` sem pedido explicito.
- Nao executar nada no Acer (192.168.100.72) sem pedido; copiar binarios para `~/lmb-test/` SEM executar e atualizar `abrir.sh` e permitido. Nunca tocar na pasta PREMIX, nem em ~/Desktop deste PC, nem no Mac.
- Nao usar sudo / instalar pacotes sem o usuario mandar. Nao apagar fora do projeto. Nao apagar o `wgpu` (fica como reserva ate o GL provar no Acer).
- Parar so processos que EU iniciei, por PID.

## 3. Feito
- Janela abre (feature x11); correcao zbus; CPU em repouso 25-30% -> ~6% (tolerancia em same_telemetry).
- Renderizador GL 3.3 (`vendor/lm-gl-renderer`): F0-F3, F4 (fork gpui-pre-linux, app real abre com GL), F6a (pular quadro igual), F6b (transformacao em sprite mono), janela opaca por padrao, modo offscreen. Log `LM-GL:`.
- Relatorios: `analise-arquitetura.md`, `varredura-itens-dinamicos.md`, `plano-renderizador-gl33.md`, `progresso-renderizador-gl33.md`.

## 4. Em andamento (conferir com ListAgents a cada ciclo)
- (concluido) Motor/gargalos: `docs/analise-gargalos-motor.md`. Achados: callback sem alocacao em 284 plugins; telemetria parada nao deduplica (30 KB/s com 8 faixas, 176 KB/s com 64, a 60 Hz); pump ocioso 1,6-3% de um nucleo; primeiro settle 1,7-4,5 s; kit AVL pico 152 MB; DSP mais pesado xpressive/monstro/bd2.
- Remocao de plugins externos + correcao de telemetria (agente de remocao).
- (concluido) Cerimonia do gpui: `docs/analise-cerimonia-gpui.md`.
- (concluido) Revisao de shaders: `docs/revisao-shaders-gl33.md` (nada de gravidade alta alcancavel pelo gpui real). Corrigir apos o agente de enxugamento terminar (ele pode editar vendor/lm-gl-renderer): A1 paths (MSAA 4x e composicao por lote -> MSAA 2/1 e resolver por path), A2 vertice de path de 112 B com cor repetida -> vertice pequeno + TBO por path, A3/A4/A5 contas constantes no fragment shader (sombra, brilho/contraste do texto) -> vertex shader e `glGetError` so em debug, medir lotes por quadro; B1 atlas.rs:280-289 textura vazada; B2/B3 `ensure_path_targets` vaza textura/FBO por quadro em falha, `device_lost` sempre falso e `recover` troca o atlas.
- (concluido 19/12, verificado) Enxugamento do gpui: Wayland, accesskit no Linux, HTTP client, scap, hot-reload, bench, codecs de imagem exceto PNG/SVG, oo7 e notify-rust removidos. Pacotes sob lm-gui-app: 575 -> 519 (mesmo metodo antes/depois). Mantidos: schemars, accesskit (tipos), raster do resvg, ashpd/zbus (dialogo de arquivo), wgpu. Headless GL ligado (`GlHeadlessRenderer`); testes de captura passam sem display. App real abre com GL no i7 ("first frame drawn and swapped ok"). Build release OK (80 min).
- ABERTO (hipotese do agente, nao confirmada): o app foi morto por SIGKILL ~2 s depois de abrir. Suspeita: RLIMIT_RTTIME=200000 com thread de tempo real acima de 200 ms sob carga. Contornado com `prlimit --rtprio=0` e DBUS_SYSTEM_BUS_ADDRESS invalido. Investigar antes de testar no Acer.
- Comando para rodar: `T=/media/eliezer/84468441-42dc-42b4-8b08-67a903489cbd/linuxmusic-build/target-gl/release; DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent DISPLAY=:0 PATH=$T:$PATH LM_RENDERER=gl prlimit --rtprio=0 $T/linuxmusicbeta --in-process`

## 5. Fila (ordem; so iniciar quando os conflitos de arquivo permitirem)
1. Ao terminar o enxugamento: F6g (compilar e rodar `vendor/lm-gui-bench`: needle_meter, led_bar, vu, espectro) + itens de UI 1-3 (custo dos paineis `live`, candidatos a `View::cached` no lm-gui, causa dos 6% em repouso).
2. Aplicar `View::cached` nos paineis estaticos mais obvios e medir CPU antes/depois (agente unico em lm-gui).
3. F5: comparar wgpu x GL por captura offscreen (mesma tela) e corrigir diferencas.
4. (CONCLUIDO 19/12, agente Haiku a4561c387344e8b4d; ver progresso) ENXUGAR o renderizador GL. Resultado: sem MSAA, paths direto na ordem da cena, vertice 112 -> 20 bytes, atlas e perda de contexto corrigidos. Diferencas no offscreen so nas bordas dos paths (298 px de 900x560; quads, sombras e texto 0). NAO verificado: divisao em lotes do TBO com muitos paths (testar com a mixagem cheia), recover real, release completo. (`vendor/lm-gl-renderer`), decisao do usuario em 19/12: NAO usar MSAA. Remover todo o pipeline de paths com MSAA (FBO multisample, resolve, composicao da uniao por lote, `LM_GL_PATH_MSAA`, `ensure_path_targets`): desenhar os triangulos do path direto no framebuffer, na ordem da cena, com a suavizacao das bordas curvas por derivadas no fragment shader (como o shader original faz com st_position/Loop-Blinn; verificar que foi portado e aparece nas curvas; bordas retas ficam sem AA, aceitavel). Depois: vertice de path pequeno (cor por path via TBO/uniform, nao repetida por vertice); contas constantes por instancia (sombra, brilho/contraste do texto) para o vertex shader; `glGetError` so em debug; corrigir B1 (atlas.rs textura vazada), B3 (`device_lost`/`recover` com perda de contexto real); medir lotes por quadro; remover opcoes e codigo sem uso (variaveis `LM_GL_*` que ninguem precisa, ramos mortos). Comparar capturas antes/depois (offscreen) e aceitar so diferencas de antialiasing nas curvas. Executar apos o agente de enxugamento do gpui terminar (mesmos arquivos).
5. F6d (transformacao em PolychromeSprite no fork do nucleo) e F6c (camadas retidas em FBO); migrar agulhas/VU/led_bar para parametros da GPU, um item por vez, com captura antes/depois.
6. (CONCLUIDO 19/12, agente af58ad853417cb392) Remocao dos plugins externos: 9 crates e lm-session/src/external.rs removidos; podas em lm-plugin, lm-render, lm-compile, lm-session, lm-port, lm-remote, lm-gui (pagina Plugins so com 'janelas de plugin sempre no topo'); CI sem lilv. Telemetria no servidor: piso de -90 dB, load em passos de 1%, quadro parado igual dentro de 0,08: parado 32,7 -> 3,3 KB/s com 8 faixas; 187 -> 40 KB/s com 64. Pacotes: 577 -> 519. VERIFICADO (agente a8eccfc6168ba070e): teste de 64 faixas do lm-compile falha TAMBEM no HEAD (8,3 ms contra orcamento de 5 ms): pre-existente, nao e regressao. throughput do lm-remote passa. lm-session: lib 68, antecipacao 4, crash 1 passam; tests/hostile_alloc.rs NAO travou: varredura lenta (1664 casos em 15 min, 34 plugins; 66 casos acima de 5 s, todos a 768 kHz com 64 canais; sem alocacao indevida; so plugins internos). Nao e regressao demonstrada; restam hostile_params, midi_crash, port, safe_mode, it, mixfix e doctests. lm-gui --lib: 94 passam. cargo check do workspace limpo.
7. Remocao antiga (referencia) (VST3/CLAP/LADSPA/LV2 e o proxy), pelo mapa em `analise-arquitetura.md` secao 7; compatibilidade de projetos pode quebrar (decisao do usuario). So depois que o agente do motor terminar (ele le esses crates). Manter os `lm-plugins-*` proprios (incluindo Amplifikation, que e port proprio).
7. Perfil release sem debuginfo/strip (binario ~553 MB -> ~100 MB), decidindo em `decisoes-automaticas.md`; builds de dev mantem debug.
8. Decisoes da arquitetura (secao "decisoes" do relatorio): escolha padrao = executavel unico GUI+servidor (`--serve`), `--in-process` por padrao no Acer, reinicio automatico do servidor, linker rapido so se ja instalado (nao instalar).
9. Corrigir gargalos de baixo risco do relatorio do motor (alocacao/trava no callback, telemetria) com testes.
10. Alteracao do gpui conforme `docs/plano-gpui-proprio.md` (G1 instrumentacao por fase; G2 nivel A; G3 parametros/camadas na GPU; G4 subsistemas; G5 decisao sobre toolkit retido). Substitui e detalha os itens 2 e 5; seguir a ordem revisada na secao 8 de `plano-gpui-proprio.md` (G0 -> G1 -> G2 -> B1 -> B3 -> B2 -> B4 -> B5 -> medir -> B6/B7 -> decisao C). O relatorio `analise-cerimonia-gpui.md` ja chegou e as 9 decisoes dele foram tomadas ali. Um agente por vez edita vendor/gpui-pre* e outro por vez edita crates/lm-gui; so iniciar apos o agente de enxugamento e o de remocao terminarem.
11. Compilar build final (release, sem debuginfo), copiar para `~/lmb-test/` do Acer SEM executar, atualizar `abrir.sh`, e avisar o usuario para testar.
12. Limpar instrumentacao temporaria; rodar testes do workspace (`cargo test --release` por crate, no HD); preparar mensagem de commit para o usuario (sem commitar).

## 5c. Estado da medicao (G1, 19/12)
Linha de base EM REPOUSO medida pelo agente G1: 23% de um nucleo (era 6% antes, em outra build). Causa nao confirmada: carga da maquina em 14 durante a medicao e instrumentacao ligada. Em repouso o gpui nao desenha (0 quadros), mas recebe ~300 pedidos de quadro por janela de 20 s: o gasto esta em quem pede o quadro. Proximo: repetir a linha de base com carga < 2 e achar quem pede os quadros (G2).

## 5d. Causa do gasto em repouso (G2, 19/12)
Temporizador de 60 Hz no X11 (`vendor/gpui-pre-linux/src/linux/x11/client.rs:2057`) chama window.refresh sem checar demanda: 300 pedidos de quadro por janela de 5 s e 0 quadros desenhados. Esse temporizador tambem processa eventos do X, entao nao pode simplesmente sumir. Proximo: pedir quadro so quando houver algo a desenhar, mantendo o processamento de eventos. Medicao de repouso ainda sem mudanca (467/506 ticks por 20 s antes, 494/475 depois, com carga baixa).

## 5e. Correcao da hipotese (G3, 19/12)
O redesenho sob demanda zerou os pedidos de quadro, mas a CPU em repouso continuou em ~24%. A hipotese do temporizador estava ERRADA. O gasto esta nas threads do motor: lm-lead (~8,5% de um nucleo), lm-audio-dummy, lm-midi-seq e lm-midi-raw-out; a thread principal do X11 usa ~2,6%. Suspeita: o driver de audio falso (dummy) gira em loop quando nao ha placa. Se for isso, a medicao aqui nao representa o Acer. Mudanca do G3 sem ganho: reverter (risco de redesenho perdido sem teste interativo).

## 5f. Achados do G4-preliminar (19/12)
- Driver de audio falso NAO gira em loop (dorme 256 amostras). Hipotese descartada.
- Este PC cai no driver falso sem aviso: `hw:CARD=PCH,DEV=3` falha (io.device.not_found em errors.log) e session.rs:657-735 cai para Dummy. Ou seja, aqui o programa roda SEM SOM. Ver isso antes de testar no Acer (saida configurada la?).
- Gasto em repouso (24%): lm-lead 8,1% (renderiza sem pausa sem saida de lead: anticipate.rs:101-125, renderer.rs:574-582), lm-midi-seq e lm-midi-raw-out acordam a cada 1 ms (mididev.rs:519, 637), lm-audio-dummy 3,9%.
- Proximo: fazer lm-lead dormir quando nao ha trabalho (acordar ao surgir trabalho), sem mudar a reproducao. MIDI: nao mexer sem teste de latencia.

## 5g. Resultado da thread lead (19/12)
Feito em crates/lm-render/src/anticipate.rs (nao em lm-session; o caminho do brief estava errado): thread lead dorme com park_timeout(1 ms) quando nao ha anel de saida, acordada por send/stop. Repouso: lead 8,4% -> 2,3%; total 25,4% -> 16,8%. Testes: lib 68 ok, anticipation 4 ok. Verificado (agente ad1bd97c3c156c9a2): o anel nasce na posicao atual do renderer; com a thread dormindo o lead ficava atras do transporte, e um anel instalado em repouso NUNCA era aplicado (installs so sao lidas dentro de render, renderer.rs:649). Correcao: renderiza 0 quadros antes de dormir; tocando sem anel renderiza um bloco a cada 21,3 ms em tempo real (mudanca de comportamento, so sem saida de lead). Testes: crates/lm-render/tests/lead_park.rs (2) e suite do lm-render ok. Falta medir CPU em repouso DEPOIS dessa correcao (nova build). Ainda falta: MIDI (threads acordam a cada 1 ms, ~5%) e driver falso (~4%) para chegar em 2%.

## 5h. Medicao de repouso apos a correcao do lead (19/12, 11:40-12:00)
Repouso: 25,9% e 24,8% (carga 1,8 e 1,1). O 16,8% da medicao anterior NAO se repetiu. Por thread: lm-lead 8,5%, principal 5,0%, lm-audio-dummy 4,1%. Hipotese: a pausa de 1 ms do lead acorda ~1000 vezes por segundo. Proximo: pausa mais longa quando nao ha anel (com unpark em send/install), e medir delta por janela. Meta 2% ainda longe.

## 5i. VOLTAR AO PLANO (decisao do usuario, 19/12 12:20)
O desvio para o motor (thread lead) foi fora do plano. Ordem a seguir, conforme plano-gpui-proprio.md secao 8: (1) terminar o agente da pausa do lead (pequeno, so lm-render) sem disputar a build; (2) G2 parte 2: View::cached nos paineis estaticos e trabalho morto do Workspace (lm-gui); (3) B1 camada retida Surface; (4) B3 sprites parametricos; (5) B2 layout fixo nos paineis; (6) B4 ordem de desenho e B5 texto pre-formatado; (7) medir a cada passo na mesma condicao; (8) so entao decidir o toolkit (nivel C). Nao iniciar novo trabalho de motor sem registrar aqui.

## 5j. FOCO ATUAL (decisao do usuario, 19/12 12:30): otimizar o que temos agora
Nao reescrever o toolkit agora. Trabalho: otimizar o app atual dentro do gpui fork. Ordem: (1) agente lead terminar; (2) G2 parte 2 (View::cached nos paineis estaticos, trabalho morto do Workspace, medir cada passo); (3) painéis live: parametros na GPU para agulhas/medidores (B3) no que ja existe; (4) demais gargalos medidos. Toolkit so depois de medir que nao basta.

## 5k. Meta de trabalho (decisao do usuario, 19/12 12:30): otimizar o maximo possivel o que temos
Sem toolkit, sem reescrita. Ciclo: medir (LM-FRAME + CPU por thread) -> atacar o maior custo medido -> medir de novo -> comparar capturas -> registrar. Repetir enquanto houver ganho real. Pendencias de motor a resolver antes de mexer de novo no lead: teste lead.rs a_parameter_edit falha de forma deterministica quando a pausa muda (causa nao identificada).

## 5l. Medicao da Mixagem (G2 parte 2, 19/12)
Mixagem tocando: 11-14 ms por quadro, ~33 quadros/s (~40% de um nucleo so de desenho), 10-13 views reconstruidas, 205-259 nos taffy. Mixagem PARADA: 27,7% de um nucleo, rajadas de 4,5-5 ms por quadro: a tela redesenha sem nada tocando. Proximo alvo: descobrir o que muda entre quadros parados (medidor com ruido? tempo? animacao?) e eliminar esse redesenho. Cached nao serve na Mixagem (le medidores e posicao a cada quadro).

## 5m. NOVA DIRECAO (decisao do usuario, 19/12 12:50): reescrita completa em padrao GPU
Fica do gpui: janela, plataforma X11, eventos basicos, renderizador GL (ja feito), atlas, rasterizacao de fontes TTF/glifos (cache), taffy so se rodar apenas quando algo muda. Sai: elementos, div, estilos genericos, entidades, observadores, acoes, arvore de despacho. Tudo que e widget e desenhado na GPU; sombras viram texturas pre-calculadas; a CPU so manda o que mudou (parametros). Proximo: docs/design-padrao-gpu.md (regras por tipo de item) e protótipo de um painel (fader + medidor + knob) medido contra o atual, na mesma condicao. Decisao de escopo do protótipo: fora do app atual, sem tocar lm-gui.

## 6. Ciclo do despertador (a cada tick)
1. `ListAgents`; ler relatorios que chegaram; registrar resultados aqui (secao 3/4).
2. Se algum agente terminou, iniciar o proximo item da fila (secao 5) cujo conflito de arquivos esteja livre; um agente Sonnet por tarefa, com brief completo e as regras das secoes 1 e 2.
3. Se houver pergunta pendente para o usuario, escolher a melhor opcao (mesmo irreversivel), registrar e seguir. Isso NAO relaxa os limites da secao 2 (commit/push, Acer, sudo/pacotes, apagar fora do projeto, apagar o wgpu antes do GL provar no Acer).
4. Conferir HD livre, processos orfaos meus e `/` livre.
5. Rearmar o despertador (15 min; 20-30 min se so esperando agentes). Nunca encerrar o loop.


## 5n. FILA DE DESENVOLVIMENTO (decisao do usuario, 19/12 23:25: "vc ta sempre parando do app")
Regra do despertador: a cada tick, se nenhum agente do app estiver rodando, DISPARAR o proximo item da fila (um cargo por vez; o agente espera o `pgrep -x cargo`). Nunca terminar um tick sem agente do app rodando, salvo o HD externo ausente ou decisao do usuario realmente necessaria. Itens, em ordem:
1. F4 (adaptador do renderizador sobre o nucleo) -> em andamento (agente aa9e947f), com B3 e B1 depois.
2. Bugs de uso: (a) aviso visivel quando o dispositivo de audio falha e o app cai em Dummy (session.rs:657-735; hoje silencioso); (b) desfazer durante a importacao deixa referencia antiga no clipe em carregamento.
3. Medicao do lead 50 ms contra a versao anterior, mesma condicao (delta por thread), e decisao sobre os 1 ms do MIDI com teste de latencia.
4. Mixagem: 11-14 ms por quadro tocando: atacar o maior custo medido (LM-FRAME) apos B1/B3.
5. Motor: primeiro ajuste de tabelas band-limited (1,7-4,5 s), AVL decodificado por demanda (152 MB RSS), convolucao particionada.
6. Janela de progresso de importacao com cancelar (pedido condicional do usuario).
7. Medidores ao vivo e medidor de compressao nos plugins CLAP (nivel do audio ate a janela).
8. Toolkit: decisao do nivel C so depois de B1/B3 medidos.
Bloqueado por decisao do usuario: copiar plugins CLAP e a build do app ao Acer (nada vai ao Acer sem pedido).
