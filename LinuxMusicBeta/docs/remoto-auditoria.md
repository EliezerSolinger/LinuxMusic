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

| Onde | Para que | Agora |
|------|----------|-------|
| `files::choose` / `choose_new` (genéricos) | base | continuam: são o **diálogo do computador do usuário** (origem de upload, destino de cópia) |
| `palette.rs` Importar | MIDI/áudio | sempre o diálogo do cliente → `import_paths` (upload no remoto) |
| `palette.rs` Exportar MIDI | destino | `export_one`: grava na árvore do servidor e baixa a cópia |
| `project.rs` Abrir / Salvar como "Escolher…" | pasta de projeto | só local; no remoto o campo de nome (servidor) |
| `project.rs` Importar / Exportar MIDI por caminho digitado | — | arquivo **deste computador** (upload / cópia) |
| `edit.rs` exportar amostra, clipe MIDI, faixa MIDI | destino | `export_one` |
| `instrument.rs` afinação (.scl/.kbm), onda do LFO | origem | `send_file` |
| `instrument.rs` salvar afinação | destino | `export_one` |
| `modulator.rs` onda do LFO | origem | `send_file` |
| `lm-gui-plugins/panel.rs` abrir arquivo, duplo clique, soltar | origem | `import` (áudio) ou `send_file` (`plugin.load_into_field`) |
| `settings/keys.rs` presets de atalho | origem/destino | sem pasta no remoto (aviso); exportar = cópia no cliente |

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

1. **Diálogo de arquivos próprio (do servidor)**: não feito. A porta já tem tudo o que ele precisa (`browse` por páginas confinadas às raízes,
   política de caminhos, `import_server`, `send_file`, `download`); falta o widget (migalhas, busca, ordenação, filtro, recentes, prévia,
   teclado, fonte "Deste computador…", "Salvar uma cópia neste computador"), que é um desenho novo a ser aprovado. Hoje: o diálogo nativo
   do cliente só serve como origem de upload ou destino de cópia; o servidor é navegado pela Biblioteca e pelos campos de nome.
2. **Tela de escolha de servidor** (menu "Servidor: Este computador / <nome>") e a pergunta ao fechar ("parar o servidor ou deixar
   tocando"): a mecânica existe (`servers.json`, `--server`, `--add-server`, `--servers`, `--stop-server`, `app.shutdown`); a interface não.
3. ~~Estado de carregamento na partida~~ **feito**: `lm_gui::run_launching` abre a janela na hora (`launcher.rs`) mostrando "Iniciando o
   servidor…" / "Conectando…" com os segundos, e troca pelo `Workspace` quando a porta chega; uma falha fica na janela com a mensagem.
   A partida roda numa thread (achar/iniciar o servidor) e a conexão em segundo plano (`RemotePort::start`).
4. MIDI do cliente para o servidor (desenho acima).
5. Telemetria só dos nós visíveis (`nodes` já existe no protocolo; a interface ainda pede tudo).
6. O teste `tests_app::the_interface_redraws_on_change_and_at_the_pace` (porta em processo, ritmo de redesenho) falha na árvore atual
   (66 vezes por segundo contra 30): é do trabalho de desempenho do cliente (`pace.rs`), não do protocolo.
