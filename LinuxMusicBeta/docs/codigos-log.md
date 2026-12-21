# Codigos do log de fluxo (`logs/flow.log`)

Linha: `<segundos>.<ms> [LM:<codigo>] <texto>`, no maximo 160 caracteres. Escrita so em eventos (inicio, fim, falha), nunca por quadro, por bloco de audio ou no laco de pump. Rotacao: `flow.log.1` ao passar de 1 MiB (mesma regra de `errors.log`). Sem `lm_base::trace::set_file` (testes) a linha e descartada. Funcao: `lm_base::trace::line(codigo, texto)` em `crates/lm-base/src/trace.rs`.

Prefixos: IMP importacao, PRJ projeto, TRK trilhas, UI acoes do usuario, SRV servidor e remoto, ERR erros, CFG preferencias.

| Codigo | Arquivo:linha | Significado |
|---|---|---|
| UI-001 | crates/lm-gui-app/src/main.rs:236 | inicio do programa |
| UI-010 | crates/lm-session/src/port.rs:876 | acao executada pela sessao (menu, atalho, remoto): id= |
| UI-020 | crates/lm-gui/src/core.rs:438 | acao de projeto segurada, pergunta antes de fechar (askBeforeClosing) |
| UI-030 | crates/lm-gui/src/workspace.rs:750 | tela aberta ou fechada: screen= |
| CFG-010 | crates/lm-session/src/session.rs:657 | dispositivo de audio escolhido nao abriu, sessao no Dummy: wanted= reason= |
| CFG-001 | crates/lm-session/src/port.rs:1006 | preferencia gravada: path= (so o caminho, nao o valor) |
| ERR-001 | crates/lm-gui/src/core.rs:415 | erro mostrado ao usuario (Core::fail): key= |
| ERR-002 | crates/lm-gui/src/servers.rs:202 | lista de servidores nao gravada: key= |
| ERR-002 | crates/lm-gui/src/servers.rs:498 | lista de servidores nao gravada ao escolher servidor: key= |
| IMP-010 | crates/lm-gui/src/screens/files.rs:317 | importacao de audio iniciada: file= server= |
| IMP-012 | crates/lm-gui/src/screens/files.rs:377 | duracao do audio conhecida: samples= |
| IMP-013 | crates/lm-gui/src/screens/files.rs:324 | importacao recusada pelo porto (ja mostrada como ERR-001) |
| IMP-016 | crates/lm-gui/src/screens/files.rs:343 | importacao falhou na espera da operacao (ver ERR-001 para o motivo) |
| IMP-014 | crates/lm-gui/src/screens/files.rs:394 | espera da duracao desistiu apos o prazo (io.import.length_timeout) |
| IMP-015 | crates/lm-gui/src/screens/files.rs:386 | duracao falhou (erro de picos) |
| IMP-023 | crates/lm-gui/src/screens/files.rs:245 | fim do lote do cliente: n= noticed= (arquivos recusados com aviso) |
| IMP-024 | crates/lm-gui/src/screens/files.rs:264 | arquivo do lote recusado com aviso: file= key= (io.import.missing/is_folder/unsupported) |
| IMP-030 | crates/lm-gui/src/screens/files.rs:395 | resultado tardio da importacao descartado porque o item sumiu (desfazer): file= result= |
| IMP-020 | crates/lm-gui/src/screens/files.rs:216 | lote de importacao do cliente: n= |
| IMP-021 | crates/lm-gui/src/screens/files.rs:246 | lote de importacao do servidor (biblioteca): n= |
| IMP-022 | crates/lm-gui/src/screens/files.rs:222 | MIDI enviado para importacao: file= |
| PRJ-010 | crates/lm-session/src/session.rs:2594 | abertura de projeto iniciada: folder= (so o nome da pasta) |
| PRJ-020 | crates/lm-session/src/session.rs:2399 | salvar projeto iniciado |
| PRJ-021 | crates/lm-session/src/session.rs:2402 | projeto salvo |
| PRJ-022 | crates/lm-session/src/session.rs:2403 | salvar projeto falhou: key= |
| TRK-001 | crates/lm-gui/src/screens/files.rs:421 | trilha de audio criada: name= index= samples= |
| TRK-010 | crates/lm-gui/src/core.rs:454 | gesto de edicao iniciado: label= (so no inicio do arrasto, nao por movimento) |
| TRK-011 | crates/lm-gui/src/core.rs:464 | gesto de edicao confirmado |
| TRK-012 | crates/lm-gui/src/core.rs:469 | gesto de edicao cancelado |
| SRV-001 | crates/lm-headless/src/main.rs:401 | servidor sem interface iniciado: cmd= |
| SRV-002 | crates/lm-gui/src/servers.rs:496 | servidor escolhido pelo usuario: name= (local quando nenhum) |
| SRV-010 | crates/lm-remote/src/client.rs:759 | conexao do cliente iniciada |
| SRV-011 | crates/lm-remote/src/client.rs:762 | conexao do cliente ok |
| SRV-012 | crates/lm-remote/src/client.rs:763 | conexao do cliente falhou: key= |
| SRV-013 | crates/lm-remote/src/client.rs:871 | desconexao pedida pelo cliente |
| SRV-020 | crates/lm-remote/src/server.rs:1590 | pedido remoto de projeto (abrir, novo, salvar como): t= |
| SRV-020 | crates/lm-remote/src/server.rs:1603 | pedido remoto de salvar ou fechar projeto: t= |
| SRV-030 | crates/lm-remote/src/server.rs:852 | cliente remoto pronto (hello aceito): mode= |
| SRV-031 | crates/lm-remote/src/server.rs:732 | cliente remoto desconectado |
| SRV-040 | crates/lm-gui-app/src/main.rs:317 | servidor local: verificando ou iniciando (replace=) |
| SRV-041 | crates/lm-gui-app/src/main.rs:320 | servidor local pronto: tempo em ms |
