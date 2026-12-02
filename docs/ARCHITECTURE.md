# TikTake — Arquitetura técnica

> Find the artist. Let AI find the moments.

## 1. Análise dos requisitos (resumo)

| Área | O que é real no MVP | Limite honesto |
|---|---|---|
| Descoberta | YouTube Data API v3 (com chave), Wikimedia Commons API, Internet Archive (advancedsearch + metadata), pasta local de footage, URLs diretas | Sem scraping de redes sociais; "unreleaseds" vazados não são buscados |
| Obtenção de arquivos | Somente: arquivos locais, Commons (licença livre), Archive com `licenseurl` CC/PD, URL direta com confirmação de direitos do usuário | **YouTube = apenas preview (player oficial) + timestamps sugeridos dos capítulos da descrição.** Nada de ripping/DRM |
| Análise | Local, em Rust: frames via FFmpeg (rawvideo pipe), movimento, nitidez (Laplaciano), exposição, contraste, cor, presença de pele (proxy de pessoa/close-up), saliência por coluna, cortes de cena (diferença de histograma), energia de áudio | Não há reconhecimento facial de identidade; "presença do artista" é estimada (pele/saliência + metadados da fonte). Modelo multimodal opcional reclassifica |
| Highlights | Janelas 15–30 s, snapping em cortes de cena / vales de áudio, diversidade (NMS + similaridade visual + limite por fonte), limiar absoluto de qualidade | Se houver menos bons momentos que o pedido, entrega menos |
| Crop vertical | Trajetória do sujeito por saliência, suavizada com zona morta → expressão `crop` dinâmica do FFmpeg; limite de upscale; fallback "fit + fundo desfocado" com registro da limitação | Sem detector facial neural no MVP |
| Música | Biblioteca local: BPM (autocorrelação do fluxo espectral), energia, brilho, graves, dinâmica, pontos de impacto, categoria heurística; faixas manuais (só metadados); matching com o perfil visual do take | Categorias são heurísticas; nenhuma afirmação de "viral" sem dado verificável |
| Viral Score | 0–100 com 8 componentes + justificativa | Estimativa interna, não previsão |
| Convert | MP4 (H.264/AAC), MP3 (128–320 kbps), lote com progresso real, cancelamento, ZIP | — |

## 2. Arquitetura

```
┌───────────────────────── Tauri 2 (WebView2 no Windows) ─────────────────────────┐
│  React + TS + Vite + Tailwind                                                   │
│  ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐                            │
│  │ GENERATE │ │ RESULTS  │ │ CONVERT  │ │ SETTINGS │   ← invoke() / events       │
│  └──────────┘ └──────────┘ └──────────┘ └──────────┘                            │
├──────────────────────────── src-tauri (Rust) ───────────────────────────────────┤
│ lib.rs       → comandos, threads de trabalho, eventos pipeline/convert/job      │
│ secrets.rs   → keyring (Windows Credential Manager) — chaves nunca vão ao front  │
├──────────────────────── crates/tiktake-core (Rust, sem Tauri) ──────────────────┤
│ discovery/  (queries, youtube, commons, archive, local, ranking)                │
│ sources.rs  (validação, licença, download autorizado, ffprobe)                  │
│ analysis/   (frames, métricas, cenas, áudio)                                    │
│ highlights.rs (janelas, snapping, diversidade)  crop.rs (smart vertical)        │
│ render.rs (corte/encode)  music.rs  viral.rs  convert.rs  ai.rs  db.rs (SQLite) │
│ pipeline.rs (12 estágios, cancelamento, eventos)   bin/tiktake-cli.rs (testes)   │
└──────────────── FFmpeg / FFprobe (processos externos, locais) ──────────────────┘
```

* O núcleo é uma biblioteca Rust independente do Tauri. Isso permite testar o
  pipeline inteiro por CLI (`tiktake-cli`) e em testes automatizados.
* Todo processamento audiovisual é local. Só são enviados a serviços externos
  (opcionalmente) alguns JPEGs reduzidos quando o usuário ativa um provedor de IA.
* Progresso é derivado de trabalho real: frames lidos do pipe, `out_time` do
  `-progress` do FFmpeg, bytes baixados, itens concluídos.

## 3. Dependências

* Runtime: FFmpeg + FFprobe (PATH, pasta configurada ou `ffmpeg/` ao lado do .exe), WebView2 (já presente no Windows 10/11).
* Rust: tauri 2, reqwest (blocking), rusqlite (bundled), rustfft, zip, keyring, regex, walkdir, uuid, chrono, base64.
* Front: react 18, vite, tailwindcss 4, @tauri-apps/api, plugin-dialog, plugin-opener.
* Python/OpenCV/PySceneDetect: **não necessários** — detecção de cena e métricas foram implementadas em Rust sobre frames do FFmpeg (menos dependências para instalar no Windows).

## 4. Integrações que exigem credenciais

| Integração | Credencial | Custo |
|---|---|---|
| YouTube Data API v3 | API key (Google Cloud) | Gratuita (cota 10k unidades/dia; cada busca = 100) |
| Wikimedia Commons / Internet Archive | Nenhuma | Gratuito |
| Anthropic (Claude, multimodal) — opcional | API key | **Pago** — desligado por padrão, limite de requisições por execução |

## 5. Etapas

1. Interface, busca, descoberta, validação, importação.
2. Análise, cenas, seleção, cortes.
3. Crop vertical, preview, Music Matcher, Viral Score, export MP4.
4. Conversor, MP3, downloads, lote, ZIP.
5. Testes, otimização, build Windows.
