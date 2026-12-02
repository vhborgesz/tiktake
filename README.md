# TikTake

> **Find the artist. Let AI find the moments.**

TikTake é um aplicativo desktop (Windows primeiro; também compila em Linux/macOS) que recebe o nome de um artista, procura footage **autorizado**, analisa vídeo e áudio localmente, escolhe os melhores momentos de 15–30 s, gera cortes **16:9 (horizontal, padrão)**, 9:16 ou 1:1 com enquadramento inteligente, recomenda músicas da sua biblioteca e calcula um *Viral Score* explicável.

Interface em **português (pt-BR)** e inglês (detecta o idioma do sistema; dá para trocar em Configurações → Idioma).

Também inclui um conversor independente (vídeo → MP4 H.264/AAC, vídeo → MP3 128–320 kbps, em lote, com ZIP).

Stack: **Tauri 2 · React 18 · TypeScript · Vite · Tailwind 4 · Rust · SQLite · FFmpeg/FFprobe**. Não precisa de Python, OpenCV nem de nenhum serviço pago.

---

## O que o app faz e o que ele não faz

| Faz | Não faz (de propósito) |
|---|---|
| Busca no YouTube (API oficial), Wikimedia Commons, Internet Archive, na sua pasta de footage e em URLs diretas que você informar | Não baixa vídeos do YouTube, não contorna DRM, não faz scraping de redes sociais |
| Só baixa/processa: arquivos seus, Commons com licença livre, Archive com licença CC/PD declarada e sem sinais de material de terceiros, URL direta com direitos confirmados por você | Não trata "encontrado na internet" como "autorizado" |
| Para YouTube: preview no player oficial + abrir na fonte + **timestamps sugeridos** (capítulos da descrição) | Não finge que gerou highlight de um vídeo que não pôde processar |
| Entrega menos highlights do que o pedido quando não há momentos bons o suficiente, e avisa | Não completa a lista com cortes ruins nem com dados fictícios |
| Progresso real (frames lidos, `out_time` do FFmpeg, bytes baixados) | Sem barras de progresso simuladas |
| Viral Score como estimativa interna, com justificativa e aviso | Não promete views nem afirma que uma música está viralizando sem evidência |
| IA paga (Claude) **opcional**, desligada por padrão, com limite de requisições | Não envia vídeos para serviços externos; no máximo 3 JPEGs de 512 px por candidato, se você ativar |

Limitações técnicas conhecidas estão em [docs/TEST_REPORT.md](docs/TEST_REPORT.md#limitações-conhecidas).

---

## Instalação (usuário final, Windows 10/11)

1. Baixe o instalador `TikTake_x.y.z_x64-setup.exe` (NSIS) ou `.msi` gerado pelo workflow **Windows build** (aba *Actions* → artefato `tiktake-windows`).
2. Execute. O instalador NSIS instala por usuário (sem admin) e baixa o WebView2 se faltar.
3. **FFmpeg**: se o build incluiu FFmpeg (o workflow inclui), nada a fazer. Caso contrário, instale FFmpeg com `ffprobe` (por exemplo `winget install Gyan.FFmpeg`) ou aponte a pasta em *Configurações → Engine*.
4. Abra o TikTake. Em *Configurações* (ícone de engrenagem, "Ajustes" na barra lateral), defina a pasta de saída e, opcionalmente, a pasta de footage, a pasta de músicas e as chaves de API ([docs/INTEGRATIONS.md](docs/INTEGRATIONS.md)).

Sem nenhuma chave o app já funciona com Wikimedia Commons, Internet Archive, sua pasta de footage e arquivos que você adicionar.

## Uso

1. **GERAR**: digite o artista e clique em GERAR. Abaixo da busca há o seletor rápido de formato **16:9 / 9:16 / 1:1**. Em ⚙ (opções): quantidade (padrão 5), duração mín./máx., resolução (1080p/720p/480p), formato, estilo, áudio (original / mudo / mixar música recomendada), categorias de material, arquivos próprios, URLs diretas e IA opcional. As 12 etapas mostram progresso real; o botão CANCELAR interrompe de verdade (FFmpeg é encerrado, arquivos parciais são removidos).
2. **RESULTADOS**: preview, comparar dois cortes, detalhes (Viral Score por componente, músicas recomendadas, nota sobre o crop), reenquadrar (rastreado ↔ fit com fundo desfocado), abrir no editor, exportar MP4 ou ZIP (com `tiktake_manifest.json`), excluir e gerar nova seleção.
3. **CONVERTER**: arraste vídeos ou clique para escolher → MP4 ou MP3. Resolução, fps, qualidade/bitrate, nome e destino. Nunca sobrescreve arquivos existentes.
4. **CONFIGURAÇÕES**: idioma, pastas, padrões, fontes de descoberta, chaves (guardadas no cofre do sistema), IA opcional, biblioteca de músicas, tendências do YouTube Music (apenas YouTube, rotulado como tal).

### Formatos

| Formato | Fonte 16:9 | Fonte vertical | Fonte 4:3 |
|---|---|---|---|
| **16:9** (padrão) | Sem crop, resolução nativa (até 1920×1080) | Quadro inteiro centralizado sobre fundo desfocado (*fit*), nunca um crop que corte 2/3 da imagem | Crop leve rastreado |
| 9:16 | Crop rastreado (segue movimento/pessoa) ou *fit* | Nativo | Crop rastreado |
| 1:1 | Crop rastreado | Crop rastreado | Crop rastreado |

O upscale é limitado a 1,8×; quando a fonte é pequena demais, o app entrega uma resolução menor e explica na nota do clipe.

Saída: `<pasta de saída>/<Artista>/<AAAA-MM-DD_HH-MM-SS>/TikTake_<Artista>_NN_mmss-mmss.mp4`, junto com `tiktake_manifest.json` e `tiktake_timestamps.csv`.

---

## Desenvolvimento

### Pré-requisitos

* Rust stable (1.80+), Node.js 20+ e npm
* FFmpeg + FFprobe no PATH
* Windows: WebView2 (já vem no Windows 10/11) e Build Tools do Visual Studio (C++)
* Linux: `libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libsoup-3.0-dev libssl-dev`

### Comandos

```bash
npm install
```

```bash
npm run tauri dev
```

```bash
cargo test -p tiktake-core
```

```bash
npm run build
```

`npm run build` roda antes `scripts/check-i18n.mjs`, que falha se algum texto `t("…")` da interface não tiver tradução pt-BR em `src/lib/i18n.pt.ts`.

Build de produção com instaladores (no Windows: NSIS + MSI):

```powershell
./scripts/fetch-ffmpeg.ps1
npm run tauri build
```

Os instaladores ficam em `target/release/bundle/nsis/` e `target/release/bundle/msi/`. O workflow `.github/workflows/windows-build.yml` faz exatamente isso em `windows-latest` (manual, em PRs e em tags `v*`).

### CLI sem interface (para testes)

```bash
cargo run -p tiktake-core --bin tiktake-cli -- generate --artist "Nome" --local video.mp4 --out ./out --no-remote
```

Opções úteis: `--orientation horizontal|vertical|square` e a variável `TIKTAKE_LANG=pt-BR` para mensagens em português. Outros subcomandos: `discover <artista>` (usa `YOUTUBE_API_KEY` do ambiente, se existir), `analyze <video>`, `music <arquivo|pasta>`, `convert <entrada> mp4|mp3 <pasta>`.

Mídia de teste sintética (nenhum conteúdo real): `scripts/make-testdata.sh` gera `testdata/`.

---

## Estrutura de pastas

```
tiktake/
├── crates/tiktake-core/        núcleo em Rust, sem dependência do Tauri
│   └── src/
│       ├── discovery/          queries, youtube, commons, archive, local, ranking
│       ├── analysis/           frames (nitidez, movimento, exposição, cor, pele, saliência, cortes), áudio
│       ├── sources.rs          validação, licença, download autorizado
│       ├── highlights.rs       janelas candidatas, snapping, filtros de qualidade, seleção diversa
│       ├── crop.rs             enquadramento 16:9 / 9:16 / 1:1, fallback fit+blur
│       ├── render.rs           corte e encode (H.264/AAC), thumbnails
│       ├── music.rs            BPM, energia, brilho, graves, categorias, recomendação
│       ├── viral.rs            Viral Score (8 componentes + justificativa)
│       ├── convert.rs          conversor MP4/MP3 e ZIP
│       ├── ai.rs               re-ranking opcional com Claude (desligado por padrão)
│       ├── db.rs  settings.rs  SQLite e configurações
│       ├── pipeline.rs         12 etapas, cancelamento, eventos
│       └── bin/tiktake-cli.rs  CLI de testes
├── src-tauri/                  shell desktop: comandos, eventos, keyring, config do bundle
├── src/                        React: pages (Generate, Results, Convert, Settings), components, lib
├── scripts/                    fetch-ffmpeg.ps1, make-testdata.sh
├── docs/                       ARCHITECTURE.md, INTEGRATIONS.md, TEST_REPORT.md
└── .github/workflows/          windows-build.yml
```

Dados do app (banco SQLite, cache de fontes baixadas): `%APPDATA%\app.tiktake.desktop\` no Windows. As chaves de API **não** ficam nessa pasta: ficam no Gerenciador de Credenciais do Windows.

## Licenças de terceiros

O FFmpeg incluído pelo `fetch-ffmpeg.ps1` é a build *essentials* do gyan.dev (GPLv3). Se você redistribuir o instalador, cumpra a licença do FFmpeg. Footage e músicas continuam sendo dos seus titulares: o TikTake só processa o que a licença ou você autorizou, mas a responsabilidade pelo uso final é de quem publica.
