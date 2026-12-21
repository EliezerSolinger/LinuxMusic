# Progresso do nucleo GL independente: F3 (backend GL offscreen)

Data: 19/12. Fase F3 de `docs/plano-nucleo-gl-independente.md`. Escopo: backend GL 3.3 sem gpui que desenha a cena
do nucleo (`vendor/lm-gl-core`) em um contexto EGL surfaceless e le o resultado em RGBA8. F1 e F2 em
`docs/progresso-nucleo-gl-independente-f1.md` e `-f2.md`. Decisoes de cada passo em `docs/decisoes-automaticas.md`
(entradas de 19/12 com "F3").

## O que foi feito

Crate novo: `vendor/lm-gl-core-gl/` (biblioteca `lm_gl_core_gl`), com `[workspace]` proprio, fora do workspace
raiz. Dependencias: `lm-gl-core` (path), `glow` 0.17, `khronos-egl` 6, `etagere` 0.2, `anyhow`. Sem gpui e sem
raw-window-handle.

- `src/egl.rs`: contexto OpenGL 3.3 core em EGL surfaceless (Mesa); pbuffer 1x1 como alternativa. Mesma sequencia
  de `EglContext::new_headless` em `vendor/lm-gl-renderer/src/egl.rs`, sem o caminho de janela X11.
- `src/atlas.rs`: `GlAtlas` implementa `lm_gl_core::Atlas`. Alocacao com etagere (`BucketedAtlasAllocator`), uma
  lista de texturas por tipo (monocromatico e colorido), upload pendente e `flush` que cria as texturas GL e copia
  os pixels. A parte de alocacao nao usa GL e e testada sem contexto.
- `src/pack.rs`: converte cada primitiva do nucleo nas mesmas palavras de 32 bits das structs gpui (Quad 160 bytes,
  Shadow 112, Underline 64, MonoSprite 112, PolySprite 96; vertice de path 20 bytes; registro de path 96). Os
  shaders leem esses bytes sem mudanca.
- `src/renderer.rs`: `GlCoreRenderer`. Mesmas passagens e a mesma ordem de lotes do renderer gpui (`Scene::batches`
  do nucleo, que segue a regra de `vendor/gpui-pre/src/scene.rs`). Quads, sombras, sublinhados, sprites mono e
  poly, e paths por lote com o rasterizador por fragmento de `path_raster.glsl` (sem MSAA). Leitura do framebuffer
  em RGBA8, de cima para baixo.
- `src/shaders/*.glsl`: copia dos shaders de `vendor/lm-gl-renderer/src/shaders`. Originais nao alterados. Unica
  mudanca na copia: `hsla_to_rgba` do `common.glsl` vira passagem, porque o nucleo entrega cores RGBA (a conversao
  HSLA -> RGBA e feita no CPU pelo adaptador). A funcao original fica no arquivo, sem uso.

Nada foi alterado em `vendor/lm-gl-core`, no app, em `lm-gl-renderer` (biblioteca), em `vendor/gpui-pre`, nas
ferramentas CLAP, em `crates/lm-dsp`, nem nos `Cargo.toml`/`Cargo.lock` da raiz.

Mudancas em `vendor/lm-gl-renderer` (teste, nao biblioteca):
- `examples/core_parity.rs` (novo): o teste de paridade (abaixo).
- `Cargo.toml`: dependencias de desenvolvimento por path (`lm-gl-core`, `lm-gl-core-gl`). O `Cargo.lock` do crate
  ganhou os dois pacotes path.

## Paridade (F5, primeira versao)

Cena: a mesma de `examples/common/scene.rs` (900x560, uma de cada primitiva, com tiles de glifo SVG e imagem).
O exemplo desenha com o renderer gpui offscreen (`GlRenderer::render_to_image`) e com `GlCoreRenderer`, depois de
converter a cena gpui para o nucleo. Comparacao pixel a pixel nos quatro canais.

Comando: `cargo run --release --example core_parity <pasta>` em `vendor/lm-gl-renderer`.

| cena | pixels diferentes | maior diferenca de canal |
|---|---|---|
| completa | 0 | 0 |
| so quads | 0 | 0 |
| so sombras | 0 | 0 (fundo preto: nada aparece; ver a linha seguinte) |
| sombras sobre o fundo da pagina | 0 | 0 |
| so sublinhados | 0 | 0 |
| so sprites monocromaticos | 0 | 0 |
| so sprites coloridos | 0 | 0 |
| so paths | 0 | 0 |

Pixels acesos (nao pretos) do lado gpui e do lado do nucleo sao iguais em cada cena (paths: 11884; mono: 7453;
poly: 15424; sublinhados: 997). Controle negativo com `CORE_PARITY_PERTURB=1` (uma cor do lado do nucleo muda em
0,002): 12167 pixels diferentes, maior diferenca 1. A comparacao enxerga diferenca de um nivel de cor.

Sobre os 298 pixels de paths citados em `docs/progresso-renderizador-gl33.md`: essa comparacao foi feita contra a
versao anterior do renderer (`orig.ppm`), antes de os paths passarem a ser desenhados direto no quadro. Contra o
renderer atual, a diferenca dos paths e 0. O quadro completo do renderer gpui tambem e igual ao `offscreen` do
exemplo original (mesmo PPM, 900x560).

## Testes

- `lm-gl-core`: 33 passam (sem mudanca).
- `lm-gl-core-gl`: 19 passam. 14 unitarios (atlas sem GL: mesma chave, posicoes sem sobreposicao, tipos separados,
  tamanhos invalidos, upload com tamanho errado, remocao com reuso de textura, versao, subpixel recusado; pacote:
  tamanhos das primitivas e deslocamentos lidos pelos shaders, fundo solido e gradiente, caminhos). 5 com GL
  (`tests/offscreen.rs`: fundo vazio preto opaco, quad com cor exata e fora dele preto, quad arredondado com sombra,
  dois quadros seguidos iguais, tamanhos invalidos viram erro).
- `cargo tree -p lm-gl-core-gl -e normal`: sem gpui (0 linhas com gpui). `cargo tree -p lm-gl-core`: sem gpui.

## Limites e o que falta

- Subpixel (texto com dual-source): o nucleo nao tem textura subpixel; `GlAtlas::allocate` dá panic com chave
  subpixel. O renderer atual tambem nao desenha esse caso, entao a paridade nao cobre.
- Superficies (`PaintSurface`) nao existem no nucleo.
- Culling, `BoundsTree` e pilhas de camadas do gpui nao foram portados (o nucleo recebe a lista pronta).
- Hash de cena que pula quadros iguais, contexto perdido e `recover`, e a janela X11: continuam no renderer gpui.
- Gamma e contraste fixos (1.8 e 1.0); as variaveis de ambiente nao sao lidas aqui.
- Mapeamento de tiles no exemplo e por tipo (a cena tem um tile de cada). O adaptador precisa do mapeamento real
  por chave.

Falta para F4 (adaptador gpui): converter `gpui::Scene` para `lm_gl_core::Scene` no `lm-gl-renderer` (o exemplo ja
prova a conversao, mas le campos privados de `gpui::Background` e `PaddedBool32` por `transmute`; o certo e um
acessor no gpui-pre ou um conversor com a mesma leitura); implementar `gpui::PlatformAtlas` delegando ao
`GlAtlas` do nucleo (chaves gpui -> `AtlasKey`); manter a janela, a superficie EGL com visual e o caminho de
`recover`; manter `GpuSpecs`; e medir o custo da conversao com `LM-GL-STATS`.

Falta para F9 (painel do plugin): a janela de plugin precisa de F7 (contexto X11 com visual, sem depender do
host); o texto precisa de F8 (rasterizador de glifos para `AtlasKey::Glyph`); e os painéis precisam ser reescritos
como pintores sobre o nucleo. O backend desenha so offscreen, entao a saida do plugin depende de F7.
