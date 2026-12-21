# Ideias de otimização e arquitetura (LinuxMusicBeta)

Atualizado: 19/12/2026. Registro de todas as ideias levantadas na conversa, com o estado de cada uma.
Estados: **FEITO** (implementado e verificado), **PARCIAL**, **EM ANDAMENTO**, **PENDENTE** (decidido, não iniciado), **TEORIA** (só discutido), **DESCARTADO**.
Números marcados como "medido" vieram de medição; "estimativa" não foi medido.

## 1. Renderização (GPU)
- **Renderizador próprio em OpenGL 3.3, sem wgpu** — FEITO. `vendor/lm-gl-renderer`. O app abre e desenha com GL neste PC; o `wgpu` fica como reserva (`LM_RENDERER=wgpu`) até o GL ser testado no Acer.
- **OpenGL 2.1 além do 3.3** — DESCARTADO (decisão do usuário: só 3.3).
- **GLFW / winit para a janela** — DESCARTADO. A janela continua sendo a do gpui (X11); trocar exigiria reimplementar eventos.
- **Sem MSAA; paths desenhados direto, com antialiasing por derivadas** — FEITO. Diferença visual só nas bordas dos paths (aceita pelo usuário). Vértice de path de 112 para 20 bytes.
- **Pular quadro idêntico (hash da cena)** — FEITO (F6a). Em cena estática, 478 de 479 quadros pulados no teste sintético.
- **Transformação (rotação, escala, deslocamento) em sprites monocromáticos** — FEITO (F6b), mostrado visualmente. Sprites coloridos (PolychromeSprite) ainda SEM transformação.
- **Transformação em PolychromeSprite (knobs, agulhas coloridas)** — PENDENTE (F6d, no fork do núcleo).
- **Camadas retidas em textura (FBO), recompostas até invalidar** — PENDENTE (F6c).
- **Correções do revisor de shaders:** textura vazada no atlas, recuperação de perda de contexto, contas constantes no vertex shader — FEITO (no enxugamento). Recuperação de perda de contexto real NÃO verificada.
- **Remover sombras e outros efeitos caros** — TEORIA/PENDENTE. Decisão visual do usuário; antes medir o custo de GPU das sombras (não medido: só medimos CPU).
- **Medir tempo de GPU (consultas de tempo do OpenGL)** — PENDENTE. Hoje só temos tempo de CPU.
- **Assar o estático em textura** (painel, face, sombra pré-calculadas, subidas uma vez) — TEORIA. Ressalva: memória compartilhada no APU de 3,6 GB, e refazer ao mudar escala/tamanho.
- **Drawcalls estáticos fundidos (static batching) e lista de desenho gravada e reaproveitada** — TEORIA. Só regravar o que mudou.
- **Renderização de knobs pela GPU (girar a imagem)** — ANALISADO: só para corpo simétrico; knob com luz embutida ficaria errado. Caminho: corpo estático + indicador paramétrico.

## 2. Interface (gpui e app)
- **Medição por fase do quadro (`LM_FRAME_STATS=1`)** — FEITO (G1). Mostra draw, prepaint, layout, paint, nós, views.
- **`View::cached` nos painéis** — TESTADO, SEM GANHO na Mixagem (lê medidores a cada quadro). Pendente em telas estáticas (Configurações, Navegador) — não medido.
- **Remover trabalho morto (ids por format!, placeholders de div, closures por render)** — FEITO (G2) — sem ganho medido no repouso; capturas idênticas.
- **Temporizador de 60 Hz do X11 pedindo quadro sem demanda** — DESCARTADO como causa (testado: 0 pedidos e CPU igual). Mudança revertida.
- **Redesenho sob demanda (frame_pending)** — testado, revertido (sem ganho).
- **Por que a Mixagem parada redesenha em rajadas (27,7%)** — EM ANDAMENTO (agente).
- **Mixagem tocando: 11-14 ms por quadro, ~33 quadros/s** — medido; alvo de otimização depois do redesenho parado.
- **Cerimônia do gpui: elementos, entidades, taffy, ações** — ANALISADO (relatório). Vira o toolkit (abaixo).
- **Reduzir pacing de 30 Hz / pump de 100 Hz** — PENDENTE, não medido o impacto.
- **Substituir gpui-component (campo de texto, tooltip, switch, root)** — PENDENTE (decidido no plano B7).
- **Substituir actions!/on_action por despachante único** — PENDENTE, só se medir custo (B6).

## 3. Toolkit próprio
- **Toolkit retido com widgets concretos (sem dyn), layout em pilha e absoluto** — PLANEJADO (nível C). Decisão de ir até o fim só com medição.
- **Surface: camada retida que só redesenha ao invalidar** — PENDENTE (B1).
- **FixedPanel: painel de posição fixa sem taffy** — PENDENTE (B2).
- **Sprite paramétrico para agulhas, medidores, playhead** — PENDENTE (B3).
- **Ordem z explícita (pular BoundsTree quando não há sobreposição)** — PENDENTE (B4).
- **Texto pré-moldado (rótulos e dígitos em cache)** — PENDENTE (B5). Só escritas latinas (pt-BR).
- **Reescrita completa em padrão GPU, mantendo o chão do gpui** (janela, plataforma, renderizador, fontes; taffy só quando muda) — DIREÇÃO DECIDIDA pelo usuário (19/12). Documento de projeto e protótipo de um painel: PENDENTE.
- **Medir quantas mudanças são só transformação vs. redesenho** — PENDENTE, no protótipo.
- **Engine 2D leve (game-engine style)** — TEORIA, adotada como modelo.

## 4. Motor de áudio e DSP
- **Telemetria: deduplicar frames parados (piso de -90 dB, load em passos de 1%, tolerância 0,08)** — FEITO. Parado: 33 → 3 KB/s com 8 faixas; 187 → 40 KB/s com 64.
- **Remover suporte a plugins externos (VST3, CLAP, LADSPA, LV2, proxy)** — FEITO. 9 crates e o módulo de hospedagem removidos; compatibilidade de projetos quebrada (decisão do usuário).
- **Thread lead dormir quando ociosa** — PARCIAL/REVERTIDO. 8,4% → 2,3% numa medição, mas o teste `a_parameter_edit` falhou de forma determinística quando a pausa mudou; causa não identificada. Revertido.
- **Pausa maior (50 ms) na thread lead** — TENTADO e revertido (mesmo teste falhando).
- **Threads de MIDI acordando a cada 1 ms (~5%)** — PENDENTE. Alterar exige teste de latência do MIDI ao vivo.
- **Driver de áudio falso sem aviso (este PC não tem som)** — PENDENTE: avisar o usuário na interface ou corrigir a preferência; não mexer sem ele.
- **Convolução uniforme, custo linear (IR de 4 s = 13,5% por canal)** — medido. Ideia: partições de FFT.
- **Primeiro ajuste de tabelas band-limited (1,7-4,5 s)** — medido. Ideia: cache em disco ou carregamento sob demanda.
- **Kit AVL decodificado inteiro (152 MB para 44 MB)** — medido. Ideia: decodificar por demanda.
- **Pump ocioso (160-320 µs por pump)** — medido, ~2% de um núcleo a 100 Hz. Ideia: reduzir a frequência.
- **Callback de áudio sem alocação nos 284 plugins** — VERIFICADO (bom).
- **Ponteiro e memória entre CPU e GPU no APU** — TEORIA. Mapeamento persistente depende do driver Mesa (não verificado).

## 5. Arquitetura e processo
- **Executável único para GUI e servidor (`--serve`)** — PENDENTE, decisão padrão tomada pelo assistente. Eliminaria o erro de "servidor desatualizado".
- **`--in-process` como padrão no Acer (3,6 GB)** — PENDENTE, a decidir com o usuário.
- **Reiniciar o servidor sozinho se cair** — PENDENTE.
- **Workers de render em 4+ núcleos** — PENDENTE (o padrão é 0 workers no motor ao vivo).
- **Separar crate `lm-catalog` para a GUI não linkar o motor** — PENDENTE (nível B da arquitetura).
- **Linker rápido** — NÃO instalado (não instalar sem o usuário).
- **Perfil de release sem informação de depuração (553 MB → ~100 MB)** — PENDENTE. Afeta tempo de compilação; precisa de confirmação.
- **Reduzir o fork: Wayland, acessibilidade, HTTP, scap, codecs, credenciais** — FEITO. Pacotes 575 → 519.
- **Manter schemars, tipos de acessibilidade, resvg raster, ashpd/zbus, wgpu** — MANTIDOS por dependência real.
- **Fork do núcleo gpui-pre desligado do upstream** — FEITO (decisão do usuário).

## 6. Plataformas e dispositivos
- **Acer (AMD E1-1200, Radeon HD 7310, 3,6 GB): alvo de prova de fogo** — em teste; o GL ainda não foi testado lá. O binário em `~/lmb-test/` é o antigo (wgpu).
- **Script `~/lmb-test/abrir.sh` para abrir no Acer** — FEITO.
- **ARM (Linux): GLES e outros drivers** — ADIADO (decisão do usuário: foco no Acer).
- **macOS com Metal** — ADIADO (o usuário fará depois). Backend do macOS preservado sem verificação.
- **Windows** — preservado sem verificação.
- **Sessão Wayland** — REMOVIDO (decisão do usuário).

## 7. DSP na GPU e processamento paralelo
- **Usar a GPU como coprocessador de DSP** — TEORIA. Serve para trabalho paralelo com buffer grande (convolução, análise, render offline), não para a entrada ao vivo.
- **Dois modos de latência (gravação pequena na CPU, mixagem grande com GPU)** — TEORIA.
- **Render-ahead das faixas desarmadas** — JÁ EXISTE no motor (mencionado no código).
- **SIMD portátil (laços vetorizáveis ou crate `wide`)** — TEORIA. Não há SIMD no código hoje. Alvo mínimo do Acer: SSE até SSSE3 (não conferido).
- **Linguagem própria para DSP** — TEORIA, descartada por enquanto (Faust ou nada).

## 8. Produto e ideias externas
- **Wrapper VST/CLAP da rack e do explorador de efeitos** — IDEIA apenas (o usuário pediu para não implementar).
- **Consumo de memória: processo sobre o gpui e o servidor** — medido (~167 MB + 52 MB, com projeto vazio).
- **Comparação com Reaper** — DESCARTADA (o usuário pediu para esquecer).
- **Meta de CPU em repouso: 2% de um núcleo** — FIRME (decisão do usuário). Hoje ~25%.

## Pendências de verificação (não são ideias, são dívidas)
- Teste `lm-compile` de 64 faixas falha também no HEAD (pré-existente).
- Teste `lm-remote` de throughput: passa.
- Teste `lm-session` `hostile_alloc`: lento (1664 casos em 15 min), não travado; outros binários de teste do `lm-session` não rodaram.
- Teste `lm-render` `a_parameter_edit`: falha quando a pausa da thread lead muda.
- GL no Acer: não testado.
- Interação com mouse e teclado: não testada (não há xdotool).
- Nada commitado.
