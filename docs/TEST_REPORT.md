# Relatório de testes — TikTake 0.1.0

Data: 2026-12-02 · Ambiente: contêiner Linux x86_64 (sem GPU), Rust 1.97, Node 22, FFmpeg 6.1.1, WebKitGTK (Tauri 2) sob Xvfb.

> **Sobre os dados de teste.** Todo o material usado é **sintético** e foi gerado por `scripts/make-testdata.sh` (padrões de teste do FFmpeg, fractais, blocos coloridos, tons e cliques). Nenhum resultado abaixo vem de footage real de artistas. Nomes como "Nova Test" são artistas fictícios de teste.

## Resumo

| Área | Resultado |
|---|---|
| Testes unitários (`cargo test --workspace`) | **15/15 passam** |
| Type-check + bundle do frontend (`npm run build`) | OK (JS 303 kB / 94 kB gzip; `check-i18n`: 355 textos) |
| Crate desktop (`cargo build -p tiktake`) | Compila sem warnings |
| App real (debug) sob Xvfb, fluxo GENERATE → RESULTS → CONVERT | OK, ver §3 |
| Build Windows (GitHub Actions, `windows-latest`) | **OK**: testes, frontend, FFmpeg e instaladores NSIS/MSI ([run 46901999831](https://github.com/vhborgesz/tiktake/actions/runs/46901999831)) |
| Formato 16:9, interface pt-BR, teste da chave do YouTube | OK, ver §7 |
| Nova política (sem bloqueio por licença), links do YouTube, editor de takes, conversores MP3↔MP4 e por URL | OK, ver §8 (com as limitações de rede deste ambiente indicadas lá) |

## 1. Testes unitários

`crates/tiktake-core`, 13 testes:

| Teste | Verifica |
|---|---|
| `analysis::frame::flat_vs_detailed` | Métricas de nitidez/contraste distinguem quadro liso de quadro detalhado |
| `analysis::frame::tracks_skin_on_right` | O centro do crop segue um sujeito à direita (> 0,78) |
| `crop::sizes` | Tamanho de saída 9:16 e 16:9 com limite de upscale de 1,8× |
| `crop::expr` | Expressão `crop` por partes com vírgulas escapadas |
| `discovery::matching` | Normalização e correspondência do nome do artista |
| `discovery::queries::plan_is_specific_and_interleaved` | Plano de buscas específico e intercalado por categoria |
| `discovery::local::blocks_platforms` | URLs diretas de plataformas de streaming ficam só como preview |
| `discovery::youtube::iso` / `chapters` | Duração ISO-8601 e capítulos da descrição (timestamps sugeridos) |
| `music::detects_tempo_of_click_tracks` | 75, 92, 128, 140, 150 e 170 BPM, com e sem graves, erro < 3% |
| `music::no_tempo_for_a_beatless_drone` | Drone sem pulso → "sem BPM" em vez de um palpite |
| `models::pipeline_event_fields_are_camel_case` | Regressão do bug real descrito em §4.1 |
| `viral::strong_take_scores_high` | Um take forte pontua alto, com componentes no intervalo |

## 2. Pipeline via CLI (`tiktake-cli`, mídia sintética)

| Caso | Esperado | Obtido |
|---|---|---|
| `synthetic_scenes.mp4` (95 s; trechos de movimento, estático, fractal, desfocado e bloco "pele") | Cortes de cena detectados; trechos estático e desfocado rejeitados | 11 cortes; destaques em 00:37–00:55 (fractal), 01:15–01:30 e 00:03–00:19; nenhum no trecho estático ou desfocado |
| Pedido de 5 highlights com só 3 momentos bons | Entregar 3 e avisar | 3 entregues + nota "Only 3 moment(s) met the quality bar… Weak cuts were not used" |
| `synthetic_black.avi` (quase preto) | Nenhum clipe | 0 de 51 janelas passam; etapas 8–9 *Skipped*; status `completed` com 0 highlights |
| `synthetic_short.mkv` (8 s) | Ignorado com motivo | `Skipped "synthetic_short": Too short (8s) for a 15s highlight` |
| `synthetic_vertical.mp4` (1080×1920 nativo) | Sem crop, resolução nativa | 1080×1920, modo `Native` |
| Fonte 1280×720 → 9:16 | Upscale limitado | 728×1296 (1,8×) com nota explicando o motivo |
| `synthetic_moving_subject.mp4` (sujeito a 36 px/s) | Crop rastreado acompanha | Modo `Tracked`; o sujeito permanece no quadro (conferido na thumbnail e nos frames) |
| `--audio mute` | Só stream de vídeo | Arquivo sem stream de áudio |
| `--audio mix` + biblioteca | Faixa recomendada mixada | H.264 728×1296 + AAC; faixa "Ambient 80" (match 73) |
| `--cancel-after 3` | Status cancelado, FFmpeg encerrado | `"status": "cancelled"`, "Run cancelled by user" |
| Saídas | MP4 + manifest + CSV | `TikTake_<Artista>_NN_mmss-mmss.mp4`, `tiktake_manifest.json`, `tiktake_timestamps.csv` |

### Música (BPM e categoria)

| Faixa sintética | BPM real | Detectado | Categoria |
|---|---|---|---|
| Rage 140 | 140 | 139,7 | Aggressive |
| Dark 150 | 150 | 152,0 | Aggressive |
| Ambient 80 (pad com pulso) | 80 | 80,7 | Atmospheric |
| Ambient (drone sem pulso, versão do script) | — | sem BPM | Atmospheric |

### Conversor

| Caso | Resultado |
|---|---|
| MKV → MP4, AVI → MP4, 480p | OK (H.264/AAC, faststart) |
| MP4 → MP3 320 kbps com fonte de ~131 kbps | OK + aviso: "Source audio is ~131 kbps; encoding at 320 kbps does not improve quality." |
| MP3 de vídeo sem áudio | Erro claro: `input has no audio stream` |
| Cancelamento | `cancelled`; nenhum arquivo parcial deixado (`.part` removido) |
| Nome já existente | Novo nome com sufixo, nunca sobrescreve |

## 3. App desktop real (Tauri, debug build, Xvfb 1440×900)

Conduzido com `xdotool` no binário real, sem dados simulados. Configuração de teste: pasta de footage com dois vídeos sintéticos em `Nova Test/`, biblioteca de música com as 3 faixas sintéticas, descoberta remota desligada.

* **GENERATE**: digitar "Nova Test" → GENERATE. As 12 etapas avançaram com progresso real (ex.: *Analyzing footage 88%*, *Rendering clip 3/3 86%*). Fontes mostradas como *Processable · User-provided* com poster frame. Resultado: 3 de 3 highlights (Viral Score 74, 64, 64) com thumbnails.
* **RESULTS**: grade com preview, duração, score, justificativa, música recomendada e tags. A badge *Fit framing* aparece no clipe que caiu no fallback. O modal de detalhes mostra os 8 componentes do score, metadados, a nota de upscale e 3 músicas recomendadas.
* **CONVERT**: 2 arquivos escolhidos pelo diálogo nativo → probe exibido (resolução, duração, fps, tamanho, "no audio") → Convert → 100%, 700 kB e 987 kB, botões abrir e mostrar na pasta.
* **SETTINGS**: status do FFmpeg, pastas, padrões, toggles de descoberta, chaves (somente mascaradas), aviso de custo da IA, biblioteca de músicas, chart do YouTube (exige chave).

## 4. Bugs encontrados e corrigidos nesta rodada

1. **Eventos do pipeline nunca chegavam à interface.** Em um enum, `serde(rename_all)` só renomeia as variantes, então os campos saíam como `run_id` e o filtro `runId` do frontend descartava tudo: a UI ficava em 0/12 enquanto o backend terminava. Corrigido com `rename_all_fields` + teste de regressão.
2. **Thumbnails quebradas.** O escopo do protocolo `asset:` do Tauri recusa pastas com ponto (`.thumbs`). Corrigido (`requireLiteralLeadingDot: false`).
3. **Etapa de música dizia "sem biblioteca"** com a pasta configurada. A pasta agora é importada automaticamente (arquivos novos, cancelável).
4. **BPM**: o bônus de subdivisão puxava pulsos limpos para metade do tempo (150 → 76), e tons estáticos recebiam BPM espúrio. Agora há consistência métrica em 2L, verificação explícita de dobra e um *gate* de variação do fluxo espectral (sem pulso → sem BPM).
5. **Categoria**: pad ambiente classificado como "Melodic Rap". Agora, poucos ataques + pouca dinâmica → Atmospheric.
6. **UI**: anel de foco dentro do campo de busca, `<select>` e spinners em tema claro, string de versão do FFmpeg com copyright, e rótulo "Artist recognition" (sugeria reconhecimento facial, que não existe), renomeado para "Person on screen + source match".

## 5. Descoberta online

* **Internet Archive e Wikimedia Commons**: as buscas funcionaram em testes anteriores (resultados reais filtrados por licença). Para artistas de hip-hop atuais, quase nada é *processable*, e isso é o esperado: o app mostra as fontes como *unverified*/*preview* em vez de processá-las.
* O download a partir de `dn*.ca.archive.org` e parte das chamadas ao Commons (HTTP 429, IP de saída compartilhado) foram bloqueados **pela rede deste ambiente**, então o fluxo completo "baixar do Commons/Archive → highlight" não foi validado ponta a ponta aqui.
* **YouTube**: não testado ao vivo (não há chave neste ambiente). O parse de respostas, a duração ISO e os capítulos estão cobertos por testes unitários.
* **IA (Claude)**: não testada ao vivo (sem chave, e serviço pago). O caminho está desligado por padrão.

## 6. Build Windows

* A compilação cruzada (`cargo xwin`) falhou porque a rede deste ambiente bloqueia o download do SDK/CRT do MSVC (`aka.ms` → 403 do proxy). Mesmo que funcionasse, geraria um `.exe` sem teste em Windows real.
* `.github/workflows/windows-build.yml` compila em `windows-latest`: frontend, testes do núcleo, download do FFmpeg (`scripts/fetch-ffmpeg.ps1`) e `tauri build` → instaladores NSIS e MSI como artefatos. A primeira execução ([run 46901999831](https://github.com/vhborgesz/tiktake/actions/runs/46901999831)) **passou** em 14 min. Em tags `v*`, o workflow também publica os instaladores numa Release do GitHub.
* O build compila e empacota no Windows, mas a interface **ainda não foi aberta numa máquina Windows real** por mim; o primeiro uso em Windows é o teste final.
* Código específico de Windows: `CREATE_NO_WINDOW` nos subprocessos do FFmpeg, `windows_subsystem = "windows"` em release, keyring `windows-native`.

## 7. Segunda rodada: 16:9, pt-BR e chave do YouTube

| Caso | Resultado |
|---|---|
| CLI `--orientation horizontal`, fonte 1280×720 | 1920×1080, modo `Native` (sem crop) |
| CLI `--orientation horizontal`, fonte vertical 1080×1920 | 1920×1080, modo `FitBlur`: quadro inteiro centralizado sobre fundo desfocado (conferido visualmente), em vez de um crop que manteria só ~32% da altura |
| App real, formato 16:9 escolhido no seletor rápido da tela Gerar | 3 de 3 highlights em 1920×1080 (Viral Score 77, 66, 65); a grade de Resultados muda para cartões horizontais |
| Interface em pt-BR (idioma "Português (Brasil)") | Todas as telas em português, incluindo etapas do pipeline, mensagens do backend, justificativas, tags e categorias de música; o build falha se faltar tradução (`check-i18n`: 288 textos) |
| Idioma "Sistema" | Segue o idioma do sistema operacional (pt* → pt-BR, outros → inglês) |
| Chave do YouTube inválida → Salvar | Chave guardada (mascarada `••••0000`), teste automático: "A chave é inválida… [badRequest]". Chave removida depois |
| Chave do YouTube válida | **Não testada** (não há chave neste ambiente) |

Textos gerados antes de trocar o idioma (notas e justificativas) continuam no idioma em que foram criados. Rótulos de score, tags e categorias são traduzidos na exibição, então funcionam também para highlights antigos.

## 8. Terceira rodada: nova política de processamento, links do YouTube, editor de takes e conversores

Todos os testes usam mídia sintética de `testdata/` e o binário real (CLI e app Tauri debug sob Xvfb 1440×900).

**Política / fontes**

| Caso | Resultado |
|---|---|
| Descoberta "Grateful Dead" no Internet Archive | Quase todos os itens viraram *Processável*; *Indisponível* só para itens sem arquivo de vídeo. Licença aparece como informação; espelhos viram nota |
| Arquivos locais | Processados sem nenhuma checagem de licença; selo "Sua fonte" |
| CLI sem artista, `--youtube LINK::arquivo` | 2 takes 1920×1080; o link vira fonte processável com o arquivo anexado |
| Link do YouTube sem arquivo | *Só preview*, com o motivo. O YouTube está bloqueado pelo proxy deste ambiente, então o oEmbed **não foi testado ao vivo**; o caminho de falha de rede funcionou ("Não foi possível consultar o YouTube…") |
| Link do TikTok | *Só preview*, com mensagem específica da plataforma |
| App: tela Gerar sem artista, link do YouTube + *Anexar arquivo* → GERAR | Pipeline completo (etapa "Buscando artista" pulada), 2 takes, card com selos PROCESSÁVEL + SUA FONTE |

**Editor de takes**

| Caso | Resultado |
|---|---|
| CLI `edit-take` substituindo 40–52,5 s | Take re-renderizado com 12,50 s exatos, arquivo antigo removido |
| CLI `edit-take --new` 60–75 s | Novo take #3 |
| Take de 0,5 s | Recusado: "Um take precisa ter pelo menos 1 segundo." |
| App: *Cortar take* no card da fonte, início 0:45 / fim 0:58 digitados, *Criar take* | Take #03 00:45–00:58, 13,0 s, 1920×1080, pontuado (Viral Score 55) e listado em Resultados |
| Análise por trecho vs. análise completa no mesmo intervalo | Métricas idênticas (consistência, hook, qualidade) |
| App: painel do take | Botões *Editar corte*, *Salvar MP4…*, *Abrir no editor*, *Mostrar na pasta* presentes |

**Conversores**

| Caso | Resultado |
|---|---|
| MP3 → MP4 1920×1080, fundo padrão | MP4 H.264/AAC, 60 s, 1,8 MB, em ~6 s |
| MP3 → MP4 1080×1920 com ondas sonoras | 11,5 MB, ~29 s (ondas renderizadas a 24 fps; conferido visualmente) |
| MP3 → MP4 1080×1080 com imagem | Imagem centralizada sobre cópia desfocada dela mesma |
| Imagem inválida | "Não foi possível ler a imagem selecionada (use JPG, PNG ou WEBP)." |
| Vídeo → MP3 192 kbps | MP3 válido + aviso de que a fonte tem ~131 kbps |
| URL `commons.wikimedia.org/wiki/File:Example.ogg` → MP3 | Baixado, convertido, nota com origem e licença (CC BY-SA 3.0) |
| URL direta `upload.wikimedia.org/…/Example.ogg` → MP3 | Baixado e convertido; nota "Link direto de arquivo…" |
| URL do YouTube | Mensagem: o YouTube não oferece o arquivo pela API oficial; alternativa YouTube Studio + arquivo local |
| `youtu.be/abc`, link do Instagram, texto "nada" | Mensagens específicas (não é vídeo / plataforma / link inválido) |
| URL de item do Internet Archive | Resolvido para o MP3 do item; o **download** foi bloqueado pelo proxy deste ambiente (servidores `ia*.us.archive.org`), e a mensagem final foi "Não foi possível baixar o arquivo (…). Verifique a conexão…". Nenhum arquivo parcial ficou para trás |
| App: aba MP3 → MP4, arquivo + imagem escolhidos pelo diálogo, Converter, *Salvar como…* | MP4 de 2,9 MB, nota "1920×1080 · sua imagem"; a cópia salva é idêntica byte a byte |
| App: aba Vídeo → MP3, *Por link*, YouTube → *Verificar link* | Mensagem específica + botão "Usar um arquivo do computador" |
| App: *Por link*, Commons → *Verificar link* → *Adicionar à fila* → Converter | Cartão com origem, tipo, tamanho e licença; na segunda tentativa a Wikimedia respondeu HTTP 429 (limite de requisições, depois de vários testes seguidos), e o app mostrou o erro depois das novas tentativas, sem travar |

Testes unitários: 15 (novo: validação de links do conversor sem rede).

## Limitações conhecidas

* **Presença do artista** é estimada (pixels com tom de pele, saliência e metadados da fonte). Não há reconhecimento facial de identidade, então o app não garante que a pessoa no quadro é o artista.
* **Crop rastreado** segue a saliência (movimento, bordas, pele), não um detector neural de rosto. Em cenas com várias pessoas ele pode escolher a errada; nesse caso, use o reenquadramento *Fit* no Results.
* **Categorias musicais** são heurísticas a partir de BPM, energia, brilho, graves e dinâmica, não um classificador treinado. O BPM de faixas com tempo ambíguo (trap em "half-time") pode sair dobrado ou pela metade.
* **Viral Score** é uma estimativa interna de retenção; não prevê views.
* **Licença do Internet Archive** é a declarada por quem enviou e não pode ser verificada pelo app.
* **YouTube**: o arquivo do vídeo não pode ser obtido por meio oficial. Para processar um vídeo do YouTube, anexe a sua cópia (ex.: download do seu vídeo no YouTube Studio). O oEmbed (título sem chave) não pôde ser testado ao vivo neste ambiente.
* **Conversão por URL** só funciona quando a fonte entrega o arquivo (link direto, Commons, Internet Archive). Páginas de streaming não são suportadas.
* **Preview de vídeo local no Linux**: o WebKitGTK precisa do plugin GStreamer para `asset://` (o Tauri o baixa em `tauri dev`/`tauri build`). No teste sob Xvfb com binário debug, os vídeos não tocaram dentro do app (os posters, sim). No Windows (WebView2) essa limitação não existe, mas isso ainda não foi verificado em uma máquina Windows.
* **Desempenho**: a análise é single-thread por vídeo e decodifica a 4 fps em 256 px (2 fps acima de 20 min, 1 fps acima de 1 h). Vídeos longos levam alguns minutos.

## Capturas de tela

Tiradas do app real durante os testes das §3 e §7 (mídia sintética): [`docs/screenshots/`](screenshots/). As capturas `08`–`10` mostram a interface em pt-BR e os cortes 16:9; `11`–`13` mostram o conversor MP3 → MP4, o editor de takes e um link do YouTube com arquivo anexado (§8). A captura de Settings é anterior à correção do tema dos `<select>` (§4.6). As capturas de Generate, pipeline e Results usam o build debug. O build release (`tauri build --no-bundle`) também foi aberto e carregou o frontend embutido sem servidor de desenvolvimento.
