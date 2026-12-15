# Plugin do Google Agenda (exemplo)

Um plugin de teste do noxxie em que cada pessoa liga a própria agenda do Google ao servidor. Depois disso, ela vê os próximos eventos e cria eventos sem sair do chat.

O plugin tem um único comando, `/agenda`, como o `/gcal` do Google Agenda em outros apps de chat. A palavra depois dele escolhe o que fazer:

| Comando | O que faz |
|---|---|
| `/agenda` | Mostra os seus eventos dos próximos 7 dias. |
| `/agenda hoje` · `/agenda amanhã` | Mostra o dia inteiro, no fuso da sua agenda. |
| `/agenda semana` · `/agenda 3` | Mostra os próximos 7 dias, ou o número de dias pedido (de 1 a 14). |
| `/agenda criar <data> <hora> <título>` | Cria um evento, como `/agenda criar amanhã 15:00 Reunião` ou `/agenda criar 20/12 19h-22h Jantar`. Sem hora de fim, o evento dura uma hora. |
| `/agenda conectar` | Manda um link para você autorizar o plugin na sua conta do Google. |
| `/agenda desconectar` | Desliga a sua agenda deste servidor. |
| `/agenda ajuda` | Lista os comandos. |

O plugin responde no idioma do app de quem usou o comando: português, inglês ou espanhol. A descrição do comando no menu do `/` também está traduzida no `manifest.json`. As palavras funcionam nos três idiomas, com ou sem acento, qualquer que seja o idioma do app: `hoje`/`today`/`hoy`, `amanhã`/`tomorrow`/`mañana`, `semana`/`week`, `criar`/`create`/`crear`, `conectar`/`connect`, `desconectar`/`disconnect`, `ajuda`/`help`/`ayuda`. O `/agenda criar` aceita horas como `15:00`, `15h` e `3pm`, e lê as datas como `mês/dia` em inglês e `dia/mês` em português e espanhol.

> [!IMPORTANT]
> As respostas dos plugins aparecem para **todos no canal**. O `/agenda` mostra o título dos seus eventos para quem estiver ali. Os eventos marcados como **Particular** no Google Agenda aparecem só como “Ocupado”.

## Como a agenda é ligada

Cada pessoa autoriza o plugin na própria conta do Google, por OAuth, sem mexer no compartilhamento da agenda:

1. Ela usa `/agenda conectar`, e o plugin responde no canal com um link.
2. O link abre uma página do plugin que diz, em destaque, a qual conta do noxxie a agenda vai ser ligada. Dali ela segue para a tela de consentimento do Google.
3. Ao autorizar, o Google devolve a pessoa ao plugin, que guarda o *refresh token* e avisa no canal: “✅ Agenda ligada”.

O plugin usa a agenda principal da pessoa e pede ao Google só o escopo `calendar.events`. Ele nunca mexe na lista de agendas, nas configurações nem no compartilhamento. `/agenda desconectar` apaga o token e revoga o acesso na conta do Google. Se a pessoa revogar o acesso pelo Google, o plugin percebe no próximo comando e desliga a agenda.

O link aparece no canal, porque o noxxie não tem respostas visíveis só para uma pessoa. Por isso ele vale uma vez só, por 10 minutos, e só o último link de cada pessoa funciona. A página antes do Google diz de quem é o link: se outra pessoa autorizasse por ele, a agenda dela ficaria ligada à conta de quem pediu.

As agendas ficam ligadas **por pessoa e por servidor**. Ligar a agenda num servidor não a mostra em outro servidor que tenha o plugin. Quando o plugin é removido de um servidor, ele revoga e esquece todas as contas ligadas ali.

## Requisitos

- Node.js 22.12 ou mais novo.
- Um projeto no Google Cloud com a **Google Calendar API** ativada.
- Uma API do noxxie com plugins (#158).

## Como usar

1. Instale as dependências:

   ```bash
   npm install
   ```

2. Crie o cliente OAuth no [Google Cloud Console](https://console.cloud.google.com/), no projeto em que a Calendar API está ativa:
   - Em **Google Auth Platform › Branding** (a antiga tela de consentimento OAuth), preencha o nome do app e o e-mail de suporte. O público é **Externo**.
   - Em **Público-alvo**, enquanto o app estiver **Em teste**, adicione como **usuários de teste** as contas do Google que vão testar. Só elas conseguem autorizar.
   - Em **Acesso a dados**, adicione o escopo `.../auth/calendar.events`.
   - Em **Clientes › Criar cliente**, escolha **Aplicativo da Web** e, em **URIs de redirecionamento autorizados**, coloque `http://localhost:8788/oauth/callback`. Use o `PUBLIC_URL` do plugin seguido de `/oauth/callback`.
   - Copie o **ID do cliente** e a **chave secreta do cliente**.

   Com o app **Em teste**, o Google faz o *refresh token* expirar em 7 dias, e a pessoa precisa usar `/agenda conectar` de novo. Para uso real, publique o app. O escopo `calendar.events` é sensível, então o Google pede a verificação do app.

3. Registre o plugin. Há dois caminhos:
   - **Pelo app:** em **Configurações › Meus plugins › Criar plugin**, crie o comando `agenda` de `manifest.json`, com a opção de texto `acao`. O app preenche essa opção com tudo o que vem depois de `/agenda`, e o plugin lê a ação dali. As traduções da descrição só entram pela API.
   - **Pela API:** envie o manifesto pronto com `POST /api/plugins`, ajustando antes o `endpoint` (veja o passo 5).

   Copie a **chave de assinatura** (`nxs_…`). Ela só aparece uma vez.

4. Copie `.env.example` para `.env`. Preencha `PLUGIN_SECRET` com a chave, `GOOGLE_CLIENT_ID` e `GOOGLE_CLIENT_SECRET` com o cliente OAuth e `NOXXIE_API_URL` com o endereço da API.

5. Deixe o endereço do plugin alcançável pela API:
   - **Em produção:** um domínio `https` público que encaminhe para a porta do plugin (8788 por padrão). Use esse domínio também no `PUBLIC_URL` e no URI de redirecionamento do cliente OAuth.
   - **Para testar com a API rodando na sua máquina** (`npm run dev:api`, fora do Docker): inicie a API com `PLUGINS_LOCAL_ENDPOINTS=true`. A API passa a entregar as instalações em `127.0.0.1` por HTTP, qualquer que seja o domínio do manifesto. A porta do `endpoint` tem de ser a do plugin. **Nunca** ative isso em produção.
   - **Para testar contra uma API em outro lugar:** use um túnel, como `cloudflared tunnel --url http://localhost:8788`, e coloque no manifesto o endereço `https://….trycloudflare.com/noxxie`.

6. Inicie o plugin:

   ```bash
   npm start
   ```

   O log mostra o endereço para onde o Google volta depois da autorização.

7. Instale o plugin num servidor seu, em **Testar e publicar › Instalar para testar**. O log mostra `conectado ao noxxie`.

8. No noxxie, use `/agenda conectar`, abra o link, autorize no Google e volte ao chat. Depois, use `/agenda` e `/agenda criar amanhã 15:00 Teste`.

## Como funciona

- **Instalação** (`src/index.mjs`, `src/signature.mjs`): a API manda `installation.created` para o endereço do manifesto, com o token da instalação, assinado com HMAC-SHA256. O plugin confere a assinatura, recusa entregas com mais de 5 minutos e guarda o token em `data/installations.json`, que só o dono do arquivo lê.
- **Tempo real** (`src/installation.mjs`): uma conexão em `/api/plugin/v1/realtime` por servidor. Por ela chegam as interações (`interaction.create`), com o `id` de quem usou o comando. As respostas vão para `POST /api/plugin/v1/interactions/{id}/reply`, e por isso o plugin só precisa da feature `commands`.
- **OAuth** (`src/oauth.mjs`, `src/google.mjs`): o link do `/agenda conectar` guarda quem pediu e um verificador PKCE. As páginas não têm scripts e não abrem em frames (`frame-ancestors 'none'`), para o botão não ser clicado por baixo de outra página. O token de acesso vale uma hora e fica em memória, e o *refresh token* gera outro quando ele vence.
- **Contas ligadas** (`src/links.mjs`): os *refresh tokens* ficam em `data/links.json`, que só o dono do arquivo lê, por instalação e por pessoa. Os links pendentes ficam só na memória e somem se o plugin reiniciar.
- **Datas** (`src/when.mjs`): as horas do `/agenda criar` e os dias do `/agenda hoje` e `/agenda amanhã` usam o fuso da agenda no Google, e não o do computador em que o plugin roda.
- **Idiomas** (`src/i18n.mjs`): as respostas em `pt-BR`, `en` e `es`, escolhidas pelo `locale` de cada interação. Sem `locale`, o plugin responde em português.

Os testes rodam com `npm test`. Eles usam um Google Agenda em memória e não precisam de conta no Google.
