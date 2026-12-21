# Baseline de capturas F0 (opcao A: base estatica)

Estado: ESTAVEL para as capturas estaticas. As capturas ao vivo (medidores, take gravado, relogio de transporte)
ficam fora da baseline. Duas execucoes seguidas do conjunto estatico dao PNGs identicos (diferenca 0 em todos os
pixels, `python3 -I`).

## Como rodar
- `LM_SHOTS=<pasta> cargo test -p lm-gui --lib recording_shots -- --nocapture --test-threads=1` (debug: o teste so
  existe com `debug_assertions`; com `--release` roda 0 testes).
- Resolucao: 2560x1600 (escala 2). 15 PNGs por execucao: 8 estaticos e 7 ao vivo.

## O que mudou no harness (so teste, nenhuma mudanca no app)
`crates/lm-gui/src/tests_record.rs`, modulo `shots`: `Frozen` e um wrapper de `CorePort` que repassa todos os
metodos ao port real, exceto `telemetry()`. Ao abrir a janela, `open_frozen` guarda uma copia da telemetria com
medidores e entradas zerados e `load` = 0. A flag `Arc<AtomicBool>` e desligada logo depois da ultima captura
estatica de cada bloco (apos a 01 e apos a 05), para que as capturas ao vivo continuem como antes.

## Manifesto da baseline estatica
Pasta: `<scratchpad>/f0a-baseline` (copia de `f0a-run1`; `f0a-run2` tem os mesmos bytes).

| arquivo | sha256 | bytes | o que mostra |
|---|---|---|---|
| 01-armed-idle.png | 422da94da2325f661b69c85252b7c8e46927c3416d5b12093b1770fa4510be5f | 226594 | faixa 1 armada, parada |
| 05-loop-and-punch-set.png | 019ed849a7238c9b3f0bc005a3498e72d27b31fe9afbb06340d3f27cb5b06a36 | 228609 | laco e punch ajustados, parado |
| 10-chips-with-seconds-and-a-free-count-in.png | fe091302fa89dc65372ae7fd13eb378a424e99a6a9b0f098f7d22a3a2cd5f309 | 228159 | chips do pre-roll e da contagem |
| 11-pre-roll-popover.png | fe091302fa89dc65372ae7fd13eb378a424e99a6a9b0f098f7d22a3a2cd5f309 | 228159 | ver nota 1 |
| 12-count-in-popover.png | fe091302fa89dc65372ae7fd13eb378a424e99a6a9b0f098f7d22a3a2cd5f309 | 228159 | ver nota 1 |
| 13-arm-menu-of-an-audio-track.png | fe091302fa89dc65372ae7fd13eb378a424e99a6a9b0f098f7d22a3a2cd5f309 | 228159 | ver nota 1 |
| 14-input-menu-with-both-cards.png | fe091302fa89dc65372ae7fd13eb378a424e99a6a9b0f098f7d22a3a2cd5f309 | 228159 | ver nota 1 |
| 15-headers-with-the-devices.png | fe091302fa89dc65372ae7fd13eb378a424e99a6a9b0f098f7d22a3a2cd5f309 | 228159 | cabecalhos com os dispositivos |

Notas:
1. Em 11 a 14 o popover ou o menu NAO aparece na imagem: o quadro e o mesmo da 10 (sha256 igual). A captura e
   estavel, mas nao prova o popover nem o menu. Causa nao investigada nesta rodada (o clique simulado no offscreen
   nao abriu o menu; o quadro 13 foi conferido visualmente). Fica como item aberto para F0.
2. Em 10 a 15 o hash e o mesmo: os nomes descrevem a intencao do teste, nao o conteudo do quadro.
   quadro; os nomes descrevem a intencao do teste, nao o conteudo.

## Capturas ao vivo (excluidas da baseline; o teste continua gerando)
| arquivo | por que sai da baseline |
|---|---|
| 02-recording-1s.png | take em gravacao: o take cresce com o tempo de parede e o relogio de transporte anda |
| 03-recording-3s.png | idem (take e relogio) |
| 04a-stopped-300ms.png | take recem-parado: tamanho do take depende de quantos quadros o audio entregou |
| 04-stopped-take.png | take gravado em tempo real (conteudo depende do audio) |
| 06-count-in.png | contagem em andamento: relogio de transporte andando |
| 07-loop-recording.png | gravacao em laco com punch: take e relogio |
| 08-loop-takes-done.png | takes do laco: conteudo depende da gravacao em tempo real |

Duas execucoes destas 7 dao diferencas (de 552 a 58632 pixels por arquivo). Nao sao erro de teste; sao o
comportamento de gravacao em tempo real.

## Verificacao
- Execucoes: `f0a-run1` e `f0a-run2` (mesmo comando). Estaticos: 8 de 8 identicos. Ao vivo: 7 de 7 diferentes.
- Working tree compartilhada: ha outras mudancas em andamento no repositorio (ver `git status`); a baseline vale
  para o estado do working tree em 19/12, com a mudanca em `tests_record.rs` que troca o text system por
  `crate::tests::shots_text_system()`.

## Caminho para cobrir o ao vivo (nao feito)
Relogio de audio simulado no lm-session (ou modo offline por quadro) e o que faria o take ser estatico. E mudanca
de app, fora de F0 nesta opcao.
