# Plugin de música (exemplo)

Um plugin de teste do noxxie que toca músicas na sala de voz. Ele usa o catálogo gratuito do [Audius](https://audius.co), que tem uma API pública e sem chave.

| Comando | O que faz |
|---|---|
| `/tocar <música>` | Busca a música no Audius e toca na sala de voz em que você está. Se já estiver tocando, a música entra na fila. |
| `/pular` | Passa para a próxima música da fila. |
| `/fila` | Mostra o que está tocando e o que vem depois. |
| `/parar` | Para a música, esvazia a fila e tira o plugin da sala. |

O plugin entra na sala como participante, com o selo **Plugin**, e só envia áudio: o app nunca manda para ele o microfone, a tela ou a câmera de ninguém. Quando a fila acaba, ou quando ele fica um minuto sozinho na sala, ele sai.

## Requisitos

- Node.js 22.12 ou mais novo.
- `ffmpeg` com `libopus` (confira com `ffmpeg -encoders | grep libopus`).
- Uma API do noxxie com plugins (#158).

## Como usar

1. Instale as dependências:

   ```bash
   npm install
   ```

2. No app, vá em **Configurações › Meus plugins › Criar plugin**:
   - **Identidade:** nome `Música`, identificador `musica` (ou outro livre).
   - **Permissões:** *Enviar mensagens* e *Entrar nas salas de voz e tocar áudio*.
   - **Comandos e ações:**
     - `tocar`, com o texto pedido `musica`;
     - `pular`, `fila` e `parar`, sem texto pedido.
   - **Código:** o endereço em que o plugin recebe as instalações, terminando em `/noxxie`. Veja o passo 4.
   - Em **Testar e publicar**, crie o plugin e copie a **chave de assinatura** (`nxs_…`). Ela só aparece uma vez.

3. Copie `.env.example` para `.env` e preencha `PLUGIN_SECRET` com a chave e `NOXXIE_API_URL` com o endereço da API.

4. Deixe o endereço do plugin alcançável pela API:
   - **Em produção:** um domínio `https` público que encaminhe para a porta do plugin (8787 por padrão).
   - **Para testar com a API rodando na sua máquina:** inicie a API com `PLUGINS_LOCAL_ENDPOINTS=true`. A API então entrega as instalações em `127.0.0.1` por HTTP, qualquer que seja o domínio. Use no manifesto um endereço como `https://musica.exemplo.dev:8787/noxxie` (a porta tem de ser a do plugin). **Nunca** ative isso em produção.
   - **Para testar contra uma API em outro lugar:** use um túnel, como `cloudflared tunnel --url http://localhost:8787`, e coloque no manifesto o endereço `https://….trycloudflare.com/noxxie`.

5. Inicie o plugin:

   ```bash
   npm start
   ```

6. Em **Testar e publicar**, clique em **Instalar para testar** num servidor seu. O plugin recebe o token da instalação e se conecta, e o log mostra `conectado ao noxxie`.

7. Entre numa sala de voz desse servidor e escreva `/tocar lofi` em um canal de texto.

## Como funciona

- **Instalação** (`src/index.mjs`, `src/signature.mjs`): a API manda `installation.created` para o endereço do manifesto, com o token da instalação, assinado com HMAC-SHA256. A chave do HMAC é o SHA-256 (hex) da chave do plugin. O plugin confere a assinatura, recusa entregas com mais de 5 minutos e guarda o token em `data/installations.json` (só o dono do arquivo lê).
- **Tempo real** (`src/installation.mjs`): uma conexão em `/api/plugin/v1/realtime` por servidor, autenticada com o token. Por ela chegam as interações (`interaction.create`, com a sala de voz de quem usou o comando) e os eventos de voz. As respostas vão para `POST /api/plugin/v1/interactions/{id}/reply`.
- **Sala de voz** (`src/room.mjs`): o plugin entra com `voice.join` e abre uma conexão WebRTC com cada pessoa. Segue as mesmas regras do app: o `peerId` menor faz a primeira oferta, colisões usam *perfect negotiation*, candidatos levam o `usernameFragment` e o áudio é Opus 48 kHz.
- **Áudio** (`src/player.mjs`): o `ffmpeg` lê a música do Audius em tempo real e gera Opus em RTP numa porta UDP local. O plugin renumera os pacotes para o fluxo seguir contínuo de uma música para a outra e manda os pacotes para todos na sala.

## Testar sem o app

`tools/ouvir.mjs` entra numa sala como uma pessoa, pede `/tocar` e conta os pacotes de áudio que chegam do plugin. Ele sai com sucesso depois de 3 segundos de música:

```bash
NOXXIE_API_URL=http://127.0.0.1:3001/api NOXXIE_SESSION=<token de sessão> \
CANAL=<canal de texto> SALA=<sala de voz> PLUGIN=<id do plugin> \
node tools/ouvir.mjs "lofi"
```

Os testes de unidade rodam com `npm test`.

## Créditos

As músicas vêm do Audius e pertencem aos artistas. Use este exemplo para testes e respeite os [termos do Audius](https://audius.co/legal/terms-of-use).
