# Auditoria do modo remoto (cliente fino e servidor)

Meta do usuário: o **cliente** (a interface, `lm-gui` sobre a `RemotePort`) roda bem num AMD E1-1200 (2012, 2 núcleos
Bobcat de 1,4 GHz, OpenGL apenas, sem SSE4.1/AVX, ~4 GB); o **servidor** (`lm-headless serve`: sessão, motor de áudio,
plugins, todos os arquivos) roda num i7 de 2ª/3ª geração (AVX, sem AVX2/FMA). O cliente não guarda nada de projeto no
disco: projetos, gravações, amostras, presets e renders moram no servidor. Decisão posterior do usuário: o remoto é a
arquitetura padrão (janela e servidor sempre processos separados, mesmo numa máquina).

Este documento registra o que a auditoria achou, o que foi consertado (com os testes) e o que fica pendente.

## 1. Achados e correções

### Fronteira de arquivos

| # | Achado | Correção |
|---|--------|----------|
| F1 | `files::local()` (lm-gui) perguntava `status().connection`, que ninguém preenchia: no modo remoto a interface se achava local e usava diálogos e caminhos do cliente para arquivos do servidor. | `CorePort::remote() -> Option<RemoteInfo>` (servidor, papel, estado do enlace). `files::local` usa isso. |
| F2 | Soltar/importar MIDI mandava `midi.import` com o caminho do **cliente** para o servidor. | `CorePort::send_file(path, FileUse)`: o cliente sobe o arquivo (em pedaços, retomável, com hash) e o servidor roda a ação com o caminho **do seu** arquivo. |
| F3 | Plugins (`panel.rs`, `modulator.rs`) liam o arquivo inteiro (até 64 MB) e o mandavam como **lista JSON de inteiros** (64 MB viravam ~1 GB de `Value` e estouravam o quadro máximo de 32 MiB). | Todos usam `send_file(.., FileUse::Field{..})` (upload). O mesmo para afinações (`tuning.set_scale/keymap`) e LFO. |
| F4 | Importar da Biblioteca (caminho do servidor) chamava `import`, que no remoto sobe o arquivo do cliente **com aquele caminho** (não existe). | `CorePort::import_server(path)` + mensagem `import_server`: o servidor lê o próprio arquivo, só dentro das raízes permitidas. `files::import_server_paths`, `browser_drop`, `browser.rs` (uma linha) usam. |
| F5 | Exportar (`project.export`, `midi.export`, `clip.export_sample`, `tuning.save`) com destino escolhido no diálogo do cliente: o caminho do cliente ia ao servidor. `project.export` era **recusado** (`folder` tinha de ser filho direto da pasta de projetos). | Tabela de caminhos por ação (ver Segurança). A exportação escreve na árvore de projetos do servidor; `CorePort::download(file, to)` traz uma cópia (única escrita legítima no disco do cliente, pedida pelo usuário). `files::export_one/export_to/save_copy`. |
| F6 | Cache de picos do cliente em `data_dir()/peaks`: dado derivado do projeto no disco do cliente. | Desligado no `lm-gui-app` (`peaks_cache = None`); a memória tem teto (48 MiB, mais antigos saem primeiro). |
| F7 | O import esperava no máximo 60 s e depois **descartava** a resposta (upload longo numa rede lenta criava nada). | Espera até a resposta chegar (a conexão perdida falha o pedido). |
| F8 | `keys.rs` (presets de atalhos) usa `config_dir()`, que é `None` no remoto: importar mostra "sem pasta"; exportar abre o diálogo do cliente (cópia pedida pelo usuário). | Mantido: os presets de atalho ficam nas preferências do servidor; pasta local só existe sem servidor. |

### Importar, exportar, baixar
- Upload (já existia, ganhou propósitos): `audio` (recurso), `midi`, `field`, `tuning`. Progresso e cancelar na lista de atividade
  (`OperationInfo` com `label remote.upload`), carregamento visível após 200 ms em `Target::Scan(Library)`.
- Download novo: `download_begin {id, download, file, offset}` → `download_info {size, hash}` + quadros binários `KIND_DOWNLOAD`
  (id, offset, bytes) + `download_error`. Retomável (`<destino>.lmpart` guarda o que veio; um `.lmpart` de outro arquivo é
  detectado pelo hash e recomeça uma vez), conferido pelo BLAKE3 do arquivo inteiro, escrito por uma thread do cliente e
  lido/enviado por uma thread do servidor (a sessão nunca espera). O servidor segura o início enquanto houver operação do
  núcleo em andamento que existia no pedido (um render ainda gravando), exceto varreduras da biblioteca.

### Biblioteca, projetos, dispositivos
- Biblioteca (`browse`, `search`, prévia): já passava pela porta; a prévia toca **no servidor** (depende do desenho do áudio por
  rede, de outro agente). Listagem de áudio agora traz `seconds` (cabeçalho do arquivo, em thread de trabalho, com cache).
- Projetos: o servidor só aceita nomes/pastas dentro da pasta de projetos. Abrir/salvar como/novo usam a pasta do servidor.
  Autosave e journal já são do servidor.
- Dispositivos de áudio e MIDI: `devices()` e as preferências mostram e mudam os do **servidor**.
- **MIDI de controladores no cliente**: *não implementado*. Desenho: mensagem `midi_in {port, bytes, t}` do cliente com carimbo de
  tempo do relógio do cliente, convertida pelo servidor (offset do relógio medido no `ping`) e injetada no mesmo caminho do
  MIDI do servidor; exige um backend MIDI no cliente (ALSA seq) e um método novo no `CorePort`. Fica para a próxima rodada.

### Enlace, reconexão, versão, papéis
- A `RemotePort` agora produz **avisos do próprio enlace** (`remote.link.lost`, `remote.link.back`, `remote.link.failed` com as
  versões do `version_mismatch`), que a interface mostra como qualquer aviso. Downloads e uploads retomam após a reconexão.
- Dois clientes, papéis, versão: já cobertos pelos testes existentes (`remote.rs`).

### Segurança (I-20.6)
- Antes: só `folder` e `file` eram conferidos para todos; para `admin` por token (TCP) qualquer outro `path` passava
  (`tuning.save`, `midi.export`, `browser.reveal`...: escrita/leitura em qualquer lugar do usuário do servidor).
- Agora (`files.rs::action_paths`/`check_params`): cada ação lista os parâmetros-caminho que aceita de um cliente e o que faz com eles
  (`ProjectFolder`: filho direto da pasta de projetos; `Write`: dentro da árvore de projetos; `Read`: árvore, uploads ou raízes da
  biblioteca). Ação fora da tabela **não aceita caminho** de cliente de rede, nem admin; só o socket Unix da própria máquina com
  papel admin pode nomear caminhos de ações não listadas. Links simbólicos que saem das raízes contam como fora.
- `app.shutdown` (admin): o servidor encerra, salva e fecha a sessão.

### O servidor nunca é perturbado por um cliente (exigência do usuário)
| Risco | Antes | Agora |
|-------|-------|-------|
| Fila de eventos única entre todas as conexões; o `pump` esvaziava **tudo** por tick (uploads gravados na thread principal). | Um cliente que inunda segura a thread principal da sessão. | Caixa de entrada **por conexão**, limitada em quadros (256) e em bytes (64 MiB): o leitor para de ler e o socket enche (contrapressão no cliente). O `pump` atende as conexões em rodízio justo e **para ao fim do orçamento** (`ServerConfig::pump_budget`, 4 ms). |
| Fila de saída só limitada em quadros (4096 × até 256 KiB). | Cliente que não lê podia reter GBs. | Limite em **bytes** (64 MiB): passou, a conexão é cortada. Os envios de download esperam espaço (um pouco à frente do escritor). |
| Trabalho do `pump` proporcional ao número de clientes (telemetria, displays, loading por cliente). | 128 clientes × 4096 watches/displays. | Telemetria, displays e loadings calculados **uma vez por tick** para todos; limites de 512 watches e 256 displays; 64 gestos abertos; 4 downloads. |
| Telemetria parada (60 Hz de quadros iguais). | ~80 KB/s ocioso e a interface redesenhava 30 vezes por segundo. | O servidor não manda quadro igual enquanto parado (um por segundo de batimento); o cliente não pede redesenho por telemetria idêntica. |
| Thread de áudio | — | Já não toca o protocolo: telemetria/displays vêm de anéis sem trava lidos no `pump` (lado de rede). Nada novo na thread de áudio. |

Teste: `tests/isolation.rs` — render determinístico da mesma sessão sem cliente e com clientes que travam (não leem), inundam
(ping, ações, quadros lixo, quadros de 8 MiB, reconectando quando cortados) e entram e saem; os arquivos têm de ser **idênticos bit
a bit** e o pior `Server::pump` fica sob 100 ms.

### Vazamentos de memória do protocolo
- `loadings` e `displays` do cliente nunca eram removidos (cada watch custa uma entrada no servidor, com teto de 512: depois do
  teto, `remote.limit.watches`). Agora têm "última leitura"; sem leitura por 20 s (janela fechada, clipe que saiu da tela) são tirados
  dos dois lados.
- Cache de picos em memória sem limite → 48 MiB, FIFO.
- Gestos abertos por cliente sem limite → 64.
- Verificados e sem vazamento: espelho (`history_limit 0`, sem journal), notícias/atividade (substituídas), `forwards` (limpos ao
  fechar a conexão), `requests` (falham na desconexão), interner de chaves da rede (teto de 16 mil).
- Teste `tests/leaks.rs`: 100 clientes entrando/importando/baixando/saindo e 2 minutos simulados de telemetria; tamanhos das
  coleções (`RemotePort::held`) e memória residente do processo (o workspace não tem alocador contador: exigiria `unsafe`).

## 2. Largura de banda

Medido por `crates/lm-remote/tests/bandwidth.rs` (64 faixas, telemetria a 60 Hz pedidos):

| Situação | Antes | Agora |
|----------|-------|-------|
| Projeto parado, placa quieta | ~78 KB/s (um quadro de 1,4 KB a 60 Hz, igual ao anterior) e a interface redesenhava a cada quadro | **1,4 KB/s** (um quadro de batimento por segundo); o cliente não pede redesenho por quadro igual |
| Projeto parado, placa com entradas que se mexem (o simulado do fake) | ~78 KB/s | ~78 KB/s (muda de fato: os níveis de entrada de uma placa viva mudam sempre) |
| Tocando | ~140 KB/s | ~140 KB/s |
| Abrir projeto de 64 faixas, 1 hora | < 2 MB e nenhuma forma de onda ao reabrir (I-20.8, `measure.rs`) | igual |

O `lm-gui-app` pede **30 Hz** (era 60): os medidores são suavizados pela interface, e um cliente de dois núcleos lentos tem quadros
de sobra; isso corta o custo tocando para ~70 KB/s. O protocolo já filtra a telemetria por nós (`nodes`), que a interface poderá usar
para pedir só as faixas visíveis (não feito).

## 3. Arquitetura de partida (o remoto é o padrão)

- `lm-gui-app` por padrão acha ou **inicia** o servidor da máquina (`lm-headless serve --daemon`, processo próprio, sem stdin, grupo de
  processos separado, log em `<dados>/logs/server.log`) e conecta por socket Unix com a `RemotePort`. Fechar ou derrubar a janela deixa
  o servidor tocando; a próxima abertura o encontra (`lm_session::prefs::server_socket()`).
- `--server NOME` escolhe outro servidor da lista do usuário (`servers.json` ao lado das preferências, modo 0600, com tokens);
  `--add-server`, `--servers`, `--stop-server [NOME]` (admin, `app.shutdown`), `--connect` (avulso), `--in-process` (testes e benchmarks).
  A última escolha é lembrada.
- Preferências de dispositivo/bloco/threads do servidor: `lm_session::prefs::device_setup`, usado por ele e pelo modo em processo.

### Compilar: janela e servidor juntos

`cargo build -p lm-gui-app` **não** reconstrói o `lm-headless`, que a janela inicia a partir da pasta do próprio executável. Use
`cargo app` (alias em `.cargo/config.toml`: `build --release -p lm-gui-app -p lm-headless`) ou `cargo app-dev`. Como garantia, os
dois binários carregam um **id de build** (`lm_remote::BUILD`, hash das fontes de `lm-remote`, `lm-port`, `lm-state`, `lm-doc`,
`lm-session` e `lm-base`, calculado em `crates/lm-remote/build.rs`) que vai no `hello` e no `welcome`: um servidor de outro build é
recusado com `remote.version_mismatch` (com `server_build`/`client_build`). Na máquina, a janela então **para** o servidor antigo
(`lm_remote::shutdown_server`, o aperto de mão de ferramenta, que não exige o mesmo build) e inicia o `lm-headless` ao lado dela; se esse
também for recusado, o erro `app.server.stale` diz qual programa está velho. Testes: `lm-headless/tests/daemon.rs`,
`lm-remote/tests/remote.rs`.

## 4. Chamadas de diálogo nativo e o que viraram

Desde o diálogo de arquivos próprio (`screens/filedialog.rs`), todo pedido de arquivo passa por `lm_gui_plugins::filepick::{ask, FileRequest, Pick,
Filter, Picked}`. Com o núcleo no servidor o diálogo é **nosso**, navega o disco do **servidor** (`BrowsePage::Files`, só os "locais": a pasta de
projetos, as pastas de amostras, o conteúdo de fábrica, o áudio do projeto) e responde `Picked::Server(caminhos)`; a segunda fonte "Deste
computador…" (e, ao salvar, "Salvar uma cópia neste computador…") chama o diálogo nativo do cliente e responde `Picked::Client(caminhos)` (arquivo a
subir, ou destino de uma cópia). No núcleo em processo (`--in-process`, testes) o diálogo nativo responde `Picked::Server`.

| Onde | Para que | Agora |
|------|----------|-------|
| `files::choose` / `choose_new` (genéricos) | base | continuam: são o **diálogo do computador do usuário** (a segunda fonte, e tudo no modo em processo) |
| `files::pick` | novo ponto único | núcleo em processo: `choose`/`choose_new` (lembra a última pasta); núcleo remoto: o diálogo próprio |
| `palette.rs` Importar (`ImportFiles`) | MIDI/áudio | `files::import_dialog`: diálogo próprio (filtros áudio/MIDI, vários arquivos); `Server` → `import_server_paths` (nada sobe), `Client` → `import_paths` (upload) |
| `palette.rs` Exportar MIDI, `edit.rs` exportar amostra/clipe/faixa MIDI, `instrument.rs` salvar afinação | destino | `files::export_one`: diálogo próprio para salvar, começa na pasta de exportações do projeto; `Server` → a ação grava ali; "Salvar uma cópia neste computador…" → `export_to` (grava na árvore do servidor e baixa) |
| `project.rs` Abrir "Escolher…" | pasta/zip de projeto | diálogo próprio (`Pick::Open`, os projetos aparecem como itens a abrir) → `project.open` |
| `project.rs` Salvar como "Escolher…" | pasta do projeto | diálogo próprio (`Pick::Save`, só nos locais graváveis) → `project.save_as` |
| `project.rs` Importar / Exportar MIDI por caminho digitado | — | continuam: o caminho é **deste computador** (upload / cópia) |
| `instrument.rs` afinação (.scl/.kbm), onda do LFO | origem | `files::pick` + `files::send_picked`: arquivo do servidor → a ação com `path`; deste computador → `send_file` (upload) |
| `modulator.rs` onda do LFO | origem | idem; saiu o estado `loading_wave` (o upload e a ação são operações na atividade) |
| `lm-gui-plugins/panel.rs` abrir arquivo, duplo clique | origem | `filepick::ask`: servidor → `import_server` / `plugin.load_into_field` com `path`; este computador → `import` / `send_file` (upload). `PortHost::import_server` novo |
| `lm-gui-plugins/panel.rs` soltar arquivos | origem | continua `send_file` (o que se solta é do computador) |
| `settings.rs` pasta de trabalho, SoundFont padrão, pastas que um projeto pode ler | pasta/arquivo do servidor | botão "Escolher…" ao lado de cada campo → diálogo próprio (os campos de texto continuam) |
| `settings/keys.rs` presets de atalho | origem/destino | sem pasta no remoto (aviso); exportar = cópia no cliente (não é arquivo do servidor) |

O diálogo: migalhas, voltar/avançar/subir, locais e pastas recentes (guardadas no documento de interface do servidor, `filedialog.recent`), filtro de
texto, filtro de tipo, ordem por nome (natural)/tamanho/data/tipo, arquivos ocultos, teclado (setas, Enter, Backspace, Alt+setas, Espaço para ouvir,
Ctrl/Cmd+F), prévia de áudio tocada pelo núcleo (`prepare_preview`/`preview_play`: o som do servidor, ou o cartão do cliente quando roteado), estado
"Carregando…" depois de 200 ms. Fica fora de todos os locais? O servidor nem lista: um elo simbólico que sai dos locais não aparece, e uma entrada que ele
nunca listou não é pasta que ele liste. Sobreposição do diálogo (`overlay.rs`): fica acima de qualquer modal, então a tela que pediu o arquivo continua onde estava.

## 5. Medições

Caminho rápido de mesma máquina (memória compartilhada / passagem de arquivo por descritor): **não implementado, medido e dispensado.**
`tests/throughput.rs`, 192 MiB pelo socket Unix da própria máquina (build do teste, máquina carregada):

| Transferência | Taxa | Observação |
|---------------|------|------------|
| Download de render (hash no servidor + envio + escrita + hash no cliente) | ~475 MiB/s | o custo é o BLAKE3 e o disco, não o socket |
| Upload de importação (hash no cliente + envio + hash no servidor + renomear) | ~230 MiB/s | idem; 100 MB sobem em < 0,5 s, com progresso na atividade |
| Telemetria / displays / picos | < 150 KB/s / poucos KB/s / < 2 MB na abertura | irrelevantes para um socket |
| Abertura do servidor da máquina (`lm-headless serve --daemon`) | ~1,8 s no build de teste, carregado | maior que 200 ms: precisa do estado "iniciando" na janela (pendência 3) |

Nenhuma transferência tem o socket como gargalo; passar o caminho do arquivo em vez dos bytes economizaria só o hash (que é a
garantia de integridade e de retomada) e traria a confiança de "mesma máquina" para o protocolo. Se uma medida futura mostrar
o contrário, o desenho é: o servidor oferece, no aperto de mão do socket Unix, um arquivo-token num diretório 0600 que só o
mesmo usuário lê; o cliente o devolve e passa a mandar `path` no lugar de `upload_*` para arquivos legíveis, com as mesmas
mensagens e o mesmo retorno (o caminho remoto continua como reserva).

### Testes do que foi feito

- `lm-remote/tests/transfers.rs` (políticas de caminho, uploads com propósito, importação da biblioteca, download completo,
  retomada, `.lmpart` de outro arquivo, queda de conexão no meio, só a árvore de projetos, telemetria idêntica sem redesenho).
- `lm-remote/tests/isolation.rs`, `leaks.rs`, `bandwidth.rs`, `throughput.rs`; unitários em `server.rs` (contrapressão da caixa de entrada).
- `lm-headless/tests/daemon.rs` (processo real: inicia, reencontra, sobrevive ao cliente que some, `app.shutdown`) e `lm-gui-app/src/server.rs`
  (lista de servidores 0600), `main.rs` (linha de comando).
- `lm-gui/src/tests_remote.rs`: a janela real sobre `RemotePort` contra um servidor em processo com sessão real e pasta de projetos
  temporária: arrastar áudio e MIDI do cliente (upload), pasta de projeto do cliente recusada, exportação escrita no servidor e baixada;
  conferido que o disco do cliente só tem os arquivos que o teste pôs mais a cópia pedida.
- `lm-session/src/port.rs`: duração de áudio nas listagens (`seconds`).

## 6. Pendências

1. ~~Diálogo de arquivos próprio (do servidor)~~ **feito** (seção 4). Testes: `lm-gui/src/tests_remote_files.rs` (navegação, filtros, ordem,
   confinamento, abrir/salvar/pasta, teclado, prévia, "Deste computador…" e cópia por download) e os de `filedialog.rs` (ordem natural, filtros).
   Ver as imagens em `~/Desktop/ui-checks/remote/` (`LM_SHOTS=<pasta> cargo test -p lm-gui remote_shots`).
2. ~~Tela de escolha de servidor e pergunta ao fechar~~ **feito**: `lm-gui/src/servers.rs` (o seletor: lista com estado e latência a cada 3 s —
   `lm_remote::probe_server`, aperto de mão de ferramenta, papel `observe`—, adicionar/editar/remover, conectar = reconectar pelo `Launcher`,
   "Ao fechar a janela: perguntar / parar / deixar rodando"), `launcher.rs` (`restart`, "Escolher outro servidor…" na tela de partida ou de falha),
   `lm-gui-app/src/book.rs` (a lista em `servers.json`, com `onClose`; iniciar, olhar, parar), menu Arquivo > "Servidor…". Pergunta ao fechar:
   `servers::closing` (chamado por `Workspace::finish`): parar o servidor roda numa thread com a tela "Parando o servidor…". Testes:
   `tests_servers.rs`.
3. ~~Estado de carregamento na partida~~ **feito**: `lm_gui::run_launching` abre a janela na hora (`launcher.rs`) mostrando "Iniciando o
   servidor…" / "Conectando…" com os segundos, e troca pelo `Workspace` quando a porta chega; uma falha fica na janela com a mensagem.
   A partida roda numa thread (achar/iniciar o servidor) e a conexão em segundo plano (`RemotePort::start`).
4. ~~MIDI do cliente para o servidor~~ **feito**, pelo protocolo da interface (não pelo `MidiSender` do lm-netaudio). Desenho e porquê em
   `lm-remote/src/midi.rs`: o `MidiSender`/`RemoteMidi` viaja no uplink de áudio de um cliente que é o **cartão** da sessão e carimba o evento com a
   posição do downlink (`heard`), relógio desse cartão; uma janela que só toca um teclado, com o áudio do próprio servidor, não tem essa sessão nem esse
   relógio, só a conexão da interface. Quando o cartão do cliente É roteado, o teclado dele continua pelo `MidiSender` (porta `client` do motor); os dois
   nunca levam o mesmo dispositivo. Mensagens `midi_devices`, `midi_in` (lotes `[dispositivo, b0, b1, b2, t]`) e `midi_sync`, `t` no relógio monotônico do
   cliente; o servidor mapeia para o seu relógio com o **menor** `agora − t` visto (deslocamento + menor atraso), então o evento nunca fica no futuro, a
   ordem e o ritmo do músico se mantêm e a rede atrasada não move a nota gravada. Isolamento do áudio: leitor da conexão → caixa de entrada limitada →
   `Server::pump` na thread da sessão → anel de comandos do motor (`Command::Midi`); a thread de áudio nunca toca a rede, e o cliente que inunda é
   limitado como os outros. No cliente, `lm-gui-app/src/clientmidi.rs` lê os dispositivos da máquina com os serviços do `lm-io` (ALSA seq no Linux,
   CoreMIDI no macOS) e manda tudo; o servidor só toca os que o usuário configurou. Na sessão, `lm-session/src/midi/client.rs`: aparecem em
   `status.midiPorts` (backend `remote`, "<dispositivo> (deste computador)" na tela de MIDI), configuram-se na mesma preferência `midi.ports`
   (`client: "remote"`), tocam o instrumento armado, gravam, participam do aprender MIDI e dos mapeamentos. Testes: `lm-remote/tests/client_midi.rs`
   (ponta a ponta com sessão real) e a lógica do relógio em `lm-remote/src/midi.rs`.
5. Telemetria só dos nós visíveis (`nodes` já existe no protocolo; a interface ainda pede tudo).
6. O teste `tests_app::the_interface_redraws_on_change_and_at_the_pace` (porta em processo, ritmo de redesenho) falha na árvore atual
   (66 vezes por segundo contra 30): é do trabalho de desempenho do cliente (`pace.rs`), não do protocolo.
7. Janelas destacadas (instrumento/efeito fora da janela principal) abrem o diálogo de arquivos na janela principal (o gancho é do programa, o
   overlay é do `Workspace` principal): com a janela destacada à frente, o diálogo aparece atrás dela até o usuário trazer a principal.
