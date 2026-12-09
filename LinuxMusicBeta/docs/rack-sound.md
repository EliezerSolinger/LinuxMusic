# O som dos aparelhos do rack

Cada efeito do programa tem um frontal de rack (docs/rack-faces.md) que promete um aparelho: uma época, um tipo de
circuito, um fabricante imaginário. Este guia é de quem faz o **som** corresponder ao frontal. Não existem projetos
antigos a preservar: o efeito passa a soar como o aparelho, sem modo "original".

- As peças: `crates/lm-dsp/src/character.rs` (leia o cabeçalho e as assinaturas públicas).
- Os modelos, para ler antes de começar: `crates/lm-plugins-effects/src/bass_booster.rs` (analógico: transformador
  de entrada, o algoritmo, estágio de válvula na saída, chiado e zumbido) e `src/delay.rs` (digital: estágio de
  entrada, conversores no caminho da memória e da realimentação, leitura interpolada no lugar do algoritmo antigo
  que dava degraus), com os testes `tests/bass_booster.rs` e `tests/delay.rs`.
- As medições para os testes: `crates/lm-plugins-effects/tests/measure/mod.rs`.

## 1. O princípio

Um aparelho real é o seu **caminho de sinal**, não um algoritmo com um filtro de cor na saída. Pense onde cada peça
fica e o que passa por ela:

- o que o sinal encontra ao entrar (transformador, amp op, válvula) satura quando a entrada vem quente;
- o que fica **dentro** do laço de realimentação age de novo a cada volta (as repetições de um eco digital passam
  outra vez pelos conversores; as de um eco analógico perdem agudo e ganham ruído);
- o que fica na saída colore o resultado inteiro e segura o nível quando o efeito empurra;
- o ruído próprio existe com ou sem sinal, e o do caminho ruidoso (fita, linha de baldes) respira com o compander.

Antes de escrever, defina o circuito do seu aparelho em uma frase por estágio, com números, como fazem os cabeçalhos
dos dois modelos.

## 2. O que não muda

- A **função** do efeito e os seus **parâmetros**: mesmas chaves, faixas, padrões, unidades e campos. Nada de
  parâmetro novo, nada de mudar esquema ou versão de estado.
- A calibração: 0 VU = +4 dBu = −18 dBFS (`character::NOMINAL` é o pico dessa senoide). Com os controles no padrão e
  sinal em 0 VU, o aparelho fica perto do ganho que o algoritmo já tinha (±1 dB), salvo se a função dele for outra.
- **Instrumentos de medição** (`oscilloscope`, `spectrumanalyzer`, `vectorscope`) não colorem: o áudio passa
  intacto, bit a bit. Para eles o trabalho é só conferir bugs e a correção do que publicam para a tela.

## 3. Quanto de caráter

Sutil no nível nominal, crescente quando empurrado. Faixas de referência (escolha dentro delas pelo seu aparelho):

| Tipo de aparelho | Distorção em 0 VU | Margem até o corte | Ruído próprio | Banda |
|---|---|---|---|---|
| Válvula, anos 50-60 | 0,2 a 1 %, 2º harmônico | 14 a 18 dB | −84 a −76 dBFS, com zumbido | 25 Hz a 15-18 kHz |
| Transistor/amp op, anos 70 | 0,02 a 0,2 %, 3º harmônico | 18 a 22 dB | −92 a −84 dBFS | 15 Hz a 20 kHz |
| Linha de baldes (BBD) | 0,3 a 1,5 % | 6 a 12 dB | −75 a −62 dBFS, respirando | agudos até 3-10 kHz no atraso |
| Digital, início dos anos 80 | ruído de quantização | fundo de escala | 12 bits, relógio de 20 a 32 kHz | até 0,45 × relógio |
| Digital, fim dos 80 / anos 90 | idem | fundo de escala | 16 bits, 40 a 48 kHz; 18-20 bits depois | até 18-20 kHz |
| Moderno / boutique / masterização | quase nada (< 0,02 %) | 20 dB ou mais | −96 a −90 dBFS | plana |
| Pedal / distorção | o que a função pede | 0 a 6 dB | −80 a −70 dBFS | conforme o circuito |

O caráter tem que ser **mensurável**: se você diz "válvula", o segundo harmônico lidera; se diz "16 bits", o resíduo
é o de 16 bits.

## 4. Bugs e algoritmos melhores

Audite o algoritmo do seu efeito e conserte o que for defeito real, com o algoritmo certo:

- degraus e estalos quando um controle ou um LFO se move (leitura de atraso sem interpolação, coeficiente trocado
  de uma vez): interpole, deslize;
- rebatimento (aliasing) de não linearidades e de reduções de taxa não intencionais: sobreamostre (`Stage` já
  trabalha em 2×; veja `lm_dsp::oversampling`);
- instabilidade, estouro ou NaN nos extremos dos controles; realimentação sem teto;
- desvio de DC, denormais, estalo no reset, comportamento errado em um canal (mono);
- medição/tela que não corresponde ao sinal.

O conserto mora no **seu arquivo de plugin**: você pode deixar de usar o núcleo de `lm-dsp` e escrever ali o
algoritmo melhor (como o `delay.rs` fez). Não edite `lm-dsp`; se o defeito é do núcleo, descreva-o no relatório.

Notas de quem já fez:

- Cada `character::Stage` atrasa o sinal (a sobreamostragem): cerca de 3,5 amostras de atraso de grupo nos graves,
  8 amostras até o pico de um impulso. Meça no seu caso. Num laço curto ou num atraso de milissegundos, desconte
  isso do atraso; onde a latência pesa e o sinal fica longe do corte, use a curva direto (`Colour::shape`) sem
  sobreamostrar; se o seco e o molhado se misturam fora do aparelho, informe em `latency()`.
- O `Converter` corta em fundo de escala: um aparelho digital corta o sinal que entra acima de 0 dBFS, como o real.
- Um controle de mistura (seco/molhado) dentro do aparelho precisa do seco passando pelos mesmos filtros do
  molhado, para os dois ficarem em fase.
- Arquivos temporários: use uma pasta só sua (`<scratch>/<plugin>/`), nunca nomes soltos na pasta comum. Dois
  engenheiros com o mesmo nome de arquivo já escreveram um por cima do outro.
- `rustfmt` num arquivo de teste também reformata `tests/measure/mod.rs` (por causa do `mod measure;`): desfaça.
- Dentro de um compander, o expansor dobra em dB qualquer perda que houver entre as duas metades: um filtro ali
  precisa de corte mais alto do que a resposta que você quer.
- `Converter::with_hold` tem relógio fixo na construção; para um relógio que segue um knob, escreva o amostrador no
  seu arquivo (veja `bitcrush.rs`).
- Para testar uma mudança de controle no meio do som: `measure::render_with(..., &[measure::change(d, "chave",
  valor, quadro)])`.
- O ferro de um transformador satura mais nos graves (o fluxo cresce quando a frequência cai): o `Stage` não tem
  memória, então levante os graves antes dele e devolva depois (veja o transformador de saída em `compressor.rs`).
- Não rode formatador no crate inteiro: só nos seus arquivos.

## 5. Regras de tempo real (os testes de contrato cobram)

- Nada de alocação, trava ou espera em `process`: tudo que for preciso, para qualquer valor de qualquer parâmetro, é
  alocado na construção.
- O mesmo resultado para qualquer tamanho de bloco; o ruído vem de semente fixa por instância (veja como os modelos
  semeiam o `Hiss`).
- `reset` limpa o som (linhas de atraso, memórias de filtro, envelopes); `adopt` leva o som do antecessor (troque
  **todo** estado novo que você criou, como nos modelos).
- O mono é do `EffectProcessor` (um sinal nos dois lados, saída = média): não trate canais você mesmo.
- Se o seu algoritmo passar a atrasar o sinal seco, informe em `latency()`.

## 6. Os testes

Reescreva `crates/lm-plugins-effects/tests/<arquivo>.rs`: mantenha a linha `lm_plugin::contract_tests!(...)`, tire
os testes de comparação com o legado (`mod common`, `run`, `nulls`: o som mudou de propósito) e ponha os do
aparelho, com `mod measure;`. O mínimo:

1. a função continua funcionando (o booster reforça os graves, o delay atrasa no tempo pedido);
2. o caráter, em números: harmônico dominante e quantidade em 0 VU e empurrado; ruído próprio; banda;
3. o defeito consertado, com um teste que falharia no algoritmo antigo;
4. os extremos: todos os controles no máximo, sinal 20 dB acima de 0 VU, em 1 e 2 canais: `measure::sane`.

Ferramentas de `measure`: `render(d, canais, params, Signal, quadros)`, `Signal::nominal(hz)`, `Signal::at(hz, dB)`,
`Signal::SILENCE`, `tone`, `rms`, `db`, `harmonics`, `residue_dbfs`, `gain_db`, `noise_dbfs`, `sane`.

Rode sempre com o diretório de build compartilhado (o disco está quase cheio):

```
CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl cargo test -p lm-plugins-effects --test <arquivo>
```

Se a compilação falhar num arquivo que não é seu, espere meio minuto e rode de novo: há outros trabalhando na mesma
árvore.

## 7. O que você toca

Só os arquivos do seu efeito: `crates/lm-plugins-effects/src/<arquivo>.rs`, `crates/lm-plugins-effects/tests/
<arquivo>.rs` e, se o frontal precisar acompanhar (um medidor que agora existe, uma legenda que ficou errada), o seu
`crates/lm-gui-plugins/src/panels/rack/<plugin>.rs`. Nada em `lm-dsp`, `effect.rs`, `tests/common`, `tests/measure`,
registros ou arquivos de outros efeitos. Sem commit. Atualize o comentário de cabeçalho do arquivo do plugin com o
caminho de sinal do aparelho e os seus números.

## 8. O caráter sonoro de cada aparelho

O mesmo caráter do frontal (tabela de docs/rack-faces.md). Dentro dele, a criatividade é sua: pesquise como
aparelhos reais daquele tipo são construídos e por que soam como soam, e traga isso.

| Plugin | Arquivo | O aparelho soa como |
|---|---|---|
| `bassbooster` (modelo) | `bass_booster.rs` | Caixa valvulada de broadcast: transformador, triodo na saída, chiado e zumbido |
| `deesser` (feito) | `deesser.rs` | De-esser de estúdio dos anos 80: filtro dinâmico na faixa de cima, amp op limpo |
| `flanger`, `bitcrush`, `compressor`, `amplifier`, `crossovereq`, `dispersion`, `dualfilter`, `dynamicsprocessor`, `eq`, `frequencyshifter`, `granularpitchshifter`, `lomm` (feitos) | | Veja os cabeçalhos dos arquivos |
| `delay` (modelo) | `delay.rs` | Delay digital de 16 bits: conversores no laço, relógio que desliza |
| `amplifier` | `amplifier.rs` | Amplificador de linha militar anos 60: transformadores na entrada e na saída, válvula, banda de comunicação larga mas não hi-fi |
| `bitcrush` | `bitcrush.rs` | Sampler de 12 bits dos anos 80: amostragem com retenção audível, filtros de reconstrução imperfeitos |
| `compressor` | `compressor.rs` | Compressor de estúdio anos 70: célula de ganho que distorce mais quanto mais reduz, estágio de saída com transformador |
| `crossovereq` | `crossover_eq.rs` | Crossover ativo de PA: amp ops limpos, margem grande, quase sem cor |
| `dispersion` | `dispersion.rs` | Boutique moderno: limpo, ruído baixíssimo |
| `dualfilter` | `dual_filter.rs` | Filtros de sintetizador anos 70: a ressonância satura e comprime, o filtro "canta" quando empurrado |
| `dynamicsprocessor` | `dynamics_processor.rs` | Processador digital anos 90: 18-20 bits, limpo, detector sem serrilhado |
| `eq` | `eq.rs` | Paramétrico digital dos anos 90: limpo, filtros sem deformar perto de Nyquist |
| `flanger` | `flanger.rs` | Flanger analógico de linha de baldes: compander, agudos limitados no atraso, ruído que respira |
| `frequencyshifter` | `frequency_shifter.rs` | Instrumento de laboratório híbrido: limpo e preciso, sem vazamento da portadora |
| `granularpitchshifter` | `granular_pitch_shifter.rs` | Harmonizador digital anos 90: 16 bits, emendas de grão sem estalo |
| `lomm` | `lomm.rs` | Compressor multibanda de masterização: transparente, crossover que soma plano |
| `multitapecho` | `multitap_echo.rs` | Eco digital multitap do fim dos 80: 16 bits, repetições que escurecem |
| `reverbsc` | `reverb_sc.rs` | Reverb digital dos 80: 16 bits a ~32 kHz, cauda granulada e escura no fim |
| `slewdistortion` | `slew_distortion.rs` | Distorção boutique: estágios que saturam de verdade, sem rebatimento |
| `stereoenhancer` | `stereo_enhancer.rs` | Utilitário a amp op: limpo |
| `stereomatrix` | `stereo_matrix.rs` | Matriz de broadcast com transformadores: somas e diferenças no ferro |
| `waveshaper` | `wave_shaper.rs` | Saturador híbrido: a curva sem rebatimento, estágio de saída a transistor |
| `oscilloscope`, `spectrumanalyzer`, `vectorscope` | `oscilloscope.rs`, `spectrum_analyzer.rs`, `vectorscope.rs` | Instrumentos de medição: não colorem (seção 2) |
| `ampandir` | `crates/lm-plugins-ampandir` | Pré de guitarra: estágio de entrada de alta impedância e o que o modelo neural e o IR não cobrem |
