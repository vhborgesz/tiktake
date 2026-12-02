# Integrações e credenciais

Nenhuma integração é obrigatória. Sem chaves, o TikTake usa Wikimedia Commons, Internet Archive, sua pasta de footage e os arquivos e URLs que você informar.

## Onde as chaves ficam

* As chaves são salvas em **Configurações → Chaves de API** (*Settings → API keys* em inglês) e vão direto para o cofre do sistema operacional, pelo crate `keyring`:
  * Windows: Gerenciador de Credenciais (*Credenciais do Windows*, serviço `app.tiktake.desktop`)
  * macOS: Keychain
  * Linux: Secret Service (GNOME Keyring / KWallet)
* Elas **não** são gravadas no SQLite, em arquivos de configuração, em logs nem no repositório. O frontend só recebe um valor mascarado (`••••f3k9`, só os 4 últimos caracteres). A chave é lida pelo backend Rust no momento da chamada.
* Para remover: botão 🗑 ao lado da chave, ou apague a entrada `app.tiktake.desktop` no Gerenciador de Credenciais.

## YouTube Data API v3 (gratuita, com cota)

Usada para **buscar e mostrar metadados**. O YouTube não oferece, pela API oficial, acesso ao arquivo de vídeo para apps de terceiros, e o TikTake não contorna isso (sem yt-dlp, sem ripping). Por isso:

* Resultados de busca e links colados aparecem como **só preview**: player oficial (youtube-nocookie), abrir na fonte e timestamps sugeridos a partir dos capítulos da descrição.
* Um **link do YouTube pode ser fonte de projeto**: cole o link em *Gerar → Links* (ou use *Link do YouTube* na tela inicial) e clique em **Anexar arquivo** para indicar a sua cópia do vídeo, por exemplo o download do seu próprio vídeo no YouTube Studio (*Conteúdo → ⋮ → Baixar*). O link fica registrado como origem; a análise, os takes e a exportação usam o arquivo anexado.
* Sem chave, o título e o canal vêm do endpoint público **oEmbed** (`youtube.com/oembed`, sem cota). Vídeo privado/inexistente e incorporação desativada geram mensagens específicas. Se o YouTube não responder, o link entra sem título e com um aviso.
* No conversor, links do YouTube recebem uma mensagem explicando isso e a alternativa de converter um arquivo local.

1. Acesse <https://console.cloud.google.com/> e crie um projeto (ou use um existente).
2. *APIs & Services → Library* → **YouTube Data API v3** → *Enable*.
3. *APIs & Services → Credentials* → *Create credentials → API key*.
4. Recomendado: *Edit API key → API restrictions → Restrict key → YouTube Data API v3*.
5. No TikTake, abra **Configurações → Chaves de API → YouTube Data API v3**, cole a chave e clique em **Salvar**. O app testa a chave na hora com uma chamada `videoCategories.list` (custa 1 unidade de cota) e mostra *Chave válida* ou o motivo do erro: chave inválida, API não ativada no projeto, cota esgotada ou restrição de chave. O botão **Testar chave** repete o teste quando quiser.

Os passos acima também aparecem dentro do app, em Configurações, enquanto nenhuma chave estiver salva. Se a busca no YouTube estiver desligada, a tela Gerar mostra um aviso que leva direto para Configurações.

Custo: a API é gratuita, com cota de 10.000 unidades por dia por projeto. Cada busca custa 100 unidades. Com o padrão de 6 buscas por execução (+1 chamada de detalhes por busca), cada geração gasta cerca de 606 unidades, ou seja, ~16 gerações por dia. O limite pode ser ajustado em *Configurações → Busca de footage → Máx. de buscas por execução*. **Não é preciso ativar faturamento** no Google Cloud para essa API: não ative.

A mesma chave habilita, em *Configurações → Tendências musicais*, o chart *mostPopular* da categoria Música do YouTube por região. O app o rotula explicitamente como dado do YouTube, não do TikTok.

## Wikimedia Commons (sem chave)

API pública `commons.wikimedia.org/w/api.php`. Todo arquivo de vídeo público do Commons é *processável*. A licença (CC BY, CC BY-SA, CC0, domínio público…) aparece como informação de direitos no card, com o crédito exigido; licença ausente aparece como "Licença não informada", sem bloquear. O app envia um User-Agent descritivo, como a Wikimedia exige, e respeita `retry-after` em respostas 429. O conversor aceita links `commons.wikimedia.org/wiki/File:…` e `upload.wikimedia.org/…`.

## Internet Archive (sem chave)

APIs `advancedsearch.php` e `metadata/<id>`. Todo item com arquivo de vídeo público é *processável*; itens de acesso restrito (empréstimo/controlado) ou sem arquivo de vídeo ficam *indisponíveis*, com o motivo. A licença é a **declarada por quem enviou** e aparece como informação; sinais de material de terceiros (espelhos de YouTube, "official video", "full album"…) viram uma **nota** no card, não um bloqueio. O conversor aceita links `archive.org/details/<id>` (escolhe o arquivo de áudio ou vídeo do item) e `archive.org/download/…`.

## Links diretos de arquivo (sem chave)

Qualquer `https://…` que responda com um arquivo de áudio/vídeo (`Content-Type` de mídia, ou `octet-stream` com extensão de mídia) é baixado e processado, sem caixa de confirmação de direitos; o aviso de responsabilidade fica visível na tela. Páginas HTML, 401/403 (login ou permissão), 404 e arquivos acima do limite recebem mensagens específicas. Links de TikTok, Instagram, Facebook, X, Vimeo, Twitch, Spotify etc. não são baixados: a mensagem explica e sugere anexar a sua cópia.

## Anthropic Claude (opcional, **pago**)

Usado apenas para uma segunda opinião visual sobre os melhores candidatos (re-ranking). O app funciona completo sem isso.

1. Crie uma conta em <https://console.anthropic.com/>. O uso da API é cobrado por token, em conta separada da assinatura do Claude.ai.
2. *Settings → API keys → Create key*.
3. Cole em **Configurações → Chaves de API → Anthropic (Claude) API**.
4. Ative **Configurações → Reavaliação por IA → Permitir reavaliação por IA** e, em cada geração, o toggle de IA nas opções.

O que é enviado: por candidato, 3 JPEGs de 512 px de largura (a 15%, 50% e 85% do trecho) (sem vídeo e sem áudio) e um prompt curto. O número de requisições por execução é limitado (padrão 10, ajustável). O modelo padrão é `claude-opus-5-5`, ajustável em Configurações.

Custo: depende do modelo e do número de candidatos. Com o limite padrão, uma execução faz no máximo 10 requisições pequenas. Confira os preços atuais em <https://www.anthropic.com/pricing>. Se a requisição for recusada ou falhar, o ranking local é mantido e o motivo vai para o log.

## Sem integração com TikTok

Não há API pública do TikTok para buscar vídeos ou tendências de músicas sem parceria comercial. Por isso o TikTake **não** mostra "músicas viralizando no TikTok". As recomendações vêm da sua biblioteca local, e as tendências exibidas são apenas o chart do YouTube, identificado como tal.
