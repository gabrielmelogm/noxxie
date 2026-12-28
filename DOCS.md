# Noxxie — Documentação

> 🎧 **Apresentação, download e instalação:** volte ao [README](README.md).

Aplicativo com Tauri 2, React, TypeScript e Rust. Contas, servidores com convites, mensagens persistidas, canais de voz WebRTC e configurações de microfone, saída de áudio e webcam. Interface em português.

## Contas, servidores e banco de dados

O backend em `apps/api` usa **Axum + SeaORM + PostgreSQL**. O desktop e a versão web acessam a mesma API HTTP; credenciais do PostgreSQL ficam no backend. A infraestrutura Docker fica em `infra/docker`.

Com Docker e Node.js instalados, na raiz:

```powershell
Copy-Item .env.example .env
npm ci
npm run services:up
```

No Linux, use `cp .env.example .env`. O comando `services:up` compila a API e a interface web, inicia PostgreSQL e aplica as migrações automaticamente. Abra **http://localhost:3001** para usar a versão web.

1. Clique em **Continuar com Google** (veja [Login com Google](#login-com-google)); a conta é criada no primeiro acesso.
2. Clique em **Criar meu servidor** ou no **+** da lateral e informe um nome.
3. Copie o convite exibido. Ele também está disponível em **Convidar amigos**.
4. Outra pessoa pode abrir o link no navegador, entrar/cadastrar-se e **Aceitar convite**, ou colá-lo em **Entrar em servidor** no app.
5. Dentro do servidor, clique em **Criar canal**, escolha **Texto** ou **Voz** e informe o nome. Qualquer membro pode criar canais; nomes são únicos dentro de cada servidor.
6. O botão de fones na lateral abre **Voz e vídeo**.

Os canais criados por outros membros aparecem em tempo real. Canais de texto têm envio de mensagens e histórico persistido, com carregamento das mensagens anteriores. Enter envia; Shift+Enter insere uma quebra de linha. Mensagens com falha podem ser reenviadas sem duplicação.

## Canais de voz e tempo real

Selecione um canal de voz e clique em **Entrar no canal de voz**. Autorize o microfone. Os participantes aparecem na lateral; durante a chamada, a interface indica quem está falando. Os controles permitem silenciar o microfone, desativar o áudio recebido (também silencia a transmissão) e sair.

A chamada continua enquanto você navega nos canais de texto, servidores e configurações. Cada conta participa de uma chamada por vez: entrar por outra aba/dispositivo substitui a participação anterior. Logout, fechamento e expiração de sessão encerram a participação. Ao perder a sinalização, o cliente libera os dispositivos e tenta entrar novamente após reconectar. O botão de sair cancela essa tentativa.

Em **Voz e vídeo → Dispositivos das chamadas**, escolha o microfone e a saída WebRTC. Essas preferências são salvas localmente. A saída usa `setSinkId` quando suportado; nos demais ambientes, usa a saída padrão do sistema. Os IDs do navegador são diferentes dos IDs CPAL/PulseAudio dos testes locais, por isso as seleções são explícitas. No aplicativo Linux, as listas vêm do motor de chamadas e usam os nomes do PulseAudio; um dispositivo salvo que sumiu cai no padrão do sistema. Os testes locais de áudio ficam desabilitados durante chamadas.

### Arquitetura

- A API Axum fornece `/api/realtime` via WebSocket autenticado no primeiro frame, sem token na URL. Ela distribui mensagens, presença e sinalização SDP/ICE.
- Mensagens são gravadas no PostgreSQL antes da publicação. O cliente usa `clientId` para reenvio idempotente e cursores para recuperar lacunas após quedas.
- O áudio trafega por **WebRTC em malha ponto a ponto**, com uma conexão por par de participantes. A API não transporta áudio. O limite de pessoas por sala e de telas compartilhadas ao mesmo tempo vem do **plano do dono do servidor** (padrão: 10 pessoas e 2 telas no Grátis, 20 e 5 no Pro), editável na aba **Administração** do app (veja "Planos e configuração remota"); consumo de upload e CPU cresce com o tamanho do grupo, por isso o máximo aceito é 25.
- A presença é efêmera e mantida na memória de **uma instância da API**. Ao reiniciar, clientes reconectam e sincronizam os canais. Executar múltiplas réplicas exige uma camada compartilhada de presença/sinalização.
- No navegador e no Windows (WebView2), a chamada usa o WebRTC da própria página.
- No Linux, o WebKitGTK das distribuições vem compilado **sem WebRTC** (há `getUserMedia`, mas não `RTCPeerConnection`), então a chamada roda no motor nativo `packages/call-engine` (`disc-call`): webrtc-rs com uma conexão por participante, microfone e saída pelo PulseAudio/PipeWire, voz em Opus e telas em H.264 (OpenH264, compilado junto). A interface só repassa a sinalização (as mesmas mensagens `voice.signal`) e desenha as telas recebidas como quadros JPEG. Por isso, clientes Linux, Windows e navegador conversam entre si.
- O motor nativo ainda não tem cancelamento de eco nem supressão de ruído (o navegador tem): no Linux, prefira fones de ouvido. Para receber a tela de um cliente Linux, o navegador precisa decodificar H.264 (Chrome, Edge e o WebView2 decodificam; Chromium de algumas distribuições e Firefox sem o OpenH264 não).

### STUN e TURN

No mesmo computador, use `localhost`. Entre computadores, publique a interface/API por **HTTPS** e permita o upgrade de **WebSocket/WSS** no proxy reverso. `VITE_API_URL` define também o endereço da sinalização.

A voz é WebRTC ponto a ponto: a API só faz a sinalização (WebSocket), e o áudio vai direto entre os participantes. STUN ajuda a descobrir endereços acessíveis, mas quando os participantes estão em redes diferentes (casas, operadoras ou estados distintos) o NAT costuma bloquear a conexão direta e o áudio precisa de **TURN**, que retransmite o áudio. Expor a API por **Cloudflare Tunnel** não resolve isso: o túnel só leva HTTP/WebSocket, não o UDP da mídia. Sem TURN, a sala abre e todos aparecem, mas o áudio não conecta.

#### TURN da Cloudflare (recomendado com Cloudflare Tunnel)

O TURN gerenciado da Cloudflare Realtime dispensa abrir portas no roteador ou ter IP público. No painel da Cloudflare, abra **Realtime > TURN Server**, crie uma chave e configure na raiz:

```dotenv
CLOUDFLARE_TURN_KEY_ID=<id-da-chave-turn>
CLOUDFLARE_TURN_API_TOKEN=<token-da-chave-turn>
```

Com as duas variáveis, `GET /voice/config` pede à Cloudflare credenciais válidas por 24 horas (`generate-ice-servers`) e devolve os servidores `stun:`, `turn:` e `turns:` dela. As credenciais ficam em cache por 12 horas, então a Cloudflare não é chamada a cada entrada em sala. O token fica só na API: não vai para o cliente nem para os logs. Se a Cloudflare falhar, a API registra um aviso e usa o STUN/TURN próprio abaixo, sem impedir a entrada na sala. O uso do TURN da Cloudflare é cobrado por tráfego retransmitido, com uma franquia gratuita; confira os limites no painel.

#### Coturn próprio

O Compose inclui Coturn no perfil `voice`. Configure na raiz:

```dotenv
STUN_URL=stun:stun.l.google.com:19302
TURN_URLS=turn:voz.exemplo.com:3478?transport=udp,turn:voz.exemplo.com:3478?transport=tcp
TURN_SECRET=<segredo-aleatorio-longo>
TURN_EXTERNAL_IP=<ip-publico-do-host-coturn>
```

Use o mesmo segredo na API e no Coturn. A API gera credenciais TURN temporárias por usuário (24 horas); o segredo não é enviado ao cliente. Gere um segredo, por exemplo, com `openssl rand -hex 32`.

```sh
docker compose --profile voice up --build -d
```

Publique **3478/TCP**, **3478/UDP** e **49160–49200/UDP** no host/firewall/NAT, preservando os números das portas. O DNS `voz.exemplo.com` deve apontar ao host Coturn; não passa pelo proxy HTTP da API. O perfil fornecido oferece TURN UDP/TCP; para redes que exigem TURN sobre TLS/443, configure um serviço TURN TLS e forneça a URL `turns:` em `TURN_URLS`.

Sem TURN da Cloudflare nem `TURN_URLS`, o cliente usa apenas STUN/conexões diretas. Testar em `localhost` não comprova conectividade entre redes diferentes.

### Contratos HTTP de chat

- `POST /api/servers/:id/channels`: `{ "name": "geral", "type": "text" | "voice" }`. A omissão de `type` assume `text` por compatibilidade.
- `GET /api/channels/:id/messages?before=<id>&limit=50`: histórico anterior. Para recuperar mensagens novas, use `after=<id>`, sem `before`. Limite máximo: 100.
- `POST /api/channels/:id/messages`: `{ "clientId": "<uuid>", "content": "Olá!" }`. De 1 a 4000 caracteres; repetir o mesmo envio retorna a mesma mensagem. Com `"gif": { "slug", "title", "url", "still", "width", "height" }` (um resultado de `/api/gifs`), o texto é opcional e o GIF vira um anexo com `provider: "klipy"`.
- `GET /api/gifs?q=<texto>&page=1`: GIFs do Klipy (busca; sem `q`, os mais populares), 24 por página, com `hasNext`. Veja [GIFs do Klipy](#gifs-do-klipy).
- `GET /api/link-preview?url=<link>`: a prévia de um link ainda no rascunho, no mesmo formato do `linkPreview` das mensagens. Para enviar sem prévia, mande `"linkPreview": false` no `POST` da mensagem. Veja [Prévia de links](#prévia-de-links).
- `GET /api/voice/config`: configuração ICE autorizada para a sessão.
- `PATCH /api/me`: `{ "name": "Ana", "pronouns": "ela/dela", "bio": "Sobre mim", "banner": "brand" }`. Todos os campos são opcionais; só os enviados mudam. Nome de 1 a 32 caracteres (mesma regra do cadastro), pronomes até 40, “Sobre mim” até 190 (aceita quebras de linha) e `banner` entre `brand`, `green`, `amber`, `red` e `graphite`. `avatarGif` e `bannerGif` recebem um GIF do Klipy (mesmo formato do envio de mensagem) para a foto e o banner, ou `null` para removê-lo. A mudança é enviada como `user.updated` pelo tempo real para os membros dos mesmos servidores e para os outros dispositivos da conta; as salas de voz recebem um novo `voice.participants` com o nome atualizado.
- `PUT /api/me/avatar`: a foto de perfil, com a imagem já recortada em quadrado como corpo (PNG, JPEG ou WebP, até 2 MB) e o `Content-Type` dela. A API confere os bytes, reduz para 256 × 256 e recodifica em WebP, sem os metadados. Responde o mesmo JSON do `PATCH /api/me`, com `avatarSource: "upload"`, `avatar` relativo (`/api/files/<id>/avatar.webp`) e `avatarBytes` (o espaço que a foto ocupa; `null` para as outras fotos). A foto é um arquivo da pessoa: conta na cota e aparece em **Seus arquivos**. Trocá-la por outra foto, um GIF ou a do Discord apaga o arquivo anterior, e apagá-la em **Seus arquivos** remove a foto do perfil. Erros: `413` (tamanho), `415` (formato), `400` (imagem ilegível) e `507` (sem espaço).
- `DELETE /api/me/avatar`: remove a foto, de onde quer que ela venha. Entrar com o Google não traz a foto de volta: no banco, `avatar_source` fica `none` (nulo para os apps).
- `GET /api/search?q=<texto>&before=<id>`: busca global (Ctrl+K). Retorna `channels` (canais e salas pelo nome), `people` (pessoas que compartilham algum servidor com você) e `messages` (conteúdo, com índice de texto completo `messages_search` e busca por prefixo), sempre restritos aos servidores de que você participa. As mensagens vêm da mais nova para a mais antiga, 20 por página; passe `nextCursor` como `before` para a próxima página (que traz só mensagens). `q` deve ter de 1 a 100 caracteres.

Todos exigem sessão; operações nos canais exigem associação ao servidor e o tipo correto de canal.

O login é feito somente com Google. A sessão é revogável e continua ativa ao fechar e reabrir o app: o token fica no `localStorage` do cliente. Ela expira após 30 dias sem uso, e cada uso renova esse prazo. Sair da conta revoga a sessão no servidor. O banco guarda somente o hash do token. Servidores, membros, convites e canais ficam no PostgreSQL. Convites são reutilizáveis e valem pelo tempo escolhido ao criar (1 hora, 1 dia, 7 dias, 30 dias, que é o padrão, ou sem expiração) e, se quem criou escolher, para um número limitado de pessoas (de 1 a 100; só quem ainda não é membro gasta um uso); cada um guarda quem o criou. Um servidor pode ter até 100 convites ativos. Em **Configurações do servidor › Convites**, quem tem **Criar convite** cria, copia e revoga os próprios convites, e quem tem **Gerenciar servidor** vê e revoga os de todos. Convites expirados ou esgotados respondem `410`. Aceitar o mesmo convite duas vezes não duplica a associação.

Para parar os serviços mantendo os dados:

```powershell
npm run services:down
```

### Encaminhar mensagens

`POST /api/channels/:id/messages/:mensagem/forward` com `{ "destinations": [{ "channelId", "clientId" }], "comment": "" }` copia uma mensagem para até 5 canais ou conversas. O comentário é opcional e tem até 500 caracteres. Quem encaminha precisa ler a origem e poder escrever em cada destino.

- A resposta é `{ "results": [...] }`, na ordem do pedido, com `message` ou `error` e `status` por destino: um destino recusado não impede os outros. Repetir o mesmo `clientId` devolve a mesma mensagem. Cada destino conta como uma mensagem no limite de envio.
- A mensagem criada traz `forwarded`: `comment`, `content`, `attachments`, `author`, `sentAt` e `origin`. O `content` e os `attachments` de fora repetem a cópia para os apps antigos, a busca e as notificações; quem conhece `forwarded` mostra só ele.
- `origin` depende de quem lê, tanto no HTTP quanto no tempo real: `channel` (com nomes e ids), `private` (canal privado sem acesso), `server` (servidor de que a pessoa não participa), `direct` (conversa direta; os ids só vão para os dois participantes, e o autor também) ou `unknown` (canal excluído).
- Os arquivos não são copiados. Se quem enviou apagar o original ou o arquivo, a cópia mostra que a mídia foi excluída. Se um administrador remover o original, o texto e a mídia somem das cópias.
- Editar uma mensagem encaminhada muda só o comentário.

### Bloqueio de pessoas

`GET /api/blocks` lista quem a pessoa bloqueou (`[{ user, createdAt }]`); `PUT` e `DELETE /api/blocks/:id` bloqueiam e desbloqueiam. Bloquear desfaz a amizade ou o pedido. Enquanto houver bloqueio, em qualquer direção, a API recusa (403) abrir a conversa direta, enviar, editar, reagir e fixar nela, pedir amizade e chamar para uma sala de voz; o histórico continua legível. Quem bloqueou não recebe push do que a outra pessoa envia ou de quando ela entra numa sala. Os outros aparelhos de quem bloqueou recebem `blocks.changed`; a pessoa bloqueada não é avisada (`profile.blocked` só vale do lado de quem bloqueou). As duas pessoas podem estar na mesma sala de voz: a sala é do servidor. Os clientes ocultam nos canais as mensagens de quem foi bloqueado.

### Categorias e ordem dos canais

Quem tem **Gerenciar canais** cria até 50 categorias por servidor e muda a ordem de categorias e canais; os outros só veem e recolhem. O código está em `apps/api/src/categories.rs`.

- `GET /api/servers/:id/categories`: as categorias que a pessoa vê, em ordem: `[{ id, serverId, name, private, people?, collapsed }]`. `people` (quantas pessoas veem) só vem nas privadas.
- `POST /api/servers/:id/categories`: `{ "name", "private"?, "roles"?, "members"? }`. Nome de 1 a 40 caracteres.
- `PATCH /api/categories/:id`: `{ "name"?, "access"?: { private, roles, members } }`. `access` é reaplicado aos canais dela. `GET /api/categories/:id/access` devolve o acesso atual.
- `DELETE /api/categories/:id?channels=keep|delete`: com `keep` (padrão), os canais ficam sem categoria, depois dos que já não tinham; com `delete`, são apagados junto.
- `PUT` e `DELETE /api/categories/:id/collapse`: recolhe e expande só para a pessoa, em todos os aparelhos dela.
- `POST /api/servers/:id/channels/move`: uma mudança de lugar, `{ "type": "channel", "id", "categoryId", "beforeId" }` ou `{ "type": "category", "id", "beforeId" }`. `beforeId` nulo põe por último; `categoryId` nulo tira das categorias. Responde `409` quando a lista mudou no meio.
- `GET /api/servers/:id/channels` já vem na ordem de exibição e com `categoryId`; `POST` aceita `categoryId`.

O acesso de uma categoria privada é copiado para os canais dela (`channel_roles`, `channel_members`), e `privacy::sees!` continua sendo a única regra de quem vê um canal. Um canal que sai da categoria mantém o acesso que tinha. Quem não vê a categoria nunca recebe o nome nem o id dela, e um canal que a pessoa não vê não é apagado nem aberto por ela pela categoria. Eventos: `categories.changed` e `channels.changed` (recarregar as duas listas) e `category.collapsed` (só para a própria pessoa).

### Temas personalizados

Em **Configurações → Temas** é possível importar um tema por arquivo `.json` (arrastando ou escolhendo o arquivo, até 200 KB) ou por um link público `https://` (o servidor precisa permitir CORS, como o GitHub raw ou um Gist). Formato:

```json
{ "name": "Aurora", "author": "Gabi Nunes", "base": "dark", "colors": { "brand": "#1fb5a3", "surface": "#0f1d24" } }
```

`base` é `light` ou `dark`; as cores usam os nomes dos tokens do design system (lista em `apps/desktop/src/lib/theme.ts`, que deve acompanhar `styles.css`) no formato `#rrggbb` ou `#rgb`. O que faltar vem da base. Campos, nomes de cor ou valores desconhecidos rejeitam o arquivo sem mudar o tema atual. Cores de texto abaixo de 4,5:1 de contraste com seus fundos são ajustadas na importação, e a tela informa quais foram. Os temas e a escolha ficam no `localStorage` e valem após reiniciar o app.

### Denúncias e suspensão

Qualquer pessoa denuncia uma mensagem que pode ler (`POST /api/channels/:id/messages/:message/report`) ou alguém com quem tem servidor, amizade ou conversa em comum (`POST /api/users/:id/report`), com `{ "reason": "spam" | "harassment" | "hate" | "sexual" | "minors" | "violence" | "impersonation" | "other", "details"?: "até 1000 caracteres" }`. A resposta é 204, também quando a mesma pessoa repete uma denúncia ainda aberta. A API guarda uma cópia do conteúdo em `reports`; quem foi denunciado não é avisado.

Os administradores (`ADMIN_EMAILS`) respondem na aba **Administração**: `GET /api/admin/reports` (abertas; `?resolved=true` para as respondidas), `POST /api/admin/reports/:id/resolve` `{ "removeMessage"?: bool, "banServerIds"?: [ids, até 100], "suspend"?: bool }` (sem nenhuma ação, descarta), `POST /api/admin/reports/:id/reopen` e `PUT`/`DELETE /api/admin/users/:id/suspension`. As denúncias da mesma mensagem, ou da mesma pessoa, aparecem e são respondidas juntas (`id` é a mais antiga). Banir vale para os servidores em que a pessoa está e que não são dela, com o mesmo efeito do banimento feito no servidor. Se uma das ações pedidas não puder ser feita, nenhuma é. Administradores não podem ser banidos nem suspensos. Reabrir não desfaz o que foi feito. Suspender encerra as sessões na hora e impede novo login. As denúncias respondidas são apagadas 180 dias depois, quando a lista é aberta.

A mensagem removida pela moderação vira um aviso no lugar: `moderated` (`message`, ou `media` quando só tinha arquivos) e o texto "Mensagem excluída por burlar as regras." ou "Mídia excluída por burlar as regras.", que os apps antigos já mostram. `moderated` também vem na mensagem citada em uma resposta e na prévia da última mensagem das conversas diretas. Os arquivos, as reações e a fixação somem, e os apps recebem `message.updated`. O aviso não pode ser editado, respondido, reagido, fixado nem denunciado, e não aparece na busca. O texto original fica só na cópia da denúncia.

### Desenvolvimento da API

`npm run dev:api` sobe apenas o PostgreSQL no Docker (aguardando o healthcheck) e executa a API localmente:

```powershell
npm run dev:api
```

Em outro terminal, execute `npm run dev:web` ou `npm run dev` no Windows. O Vite encaminha `/api` para `http://127.0.0.1:3001`; o desktop usa essa API local por padrão. O `.env` da raiz é lido pela API e pelo Vite. A API serve o conteúdo de `apps/desktop/dist` quando disponível (`npm run build`).

Para iniciar somente o banco (por exemplo, antes de executar `cargo run` diretamente), use `npm run db:up`.

Se o seu banco local é de antes da troca de nome, renomeie o usuário e o banco (`discvoice` → `noxxie`) para não perder os dados, e depois troque a `DATABASE_URL` do `.env` como no `.env.example`, mantendo a sua senha:

```sh
npm run db:up
docker compose exec db psql -U discvoice -d postgres -c "CREATE ROLE renomeia SUPERUSER LOGIN"
docker compose exec db psql -U renomeia -d postgres -c "ALTER DATABASE discvoice RENAME TO noxxie" -c "ALTER ROLE discvoice RENAME TO noxxie"
docker compose exec db psql -U noxxie -d postgres -c "DROP ROLE renomeia"
```

Não execute a API local e o container da API ao mesmo tempo: ambos usam a porta 3001. PostgreSQL usa a porta local 5433, configurável por `POSTGRES_PORT`. Se alterar usuário/senha/porta, ajuste também `DATABASE_URL` para execução local.

### Desenvolvimento no WSL ou Linux

No WSL/Linux, `npm run dev:api` usa o toolchain Linux do Rust e precisa das bibliotecas de desenvolvimento do sistema. Se o build falhar com `cannot open Scrt1.o`, `cannot open crti.o` ou `unable to find library -lc`, instale:

```bash
sudo apt update
sudo apt install -y build-essential pkg-config
```

Depois execute novamente:

```bash
npm run dev:api
```

Sem acesso a `sudo`, use o Docker, que já contém o toolchain e as bibliotecas necessárias:

```bash
npm run services:up
```

A API e a interface web ficam em **http://localhost:3001**. Nesse caso, não rode `npm run dev:api` ao mesmo tempo.

No WSL, use `npm run dev:web` para visualizar a interface no navegador. No Linux com desktop, o aplicativo nativo também roda (veja abaixo).

### Executar no Linux

O áudio nativo usa a API do PulseAudio, atendida pelo PipeWire (`pipewire-pulse`) nas distribuições atuais. A webcam também é capturada pelo motor nativo, pelo portal de câmera (`xdg-desktop-portal`) e PipeWire via GStreamer: a captura do próprio WebKitGTK corrompe os quadros do PipeWire. O teste de compartilhamento de tela segue o mesmo caminho, pelo portal ScreenCast, que abre o seletor de telas e janelas do próprio desktop (GNOME, KDE, wlroots). Instale as bibliotecas de desenvolvimento do Tauri, do PulseAudio e do GStreamer:

```bash
# Fedora (em sistemas imutáveis, como Silverblue/Kinoite, dentro de um toolbox/distrobox)
sudo dnf install -y pulseaudio-libs-devel webkit2gtk4.1-devel libsoup3-devel gtk3-devel librsvg2-devel \
  gstreamer1-devel gstreamer1-plugins-base-devel gstreamer1-plugins-good pipewire-gstreamer cmake gcc-c++

# Debian/Ubuntu
sudo apt install -y libpulse-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev libgtk-3-dev librsvg2-dev build-essential pkg-config \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-plugins-good gstreamer1.0-pipewire cmake
```

O `cmake` e o compilador C++ compilam o Opus e o OpenH264 usados pelo motor de chamadas. Depois execute `npm run dev` para desenvolvimento ou `npm run build:linux` para gerar `.deb` e `.rpm` em `target/release/bundle/`. O AppImage publicado nas releases sai de `npm run build:appimage` (em `target/release/bundle/appimage/`, com os plugins do GStreamer embutidos); para gerá-lo também são necessários `patchelf`, `file` e os pacotes `gstreamer1.0-plugins-base`, `gstreamer1.0-gl` e `gstreamer1.0-pipewire`, e em máquinas sem FUSE use `APPIMAGE_EXTRACT_AND_RUN=1`. O build do AppImage baixa a fonte de emoji Noto Color Emoji em CBDT (`apps/desktop/scripts/emoji-font.mjs`, versão e sha256 fixados) e a empacota com uma configuração do fontconfig (`apps/desktop/src-tauri/appimage/fonts.conf`) que o app ativa ao abrir (`FONTCONFIG_FILE`). Essa configuração recusa as fontes coloridas do sistema: o WebKitGTK do Ubuntu 22.04 que vai no AppImage aborta ao desenhar emoji COLRv1 (como a `Noto-COLRv1.ttf` do Fedora) com a FreeType mais nova do sistema. Para reproduzir o AppImage da release, com os decodificadores de H.264 e AAC, siga o passo "Pick the GStreamer plugins for the AppImage" de `.github/workflows/desktop.yml`: ele instala o `gstreamer1.0-plugins-bad` e aponta `GSTREAMER_PLUGINS_DIR` para uma cópia dos plugins que leva só o `videoparsersbad`, o `openh264` e o `faad` dele.

Vídeos MP4 em H.264 e áudio AAC nos chats dependem de decodificadores do GStreamer. O AppImage já os traz; no `.deb` e no `.rpm` eles vêm do sistema e entram como dependência recomendada (o `apt` e o `dnf` instalam por padrão). Se um vídeo não tocar, instale o pacote da sua distribuição: no Ubuntu/Debian, `gstreamer1.0-libav`; no Fedora, `gstreamer1-plugin-openh264` (repositório `fedora-cisco-openh264`) ou `gstreamer1-plugin-libav`; no openSUSE, `gstreamer-plugins-libav`.

O Flatpak das releases (`apps/desktop/flatpak/dev.noxxie.desktop.yml`) reempacota o binário do `.deb` no runtime `org.gnome.Platform`, que já traz o WebKitGTK 4.1, o GStreamer com o plugin do PipeWire e o PulseAudio; só a biblioteca da bandeja (AppIndicator) é compilada, a partir dos módulos copiados do Flathub em `shared-modules/`. Para gerá-lo, copie o `.deb` para `apps/desktop/flatpak/noxxie.deb` e, nessa pasta, rode `flatpak-builder --user --force-clean --repo=repo build dev.noxxie.desktop.yml` e `flatpak build-bundle repo noxxie.flatpak dev.noxxie.desktop --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo` (precisa do `org.gnome.Sdk` da mesma versão). Dentro do sandbox, câmera, tela e links passam pelos portais; as permissões extras são o PulseAudio, a rede, a bandeja (`org.kde.StatusNotifierWatcher`), as notificações (`org.freedesktop.Notifications`) e o socket do Discord para o Rich Presence. O Flatpak não se atualiza sozinho: o app avisa da versão nova (plataforma `linux-x86_64-flatpak` nos manifestos de atualização) e o botão abre no navegador `/api/update/download/linux-x86_64-flatpak`, um link assinado para o novo `.flatpak`.

Os testes do backend PulseAudio usam um *null sink*, sem tocar alto-falantes nem microfone:

```bash
pactl load-module module-null-sink sink_name=noxxie_test
cargo test -p disc-audio -- --ignored pulse
pactl unload-module module-null-sink
```

O teste da webcam usa a câmera real pelo portal e descarta os quadros (nada é gravado nem exibido):

```bash
cargo test -p disc-video -- --ignored pipewire::
```

A captura de tela pode ser validada sem o app. O teste abaixo lê um nó de vídeo PipeWire local pelo mesmo pipeline do app (redimensionamento, limite de quadros e JPEG). Crie o nó em um terminal e passe o ID dele (veja com `pw-dump`) em outro:

```bash
gst-launch-1.0 videotestsrc is-live=true ! video/x-raw,format=BGRx,width=2560,height=1440,framerate=60/1 \
  ! pipewiresink mode=provide stream-properties="props,node.name=noxxie-test,media.class=Video/Source"
NOXXIE_TEST_NODE=<id> NOXXIE_TEST_FPS=30 cargo test -p disc-video -- --ignored scales_and_throttles
```

Para passar pelo portal de verdade, `cargo run -p disc-video --example screen_probe 20` abre o seletor do sistema, informa o que foi compartilhado e quantos quadros chegaram, e encerra depois de 20 s (fechando o seletor se ele ainda estiver aberto).

### Se a API não conectar ao PostgreSQL

O erro `PoolTimedOut` significa que a API não conseguiu abrir conexão com o banco dentro do tempo limite. Verifique, nesta ordem:

1. O **Docker Desktop** está aberto e o comando `docker compose ps` mostra o serviço `db` como `healthy`.
2. Inicie o banco e aguarde o healthcheck: `npm run db:up`.
3. Confira no `.env` se `DATABASE_URL` usa a mesma porta e senha de `POSTGRES_PORT` e `POSTGRES_PASSWORD`. O padrão é `127.0.0.1:5433`.
4. Veja os logs do banco: `docker compose logs db`.
5. Se a porta 5433 já estiver em uso, altere `POSTGRES_PORT` e `DATABASE_URL` juntos no `.env`.

Se você executou `npm run services:up`, a API já está rodando no container: acesse **http://localhost:3001** em vez de rodar `npm run dev:api`, pois os dois usam a porta 3001.

### Convites entre computadores

Publique a API e a interface web em uma origem HTTPS acessível aos participantes. Configure:

```dotenv
PUBLIC_WEB_URL=https://comunidade.exemplo.com
CORS_ORIGINS=https://comunidade.exemplo.com,https://tauri.localhost,http://tauri.localhost,tauri://localhost
VITE_API_URL=https://comunidade.exemplo.com/api
```

`PUBLIC_WEB_URL` define os links de convite; `PUBLIC_WEB_URL` é sempre aceita como origem (HTTP e WebSocket `/api/realtime`); `CORS_ORIGINS` acrescenta as demais, como o Tauri. `VITE_API_URL` é incorporada ao **compilar o desktop**, portanto configure-a antes de gerar o instalador. Se a URL pública dos convites não for `https://app.noxxie.io`, configure `VITE_WEB_URL` com o mesmo valor de `PUBLIC_WEB_URL` ao compilar o desktop para reconhecer os cartões de convite no chat. O frontend web do Docker usa `/api` na própria origem. Termine HTTPS no proxy reverso que encaminha para a porta 3001. Configure também uma senha própria para o banco em `POSTGRES_PASSWORD`.

Os links são convites web; no desktop, use **Entrar em servidor** para colar o link. Links `localhost` servem somente para uso no mesmo computador.

### Aceite dos termos

`GET /api/me` e o login trazem `termsPending` e `termsVersion`. Com `termsPending: true`, o app mostra a tela de aceite e envia `POST /api/me/terms` `{ "version": "<termsVersion>" }`, que devolve a conta; outra versão dá 409. O aceite (versão e data) fica na conta e vale em todos os aparelhos. Para pedir de novo, mude `VERSION` em `apps/api/src/terms.rs` junto com `TERMS_UPDATED` do site.

Com `REQUIRE_TERMS=true`, criar conteúdo antes do aceite dá 403 `{ "error": "…", "code": "terms_required" }`. Fica desligado por padrão: ligue só quando todos os apps publicados tiverem a tela.

### Login com Google

O login é feito somente com Google (OAuth 2.0 com PKCE). O app obtém um código de autorização e a API o troca pelo token no Google, com o segredo do cliente, que fica apenas na API. Contas antigas, criadas com e-mail e senha, são vinculadas automaticamente pelo e-mail verificado no primeiro login.

No [Google Cloud Console](https://console.cloud.google.com), em **Google Auth Platform**:

1. **Branding**: nome do app, e-mail de suporte e domínio autorizado (ex.: `exemplo.com`).
2. **Audience**: tipo **External**. Em modo *Testing*, adicione as contas em *Test users*; para liberar a todos, use **Publish app**. Os escopos `openid email profile` não exigem verificação.
3. **Clients**, criar dois clientes:
   - **App para computador** (Desktop app): não precisa de URI de redirecionamento, pois o Google aceita qualquer `http://127.0.0.1:<porta>`.
   - **Aplicativo da Web**: em *Origens JavaScript autorizadas*, coloque `https://comunidade.exemplo.com` e `http://localhost:1420`. Em *URIs de redirecionamento autorizados*, coloque `https://comunidade.exemplo.com/auth/google/callback` e `http://localhost:1420/auth/google/callback`.

```dotenv
GOOGLE_DESKTOP_CLIENT_ID=...apps.googleusercontent.com
GOOGLE_DESKTOP_CLIENT_SECRET=...
GOOGLE_WEB_CLIENT_ID=...apps.googleusercontent.com
GOOGLE_WEB_CLIENT_SECRET=...
```

Se o cliente da plataforma (desktop ou web) não estiver configurado, **Continuar com Google** mostra um aviso em vez de abrir o login.

### Login com a Apple

Só no app do iPhone (a App Store exige uma opção equivalente ao Google e ao Discord). `GET /api/auth/apple/config` diz se está ativo. O app gera um nonce, manda à Apple o SHA-256 dele em hexadecimal e envia `POST /api/auth/apple` `{ identityToken, authorizationCode, nonce, name? }` com o nonce original. A API confere assinatura, emissor, audiência, validade e nonce do token e troca o código por um token de renovação, guardado criptografado e usado só para revogar o acesso na Apple quando a conta é excluída.

A conta é reconhecida pelo identificador da Apple. No primeiro acesso, se já existir uma conta com o mesmo e-mail verificado, as duas são vinculadas, como no Google. Com o e-mail oculto, a conta é nova.

Configure `APPLE_TEAM_ID`, `APPLE_KEY_ID` e `APPLE_KEY` (veja `.env.example`). Trocar a chave impede revogar o acesso de quem entrou antes da troca e não voltou a entrar.

### Integração com o Discord

Duas funções usam o mesmo aplicativo do Discord (somente leitura):

- **Importar canais** (dono do servidor, botão **Importar do Discord** na barra de canais): instala o bot em um servidor do Discord e traz o histórico de canais de texto para canais do Noxxie, **uma vez**. O histórico é importado do mais antigo para o mais novo, 100 mensagens por requisição (`after=<último id>`), com autor, data e texto; menções por id (`<@123>`, `<#456>`, emojis próprios) viram texto legível. Enquanto importa, o canal fica bloqueado para envio, para as mensagens novas não se misturarem ao histórico. Ao terminar, ele vira um canal comum do Noxxie, e mensagens enviadas depois no Discord não são trazidas. Mensagens nunca se repetem (`discord_id` único por canal), limites de requisição (429 e `X-RateLimit-*`) são respeitados com nova tentativa, e falhas de permissão aparecem no diálogo com **Tentar de novo** ou **Concluir com o que já foi importado**.
- **Mídias importadas**: os links de anexos do Discord expiram, então imagens, vídeos e arquivos de até 25 MB são copiados para a API (`UPLOADS_DIR`, no Docker o volume `api-uploads`) e servidos em `/api/files/<id>/<nome>`. O link é aleatório, como na CDN do Discord: quem tem o link abre o arquivo. Imagens, vídeo e áudio aparecem no app com prévia e visualizador; outros tipos baixam, e nenhum arquivo servido executa scripts (`Content-Security-Policy: sandbox`, `nosniff`). Anexos maiores ou com link já expirado ficam como cartão com o link original.
- **Atividade** (cada pessoa, em **Configurações → Conexões**): vincula a conta do Discord (escopo `identify`) e mostra no perfil o que ela está jogando, ouvindo ou assistindo. O Discord não entrega a atividade de outros apps por OAuth; ela vem do bot (intent `GUILD_PRESENCES`), então só aparece para quem está em algum servidor do Discord que tenha o bot. A pessoa pode desligar o compartilhamento a qualquer momento. As atividades ficam só em memória e vão apenas para quem compartilha um servidor com ela (evento `activity.updated`, `GET /api/activities`). A miniatura (capa do Spotify, arte do jogo, vídeo do YouTube) vem de `assets` da presença; jogos detectados sem imagem própria usam o ícone do aplicativo (`GET /applications/<id>/rpc`, guardado em memória). O app carrega essas imagens direto das CDNs do Discord, Spotify, YouTube e Twitch.
- **No Discord, “Em um canal de voz”** (Rich Presence, opção em **Configurações → Conexões**, ligada por padrão): enquanto a pessoa está numa sala de voz, o app desktop mostra no perfil dela no Discord “Noxxie · Em um canal de voz · <sala> · <servidor>” com o tempo decorrido. A API do Discord não deixa um app definir a presença de outra pessoa, então isso usa o socket local do cliente Discord (`discord-ipc-N`: pipe nomeado no Windows, socket Unix no Linux, incluindo Flatpak e Snap) com o mesmo *Client ID* (exposto em `GET /api/discord` como `clientId`). Só funciona com o Discord desktop aberto no mesmo computador; se ele abrir depois, o app tenta de novo a cada 15 s. A API ignora essa atividade ao ler a presença, para o perfil no Noxxie não mostrar “Jogando Noxxie”.

No [Discord Developer Portal](https://discord.com/developers/applications), crie um aplicativo:

1. **OAuth2 → Redirects**: adicione `<PUBLIC_WEB_URL>/api/discord/callback` (ex.: `https://comunidade.exemplo.com/api/discord/callback` e, localmente, `http://localhost:3001/api/discord/callback`). Copie *Client ID* e *Client Secret*.
2. **Bot**: gere o token. Em *Privileged Gateway Intents*, ative **Presence Intent** (atividades) e **Message Content Intent** (sem ele as mensagens importadas chegam sem texto). Acima de 100 servidores, o Discord exige verificação para manter essas intents.
3. O bot pede só **Ver canal** e **Ler histórico de mensagens**. Canais com permissões próprias que escondem o bot aparecem como “Sem permissão para ler”.
4. **Rich Presence → Art Assets**: envie a logo do Noxxie (512×512) com o nome `logo`. O nome do aplicativo no portal é o que aparece em “Jogando …”, então use **Noxxie**.

```dotenv
DISCORD_CLIENT_ID=...
DISCORD_CLIENT_SECRET=...
DISCORD_BOT_TOKEN=...
```

Sem essas três variáveis a integração fica desativada e a interface avisa. A API mantém uma única conexão de gateway; rode só uma instância da API com o bot configurado.

### Filtro de conteúdo impróprio

A API recusa (400) textos com insultos de ódio ou termos usados para trocar material de abuso infantil, em pt-BR, inglês e espanhol: mensagens (envio e edição), nome, pronomes e "Sobre mim", nome e descrição de servidor, nomes de canal e de cargo. A lista fica em `apps/api/src/content_filter.rs` e só tem palavras inteiras e expressões sem uso inocente; o que depende do contexto fica para as denúncias e a moderação. Acentos, maiúsculas, trocas como `4` por `a`, letras repetidas e letras separadas não escapam do filtro. Tudo roda na própria API, sem serviço externo.

O histórico importado do Discord não passa pelo filtro. Imagens também não: não há classificador, e o caminho é a denúncia. Os GIFs vêm do Klipy com `content_filter=medium`.

### GIFs do Klipy

O botão **GIF** do campo de mensagem (canais de texto, mensagens diretas e chat das salas de voz) abre a busca do [Klipy](https://klipy.com), com os GIFs em alta e uma prévia antes de enviar. Em **Configurações → Perfil**, o mesmo seletor escolhe um GIF para o avatar e outro para o banner, que aparecem animados no cartão de perfil.

```dotenv
KLIPY_TOKEN=<chave-da-api-do-klipy>
```

- A chave (criada em [partner.klipy.com](https://partner.klipy.com/api-keys)) fica só na API: o app chama `GET /api/gifs`, e a API consulta o Klipy. Nem o bundle do desktop nem as requisições do cliente contêm a chave, e a API nunca registra a URL do Klipy (a chave vai no caminho).
- Os resultados mantêm a ordem do Klipy. Cada página fica 5 minutos em memória, compartilhada entre os usuários, porque uma chave de teste aceita só 100 requisições por hora. Limites (429) e falhas aparecem no seletor com **Tentar novamente**, sem afetar o campo de mensagem.
- As mídias carregam direto da CDN do Klipy (`static.klipy.com`, `static1` e `static2`), como os termos pedem. Mensagens e perfis guardam só o link, e a API recusa links de outros domínios.
- Com **Reduzir movimento** ativo no sistema, GIFs aparecem parados (o quadro estático do Klipy) com um botão para reproduzir, e avatares e banners ficam parados.
- Sem `KLIPY_TOKEN`, o seletor avisa que os GIFs não estão disponíveis neste servidor.

### Notificações push do iPhone

O app do iPhone (repositório `noxxie-ios`) recebe pelo APNs o mesmo aviso que o desktop mostra quando alguém entra numa sala de voz de um servidor em comum ("Ana entrou em #sala", com o nome do servidor), com o app aberto ou fechado.

```dotenv
APNS_KEY_ID=<id-da-chave>
APNS_TEAM_ID=<team-id>
APNS_KEY=<conteúdo do .p8, com \n no lugar das quebras de linha>
# ou APNS_KEY_PATH=/caminho/AuthKey_XXXX.p8
APNS_TOPIC=dev.noxxie.ios
```

- A chave `.p8` sai de developer.apple.com > Keys, com "Apple Push Notifications service" marcado, e exige o Apple Developer Program. O app também precisa ser assinado com o entitlement `aps-environment`.
- O app registra o token do aparelho em `PUT /api/push/devices` (`{ "token": "<hex>", "environment": "sandbox" | "production" }`) e o remove em `DELETE /api/push/devices/{token}`. O token fica ligado à sessão: sair da conta para as notificações. Tokens que o APNs recusa (`410`, `BadDeviceToken`) são apagados.
- Quem recebe: quem vê a sala (membros do servidor, ou só quem tem acesso a um canal privado), menos quem entrou, quem já está numa chamada em qualquer aparelho, quem está em "não perturbe" e quem silenciou o canal. A mesma pessoa entrando de novo na mesma sala em até 2 minutos não gera outro push, e o APNs descarta o aviso depois de 5 minutos sem conseguir entregar.
- O título segue o idioma da conta (português, inglês ou espanhol), como no desktop.
- Sem as variáveis, a API só registra no log que as notificações estão desativadas.

### Notificações push do Android

O app Android fecha o WebSocket em segundo plano, então recebe pelo Firebase (FCM) as entradas em salas de voz, as mensagens e as chamadas.

```dotenv
FCM_SERVICE_ACCOUNT=<JSON da conta de serviço, em base64 numa linha só>
# ou FCM_SERVICE_ACCOUNT_PATH=/caminho/conta.json
FCM_APP_ID=1:<número>:android:<id>
FCM_API_KEY=<current_key do google-services.json>
ANDROID_CERT_SHA256=<AA:BB:...>
```

- Crie um projeto em [console.firebase.google.com](https://console.firebase.google.com) com um app Android de pacote `dev.noxxie.android`. O JSON sai de **Configurações do projeto → Contas de serviço → Gerar nova chave privada** e é um segredo; `FCM_APP_ID` e `FCM_API_KEY` são públicos.
- O app busca esses dados públicos em `GET /api/push/config` (`{ "fcm": { projectId, appId, apiKey, senderId } }`, ou `null` sem Firebase), então o mesmo APK funciona com qualquer instância. Depois registra o token em `PUT /api/push/devices` com `"environment": "fcm"`. O resto é igual ao iPhone: o token fica ligado à sessão e some quando o Firebase diz que o app foi removido.
- As mensagens do Firebase são só de dados (`type` e campos em texto): o app monta a notificação no idioma do aparelho.
  - `message.created`: mensagens diretas e de canais de texto, com até 240 caracteres do texto. Não vai para quem escreveu, para quem está em "não perturbe" nem para quem silenciou o canal, a menos que a mensagem mencione a pessoa.
  - `voice.member.joined`: as mesmas regras do iPhone.
  - `voice.ring` e `voice.ring.ended`: uma chamada começou ou parou de tocar, com o mesmo `ringId`. Com um Android registrado, dá para chamar quem está com o app fechado; antes, a API respondia que a pessoa estava offline.
- O texto das mensagens passa pelos servidores do Google.
- `ANDROID_CERT_SHA256` publica `/.well-known/assetlinks.json`, que deixa os links de convite abrirem direto no app assinado com esses certificados.

### Arquivos nos chats

O **+** do campo de mensagem (canais de texto, mensagens diretas e chat das salas de voz) anexa arquivos. Também dá para arrastar arquivos para o chat ou colar com Ctrl+V, inclusive um print da área de transferência (Print Screen, Win+Shift+S), que vira `Captura de tela <data e hora>.png`. O Ctrl+V funciona com o foco em qualquer parte do chat, fora de outros campos. Cada arquivo sobe assim que é escolhido, com barra de progresso e porcentagem; o envio da mensagem espera os uploads terminarem, e o X cancela um upload em andamento. A mensagem pode ir só com os arquivos, sem texto.

- Limites: 15 MB por arquivo, 10 arquivos por mensagem e o espaço do plano de quem envia (padrão: 500 MB no Grátis e 5 GB no Pro; veja "Planos e configuração remota"). Quem passar da cota depois de uma mudança no plano mantém os arquivos, só não envia mais. O app recusa antes de enviar, e a API recusa de novo (`413` e `507`).
- Tipos bloqueados: programas, scripts, atalhos, instaladores, documentos do Office com macros, páginas HTML, SVG e imagens de disco (lista em `apps/api/src/files.rs`). A API também olha o começo do arquivo: um programa renomeado para `foto.png` é recusado. Só imagens confirmadas pelos bytes aparecem como prévia; o resto é baixado.
- Quem recebe vê a prévia das imagens (e dos links que apontam para imagens), assiste vídeos e áudios no chat e baixa qualquer arquivo pelo botão **Baixar**.
- O botão de nuvem na barra do app abre **Seus arquivos**: tudo o que a pessoa enviou, o espaço usado e os botões para baixar e apagar. Apagar libera o espaço e deixa só o nome do arquivo nas conversas.
- Com `FILES_BUCKET`, `FILES_REGION`, `FILES_ACCESS_KEY_ID` e `FILES_SECRET_ACCESS_KEY`, os arquivos novos vão para o bucket S3 (em produção, o bucket do Lightsail do repositório `noxxie-infra`), e o link do arquivo redireciona para um link assinado que vale por pelo menos uma hora. Sem elas, ficam em `UPLOADS_DIR`.
- A aba **Administração** mostra o tamanho do plano do bucket, que a API lê do Lightsail pelo SDK da AWS (`bucket_plan.rs`) e guarda por 10 minutos: ao trocar o plano no terraform, o número muda sozinho. Usa `LIGHTSAIL_ACCESS_KEY_ID` e `LIGHTSAIL_SECRET_ACCESS_KEY`, uma chave só de leitura, porque a do bucket só acessa o S3. Sem ela, ou se o Lightsail nunca respondeu, o painel mostra o espaço usado e avisa que o tamanho está indisponível.

Canais de texto e de voz podem ter o mesmo nome (ex.: `geral` de texto e `geral` de voz); dois canais do mesmo tipo, não.

### Prévia de links

A mensagem com link mostra um cartão do primeiro link do texto, fora de blocos de código e de convites do noxxie. Quem escreve vê a prévia antes de enviar e pode tirá-la.

- A mensagem sai na hora com `linkPreview.kind: "loading"`. A API busca a página em até 3 s e avisa o canal com `message.updated`. Um `loading` com mais de 15 s vale como `none`. Os outros tipos são `article`, `video`, `reel` e `post`.
- YouTube e X usam oEmbed; os outros sites, as tags Open Graph. O Instagram costuma pedir login a servidores: o cartão pode vir só com o ícone e o domínio, mas o reel ainda toca.
- Quem busca é a API, nunca o app: quem lê não mostra o IP ao site. As imagens são copiadas em WebP para o armazenamento de arquivos, sem contar na cota de ninguém.
- A API só acessa endereços públicos, nas portas 80 e 443, e confere o IP também nos redirecionamentos (`link_preview/net.rs`).
- As prévias ficam em `link_previews` e valem por 24 h para o mesmo link (10 minutos quando o site não deu nada ou não deu imagem). O `worker` apaga as que nenhuma mensagem usa.
- `GET /api/embed/youtube/<id>` e `/api/embed/instagram/<id>` são páginas públicas só com o player, porque o YouTube não toca dentro de `tauri://`. É a única rota sem `X-Frame-Options: DENY`; o CSP dela limita quem pode mostrá-la. Em desenvolvimento, abra o app web por `localhost`: o YouTube pode recusar `127.0.0.1`.

### Planos e configuração remota

Há dois planos, Grátis e Pro. Não há pagamento: um administrador concede ou tira o Pro, com validade opcional, na aba **Administração** do app. Os limites de cada plano não ficam no código nem em variáveis de ambiente: ficam na tabela `app_config` (chave `plans`), editável na mesma aba, e valem na hora para todos os apps abertos. Sem a linha, valem os padrões:

| Limite | Grátis | Pro | Segue o plano de |
|---|---|---|---|
| Compartilhar tela: altura máxima (360, 720 ou 1080) | 720 | 1080 | quem compartilha (o app aplica) |
| Compartilhar tela: fps máximo (30 ou 60) | 30 | 60 | quem compartilha (o app aplica) |
| Armazenamento na nuvem | 500 MB | 5 GB | quem envia |
| Pessoas por sala de voz (2 a 25) | 10 | 20 | dono do servidor |
| Telas compartilhadas ao mesmo tempo na sala | 2 | 5 | dono do servidor |

```dotenv
ADMIN_EMAILS=ana@exemplo.com,bia@exemplo.com
```

- Administradores são as contas cujo e-mail está em `ADMIN_EMAILS` (separados por vírgula, sem diferenciar maiúsculas). Sem a variável, ninguém vê a aba.
- A API lê a configuração do banco a cada uso, sem cache, para todas as réplicas verem a mesma coisa.
- O preço do Pro também fica em `app_config` (chave `pricing`): `{ "priceCents": 500, "currency": "BRL", "periodDays": 30, "checkoutAvailable": false, "betaFree": true }` é o padrão (R$ 5,00 a cada 30 dias). Enquanto `checkoutAvailable` for `false`, os apps só anunciam a assinatura ("em breve").
- Versão beta: com `betaFree` ligado, a tela do Pro mostra "Experimente grátis" e `POST /me/pro/trial` dá à própria pessoa o Pro sem data para acabar. As contas que já existiam no deploy da migração `m20261217_000029_beta_pro_bonus` ganharam o mesmo. `users.pro_source` guarda a origem (`beta` ou `admin`), para separar quem tem o Pro por causa do beta quando ele acabar. Desligue `betaFree` na aba Administração para encerrar a oferta; quem já ativou continua Pro.
- Site: a página `/pro` lê `GET /api/plans` (pública, sem sessão, limitada por IP) do lado do servidor e se refaz a cada 5 minutos. Ela usa `NOXXIE_API_URL` (padrão `https://api.noxxie.io/api`) e, se a API não responder, mostra os valores padrão.
- `GET /api/me` traz `plan`, `proUntil`, `proSince` (quando o Pro foi concedido; renovar mantém a data), `showProBadge`, `proBadgeIn`, `admin` e `limits` (os limites do plano da pessoa). `GET /api/config` devolve `{ plans, pricing }` para qualquer sessão.
- Quem é Pro mostra o selo "Pro" (`pro: true` na visão pública, com `proBadgeIn`: os lugares onde ele aparece, entre `profile`, `messages` e `members`; padrão perfil e mensagens). A pessoa esconde o selo com `PATCH /api/me` `{ "showProBadge": false }` e escolhe os lugares com `{ "proBadgeIn": ["profile", "members"] }`; sem nenhum lugar, o selo some. Os lugares ficam na coluna `users.pro_badge_in` (`text[]`).
- Rotas de administração (403 para quem não é administrador): `GET /api/admin/config` (`{ plans, pricing, updatedAt }`), `PUT /api/admin/config/plans` e `PUT /api/admin/config/pricing` (valores fora das faixas dão 400), `GET /api/admin/users?q=<parte do nome ou e-mail completo>&source=beta|admin` (sem `q`, lista quem tem Pro; `source` filtra pela origem), `PUT /api/admin/users/:id/pro` `{ "until": "<ISO>" | null, "reason"?: "até 200 caracteres" }` e `DELETE /api/admin/users/:id/pro`. A resposta nunca traz o e-mail, e um pedaço de e-mail não encontra ninguém. O motivo (`users.pro_reason`) só aparece para administradores; sem o campo, renovar mantém o que havia, e retirar o Pro o apaga.
- `GET /api/admin/overview` alimenta a primeira página da aba, só com contagens: contas por plano em vigor, pessoas com o app aberto e em salas de voz (todas as réplicas; quem está invisível entra no total), cadastros do mês e do anterior por dia (fuso `America/Sao_Paulo`; contas excluídas não entram), espaço dos arquivos e denúncias. O espaço soma a tabela `files` do armazenamento em uso; no bucket também ficam as cópias do banco (`backups/`), que não entram nessa soma.
- Pelo tempo real, salvar os planos ou o preço envia `config.updated` a todos, e conceder ou tirar o Pro envia `plan.updated` à pessoa e `user.updated` aos servidores dela.
- Resolução e fps não podem ser impostos pela API, porque o vídeo vai direto entre os participantes: o app limita as opções. Pessoas e telas por sala, a API recusa (`voice.join` e `voice.state` respondem com um erro de tempo real).

## Executar no Windows

Instale:

- **Node.js 22.12+** (recomendado: 24 LTS), com npm.
- **Rust stable**, toolchain `x86_64-pc-windows-msvc`, via [rustup](https://rustup.rs/).
- **Visual Studio Build Tools 2022**, com “Desenvolvimento para desktop com C++” e Windows SDK.
- **Microsoft Edge WebView2 Runtime** (já incluído na maioria das instalações do Windows 10/11).
- **Docker** com Docker Compose v2.20 ou superior, para executar a API e PostgreSQL com `npm run services:up`.

Na raiz do projeto, em PowerShell:

```powershell
npm ci
npm run services:up
npm run dev
```

Para gerar o instalador NSIS:

```powershell
npm run build:windows
```

O `.exe` fica em `target/release/bundle/nsis/`. O instalador baixa o WebView2 caso necessário, portanto essa etapa precisa de internet se o runtime estiver ausente.

### Compartilhamento de tela no Windows

A tela é capturada pelo motor nativo (`packages/video-engine/src/wgc.rs`) com **Windows.Graphics.Capture**: o seletor do próprio Windows escolhe a tela ou janela, os quadros chegam como texturas Direct3D 11, são reduzidos e codificados em JPEG pelo WIC em uma thread separada. Requer Windows 10 versão 1903 ou mais recente; esconder o cursor exige a versão 2004 e remover a borda amarela de captura exige o Windows 11 (nas versões anteriores a borda continua aparecendo). O seletor não informa se foi escolhida uma tela ou uma janela, então a fonte aparece como “Fonte do sistema”.

Sem o app, `cargo run -p disc-video --example screen_probe 20` abre o seletor a partir do terminal e informa quantos quadros chegaram. `cargo test -p disc-video -- --ignored captures_valid_jpeg_frames_from_the_primary_monitor` captura o monitor principal por 3 s sem passar pelo seletor (os quadros são descartados).

## Testes de dispositivos

1. **Microfone:** selecione uma entrada e clique em **Testar microfone**. O medidor exibe o pico capturado e seu nível em dBFS. Fale por até 10 segundos; também é possível finalizar antes.
2. **Saída:** selecione a saída física, ajuste o volume do teste e clique em **Tocar som**. Um tom suave de 440 Hz toca por 3 segundos em todos os canais da saída. **Ouvir gravação** reproduz o último trecho capturado nesse mesmo dispositivo.
3. **Webcam:** selecione uma câmera e clique em **Testar webcam**. Aceite a permissão do WebView2. A prévia mostra resolução e taxa de quadros reportadas pela câmera, com opção de espelhamento.
4. **Tela (Windows e Linux):** escolha a resolução máxima, a taxa de quadros e se o cursor aparece, clique em **Compartilhar tela** e selecione uma tela ou janela no seletor do sistema. A prévia mostra a fonte, o tamanho real dos quadros e os fps recebidos. Uma tela parada envia menos quadros. **Cancelar** fecha o seletor, e encerrar o compartilhamento pelo indicador do desktop também encerra o teste.
5. **Atualizar dispositivos** refaz a enumeração. Eventos `devicechange` também atualizam as listas quando disponibilizados pelo WebView2. Desconexões durante a captura são tratadas.
6. **Encerrar todos os testes** libera os dispositivos. Fechar o app também encerra os streams.

A webcam não captura áudio. Antes da primeira permissão, o WebView2 pode ocultar nomes e câmeras; use a câmera padrão para autorizar e atualizar a lista. Se o acesso falhar, habilite câmera/microfone para **aplicativos da área de trabalho** em Configurações do Windows → Privacidade e segurança.

A gravação fica **somente na memória**, é substituída na próxima captura e descartada ao fechar o aplicativo. O volume controla apenas a reprodução do teste, sem alterar o volume do Windows. Captura de microfone e reprodução de áudio são mutuamente exclusivas para evitar gravar o próprio som de teste.

## Estrutura

```text
apps/
  api/                  API Rust, autenticação, SeaORM e migrações PostgreSQL
  desktop/
    src/                React, contas, servidores, canais, dispositivos e testes
    src-tauri/          Janela Tauri, comandos IPC, configuração Windows
    scripts/            Verificação da plataforma
packages/
  shared/               Contratos TypeScript da API e IPC
  audio-engine/         Motor Rust: WASAPI/CPAL, gravação e reprodução
infra/docker/           Dockerfile da API/web e Compose com PostgreSQL
compose.yaml            Entrada do Compose na raiz, para carregar o .env
public/                 Identidade visual e ícone da aplicação
.github/workflows/      Testes e build do instalador no Windows
```

- npm workspaces organizam os pacotes JavaScript; Cargo workspace organiza os crates Rust.
- A marca do Noxxie (dois sinais `>` `<` que se encontram formando o “x”) está em `public/brand/noxxie-mark.svg` (fundo escuro) e `noxxie-mark-light.svg` (fundo claro). Na interface, `NoxxieMark` e `Wordmark` (`apps/desktop/src/shared/ui/ui.tsx`) desenham a marca e o nome com as cores do tema. O ícone do app é `apps/desktop/src-tauri/icons/source.svg`; `npm run icons --workspace @noxxie/desktop` gera a partir dele os PNG/ICO do Tauri e o `public/app-icon.png` (favicon), e o ícone do site fica em `apps/website/src/app/icon.png` (256 px).
- Domínios: o site fica em `noxxie.io` (download e atualizações), a API do app desktop em `api.noxxie.io` e o cliente web em `app.noxxie.io`. O endereço antigo do site, `get-discvoice.devgabrielmelo.shop`, continua redirecionando.
- Nomes antigos que ainda existem: os recursos da AWS (instância `disc-voice-api`, IP `disc-voice-ip`, bucket `disc-voice-files-*` e as roles do GitHub), que só mudam de nome se forem recriados. O sal da criptografia dos tokens do Discord e o id de cliente da Klipy continuam com `disc-voice`, porque trocá-los invalida os dados salvos. Quem atualiza do Disc Voice tem os dados copiados de `dev.discvoice.desktop` (`src-tauri/src/migrate.rs`) e as preferências `discvoice.*` renomeadas para `noxxie.*` (`src/lib/storageMigration.ts`); no Windows, o instalador remove o “Disc Voice” antigo (`src-tauri/windows/hooks.nsh`). O Flatpak tem um id novo e é instalado como outro app.
- Áudio usa **CPAL/WASAPI**, inclusive a reprodução na saída selecionada. Não depende de `HTMLMediaElement.setSinkId`.
- O motor mantém os dispositivos em uma thread dedicada. A identidade dos endpoints WASAPI preserva seleções mesmo com nomes iguais ou mudanças na ordem da enumeração.
- PCM mono é limitado a 10 segundos e reamostrado na reprodução quando as taxas dos dispositivos diferem.
- Webcam usa `getUserMedia` no **WebView2**, com contexto HTTPS no app empacotado. Respostas tardias de permissão são descartadas e seus tracks liberados.

## Desenvolvimento e testes automatizados

```powershell
npm run check        # TypeScript, Vitest e build da interface
npm run test:rust    # Testes de todos os crates
npm run test:audio   # Apenas os testes de processamento de áudio
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Os testes cobrem seleção e troca de dispositivos, comandos IPC, erros, liberação da webcam, cancelamento de permissões pendentes, estados de captura, limite da gravação, reamostragem e geração do tom. Também verificam reenvio idempotente de mensagens, recuperação de lacunas e liberação do microfone durante cancelamento/reconexão. Hardware real não é necessário para esses testes.

Também há testes da interface para login com Google, criação de servidor/canal, cópia de convite, entrada após login, sessão expirada e logout.

Os testes de integração da API usam PostgreSQL e Redis reais. Aponte `TEST_DATABASE_URL` para um banco de teste e `TEST_REDIS_URL` para um Redis descartável (`docker run --rm -p 127.0.0.1:6379:6379 redis:8-alpine`), usado pelos testes com duas instâncias (`tests/api/cluster.rs`), e execute:

```powershell
$env:TEST_DATABASE_URL = "postgres://noxxie:noxxie_local@127.0.0.1:5433/noxxie"
$env:TEST_REDIS_URL = "redis://127.0.0.1:6379"
npm run test:api
```

No Linux: `TEST_DATABASE_URL=postgres://noxxie:noxxie_local@127.0.0.1:5433/noxxie TEST_REDIS_URL=redis://127.0.0.1:6379 npm run test:api`. O teste cria registros únicos e remove apenas seus próprios registros ao finalizar. Verifica hash de senha/token, login, conflitos, migrações idempotentes, permissões entre usuários e servidores, convites inválidos/repetidos, criação e persistência de canais, expiração e revogação de sessão. O workflow `API` executa esse teste com um PostgreSQL dedicado; `cargo test --workspace` ignora o teste que exige banco.

O workflow `Windows` executa as verificações, compila o aplicativo e publica o instalador como artefato de CI.

### Prévia da interface

```sh
npm run dev:web
```

Abra `http://127.0.0.1:1420`. Essa prévia também funciona no Linux, mas o **áudio nativo só funciona no aplicativo Windows**. As listas de áudio não são simuladas. A webcam da prévia depende das permissões do navegador.

### Validação manual no Windows

- Criar duas contas, criar um servidor, criar um canal e entrar pelo convite em outro app/navegador.
- Testar entrada e saída integradas e USB, incluindo dois dispositivos com nomes iguais.
- Ouvir o tom e a gravação em uma saída diferente da saída padrão do Windows.
- Desconectar um dispositivo durante o teste e atualizar a lista.
- Negar a permissão da webcam, tentar novamente, cancelar enquanto a permissão está pendente e trocar de câmera.
- Confirmar que o indicador da webcam apaga ao parar ou fechar o app.
- Instalar o `.exe` e repetir os testes na versão empacotada, além de `npm run dev`.

### Validação manual do chat

- Com três contas no mesmo servidor, enviar mensagens, carregar histórico, reconectar e confirmar ausência de duplicações.
- Entrar no mesmo canal de voz e confirmar áudio bidirecional entre todos, indicadores de fala, mute e áudio recebido desativado.
- Navegar para texto/configurações mantendo a chamada; trocar microfone/saída e trocar de canal.
- Negar acesso ao microfone, desconectá-lo, fechar uma aba, fazer logout e abrir a mesma conta em outra aba.
- Interromper a rede e confirmar reconexão, remoção de participantes inativos e liberação dos dispositivos.
- Repetir em duas redes distintas; verificar uso do candidato `relay` nas estatísticas WebRTC quando TURN for necessário.
- Repetir no Tauri empacotado para Windows e Linux, usando dispositivos reais.

### Validação manual do compartilhamento de tela na chamada

Na chamada, o botão de tela (ao lado do microfone) abre o seletor do sistema e envia a tela a todos os participantes como vídeo WebRTC nas mesmas conexões do áudio (até 1920 × 1080, 30 fps, ~2,5 Mbps por participante). Quem compartilha aparece com o ícone de tela na lista; as telas recebidas ficam acima dos participantes (clique em ampliar, ou duplo clique para tela cheia). O motor tem uma captura só: iniciar o teste das configurações encerra o compartilhamento da chamada e vice-versa.

- Com duas contas (Windows ↔ Windows e Windows ↔ Linux) no mesmo canal, compartilhar uma tela e uma janela; o outro lado deve ver o vídeo e o ícone.
- Cancelar o seletor; parar o compartilhamento; fechar a janela compartilhada (deve aparecer “O compartilhamento de tela foi encerrado.”).
- Entrar no canal com a tela já sendo compartilhada: o novo participante deve recebê-la.
- Sair do canal compartilhando: o indicador/borda do sistema deve sumir.

#### Apontar e desenhar na tela

Acima da tela em destaque, o botão **Apontar** mostra o seu cursor para todos na sala; a seta ao lado troca para **Desenhar** (caneta ou marca-texto, cinco cores, desfazer com Ctrl+Z, apagar). Esc solta a ferramenta. Quem compartilha escolhe em **Quem pode desenhar** entre *Todos* (padrão), *Escolher* (as outras pessoas podem pedir) e *Só eu*, e pode apagar só os próprios desenhos ou os de todos.

A mesma escolha aparece antes de compartilhar, na seção **Desenho na tela** do diálogo de compartilhamento: *Permitir que outras pessoas desenhem* (desligado vale *Só eu*), *Todos* ou *Escolher* (com a lista de quem está na sala) e, nos apps do Linux e do Windows, *Mostrar cursores e desenhos na minha tela* (a sobreposição descrita abaixo). O modo e a sobreposição ficam salvos para a próxima vez; as pessoas escolhidas valem só durante a sessão. Como a API começa todo compartilhamento com *Todos*, o app manda `screen.policy` logo depois do `voice.state` que liga a tela e repete a escolha a cada `voice.state` enquanto compartilha, para que ela volte depois de uma reconexão (a API ignora quando nada mudou).

Tudo passa pelo `/api/realtime` (`screen.point`, `screen.draw`, `screen.erase`, `screen.policy` e `screen.ask`), não pelo WebRTC, então funciona igual no navegador, no Windows e no motor nativo do Linux. A API confere se quem desenha está na mesma sala e tem a permissão de quem compartilha, guarda os traços na memória enquanto a tela é compartilhada (quem entra depois recebe tudo em `voice.joined`) e os descarta quando o compartilhamento termina. As coordenadas vão de 0 a 10 000 na largura e na altura da tela. Limites: 64 pontos por mensagem, 2 000 por traço, 300 traços e 40 000 pontos por tela, 32 pessoas escolhidas e 25 eventos por segundo por conexão (movimentos de cursor além disso são descartados).

- Com duas contas na mesma sala, apontar e desenhar na tela da outra pessoa; o traço aparece ao vivo para quem compartilha e para quem assiste.
- Mudar para *Só eu*: o outro lado vê “Desenhar” bloqueado; em *Escolher*, “Pedir para desenhar” chega como pedido no painel de quem compartilha.
- Entrar na sala com desenhos já feitos: eles aparecem; parar de compartilhar: eles somem.

No app do Linux, quem compartilha a tela inteira também vê os cursores e os desenhos na própria área de trabalho. Para isso, o app abre uma janela transparente sobre o monitor compartilhado, que deixa os cliques passarem (`src-tauri/src/overlay.rs` e a página `index.html#overlay`). O monitor certo vem da posição que o portal ScreenCast informa. Como essa janela entra na captura, quem assiste também vê os desenhos no vídeo.

- **Wayland:** uma janela comum não fica sempre por cima, então a janela vira uma superfície layer-shell, pela `libgtk-layer-shell`, carregada em tempo de execução. Funciona no KDE, no Sway, no Hyprland e em outros compositores wlroots. O Flatpak já traz a biblioteca. No `.deb` e no `.rpm` ela vem do sistema (`libgtk-layer-shell0` ou `gtk-layer-shell`). O GNOME não tem layer-shell, então a janela pode ficar atrás das outras.
- **X11:** basta manter a janela por cima.
- **Desenhar na própria tela:** quando quem compartilha escolhe "Desenhar" na própria tela, a sobreposição passa a receber o mouse e mostra a barra de desenho no topo do monitor. Os traços seguem para a chamada pela janela principal (`overlay-input`). "Concluir" devolve os cliques às janelas de baixo.
- **Repintura no Linux:** a página da sobreposição se repinta inteira a cada atualização e a cada hover, clique ou foco nos botões da barra, e não tem transições nem animações. O WebKitGTK só repinta o que mudou, e numa janela transparente o resto some.
- **Janela compartilhada:** com uma janela compartilhada (em vez da tela inteira) nada é desenhado, porque a janela se move.
- **Windows:** a janela fica por cima das outras e deixa os cliques passarem. O seletor do sistema não diz o que foi escolhido, então uma captura exatamente do tamanho de um monitor é tratada como esse monitor. Com dois monitores do mesmo tamanho, vale o primeiro; qualquer outro tamanho é tratado como janela, e nada é desenhado. A sobreposição fica fora da captura (`WDA_EXCLUDEFROMCAPTURE`, Windows 10 2004 ou mais novo), e quem assiste vê os desenhos só pela camada do próprio app, sem duplicar.

Os testes automatizados não substituem essa verificação com drivers e hardware reais.
