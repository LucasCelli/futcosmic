# FutTracker: placar de futebol para o desktop COSMIC™

Placar ao vivo, agenda e resultados de futebol direto no painel do desktop [COSMIC™](https://system76.com/cosmic) (Pop!_OS 24.04+). Escrito em Rust com `libcosmic`.

- **Painel:** mostra o placar e o minuto do jogo ao vivo (`FLA 2–1 PAL · 72′`). Sem jogo ao vivo, mostra o próximo jogo (`FLA × PAL · dom, 16h`). Em painel vertical aparece só o ícone, com os detalhes no tooltip.
- **Pop-up:** seções Ao vivo, Próximos jogos e Resultados recentes, em blocos com a cor de cada competição.
- **Meus Times:** escolha quantos times quiser. Os jogos deles aparecem em todas as competições que a fonte cobre, mesmo nas ligas não marcadas.
- **Ligas:** mais de 30 competições (Brasileirão A e B, Copa do Brasil, estaduais, Libertadores, Sul-Americana, ligas europeias, Champions League, Copa do Mundo e outras), com busca.
- **Sem conta e sem chave de API.** Preferências e cache ficam no seu computador.

<p>
  <img src="data/screenshots/jogos.png" width="24%" alt="Aba Jogos">
  <img src="data/screenshots/times.png" width="24%" alt="Aba Meus Times">
  <img src="data/screenshots/ligas.png" width="24%" alt="Aba Ligas">
  <img src="data/screenshots/sobre.png" width="24%" alt="Tela Sobre">
</p>

## Instalação

### Pela COSMIC Store

Em breve.

### A partir do código

Dependências de build (Pop!_OS/Ubuntu):

```sh
sudo apt install build-essential pkg-config libxkbcommon-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Compilar e instalar para o seu usuário (em `~/.local`, sem sudo):

```sh
./install.sh
```

Depois adicione em **Configurações → Área de trabalho → Painel → Applets → Adicionar applet → FutTracker**.

Para desinstalar: `./install.sh --remover`.

## Onde ficam os dados

| O quê | Onde |
| --- | --- |
| Times e ligas escolhidos | `~/.config/cosmic/io.github.LucasCelli.cosmic-ext-applet-futebol/v1/` |
| Cache de partidas e lista de times | `~/.cache/io.github.LucasCelli.cosmic-ext-applet-futebol/` |

Sem internet, o applet mostra o último dado salvo e a hora em que ele foi atualizado.

## Fonte dos dados

Os placares vêm dos endpoints públicos da ESPN (`site.api.espn.com`). Esses endpoints não têm documentação oficial e podem mudar sem aviso. Todo o acesso a eles fica em [`src/espn.rs`](src/espn.rs), para facilitar trocar de fonte. A frequência de atualização é de 15 minutos normalmente e de 1 minuto quando há jogo ao vivo ou prestes a começar.

Este projeto é independente e não tem afiliação com a ESPN.

## Diagnóstico

```sh
cosmic-ext-applet-futebol --verificar
# ou simulando escolhas:
FUT_TIMES="Flamengo,Palmeiras" FUT_LIGAS="bra.1,conmebol.libertadores" cosmic-ext-applet-futebol --verificar
```

Imprime no terminal o texto do painel e as listas do pop-up.

## Estrutura

| Arquivo | Conteúdo |
| --- | --- |
| `src/app.rs` | Applet: botão do painel, pop-up e atualização periódica |
| `src/espn.rs` | Catálogo de ligas, cores e cliente da fonte de dados |
| `src/fetch.rs` | Monta a lista de partidas e mescla com o cache |
| `src/model.rs` | Modelo, ordenação, textos do painel e cache em JSON |
| `src/config.rs` | Preferências via `cosmic-config` |
| `data/` | Entrada `.desktop`, metainfo AppStream e ícone |
| `flatpak/` | Manifesto para empacotar como Flatpak |

## Marca

COSMIC™ é marca registrada da System76. O FutTracker é um projeto independente de terceiros, feito para o desktop COSMIC™, sem afiliação nem endosso da System76.

## Licença

GPL-3.0-only. Veja [LICENSE](LICENSE).
