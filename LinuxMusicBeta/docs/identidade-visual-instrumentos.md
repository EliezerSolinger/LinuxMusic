# Identidade visual dos instrumentos

Auditoria de 15/12: cada instrumento que o usuário pode adicionar (o explorador de instrumentos; efeitos de nota
excluídos) quanto a (a) rosto próprio na janela do instrumento, (b) figura própria no cartão do explorador, (c) identidade
reconhecível. "Antes" é o estado no início da auditoria; "Agora" é o estado depois deste trabalho.

Os instrumentos de teste (`testsine`, `modeling-test`) ficam fora do explorador (`lm-session::categories::HIDDEN` e
`HIDDEN` do `effect_picker`).

## Por que o Baixo LM "não aparecia"

O rosto existia e estava registrado, mas a janela do instrumento fica numa doca à direita de cerca de 600 px, e o painel
tem 1000 x 708 px fixos: aparecia só o começo (a mão do braço), cortado à direita, sem as opções. A janela agora mede a
largura que tem e o painel se desenha na escala que cabe (o `zoom` do `PluginPanel`, que leva o mouse para onde os
controles estão desenhados). Teste: `the_baixo_lm_window_shows_its_face_whole_and_is_idle` (o rosto cabe na janela e
a janela parada não redesenha). O cartão também não tinha figura: só os painéis de unidade de rack ou com arte de fundo
tinham.

## Tabela

| Instrumento | Rosto (janela) | Cartão (antes) | Cartão (agora) | Identidade |
|---|---|---|---|---|
| Voz analógica (`cmtanalogue`) | `panels/cmtanalogue.rs`, VA-77 "Monovox" de maker inventado | genérico | figura do rosto | própria |
| LB302 | `panels/lb302.rs`, arte do legado | figura | figura | legado (I-22) |
| Monstro | `panels/monstro.rs`, arte do legado | figura | figura | legado |
| TripleOscillator | `panels/tripleoscillator.rs`, arte do legado | figura | figura | legado |
| BitInvader | `panels/bitinvader.rs`, arte do legado | figura | figura | legado |
| Voz de modulação de fase (`cmtphasemod`) | `panels/cmtphasemod.rs`, OX-6 "Phasor" | genérico | figura do rosto | própria |
| Organic | `panels/organic.rs`, arte do legado | figura | figura | legado |
| Watsyn | `panels/watsyn.rs`, arte do legado | figura | figura | legado |
| Xpressive | `panels/xpressive.rs`, arte do legado | figura | figura | legado |
| **ZynAddSubFX** (`zyn`) | **novo** `zynface/` (ver abaixo) | **sem rosto** (editor genérico), genérico | figura do rosto simples | própria (aprovada, mockup 02/12) |
| Órgão (`cmtorgan`) | `panels/cmtorgan.rs`, console de órgão de dois manuais | genérico | figura do rosto | própria |
| Caos (`chaososc`) | `panels/chaososc.rs`, laboratório analógico Veyra, tela de fósforo | genérico | figura do rosto | própria |
| Sampler: SF2, SFZ, GIG, PAT, áudio, pads e os kits AVL e de bateria eletrônica | `panels/sampler.rs` (um painel; a vista depende da fonte) | genérico | face do Sampler na fonte do cartão | do Sampler; ver "O que não é perfeito" |
| SlicerT | `panels/slicert.rs`, arte do legado | genérico | figura do rosto | legado |
| Kicker | `panels/kicker.rs`, arte do legado | figura | figura | legado |
| Syn Drum (`syndrum`) | `panels/syndrum.rs`, módulo de bateria eletrônica dos anos 70 | genérico | figura do rosto | própria |
| FreeBoy | `panels/freeboy.rs`, arte do legado | figura | figura | legado |
| Nes | `panels/nes.rs` | figura | figura | legado |
| Opulenz | `panels/opulenz.rs` | figura | figura | legado |
| Sid | `panels/sid.rs` | figura | figura | legado |
| Sfxr | `panels/sfxr.rs` | figura | figura | legado |
| Mallets | `panels/mallets.rs` | figura | figura | legado |
| Vibed | `panels/vibed.rs` | figura | figura | legado |
| **Baixo LM** (`baixo-lm`) | `panels/baixo_lm.rs`: o desenho do baixo escolhido e as opções | genérico; rosto cortado na janela | figura do rosto; rosto inteiro na janela | própria (aprovada) |

Nenhum instrumento fica com "lista de parâmetros genérica": todos têm rosto próprio e figura no cartão. Os testes
`every_instrument_of_the_explorer_has_a_face_and_a_card_picture` (lm-gui) e `every_faceplate_draws` (lm-gui-plugins)
guardam isso.

## O que mudou nos cartões

`thumbs::render` desenha agora qualquer painel (o fundo, os controles no valor padrão, e os textos fixos com a fonte de
traço do kit, em maiúsculas), não só unidades de rack e painéis com arte. As maneiras de começar o Sampler usam a face
do Sampler na sua fonte (`thumbs::render_with`, campos `format` e `kit`). O ZynAddSubFX desenha o próprio rosto
(`zynface::thumb`).

## ZynAddSubFX

`crates/lm-gui-plugins/src/zynface/`: chassi laranja de sintetizador de hardware, display OLED central, oito macros
mais volume e pan, teclas de preset e banco, BUSCAR (abre o navegador de presets) e EDITAR, que abre o editor com seis
abas ligadas ao estado real do plugin (`plugin:zyn`, caminho pontilhado `items.0.add.voices.2...`):

* ADD: as oito vozes (liga/desliga por LED), onda (soma das harmônicas) e as 64 harmônicas (arraste para desenhar),
  envelope de amplitude da voz, unissono, oscilador, modulação entre vozes, amplitude, afinação, LFO e filtro da voz.
* SUB: as 64 harmônicas e a banda de cada uma, banda, estágios, início, estéreo, afinação, velocidade no filtro.
* PAD: modo, perfil (forma e parâmetros), qualidade, amplitude, afinação, ressonância. A construção das tabelas aparece
  no display (spinner, progresso, mensagem de que o som anterior continua) a partir do `loading(Target::Node)` do
  porto, com CANCELAR quando a operação aceita.
* ENVELOPES · LFO: de cada dono (ADD global, voz, SUB, PAD) e tipo (amplitude, frequência, banda, filtro): ADSR ou
  livre (pontos arrastáveis), modos, LFO com as sete formas.
* FILTROS: resposta do filtro desenhada, categoria (analógico, formante, variável de estado), tipo, corte, Q, estágios,
  seguir tecla, ganho, e os controles de formantes.
* EFEITOS: três posições, nove tipos, rota, bypass, preset e os parâmetros do tipo.

Tudo que gira também é mapeável por MIDI (botão direito abre o vínculo; o alvo é o parâmetro ou o campo com o caminho
no estado) e cada gesto é um passo de desfazer.

## O que não é perfeito

* O Sampler sem arquivo carregado é um painel escuro e vazio por natureza: o que o distingue no cartão é a fonte e o
  nome da variante.
* No cartão, a fonte de traço não tem "·" nem "–" e escreve em maiúsculas; a janela usa o texto do sistema.
* O ZynAddSubFX não edita ainda: nomes e alvos das macros, vogais dos filtros de formantes (só o número, a lentidão,
  a clareza e a faixa), kit de mais de oito itens (as teclas mostram os oito primeiros), PAD em modo de perfil
  personalizado, funções-base customizadas e a ressonância desenhada. A curva de resposta do filtro e a onda são a
  forma do que os controles pedem (protótipo analógico; soma das harmônicas), não o som.
* O preset de BANCO é uma página de dezesseis presets da lista de presets do instrumento.
