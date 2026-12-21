# Plano: backend de renderizacao OpenGL (3.3 e 2.1) para o gpui no Linux

Status: PLANO. Nada implementado ainda. Rascunho local, nao commitado.

## 1. Problema medido
- O gpui no Linux desenha com `gpui_wgpu` (wgpu). Os shaders usam storage buffers em vertex shader.
- Acer (AMD Radeon HD 7310, Wrestler, Debian 13, Mesa): o wgpu reporta 0 storage blocks em vertex shader.
  Resultado: `Too many vertex shader storage blocks (1/0)`, pipeline `opaque_quads` invalido, Zed encerra apos 10 falhas.
- `WGPU_BACKEND=gl` no Acer: mesmo erro (18 ocorrencias). O backend GL do wgpu herda o mesmo limite.
- PC de desenvolvimento (Intel HD 4000, Ivy Bridge, Mesa 25.2): Zed abre. LinuxMusicBeta abre o processo, mas a janela nao aparece. Causa ainda nao confirmada.

## 2. Objetivo
Um renderizador proprio, com dois caminhos:
- **Caminho GL 3.3 core**: VAO, VBO, instancing, UBO, texturas. Alvo principal.
- **Caminho GL 2.1**: sem VAO, sem instancing nativo, sem storage. Vertices expandidos na CPU, GLSL 1.20.
Escolha automatica pelo contexto criado: tenta 3.3 core; se falhar, cai para 2.1.

## 3. Decisoes que precisam de aprovacao
1. **Onde fica o codigo**: (a) fork local do `gpui-pre-wgpu` em `vendor/` com `[patch]` no Cargo.toml; (b) crate novo `lm-gpui-gl` que implementa o trait de renderizacao que o gpui espera. Recomendo (a) para comecar: menos superficie de API.
2. **Criacao do contexto GL**: o gpui cria a janela X11 via xcb. Precisa de GLX (ou EGL) sobre o mesmo window id. Opcoes: `glutin`, ou chamadas diretas a `libGL`/`libEGL` via `x11`/`gl` crates.
3. **Escopo do 2.1**: manter so o que a interface usa (retangulos, sombras simples, texto por atlas, imagens). Sem paths vetoriais complexos no 2.1, se forem usados.

## 4. Fases
**Fase 0 - investigacao (1-2 dias, aqui)**
- Localizar o fonte exato do `gpui_wgpu` usado pelo Cargo.lock (pacote `gpui-pre-wgpu` 0.3.12). Hoje nao esta no cache do cargo.
- Listar todas as passadas de desenho e os pipelines (quads, sombras, texto, imagens, caminhos) e quais usam storage buffer.
- Confirmar o motivo da janela invisivel no PC daqui, com o log de `open_window` (ja adicionado na copia local, em `crates/lm-gui/src/lib.rs`).

**Fase 1 - GL 3.3 minimo aqui (1-2 semanas)**
- Contexto GL 3.3 core ligado a janela X11 do gpui.
- Pipeline de retangulos (quad) com instancing e UBO. Passa nos testes visuais de um painel simples.
- Texto: atlas de glifos em textura, desenho por instancia.
- Criterio: a tela inicial abre e desenha, sem erro de wgpu.

**Fase 2 - cobertura completa do 3.3 (2-3 semanas)**
- Sombras, imagens, caminhos, clipping, opacidade.
- Comparacao de imagens: screenshot do caminho wgpu e do GL 3.3, diferenca maxima aceitavel definida antes.

**Fase 3 - caminho GL 2.1 (2-3 semanas)**
- Mesmos pipelines, sem VAO/instancing/UBO. Vertices expandidos na CPU, um buffer por frame.
- Medir: quadros por segundo e tempo de CPU por frame, nos dois caminhos, com um projeto grande aberto.

**Fase 4 - testes no Acer (apos fase 2 e 3 aqui)**
- Copiar os binarios (~630 MB) para o Acer, rodar com `WGPU_BACKEND` nao definido (o codigo escolhe o caminho).
- Verificar no log qual caminho foi usado.

## 5. Testes que precisam existir
- Teste unitario: geracao de vertices do caminho 2.1 bate com o caminho 3.3 para a mesma cena.
- Screenshot comparativo: wgpu x GL 3.3 x GL 2.1, na mesma cena.
- Teste de fallback: forcar falha do contexto 3.3 e confirmar que o 2.1 abre.
- Medida de desempenho registrada em `docs/` por caminho.

## 6. Riscos
- O `gpui-pre` e um snapshot semanal do Zed. Atualizar a versao quebra o fork. Mitigacao: travar a versao (ja esta travada em `=0.3.12`).
- Texto: o atlas e o layout de fontes (cosmic-text) precisam bater com o wgpu. Diferencas de anti-aliasing sao esperadas; definir tolerancia antes.
- Sem GPU de verdade no Acer, o caminho 2.1 pode cair no llvmpipe. Medir isso separadamente.
- A janela invisivel do PC daqui pode ser outro problema, independente do renderizador. Resolver antes da fase 1 para nao confundir os testes.

## 7. Estimativa total
Fase 0 a 3: aproximadamente 6 a 9 semanas de trabalho focado. Sao estimativas, nao medidas.

## 8. Revisao antes de implementar (perguntas e achados)

### 8.1 Achado que muda o plano
- `crates/lm-gui` depende de `gpui_platform = { package = "gpui-pre-platform", features = ["font-kit"] }` (Cargo.toml raiz, linha 61).
- O `gpui-pre-platform` so liga `gpui_linux/x11` ou `gpui_linux/wayland` quando essas features sao pedidas. Sem elas, o `gpui-pre-linux` compila sem nenhum backend de janela e cai no modo **headless** (`src/linux.rs`, `mod headless`, e `current_platform`/`WindowingModes::HEADLESS`).
- O build de release (`~/lmb/build.log`) nao compilou `gpui-pre-wgpu` nem `wgpu`: confirma que o renderer de janela nunca entrou no binario.
- Por isso: `open_window` retorna Ok, nenhuma janela aparece, nenhum erro de wgpu aparece, e os logs ficam vazios. Bate com tudo que vimos no PC daqui.
- Hipotese forte: a janela que nao aparece no LinuxMusicBeta e um problema de **feature**, nao de placa nem de renderizador. Ainda nao testado.

### 8.2 Perguntas que eu me faria antes de codar
1. **O achado do headless esta certo?** Teste barato: adicionar `"x11"` (e talvez `"wayland"`) em `features` do `gpui_platform` e recompilar. Se a janela aparecer, o problema era esse, e o plano de renderizador muda de tamanho.
2. **Com x11 ligado, o wgpu entra no binario.** Isso traz o problema original de volta: storage buffer no Acer. Logo o plano de GL 3.3/2.1 continua necessario, mas so depois que a janela existir.
3. **O Zed abre aqui porque usa x11 de verdade.** Entao a diferenca real entre Zed e LinuxMusicBeta e a feature, nao a GPU.
4. **O build de CI/`build-linux.sh` tem essa mesma feature faltando?** Precisa conferir `ci/` antes de mudar, para nao quebrar o que ja funciona.
5. **O modo headless era intencional?** Pelo comentario do Cargo.toml ("GPUI pinned exactly..."), parece que nao. Mas pode haver teste que depende dele (`lm-gui-app`, `remote_shots`). Conferir antes.
6. **Com a feature, quanto tempo de build?** Compilar gpui_wgpu, wgpu e o X11 adiciona tempo. Estimar antes de rodar: pelo menos mais uns 10-15 min, sem contar o resto.
7. **Quais testes existentes podem quebrar?** `lm-gui` roda em headless nos testes (`gpui_platform` com `test-support`). Mudar a feature pode mudar o comportamento dos testes. Rodar a suite antes e depois.

### 8.3 Ordem revisada
- **Passo 0 (novo, barato):** testar `features = ["font-kit", "x11"]` no `gpui_platform` aqui, rebuildar `lm-gui-app`, e ver se a janela aparece. Se sim, a janela esta resolvida e a fase 0 do renderizador passa a ser "por que o wgpu nao roda no Acer".
- **Fase 0:** localizar `gpui-pre-wgpu` (ja esta no Cargo.lock; precisa baixar o crate para estudar os pipelines).
- Fases 1 a 4 como estavam, mas so comecam depois do passo 0.

### 8.4 O que eu NAO faria ainda
- Nao escrever renderizador GL antes de confirmar o passo 0. Se a janela aparecer com a feature, a necessidade de GL 2.1 e 3.3 precisa ser reavaliada com dados do Acer.
- Nao mexer em `ci/` nem no `build-linux.sh` sem confirmar o comportamento atual.
