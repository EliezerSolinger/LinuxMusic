# Configurações e atalhos

Editar > Configurações (Ctrl+,) reúne dispositivo de áudio, MIDI, aparência, idioma e atalhos.

- Todo atalho pode ser trocado: Configurações > Atalhos.
- O idioma vale depois de reiniciar.
- Tema claro ou escuro, dicas e rolagem seguindo o cursor ficam em Aparência.
- Tela cheia: F11.

## Processamento antecipado

Em Configurações > Áudio, "Processamento antecipado" (ligado por padrão) renderiza as faixas que não estão armadas,
monitoradas nem tocadas ao vivo um pouco adiante da posição de reprodução, em outros núcleos do processador; o
callback de áudio só soma o resultado. Isso deixa projetos pesados tocarem sem estouros.

- "Antecipação" (50 a 1000 ms, padrão 200) é o quanto elas são renderizadas adiante.
- Armar uma faixa (ou monitorá-la, ou ligar uma entrada MIDI a ela) a faz tocar em tempo real, com a menor latência.
  Se isso acontecer com a reprodução rodando, o instrumento dela reinicia a frio, com uma entrada suave de 10 ms:
  uma nota ou cauda de reverb que soava nela recomeça. Armar com a reprodução parada não tem esse efeito.
- Tocar uma nota pela tela, ou editar um parâmetro, numa faixa que não está armada é ouvido com o atraso da
  antecipação. Automação gravada na linha do tempo não tem atraso: toca no mesmo instante de sempre.
- Tocar, parar ou mover a posição começa alguns milissegundos depois (o tempo de preparar o que foi renderizado adiante).
- Fontes que giram livres (chiado de mesa analógica, LFO sem sincronia, geradores de ruído) não dependem da linha do
  tempo: depois de uma busca ou de um stop, a faixa antecipada está adiantada nelas pelo tempo que já tinha
  renderizado. A música é a mesma; só o chiado de fundo é outro, na ordem de -110 dBFS.
- Desligado, tudo toca como antes, com um único motor de áudio.
