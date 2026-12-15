# Paridade com o legado para a 1.0

Auditoria de 26/11 do que falta no LinuxMusicBeta para a 1.0, feita só lendo o código (nenhuma compilação, nenhum teste).
Entrada: `funcionalidades-legado.md` (448 ids; 42 são obsoletos e ficam de fora, restam **406**: as de status core, 1.0 e as
"aberto" cuja decisão (P-xx) já foi tomada), `decisoes-autonomas.md` e `implementacao.md`.

**Nota sobre o grau de confiança.** "feito" quer dizer que há código no núcleo e, onde a funcionalidade tem tela, na GUI,
mas **nada disto foi rodado nesta auditoria e muito do código nunca foi rodado por quem o escreveu** (vários agentes
empurraram sem testar; há commits que dizem "written without running its tests"; na pausa de 20/11 havia 19 testes
falhando). Então todo "feito" aqui é **"feito (não testado)"**. O que a auditoria mediu é presença e ligação (código
chamado por alguém), não correção. A leitura foi feita por quatro leitores em paralelo (um por grupo de seções), com
amostragem pelo autor; os trechos "falta" vêm de ler o código, mas pode haver um caso isolado de leitura errada.

Estados: **feito** (núcleo e GUI onde há tela), **parcial** (a coluna "O que falta" diz o quê), **falta** (nada encontrado).
Um campo de preferência sem leitor, uma ação só no `lm-port-fake`, um backend não selecionável ou um painel que não chama
a ação contam como parcial.

## Resumo por seção

| Seção | Área | Itens | feito | parcial | falta |
|---|---|---:|---:|---:|---:|
| F-JAN | Casca do programa, menus e transporte | 32 | 18 | 12 | 2 |
| F-IJN | Janela do instrumento | 20 | 13 | 6 | 1 |
| F-NOT | Editor de notas | 22 | 19 | 3 | 0 |
| F-PAS | Gravação por passos | 1 | 0 | 1 | 0 |
| F-ARR | Arranjo | 14 | 7 | 5 | 2 |
| F-REG | Régua, marcadores e andamentos | 13 | 13 | 0 | 0 |
| F-PAD | Padrões | 2 | 1 | 0 | 1 |
| F-AUT | Curvas de automação | 8 | 6 | 2 | 0 |
| F-TRK | Faixas | 21 | 10 | 8 | 3 |
| F-CLP | Clipes e itens | 32 | 18 | 9 | 5 |
| F-REC | Gravação | 55 | 29 | 25 | 1 |
| F-MIX | Mixer e mesa analógica | 56 | 51 | 4 | 1 |
| F-INS | Instrumentos | 24 | 14 | 9 | 1 |
| F-HOST | Plugins de terceiros (hospedagem) | 3 | 1 | 1 | 1 |
| F-FX | Efeitos e ferramentas | 35 | 20 | 10 | 5 |
| F-CTL | Automação e controladores | 9 | 3 | 3 | 3 |
| F-PRJ | Projeto e arquivos | 23 | 15 | 6 | 2 |
| F-CFG | Configurações | 12 | 2 | 10 | 0 |
| F-BRW | Navegador | 12 | 1 | 10 | 1 |
| F-GER | Outros | 12 | 2 | 10 | 0 |
| **Total** | | **406** | **225** | **150** | **31** |

## Seções

## F-JAN: Casca do programa, menus e transporte

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-JAN-001 | Página Composição | feito |  | lm-gui/src/pages/composition.rs,lm-gui/src/workspace.rs |
| F-JAN-002 | Página Mixagem | feito |  | lm-gui/src/pages/mixing.rs,lm-gui/src/workspace.rs |
| F-JAN-003 | Página Configurações | feito | diálogo modal (Ctrl+,) por decisão, não página; abre sozinho na primeira execução (sem arquivo de preferências) e na página Áudio quando chega um erro do dispositivo de áudio; as mudanças aplicam ao vivo, então sair não faz nada de especial | lm-gui/src/screens/settings.rs,lm-gui/src/workspace.rs,lm-gui/src/lib.rs,lm-gui-app/src/main.rs |
| F-JAN-004 | Dois navegadores | parcial | só um navegador (esquerda); Ctrl+8 mostra e esconde; sem navegador separado de efeitos na Mixagem nem opção esquerda/direita | lm-gui/src/screens/browser.rs,lm-gui/src/screens/mod.rs |
| F-JAN-005 | Recolher uma área | feito | duplo clique no divisor recolhe e desdobra a doca (esquerda, direita, embaixo); abrir uma tela na doca recolhida a desdobra | lm-gui/src/workspace.rs |
| F-JAN-006 | Janelas flutuantes | parcial | páginas e telas não modais destacam para janela do sistema (Ver > Destacar, Destacar/Encaixar todas), fechar encaixa de volta, o destacado vai para o documento da interface; plugins.windowsOnTop faz as janelas de instrumento e efeito flutuarem; falta a política ao fechar uma janela destacada (hoje sempre encaixa de volta, sem perguntar nem fechar de vez) | lm-gui/src/workspace.rs,lm-gui/src/screens/mod.rs |
| F-JAN-007 | Título da janela | feito | título da janela "nome • (somente leitura) - LinuxMusicBeta"; projeto ainda não salvo aparece como "Sem título"; não há "Sessão recuperada": a recuperação é oferecida na tela Abrir (U5) e o projeto recuperado tem o nome do projeto | lm-gui/src/workspace.rs |
| F-JAN-008 | Botão Salvar pisca no autosave | feito | o botão Salvar da barra de abas acende por 1,2 s quando status.autosave.at muda (o primeiro valor visto não conta) | lm-gui/src/workspace.rs |
| F-JAN-009 | Perguntar antes de perder mudanças | feito | Abrir, Abrir recente, soltar um projeto, Novo e Novo a partir de modelo perguntam Salvar/Não salvar/Cancelar (Core::run_guarded, Pending::Run); a sessão recuperada não tem texto próprio (ver F-JAN-007) | lm-gui/src/workspace.rs,lm-gui/src/core.rs,lm-gui/src/screens/project.rs,lm-gui/src/screens/new_project.rs |
| F-JAN-010 | Ao fechar | feito | sair/fechar roda a ação session.closing: para a gravação em curso, leva o journal ao disco e, em "Não salvar", apaga journal e autosave; o autosave obedece backup.autosaveMinutes (0 desliga); sem lixeira (P-13): project.clean_unused | lm-session/src/session.rs,lm-session/src/actions.rs,lm-gui/src/workspace.rs |
| F-JAN-011 | Dicas (tooltips) | feito | interface.tooltips liga e desliga todas as dicas (ui::tooltips lido por tip() e pelas dicas das linhas de Configurações) | lm-gui/src/ui/mod.rs,lm-gui/src/workspace.rs |
| F-JAN-012 | Teclas globais | parcial | Espaço, Shift+Espaço, R, L e Home funcionam; o teclado do computador toca notas na janela de instrumento e no editor de notas; loop em L e não C (configurável) | lm-gui/src/actions.rs,lm-gui/src/workspace.rs |
| F-JAN-013 | Mensagens flutuantes | feito |  | lm-gui/src/workspace.rs,lm-gui/src/screens/notices.rs,lm-session/src/notices.rs |
| F-JAN-020 | Arquivo | parcial | barra de menus (nativa no macOS, na janela no Linux) com Recentes e Novo a partir de modelo como submenus nas duas (na barra nativa são 10 posições fixas, refeitas quando as listas mudam), Salvar como nova versão e Salvar como modelo; falta Exportar faixas no menu (os stems estão na tela Exportar) | lm-gui/src/menus.rs,lm-gui/src/actions.rs,lm-gui/src/workspace.rs |
| F-JAN-021 | Editar | parcial | menu Editar com Desfazer, Refazer e Configurações; Escalas e mapas de teclas fica na aba Afinação da janela do instrumento | lm-gui/src/menus.rs,lm-gui/src/screens/instrument.rs |
| F-JAN-022 | Ver | parcial | menu Ver: páginas Ctrl+1..3, Piano Roll Ctrl+4, Automação Ctrl+5, Passos Ctrl+6, Navegador Ctrl+8, Notas do projeto, Tela cheia F11, Destacar, Destacar e Encaixar todas; falta a rolagem suave (não existe no programa nem como preferência) | lm-gui/src/menus.rs,lm-gui/src/actions.rs |
| F-JAN-023 | Ferramentas | feito |  | lm-gui/src/menus.rs,lm-gui/src/tap.rs,lm-gui/src/pages/transport.rs |
| F-JAN-024 | Ajuda | feito | P-34: manual próprio pt/en em docs/manual, aberto por Ajuda > Manual (aba Manual do Sobre); sem ajuda online | lm-gui/src/screens/manual.rs,lm-gui/src/screens/about.rs,docs/manual |
| F-JAN-025 | Atalhos configuráveis | feito |  | lm-gui/src/actions.rs,lm-gui/src/screens/settings.rs |
| F-JAN-026 | Paleta de comandos | feito |  | lm-gui/src/screens/palette.rs,lm-gui/src/actions.rs |
| F-JAN-040 | Ao início | feito |  | lm-gui/src/pages/transport.rs,lm-gui/src/actions.rs |
| F-JAN-041 | Parar, Tocar/Pausar | feito |  | lm-gui/src/pages/transport.rs,lm-gui/src/actions.rs |
| F-JAN-042 | Gravar | feito |  | lm-gui/src/pages/transport.rs,lm-session/src/core_actions.rs |
| F-JAN-043 | Loop | feito |  | lm-gui/src/pages/transport.rs,lm-gui/src/actions.rs |
| F-JAN-044 | Relógio de posição e relógio de tempo | feito |  | lm-gui/src/pages/transport.rs,lm-gui/src/view.rs |
| F-JAN-045 | Estado em palavra | feito |  | lm-gui/src/pages/transport.rs |
| F-JAN-046 | Andamento | feito | arrastar, roda (Shift+roda de 10 em 10), botão Tap, duplo clique digita o andamento (Enter aplica) e clique direito abre Digitar/Tap | lm-gui/src/pages/transport.rs,lm-gui/src/tap.rs |
| F-JAN-047 | Fórmula de compasso | feito | editor de numerador e denominador no transporte (altera o primeiro ponto do mapa) | lm-gui/src/pages/transport.rs |
| F-JAN-048 | Metrônomo, pré-roll, contagem | feito |  | lm-gui/src/pages/transport.rs,lm-compile/src/core.rs |
| F-JAN-049 | Mudo do master | feito | botão Master no transporte e ação transport.master_mute | lm-gui/src/pages/transport.rs |
| F-JAN-050 | Medidores CPU e OUT | feito | CPU (carga do renderizador, telemetria load) e OUT (pico do master), vermelho acima de 95 % | lm-gui/src/pages/transport.rs,lm-port/src/lib.rs,lm-session/src/session.rs |
| F-JAN-051 | Volume e transposição geral do projeto | feito | aberto: P-37 respondida (transposição geral no transporte; volume global é o do master); o botão Transpose existe e o compilador usa transport.transpose | lm-gui/src/pages/transport.rs,lm-compile/src/core.rs |

## F-IJN: Janela do instrumento

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-IJN-001 | Cabeçalho | feito |  | lm-gui/src/screens/instrument.rs |
| F-IJN-002 | VOL, PAN, PITCH, RANGE, CHAN | feito |  | lm-plugin/src/instrument/schema.rs,lm-gui/src/screens/instrument.rs |
| F-IJN-003 | Salvar preset da faixa | feito |  | lm-session/src/core_actions.rs,lm-gui/src/screens/instrument.rs |
| F-IJN-004 | Soltar na janela | parcial | solta preset do mesmo plugin e arquivo de som (abre no Sampler); instrumento não se solta (a janela troca pelo explicador);
| F-IJN-005 | A janela lembra a aba, o tamanho e a posição; o teclado do c | feito | a aba é lembrada no documento da interface (instrument.tab); a janela solta lembra posição e tamanho (windows.<chave>); o encaixe lateral guarda o tamanho em docks | lm-gui/src/screens/instrument.rs |
| F-IJN-006 | Aba do plugin | feito |  | lm-gui/src/screens/instrument.rs,lm-gui-plugins/src/panel.rs |
| F-IJN-010 | Envelopes e LFOs | feito | forma do usuário do LFO por arquivo; o gráfico do envelope tem a escala Dinâmica, Absoluta (eixo fixo) e Relativa (altura inteira) | lm-plugin/src/instrument/shaping.rs,lm-gui/src/screens/instrument.rs,lm-dsp/src/envelope.rs |
| F-IJN-011 | Filtro | feito | por ora no módulo shaping.rs, que vira efeito de áudio no próximo passo | lm-plugin/src/instrument/shaping.rs,lm-gui/src/screens/instrument.rs |
| F-IJN-012 | Aviso de instrumento que não aceita | feito |  | lm-gui/src/screens/instrument.rs |
| F-IJN-013 | Empilhar acordes | feito | agora é o efeito de nota Acordes (26/11, item 2); migração dos projetos antigos em lm-doc/migrate.rs | lm-plugins-noteeffects/src/chords.rs,lm-gui/src/screens/instrument/note_effects.rs |
| F-IJN-014 | Mono, legato e glide | feito | ficam no instrumento (são da voz) | lm-plugin/src/instrument/notes.rs,lm-gui/src/screens/instrument.rs |
| F-IJN-015 | Arpejo | feito | agora é o efeito de nota Arpejador (livre, ordenado, sincronizado, tempo com sync, gate); o sustain segura o arpejo | lm-plugins-noteeffects/src/arpeggiator.rs,lm-gui/src/screens/instrument/note_effects.rs |
| F-IJN-016 | Tabela de acordes e escalas | feito |  | lm-plugins-noteeffects/src/table.rs,lm-gui/src/screens/piano_roll.rs |
| F-IJN-017 | MIDI | feito | a velocidade base escala a velocidade das notas ao vivo (compile/keys.rs: velocity_scale) | lm-gui/src/screens/instrument.rs,lm-session/src/midi/mod.rs,lm-compile/src/core.rs |
| F-IJN-018 | Transposição geral | feito | aberto: P-37 respondida; a faixa tem o seletor de seguir a transposição geral e o compilador a aplica | lm-gui/src/screens/instrument.rs,lm-compile/src/core.rs |
| F-IJN-019 | Microafinador | feito |  | lm-doc/src/tuning.rs,lm-compile/src/keys.rs,lm-gui/src/screens/instrument.rs |
| F-IJN-020 | Editor de escalas e mapas | feito | tuning.set_scale/set_keymap/clear/save na sessão real e na aba (Salvar .scl, Salvar .kbm) | lm-gui/src/screens/instrument.rs,lm-doc/src/tuning.rs,lm-port-fake/src/lib.rs |
| F-IJN-021 | Teclado na janela | feito | o teclado da janela toca, com marcadores de nota base (verde) e de primeira e última tecla (azul) | lm-gui/src/screens/instrument.rs |
| F-IJN-022 | Teclado do computador como piano | feito | o teclado do computador toca o instrumento na janela (foco na própria janela) e no editor de notas, no layout do legado (Z = Dó, duas fileiras); solta ao soltar a tecla, perder o foco e fechar | lm-gui/src/screens/piano_roll.rs |
| F-IJN-025 | Rack de CC MIDI | feito |  | lm-gui/src/screens/instrument.rs,lm-compile/src/core.rs,lm-doc/src/edit.rs |

## F-NOT: Editor de notas

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-NOT-001 | Desenhar notas | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-002 | Apagar notas | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-003 | Selecionar | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-004 | Curva de pitch bend por nota | feito | aberto: respondido em P-24 (curva de afinação como campo bend da nota, ferramenta Pitch); o Shift+clique que abre a curva no editor de automação não existe, já que a curva não é automação | lm-gui/src/screens/piano_roll.rs,lm-doc/src/schemas.rs,lm-compile/src/items.rs |
| F-NOT-005 | Faca | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-006 | Strum | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-007 | Mover notas | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-008 | Redimensionar notas | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-009 | Teclado | feito |  | lm-gui/src/screens/piano_roll.rs,lm-gui/src/actions.rs |
| F-NOT-010 | Velocidade e pan das notas | feito |  | lm-gui/src/screens/piano_roll.rs,lm-doc/src/schemas.rs |
| F-NOT-011 | Ferramentas de notas | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-012 | Quantização e tamanho de nota | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-013 | Zoom e rolagem | feito |  | lm-gui/src/screens/piano_roll_bars.rs |
| F-NOT-014 | Tom, escala e acorde | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-015 | Teclado do piano | parcial | teclas tocam no instrumento, glissando, velocidade pela posição, nomes opcionais de todas as notas (menu do zoom vertical); falta mostrar as teclas do microafinador: o desvio por tecla está só na tabela compilada, que a tela não recebe | lm-gui/src/screens/piano_roll.rs |
| F-NOT-016 | Notas fantasmas | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-017 | Tocar o clipe | feito | Espaço chama item.audition: o núcleo toca só o item, no laço do item, com o cursor vindo da telemetria; fora do núcleo o cursor local | lm-gui/src/screens/piano_roll.rs |
| F-NOT-018 | Gravar no editor de notas | parcial | o núcleo tem notes.record_into (gravar no item aberto), mas o piano roll não o chama nem usa o teclado MIDI: grava só as teclas do computador por conta própria; sem quantizar automático | lm-session/src/midi/step.rs,lm-session/src/midi/record.rs,lm-gui/src/screens/piano_roll.rs |
| F-NOT-019 | Copiar, cortar, colar | feito |  | lm-gui/src/screens/piano_roll/clip_text.rs |
| F-NOT-021 | Selecionar por região da régua | feito |  | lm-gui/src/screens/piano_roll.rs |
| F-NOT-022 | Abrir o editor sem clipe | feito |  | lm-gui/src/screens/piano_roll/first_clip.rs |
| F-NOT-023 | Teclado do computador como piano | feito | as teclas do computador tocam o instrumento da faixa do clipe em qualquer modo, e gravam ao vivo ou em passo pelo núcleo | lm-gui/src/screens/piano_roll.rs |

## F-PAS: Gravação por passos

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-PAS-001 | Gravar um passo de cada vez | feito | a tela usa o gravar passo do núcleo: notes.step_record ao ligar (e ao mudar o passo ou clicar na régua), notes.step_keys com o acorde ao soltar a última tecla, notes.step_rest (→), notes.step_back (← e Delete), notes.step_length (Shift+←/→), notes.step_stop ao desligar e fechar; o cursor vem do stepRecord do documento da interface | lm-session/src/midi/step.rs,lm-session/src/midi/actions.rs,lm-gui/src/screens/piano_roll.rs |

## F-ARR: Arranjo

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-ARR-001 | Ferramentas | feito |  | lm-gui/src/pages/composition/edit.rs |
| F-ARR-002 | Inserir e remover compasso | feito |  | lm-session/src/arrange.rs,lm-gui/src/actions.rs |
| F-ARR-003 | Cursor por compasso | feito |  | lm-gui/src/pages/composition/edit.rs,lm-gui/src/actions.rs |
| F-ARR-004 | Apagar e selecionar | feito |  | lm-gui/src/pages/composition/edit.rs,lm-gui/src/actions.rs |
| F-ARR-005 | Dividir no cursor | feito |  | lm-session/src/arrange.rs,lm-gui/src/pages/composition/edit.rs |
| F-ARR-006 | Copiar, cortar, colar, duplicar | feito |  | lm-session/src/arrange.rs,lm-gui/src/pages/composition/edit.rs |
| F-ARR-007 | Roda estilo REAPER | feito | Ctrl+0 (arrange.zoom_reset) volta o zoom padrão | lm-gui/src/pages/composition.rs,lm-gui/src/view.rs |
| F-ARR-008 | Zoom | feito | o zoom é lembrado no documento da interface; limites de 4 a 400 px por compasso | lm-gui/src/view.rs,lm-gui/src/pages/composition.rs |
| F-ARR-009 | Grade | feito | grade proporcional que acompanha o zoom | lm-gui/src/pages/composition/edit.rs |
| F-ARR-010 | Criar faixas | feito | botões de faixa de instrumento, de áudio e de pasta (a faixa de automação vive no dono do parâmetro) | lm-gui/src/pages/composition.rs |
| F-ARR-011 | Soltar arquivos no arranjo | feito | arquivos do sistema e linhas do navegador soltos no arranjo; o limite áudio longo/curto do legado não existe: áudio é sempre item de áudio, e um instrumento Sampler se solta na faixa de instrumento | lm-gui/src/screens/files.rs,lm-gui/src/pages/composition.rs |
| F-ARR-012 | Faixa selecionada | feito |  | lm-gui/src/pages/composition.rs |
| F-ARR-013 | Depois de abrir um projeto | feito |  |  |
| F-ARR-014 | Grade de fundo | feito |  | lm-gui/src/pages/composition.rs |

## F-REG: Régua, marcadores e andamentos

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-REG-002 | Linha do tempo própria por editor | feito | aberto: respondido em P-26 (piano roll com cursor e loop próprios do item, ItemPlay); o transporte do arranjo continua único e o editor de passos/automação só tem cursor local | lm-gui/src/screens/piano_roll.rs,lm-gui/src/screens/automation.rs |
| F-REG-003 | Rolagem automática | feito |  | lm-gui/src/pages/composition.rs |
| F-REG-004 | Ao parar | feito |  | lm-session/src/session.rs |
| F-REG-005 | Mover o cursor | feito |  | lm-gui/src/pages/composition/ruler.rs |
| F-REG-006 | Desenhar o loop na régua | feito |  | lm-gui/src/pages/composition/edit.rs |
| F-REG-007 | Editar o loop com Shift | feito |  | lm-gui/src/pages/composition/edit.rs |
| F-REG-008 | Selecionar uma região pela régua | feito |  | lm-gui/src/pages/composition.rs |
| F-REG-009 | Números dos compassos | feito |  | lm-gui/src/pages/composition.rs |
| F-REG-010 | Cursor | feito |  | lm-gui/src/pages/composition.rs |
| F-REG-011 | Marcadores com nome | feito |  | lm-gui/src/pages/marks.rs |
| F-REG-012 | Regiões | feito |  | lm-gui/src/pages/marks.rs |
| F-REG-013 | Mapa de andamentos | feito |  | lm-gui/src/pages/composition/tempo.rs |
| F-REG-014 | Mudar o andamento no cursor | feito |  | lm-gui/src/pages/composition/tempo.rs,lm-gui/src/actions.rs |

## F-PAD: Padrões

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-PAD-002 | Passos | feito |  | lm-gui/src/screens/steps.rs |
| F-PAD-004 | Amostras na grade do padrão | feito | formato `pads` do Sampler (P-23): 16 pads de amostra (pad0 a pad15, tocam as teclas a partir de padBase, 36), um por linha do editor de passos com os nomes GM; o painel abre um arquivo por pad e uma amostra solta na janela do instrumento vai ao primeiro pad vazio | lm-plugins-sampler/src/lib.rs,lm-plugins-sampler/src/source.rs,lm-gui-plugins/src/panels/sampler.rs,lm-gui/src/screens/instrument.rs |

## F-AUT: Curvas de automação

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-AUT-001 | Desenhar pontos | feito |  | lm-gui/src/screens/automation.rs |
| F-AUT-002 | Apagar pontos | feito |  | lm-gui/src/screens/automation.rs |
| F-AUT-003 | Valor de saída (salto no ponto) | feito | aberto: respondido em P-27 (campo out do ponto, ferramenta Shift+C, botão direito volta a saída) | lm-gui/src/screens/automation.rs,lm-doc/src/schemas.rs |
| F-AUT-005 | Editar o valor | feito |  | lm-gui/src/screens/automation.rs |
| F-AUT-006 | Espelhar | feito |  | lm-gui/src/screens/automation.rs |
| F-AUT-008 | Zoom, grade e rolagem | feito |  | lm-gui/src/screens/automation.rs |
| F-AUT-009 | Fantasmas | parcial | só as notas de um item MIDI; a onda de uma amostra pede o pedido de picos assíncrono dentro do editor (CorePort::peaks) que ainda não foi ligado ao desenho da curva | lm-gui/src/screens/automation.rs |
| F-AUT-011 | Tocar a curva | feito | Espaço toca a música a partir do cursor pelo transporte do núcleo; a pista de automação é da faixa, sem clipe próprio no documento (decisão), então não há item para tocar só e em laço | lm-gui/src/screens/automation.rs |

## F-TRK: Faixas

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-TRK-001 | Propriedades comuns | feito | altura por faixa (arrastar a borda de baixo), cor e nome pelo menu da faixa | lm-doc/src/schemas.rs,lm-gui/src/pages/composition.rs |
| F-TRK-002 | Faixa de instrumento | feito |  | lm-doc/src/schemas.rs,lm-gui/src/screens/instrument.rs |
| F-TRK-004 | Faixa de áudio | feito |  | lm-doc/src/schemas.rs,lm-gui/src/pages/composition.rs |
| F-TRK-007 | Pasta | feito | criar pasta (+ Pasta), recolher, mudo/solo do grupo, entrar/sair e mover a pasta com o conteúdo (track.move) | lm-gui/src/pages/composition/edit.rs,lm-compile/src/core.rs |
| F-TRK-008 | Camadas da faixa | feito |  | lm-gui/src/pages/composition.rs,lm-doc/src/schemas.rs |
| F-TRK-010 | Tamanho da faixa | feito |  | lm-gui/src/pages/composition.rs |
| F-TRK-020 | Número e cor | feito | a coluna do número é a alça de mover (track.move) | lm-gui/src/pages/composition.rs |
| F-TRK-021 | Armar, nome, M, S | feito |  | lm-gui/src/pages/composition.rs |
| F-TRK-022 | Knobs de volume e pan | feito |  | lm-gui/src/pages/composition.rs |
| F-TRK-023 | Botão FX | feito | aberto: respondido em P-28 (o FX abre os inserts do canal da saída principal, open_fx) | lm-gui/src/pages/composition.rs |
| F-TRK-024 | Botão I/O | feito |  | lm-gui/src/pages/composition/edit.rs |
| F-TRK-025 | Terceira linha (faixa alta) | feito |  | lm-gui/src/pages/composition/edit.rs |
| F-TRK-026 | Medidor do canal na borda | feito |  | lm-gui/src/pages/composition.rs |
| F-TRK-027 | Clique no nome | feito | o clique no nome abre a janela do instrumento, o duplo clique renomeia; soltar um preset ou instrumento na faixa carrega no instrumento | lm-gui/src/pages/composition.rs |
| F-TRK-028 | Indicador de atividade | feito | lâmpada no cabeçalho: verde com som na saída, vermelha com efeito do canal silenciado (áudio corrompido); o clique toca o dó central na faixa de instrumento | lm-gui/src/pages/composition.rs |
| F-TRK-029 | Mover e copiar faixas | feito | arrastar pelo número move, com Ctrl copia | lm-gui/src/pages/composition/edit.rs |
| F-TRK-030 | Altura e largura | feito | Shift+clique volta a altura, Ctrl/Shift+Alt+roda mudam, a borda de baixo arrasta; a largura do cabeçalho é fixa de propósito (desenho 02) | lm-gui/src/pages/composition.rs |
| F-TRK-031 | Menu da faixa | feito | clonar, remover, limpar, exportar como MIDI e como áudio, submenu de cor e zerar as cores dos clipes; a gravação de automação é o modo de cada lane | lm-gui/src/pages/composition/edit.rs,lm-session/src/clips.rs |
| F-TRK-032 | Soltar coisas numa faixa | feito | o navegador interno solta amostra, MIDI, preset e instrumento na faixa sob o ponteiro | lm-gui/src/pages/composition.rs,lm-gui/src/screens/browser.rs |
| F-TRK-033 | Clique na linha vazia | feito | duplo clique na linha vazia cria o item (MIDI ou áudio) e o abre | lm-gui/src/pages/composition/edit.rs,lm-gui/src/pages/composition.rs |
| F-TRK-034 | Menu do botão armar (instrumento) | feito | o botão armar abre o menu (botão direito): modo (sobrepor, substituir, camada) e quantizar ao gravar (grade, força, só inícios), gravados em transport.recordMode e recordQuantize | lm-doc/src/schemas.rs,lm-session/src/midi/record.rs,lm-gui/src/pages/composition.rs |

## F-CLP: Clipes e itens

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-CLP-001 | Propriedades | feito | nome e cor se editam pelo menu e no lugar; o tamanho automático é F-CLP-025 | lm-doc/src/schemas.rs,lm-gui/src/pages/composition/edit.rs |
| F-CLP-002 | Mover | feito |  | lm-gui/src/pages/composition/edit.rs |
| F-CLP-003 | Redimensionar e aparar | feito |  | lm-gui/src/pages/composition/edit.rs,lm-session/src/clips.rs |
| F-CLP-004 | Mover para outra faixa | feito | arrastar na vertical leva o clipe para outra faixa (clip.relocate) | lm-gui/src/pages/composition/edit.rs |
| F-CLP-005 | Selecionar e copiar com o mouse | feito | Ctrl+arrasto copia (clip.relocate com copy) | lm-gui/src/pages/composition/edit.rs |
| F-CLP-006 | Mudo e apagar com o mouse | feito |  | lm-gui/src/pages/composition/edit.rs |
| F-CLP-007 | Faca | feito | Shift com a faca corta as notas MIDI do clipe (arrange.split com cutNotes) | lm-gui/src/pages/composition/edit.rs |
| F-CLP-008 | Menu comum | feito | exportar como áudio e MIDI, cor, tamanho automático (ajustar às notas) e "Ouvir o take N" (o item toca só aquela camada, sem comp) | lm-gui/src/pages/composition/edit.rs |
| F-CLP-009 | Aparência | feito |  | lm-gui/src/pages/composition.rs |
| F-CLP-010 | Área de transferência | feito | copiar e cortar escrevem os itens como texto (`linuxmusic-items/1` e um JSON) na área do sistema; colar lê esse texto (arrange.paste com `text`), então cola em outro projeto ou instância | lm-session/src/arrange.rs,lm-gui/src/pages/composition/edit.rs |
| F-CLP-011 | Desfazer | feito |  | lm-gui/src/pages/composition/edit.rs |
| F-CLP-020 | Abrir no editor de notas | feito |  | lm-gui/src/pages/composition/edit.rs |
| F-CLP-021 | Fantasma | feito |  | lm-gui/src/screens/piano_roll.rs,lm-gui/src/screens/automation.rs |
| F-CLP-022 | Limpar notas, juntar, cortar o que sobra | feito | juntar, limpar notas e cortar o que sobra (clip.trim_notes) | lm-session/src/clips.rs,lm-gui/src/pages/composition/edit.rs |
| F-CLP-023 | Transpor | feito |  | lm-session/src/clips.rs,lm-gui/src/pages/composition/edit.rs |
| F-CLP-024 | Nome | feito | renomear no lugar e voltar ao nome padrão | lm-doc/src/schemas.rs |
| F-CLP-025 | Tamanho automático | feito | campo autoLength do item (menu "Tamanho automático"): depois de qualquer mudança das notas (piano roll, passos, colar, gravação) o item termina no compasso inteiro depois da última nota; "Ajustar às notas" continua pontual | lm-doc/src/schemas.rs,lm-session/src/clips.rs,lm-gui/src/pages/composition/edit.rs |
| F-CLP-026 | Desenho | feito |  | lm-gui/src/pages/composition.rs |
| F-CLP-041 | Crossfades com tensão | feito | curvas com tensão: alça no meio de cada fade do item de áudio (arrasto vertical), `curve` no segmento do comp e crossfade automático de itens sobrepostos em potência igual; a tensão do crossfade de um comp só se edita pelo documento | lm-doc/src/schemas.rs,lm-compile/src/items.rs,lm-render/src/renderer.rs,lm-gui/src/pages/composition/edit.rs |
| F-CLP-042 | Inverter a amostra | feito | clip.reverse escreve cada camada ao contrário como recurso novo (operação cancelável, o item mostra carregando) e espelha o comp e os fades; menu "Inverter" | lm-io/src/reverse.rs,lm-session/src/clips.rs,lm-gui/src/pages/composition/edit.rs |
| F-CLP-043 | Exportar a amostra | feito | menu do clipe de áudio "Exportar a amostra" (`clip.export_sample`, F-PRJ-026) |  |
| F-CLP-044 | Memória | feito | aberto: respondido em P-32 (acima de 30 s toca do disco, automático); não há menu manual RAM/disco | lm-io/src/reader.rs,lm-compile/src/core.rs |
| F-CLP-046 | Tempo | feito |  | lm-doc/src/schemas.rs,lm-compile/src/items.rs |
| F-CLP-060 | Propriedades | feito |  | lm-doc/src/schemas.rs,lm-gui/src/pages/composition/edit.rs |
| F-CLP-061 | Alças no item | feito |  | lm-gui/src/pages/composition/edit.rs |
| F-CLP-062 | Crossfade automático | feito | itens sobrepostos se cruzam em potência igual na sobreposição (auto_crossfade, no compilador); um fade mais longo que o da sobreposição fica | lm-compile/src/items.rs,lm-compile/src/core.rs,lm-gui/src/pages/composition.rs |
| F-CLP-063 | Desenho | feito |  | lm-gui/src/pages/composition.rs |
| F-CLP-064 | Menu | feito | aberto: memória decidida em P-32 (automático, sem menu); "Zerar ganho e fades" está no menu do clipe | lm-gui/src/pages/composition/edit.rs,lm-io/src/reader.rs |
| F-CLP-065 | Normalizar | feito | clip.normalize: ganho que leva o pico tocado pelo item a 0 dB (ou ao valor pedido), pelos picos da fonte | lm-session/src/clips.rs,lm-gui/src/pages/composition/edit.rs |
| F-CLP-066 | Curvas de fade ajustáveis | feito | campos fadeInCurve/fadeOutCurve (-1 a 1) e a alça de tensão no meio do fade; "Zerar ganho e fades" zera as curvas | lm-doc/src/schemas.rs,lm-gui/src/pages/composition/edit.rs |
| F-CLP-081 | Gravar a automação | feito |  | lm-session/src/midi/automation.rs,lm-gui/src/screens/automation.rs |
| F-CLP-082 | Abrir, limpar, nome, espelhar | feito |  | lm-gui/src/screens/automation.rs,lm-gui/src/pages/composition.rs |

## F-REC: Gravação

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-REC-001 | Faixa que grava áudio | feito |  | lm-session/src/session.rs,lm-doc/src/schemas.rs |
| F-REC-002 | Escolher a entrada da faixa | feito |  | lm-gui/src/pages/composition/edit.rs,lm-session/src/session.rs |
| F-REC-003 | Uma entrada em várias faixas | feito |  | lm-session/src/session.rs,lm-io/src/record.rs |
| F-REC-004 | Erros ao gravar sem entrada | feito |  | lm-session/src/session.rs |
| F-REC-005 | Armar | feito |  | lm-gui/src/pages/composition.rs,lm-session/src/session.rs |
| F-REC-006 | Gravar sem nada armado | feito |  | lm-gui/src/pages/transport.rs,lm-session/src/session.rs |
| F-REC-007 | Monitoramento por faixa | feito |  | lm-compile/src/core.rs,lm-gui/src/pages/composition.rs |
| F-REC-008 | Gravar seco | feito |  | lm-io/src/record.rs,lm-session/src/session.rs |
| F-REC-009 | Medidor de entrada no cabeçalho | feito |  | lm-gui/src/pages/composition.rs,lm-port/src/lib.rs |
| F-REC-010 | Desligar plugins com latência na faixa armada | feito | chave "Monitoramento de baixa latência" nas configurações de áudio (preferência lowLatencyMonitoring) | lm-compile/src/core.rs,lm-gui/src/screens/settings.rs |
| F-REC-011 | Efeitos de entrada gravados, gravar a saída, entrada com mai | feito | gravar a saída de uma faixa existente (track.resample) e gravar AO VIVO depois dos efeitos: a faixa tem `recordMode` (menu do botão de armar: entrada, entrada com efeitos, saída estéreo, saída mono, desligado) e grava o sinal da própria cadeia (ou do canal, quando ela é a única que o alimenta) por tomadas (taps) do renderizador que o gravador lê ao lado dos canais da placa | lm-compile/src/taps.rs,lm-render/src/renderer.rs,lm-io/src/record.rs,lm-session/src/session.rs,lm-gui/src/pages/composition/edit.rs |
| F-REC-020 | Gravar parado | feito |  | lm-session/src/session.rs,lm-render/src/renderer.rs |
| F-REC-021 | Punch-in e punch-out manuais | feito |  | lm-session/src/session.rs,lm-gui/src/pages/transport.rs |
| F-REC-022 | Auto-punch (por região de tempo) | feito |  | lm-render/src/renderer.rs,lm-session/src/session.rs |
| F-REC-023 | Pré-roll | feito |  | lm-doc/src/schemas.rs,lm-gui/src/pages/transport.rs |
| F-REC-024 | Contagem | feito |  | lm-render/src/renderer.rs,lm-compile/src/core.rs |
| F-REC-025 | Metrônomo | feito |  | lm-compile/src/core.rs,lm-session/src/session.rs |
| F-REC-026 | Estado do transporte em palavra e cor | feito | palavras Contagem, Pré-roll (telemetria pre_roll) e Pausado (parado com o ponto de parada mantido), com cor | lm-gui/src/pages/transport.rs,lm-render/src/renderer.rs |
| F-REC-027 | Um desfazer tira a gravação inteira | feito |  | lm-session/src/session.rs |
| F-REC-028 | Trocar de dispositivo durante a gravação é recusado | feito |  | lm-session/src/core_actions.rs,lm-gui/src/screens/settings.rs |
| F-REC-029 | Gravar MIDI no clipe aberto no editor de notas com a música  | feito | o botão "gravar com a música" do editor de notas aponta a próxima gravação para o clipe (notes.record_into) e solta ao desligar ou parar | lm-session/src/midi/step.rs,lm-gui/src/screens/piano_roll.rs |
| F-REC-040 | Gravar em loop | feito |  | lm-io/src/take.rs,lm-session/src/session.rs |
| F-REC-041 | "Takes em camadas" (padrão) | feito |  | lm-doc/src/schemas.rs,lm-gui/src/pages/composition.rs |
| F-REC-042 | Modo "gravador simples" | feito |  | lm-gui/src/screens/settings.rs |
| F-REC-043 | Ouvir uma camada | feito | botão "Ouvir" no cabeçalho de cada camada: o comp passa a ser só aquela camada no clipe inteiro | lm-gui/src/pages/composition.rs |
| F-REC-046 | Takes presos ao andamento | feito |  | lm-doc/src/schemas.rs,lm-compile/src/stretch.rs |
| F-REC-062 | Copiar os arquivos usados ao salvar | feito |  | lm-session/src/core_actions.rs,lm-gui/src/screens/files.rs |
| F-REC-063 | Lixo dos arquivos gerados | feito | aberto: P-13 respondido; project.clean_unused existe com botão na tela do projeto | lm-session/src/core_actions.rs,lm-gui/src/screens/project.rs |
| F-REC-064 | Escrita contínua e segura | feito |  | lm-io/src/disk.rs,lm-io/src/take.rs |
| F-REC-066 | Falha de escrita | feito |  | lm-io/src/disk.rs,lm-session/src/session.rs |
| F-REC-067 | Faixa apagada durante a gravação | feito |  | lm-session/src/session.rs |
| F-REC-068 | Onda ao vivo | feito |  | lm-gui/src/pages/composition.rs,lm-port/src/lib.rs |
| F-REC-069 | Recuperar takes depois de uma queda | feito |  | lm-session/src/journal.rs,lm-io/src/take.rs |
| F-REC-070 | Mudar o andamento no meio da gravação | feito |  | lm-io/src/record.rs,lm-session/src/session.rs |
| F-REC-080 | Alinhar o take | feito |  | lm-session/src/session.rs |
| F-REC-081 | Calibração por loopback | feito |  | lm-io/src/calibrate.rs,lm-gui/src/screens/settings.rs |
| F-REC-082 | Ajuste manual | feito | ajuste manual por par de dispositivos (audio.manualOffsets), em quadros e em passos de 1 ms | lm-gui/src/screens/settings.rs,lm-session/src/session.rs |
| F-REC-083 | Latência real mostrada | feito |  | lm-gui/src/screens/settings.rs |
| F-REC-084 | Xruns marcados no take | feito | as lacunas do xrun vão para a camada (lane.gaps, em quadros da fonte) e aparecem em vermelho no item e na camada | lm-io/src/take.rs,lm-doc/src/schemas.rs,lm-gui/src/pages/composition.rs |
| F-REC-086 | Contador global de xruns fora da gravação | feito | aberto: P-14 respondido; contador no transporte | lm-gui/src/pages/transport.rs |
| F-REC-100 | Gravar notas na linha do tempo | feito |  | lm-session/src/midi/record.rs |
| F-REC-101 | Modos de gravação MIDI | feito |  | lm-session/src/midi/record.rs,lm-doc/src/schemas.rs |
| F-REC-102 | Quantizar ao gravar | feito |  | lm-session/src/midi/record.rs,lm-gui/src/screens/settings.rs |
| F-REC-103 | Entrada MIDI da faixa | feito |  | lm-gui/src/screens/instrument.rs,lm-session/src/midi/step.rs |
| F-REC-104 | CC, pitch bend, aftertouch, program change na gravação; um t | feito |  | lm-session/src/midi/record.rs |
| F-REC-090 | Re-renderizar takes quando o andamento muda | feito | a compilação pede as renderizações das faixas presas ao andamento e a sessão as faz de verdade: uma operação cancelável com progresso por plano (render_stretch), depois a carga no repositório e uma nova compilação; até lá a faixa toca o original. A tela mostra "Renderizar N itens" com Desfazer e, rodando, "Renderizando N itens, X %" com Cancelar (que desfaz a mudança) | lm-session/src/session.rs,lm-io/src/stretch.rs,lm-compile/src/stretch.rs,lm-gui/src/pages/composition/tempo.rs |
| F-REC-120 | Trocar de dispositivo sem reiniciar | feito |  | lm-gui/src/screens/settings.rs,lm-session/src/core_actions.rs |
| F-REC-121 | Taxa de amostragem | feito |  | lm-gui/src/screens/settings.rs,lm-session/src/actions.rs |
| F-REC-122 | Tamanho do bloco | feito |  | lm-gui/src/screens/settings.rs,lm-session/src/core_actions.rs |
| F-REC-123 | ALSA | feito |  | lm-io/src/alsa.rs,lm-gui-app/src/main.rs |
| F-REC-125 | JACK | feito | backend JACK em lm-io (um cliente, portas de áudio e MIDI, latências, xruns), DeviceSetup::Jack na sessão e a escolha "JACK" na tela de áudio quando o núcleo o lista; o build precisa da feature jack (libjack instalada) | lm-sys-jack/src/client.rs,lm-gui/src/screens/settings.rs |
| F-REC-126 | CoreAudio (macOS) | feito |  | lm-io/src/coreaudio.rs,lm-gui-app/src/main.rs |
| F-REC-128 | Dispositivo falso | feito |  | lm-io/src/dummy.rs,lm-session/src/session.rs |
| F-REC-130 | MIDI | feito | ALSA seq, ALSA raw e JACK MIDI (Linux) e CoreMIDI (macOS: lm-sys-coreaudio::midi e lm_io::CoreMidiLink, aberto com o dispositivo CoreAudio): portas pelo nome que o sistema mostra, conexão e hotplug a cada 2 s, SysEx, latências por porta; só compilado, sem teste com aparelho nesta máquina | lm-io/src/mididev.rs,lm-io/src/jackmidi.rs,lm-io/src/coremidi.rs,lm-sys-coreaudio/src/midi.rs,lm-session/src/midi/devices.rs |
| F-REC-131 | "Controlador para a faixa selecionada" | feito |  | lm-session/src/midi/mod.rs,lm-gui/src/screens/instrument.rs |

## F-MIX: Mixer e mesa analógica

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-MIX-001 | Modo analógico ou digital da mesa inteira | feito | removido em 09/12: o programa tem uma mesa só, a analógica, uma 4000 G (07/12, "Mesa 4000 G (07/12): tela") | lm-doc/src/schemas.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-003 | Várias faixas num canal | feito |  | lm-doc/src/schemas.rs,lm-gui/src/screens/routing.rs |
| F-MIX-004 | Criar canal | feito |  | lm-gui/src/pages/mixing.rs,lm-gui/src/actions.rs |
| F-MIX-005 | Apagar canal | feito |  | lm-gui/src/pages/mixing.rs,lm-doc/src/schemas.rs |
| F-MIX-006 | Renomear canal | feito |  | lm-gui/src/pages/mixing.rs |
| F-MIX-007 | Cor do canal | feito |  | lm-gui/src/pages/mixing.rs |
| F-MIX-008 | Reordenar | feito |  | lm-gui/src/pages/mixing.rs |
| F-MIX-009 | Selecionar canal | feito |  | lm-gui/src/pages/mixing.rs,lm-gui/src/pages/composition.rs |
| F-MIX-010 | Escolher o canal da faixa | feito |  | lm-gui/src/screens/routing.rs,lm-gui/src/pages/composition.rs |
| F-MIX-011 | Recolher os canais de uma pasta | feito | aberto: decidido em P-18 (grupo = canal que recebe outros); recolher/mostrar o grupo existe na vista | lm-gui/src/pages/mixing.rs |
| F-MIX-012 | Um canal por saída / por peça | feito |  | lm-session/src/arrange.rs,lm-gui/src/screens/routing.rs |
| F-MIX-013 | Teclado na mesa | feito |  | lm-gui/src/actions.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-014 | Mudo e solo do canal | feito |  | lm-compile/src/core.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-015 | Mudo do master no transporte | feito |  | lm-gui/src/pages/transport.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-020 | Envios | feito |  | lm-compile/src/core.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-021 | Recusar laços | feito |  | lm-doc/src/rules.rs,lm-compile/src/core.rs |
| F-MIX-023 | Quatro retornos de efeito fixos (FX 1 a FX 4, campo `fx`) | feito | 07/12: antes eram dois; os quatro envios FX do canal (`fx1`..`fx4`, `fxPre1`..`fxPre4`) | lm-doc/src/document.rs,lm-doc/src/schemas.rs,lm-compile/src/core.rs |
| F-MIX-024 | Sidechain | feito |  | lm-doc/src/schemas.rs,lm-gui/src/pages/mixing.rs,lm-compile/src/core.rs |
| F-MIX-025 | Compensação de latência (PDC) | feito |  | lm-compile/src/core.rs |
| F-MIX-026 | Limpar áudio corrompido | feito |  | lm-render/src/renderer.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-030 | Trim | feito |  | lm-gui/src/pages/mixing.rs,lm-doc/src/schemas.rs |
| F-MIX-031 | Mono do canal | feito |  | lm-compile/src/rack.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-032 | Ponto de inserção dos efeitos | feito | aberto: decidido em P-20 (seis pontos por insert); feito conforme a decisão | lm-compile/src/rack.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-033 | Inverter fase e trocar L/R | feito |  | lm-compile/src/rack.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-034 | Largura (width) | feito | | lm-doc/src/schemas.rs,lm-compile/src/rack.rs,lm-session/src/rack.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-035 | Fader | feito |  | lm-gui/src/pages/mixing.rs,lm-gui/src/ui |
| F-MIX-036 | Pan | feito |  | lm-doc/src/schemas.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-040 | GAIN | feito |  | lm-dsp/src/gain_stage.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-041 | Modelo do estágio de ganho | feito |  | lm-dsp/src/gain_stage.rs,lm-dsp/src/tube.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-042 | Válvulas leve ou realista | feito |  | lm-dsp/src/tube.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-043 | LEDs SAT e CLIP | feito |  | lm-dsp/src/channel_strip.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-044 | LCUT | substituído | 07/12: o botão saiu; um projeto antigo com LCUT ligado ganha o HPF ligado a 100 Hz (I-23.11) | lm-doc/src/schemas.rs |
| F-MIX-045 | HPF e LPF (4000 G: HPF 16 a 350 Hz 18 dB/oit, LPF 3 a 22 kHz 12 dB/oit, chaves IN, SPLIT) | feito | 07/12 | lm-dsp/src/channel_strip.rs,lm-doc/src/schemas.rs |
| F-MIX-046 | Mono bass | feito |  | lm-dsp/src/mono_bass.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-047 | Compressor: 9 modelos | feito |  | lm-dsp/src/dynamics.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-048 | THRESHOLD do compressor (SSL: +10 a -20 dB) | feito | 07/12 | lm-dsp/src/dynamics.rs |
| F-MIX-049 | RATIO | feito |  | lm-dsp/src/dynamics.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-050 | FAST ATT do compressor SSL; ATTACK dos outros modelos | feito | 07/12 | lm-dsp/src/dynamics.rs |
| F-MIX-051 | REL | feito |  | lm-dsp/src/dynamics.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-052 | Compensação automática e link | feito |  | lm-dsp/src/dynamics.rs |
| F-MIX-053 | Gate/expansor: RANGE, THRESHOLD, RELEASE, FAST ATT, EXP/GATE | feito | 07/12 | lm-dsp/src/dynamics.rs |
| F-MIX-054 | EQ de 4 bandas da série G (e E "black knob"; o Soundcraft saiu) | feito | 07/12 | lm-dsp/src/ssl_eq.rs,lm-doc/src/schemas.rs |
| F-MIX-055 | Tolerância dos componentes | feito | aberto: decidido em P-21 (semente pelo id do canal); feito conforme a decisão | lm-dsp/src/tolerance.rs,lm-compile/src/rack.rs |
| F-MIX-060 | Ordem do master | feito |  | lm-dsp/src/master.rs,lm-compile/src/rack.rs |
| F-MIX-061 | Faders PRE L e PRE R | feito |  | lm-dsp/src/master.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-062 | POST | feito |  | lm-compile/src/rack.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-063 | DRIVE do master | feito |  | lm-dsp/src/master.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-064 | XFMR | feito |  | lm-dsp/src/master.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-065 | ESTÉREO | feito |  | lm-dsp/src/master.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-066 | BUS COMP (SSL G): THRESHOLD, MAKE-UP, ATTACK, RELEASE com AUTO, RATIO 2/4/10, IN; redução na telemetria | feito | 07/12 | lm-dsp/src/master.rs,lm-session/src/rack.rs |
| F-MIX-067 | Monitoração | feito |  | lm-dsp/src/master.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-068 | Medidores do master | feito |  | lm-dsp/src/loudness.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-070 | Medidor do canal | feito | P-22: pico, RMS, VU e K-20/14/12 escolhíveis (preferência `interface.channelMeter`); o LUFS fica no master (BS.1770 mede o programa, ver decisoes-autonomas) | lm-render/src/renderer.rs,lm-gui/src/core.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-071 | Medidor no cabeçalho da faixa | feito |  | lm-gui/src/pages/composition.rs |
| F-MIX-072 | Botões da mesa | feito |  | lm-gui/src/pages/desk.rs,lm-gui/src/pages/mixing.rs |
| F-MIX-073 | Efeitos no canal | feito |  | lm-gui/src/pages/mixing.rs,lm-gui/src/screens/effect.rs,lm-gui/src/screens/browser.rs |
| F-MIX-074 | Ordem do sinal: filtros, EQ, dinâmica; PRE EQ e SPLIT | feito | 07/12; projetos antigos abrem com PRE EQ e SPLIT ligados | lm-dsp/src/channel_strip.rs,lm-compile/src/core.rs |
| F-MIX-075 | Fader pequeno: nível da monitoração da entrada (`monitor`) | feito | 07/12 | lm-compile/src/core.rs |
| F-MIX-076 | Grupos VCA (oito mestres no master, `vca` no canal) | feito | 07/12; substitui o Link de faders (ação `mixer.vca.group`) | lm-compile/src/core.rs,lm-session/src/arrange.rs |

## F-INS: Instrumentos

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-INS-001 | AudioFileProcessor (sampler simples) | parcial (sampler escrito, ainda não testado) | trocado pelo `sampler` (format audio, 26/11); o plugin antigo foi apagado (27/11). Painel do Sampler: onda com marcadores de início, fim e laço (arrastar, roda para o zoom), laço (não, sim, vai e volta), inverter, gaguejar e os três pontos em botões; falta o cursor da nota tocando e o declick | lm-sampler/src/import/audio.rs,lm-gui-plugins/src/panels/sampler.rs |
| F-INS-002 | AvlDrums (baterias acústicas AVL, do fork) | parcial (sampler escrito, ainda não testado) | trocado pelo `sampler` (format kit, kit AVL, saídas por grupo); o plugin antigo foi apagado (27/11). Painel do Sampler: a foto do kit com as peças que acendem ao tocar (mapa do avldrums.lv2, brilho que cai 0,85 a cada 33 ms); falta clicar na foto para tocar | lm-sampler/src/import/avl.rs,lm-gui-plugins/src/panels/sampler.rs |
| F-INS-003 | BitInvader (onda desenhada) | feito | painel próprio com o gráfico, ondas prontas, suavizar e o botão de onda do usuário (`plugin.load_into_field`) | lm-plugins-instruments/src/bit_invader.rs,lm-gui-plugins/src/panels/bitinvader.rs |
| F-INS-004 | DrumMachines (baterias eletrônicas clássicas, do fork) | parcial (sampler escrito, ainda não testado) | trocado pelo `sampler` (format kit, kit DrumMachines: `.ds` pela drumsynth e `.flac`); o plugin antigo foi apagado (27/11). O painel mostra o mapa de zonas com as teclas acesas; as fotos dos kits ainda não | lm-sampler/src/import/drums.rs,lm-gui-plugins/src/panels/sampler.rs |
| F-INS-005 | FreeBoy (APU do Game Boy) | feito |  | lm-plugins-freeboy/src/lib.rs,lm-gui-plugins/src/panels/freeboy.rs |
| F-INS-006 | GigPlayer (arquivos GigaSampler .gig) | parcial (sampler escrito, ainda não testado) | trocado pelo `sampler` (format gig): leitor GIG em Rust puro, sem libgig (instrumentos, regiões, dimensões de velocidade, release trigger, pedal, aleatório, round robin, camadas e canal; EG1, laços, curvas de velocidade, PCM de 16 e 24 bits); amostras comprimidas recusadas com `sampler.gig.compressed`; key switches e dimensões de controlador tomam a primeira zona, como o GigPlayer; o plugin antigo foi apagado (27/11). Lista de presets no painel | lm-sampler/src/import/gig.rs,lm-gui-plugins/src/panels/sampler.rs |
| F-INS-007 | Kicker (sintetizador de bumbo) | feito |  | lm-plugins-instruments/src/kicker.rs,lm-gui-plugins/src/panels/kicker.rs |
| F-INS-008 | Lb302 (imitação monofônica da TB-303) | feito |  | lm-plugins-instruments/src/lb302.rs,lm-gui-plugins/src/panels/lb302.rs |
| F-INS-009 | Monstro (3 osciladores com matriz de modulação) | feito |  | lm-plugins-instruments/src/monstro.rs,lm-gui/src/screens/instrument.rs |
| F-INS-010 | Nes (sintetizador estilo NES) | feito |  | lm-plugins-instruments/src/nes.rs,lm-gui-plugins/src/panels/nes.rs |
| F-INS-011 | OpulenZ (FM de 2 operadores, OPL2/AdLib) | feito |  | lm-plugins-opulenz/src/lib.rs,lm-gui-plugins/src/panels/opulenz.rs |
| F-INS-012 | Organic (aditivo, timbre de órgão) | feito |  | lm-plugins-instruments/src/organic.rs,lm-gui-plugins/src/panels/organic.rs |
| F-INS-013 | PatMan (patches GUS .pat) | parcial (sampler escrito, ainda não testado) | trocado pelo `sampler` (format pat, leitor de `lm_dsp::patman`); o plugin antigo foi apagado (27/11); botão de abrir e mapa de zonas no painel do Sampler | lm-sampler/src/import/pat.rs,lm-gui-plugins/src/panels/sampler.rs |
| F-INS-014 | Sf2 Player (SoundFont) | parcial (sampler escrito, ainda não testado) | trocado pelo `sampler` (format sf2: leitor RIFF próprio, presets, geradores, modulador de velocidade, laços; `.sf3` por decodificador Ogg do plugin); o plugin antigo foi apagado (27/11). Painel: botão de abrir, lista de presets lida do arquivo (`sampler.list_presets`) e mapa de zonas; o SoundFont padrão das preferências não é aplicado a instrumento novo (só o campo da tela de configurações) | lm-sampler/src/import/sf2.rs,lm-gui-plugins/src/panels/sampler.rs |
| F-INS-015 | sfxr (efeitos sonoros retrô) | feito |  | lm-plugins-instruments/src/sfxr.rs,lm-gui-plugins/src/panels/sfxr.rs |
| F-INS-016 | SID (Commodore 64) | feito |  | lm-plugins-sid/src/lib.rs,lm-gui-plugins/src/panels/sid.rs |
| F-INS-017 | SlicerT (fatiador de loops) | feito | painel `slicert` (516x400): onda da amostra com as fatias (clique cria, arrastar move entre as vizinhas, Shift ou botão direito apaga, as pontas ficam), limiar, fade-out, "achar fatias" (`slicert.analyze`, que também roda sozinha ao trocar a amostra), BPM original, ajuste, laço, sincronia, limpar e abrir amostra. Fica de fora o seeker (mini mapa de zoom), o destaque da fatia tocando e o botão de copiar o padrão MIDI | lm-gui-plugins/src/panels/slicert.rs,lm-plugins-instruments/src/slicert.rs,lm-session/src/plugin_actions.rs |
| F-INS-018 | Mallets (STK: marimba, vibrafone, sinos…) | feito | painel `mallets` com a arte do legado (250x250): seletor de instrumento e os knobs do modelo do preset (barras, sinos, guias de onda), espalhamento e aleatoriedade | lm-plugins-stk/src/lib.rs,lm-gui-plugins/src/panels/mallets.rs |
| F-INS-019 | TripleOscillator | feito |  | lm-plugins-tripleoscillator/src/lib.rs,lm-gui-plugins/src/panels/tripleoscillator.rs |
| F-INS-020 | Vibed (cordas vibrantes) | feito | painel `vibed`: 9 cordas, gráfico de impulso de cada uma, ondas prontas, onda por arquivo, suavizar, normalizar, harmônico | lm-plugins-instruments/src/vibed.rs,lm-gui-plugins/src/panels/vibed.rs |
| F-INS-021 | Watsyn (4 osciladores de onda desenhada) | feito | painel `watsyn`: 4 ondas desenháveis, ferramentas de onda, grupos de modulação | lm-plugins-instruments/src/watsyn.rs,lm-gui-plugins/src/panels/watsyn.rs |
| F-INS-022 | Xpressive (síntese por expressões) | feito | plugin `xpressive` sobre `lm-dsp::xpressive` e `lm-expr`, painel com o editor, a lâmpada de validade e os gráficos das ondas W1-W3 e das saídas O1/O2: o plugin publica o quadro de display (cinco bandeiras de erro e a curva de cada saída, uma nota A4 de meio segundo, I-9.5) | lm-plugins-instruments/src/xpressive.rs,lm-gui-plugins/src/panels/xpressive.rs |
| F-INS-023 | ZynAddSubFX | decidido: hospedado | decisão P-05: fora do processo, como plugin de terceiros (threads próprias e janela FLTK); não é portado para Rust (um porte completo não cabe e perderia para o original). Entra pela hospedagem de terceiros (P11) |  |
| F-INS-024 | Janela de "plugin não encontrado" e instrumento fantasma | feito |  | lm-doc/src/edit.rs,lm-gui/src/screens/instrument.rs,lm-gui/src/screens/effect.rs |

## F-HOST: Plugins de terceiros (hospedagem)

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-HOST-001 | VeSTige (instrumentos VST2) | feito | atendido pelo desenho novo: VST2 está cortado (decisão do dono); instrumentos de terceiros entram por CLAP, VST3, LV2 e LADSPA no processo auxiliar | lm-plugin-host/src/main.rs,lm-plugin-proxy/src/scan.rs |
| F-HOST-002 | Carla Rack e Carla Patchbay | feito | atendido pelo processo auxiliar (P-02): hospeda LV2, CLAP, VST3 e LADSPA fora do processo; VST2 cortado | lm-plugin-host/src/main.rs,lm-session/src/external.rs,lm-plugin-proxy/src/hosted.rs |
| F-HOST-003 | Instrumentos LV2 | feito |  | lm-plugin-host/src/lv2.rs,lm-sys-lilv/src/instance.rs,lm-session/src/external.rs |

## F-FX: Efeitos e ferramentas

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-FX-001 | Controles comuns de todo efeito | feito |  | lm-gui/src/screens/effect.rs,lm-doc/src/schemas.rs |
| F-FX-002 | Cadeia de efeitos | feito |  | lm-gui/src/screens/effect.rs,lm-compile/src/rack.rs,lm-gui/src/pages/mixing.rs |
| F-FX-003 | Navegador de efeitos | parcial | o navegador lista os plugins (arrastar/clicar para o canal), mas sem as categorias de efeito (EQ, Dinâmica, Atraso e reverb…), sem nível por grupo do Guitarix nem ícones por categoria; só agrupa synth/effect e terceiros | lm-gui/src/screens/browser.rs,lm-session/src/port.rs |
| F-FX-004 | AmpAndIr (modelo de amplificador NAM + resposta ao impulso) | feito | painel `ampandir` no estilo próprio (a unidade de rack do Guitarix, I-22: o legado só tinha botões soltos): abrir o modelo `.nam` (`plugin.load_into_field`) e a IR (qualquer áudio), o nome de cada arquivo, tirar cada um, ganhos de entrada e saída | lm-gui-plugins/src/panels/ampandir.rs,lm-plugins-ampandir/src/lib.rs |
| F-FX-006 | AmplifikationLite (clone do amplificador Kuassa, do fork) | falta | nenhum crate AmplifikationLite; nada do DSP nem do painel |  |
| F-FX-007 | BassBooster | feito |  | lm-plugins-effects/src/bass_booster.rs,lm-gui-plugins/src/panels/effects.rs |
| F-FX-008 | Bitcrush | feito |  | lm-plugins-effects/src/bitcrush.rs,lm-gui-plugins/src/panels/effects.rs |
| F-FX-009 | Compressor | feito | painel `compressor` com história de nível, curva de transferência e faders com medidores (quadro de display) | lm-plugins-effects/src/compressor.rs,lm-gui-plugins/src/panels/compressor.rs |
| F-FX-010 | CrossoverEQ | feito |  | lm-plugins-effects/src/crossover_eq.rs,lm-gui/src/screens/effect.rs |
| F-FX-011 | Delay | feito |  | lm-plugins-effects/src/delay.rs,lm-gui/src/screens/effect.rs |
| F-FX-012 | Dispersion (all-pass de ordem alta) | feito |  | lm-plugins-effects/src/dispersion.rs,lm-gui/src/screens/effect.rs |
| F-FX-013 | DualFilter | feito |  | lm-plugins-effects/src/dual_filter.rs,lm-gui-plugins/src/panels/effects.rs |
| F-FX-014 | DynamicsProcessor (curva de dinâmica desenhada) | feito |  | lm-plugins-effects/src/dynamics_processor.rs,lm-gui-plugins/src/panels/shapers.rs |
| F-FX-015 | Eq (equalizador de 8 bandas) | feito | painel `eq`: curva com 8 alças, dois analisadores de espectro e faders com medidores | lm-plugins-effects/src/eq.rs,lm-gui-plugins/src/panels/eq.rs |
| F-FX-016 | Flanger | feito |  | lm-plugins-effects/src/flanger.rs,lm-gui-plugins/src/panels/effects.rs |
| F-FX-017 | FrequencyShifter (deslocador de frequência e phaser "barberp | feito |  | lm-plugins-effects/src/frequency_shifter.rs,lm-gui-plugins/src/panels/frequencyshifter.rs |
| F-FX-018 | GranularPitchShifter | feito |  | lm-plugins-effects/src/granular_pitch_shifter.rs,lm-gui-plugins/src/panels/granularpitchshifter.rs |
| F-FX-019 | Guitarix (pedais, amplificadores e gabinetes do Guitarix, em | feito |  | lm-plugins-guitarix/src/lib.rs,lm-gui/src/screens/effect.rs |
| F-FX-020 | LOMM (compressor multibanda) | feito | painel `lomm` com níveis ao vivo das 3 bandas e zonas de limiar arrastáveis | lm-plugins-effects/src/lomm.rs,lm-gui-plugins/src/panels/lomm.rs |
| F-FX-021 | MultitapEcho | feito |  | lm-plugins-effects/src/multitap_echo.rs,lm-gui-plugins/src/panels/multitapecho.rs |
| F-FX-022 | Oscilloscope | feito | plugin e painel (histórico de 5 s, janela, offset, escala, estéreo, pausa; o áudio passa sem mudar); arrastar o gráfico rola o offset e a roda dá zoom mantendo o ponto sob o cursor, como o legado | lm-plugins-effects/src/oscilloscope.rs,lm-gui-plugins/src/panels/oscilloscope.rs |
| F-FX-023 | Peak Controller (seguidor de envelope que vira controlador) | obsoleto | virou o seguidor de pico, um modulador (decisão de 26/11): mede a saída de uma faixa ou canal com a matemática do legado (RMS, limiar, ganho, ataque e decaimento) | lm-render/src/modulation.rs |
| F-FX-024 | ReverbSC | feito |  | lm-plugins-effects/src/reverb_sc.rs,lm-gui-plugins/src/panels/effects.rs |
| F-FX-025 | SlewDistortion (distorção de 2 bandas e limitador de slew) | feito |  | lm-plugins-effects/src/slew_distortion.rs,lm-gui/src/screens/effect.rs |
| F-FX-026 | Spectrum Analyzer | feito | plugin e painel feitos (FFT em thread própria com anel sem trava, 7 tamanhos, 4 janelas, eixos linear/log, faixas, média, pico/referência congelada, cascata, os 8 botões avançados; o áudio passa sem mudar); a leitura do cursor (cruz com frequência e nível) está feita; os dois botões de resolução de pontos não têm efeito (o desenho é por pixel) | lm-plugins-effects/src/spectrum_analyzer.rs,lm-dsp/src/fft.rs,lm-gui-plugins/src/panels/spectrumanalyzer.rs |
| F-FX-027 | StereoEnhancer | feito |  | lm-plugins-effects/src/stereo_enhancer.rs,lm-gui/src/screens/effect.rs |
| F-FX-029 | Vectorscope | parcial | plugin e painel feitos (escala logarítmica, linhas ou pontos, traço que esmaece, grade e L/R; o áudio passa sem mudar); o zoom da roda (20 a 1000 %) está feito; falta o seletor de cor do duplo clique (os painéis não têm diálogo de cor). O legado deste repositório só tem essas duas opções (não há "alta qualidade" nem persistência) | lm-plugins-effects/src/vectorscope.rs,lm-gui-plugins/src/panels/vectorscope.rs |
| F-FX-030 | WaveShaper (curva de transferência desenhada) | feito |  | lm-plugins-effects/src/wave_shaper.rs,lm-gui-plugins/src/panels/shapers.rs |
| F-FX-031 | Efeitos LADSPA | feito | LADSPA fora do processo (P-03): `lm-plugin-host/src/ladspa.rs`; os conjuntos de LADSPA do legado não foram portados | lm-plugin-host/src/ladspa.rs,lm-plugin-proxy/src/scan.rs |
| F-FX-032 | Efeitos LV2 | feito | pastas por formato e varredura na página Plugins das configurações (`plugins.folders.<formato>`, ação `plugin.scan`) | lm-plugin-host/src/lv2.rs,lm-session/src/external.rs,lm-gui/src/screens/settings.rs |
| F-FX-033 | Efeitos VST2 | feito | atendido pelo desenho novo: VST2 está cortado (decisão do dono) | lm-plugin-host/src/main.rs |
| F-FX-036 | Categorias de plugins | parcial | o descritor só distingue instrumento (synth) de efeito (effect); faltam as categorias (subtrativo, samplers, baterias, chiptune; EQ, dinâmica…), cor e sigla por plugin | lm-session/src/port.rs,lm-port/src/browse.rs |
| F-FX-037 | Tap Tempo | falta | nenhum Tap Tempo (nem janela, nem ação, nem botão no transporte) |  |
| F-FX-038 | Importar MIDI | feito |  | lm-session/src/midifile.rs,lm-gui/src/screens/files.rs |
| F-FX-039 | Exportar MIDI | feito |  | lm-session/src/midifile.rs,lm-gui/src/screens/project.rs |

## F-CTL: Automação e controladores

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-CTL-001 | Rack de controladores | obsoleto | substituído pelos moduladores junto do dono do parâmetro (decisão de 26/11); sem rack do projeto | lm-doc/src/schemas.rs |
| F-CTL-002 | LFO controlador | feito | modulador LFO com a forma do usuário escolhida por arquivo na tela do modulador (plugin.load_into_field no campo userWave) | lm-render/src/modulation.rs,lm-render/src/renderer.rs,lm-compile/src/core.rs |
| F-CTL-003 | Peak controller | obsoleto | ver F-FX-023 |  |
| F-CTL-004 | Ligar um controle a um controlador ou ao MIDI (MIDI learn) | feito | MIDI learn, janela de ligação e "Modular…"; a tela do modulador liga outros parâmetros (Ligar a outro parâmetro, modulator.add_target), com profundidade, mínimo e máximo por alvo; atendida pelo desenho novo dos moduladores | lm-midimap/src/learn.rs,lm-gui/src/screens/midi_binding.rs,lm-gui/src/screens/modulator.rs |
| F-CTL-005 | Menu de todo controle | feito | padrão, copiar, colar, MIDI learn, tirar mapa, janela de ligação, modular, tirar a modulação, pista de automação, linear/log e a nota do sync no menu de todo controle do painel | lm-gui-plugins/src/panel.rs,lm-gui/src/screens/instrument.rs |
| F-CTL-006 | Gestos em todo controle | parcial | arrastar, roda, duplo clique, Shift+arrasto do valor, Ctrl+clique e soltar em outro controle liga os dois (modulator.link, uma Macro); falta soltar um controle numa pista de automação (a pista fica na página da composição, outra tela) | lm-gui/src/screens/instrument.rs,lm-gui-plugins/src/panel.rs |
| F-CTL-007 | Automação em clipes na linha do tempo | feito |  | lm-gui/src/screens/automation.rs,lm-gui/src/pages/composition.rs |
| F-CTL-008 | Gravar automação | feito |  | lm-session/src/midi/automation.rs,lm-gui/src/screens/automation.rs |
| F-CTL-009 | A mão vence a automação | feito |  | lm-session/src/midi/automation.rs,lm-gui/src/screens/automation.rs |

## F-PRJ: Projeto e arquivos

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-PRJ-001 | Novo projeto | feito |  | lm-gui/src/screens/new_project.rs,lm-session/src/actions.rs |
| F-PRJ-002 | Modelos | feito | modelos do usuário, "Salvar como modelo padrão" (modelo "Default", oferecido primeiro no Novo) e três modelos de fábrica feitos pelo código em JSON (Gravação de banda: 8 faixas de áudio com entradas; Batida: kit de bateria e um compasso de semicolcheias para o editor de passos; Composição: sintetizador e voz), com os dois retornos da mesa; `factory_template` | lm-session/src/core_actions.rs,lm-gui/src/screens/new_project.rs |
| F-PRJ-003 | Abrir projeto | feito |  | lm-gui/src/screens/project.rs,lm-session/src/session.rs |
| F-PRJ-005 | Recusar projeto perigoso | feito |  | lm-session/src/session.rs,lm-gui/src/screens/settings.rs |
| F-PRJ-006 | Guardar o que não entende | feito |  | lm-doc/src/document.rs,lm-doc/src/edit.rs |
| F-PRJ-007 | Salvar e Salvar como | feito |  | lm-session/src/session.rs,lm-gui/src/screens/project.rs |
| F-PRJ-008 | Salvar como nova versão | feito |  | lm-gui/src/screens/project.rs |
| F-PRJ-010 | Cópia de segurança ao salvar | feito | o salvar é atômico; cada salvar guarda o arquivo que substitui em `backup/projeto-NNNN.json` (numerado, sem relógio) e apaga os mais velhos além de `backup.kept`; `backup.onSave` desliga (as duas opções já estavam na tela); falha da cópia vira aviso e o salvar segue; o original migrado (.bak) continua | lm-session/src/journal.rs,lm-session/src/folder.rs |
| F-PRJ-012 | Descartar as conexões MIDI ao salvar | feito | aberto: P-36 respondido; nada a fazer | lm-session/src/midi/devices.rs |
| F-PRJ-013 | Juntar as mídias ao salvar | feito |  | lm-session/src/core_actions.rs,lm-gui/src/screens/files.rs |
| F-PRJ-015 | Recentes | feito |  | lm-session/src/prefs.rs,lm-gui/src/screens/project.rs |
| F-PRJ-016 | Reabrir o último projeto na partida | feito | `general.reopenLast`: a partida abre o último projeto (gui-app e `Preferences::last_project`) | lm-gui/src/screens/settings.rs,lm-gui-app/src/main.rs |
| F-PRJ-017 | Autosave e recuperação | feito |  | lm-session/src/journal.rs,lm-gui/src/screens/project.rs |
| F-PRJ-018 | Notas do projeto | feito | campo `notes` na raiz (esquema 5, opcional, até 64 KiB), editado na janela do projeto (Notas do projeto, ação `file.notes`, sem tecla padrão), um passo de desfazer ao fechar | crates/lm-doc/src/schemas.rs,crates/lm-gui/src/screens/project.rs |
| F-PRJ-019 | Importar MIDI | feito | importa notas, andamento/compasso, CC7 (volume), CC10 (pan), pitch bend, pressão e os outros CC (faixas de controle do item), banco (CC0/CC32) e program (o primeiro escolhe o preset, os seguintes são faixas `programChange`), canal 10 = banco 128; o instrumento é um Sampler no SoundFont padrão (sem ele, o sintetizador provisório) | lm-session/src/midifile.rs,lm-gui/src/screens/files.rs |
| F-PRJ-020 | Importar arquivos de áudio | feito |  | lm-gui/src/screens/files.rs,lm-session/src/core_actions.rs |
| F-PRJ-021 | Exportar MIDI | feito | exporta SMF tipo 1 com mapa de andamentos, notas e faixas de controle; um Sampler em SF2/GIG grava banco (CC0/CC32) e program no início, e o banco 128 vai ao canal 10 | lm-session/src/midifile.rs,lm-gui/src/screens/palette.rs |
| F-PRJ-022 | Exportar áudio (assistente) | feito |  | lm-session/src/export.rs,lm-gui/src/screens/export.rs |
| F-PRJ-023 | Exportar uma faixa, um clipe, uma região | feito | faixa (na tela de exportar e no menu da faixa), clipe (menu do clipe) e região (menu da régua) | lm-gui/src/screens/export.rs,lm-gui/src/pages/composition.rs |
| F-PRJ-024 | Exportar as faixas (stems) | feito |  | lm-session/src/export.rs,lm-gui/src/screens/export.rs |
| F-PRJ-025 | Exportar o trecho: rápido ou exato | feito |  | lm-session/src/export.rs,lm-gui/src/screens/export.rs |
| F-PRJ-026 | Exportar a amostra de um clipe | feito | ação `clip.export_sample {item, path}` (operação com cancelar): o trecho da amostra que o item toca, em FLAC 24 bits; menu do clipe de áudio "Exportar a amostra". Ganho, fades e comp não entram: é a amostra, não a renderização | crates/lm-session/src/export.rs,crates/lm-gui/src/pages/composition/edit.rs |
| F-PRJ-027 | Preset de efeito e de faixa | feito |  | lm-session/src/core_actions.rs,lm-gui/src/screens/effect.rs,lm-gui/src/screens/instrument.rs |

## F-CFG: Configurações

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-CFG-001 | Busca nas configurações | feito |  | lm-gui/src/screens/settings.rs |
| F-CFG-002 | Aplicar na hora e reinício | feito | aplica na hora e avisa o que pede reinício; "Reiniciar agora" salva e reabre o programa com o mesmo projeto (ou com os mesmos argumentos) e o idioma escolhido | lm-gui/src/screens/settings.rs,lm-gui-app/src/main.rs |
| F-CFG-010 | Geral | feito | todos os campos têm leitor: reabrir o último projeto (general.reopenLast na partida), perguntar antes de fechar e de apagar faixa, taxa de projeto novo; saíram da tela, sem consumidor possível: áudio longo vira faixa, prévias até o fim, mesa analógica | lm-gui/src/screens/settings.rs,lm-session/src/prefs.rs,lm-gui-app/src/main.rs |
| F-CFG-011 | Áudio | feito | a tela lista só os sistemas de áudio que o núcleo abre (status.backends: ALSA, CoreAudio, JACK com o recurso jack; o Dummy é do headless e dos testes, não uma escolha) e device.reopen segue audio.system; dispositivos de entrada e saída, bloco, correção de deriva (audio.driftCorrection, lida ao abrir o CoreAudio) e latência; a taxa do dispositivo saiu da tela (o dispositivo abre na taxa do projeto e converte na borda) | lm-gui/src/screens/settings.rs,lm-session/src/session.rs,lm-session/src/core_actions.rs |
| F-CFG-012 | MIDI | feito | portas, papéis, latências e controladores em ALSA seq, ALSA raw e JACK MIDI (a sessão); quantizar o gravado é do projeto (transport.recordQuantize, menu do armar); CoreMIDI segue em F-REC-130 | lm-gui/src/screens/settings.rs,lm-session/src/midi/devices.rs |
| F-CFG-013 | Gravação | feito | calibração, formato, camadas, quando o metrônomo toca, o volume do clique e o acento do primeiro tempo (metronome.volume e metronome.accent, lidos na compilação) têm leitor; a contagem é do projeto (transport.metronome.countIn) | lm-gui/src/screens/settings.rs,lm-session/src/prefs.rs |
| F-CFG-014 | Plugins | feito | lista "Plugins bloqueados" (plugins.blocked: formato e URI) com Desbloquear e Desbloquear todos (ação plugin.unblock); "janelas por cima" flutua as janelas de instrumento e efeito; pastas de busca e varredura por formato na mesma aba; saiu "uma janela de instrumento" | lm-gui/src/screens/settings.rs,lm-gui/src/workspace.rs,lm-session/src/external.rs |
| F-CFG-015 | Pastas | feito | pasta de trabalho, SoundFont padrão (folders.soundfont, lido pela prévia de MIDI) e pastas permitidas (folders.allowed, a chave que o núcleo lê); pastas de plugins por formato na aba Plugins; VST2 cortado e o Sampler único abre qualquer arquivo, sem pasta de VST nem de GIG | lm-gui/src/screens/settings.rs,lm-session/src/core_actions.rs,lm-session/src/browser.rs |
| F-CFG-016 | Aparência | feito | tema, idioma, dicas, nomes das notas e seguir o cursor têm leitor; não há outros campos na tela (cabeçalhos compactos saiu; marcas do fader, rolagem suave e pasta do tema não existem no programa) | lm-gui/src/screens/settings.rs,lm-gui/src/ui/theme.rs |
| F-CFG-017 | Teclado e atalhos | feito |  | lm-gui/src/screens/settings.rs,lm-gui/src/actions.rs |
| F-CFG-018 | Avançado | feito | a opção "limpar áudio corrompido" saiu: o motor sempre silencia NaN e infinito de um plugin e avisa; a página Avançado deixou de existir | lm-gui/src/screens/settings.rs |
| F-CFG-019 | Primeira execução e pasta de trabalho | feito | primeira execução (sem arquivo de preferências): cria a pasta de trabalho, Presets e a pasta de dados e abre Configurações; modo portátil (arquivo portable ao lado do executável): preferências e dados ao lado; LINUXMUSIC_CONFIG e LINUXMUSIC_DATA | lm-session/src/prefs.rs,lm-gui-app/src/main.rs |

## F-BRW: Navegador

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-BRW-001 | Páginas do navegador | feito | Biblioteca: abas Amostras (Do programa / Do projeto), Predefinições, Projetos e Favoritos; estado no documento da interface | lm-port/src/browse.rs,lm-session/src/port.rs,lm-gui/src/screens/browser.rs |
| F-BRW-002 | Pastas do usuário e de fábrica juntas | feito | pastas de fábrica (`LINUXMUSIC_FACTORY`, `factory` ao lado do programa, `../share/linuxmusic/factory`) juntam-se às do usuário pelo nome (amostras, projetos, presets); `tools/factory.sh` empacota | lm-session/src/port.rs,lm-session/src/browser.rs |
| F-BRW-003 | Tipos reconhecidos | feito | `browser::file_type`: áudio, MIDI, sf2/sf3, sfz, pat, gig, nam, scl, kbm, ds, voc, lv2, vst3, clap, presets JSON (pastas de presets); `info.type`; a tabela `LOADS` liga tipo, plugin, fonte e campo | lm-session/src/browser.rs |
| F-BRW-004 | Busca | feito | índice em segundo plano (Operation, incremental por mtime, `browser-index.json`), progresso por pasta lida no estado de carregando de `Scan(Library)` com cancelar, busca instantânea: palavras, frases entre aspas, `type:`, `tag:`/`#`, `is:fav`; vista Índice com filtros; tags do usuário editadas pelo menu do arquivo ("Etiquetas…", ação `browser.set_tags`) | lm-session/src/index.rs,lm-gui/src/screens/browser.rs |
| F-BRW-005 | Prévia | feito | áudio, SoundFont, preset (instrumento ou efeito), MIDI (num SoundFont, o arquivo todo até 2 min: "tocar até o fim") e plugin das páginas Instrumentos/Efeitos (uma nota; um efeito processa um sinal de teste de 4 s mais a cauda), renderizados num worker e tocados pelo motor de prévia | lm-session/src/preview.rs,lm-session/src/port.rs |
| F-BRW-006 | Enter e duplo clique | feito | Enter e duplo clique: preset, projeto, amostra/MIDI (faixa nova no cursor), banco/SFZ/patch/GIG (o Sampler, com a fonte certa, e o arquivo por `plugin.load_into_field`), .nam (Amp & IR), .scl/.kbm (afinação da faixa ativa); Shift+Enter (`browser.send_new`) usa uma faixa nova. Instrumentos saíram da Biblioteca (as janelas dos explicadores os adicionam) | lm-gui/src/screens/browser.rs |
| F-BRW-007 | Arrastar do navegador | feito | soltar no arranjo ou numa faixa: áudio (item), MIDI (importa), preset (carrega na faixa). Instrumento não se solta mais: a janela do explicador de instrumentos adiciona e troca (`Trocar`) | lm-gui/src/screens/browser_drop.rs,lm-gui/src/pages/composition.rs |
| F-BRW-008 | Menu do arquivo | feito | menu por tipo: enviar à faixa ativa, nova faixa (instrumento, preset, banco), nova faixa de áudio, de Sampler e de SlicerT para uma amostra, importar MIDI, mostrar no gerenciador e abrir a pasta | lm-gui/src/screens/browser.rs,lm-session/src/core_actions.rs |
| F-BRW-009 | Instrumentos | feito | árvore por categoria no explicador de instrumentos (sintetizadores, chip, samplers, terceiros; o núcleo ainda lista `BrowsePage::Instruments` para ele). Não está mais na Biblioteca | lm-session/src/port.rs,lm-session/src/browser.rs |
| F-BRW-010 | Efeitos | feito | categorias de efeito (dinâmica, filtros, distorção, tempo, estéreo, afinação, terceiros) | lm-session/src/port.rs |
| F-BRW-011 | Miniaturas de onda | feito | a prévia mostra a onda (serviço de picos) na linha de baixo | lm-gui/src/screens/browser.rs |
| F-BRW-012 | Conteúdo de fábrica | falta | as pastas de fábrica são lidas e indexadas e as amostras do legado empacotam-se com `tools/factory.sh`; conteúdo de fábrica a criar em JSON (presets dos plugins); sem conversor do legado, por decisão | tools/factory.sh |

## F-GER: Outros

| Id | Funcionalidade | Estado | O que falta | Onde |
|---|---|---|---|---|
| F-GER-001 | Renderizar pela linha de comando | feito | lm-headless render grava o WAV de referência ou, com --formats/--depth/--rate/--dither/--normalize/--fade-in/--fade-out/--stems tracks|channels/--loop/--repeats/--range-ticks, o mesmo caminho do project.export | lm-headless/src/main.rs |
| F-GER-003 | Variáveis de ambiente | parcial | LINUXMUSIC_CONFIG, LINUXMUSIC_DATA, arquivo portable, LM_LANG, LM_PAGE, LM_OPEN; faltam captura de tela e exclusão/bloqueio de plugins por variável (não há o que fazer sem um modo de captura nem de lista de exclusão no núcleo) | lm-session/src/prefs.rs,lm-gui-app/src/main.rs |
| F-GER-004 | Relatório de queda | parcial | um gancho de pânico em todas as plataformas grava logs/crash-report.txt (hora, versão, thread, lugar, mensagem, backtrace) e a próxima partida avisa; a queda de plugin segue com o manipulador de sinal do Linux; sem manipulador de sinal fora do Linux (exigiria unsafe novo) | lm-session/src/crashreport.rs,lm-sys-linux/src/crash.rs |
| F-GER-005 | Registro de erros | feito | todo aviso de erro e de alerta vai também para logs/errors.log da pasta de dados (hora, severidade, chave, alvo, argumentos; gira em 1 MiB) | lm-session/src/notices.rs |
| F-GER-006 | Avisos ao usuário | feito |  | lm-session/src/notices.rs,lm-gui/src/screens/notices.rs |
| F-GER-008 | Traduções | feito | aberto: P-08 respondida (pt e en na 1.0; conversão dos outros idiomas depois); só pt-BR e en existem | lm-gui/src/ui/i18n.rs,lm-gui/locales/pt-BR/screens.txt |
| F-GER-009 | Sobre | feito | Sobre com versão, ambiente (copiável), autores, colaboradores, tradução, licença e manual | lm-gui/src/screens/about.rs |
| F-GER-010 | Escolher cor | feito | um seletor só: ui::color (paleta de 48 cores e a grade de amostras) usado pelo menu de cor da faixa, do clipe, do marcador e da região e do canal da mesa | lm-gui/src/ui/color.rs,lm-gui/src/pages/composition/edit.rs,lm-gui/src/pages/marks.rs,lm-gui/src/pages/mixing.rs |
| F-GER-011 | Diálogo de arquivo | parcial | usa os diálogos nativos, que trazem os atalhos do sistema; o diálogo de salvar começa na última pasta usada; o de abrir não aceita pasta inicial no GPUI (PathPromptOptions não tem), então fica com a memória do próprio sistema; a última pasta vale só enquanto o programa roda | lm-gui/src/screens/files.rs |
| F-GER-012 | Partida | feito | abre o projeto dado na linha de comando, ou o último (general.reopenLast), ou mostra os recentes; sem tela de abertura (intencional) | lm-gui-app/src/main.rs,lm-gui/src/screens/project.rs |
| F-GER-013 | Reiniciar pelo programa | feito | Reiniciar pelo programa salva e reabre o mesmo projeto (argumento de pasta) com o idioma novo | lm-gui/src/screens/settings.rs |
| F-GER-015 | Ajuda sobre o que cada coisa faz | feito | dicas em cada controle (interface.tooltips), Sobre e o manual próprio em capítulos (Ajuda > Manual, P-34) | lm-gui/src/screens/about.rs,lm-gui/src/screens/manual.rs |

## O que falta para a 1.0, em pacotes de trabalho

Cada pacote junta o que mexe nos mesmos arquivos, para ir a um agente só. Em ordem de prioridade: primeiro o que bloqueia
o uso básico (gravar, tocar, ouvir), depois o que é visível e comum, por último o que é cauda.

### P1. Gravação de ponta a ponta (a prioridade do usuário)
Arquivos: `lm-session` (session.rs, telemetria), `lm-render` (telemetry.rs, engine.rs), `lm-io` (record.rs, take.rs), `lm-gui` (pages/transport.rs, pages/composition.rs).
- Telemetria sem produtor: `Telemetry.inputs` (medidor de entrada, F-REC-009), `Telemetry.recording` (onda ao vivo, F-REC-068), `counting_in` (F-REC-026).
- Metrônomo que soa: a sessão nunca preenche `metronome_sounds`/`metronome_output` (F-REC-024/025); contagem muda; `metronome.when/countInBars/volume/accent` sem consumidor (F-CFG-013).
- Pré-roll sem consumo (F-REC-023), parar volta ao ponto de partida (F-REC-020), sair do punch com Gravar (F-REC-021), auto-punch fechando o item só na região (F-REC-022).
- Gravar em loop: `commit_recording` ignora os cortes, sem camadas novas por volta (F-REC-040/041/043, `recording.lanes` F-REC-042), takes presos ao andamento (F-REC-046), lacunas de xrun no item (F-REC-084).
- Aviso de armada sem entrada (F-REC-004), entrada estéreo no menu (F-REC-002), menu do botão armar: overdub/substituir/camadas e quantizar (F-TRK-034, F-REC-101/102, F-CFG-012), gravar MIDI no clipe do editor (F-REC-029, F-NOT-018), gravar com efeitos / gravar a saída (F-REC-011), chave de baixa latência na GUI (F-REC-010), ajuste manual por dispositivo (F-REC-082), aviso do re-render de andamento com progresso (F-REC-090).

### P2. Som ao vivo: teclado e notas da GUI para o instrumento
Arquivos: `lm-session/src/port.rs` (caminho de nota ao vivo), `lm-gui/src/screens/{instrument,piano_roll,steps}.rs`.
- Feito (P2): o caminho de nota ao vivo (`CorePort::note_on/note_off/all_notes_off`, I-15): teclado da janela do instrumento (F-IJN-021), teclado do computador (F-IJN-022, F-NOT-023, F-JAN-012), teclado do piano roll (F-NOT-015), nota ouvida ao desenhar e mover, imagens dos kits do AvlDrums e DrumMachines. Falta: tocar o clipe em loop (F-NOT-017, F-AUT-011).
- Feito (P2): gravar por passos pelo núcleo (F-PAS-001). Falta: abrir o editor sem clipe (F-NOT-022).
- Lembrar aba, tamanho e posição da janela do instrumento (F-IJN-005); velocidade base consumida (F-IJN-017); `tuning.import_scale/import_keymap` só existem no fake (F-IJN-020).

### P3. Casca: menus, janelas, transporte, avisos
Arquivos: `lm-gui/src/workspace.rs`, `actions.rs`, `pages/transport.rs`, `screens/{notices,about}.rs`.
- Feito: barra de menus, Tap Tempo, atalhos de Ver, CPU e OUT, mudo do master, editor da fórmula de compasso, mensagens flutuantes, janelas destacadas, manual pt/en.
- Falta: digitar o andamento e menu do clique (F-JAN-046), Recentes e Novo a partir de modelo como submenus (F-JAN-020), Escalas no menu Editar (F-JAN-021), Notas do projeto (F-JAN-022).
- Título da janela (F-JAN-007), pergunta ao Abrir (F-JAN-009), rotina ao fechar (F-JAN-010), piscar do Salvar no autosave (F-JAN-008), dicas ligáveis (F-JAN-011), recolher a área (F-JAN-005), janelas flutuantes/destacar (F-JAN-006), dois navegadores (F-JAN-004), Configurações como página e na primeira execução (F-JAN-003).
- Ajuda: Sobre com autores (F-GER-009); seletor de cor geral (F-GER-010); diálogo de arquivo (F-GER-011).

### P4. Configurações sem consumidor e partida
Arquivos: `lm-gui/src/screens/settings.rs`, `lm-session/src/prefs.rs`, `lm-gui-app`.
- Preferências que a GUI grava e ninguém lê: `general.reopenLast` (F-PRJ-016, F-GER-012), `interface.tooltips`, `followCursor`, `recording.quantizeMidi`, `advanced.sanitize` (F-CFG-018, F-MIX-026 ligado?), `folders.soundfont`, pastas permitidas, opções de janela (F-CFG-010, 013..016, 018).
- Reiniciar reabrindo o projeto (F-CFG-002, F-GER-013), primeira execução, pasta de trabalho e modo portátil (F-CFG-019), variáveis de ambiente (F-GER-003), JACK em `lm-io` e na sessão (F-REC-125, F-CFG-011, depois do ALSA), JACK MIDI e CoreMIDI (F-REC-130).
- Relatório de queda com backtrace e `logs/errors.log` (F-GER-004/005); `lm-headless render` com stems, formatos, loop (F-GER-001).

### P5. Arranjo, régua e andamentos
Arquivos: `lm-gui/src/pages/composition.rs`, `pages/composition/edit.rs`, `pages/marks.rs`.
- Mapa de andamentos editável: criar/mover/remover pontos, rampas, fórmulas, mudar o andamento no cursor (F-REG-013/014).
- Seguir o cursor, parar volta ao início, arrastar o cursor, cursor vermelho ao gravar (F-REG-003/004/005/010); selecionar clipes pela régua (F-REG-008); modos do loop (F-REG-007); cor e criação de marcadores e regiões (F-REG-011/012).
- Grade proporcional e zoom lembrado (F-ARR-008/009), Ctrl+0 (F-ARR-007), criar pasta (F-ARR-010), soltar do navegador/limiar áudio longo (F-ARR-011), trazer à frente depois de abrir (F-ARR-013), fundo com linhas de compasso (F-ARR-014).
- Piano roll com a fórmula de compasso do mapa (F-NOT-013), travar na nota, tercinas 1/96 e 1/192 (F-NOT-012), strum curvo (F-NOT-006), empurrar notas com Shift+Ctrl (F-NOT-008), Alt+setas (F-NOT-009), área de transferência do sistema (F-NOT-019, F-CLP-010).

### P6. Faixas e clipes: gestos que faltam
Arquivos: `lm-gui/src/pages/composition.rs`, `pages/composition/edit.rs`, `lm-session/src/clips.rs`.
- Arrastar faixa para mover/copiar e a alça do número (F-TRK-020/029), arrastar borda para altura e largura, altura por faixa (F-TRK-001/030), clique no nome (F-TRK-027), indicador de atividade (F-TRK-028), soltar sobre a faixa (F-TRK-032), clique na linha vazia de áudio (F-TRK-033), exportar a faixa como áudio e cores (F-TRK-031).
- Clipe: mover para outra faixa (F-CLP-004), Ctrl+arrasto copia (F-CLP-005), divisão destrutiva (F-CLP-007), menu: exportar, cor, tamanho automático, ouvir camada (F-CLP-008), nome e cor editáveis (F-CLP-001/024), tamanho automático no piano roll (F-CLP-025), cortar o que sobra (F-CLP-022).
- Áudio: curvas de fade/crossfade com tensão (F-CLP-041, F-CLP-066, P-30), inverter (F-CLP-042, P-31), exportar a amostra (F-CLP-043, F-PRJ-026), normalizar (F-CLP-065), amostras na grade do padrão / instrumento de pads (F-PAD-004, P-23).

### P7. Navegador
Arquivos: `lm-gui/src/screens/browser.rs`, `lm-session/src/browser.rs`, `lm-port`.
- Categorias de plugin e de efeito (F-BRW-009/010, F-FX-003, F-FX-036), tipos reconhecidos (sf2, pat, gig, nam, ds, lv2…) (F-BRW-003), busca com frases (F-BRW-004), prévia de SoundFont, preset e MIDI (F-BRW-005), Enter e arrastar para faixa/arranjo (F-BRW-006/007), menu do arquivo (F-BRW-008), miniaturas de onda (F-BRW-011), pastas de fábrica (F-BRW-002), conteúdo de fábrica e conversor (F-BRW-012, F-PRJ-002, P-09).

### P8. Controladores e automação (I-21)
Arquivos: `lm-doc/src/schemas.rs`, `lm-compile`, `lm-render`, `lm-gui`.
- Rack de controladores, LFO controlador, Peak Controller como controlador (F-CTL-001/002/003, F-FX-023), ligar a um controlador (F-CTL-004/005), Ctrl+arrasto para ligar dois controles (F-CTL-006); automação da onda da amostra (F-AUT-009).

### P9. Painéis dos instrumentos e efeitos (editor genérico no lugar do visual próprio, I-22)
Arquivos: `lm-gui-plugins/src/panels/*`, `lm-plugins-*`.
- Escolha de arquivo/amostra e desenho de ondas: AudioFileProcessor (F-INS-001), GigPlayer (F-INS-006), PatMan (F-INS-013), Sf2 Player (F-INS-014), SlicerT com fatias (F-INS-017), Vibed (F-INS-020), Watsyn (F-INS-021), BitInvader onda do usuário (F-INS-003), AmpAndIr .nam/IR (F-FX-004).
- Medidores e gráficos: Compressor (F-FX-009), Eq (F-FX-015), LOMM (F-FX-020).
- Envelopes/LFO com forma do usuário e escala dinâmica (F-IJN-010), soltar arquivo na janela (F-IJN-004).

### P10. Plugins que não existem
- Xpressive sobre o `lm-expr` (F-INS-022), ZynAddSubFX (F-INS-023), AmplifikationLite (F-FX-006, clone físico em outro projeto), Oscilloscope, Spectrum Analyzer, Vectorscope (F-FX-022/026/029), Peak Controller (junto com P8).

### P11. Hospedagem de terceiros
Arquivos: `lm-plugin-host`, `lm-plugin-proxy`, `lm-session/src/external.rs`, `settings.rs`.
- VST2 fora do processo (F-HOST-001, F-FX-033, P-01), LADSPA fora do processo (F-FX-031, P-03, F-HOST-002), configuração de pastas de plugins (F-FX-032, F-CFG-015).

### P12. Projeto e arquivos
Arquivos: `lm-session/src/{export,midifile,folder}.rs`, `lm-gui/src/screens/{project,export}.rs`.
- Notas do projeto (F-PRJ-018), cópia da versão anterior em `backup/` (F-PRJ-010), importar MIDI com pitch bend, CC, program e exportar com banco/programa (F-PRJ-019/021), exportar clipe (F-PRJ-023), modelo padrão (F-PRJ-002).

### P13. Mixer: acabamento
Arquivos: `lm-gui/src/pages/mixing.rs`, `lm-doc`, `lm-dsp/src/channel_strip.rs`.
- Largura do canal (F-MIX-034, P-20: decidida e sem campo), botão de pré-fader visível (F-MIX-020), medidor do canal com RMS/VU/K/LUFS (F-MIX-070), os dois retornos no projeto novo (F-MIX-023).
