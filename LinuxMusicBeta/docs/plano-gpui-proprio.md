# Plano: o gpui vira parte do aplicativo (fork proprio, enxuto e especifico para a DAW)

Status: aprovado pelo usuario ("faca a alteracao da gpui que estamos planejando, planeja bem"). Interpretacao registrada em `decisoes-automaticas.md`: a alteracao e o conjunto fork do nucleo + enxugamento + camadas/parametros na GPU (niveis A e B do relatorio de cerimonia) e, condicionado a medicao, o toolkit retido (nivel C). Refinar com `docs/analise-cerimonia-gpui.md` quando o relatorio chegar.

## 1. Fatos do nosso codigo (medidos por contagem, 19/12)
- `lm-gui`: 95 arquivos, 54.688 linhas, 77 arquivos importam gpui. `lm-gui-plugins`: 220 arquivos, 69.296 linhas, so 11 importam gpui (os paineis de plugin desenham em `Canvas` proprio, independente do gpui). `lm-gui-app`: 4 arquivos, nenhum importa gpui.
- Uso de APIs (lm-gui + lm-gui-plugins, sem testes): `div()` 976; `cx.notify()` 547; handlers de mouse 548; `Entity<` 166; actions/keybindings 176; `SharedString` 232; `impl Render` 35; `FocusHandle` 46; observe/subscribe 53; spawn/executors 39; `canvas(` 50; `uniform_list` 2; `.cached(` **0**.
- Consequencia: trocar a camada de elementos (nivel C) significa reescrever ~77 arquivos / ~55 mil linhas da GUI principal; os paineis de plugin quase nao sofrem. Por isso a ordem e A -> B -> medir -> decidir C.
- Medido antes: GUI em repouso ~6% de um nucleo (era 25-30%); perf mostrou taffy e BoundsTree::insert. Sem medicao por fase ainda.

## 2. Metas (propostas; nao medidas no Acer)
Medir neste PC e reportar a razao antes/depois; o Acer so quando o usuario mandar.
- Repouso (janela parada, sem reproducao): <= 2% de um nucleo (hoje ~6%). META FIRME, confirmada pelo usuario em 19/12. Medir sempre na mesma condicao: maquina ociosa, projeto vazio, GUI+servidor somados.
- Tela Mixagem com reproducao: reduzir o tempo de CPU da GUI por quadro em pelo menos 50% (linha de base a medir na fase G2).
- Memoria residente da GUI com projeto vazio: <= 150 MB (hoje 167 MB aqui) e sem crescimento ao longo de 30 min de uso.
- Nenhuma regressao visual: capturas offscreen antes/depois identicas (diferenca de antialiasing aceitavel).

## 3. Fases
### G0 - Fork do nucleo e enxugamento (EM ANDAMENTO, agente ad937a16b5a7022a6)
`vendor/gpui-pre` (copia 0.3.12), sem Wayland, accesskit, schemars, http-client, scap; headless via GL. Criterio: `cargo tree` com menos pacotes; app abre; captura de teste funciona.

### G1 - Instrumentacao por fase (edita o fork; so depois de G0)
Variavel `LM_FRAME_STATS=1`: por quadro, tempo de `request_layout`, `prepaint`, `paint`, montagem/ordenacao da Scene, `draw` do renderizador; contagem de elementos, nos do taffy, hitboxes, primitivas por tipo, bytes de instancia. Resumo a cada 5 s no stderr (`LM-FRAME:`). Custo zero quando desligado. Entregavel: linha de base em `docs/progresso-gpui-proprio.md` para: repouso, Mixagem parada, Mixagem tocando, Piano roll, Configuracoes.

### G2 - Nivel A: nao fazer o que nao mudou (agente unico em lm-gui + fork)
1. Garantir quadro zero-trabalho: sem `notify`, nem layout nem paint nem draw (investigar a causa dos 6% restantes: quem ainda gera redesenho em repouso).
2. Usar `View::cached` (hoje 0 usos) nos paineis estaticos: cabecalhos, barras, listas sem alteracao. Verificar por que a API exige estilo com tamanho conhecido e adaptar no fork se atrapalhar.
3. Reduzir alocacao por quadro (SharedString/Arc/Vec no caminho de render); reaproveitar arenas.
Criterio: metas do repouso; medir com G1.

### G3 - Nivel B1: itens dinamicos por parametro (fork do nucleo + GL + lm-gui-plugins)
1. `PolychromeSprite.transformation` (rotacao, escala, deslocamento) no nucleo e no shader GL (F6d); API de pintura correspondente.
2. Elemento do fork `ParamSprite`/`Gauge`: imagem estatica (face ou ponteiro) + parametros por quadro (angulo, offset, opacidade, cor) sem rasterizar na CPU.
3. Camada retida (F6c): regiao desenhada numa textura FBO e recomposta ate ser invalidada.
4. Migrar, um por vez e com captura antes/depois, na ordem do ranking de `varredura-itens-dinamicos.md`: agulhas VU/needle_meter, led_bar, lampadas, ponteiros de knob com corpo estatico, playhead, faders. Espectro/osciloscopio continuam `dinamico-conteudo` (futuro: shader proprio).
Criterio: custo de CPU por quadro dos painéis `live` cai; capturas iguais.

### G4 - Nivel B2: subsistemas especificos (fork do nucleo; somente se G1 mostrar custo)
- Layout: painéis de rack com tamanho fixo pulam o taffy (posicoes precomputadas); ou arvore taffy persistente com relayout so do subarvore sujo. Escolher pelo que G1 medir.
- Texto: cache de rotulos pre-formatados (shaping uma vez por string/fonte/tamanho); limitar tamanhos de atlas.
- Hitboxes/BoundsTree: reutilizar quando a geometria nao mudou.
- Actions/keymap/focus (176 usos): so tocar se medir custo relevante; senao manter.

### G5 - Ponto de decisao do nivel C (toolkit retido)
Re-medir (G1) apos G2-G4. Se o custo por quadro ainda for dominado pelas camadas de elemento/entidade e as metas nao forem atingidas, abrir `crates/lm-ui` (arvore retida, layout flex proprio minimo, roteamento de eventos, produzindo `Scene` para o renderizador GL; usa janela/plataforma do gpui). Migrar tela por tela, comecando por Mixagem, com adaptador para os widgets existentes. Estimativa de esforco: grande (labelada como estimativa). Senao: encerrar em B.

## 4. Testes e gates
- Regressao visual: capturas offscreen GL (`LM_SHOTS`, `tests/shots.rs`) antes/depois de cada fase; diferenca por pixel reportada.
- Desempenho: `LM_FRAME_STATS` em 5 cenarios; numeros no arquivo de progresso; sem afirmar ganho nao medido.
- Compilacao: `cargo check -p lm-gui-app` por passo; build release no fim de cada fase (HD externo, `target-gl`).
- Funcional: abrir app real (`--in-process`) neste PC, tela Mixagem, mexer em knob/fader (via xdotool se existir, senao verificar por captura), sem erro `LM-GL:`.

## 5. Dono de arquivos (evitar conflito)
Um agente por vez edita `vendor/gpui-pre*` e `vendor/lm-gl-renderer`. Edicoes em `crates/lm-gui` e `crates/lm-gui-plugins` por um agente por vez. Agentes de leitura em paralelo sao livres.

## 6. Riscos
- Fork do nucleo diverge do Zed: aceito (decisao do usuario; sem documentar o diff).
- Regressao em entrada de texto/foco/teclado ao mexer no nucleo: cobrir com testes existentes e com teste manual curto.
- Ganho do GL pode ser pequeno se o gargalo for CPU da arvore de elementos: por isso G1 antes de G3/G4.
- macOS/Windows nao compilam aqui: nao quebrar de proposito; avisar o que ficou sem verificacao.

## 7. Decisoes padrao (reversiveis)
Seguir A -> B -> medir -> decidir C; migrar item a item; Spectrum/scope ficam em CPU por enquanto; `wgpu` permanece ate o GL provar no Acer.

## 8. Atualizacao apos `analise-cerimonia-gpui.md` (decisoes tomadas pelo assistente, 19/12)
Achados que mudam o plano: (1) mesmo `View::cached` nao elimina o custo da cena (`reuse_paint` reinsere cada primitiva no `BoundsTree`) e e fragil (`refresh()` o anula; ler o `Core` nao invalida a view), entao o nivel A rende menos do que eu supunha; (2) o painel de plugin ja e um widget retido feito a mao (so 10 arquivos / 6,5 mil linhas tocam o gpui); (3) das 114,8 mil linhas de GUI de producao, 64,6 mil nao tocam o gpui, o que torna o nivel C viavel; (4) ha trabalho morto barato de tirar: div vazio por controle (`panel.rs:3375`), `format!` de ids por quadro (`panel.rs:3333`), 54+ closures de acao por render do Workspace (`workspace.rs:972-1088`), `tracks()` por quadro (`composition.rs:616`), pump a 100 Hz lendo variavel de ambiente (`core.rs:79,145`), `pace::again` notificando o Workspace a 30 Hz (`pace.rs:96`).

Respostas as 9 decisoes do relatorio:
1. Nivel alvo: A agora, depois B na ordem B1 Surface, B2 FixedPanel, B3 sprite parametrico, B4 z-order explicito, B5 texto pre-moldado; B6 (acoes) e B7 (gpui-component) depois. C e o destino: hospedar o toolkit novo dentro do gpui como um elemento (B1/B2 ja e isso) e migrar tela a tela; a decisao de ir ate a C e tomada com numeros de G1 apos B1-B5.
2. `gpui-component` sera substituido (B7) por campo de texto proprio, tooltip, switch e root de overlays. Campo de texto: teclado Latin, copiar/colar e selecao basica; sem IME por enquanto (usuario pt-BR).
3. Layout: manter taffy nas telas de formulario; `FixedPanel` nos paineis; remover taffy so se a C avancar.
4. Acoes: trocar por despachante unico por id (B6), depois de B1-B5 e apenas se G1 mostrar custo relevante.
5. Texto: so escritas Latin (pt-BR, ingles e afins): `Shaping::Basic` por padrao, atlas de digitos, rotulos pre-moldados; manter cosmic-text; caminho avancado fica atras de uma variavel para fallback.
6. Multi-janela: continua suportado (janelas de plugin e efeitos); paineis flutuantes dentro da janela principal ficam como melhoria futura.
7. Testes: B mantem o harness atual; reescrever os ~10 mil linhas de teste de GUI so se a C comecar.
8. Medicao primeiro: sim. G1 (`LM_FRAME_STATS` no fork) vem antes de G2; microbenchmark e capturas na pasta do HD.
9. O fork nao acompanha mais o upstream; sem documentar diff; remover o que nao usamos (inspector, uniform_list/animacao se nao usados, flags do taffy grid/float/block depois de confirmar uso: o app usa 1 grid).

Ordem de execucao revisada: G0 (em curso) -> G1 (instrumentacao) -> G2 (trabalho morto + cached onde fizer sentido, com observers) -> B1 -> B3 -> B2 -> B4 -> B5 -> medir -> B6/B7 -> decisao C.
