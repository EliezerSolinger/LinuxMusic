# Progresso do nucleo GL independente: F2 (atlas e trait)

Data: 19/12. Fase F2 de `docs/plano-nucleo-gl-independente.md`. Escopo: fechar a parte de atlas do nucleo
(chaves, trait, gamma, convencoes de unidade) sem mexer em `vendor/lm-gl-renderer`, no app, nem nos crates do
projeto. F1 em `docs/progresso-nucleo-gl-independente-f1.md`.

## O que mudou no nucleo (`vendor/lm-gl-core`)

- `src/atlas.rs`: `AtlasKey` com os campos reais (ver abaixo), `FloatKey` (f32 como chave), `AtlasKey::texture_kind`,
  `AtlasError::Empty` (novo), trait `Atlas` (`allocate`, `upload`, `get`, `remove`) sem mudar as assinaturas da F1.
  Test double `FakeAtlas` (nos testes do modulo): lado maximo, orcamento de texels, `Full` quando estoura.
- `src/gamma.rs` (novo): `gamma_correction_ratios`, copia da funcao do gpui, sem dependencia.
- `src/primitives.rs`: doc de `Shadow::blur_sigma` (unidade); `TransformationMatrix` com doc de layout e metodo `apply`.
- `src/lib.rs`: reexports novos; os testes de atlas da F1 foram para `atlas.rs`; teste de matriz.
- Sem dependencias: `Cargo.toml` sem `[dependencies]`; `Cargo.lock` do crate nao mudou.

## Chaves do atlas (mapeamento gpui -> nucleo)

| gpui | nucleo `AtlasKey` | Observacao |
|---|---|---|
| `RenderGlyphParams.font_id: FontId(usize)` | `Glyph.font_id: u32` | gpui usa `usize`; no app o id cabe em u32 |
| `glyph_id: GlyphId(u32)` | `Glyph.glyph_id: u32` | igual |
| `font_size: Pixels` | `Glyph.font_size: FloatKey` | bits do f32; `-0.0` vira `0.0` (igual a igualdade do f32) |
| `subpixel_variant: Point<u8>` | `Glyph.subpixel_variant: [u8; 2]` | igual |
| `scale_factor: f32` | `Glyph.scale_factor: FloatKey` | bits |
| `is_emoji`, `subpixel_rendering`, `dilation: u8` | `Glyph.is_emoji`, `subpixel_rendering`, `dilation` | igual |
| `RenderImageParams.image_id: ImageId(usize)` | `Image.image_id: u64` | `usize` alargado |
| `RenderImageParams.frame_index: usize` | `Image.frame_index: u64` | `usize` alargado |
| `RenderSvgParams.path: SharedString` | `Svg.path: String` | dono do texto; o adaptador converte |
| `RenderSvgParams.size: Size<DevicePixels>` | `Svg.width: u32, Svg.height: u32` | `DevicePixels` e i32; tamanho negativo nao e valido |

`AtlasKey::texture_kind` segue `AtlasKey::texture_kind` do gpui: emoji vira `Polychrome`, subpixel vira `None`
(o nucleo ainda nao tem textura subpixel), mono para glifo, `Polychrome` para imagem e `Monochrome` para svg.
`AtlasKey` nao e mais `Copy` (o svg tem `String`); quem precisa de copia clona.

## Decisoes (detalhe em `docs/decisoes-automaticas.md`, entradas de 19/12 da F2)

1. **Unidade de `blur_sigma`**: sigma em device pixels. O shader (`shadow.glsl`) usa o valor como sigma
   (`v_sigma.w = blur`, margem `3 * blur`). O gpui chama o campo de `blur_radius`, mas o valor e sigma.
2. **Layout de `TransformationMatrix`**: `rotation_scale` row-major `[[a, b], [c, d]]`, translacao somada no fim:
   `(a*x + b*y + tx, c*x + d*y + ty)`. Igual a `apply` do gpui e a `apply_transform` do `common.glsl`.
3. **`get_gamma_correction_ratios`**: entra no nucleo (`gamma.rs`), porque e matematica pura (tabela, arredondamento,
   clamp). O upload do uniform `u_gamma_ratios` fica no backend (F3).
4. **Alocador (etagere)**: fica fora do nucleo. O crate `etagere` 0.2.15 esta no cache local, mas o plano manda a
   alocacao para o backend em F3. O nucleo continua sem dependencias; a trait tem so um test double.
5. **Subpixel**: `texture_kind` devolve `None`; o tratamento fica para F3/F4.

## Verificacao

- `cargo test --release --offline` em `vendor/lm-gl-core` (`CARGO_TARGET_DIR` no HD externo): 33 passed, 0 failed.
  Contagem: 6 em `lib.rs` (geometria, interseccao, premultiplicacao, cantos, bytes por texel, matriz), 12 em
  `atlas.rs` (igualdade de chave por campo, `FloatKey`, `texture_kind`, allocate/upload/remove, limites de tamanho,
  `Full`, texto de erro), 5 em `gamma.rs`, 10 em `scene.rs` (da F1, sem mudanca).
- `cargo tree --offline`: so `lm-gl-core v0.1.0`; `grep -ci gpui` = 0.
- `cargo build --release --offline` sem avisos.
- Nao foram tocados: `vendor/lm-gl-renderer`, `vendor/gpui-pre`, app, `crates/`, `tools/`, `Cargo.toml` e `Cargo.lock`
  da raiz.

## Proximo passo (F3: backend GL)

- O backend consome `lm_gl_core::Scene` e implementa `Atlas` com etagere (`BucketedAtlasAllocator`) e as texturas GL
  (`flush`, `pending_uploads`), movendo a logica de `vendor/lm-gl-renderer/src/atlas.rs`. A conversao `AtlasKey` <->
  chaves do gpui fica no adaptador (F4), nao no backend.
- Precisa de: `TextureKind::Subpixel` ou tratamento proprio para `texture_kind() == None`; empacotamento dos bytes
  (repr de VBO) com `TransformationMatrix` e `blur_sigma` nas unidades acima; `gamma_correction_ratios` no uniform.
