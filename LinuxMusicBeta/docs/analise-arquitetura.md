# Analise de arquitetura do LinuxMusicBeta

Somente leitura. Nada foi compilado nem medido em execucao. Rotulos: **[F]** fato (lido no codigo, com arquivo:linha ou comando), **[H]** hipotese, **nao medido** quando falta numero. Os comandos `cargo tree --offline` e `size` foram os unicos usados alem de leitura. As analises de DSP/alocacoes (`docs/analise-gargalos-motor.md`) e de UI/GPU ficam fora; ver tambem `docs/varredura-itens-dinamicos.md` e `docs/plano-renderizador-gl33.md`.

Decisao do usuario incorporada ao item 7: quebrar compatibilidade e aceitavel. Projetos salvos com plugins externos nao precisam continuar abrindo, e nao precisa haver migracao nem fallback de "plugin ausente".

## Resumo (8 linhas)

1. O programa e uma biblioteca de 57 crates (929 pacotes no Cargo.lock) servindo dois binarios: `linuxmusicbeta` (GUI, 553 MB com debug=1, 107 MB de codigo) e `lm-headless` (motor, 166 MB). [F]
2. O GUI e "cliente fino" so no tempo de execucao: no link ele contem o motor inteiro (`lm-gui-app` depende de `lm-session`, que depende de ~20 crates de plugins). 738 pacotes na arvore do GUI contra 129 do headless. [F]
3. O motor tem um modelo de dados bom (arvore imutavel com compartilhamento estrutural, undo por checkpoints, deltas por identidade) e um protocolo que ja manda deltas, nao o estado inteiro. [F]
4. O acoplamento mais caro e o de build: `BUILD` e um hash das fontes de 6 crates, e o GUI exige build identico ao do servidor. Isso causa o erro de servidor velho. [F]
5. Na maquina de 2 nucleos o motor usa: thread de audio, thread antecipada, thread principal de 10 ms, compilador, diario, vigia, mais o GUI e seu cliente: mais threads quentes que nucleos. [F para a lista, H para o impacto]
6. O motor ao vivo e single-thread (`Limits.workers = 0`); o paralelismo existe so no motor antecipado e e zerado com 2 nucleos. [F]
7. O suporte a plugins externos soma ~22,7 mil linhas Rust/C em 9 crates (+814 linhas em `lm-session/src/external.rs`), so 2 dependencias externas novas (`vst3`, `com-scrape-types`) e liblilv do sistema. Remover simplifica o modelo de processos, mas ganha pouco tempo de build. [F/H]
8. Maior alavanca de build e de RAM: separar catalogo/metadados de plugins do DSP, para o GUI nao linkar o motor, ou fundir os dois binarios em um so executavel que se auto-executa como servidor.

## 1. Mapa de processos e threads

### Diagrama (estado atual, [F] salvo indicacao)

```
 +------------------------------ processo GUI: linuxmusicbeta ------------------------------+
 | thread principal gpui (X11) : View/Render a cada frame, Core::on_pump a cada 10 ms        |
 |    (core.rs:76-90, timer do gpui), mirror da arvore do projeto, RemotePort                |
 | executores de fundo do gpui (rasterizacao, tiles de onda: tiles.rs)                       |
 | lm-remote-client-in  (le quadros do socket -> canal mpsc)  client.rs:502                  |
 | lm-remote-client-out (escreve)                                                            |
 | lm-remote-connect / -reconnect / upload / download (sob demanda)                          |
 | lm-client-midi (MIDI desta maquina encaminhado ao servidor) clientmidi.rs:37              |
 +------------------------------------------|-----------------------------------------------+
                                            |  socket Unix (padrao) ou TCP+token
                                            |  quadro = 5 bytes + payload
                                            |  tipos: 0 JSON, 1 telemetria, 2 picos, 3 display,
                                            |         4 upload, 5 download  (wire.rs:13-18)
 +------------------------------------------v-----------------------------------------------+
 | processo motor: lm-headless serve --daemon  (desacoplado do GUI, grupo de processo proprio)|
 |  server.rs do app: gui-app/src/server.rs:84-90                                             |
 |                                                                                            |
 | THREAD PRINCIPAL (dona do estado: Session, Document, LocalPort)                            |
 |   loop: port.pump(); server.pump(); dorme 10 ms  (lm-headless main.rs:340-356)             |
 |   pump = telemetria, MIDI, OSC, externos, operacoes, diff do documento, compile, diario,   |
 |          status (session.rs:1269-1340)                                                     |
 |                                                                                            |
 |  lm-audio-alsa (RT)   <-- callback do dispositivo; Renderer.render()                       |
 |  lm-render-N (RT)     workers do motor AO VIVO: 0 por padrao (spec.rs:43)                  |
 |  lead engine (thread) renderiza ate 200 ms a frente; workers = cores-2, no max 1           |
 |  lm-compile           compilador arvore -> Program (thread.rs)                             |
 |  lm-journal           diario/autosave (journal.rs:278)                                     |
 |  watchdog (250 ms)    watchdog.rs:121                                                      |
 |  lm-worker x N        operacoes longas (abrir, salvar, exportar, importar); N=cores-2 (1-8)|
 |  lm-io: reader.rs, disk.rs (gravacao), midi.rs x2, mididev.rs, dummy.rs                    |
 |  lm-sys-linux bus     D-Bus rtkit/logind (bus.rs:185)                                      |
 |  lm-netaudio threads  (audio por rede, opus)                                               |
 |  lm-remote: accept + por conexao lm-remote-in e lm-remote-out; threads de arquivo/lista    |
 |                                                                                            |
 |  filas SPSC (rtrb) e triple_buffer entre principal <-> audio: installs, comandos,          |
 |  parametros (ParamSlots), eventos, transporte, MIDI, telemetria (renderer/lib.rs:1-11)     |
 +-----------------------------|--------------------------------------------------------------+
                               | so se houver plugin externo carregado (sera removido)
                               |  memoria compartilhada + futex (lm-sys-ipc) + protocolo proxy
 +-----------------------------v--------------------------------------------------------------+
 | lm-plugin-host (0..N processos auxiliares): LV2, CLAP, VST3, LADSPA, janela X11 (lm-sys-gui)|
 +--------------------------------------------------------------------------------------------+
```

Em `target/release` existem `linuxmusicbeta` e `lm-headless`, **nao** existe `lm-plugin-host`. [F] `HostConfig::find()` + `helper_exists()` (`external.rs:261-264`) so liga o suporte se o binario do auxiliar existir. Ou seja, nos builds atuais o auxiliar nao roda.

Quem e dono do estado do projeto: a `Session` do processo motor (`Document` vive na thread principal, e `!Send`, `document.rs:206-209`). O GUI mantem um espelho da arvore (`Document::mirror`, `document.rs:1003`; cliente em `client.rs`), nao um segundo dono. [F]

Modos: `--in-process` mantem tudo no processo do GUI (so testes e benchmarks, `main.rs` do app:28-29, 148-170). [F]

Existem tres consumidores da mesma API `CorePort` (`lm-port/src/lib.rs:425-480`): `LocalPort` (em processo), `RemotePort` (socket) e `lm-port-fake` (testes). Essa abstracao e a melhor decisao de arquitetura do repositorio. [F]

## 2. Grafo de audio

- **Agendamento** [F]: o `Program` compilado tem `levels` (camadas topologicas); em cada camada os nos independentes podem ir para workers (`renderer.rs:2667-2720`). Um no so vai para worker se `cost_ns >= 3000` (`DISPATCH_MIN_NS`, `renderer.rs:67`) e houver worker ocioso. A thread de audio roda nos tambem e faz *spin-wait* (`spin_loop`) enquanto espera workers, com prazo `WORKER_DEADLINE` (R-8). Workers giram 4096 iteracoes antes de estacionar (`exec.rs:~110`). Os somatorios acontecem na thread de audio em ordem fixa, entao o resultado e bit-identico independente de quem rodou o no.
- **Motor ao vivo e single-thread por padrao** [F]: `Limits::default().workers = 0` (`spec.rs:43`) e a sessao so troca `max_nodes/max_params` (`session.rs:185`; headless usa `lm_render::Limits{..default}` em `lm-headless/src/main.rs:223`). Os workers do ao-vivo nao existem na pratica.
- **Processamento antecipado** (`docs/processamento-antecipado.md`, `anticipation.rs`) [F]: um segundo `Renderer` numa thread propria renderiza nos "antecipaveis" (faixas nao armadas, sem monitoracao de entrada) em blocos de 2048 ate 200 ms (padrao; 50-1000) a frente e entrega por aneis. Fica desligado com menos de 2 nucleos (`Setting::from_preferences`). Workers do antecipado: `cores.saturating_sub(2).min(max(workers,1))`, isto e **0 em 2 e 3 nucleos, no maximo 1 em 4 ou mais** (`anticipation.rs:187`).
- **Tamanho de bloco e latencia** [F]: bloco pedido vem das preferencias (`audio.block`, padrao 256, `prefs.rs:29`, limitado a 16-4096). Periodos ALSA entre 2 e 8 (`alsa.rs:200`). A latencia reportada e `input = periodo + resampler/2`, `output = buffer inteiro (periodo x periodos)` (`alsa.rs:~270-290`). Plugins com latencia entram por PDC por caminho no compilador. O antecipado acrescenta latencia de *inicio* (ate `PRIME_TIMEOUT` 250 ms, `anticipation.rs:~22`) em cada comando de transporte, nao latencia de audio.
- **Tracks, buses, sends**: o compilador (`lm-compile/src/core.rs`, 2743 linhas) traduz faixas, saidas, mesa com rack, inserts, sends, sidechains, solo, PDC e metronomo para um unico `Program` imutavel, reaproveitando itens e curvas quando o no da arvore e o mesmo (V8). Cada mudanca *estrutural* (`diff.structural`, `session.rs:1300-1306`) recompila a arvore inteira numa thread, mantendo o programa antigo ate o novo ficar pronto. O custo por compilacao em projeto grande **nao foi medido**. [H: escala com o numero de nos, nao com o tamanho da edicao.]
- **O que limita a escala em 2 nucleos** [H, nao medido]: a thread de audio carrega todo o motor ao vivo; o antecipado so ajuda se houver faixas nao armadas; a soma "GUI + processo motor (principal 100 Hz) + audio + antecipado + compilador" disputa 2 CPUs. Em caso de faixa armada (gravando com monitoracao) todo o caminho vira ao vivo e nao ha como paralelizar (workers = 0). A opcao imediata e permitir `Limits.workers >= 1` ao vivo em 4+ nucleos e medir; o mecanismo ja existe e e testado.

## 3. Estado e modelo de documento (lm-state, lm-doc, lm-session)

- **Valor** [F]: `Value` e uma arvore imutavel JSON-like; `Arc` + `imbl::OrdMap/Vector`, clone O(1), igualdade de identidade `same_node` (`lm-state/src/value.rs:1-13, 49-71`). Editar um parametro cria um novo caminho da raiz ate a folha, nao uma copia do projeto.
- **Edicoes** [F]: `Document::transact(label, |edit| ...)` e tudo-ou-nada, com regras de dominio (ciclos de roteamento, limites). `Diff` e fundido pelo estado final (`diff.rs:1-3`). Gestos (arrastar knob) abrem passo unico de undo (`begin_gesture/gesture_update/gesture_commit`, `document.rs:867-921`).
- **Undo** [F]: lista de `checkpoints` (um `State` = raiz + dois indices persistentes) mais `steps` com diff e inverso; `history_limit` padrao 1000 (`document.rs:43, 213-224`). Como os estados compartilham estrutura, nao copia o projeto inteiro. [H: a memoria de 1000 passos em projeto com audio colado inline nao foi medida; recursos de audio ficam por hash BLAKE3 fora da arvore.]
- **Como o GUI fica sabendo** [F]: `Feed`/`drain` no motor (pull); o servidor calcula `delta::delta(old,new)` por identidade (`delta.rs:1-60`) e manda uma mensagem JSON `update` com `ops`, `diff`, `modified/can_undo/can_redo` a cada pump em que mudou (`server.rs:895-925`). Nao ha envio de estado completo salvo no *snapshot* inicial e em re-sincronizacao. Estado nao-documento (prefs, status, ui, learning, hand_won) vai por mensagens proprias comparadas por identidade (`server.rs:929-1000`).
- **Pontos de atencao** [F/H]: `status` e reconstruido por `refresh_status` sempre que `status_stale()` (`session.rs:2850-2864`); o comentario de `core.rs:276` diz que a sessao reconstroi a arvore de status a cada pump e que e igual. [H: custo de CPU pequeno mas nao nulo, executado a 100 Hz na thread principal.]
- Dado o foco no modelo, a decisao e acertada; o que falta e *medir* o tempo do pump em projetos grandes (ha instrumentacao temporaria `lm_port::dbg::hit` em `core.rs`, `client.rs`, `lm-port/src/lib.rs`, que parece servir a isso).

## 4. Protocolo cliente/servidor (lm-remote)

- **Formato** [F]: quadros `u32 comprimento + 1 byte tipo`. JSON compacto para mensagens (`lm_state::to_json_compact`), binario para o que e denso: telemetria (medidores em dB quantizado `u16`), blocos de pico (`i16`), displays de plugin, upload/download. Teto 512 MB do servidor ao cliente (um snapshot inteiro) e 32 MB do cliente (`wire.rs:20-34`).
- **Frequencia** [F]: telemetria a pedido do cliente, `telemetry_hz = pace::HZ = 30` (`lm-gui-app/src/main.rs:~166`); o servidor so envia o proximo quadro continuo quando o anterior saiu (sem fila), e nao reenvia quadro identico parado (`server.rs:1077-1110`). Atualizacoes de documento: sob demanda, em delta. Pump do servidor com orcamento de 4 ms (`server.rs:101`).
- **Backpressure** [F]: caixa de entrada limitada por conexao, o leitor para de ler enquanto o pump nao consumiu (`server.rs:430`); fila de saida limitada em bytes (64 MB) e quadros, cliente que nao le e cortado (`server.rs:172-190`); downloads dormem 1 ms enquanto a fila passa de 8 MB.
- **Versionamento** [F]: `PROTOCOL = 1`, `PROGRAM = CARGO_PKG_VERSION` e `BUILD = hash FNV-1a das fontes .rs/.toml de lm-remote, lm-port, lm-state, lm-doc, lm-session, lm-base` (`lm-remote/build.rs:19-39`). No modo `gui` as duas pontas precisam do **mesmo** BUILD (`proto.rs:3-5, 20-23`). Qualquer edicao em qualquer um desses 6 crates (lm-session sozinho tem 34 mil linhas) muda o hash. O servidor sobrevive ao GUI (`server.rs:6-7` do app: grupo de processo proprio, sem stdin), logo um GUI recem-compilado encontra um `lm-headless` velho: erro `remote.version_mismatch`. Ha tratamento (`Starting::Server{replace}`, `main.rs:382-414`, para o servidor antigo e sobe o novo), entao o erro e recuperavel; o problema e estrutural: a politica "mesmo build" e um sintoma de que cliente e servidor sao **um programa so** (o cliente ate usa `internal_plugins()?.project_schemas()` local, `main.rs:~163`).
- **A divisao custa mais do que da?** [H]. O que ela da: audio e gravacao continuam se o GUI cai ou fecha; GUI pode controlar outra maquina por tunel SSH com token (usuario pediu: "sempre cliente e servidor"). O que custa: um processo e ~7-10 mil linhas de codec/cliente/servidor (`lm-remote` = 10,1 mil linhas), um espelho da arvore no GUI (RAM dobrada da arvore, nao medida), latencia de ida e volta em cada `apply` (retorna `Pending`), um problema de versao, um segundo conjunto de threads por processo. Em maquina de 2 nucleos e 3,6 GB, nao medido. Alternativa barata mantendo o beneficio: ver nivel A/B em "Arquitetura alvo".
- Observacao: a Unix socket local nao exige JSON; `serde_json`/`lm_state::to_json_compact` a 30 Hz e pequeno. O alvo de otimizar seria o delta de gestos de knob (uma mensagem por mudanca) e a codificacao do snapshot. [H]

## 5. Arquitetura de UI

Ver `docs/varredura-itens-dinamicos.md` (ja lido) e `docs/plano-renderizador-gl33.md` (ja lido). Pontos adicionais de arquitetura:

- **Imediato** [F]: nenhum `.cached(` em lm-gui; layout e cena reconstruidos por view a cada notificacao. `Core::on_pump` roda a 10 ms na thread do GUI e chama `cx.notify` quando algo mudou; o ritmo de animacao e 30 Hz (`pace.rs:24`).
- **Trabalho por quadro proporcional ao visivel ou ao alterado?** [F/H]: o gpui constroi a cena inteira da view que notificou. Para a pagina de composicao e o piano roll o numero de primitivas cresce com o que esta *visivel* (grade, notas, itens), nao com o que mudou. Nos paineis de plugin o cache e por controle e por estado (bom), exceto superficies `live` que re-rasterizam por quadro de telemetria (`panel.rs:2969-2971`, dos documentos citados).
- **Onde um desenho retido ou parametrico entra** [H]: (a) `pace::again` ja e o ponto unico de pedido de animacao, e o lugar natural para separar "frame de dados" de "frame de layout"; (b) para medidores/agulhas/playhead, o que muda e um uniforme: no renderizador GL proprio (`vendor/lm-gl-renderer`) isso vira uma camada com transformacao por instancia, desde que o gpui exponha uma primitiva "sprite com transformacao" (precisa de fork do `gpui`, que o usuario ja aceitou); (c) para os paineis de plugin, mover a rasterizacao CPU (`lm-gui-plugins/src/raster.rs`) para texturas de corpo estatico + ponteiro por uniforme (itens B1-B4, A10, A18-A20 dos documentos).
- **Acoplamento de build** [F]: `lm-gui-plugins` (69 mil linhas) depende de `lm-plugins-modeling`, `lm-modeling` (32,7 mil linhas), `lm-plugins-zyn` apenas para ler o layout/defaults de rostos (`lm-gui-plugins/Cargo.toml`), arrastando DSP de modelagem para o GUI.

## 6. Arquitetura de build

- **Grafo** [F]: 57 crates. `lm-session` e o hub: depende de ~20 crates de plugins (`lm-plugins-*`), `lm-io`, `lm-netaudio`, `lm-compile`, `lm-osc`, `lm-smf`, `lm-plugin-proxy`. `lm-headless` e `lm-gui-app` dependem de `lm-session`. Qualquer mudanca num plugin recompila o plugin, relinka `lm-session` (recompila-o se a API mudou) e os dois binarios; nao ha ponto de corte.
- **Maiores crates (linhas .rs)** [F]: `lm-plugins-effects` 124,3 mil (136 arquivos, **um unico crate**, a unidade de compilacao incremental do rustc e o crate), `lm-dsp` 70,1 mil, `lm-gui-plugins` 69,3 mil, `lm-gui` 54,7 mil (12 mil em arquivos de teste dentro de `src`), `lm-session` 34,2 mil, `lm-modeling` 32,7 mil.
- **Pacotes por binario** (`cargo tree --offline -e normal`, unicos, incluem workspace) [F]: lm-gui-app 738, lm-headless 129, lm-session 126, lm-plugin-host 82. Externos de `lm-plugin-host` alem do que o headless ja traz: apenas `vst3` e `com-scrape-types` (mais `lilv` via pkg-config). O custo pesado externo e do GUI (gpui-pre, gpui-component, wgpu, fontes, imagem): cerca de 424 pacotes que so o GUI usa.
- **Tamanho dos binarios** [F, `size`]: `linuxmusicbeta` text 107 MB, `lm-headless` text 36,8 MB. O GUI carrega ~70 MB a mais de codigo, dos quais o motor inteiro e duplicado em relacao ao servidor. Nao medido: RSS real.
- **Perfil** [F]: `release` thin LTO, `debug = 1`, `panic = "unwind"` (`Cargo.toml` raiz); dev opt-level 1 e `incremental = false` (decisao pelo disco). Sem `.cargo/config` para linker rapido (so alias `app`).
- **Por que o incremental e lento** [H]: (i) crates gigantes (effects, dsp) = reaproveitamento incremental baixo e `incremental=false` em dev; (ii) `lm-session` fica a jusante de todos os plugins; (iii) `lm-remote/build.rs` faz `rerun-if-changed` nas fontes de 6 crates e hasheia todos os arquivos (barato, mas forca recompilar `lm-remote` sempre que `lm-session` muda, e os dois binarios dependem dele); (iv) LTO thin sobre binario de 107 MB de codigo; (v) build completo do workspace ~35 min (informado, nao medido por mim).
- **Opcoes concretas** (a maioria e H, estimativa):
  1. **Linker rapido** (`mold`/`lld`) em `.cargo/config.toml` para dev e release: ganho tipico de minutos no link do GUI de 553 MB; nao medido.
  2. **Separar catalogo de DSP**: criar `lm-catalog` (descritores/esquemas/ids/categorias, sem DSP) usado pelo GUI, `lm-remote` e `lm-doc`; DSP so entra em `lm-session`. Hoje o descritor carrega o construtor do processador (`Descriptor` em `lm-plugin`), por isso `internal_plugins()` puxa tudo.
  3. **Quebrar `lm-plugins-effects`** em familias (calf, ladspa-ports, rack, pedais...) com features ou crates; deixar o default de desenvolvimento com poucas familias.
  4. **Perfil `dev` com `prefer-dynamic`** nao e possivel para o grafo inteiro em Rust sem ABI estavel, mas `lm-gui-plugins` e `lm-gui` podem virar `dylib` em dev, ou ser compilados em `opt-level` 0 (so o DSP em 2/3, como ja ha `lm-dsp`).
  5. **Workspace padrao menor**: `default-members` = `lm-gui-app` + `lm-headless`; excluir `lm-sys-vst3-test`, `lm-modeling-lab`, `lm-rack-face-dev`, `lm-sys-guitarix`/`nam`/`resid` (C++) por feature quando nao precisar.
  6. **Remover plugins externos** (item 7): tira 9 crates e a necessidade de liblilv/vst3, mas, como os externos sao crates folha, o ganho de build do binario principal e pequeno; ganho esta em `cargo test --workspace` e CI.
  7. **Mesclar hash de BUILD**: usar `git describe`/timestamp do executavel em vez de hash de 6 crates removeria a dependencia de `build.rs` de fontes (ou ver item "executavel unico").

## 7. Remocao do suporte a plugins externos (mapa de pegada; executada em 19/12, ver decisoes-automaticas.md)

### 7.1 Veredito sobre os itens ambiguos
- `lm-plugins-amplifikation` ("Kuassa Amplifikation Lite", `kuassa-lite`): **proprio**. E uma reimplementacao em Rust de um modelo medido, com testes A/B contra a referencia (`docs/amplifikation-lite.md`; `src/lib.rs:28-77`). Nao hospeda nada. **Fica.** Pergunta de licenca/marca ao usuario fora desta analise (o nome Kuassa aparece em ids, GUI e i18n).
- Os "ports LADSPA" em `lm-plugins-effects` (swh, cmt, caps, tap) e `origin_of(...) == "ladspa"` (`browser.rs`, `categories.rs:573-643`, `effect_picker.rs:292-516`): **codigo proprio** em Rust (portes), so rotulado "LADSPA port". **Ficam.** Os rotulos `ORIGINS` do picker continuam validos.
- `lm-plugins-sampler` cita avldrums.lv2 apenas como fonte de imagens e mapas (`panels/sampler.rs:7, 76-79`). **Fica.**
- `lm-sys-guitarix`, `lm-sys-nam`, `lm-sys-resid`, `lm-sys-sndfile`, `lm-sys-samplerate`, `lm-sys-rubberband`, `lm-sys-opus`, `lm-sys-alsa/jack/coreaudio/linux/fpu/memtrap` **ficam** (motor proprio, nao hospedagem).

### 7.2 (a) Codigo puro de hospedagem externa (seguro apagar)

Linhas Rust/C contadas com `cat | wc -l` por crate (inclui testes):

| Crate | Linhas | Testes dentro | O que e |
|---|---:|---:|---|
| `lm-plugin-host` | 4012 | 1207 | binario auxiliar: LV2, CLAP, VST3, LADSPA, plugins de teste |
| `lm-plugin-proxy` | 1991 | 0 | lado do nucleo: bloco compartilhado, protocolo, `Proxy` (Processor), supervisao, scan |
| `lm-sys-ipc` | 555 | 0 | memoria compartilhada/futex entre processos (so proxy e host usam) |
| `lm-sys-gui` | 659 | 29 | janela X11/Cocoa do plugin externo (so o host usa) |
| `lm-sys-vst3` | 3072 | 136 | binding VST3 |
| `lm-sys-vst3-test` | 6 | 0 | plugin VST3 de teste (cdylib) |
| `lm-sys-clap` | 7457 | 234 | binding CLAP (inclui cabecalhos em `clap/`) |
| `lm-sys-ladspa` | 837 | 116 | binding LADSPA |
| `lm-sys-lilv` | 4109 | 1053 | binding LV2/lilv (usa `links = "lilv"`, `build.rs`) |
| **Total** | **22 698** | | |

Reverse deps desses crates [F, grep de `Cargo.toml` e `use`]: `lm-sys-ipc` <- `lm-plugin-proxy`, `lm-plugin-host`; `lm-sys-gui` <- `lm-plugin-host`; `lm-sys-vst3/clap/ladspa/lilv` <- `lm-plugin-host` (e testes proprios); `lm-sys-vst3-test` <- dev-dependency do host; `lm-plugin-proxy` <- `lm-session` (`Cargo.toml`: "Third-party plugins in helper processes (I-9.6)") e `lm-plugin-host`. Nada mais no workspace depende deles. `lm-sys-linux` e usado pelo host mas **fica** (usado por lm-io, lm-session).

Itens de configuracao a apagar:
- `Cargo.toml` raiz: entradas `[workspace.dependencies]` de `lm-sys-lilv, lm-sys-ipc, lm-sys-gui, lm-sys-clap, lm-sys-ladspa, lm-sys-vst3, lm-sys-vst3-test, lm-plugin-proxy, lm-plugin-host` (linhas ~95-112) e a dependencia `vst3 = "0.3"` com seu comentario; o membro glob `crates/*` pega sozinho o resto. Efeito no `Cargo.lock`: some `vst3`, `com-scrape-types` e, se nada mais usar, `libloading`-like que eles trouxerem (verificar com `cargo tree -i`).
- `crates/lm-session/Cargo.toml`: `lm-plugin-proxy`.
- `deny.toml`/`ci/check-workspace-deps.py`: nenhuma linha especifica encontrada por grep em `ci/*.py`, mas `ci/check-unsafe.py` e `core-banned-crates.txt` devem ser revistos (nada achado por nome).
- CI/sistema: `ci/system-deps/apt.txt`: `liblilv-dev` (lm-sys-lilv), `lv2-dev`, `gcc` (comentario "its tests compile a test LV2 bundle"; **manter `gcc` se algum `build.rs` C++ proprio precisar**, ele e preciso para guitarix/nam/resid via `cc`); `ci/system-deps/brew.txt`: `lilv`; `ci/install-system-deps.sh:54` loop `lilv-0` no pkg-config; `ci/tsan-suppressions.txt:5` (`called_from_lib:liblilv-0.so`). `build-linux.sh` nao cita lilv diretamente (le as listas de `ci/system-deps/*.txt`). `tools/clean-stale-builds.sh` e `tools/ladspa-ab/render.c` (comparacao A/B contra LADSPA nativo: **ver pergunta C3**), `tools/gen_guitarix_panels.py` cita `lm-sys-guitarix` (nao e externo, fica), `tools/perf-probe/Cargo.lock` cita os crates (lockfile de ferramenta separada).
- `crates/lm-plugins-effects/tests/data/calf/reversedelay/render_block.c`: apenas cita `lm_sys_*` em comentario/dados de teste (verificar, provavelmente fica).

### 7.3 (b) Codigo compartilhado que os plugins proprios usam (NAO apagar, mas tem pedacos mortos)

- `lm-plugin/src/registry.rs`: `Registry` serve os plugins proprios; a parte externa e `External`, `ExternalBuild`, `Source::External`, `with_external`, `is_external`, `EntryInfo.third_party`, `CHUNK_KEY` (linhas 22-60, 146-187, 205-262, 291, 366, 413-437). **Apagar so os braços External**; o registro estatico fica. `lm-plugin/src/lib.rs:26` reexporta `CHUNK_KEY, External, ExternalBuild`. `lm-plugin/src/testing/suite.rs:~753` ("External plugins (I-9.6)") testa o caminho externo: apagar.
- `lm-render/src/processor.rs:430-450`: `PluginRequest::{StateChanged, GestureBegin, GestureEnd}` sao documentados como "third-party plugins only". `LatencyChanged`, `ParamChanged`, `Error` sao usados por plugins proprios (`lm-plugins-sampler/src/processor.rs`, `lm-plugins-effects/src/effect.rs`): **ficam**. Os tres primeiros sao deletaveis, junto com seu tratamento em `lm-render/src/renderer.rs`/`telemetry.rs`, `lm-compile` (`thread.rs`, `core.rs`) e `lm-session/session.rs`/`external.rs`. [H: verificar com `cargo check` depois]
- `lm-compile/src/types.rs:117`: `same_except(sa, sb, &[PARAMS_KEY, CHUNK_KEY])` (mudanca so do `chunk` nao reconstroi o processador): deletavel.
- `lm-compile/src/core.rs:587` `set_catalog` ("a scan grew the plugin catalog"): mutacao do catalogo em tempo de execucao so existe por causa do scan. Com catalogo estatico, deletavel (e `renew()` em `core.rs:~575`, descrito como "third-party plugin crashed or hung", **avaliar**: tambem pode servir a plugin proprio que morreu por panic; pergunta C1).
- `lm-session/src/session.rs`: `mod external` (49-51), campo `external: ExternalCore` (503, 876), `external_start` (881), `external_pump` (1283), `external_built` (1840), `external_request` (2231), `external_before_save` (2427-2428) e `!self.external.save_waiting` (1126), `plugin_host_of`, ACTIONS de `external.rs` encadeadas em `actions.rs:216, 275-277`.
- `lm-session/src/external.rs` (814 linhas): inteiro deletavel. Contem: scan, bloqueio, `plugin.recreate`, `plugin.window.open/close`, `plugin.group`, `plugin.scan`, `plugin.unblock`, estado do plugin em hex (`protocol::hex/unhex`, linhas 484, 646), cronometros (`PROBE_TIMEOUT`, `STATE_TIMEOUT`, `WINDOW_TIMEOUT`), `FOLDER_FORMATS`.
- `lm-session/src/export.rs:242-244`: `downcast_mut::<lm_plugin_proxy::Proxy>` + `Deadline::Wait` ("um plugin de terceiros e esperado a cada bloco"): deletavel.
- `lm-session/src/prefs.rs:107-125`: chaves `plugins.folders.{lv2,clap,vst3,ladspa}`, scans anteriores, lista `blocked` (`plugins.blocked`): deletavel (compatibilidade nao importa).
- `lm-session/src/port.rs:543-607, 1115, 1252`: `third_party` na lista de plugins (`PluginInfo.third_party`, `lm-port/src/browse.rs:53-68`), categorias "Third party"; `lm-session/src/browser.rs:137-139` (`"lv2"/"vst3"/"clap"` como tipos de entrada "Other"), `184-197` (`THIRD_PARTY_CATEGORY`, `third_party_category`), testes em 677-711; `lm-session/src/index.rs:437, 552-584, 667-669`; `lm-session/src/categories.rs`: a parte "third_party" (nao os rotulos "ladspa" dos portes proprios).
- `lm-remote`: `codec.rs:105-192` (`externals_to/externals_from/adopt` e campo `third_party`), `server.rs:869-871, 884, 935-945` (mensagem `plugins` com `externals`; `plugins_revision`), `client.rs:763-764, 880-892, 1056, 1400` (`adopt_externals`), `lm-remote/tests/it/plugins.rs` inteiro e `tests/common/mod.rs:41`. `lm-port/src/lib.rs:563` `plugins_revision` (numero que muda quando o scan acrescenta plugins): deletavel junto.
- `lm-gui`: `settings.rs:302` (`PLUGIN_FORMATS`), pagina Plugins `settings.rs:314, 604-606, 1374-1500` (pastas, botao Scan, lista de bloqueados, acao `plugin.scan`, `plugin.unblock`); `instrument.rs:1110-1115` (chip roxo de terceiros), `1746-1757` (botao "Open the plugin's window"); `effect.rs:499-500` (idem); `export.rs:8, 607-611` (aviso H18 "plugins de terceiros nao prometem o mesmo resultado"); `notices.rs:66` ("Recreate the plugin"); `ui/i18n.rs:265` (nome de terceiro); `effect_picker.rs:348` ("Third party"); testes em `tests/effect_picker.rs:234-238` (esses citam `ladspa` como origem de porte proprio, **ficam**), locales (`lm-gui/locales`: chaves "Scan", "Plugins" folders, "Third party", "Open the plugin's window").
- `lm-gui-plugins/src/host.rs` e o comentario `I-22` ("janela propria de plugin de terceiro, o auxiliar a cria"): verificar; nao parece depender de externos.
- Docs a atualizar/arquivar (ver 7.6).

### 7.4 (a') Codigo que existe so para carregar, salvar ou migrar referencias a plugins externos (deletavel; compatibilidade nao importa)
- Campo `chunk` (blob opaco hex) do estado de plugin externo e `CHUNK_KEY` (`registry.rs:22`, `compile/types.rs:117`, `external.rs:484, 646`); o esquema de tipo `Any` do `state` existe em `lm-state/src/schema.rs:73` com texto "a third-party plugin's `chunk`": a variante `Any` pode ter outros usos (checar antes).
- Ids de plugin com prefixo de formato (`clap-<hex>`, `vst3-<hex>`, `lv2-<hex>`, `ladspa-<hex>`): `registry.rs` (doc de `External.id`), `browser.rs:187-197`, `port.rs:545`, `lm-plugin-proxy/src/external.rs` (`plugin_id`).
- `lm-doc/src/edit.rs:435-440` `check_plugin` devolve aviso `doc.plugin.unavailable` para plugin desconhecido e **nao falha**. Com a decisao do usuario ele pode passar a ser erro duro ou continuar como aviso generico (e tambem cobre plugins proprios removidos no futuro); **nao e codigo exclusivo de externos**, nao apagar sem decidir (pergunta C2).
- `lm-plugin-proxy/src/scan.rs` (372 linhas), `layout.rs` (273), `external.rs` (136): leitura de resultado do scan e serializacao de layout/estado de plugin. Ja no crate proxy.
- Sem versao/migracao especifica de externos em `lm-doc/src/migrate.rs` (105 linhas, nada de externos achado por grep). [F]
- O diario (`lm-session/src/journal.rs`) guarda operacoes genericas; nao ha caso especial de externos.
- Projetos salvos que usam plugins externos hoje: o no `plugin` guarda `{plugin: "clap-...", version, state: {...chunk}}`; sem o hospedeiro, o documento mantem o no e avisa (`check_plugin`), o compilador trata como "plugin desconhecido, silencioso" (`core.rs:273`). Ou seja, ja nao quebra a abertura; depois da remocao o no fica inerte e o usuario nao tem como edita-lo, salvo remover. Se quiser limpeza ativa, e uma pergunta ao usuario (C2).

### 7.5 (c) Pontos incertos e perguntas ao usuario
- **C1.** `Compiler::renew` e a recriacao de processador apos travamento ("plugin recreate"): hoje descrito para plugin de terceiros, mas um plugin proprio que entra em panico (`catch_unwind` em `run_job`) tambem poderia usar. Manter como mecanismo geral?
- **C2.** Plugin desconhecido em projeto: manter aviso silencioso (padrao atual), tornar erro, ou apagar nos desconhecidos ao abrir?
- **C3.** `tools/ladspa-ab/render.c` compara portes proprios contra as bibliotecas LADSPA originais (A/B de DSP). Isso e ferramenta de validacao dos portes, nao hospedagem: manter? (Sem `lm-sys-ladspa` ela ja e independente, usa C puro.)
- **C4.** `panic = "unwind"` e justificado em `Cargo.toml` por "conter o panico de um plugin (I-9.3)". Com so plugins proprios o `catch_unwind` por no continua protegendo o audio de bug de DSP. Manter (recomendado).
- **C5.** O nome "Kuassa" em ids e documentos: questao de marca/licenca, nao de arquitetura.
- **C6.** `lm-sys-gui` (janela X11/Cocoa) so serve ao auxiliar. Confirma que nenhum plugin proprio abrira janela nativa propria? (Os paineis sao GPUI.)

### 7.6 Documentacao que cita o assunto (atualizar ou arquivar)
`docs/interfaces.md` (I-9.6, I-22), `docs/arquitetura-nova.md`, `docs/implementacao.md`, `docs/decisoes-autonomas.md`, `docs/paridade-1.0.md`, `docs/varredura/plugin-host.md`, `docs/varredura/ffi.md`, `docs/handoff-ladspa-review.md` (portes proprios: verificar), `docs/plano-ciclo-de-vida.md`, `docs/funcionalidades-legado.md`, `docs/plugin-categories.md`, `docs/manual/{pt,en}/05-*`. `prototypes/` (fake-core e gpui) tem telas de terceiros do prototipo, e `prototypes/Cargo.lock`; fora do workspace.

### 7.7 Testes que cobrem externos (deletam junto)
`crates/lm-plugin-host/tests/{host,session,external,clap,lv2,ladspa,vst3,common}.rs`, `crates/lm-sys-{vst3,clap,lilv,ladspa}/tests/*`, `crates/lm-sys-lilv/tests/plugin/lm_test.c` e `common/bundle.rs`, `crates/lm-sys-clap/tests/plugin/lm_test_clap.c`, `crates/lm-remote/tests/it/plugins.rs`, o caso de `lm-plugin/src/testing/suite.rs`, `lm-plugin/src/registry.rs` (testes 413-437), `lm-session/src/browser.rs:677-711` (parte de terceiros), `lm-gui/src/tests/effect_picker.rs` (so as linhas de "Third party", se houver).

### 7.8 O que fica mais simples ou rapido (todas H, nao medidas)
- **Modelo de processos**: some o terceiro tipo de processo (0..N auxiliares), a supervisao, os prazos de scan/estado/janela, o grupo de auxiliares, o mecanismo de janela X11 por processo.
- **IPC**: some `lm-sys-ipc` (memoria compartilhada + futex), o protocolo `lm-plugin-proxy/protocol.rs` e todo o ciclo de vida de processo filho.
- **Superficie de `unsafe` e FFI**: saem ~16 mil linhas de binding com `unsafe_code = allow` (vst3 3,1 mil, clap 7,5 mil incluindo cabecalhos, lilv 4,1 mil, ladspa 0,8 mil), o que reduz o escopo de `ci/check-unsafe.py`, Miri/TSAN.
- **Dependencias e build**: 2 crates externos (`vst3`, `com-scrape-types`) e 3 pacotes de sistema (`liblilv-dev`, `lv2-dev`, e o hook de CI). O binario do GUI e do headless **quase nao muda** (o host ja e binario separado e o proxy e pequeno), logo o ganho de tempo do build do produto e pequeno; ganho maior em `cargo test --workspace`, CI, `cargo clippy` e no tempo de `cargo check` do workspace inteiro.
- **Protocolo remoto**: some a mensagem `plugins` com `externals`, a re-sincronizacao de esquemas em tempo de execucao e o `plugins_revision`; o catalogo de plugins fica **estatico**, o que habilita o nivel B de arquitetura (esquema em tempo de compilacao).
- **Projeto/sessao**: some o estado assincrono "esperando o plugin salvar" (`save_waiting`) do caminho de salvar; salvar fica uma operacao puramente de arvore.

## 8. Outros riscos arquiteturais

- **Ponto unico de falha** [F]: o processo motor. Se `lm-headless` morre, o audio para; o GUI tem thread de reconexao (`client.rs:995`) mas **nao vi** relancamento do servidor no meio da sessao: `server::ensure` so e chamado no inicio (`main.rs:315`). [H: verificar com teste; se confirmado, e um buraco de recuperacao.] O vigia (`watchdog.rs`) detecta parada do callback e escreve `suspeito.json` para abrir em modo seguro *na proxima* abertura; nao recupera na hora. O diario/autosave protege o trabalho.
- **Contencao do vigia e do pump** [H]: o pump do motor e de 10 ms fixo (`PUMP_PERIOD`), o servidor tem orcamento de 4 ms; uma operacao sincrona longa na thread principal atrasa telemetria e atualizacoes do GUI (nao do audio).
- **Acoplamento de plataforma** [F]: ALSA (`lm-sys-alsa`), D-Bus/rtkit (`lm-sys-linux`), CoreAudio (`lm-sys-coreaudio`, vazio fora do Mac), JACK opcional (feature `jack`), X11 (`gpui_platform` com feature `x11`; Wayland excluido do renderizador GL), socket Unix obrigatorio (`ensure` retorna erro em nao-Unix, `server.rs:~120`). O modelo de "cliente sempre" **nao funciona em Windows** hoje.
- **Tratamento de erro entre processos** [F]: bom: erros tipados (`lm_base::Error` com chave e argumentos), `catch_unwind` por no, tempos limite, filas limitadas, GUI cancela gestos abertos ao desconectar. Falta [H]: versao do esquema do documento no protocolo, para evitar o hash BUILD.
- **Testabilidade** [F]: 4302 funcoes `#[test]`; `lm-port-fake` e `LocalPort` permitem testar GUI sem audio; Miri/loom/sanitizers para os crates de baixo nivel. O custo e que a suite do GUI (`lm-gui`, `lm-gui-plugins`) compila o gpui inteiro e tem testes visuais dependentes de macOS (capturas Metal), logo pouco verificavel no Linux de desenvolvimento. [F: `lm-gui/Cargo.toml` dev-dependencies].
- **Maquinas alvo** [H, nao medido]:
  - ThinkPad com Intel HD 4000 (Ivy Bridge, GL 3.3 completo com Mesa): o renderizador GL 3.3 e viavel. CPU de 2 nucleos/4 threads.
  - Acer com AMD C-60 / Radeon HD 7310 (Wrestler), 2 nucleos de ~1 GHz, 3,6 GB: sem storage buffers em vertex shader (motivo do renderizador GL proprio, `plano-renderizador-gl33.md:6`). Pressao de RAM: binario do GUI com 107 MB de codigo, espelho da arvore, cache de imagens de 16-128 MB (`image_cache.rs:18-25`), tiles de onda (512 imagens), motor com RAM de amostras. Nesse hardware, a decisao de separar GUI e motor significa dois processos carregando o motor inteiro no mapa de memoria (so o GUI deveria precisar de ~metade). O comentario de `pace.rs:15-17` mostra que o projeto ja foi desenhado em torno de uma E1-1200.
  - Observacao recente (do usuario): o programa travou o Acer. Nao ha evidencia nesta leitura da causa; os candidatos arquiteturais sao: oversubscription de threads, spin-wait dos workers (so em 4+ nucleos), crescimento de memoria por cache de imagens/tiles e o GUI + servidor com RAM duplicada.

## Os 10 maiores problemas arquiteturais (rankeados)

Impacto em maquinas fracas: estimativas; "nao medido" onde cabe.

1. **O GUI linka o motor inteiro** [F]. `lm-gui-app -> lm-session -> ~20 plugins`; 553 MB / 107 MB de codigo; 738 pacotes. Impacto: RAM mapeada, tempo de link e de build, e o "cliente fino" nao e fino. RSS **nao medido**. Raiz: `Descriptor` leva o construtor do DSP junto com o esquema; `internal_plugins()` e chamado no cliente (`main.rs:~163`); `lm-gui-plugins` depende de `lm-plugins-modeling/zyn` e `lm-modeling`.
2. **Versao por hash de fontes de 6 crates + dois binarios obrigatoriamente do mesmo build** [F]. Causa o erro de servidor velho; qualquer edicao em `lm-session` invalida; impede atualizar o GUI sem o motor. Impacto: operacional e de dev, nao de CPU.
3. **UI imediata com reconstrucao de cena e rasterizacao CPU dos paineis** [F, ver documentos da outra analise]. Em 2 nucleos de 1 GHz compete com o motor. Medido por outros agentes; aqui so a ligacao arquitetural: nada isola "o que mudou".
4. **Modelo de build monolitico**: crates de 124 mil e 70 mil linhas, `lm-session` como hub a jusante de todos os plugins, sem linker rapido, `incremental=false` no dev [F]. Impacto: iteracao lenta (35 min completo, informado). Ganho potencial alto, nao medido.
5. **Motor ao vivo single-thread e antecipado com 0 workers em 2-3 nucleos** [F]. Com faixa armada (gravar com monitoracao) tudo cai numa thread de audio; na Acer de 2 nucleos nao ha paralelismo util. Impacto: teto de polifonia/efeitos por maquina fraca, nao medido. A parte "antecipada" depende de `cores >= 2` e de sobrar CPU; com o GUI no mesmo hardware, o ganho e incerto [H].
6. **Thread principal do motor faz tudo a 100 Hz** (pump, servidor, MIDI, OSC, status, diario, deltas+JSON) e o status e reconstruido/comparado a cada volta [F/H]. Impacto: CPU em repouso do processo motor (nao medido) e latencia de edicao.
7. **Dois processos com espelho de arvore e RAM duplicada em 3,6 GB** [H]. Custo fixo da divisao; a vantagem (sobrevivencia do audio) so vale se o servidor for reiniciado por supervisor (hoje nao e, ver item 8).
8. **Sem supervisor de recuperacao do motor no meio da sessao** [F parcial/H]. Reconexao existe, relancamento nao foi achado. Impacto: queda do motor = audio parado ate reiniciar o GUI.
9. **Plugins externos: um terceiro modelo de processo, IPC por memoria compartilhada, 22,7 mil linhas, protocolo, scan e GUI** [F]. Ja decidido remover; impacto: complexidade e superficie de falha; hoje nem e construido em `target/release`.
10. **Catalogo de plugins dinamico (registro em tempo de execucao, mensagens `plugins/externals` no protocolo, `set_catalog` no compilador)** [F]: so se justifica por plugins externos; remove-lo habilita esquema estatico e compartilhado e simplifica o protocolo.

Menciono ainda como risco menor: instrumentacao temporaria `lm_port::dbg::hit` em varios arquivos (`core.rs`, `client.rs`, `lm-port/src/lib.rs`) com chamadas no caminho quente; deve ser removida antes de medir [F].

## Arquitetura alvo: tres niveis de ambicao

### Nivel A: incremental (dias a 2 semanas)
- Linker rapido; `default-members`; excluir crates de teste/lab do build padrao.
- Remover plugins externos (secao 7).
- Trocar `BUILD` por "mesmo executavel": o GUI inicia o servidor como `linuxmusicbeta --serve` (multi-call do mesmo arquivo, `current_exe()`), ja que o GUI **ja contem o motor**. Isso elimina a classe de erro "servidor velho" sem mexer no resto: as duas pontas sao sempre o mesmo binario. O `--connect` remoto continuaria exigindo build igual (ou o subconjunto "tool" estavel).
- Permitir `Limits.workers` ao vivo em 4+ nucleos (mecanismo pronto); medir antes.
- Remover instrumentacao `dbg::hit` apos a medicao em andamento.

### Nivel B: grande refatoracao (semanas)
- Criar `lm-catalog` (ids, esquemas, categorias, `PluginInfo`, ports, faces metadata) sem DSP; o `Descriptor` passa a ter `meta` e `build` em crates diferentes (ou o construtor atras de um ponteiro registrado so no motor).
- GUI binario: `lm-gui-app` depende de `lm-catalog`, `lm-remote`, `lm-port`, `lm-gui*`; **nao** de `lm-session`. `lm-gui-plugins` deixa de depender de `lm-plugins-modeling/zyn` (le defaults de `lm-catalog`).
- Mover `prefs`, `crashreport`, caminhos de `lm-session` para `lm-prefs`/`lm-base` para o GUI nao puxar o hub.
- Dividir `lm-plugins-effects` em familias; features por familia no motor.
- Motor: um unico `lm-engine` binario (ex-`lm-headless`) com supervisor leve no GUI que o relanca na queda.
- Remodelar o pump em dirigido por eventos (acordar por `eventfd`/condvar em vez de 10 ms fixo) mantendo 10 ms como teto.
- Resultado esperado [H]: GUI com ~1/3 do codigo atual, build do GUI independente de mudancas de DSP, RAM menor na Acer.

### Nivel C: reescrita de uma camada (meses)
Duas candidatas, escolher uma:
1. **UI retida em GL proprio** sobre o renderizador GL 3.3 ja iniciado (`vendor/lm-gl-renderer`): cena em cache por camada, uniformes por instancia para medidores/playhead/knobs, texturas para corpo de painel; o gpui fica so para layout/eventos ou e substituido. Justificativa: itens `dinamico-parametrico` dos documentos de varredura, GPU Wrestler/HD 4000, CPU de 1 GHz. Risco alto: perde `gpui-component`.
2. **Colapsar processo**: motor como biblioteca no mesmo processo do GUI (modo `--in-process` ja existe e e testado) com a opcao de servidor para uso remoto. Justificativa: remove espelho, protocolo local, versao e RAM duplicada em 3,6 GB. Custo: perde sobrevivencia do audio a queda do GUI (a razao pela qual o usuario escolheu a divisao). Nao recomendado sem medir.

## Ordem de migracao sugerida
1. (A) Remover plugins externos. Primeiro `lm-session/external.rs` e `lm-plugin-proxy`; depois `lm-plugin::External`; depois protocolo/GUI/prefs; por fim os crates `lm-sys-*` e CI. Compilar com `cargo check` em cada passo (apos liberar disco).
2. (A) Servidor = mesmo executavel; remover a exigencia de hash dos 6 crates (ou manter o hash so como aviso).
3. (A) Linker rapido e `default-members`.
4. (A) Medir: RSS do GUI e do motor na Acer, custo do pump, tempo do `compile` em projeto grande, CPU em repouso. Remover `dbg::hit`.
5. (B) `lm-catalog` e GUI sem `lm-session`.
6. (B) Dividir `lm-plugins-effects`; supervisor de relancamento do motor.
7. (C) Decidir UI retida GL apos as medidas do renderizador.

## Decisoes que o usuario precisa tomar
1. Confirmar a lista (a)/(b) da secao 7 e as perguntas C1-C6 (renovacao de processador, plugin desconhecido, ferramenta ladspa-ab, `panic=unwind`, nome Kuassa, `lm-sys-gui`).
2. Servidor e GUI no mesmo executavel (nivel A) ou binarios separados mantidos (exige `lm-catalog`, nivel B)?
3. Manter a divisao GUI/motor em processos no 3,6 GB da Acer, ou oferecer `--in-process` como modo padrao nas maquinas fracas?
4. Priorizar `lm-catalog` (GUI fino) agora ou depois do renderizador GL?
5. Permitir workers no motor ao vivo em 4+ nucleos (decisao de determinismo: o resultado continua bit-identico por projeto do exec.rs).
6. Reiniciar o servidor automaticamente se ele cair no meio da sessao?
7. Linker rapido (mold/lld) como dependencia de dev (afeta `build-linux.sh` e CI)?
