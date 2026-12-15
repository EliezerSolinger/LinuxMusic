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
(`RecordLine::Lag`). `Take::shift()` = latência do plano + PDC + o lag dos primeiros quadros tocados; a sessão coloca o
item por ele. Mudanças posteriores do lag ficam registradas em `Take::lags` (o deslize por trecho é trabalho da edição).
Teste com dispositivo falso: `lm-io/tests/record.rs::a_device_reports_its_own_lag_and_damaged_blocks`. Falta (rede, não
meu): o dispositivo remoto chamar `block_quality`; o MIDI com `heard` (o gravador MIDI usa hoje o carimbo do evento).

## Perspectiva do usuário (cenário completo, dentro do processo)

`crates/lm-gui/src/tests_record.rs`: o programa real (documento e motor reais, entrada do Dummy com ruído). Passos e o que
se vê: faixa de áudio nova (já tem entrada) -> armar (botão arma; o medidor de entrada se mexe sem tocar) -> contagem de 1
compasso (palavra "Contagem" no transporte, depois gravando) -> a onda cresce ao vivo (telemetria `recording`) -> parar ->
o item aparece com nome da faixa, em 0 (a contagem não entra) -> desfazer remove, refazer devolve -> arrastar o item o
move, na batida, e desfazer o põe exatamente de volta -> `S` divide no cursor -> salvar, reabrir, projeto idêntico.

**Não consegui verificar no harness, e fica como pendência para olho humano:** imagens da janela (o harness de teste do GPUI
não renderiza para imagem aqui; não usei captura de tela). Portanto não avaliei visualmente: contraste do botão armado,
onde fica o intervalo de punch na régua, qual take é o ativo na pista de takes, tremor do item que cresce, rolagem que
segue o cursor.

## Lista de pequenos detalhes (corrigidos [x] ou pendentes [ ])

- [x] Item gravado sem nome.
- [x] Faixa nova sem entrada; armar não dizia o porquê (agora tem entrada e dica no aviso).
- [x] Botão de monitoramento sem texto nem dica; ciclo auto -> ligado -> desligado sem explicação.
- [x] Botão de armar sem dica do estado.
- [x] Sem atalho para armar a faixa selecionada, nem metrônomo, nem punch.
- [x] Faixa de instrumento armada: arquivo de áudio indevido.
- [ ] A faixa de áudio não tem menu no botão de armar (instrumento tem: modo, quantização). Modo de gravação de áudio
      (normal / punch / sobrepor) é global (transporte); um menu por faixa seria o caminho do REAPER.
- [ ] O medidor de entrada só aparece com a faixa armada; no REAPER também com monitoramento ligado.
- [ ] Gravar não rola a tela para seguir o cursor se ele sai da janela (não verificado no harness).
- [ ] Contagem em compassos (0, 1, 2 no chip): REAPER aceita qualquer número; o ciclo 0/1/2 é curto.
- [ ] Pré-roll em compassos (0, 1, 2), mesma limitação.
- [ ] O item recém-gravado não é selecionado ao parar (REAPER seleciona o take novo).
- [ ] Os nomes de arquivo continuam hash (decisão acima).
- [ ] Imagens da arrumação em passos-chave (precisam de renderização fora da tela, não disponível).
- [ ] Cenário de sobreposição completo na interface (punch com pré-roll no meio de um take, escolher takes por seção,
      explodir/cortar, nudge de milissegundos, fades, deslizar o conteúdo, dez sobreposições pela interface): o núcleo
      está coberto por testes de sessão (punch, loop em camadas, dez sobreposições, mute/solo, latência), mas só o
      cenário do músico acima foi escrito na interface.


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

O que resta:
- Pré-roll e contagem passam por 0, 1, 2, 4 compassos; um campo para outro número ainda não existe.
- A interface não mostra qual é o dispositivo de entrada (só o canal); a escolha do dispositivo está nas configurações.
- Menu de armar das faixas de áudio é o menu E/S (sem modos de gravação próprios para áudio).
- Latência por bloco de um dispositivo remoto: a API existe (`BlockQuality`), falta o dispositivo de rede chamá-la.
- Revisão visual com olhos humanos das imagens em `~/Desktop/ui-checks/recording/` (o cursor do slip não aparece em imagem).
