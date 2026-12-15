# Auditoria da gravação (15/12/2026)

Referência de comportamento: o fluxo de gravação do REAPER. Método: ler o caminho inteiro (lm-io, lm-render, lm-session,
lm-gui), depois dirigir o programa de verdade com testes: sessão real no dispositivo Dummy (entrada com sinal conhecido,
loopback com latência conhecida) e a interface real no harness do GPUI (eventos simulados dentro do processo, nunca na tela).

## Estado antes

O núcleo de gravação já existia e é sólido: anel sem trava até uma thread de disco, arquivos RF64 `f32` à prova de queda
(registro `recording.json` com `fsync`), takes por volta do loop em camadas, punch, pré-roll, contagem, metrônomo,
latência por dispositivo + calibração + ajuste manual, xruns marcados, disco cheio sem perder o já gravado, um desfazer
por gravação. As 55 linhas F-REC de `paridade-1.0.md` estavam "feito". O que faltava estava no fluxo, não no motor.

## Bugs achados (e corrigidos)

1. **Faixa de instrumento armada gravava um arquivo de áudio do microfone** (canal 1 do dispositivo, que ela nunca
   escolheu) e deixava um item de áudio na faixa do sintetizador. Agora só grava MIDI (sem arquivo, sem esperar o
   armamento do dispositivo; Gravar de novo continua dando punch). `session.rs: record()`, `RecordStart.audio`.
2. **O take não tinha nome** (item com `name` vazio). Agora "<faixa>-<n>" (n = ordem na faixa).
3. **Faixa de áudio nova nascia sem entrada**: armar mostrava só um aviso. Agora nasce com a primeira entrada do
   dispositivo que nenhuma outra faixa de áudio usa (como o REAPER), e a última é compartilhada se todas estiverem
   tomadas. Sem entradas no dispositivo: sem entrada, como antes.
4. **Faltavam atalhos**: armar a faixa selecionada (Ctrl/Cmd+Alt+R, como no REAPER), metrônomo (Shift+M) e punch
   (Ctrl/Cmd+Shift+P). Gravar continua R. Os três estão no registro de ações, no teclado e em pt-BR.
5. **Botões do cabeçalho da faixa sem dica**: armar, monitoramento (ícone ◐/◉/○ sem texto, sem dica de que é um ciclo
   auto/ligado/desligado) e o aviso de "sem entrada". Dicas em pt-BR e en.
6. **Takes de um dispositivo que mede a própria latência** (entrada remota, `docs/streaming-audio.md` seção 8) não tinham
   como entrar: a latência era uma constante do plano. Ver "API do dispositivo" abaixo.

Conferido e **correto** (testes novos o travam): a colocação do take pela latência de ida e volta (clique no loopback cai
a 8 amostras do lugar, com latência reportada de 600 e 1400 quadros e com ajuste manual de 480); o ajuste manual; a
contagem não entra no take; o punch faz um item só da região (menos a latência); dez gravações seguidas em dez faixas
(arquivos válidos, nenhum `pump` acima de 100 ms, um desfazer tira só a última); mute/solo durante a gravação não mexem no
take nem o param; salvar e reabrir devolve o item e o arquivo; gravar sem nada armado usa a faixa selecionada e não
deixa o armado ligado.

## Segunda rodada (imagens, memória, padrões)

Imagens da arrumação (renderização fora da tela, `tests_record.rs::shots`, `LM_SHOTS=<pasta>`; saída em
`~/Desktop/ui-checks/recording/`) mostraram o que os testes lógicos não pegavam:

7. **Todo take gravado aparecia como uma caixa vazia, sem onda** (nem ao parar, nem depois). O motor toca a camada mais
   nova quando `comp` está vazio, mas a interface só desenhava a onda de segmentos de `comp`. Agora `model.rs` mostra o
   que o motor toca (um segmento com a camada mais nova), o que também marca a camada em uso na pista de takes.
8. **O cache de ondas tratava "carregando" como falha definitiva** (`port.peaks.loading`): um take recém-gravado ficava
   sem onda para sempre. Agora é tentativa no próximo quadro (`tiles.rs`).
9. **Aviso cru `session.transport.locate_refused` ao parar a gravação**: o `stop` mandava o cursor voltar antes de a
   gravação acabar e o motor recusava. Agora o motor encerra a gravação no próprio Stop (`renderer.rs`) e o aviso tem
   texto em pt-BR.
10. **Pré-roll de 1 compasso ligado em todo projeto novo** (o REAPER nasce desligado): o padrão agora é 0. Os chips de
    pré-roll e contagem andam 0, 1, 2, 4 compassos.
11. **Memória**: `take_finalized` decodificava o arquivo inteiro do take na thread principal (travava a interface e, num
    take de vários minutos, guardava centenas de MB por take por 5 minutos). Agora o carregamento é do trabalhador do
    repositório de recursos, e take acima de 30 s fica no disco (streaming), como as importações. Teste:
    `a_long_take_stays_on_the_disk_and_a_short_one_is_loaded_by_the_worker`. Teste de longa duração
    (`memory_stays_bounded_over_many_recordings`, 16 gravações com loop e desfazer) passa; os demais buffers (ondas
    ao vivo, filas do disco, histórico) são liberados no fim de cada gravação, conferido por leitura e pelo teste.
12. Medidor de entrada também com a faixa só monitorada (sem armar).

O que as imagens confirmam como claro: o botão de armar é vermelho e o medidor de entrada se mexe parado; a gravação
mostra o item vermelho crescendo com a onda e o cursor vermelho ("GRAVANDO" no visor); o punch aparece como faixa
vermelha na régua e sombra nas faixas, o loop em verde. **Pouco claro, ainda não mexi:** a régua pinta punch (vermelho) e
loop (verde) na mesma tira, e a legenda não diz qual é qual; a faixa armada só se distingue pelo botão (nenhuma moldura
ou tom na linha); a entrada escolhida (canal 1, 2...) não aparece no cabeçalho; sem cenário de take ativo na pista de
takes fotografado.

## Decisão que não segui, e por quê

**Nome do arquivo `recordings/<faixa>-<take>.wav`**: o armazenamento do projeto é endereçado por conteúdo
(`audio/<hash blake3>.<ext>`, a chave do recurso é o nome do arquivo; importações, cópia, "lixo" e dedupe dependem disso).
Mudar só para gravações quebraria a regra. O nome legível está no **item** ("<faixa>-<n>"); a Biblioteca "Do projeto"
deve mostrar o nome do item/recurso, não o do arquivo. Se o usuário quiser nomes de arquivo legíveis, é uma decisão de
arquitetura (um índice nome-do-recurso no projeto), não um ajuste da gravação.

## API do dispositivo com latência variável e bloco danificado

`lm_io::BlockQuality { lag_frames: Option<i64>, damaged: bool }`, passado por `RecordSender::block_quality` antes de cada
`capture` (tempo real, sem alocação). `damaged` marca o bloco como uma lacuna do take (`TakeGap`, o mesmo marcador do xrun,
mas os quadros ficam no arquivo, só marcados). O lag medido passa por uma mediana das últimas 128 blocos e só se move
quando difere do em uso por mais que o passo (`set_lag_step`, o tamanho do pacote; padrão 64): o take continua contínuo na
amostra. Cada valor assentado vira `TakeLag { file_frame, lag }` no take e no registro à prova de queda
(`RecordLine::Lag`). `Take::shift()` = latência + PDC + o lag dos primeiros quadros tocados; a sessão coloca o item por
ele. Mudanças posteriores do lag ficam registradas em `Take::lags` (o deslize por trecho é trabalho da edição).

**Por entrada (16/12).** A qualidade do bloco é de quem a mede: `RecordPlan::remote_from` diz onde começam os canais de uma
placa remota no motor; só as entradas que leem esses canais recebem o lag e as marcas de dano (`Marker::Lag/Damaged` levam
a entrada, o disco guarda por entrada), e elas são colocadas só pelo lag medido (`RecordPlan::latency_of` = 0: o lag é a
figura inteira, a latência da placa principal não se soma). Uma faixa da placa principal e uma da placa do cliente podem
gravar na mesma gravação. Testes: `lm-io/tests/record.rs::the_remote_devices_quality_belongs_only_to_its_inputs`.

## Placa do cliente como dispositivo de entrada (16/12)

Modelo: o motor tem **dispositivos de entrada** com id: `main` (a placa em que o programa roda: relógio e mestre) e `client`
(a placa do cliente, `lm-netaudio`). `track.input.device` é esse id (esquema `track.input` v2: o `in` antigo virou
`main`); os canais são numerados de 1 dentro do dispositivo. Os canais do cliente vêm depois dos da placa principal na lista
de entradas do motor (`Compiler`: `Environment::client_input_base`; sessão: `Session::client_base`).

- `lm_io::RemoteInputs` (trait) + `SharedRemote` (alça que sobrevive à troca de dispositivo, lida com `try_lock` no áudio:
  bloco que não pode ser lido é silêncio marcado danificado). `lm_netaudio::ClientDevice` a implementa (`card.rs`):
  `begin_block` dá `lag_frames` (ou `lag_smooth`) e `damaged`; sem cliente conectado: silêncio danificado. O `Driver` do
  `lm-io` junta as entradas, chama `begin_block`/`end_block` (a mixagem completa vai ao cliente) e passa a qualidade ao
  gravador. A placa principal continua sendo o relógio; o cliente nunca a perturba (`lm-netaudio/tests/isolation.rs`).
- Ligar: `SessionConfig::client_card` ou as preferências `netaudio.client` (`enabled`, `bind`, `token`, `inputs`,
  `outputs`, `jitterMs`); Configurações > Áudio mostra as placas (entradas, saídas, estado) e o botão "Oferecer a placa do
  cliente" (vale ao reiniciar). A telemetria traz `input_devices` (também no fio do `lm-remote`).
- Gravar: faixa no `client` sem cliente conectado é recusada com aviso (`session.record.client_not_connected`); com cliente,
  o take é colocado pelo lag da placa e os trechos perdidos/ocultados saem em `gaps` do take.
- MIDI do cliente: porta `client` (alias), papel instrumento; a mensagem toca no bloco seguinte e é gravada
  `back` quadros antes do bloco, onde o músico ouviu (`Renderer::inject_midi`, `RemoteInputs::pop_midi`).
- Testes de ponta a ponta (`lm-session/tests/client_record.rs`, hub e cliente reais no loopback, cabo da saída à entrada
  do cliente): o clique do metrônomo vai ao cliente, volta, e o primeiro clique do take cai na batida (dentro do tick de
  25 quadros); um cliente que para de responder marca ~0,6 s do take como danificado enquanto a placa principal segue o
  relógio; a nota que o cliente toca ao ouvir cada clique é gravada a menos de 1 ms das batidas.
  Os cliques seguintes oscilam até ~8 ms com o jitter da rede do próprio teste (o cliente é pausado por `sleep`): o take
  é contínuo na amostra e as mudanças do lag ficam em `Take::lags`.

## Perspectiva do usuário (cenário completo, dentro do processo)

`crates/lm-gui/src/tests_record.rs`: o programa real (documento e motor reais, entrada do Dummy com ruído). Passos e o que
se vê: faixa de áudio nova (já tem entrada) -> armar (botão arma; o medidor de entrada se mexe sem tocar) -> contagem de 1
compasso (palavra "Contagem" no transporte, depois gravando) -> a onda cresce ao vivo (telemetria `recording`) -> parar ->
o item aparece com nome da faixa, em 0 (a contagem não entra) -> desfazer remove, refazer devolve -> arrastar o item o
move, na batida, e desfazer o põe exatamente de volta -> `S` divide no cursor -> salvar, reabrir, projeto idêntico.

(As imagens da janela vieram depois, na segunda rodada: renderização fora da tela, `tests_record.rs::shots`.)

## Lista de pequenos detalhes (corrigidos [x] ou pendentes [ ])

- [x] Item gravado sem nome.
- [x] Faixa nova sem entrada; armar não dizia o porquê (agora tem entrada e dica no aviso).
- [x] Botão de monitoramento sem texto nem dica; ciclo auto -> ligado -> desligado sem explicação.
- [x] Botão de armar sem dica do estado.
- [x] Sem atalho para armar a faixa selecionada, nem metrônomo, nem punch.
- [x] Faixa de instrumento armada: arquivo de áudio indevido.
- [x] A faixa de áudio tem menu no botão de armar (botão direito): modos de gravação, monitoramento, entrada e saída.
- [x] O medidor de entrada aparece também com a monitoração ligada (já era assim em `composition.rs`: armada ou `monitor`
      "on").
- [x] Gravar rola a página quando o cursor sai da janela, mesmo com o rolar automático desligado
      (`the_page_turns_while_recording`).
- [x] Contagem e pré-roll com qualquer número (0 a 64 compassos; o pré-roll também em segundos), por um popover do chip.
- [x] O item recém-gravado é selecionado ao parar.
- [ ] Os nomes de arquivo continuam hash (decisão acima: é arquitetura, não ajuste da gravação).
- [x] Imagens da arrumação em passos-chave (`tests_record.rs::shots`, `LM_SHOTS=<pasta>`).
- [x] Cenário de sobreposição completo na interface (punch com pré-roll, takes, explodir/cortar, nudge, fades, slip,
      dez sobreposições).


## Estado final (15/12, rodadas 3 a 5)

Feito, com teste:
- Take ativo no item ("Violao-1 · take 2/3") com botões ‹ › que trocam o take; o take novo fica selecionado ao parar.
- Faixa armada evidente (cabeçalho avermelhado, raia tingida, mais forte gravando); entrada no cabeçalho ("Ent. 1", "Ent. 1-2",
  "Sem entrada"), clicável; menu do botão de armar nas faixas de áudio (abre o menu E/S).
- Régua: duas faixas rotuladas (LOOP verde, PUNCH vermelho) na própria tira, abaixo dos números dos compassos, abreviadas
  quando estreitas; nas raias só um tom leve do loop e as duas bordas do punch.
- Cortar para o take ativo e separar os takes em faixas novas (ações `clip.crop_to_take`, `clip.explode_takes`, no menu do
  item). Nudge de 10 ms e 1 ms (Alt+setas, Shift+Alt+setas). Slip por teclas (Alt+, e Alt+.) e pelo mouse (Alt+arrastar
  dentro de um item de áudio: o som desliza, o item fica, sem grade, um passo de desfazer, cursor de redimensionar).
- Punch com pré-roll no meio de um take, no cenário da interface; dez sobreposições; salvar e reabrir.
- "Do projeto" da Biblioteca mostra o nome legível do take (`<chave>.name`); sidecars não aparecem.
- Memória: take longo fica no disco; carregamento fora da thread principal; teste de longa duração.

## Rodada 6 (16/12): o que faltava

- **Pré-roll e contagem livres.** `transport.preRoll.bars` 0 a 64 e `transport.preRoll.seconds` (opcional, 0 a 60);
  `transport.metronome.countIn` 0 a 64. O motor volta primeiro os compassos (pelo mapa de andamento) e depois os segundos,
  nunca antes de 0; vale com punch (o take só dentro do punch) e com loop. Clique simples no chip: 0, 1, 2, 4; botão
  direito: popover com campos de compassos (e segundos no pré-roll), Enter ou OK aplica os dois num passo de desfazer,
  fora do intervalo não aplica, clique fora fecha. Esquemas `transport` v2, `transport.preroll` v2 e `project` v9 (o
  padrão do pré-roll já era 0 sem aumento de versão: `defaults.json` abençoado). Testes: `lm-render/tests/record_flow.rs`
  (5 novos), `lm-session/tests/record_workflow.rs::a_free_pre_roll_and_count_in...`, GUI
  `the_pre_roll_and_the_count_in_take_free_values`. Imagens `10` a `12`.
- **Entrada com dispositivo no cabeçalho.** "Placa · Ent. 1-2", "Placa do cliente · Ent. 1", ou as portas MIDI e o canal
  de uma faixa de instrumento ("Todas as portas · Omni"); o nome do dispositivo é cortado com reticências quando longo e a
  dica tem tudo ("Entrada: <dispositivo>, <canais>"). Clicar abre o menu E/S, que agora tem uma seção por placa (a do
  cliente aparece "(desconectada)" sem cliente). Teste `the_header_names_the_input_device_and_the_menu_lists_both_cards`;
  imagens `14` e `15`.
- **Menu do botão de armar da faixa de áudio** (botão direito), com modos próprios como o REAPER: gravar entrada, entrada
  com efeitos, saída estéreo, saída mono, desligado (só monitorar); monitoração automática/sempre/desligada; "Entrada e
  saída…". Persistido por faixa (`track.recordMode`, esquema `track` v7; `recordWet` virou `input-fx`). O motor honra cada
  modo: a faixa grava **a própria cadeia**, nunca a soma de outras faixas no mesmo canal: a entrada como o dispositivo dá
  (`input`), a entrada monitorada (`input-fx`), a saída da faixa estéreo (`output`) ou mixada em mono pela média dos lados
  (`output-mono`); quando a faixa é a única que alimenta um canal da mesa (não o master), o sinal é o do canal, depois das
  inserções (e do fader, na saída). `off`: armada para ouvir e medir, nada é escrito. Testes:
  `each_record_mode_captures_its_own_signal` (nível de cada modo) e
  `tracks_on_the_master_each_record_only_themselves` (quatro faixas no master, cada take só o seu sinal);
  GUI `the_audio_arm_menu_chooses_the_record_mode_and_the_monitoring`. Imagem `13`.
  Não feito: "gravar com punch automático no intervalo": o punch é uma faixa do projeto, não da faixa; por faixa pediria
  porteiro por entrada no gravador.
- **Placa do cliente**: ver "Placa do cliente como dispositivo de entrada" acima. Configurações > Áudio lista as placas.
- Pequenos: a página vira quando se grava (`the_page_turns_while_recording`); o teste de isolamento do `lm-netaudio`
  conta só as threads da própria biblioteca (`lm_netaudio::threads::running`) e os dois testes do arquivo rodam um por vez.
- `lm-doc`: o limite genérico de texto de 64 KiB escondia a regra própria das notas do projeto
  (`doc.notes.too_long`); as notas agora respondem pela regra própria.

O que resta:
- Revisão visual com olhos humanos das imagens em `~/Desktop/ui-checks/recording/` (o cursor do slip não aparece em imagem;
  o nome do dispositivo é cortado nos cabeçalhos estreitos).
- Ligar e desligar a placa do cliente em tempo de execução (hoje: ao abrir a sessão ou ao reiniciar; o hub nasce na
  taxa do projeto) e o endereço/token na interface (as preferências `netaudio.client` já existem).
- Desconexão do cliente no meio de um take: o take segue com silêncio marcado como danificado (a spec do U11 diz que
  o take acaba); a decisão de terminar o take do cliente ao desconectar fica para o uso real.
- Um cliente que mede o próprio lag: só o lag dos primeiros quadros coloca o take; as mudanças ficam em `Take::lags` (o
  deslize por trecho é trabalho de edição).
