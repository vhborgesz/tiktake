# TikTake

> **Find the artist. Let AI find the moments.**

TikTake é um aplicativo desktop (Windows primeiro; também compila em Linux/macOS) que recebe o nome de um artista (ou só os seus próprios vídeos e links), procura footage, analisa vídeo e áudio localmente, escolhe os melhores momentos de 15–30 s, gera cortes **16:9 (horizontal, padrão)**, 9:16 ou 1:1 com enquadramento inteligente, recomenda músicas da sua biblioteca e calcula um *Viral Score* explicável.

Interface em **português (pt-BR)** e inglês (detecta o idioma do sistema; dá para trocar em Configurações → Idioma).

Também inclui um conversor independente: **vídeo → MP3** (128–320 kbps), **MP3 → MP4** (com sua imagem ou um fundo padrão, ondas sonoras opcionais, 16:9/1:1/9:16) e **vídeo → MP4** (H.264/AAC), a partir de arquivos do computador ou de links que oferecem o arquivo para download.

Stack: **Tauri 2 · React 18 · TypeScript · Vite · Tailwind 4 · Rust · SQLite · FFmpeg/FFprobe**. Não precisa de Python, OpenCV nem de nenhum serviço pago.

---

## O que o app faz e o que ele não faz

| Faz | Não faz (de propósito) |
|---|---|
| Busca no YouTube (API oficial), Wikimedia Commons, Internet Archive, na sua pasta de footage e em links que você informar | Não baixa vídeos do YouTube, não contorna DRM, login, paywall nem outros controles de acesso, não faz scraping de redes sociais |
| Processa **arquivos locais sem nenhuma verificação de licença**, além de links diretos de arquivo e itens públicos do Commons/Archive | Não exige Creative Commons nem bloqueia o processamento porque falta informação de licença |
| Mostra, separadamente, o **status técnico** (processável / só preview / indisponível) e a **informação de direitos** (licença aberta / sua fonte / licença não informada), sem transformar a segunda em bloqueio | Não afirma que um conteúdo está autorizado quando isso não foi verificado |
| **Links do YouTube como fonte de projeto**: título/canal (API ou oEmbed), player oficial, timestamps dos capítulos; os takes são gerados a partir da cópia que você anexar (ex.: download do seu vídeo no YouTube Studio) | Não finge que gerou highlight de um vídeo cujo arquivo não está disponível |
| Takes automáticos + **editor de takes**: ajustar início/fim, criar takes manuais, salvar como novo, exportar cada MP4 | Não completa a lista com cortes ruins nem com dados fictícios |
| Progresso real (frames lidos, `out_time` do FFmpeg, bytes baixados) | Sem barras de progresso simuladas |
| Viral Score como estimativa interna, com justificativa e aviso | Não promete views nem afirma que uma música está viralizando sem evidência |
| IA paga (Claude) **opcional**, desligada por padrão, com limite de requisições | Não envia vídeos para serviços externos; no máximo 3 JPEGs de 512 px por candidato, se você ativar |

A responsabilidade pelo uso do material (conteúdo próprio, licenciado ou de uso permitido) é de quem usa o app; o TikTake informa o que sabe sobre a licença, sem bloquear a edição.

Limitações técnicas conhecidas estão em [docs/TEST_REPORT.md](docs/TEST_REPORT.md#limitações-conhecidas).

---

## Instalação (usuário final, Windows 10/11)

1. Baixe o instalador `TikTake_x.y.z_x64-setup.exe` (NSIS) ou `.msi` gerado pelo workflow **Windows build** (aba *Actions* → artefato `tiktake-windows`).
2. Execute. O instalador NSIS instala por usuário (sem admin) e baixa o WebView2 se faltar.
3. **FFmpeg**: se o build incluiu FFmpeg (o workflow inclui), nada a fazer. Caso contrário, instale FFmpeg com `ffprobe` (por exemplo `winget install Gyan.FFmpeg`) ou aponte a pasta em *Configurações → Engine*.
4. Abra o TikTake. Em *Configurações* (ícone de engrenagem, "Ajustes" na barra lateral), defina a pasta de saída e, opcionalmente, a pasta de footage, a pasta de músicas e as chaves de API ([docs/INTEGRATIONS.md](docs/INTEGRATIONS.md)).

Sem nenhuma chave o app já funciona com Wikimedia Commons, Internet Archive, sua pasta de footage e arquivos que você adicionar.

## Uso

1. **GERAR**: digite o artista e clique em GERAR, **ou** deixe o artista em branco e use *Arquivos de vídeo* / *Link do YouTube* para processar só o seu material. Links do YouTube aparecem com *Anexar arquivo*: anexe sua cópia do vídeo e ele vira fonte processável; links diretos (`https://…/video.mp4`) são baixados e processados. Abaixo da busca há o seletor rápido de formato **16:9 / 9:16 / 1:1**. Em ⚙ (opções): quantidade (padrão 5), duração mín./máx., resolução (1080p/720p/480p), formato, estilo, áudio (original / mudo / mixar música recomendada), categorias de material, arquivos próprios, URLs diretas e IA opcional. As 12 etapas mostram progresso real; o botão CANCELAR interrompe de verdade (FFmpeg é encerrado, arquivos parciais são removidos).
2. **RESULTADOS**: preview, **Editar corte** (linha do tempo com alças de início/fim, campos de tempo, ±0,5 s, tocar seleção; salvar alterações ou como novo take), **Salvar MP4…** em qualquer pasta, comparar dois cortes, detalhes (Viral Score por componente, músicas recomendadas, nota sobre o crop), reenquadrar (rastreado ↔ fit com fundo desfocado), abrir no editor, exportar MP4 ou ZIP (com `tiktake_manifest.json`), excluir e gerar nova seleção.
3. **CONVERTER**: abas *Vídeo → MP3*, *MP3 → MP4* e *Vídeo → MP4*; origem *Do computador* (arrastar ou escolher) ou *Por link (URL)* (o link é verificado antes: arquivo direto, página de item do Internet Archive ou de arquivo do Wikimedia Commons; YouTube, TikTok, Instagram etc. recebem uma mensagem específica e a alternativa de usar um arquivo local). MP3 → MP4: imagem de fundo opcional (sem imagem, fundo escuro padrão), resolução 1920×1080 / 1280×720 / 1080×1080 / 1080×1920, ondas sonoras animadas opcionais. Progresso real, informações da saída, **Salvar como…**, abrir e mostrar na pasta. O arquivo gerado é validado com ffprobe; arquivos vazios ou inválidos são apagados e o erro é mostrado. Nunca sobrescreve arquivos existentes.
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

Sem artista: `generate --youtube "https://youtu.be/ID::meu_video.mp4" --only-provided --out ./out` (link do YouTube + sua cópia), `--url https://…/video.mp4`. Editar takes: `takes --db <arquivo.db>` e `edit-take --db <arquivo.db> --id N --start 40 --end 52.5 [--new]`. Conversor: `convert <arquivo|URL> mp3|mp4|audio-mp4 <pasta> [--image capa.jpg] [--waveform] [--width 1080 --height 1920]`.

Opções úteis: `--orientation horizontal|vertical|square` e a variável `TIKTAKE_LANG=pt-BR` para mensagens em português. Outros subcomandos: `discover <artista>` (usa `YOUTUBE_API_KEY` do ambiente, se existir), `analyze <video>`, `music <arquivo|pasta>`, `convert` (acima).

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
