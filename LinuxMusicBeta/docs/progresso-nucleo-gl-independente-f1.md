# Progresso do nucleo GL independente: F1 (tipos de primitivas)

Data: 19/12. Fase F1 de `docs/plano-nucleo-gl-independente.md`. Escopo: so o crate novo com os tipos, a cena
com a regra de lotes e o contrato de atlas, e os testes. Nao usado ainda por nada.

## Layout escolhido

- Crate: `vendor/lm-gl-core/` (biblioteca `lm_gl_core`), sem dependencias externas.
- Fora do workspace: tem `[workspace]` proprio no `Cargo.toml`, como `tools/clap-strip`. O `Cargo.toml` raiz
  e o `Cargo.lock` raiz nao foram alterados. `vendor/` ja esta em `exclude` do workspace, entao nao foi preciso
  mudar `members`.
- Lock proprio em `vendor/lm-gl-core/Cargo.lock` (gerado pelo cargo, sem dependencias).
- Modulos: `geom.rs` (geometria e cor), `background.rs` (preenchimento), `primitives.rs` (primitivas e
  sprites), `atlas.rs` (contrato de atlas), `scene.rs` (cena e lotes), `lib.rs` (reexports e testes do
  contrato de atlas e da geometria).
- Sem `unsafe` (`#![forbid(unsafe_code)]`). Os tipos sao `f32`/`i32`/`u32` simples, sem `repr(C)`: o layout
  de GPU (bytes dos VBOs) fica para F3, num modulo de empacotamento do backend.

## Tipos (28 tipos publicos, 1 alias e 1 trait)

Geometria e cor (`geom.rs`):
- `Point`, `Size`: par de f32 (posicao e dimensao).
- `Bounds`: retangulo (origem e tamanho), com `intersect` e `is_empty`.
- `Corners`: raios dos quatro cantos (horario, a partir do superior esquerdo).
- `Edges`: valores por lado (bordas, recuos).
- `Rgba`: cor linear, nao premultiplicada por padrao; `premultiplied()` converte.
- `ContentMask`: retangulo de recorte de uma primitiva.

Preenchimento (`background.rs`):
- `ColorStop`: cor e posicao (0 a 1) de uma parada de gradiente.
- `Background`: solido (`Solid`) ou gradiente linear de duas paradas (`LinearGradient`).

Primitivas (`primitives.rs`):
- `DrawOrder` (alias de u32): ordem de pintura; menor desenha antes.
- `BorderStyle`: solido ou tracejado da borda de um quad.
- `Quad`: retangulo arredondado com preenchimento e borda.
- `Shadow`: sombra desfocada (sigma do desfoque), externa ou interna.
- `Underline`: linha horizontal, reta ou ondulada.
- `PathVertex`: vertice de path (posicao e coordenada s,t de Loop-Blinn, com recorte).
- `Path`: lista de vertices com um preenchimento.
- `TransformationMatrix`: parte linear 2x2 e translacao de um sprite (padrao: identidade).
- `MonoSprite`: glifo ou icone de atlas monocromatico, com cor que multiplica a cobertura.
- `PolySprite`: imagem de atlas colorido, com opacidade e opcao de escala de cinza.

Atlas (`atlas.rs`):
- `TextureKind`: monocromatico (1 byte por texel) ou colorido (4 bytes).
- `AtlasTextureId`: indice e tipo de uma textura do atlas.
- `TileId`: identidade do tile dentro da textura.
- `TileRect`: retangulo inteiro em texels.
- `AtlasTile`: textura, tile, preenchimento e retangulo ocupado.
- `AtlasKey`: chave de entrada (glifo, imagem ou svg); os campos finais saem na F2.
- `AtlasError`: falhas do contrato (tamanho invalido, cheio, tile desconhecido, tamanho de pixels errado).
- `trait Atlas`: `allocate` (get-or-insert por chave), `upload` (pixels do tile), `get`, `remove`.

Cena (`scene.rs`):
- `Scene`: uma lista por tipo de primitiva; `push_*` descarta primitivas com recorte vazio; `finish` ordena
  por `order` (sprites por ordem e indice de textura); `batches` produz as chamadas de desenho.
- `Batch`: intervalo de uma lista (e textura, para sprites) de uma chamada de desenho.

Testes: 19 (10 em `scene.rs`: ordem, lista vazia, recorte, tamanho zero, desempate por tipo, quebra de lote
por textura, cobertura dos intervalos, `clear`; 9 em `lib.rs`: tamanhos da geometria, interseccao, premultiplicacao,
contrato de atlas com uma implementacao em memoria, erros).

## Regra de lotes (copiada do gpui)

Igual a `Scene::batches` de `vendor/gpui-pre/src/scene.rs`: a cabeca de menor `(order, tipo)` inicia um lote;
o lote continua enquanto o proximo item do mesmo tipo tem `(order, tipo)` menor que a segunda cabeca. Sprites
param tambem quando a textura muda. Ordem de desempate dos tipos: sombra, quad, path, underline, mono, poly.
Os tipos subpixel e surface do gpui nao entram nesta fase (ver mapeamento).

## Mapeamento gpui -> lm-gl-core

| Tipo gpui (lm-gl-renderer / gpui-pre) | Tipo novo | Observacoes (a verificar em F4) |
|---|---|---|
| `Scene` (`paint_operations`, `primitive_bounds`, `layer_stack`, listas) | `Scene` (so as listas) | `order` vem pronto do produtor; `push_layer`, `pop_layer`, `replay` e `BoundsTree` nao entram. Culling fica no adaptador. |
| `Quad` (160 bytes) | `Quad` | `border_color: Hsla` vira `Rgba` (conversao no adaptador); `pad` nao existe. |
| `Background` (tag, color_space, solid, angulo, 2 paradas, pad) | `Background` | So solido e gradiente linear de 2 paradas. Padroes e `color_space` nao modelados. |
| `Shadow` (112 bytes) | `Shadow` | `blur_radius` vira `blur_sigma` (mesmo valor; unidade a confirmar no shader); `inset: u32` vira `bool`. |
| `Underline` (64 bytes) | `Underline` | `wavy: PaddedBool32` vira `bool`; `pad` nao existe. |
| `Path<ScaledPixels>` (`id`, `order`, `bounds`, `content_mask`, `vertices`, `color`) | `Path` | `id` e o estado do construtor (`start`, `current`, `contour_count`) nao entram. |
| `PathVertex<ScaledPixels>` | `PathVertex` | Mesmos campos; `ScaledPixels` vira `f32`. |
| `MonochromeSprite` (112 bytes) | `MonoSprite` | `tile: AtlasTile` vira `AtlasTile` novo. |
| `PolychromeSprite` (96 bytes) | `PolySprite` | `grayscale: PaddedBool32` vira `bool`. |
| `TransformationMatrix` | `TransformationMatrix` | Layout (2x2 + translacao) a confirmar em F4. |
| `SubpixelSprite` | (nao existe em F1) | O renderer atual so conta e ignora; F4 mantem o comportamento. |
| `PaintSurface` (Surface) | (nao existe em F1) | O renderer atual so conta; F4 mantem. |
| `PrimitiveBatch` | `Batch` | Sem as variantes `SubpixelSprites` e `Surfaces`. |
| `PrimitiveKind` (privado) | constantes `SHADOW`..`POLY` em `scene.rs` | Mesma ordem de desempate. |
| `DrawOrder` (u32) | `DrawOrder` (u32) | Igual. |
| `AtlasTextureId` | `AtlasTextureId` | `kind` explicito. |
| `AtlasTile` (`tile_id`, `padding`, `bounds: Bounds<DevicePixels>`) | `AtlasTile` (`TileId`, `TileRect` de i32) | `DevicePixels` vira `i32`. |
| `AtlasTextureKind` | `TextureKind` | Monocromatico e colorido. |
| `AtlasKey` (ImageId, RenderImageParams, RenderSvgParams, parametros de glifo) | `AtlasKey` (Glyph, Image, Svg) | Campos a derivar na F2. |
| `PlatformAtlas` (trait: `get_or_insert_with`, `remove`) | `trait Atlas` (`allocate`, `upload`, `get`, `remove`) | Assinaturas diferentes; a F4 implementa o trait do gpui por cima do novo. |
| `Bounds<ScaledPixels>`, `Point`, `Size`, `Corners`, `Edges`, `ContentMask` | `Bounds`, `Point`, `Size`, `Corners`, `Edges`, `ContentMask` | Tipos genericos do gpui viram `f32`. |
| `Hsla` | `Rgba` | Conversao no adaptador (F4). |
| `ScaledPixels` / `Pixels` | `f32` (campos) | Unidade decidida pelo produtor. |

Nao movidos nesta fase (o plano manda para F2 ou F4): `GpuSpecs`, `PlatformHeadlessRenderer`,
`get_gamma_correction_ratios`, `GlAtlas` (logica de alocacao, etagere), e tudo de `egl.rs` e `renderer.rs`.

## Verificacao

- `cargo test --release --offline` em `vendor/lm-gl-core` (com `CARGO_TARGET_DIR` no HD externo): 19 passed, 0 failed.
- `cargo tree -p lm-gl-core --offline`: so `lm-gl-core v0.1.0`; `grep -c gpui` = 0.
- `cargo check --offline` em `vendor/lm-gl-renderer`: termina sem erro (lm-gl-renderer nao foi alterado).

## Proximo passo (F2)

- Definir os campos finais de `AtlasKey` (glifo: fonte, glifo, tamanho quantizado; imagem e svg: id e tamanho)
  e a regra de derivacao a partir de `RenderImageParams`, `RenderSvgParams` e dos parametros de glifo do gpui.
- Mover a logica de alocacao (etagere) para o backend e implementar `Atlas` nele, com teste de alocacao sem GL.
- Confirmar a unidade do `blur_sigma` no shader de sombra e o layout de `TransformationMatrix` do gpui.
- Decidir se `get_gamma_correction_ratios` entra no nucleo (F2) ou no adaptador (F4).
