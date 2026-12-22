import Link from "next/link";
import { ContactLink, type LegalDocument } from "@/components/LegalPage";
import { localePath, type Locale } from "@/i18n/config";

// The privacy policy in each language. Portuguese is the original text; the
// other languages are faithful translations of it. The section ids are the
// anchors in the URL and stay the same in every language.

/** Date of the current version (shown at the top of the page). */
export const PRIVACY_UPDATED = "2026-12-22";

const en: LegalDocument = {
  meta: {
    title: "Privacy Policy — Noxxie",
    description: "What data Noxxie collects, what it is used for, who it is shared with and how you exercise your rights.",
  },
  title: "Privacy Policy",
  intro: (
    <p>
      This policy explains what data Noxxie collects when you use the app and this website, what it is used for, who it
      is shared with and how you control all of it.
    </p>
  ),
  sections: [
    {
      id: "quem-somos",
      title: "Who we are",
      body: (
        <>
          <p>
            Noxxie is a communication app, in beta, for creating servers, chatting by text and voice and sharing your
            screen with friends. It is maintained by the <strong>Noxxie team</strong>, which is the controller of the
            personal data processed in the app and on this website, under Brazil&apos;s General Data Protection Law
            (Law No. 13,709/2018, the &quot;LGPD&quot;).
          </p>
          <p>
            Noxxie is an independent project and <strong>has no affiliation whatsoever with Discord Inc.</strong> To
            talk to us about privacy, write to <ContactLink />.
          </p>
        </>
      ),
    },
    {
      id: "dados-coletados",
      title: "Data we collect",
      body: (
        <>
          <h3>Account data</h3>
          <p>You sign in to Noxxie with a Google, Discord or (on iPhone) Apple account. From these services, we receive:</p>
          <ul>
            <li><strong>Google:</strong> account identifier, verified email, name and profile picture.</li>
            <li><strong>Discord:</strong> account identifier, username, display name, avatar and verified email.</li>
            <li><strong>Apple:</strong> account identifier, name and verified email (which may be Apple&apos;s hidden address), and a token, stored encrypted, used only to revoke access when you delete your account.</li>
          </ul>
          <p>We never receive or store your Google or Discord password.</p>
          <p>We also keep the version of the terms you accepted and when.</p>

          <h3>Profile</h3>
          <p>Name, pronouns, bio, banner color or GIF, profile picture and app language. Your email and language are only visible to you.</p>

          <h3>Content you create</h3>
          <ul>
            <li>Messages in channels and direct messages, including edits, replies and pinned messages.</li>
            <li>Uploaded files (up to 15 MB each and 1 GB per account), with their name, type and size.</li>
            <li>Reactions, servers, channels, roles, invites, friendships and people you blocked.</li>
            <li>Bans applied in your servers, with the reason given.</li>
            <li>Reports you send, with the reason, your description and a copy of the reported message or profile.</li>
            <li>The last message you have read in each channel, to show what is new.</li>
          </ul>

          <h3>Discord integration (optional)</h3>
          <p>If you link your Discord account or import a server, we also process:</p>
          <ul>
            <li>The list of Discord servers you are a member of, so you can choose what to import.</li>
            <li>Your Discord access tokens, stored encrypted and deleted when you unlink the account.</li>
            <li>The structure of the imported server: name, icon and text and voice channels.</li>
            <li>
              A one-time copy of the history of the imported text channels, with the attachments and the name, avatar
              and identifier of whoever wrote each message, including people who do not have a Noxxie account.
            </li>
            <li>Your Discord activity (such as &quot;Playing X&quot;), only if you turn on activity sharing.</li>
          </ul>

          <h3>Temporary data</h3>
          <p>
            Your status (online, idle, do not disturb), your activity, your voice room state (microphone, audio, camera
            and screen) and the drawings made over a shared screen are kept only in the server&apos;s memory while you
            are connected. They are not written to a database.
          </p>

          <h3>Technical data</h3>
          <ul>
            <li>
              <strong>IP address in the app:</strong> used only in the server&apos;s memory, for up to 60 seconds, to
              limit the number of requests and protect the service against abuse. We do not store your IP in a database.
            </li>
            <li>
              <strong>Session:</strong> when you sign in, you receive a session token. We store only a cryptographic
              digest (hash) of it, valid for 30 days and renewed while you use the app.
            </li>
            <li>
              <strong>On your device:</strong> the app stores the session token and your preferences locally (theme,
              language, notifications, audio devices, shortcuts and other options).
            </li>
          </ul>
        </>
      ),
    },
    {
      id: "nao-coletamos",
      title: "What we don't collect",
      body: (
        <ul>
          <li>
            <strong>We do not record calls.</strong> Voice, camera and screen sharing are transmitted directly between
            participants (WebRTC) and do not go through a media server of ours.
          </li>
          <li>The app has no telemetry, usage tracking or automatic error reporting.</li>
          <li>We do not show ads and we do not sell or rent your data.</li>
        </ul>
      ),
    },
    {
      id: "finalidades",
      title: "What we use it for and legal bases",
      body: (
        <ul>
          <li>
            <strong>Performance of a contract</strong> (LGPD, art. 7, V): creating and maintaining your account,
            delivering messages and files, setting up servers and connecting calls.
          </li>
          <li>
            <strong>Consent</strong> (art. 7, I): linking Discord, importing servers, sharing your activity and showing
            on Discord that you are in a Noxxie call (Rich Presence). You can turn each of these off whenever you want.
          </li>
          <li>
            <strong>Legitimate interest</strong> (art. 7, IX): security, abuse prevention, request limiting and
            aggregate measurement of visits and performance on this website.
          </li>
          <li><strong>Compliance with a legal obligation</strong> (art. 7, II): complying with orders from competent authorities.</li>
        </ul>
      ),
    },
    {
      id: "compartilhamento",
      title: "Who we share it with",
      body: (
        <>
          <p>We share data only with the providers needed for the service to work:</p>
          <ul>
            <li><strong>Amazon Web Services (AWS):</strong> servers, database and file storage, in São Paulo.</li>
            <li><strong>Vercel:</strong> hosts this website and measures visits in aggregate, without cookies.</li>
            <li>
              <strong>PostHog:</strong> measures visits and performance on this website without cookies, account
              identifiers or session recordings. It uses the IP address and browser information to count visits
              without retaining the IP address in the analytics events.
            </li>
            <li><strong>Google and Discord:</strong> at sign-in and, in Discord&apos;s case, when importing servers.</li>
            <li><strong>Apple:</strong> at sign-in on iPhone and, when you delete the account, to revoke access.</li>
            <li><strong>Klipy:</strong> receives the text of GIF searches and an anonymous identifier, never your name or email.</li>
            <li>
              <strong>Cloudflare and Google:</strong> servers that help connect calls (TURN and STUN). When a direct
              connection is not possible, audio and video pass through the TURN server encrypted.
            </li>
          </ul>
          <p>Other important points:</p>
          <ul>
            <li>
              Because calls are direct, the other participants in the room may have technical access to your IP address.
            </li>
            <li>
              Your profile, your messages and your status are visible to people in the same servers or conversations,
              according to each server&apos;s permissions.
            </li>
            <li>
              If Rich Presence is on, the app tells the Discord installed on your computer the name of the call&apos;s
              channel and server.
            </li>
            <li>We may provide data to authorities when there is a legal obligation or a court order.</li>
          </ul>
        </>
      ),
    },
    {
      id: "transferencia",
      title: "International transfer",
      body: (
        <p>
          The app&apos;s data is kept on servers in Brazil. Google, Discord, Klipy, Cloudflare, Vercel and PostHog may
          process data outside the country, in accordance with their own policies and with the safeguards set out in
          art. 33 of the LGPD.
        </p>
      ),
    },
    {
      id: "seguranca",
      title: "Security",
      body: (
        <ul>
          <li>All communication uses encrypted connections (HTTPS and encrypted WebRTC).</li>
          <li>Session tokens are stored only as a hash; Discord tokens are encrypted (AES-256-GCM).</li>
          <li>Files are kept in private storage and delivered through temporary links.</li>
          <li>We limit the number of requests and check the permissions of every action on the server.</li>
        </ul>
      ),
    },
    {
      id: "retencao",
      title: "How long we keep it",
      body: (
        <ul>
          <li>Account and profile data: for as long as the account exists; when you delete it, they are erased immediately.</li>
          <li>Messages and files: until you or a server moderator deletes them, or until the server is deleted.</li>
          <li>Reports: until they are reviewed and for 180 days after, even if the reported message or account is deleted.</li>
          <li>Discord tokens: until you unlink your Discord account.</li>
          <li>Temporary data and per-IP counts: only while you are connected or during the rate-limit window.</li>
        </ul>
      ),
    },
    {
      id: "direitos",
      title: "Your rights",
      body: (
        <>
          <p>
            Under the LGPD (art. 18), you can request confirmation that we process your data, access, correction,
            anonymization, portability, deletion, information about sharing and the withdrawal of consent. You can also
            file a complaint with Brazil&apos;s National Data Protection Authority (ANPD).
          </p>
          <p>You can do a lot of this directly in the app:</p>
          <ul>
            <li>Edit your name, pronouns, bio, picture and banner.</li>
            <li>Delete your messages and your files.</li>
            <li>Unlink Discord and turn off activity sharing and Rich Presence.</li>
            <li>Leave servers, remove friends and delete servers you created.</li>
            <li>
              <strong>Download a copy of your data</strong> in Settings → Overview → &quot;Download my data&quot;: a
              JSON file with your profile, servers, friendships, messages you wrote, reactions, uploaded files and the
              linked Discord account (without the tokens).
            </li>
            <li>
              <strong>Delete your account</strong> in Settings → Overview → &quot;Delete account&quot;.
            </li>
          </ul>
          <p>
            When you delete your account, we immediately erase your profile data, sessions, the linked Discord account
            and its tokens, friendships, server memberships, direct messages and the files you uploaded. Messages sent in
            servers remain visible to the other members, but they will show as &quot;Usuário removido&quot; (removed
            user); delete beforehand any you don&apos;t want to keep. Servers where you are the only member are deleted
            along with it. If you own a server with other people, transfer its ownership to someone or delete the server
            before deleting your account.
          </p>
          <p>
            If you can&apos;t use the app, or for any other request, write to <ContactLink /> from your account&apos;s
            email. We reply within 15 days.{" "}
            You can also follow the steps to <Link href={localePath("en", "/delete-account")}>delete your account without the app</Link>.
          </p>
        </>
      ),
    },
    {
      id: "menores",
      title: "Children and teenagers",
      body: (
        <p>
          Noxxie is intended for people <strong>13 years of age or older</strong>. People between 13 and 17 may only use
          the app with the authorization of their parents or guardians. If you learn of an account belonging to someone
          under 13, write to <ContactLink /> and we will remove it.
        </p>
      ),
    },
    {
      id: "alteracoes",
      title: "Changes to this policy",
      body: (
        <p>
          We may update this policy as Noxxie evolves. Significant changes will be announced on the app&apos;s
          What&apos;s new page or on this website, and the date at the top of the page always shows the current version.
        </p>
      ),
    },
    {
      id: "contato",
      title: "Contact",
      body: (
        <p>
          Questions, requests or complaints about privacy: <ContactLink />. See also the{" "}
          <Link href={localePath("en", "/terms")}>Terms of Service</Link>.
        </p>
      ),
    },
  ],
};

const ptBR: LegalDocument = {
  meta: {
    title: "Política de Privacidade — Noxxie",
    description: "Quais dados o Noxxie coleta, para que usa, com quem compartilha e como você exerce seus direitos.",
  },
  title: "Política de Privacidade",
  intro: (
    <p>
      Esta política explica quais dados o Noxxie coleta quando você usa o app e este site, para que eles são usados,
      com quem são compartilhados e como você controla tudo isso.
    </p>
  ),
  sections: [
    {
      id: "quem-somos",
      title: "Quem somos",
      body: (
        <>
          <p>
            O Noxxie é um aplicativo de comunicação, em versão beta, para criar servidores, conversar por texto e voz e
            compartilhar a tela com amigos. Ele é mantido pela <strong>equipe Noxxie</strong>, que é a controladora dos
            dados pessoais tratados no app e neste site, nos termos da Lei Geral de Proteção de Dados (Lei nº 13.709/2018,
            a &quot;LGPD&quot;).
          </p>
          <p>
            O Noxxie é um projeto independente e <strong>não tem qualquer vínculo com o Discord Inc.</strong> Para falar
            com a gente sobre privacidade, escreva para <ContactLink />.
          </p>
        </>
      ),
    },
    {
      id: "dados-coletados",
      title: "Dados que coletamos",
      body: (
        <>
          <h3>Dados da conta</h3>
          <p>Você entra no Noxxie com uma conta Google, Discord ou, no iPhone, Apple. Desses serviços, recebemos:</p>
          <ul>
            <li><strong>Google:</strong> identificador da conta, e-mail verificado, nome e foto de perfil.</li>
            <li><strong>Discord:</strong> identificador da conta, nome de usuário, nome de exibição, avatar e e-mail verificado.</li>
            <li><strong>Apple:</strong> identificador da conta, nome e e-mail verificado (que pode ser o endereço oculto da Apple), e um token, guardado criptografado, usado só para revogar o acesso quando você exclui a conta.</li>
          </ul>
          <p>Nunca recebemos nem guardamos a sua senha do Google ou do Discord.</p>
          <p>Também guardamos a versão dos termos que você aceitou e quando.</p>

          <h3>Perfil</h3>
          <p>Nome, pronomes, bio, cor ou GIF do banner, foto de perfil e idioma do app. O e-mail e o idioma só aparecem para você.</p>

          <h3>Conteúdo que você cria</h3>
          <ul>
            <li>Mensagens em canais e conversas diretas, incluindo edições, respostas e mensagens fixadas.</li>
            <li>Arquivos enviados (até 15 MB cada e 1 GB por conta), com nome, tipo e tamanho.</li>
            <li>Reações, servidores, canais, cargos, convites, amizades e pessoas que você bloqueou.</li>
            <li>Banimentos aplicados nos seus servidores, com o motivo informado.</li>
            <li>Denúncias que você envia, com o motivo, a sua descrição e uma cópia da mensagem ou do perfil denunciado.</li>
            <li>Até qual mensagem você já leu em cada canal, para mostrar o que é novo.</li>
          </ul>

          <h3>Integração com o Discord (opcional)</h3>
          <p>Se você vincular sua conta do Discord ou importar um servidor, também tratamos:</p>
          <ul>
            <li>A lista dos servidores do Discord dos quais você participa, para você escolher o que importar.</li>
            <li>Os tokens de acesso do Discord, guardados criptografados e apagados quando você desvincula a conta.</li>
            <li>A estrutura do servidor importado: nome, ícone e canais de texto e de voz.</li>
            <li>
              Uma cópia única do histórico dos canais de texto importados, com os anexos e o nome, avatar e identificador
              de quem escreveu cada mensagem, inclusive de pessoas que não têm conta no Noxxie.
            </li>
            <li>Sua atividade no Discord (como &quot;Jogando X&quot;), somente se você ativar o compartilhamento de atividade.</li>
          </ul>

          <h3>Dados temporários</h3>
          <p>
            Seu status (online, ausente, não perturbe), sua atividade, o estado da sala de voz (microfone, áudio, câmera e
            tela) e os desenhos feitos sobre uma tela compartilhada ficam só na memória do servidor enquanto você está
            conectado. Eles não são gravados em banco de dados.
          </p>

          <h3>Dados técnicos</h3>
          <ul>
            <li>
              <strong>Endereço IP no app:</strong> usado apenas na memória do servidor, por até 60 segundos, para
              limitar o número de requisições e proteger o serviço contra abusos. Não guardamos o IP em banco de dados.
            </li>
            <li>
              <strong>Sessão:</strong> ao entrar, você recebe um token de sessão. Guardamos apenas um resumo criptográfico
              (hash) dele, válida por 30 dias e renovada enquanto você usa o app.
            </li>
            <li>
              <strong>No seu dispositivo:</strong> o app guarda localmente o token de sessão e suas preferências (tema,
              idioma, notificações, dispositivos de áudio, atalhos e outras opções).
            </li>
          </ul>
        </>
      ),
    },
    {
      id: "nao-coletamos",
      title: "O que não coletamos",
      body: (
        <ul>
          <li>
            <strong>Não gravamos chamadas.</strong> Voz, câmera e compartilhamento de tela são transmitidos diretamente
            entre os participantes (WebRTC) e não passam por um servidor de mídia nosso.
          </li>
          <li>O app não tem telemetria, rastreamento de uso nem relatórios automáticos de erro.</li>
          <li>Não exibimos anúncios e não vendemos nem alugamos seus dados.</li>
        </ul>
      ),
    },
    {
      id: "finalidades",
      title: "Para que usamos e bases legais",
      body: (
        <ul>
          <li>
            <strong>Execução do contrato</strong> (LGPD, art. 7º, V): criar e manter sua conta, entregar mensagens e
            arquivos, montar servidores e conectar as chamadas.
          </li>
          <li>
            <strong>Consentimento</strong> (art. 7º, I): vincular o Discord, importar servidores, compartilhar sua
            atividade e mostrar no Discord que você está numa chamada do Noxxie (Rich Presence). Você pode desligar cada
            um deles quando quiser.
          </li>
          <li>
            <strong>Legítimo interesse</strong> (art. 7º, IX): segurança, prevenção de abuso, limite de requisições e
            medição agregada de visitas e do desempenho deste site.
          </li>
          <li><strong>Cumprimento de obrigação legal</strong> (art. 7º, II): atender ordens de autoridades competentes.</li>
        </ul>
      ),
    },
    {
      id: "compartilhamento",
      title: "Com quem compartilhamos",
      body: (
        <>
          <p>Compartilhamos dados apenas com os fornecedores necessários para o serviço funcionar:</p>
          <ul>
            <li><strong>Amazon Web Services (AWS):</strong> servidores, banco de dados e armazenamento de arquivos, em São Paulo.</li>
            <li><strong>Vercel:</strong> hospeda este site e mede as visitas de forma agregada, sem cookies.</li>
            <li>
              <strong>PostHog:</strong> mede as visitas e o desempenho deste site sem cookies, identificadores de
              conta ou gravações de sessões. Usa o endereço IP e informações do navegador para contar visitas sem
              guardar o IP nos eventos de análise.
            </li>
            <li><strong>Google e Discord:</strong> no login e, no caso do Discord, na importação de servidores.</li>
            <li><strong>Apple:</strong> no login pelo iPhone e, ao excluir a conta, para revogar o acesso.</li>
            <li><strong>Klipy:</strong> recebe o texto das buscas de GIF e um identificador anônimo, nunca seu nome ou e-mail.</li>
            <li>
              <strong>Cloudflare e Google:</strong> servidores que ajudam a conectar as chamadas (TURN e STUN). Quando uma
              conexão direta não é possível, o áudio e o vídeo passam criptografados pelo servidor TURN.
            </li>
          </ul>
          <p>Outros pontos importantes:</p>
          <ul>
            <li>
              Como as chamadas são diretas, os outros participantes da sala podem ter acesso técnico ao seu endereço IP.
            </li>
            <li>
              Seu perfil, suas mensagens e seu status ficam visíveis para quem participa dos mesmos servidores ou
              conversas, conforme as permissões de cada servidor.
            </li>
            <li>
              Se o Rich Presence estiver ligado, o app informa ao Discord instalado no seu computador o nome do canal e do
              servidor da chamada.
            </li>
            <li>Podemos fornecer dados a autoridades quando houver obrigação legal ou ordem judicial.</li>
          </ul>
        </>
      ),
    },
    {
      id: "transferencia",
      title: "Transferência internacional",
      body: (
        <p>
          Os dados do app ficam em servidores no Brasil. Google, Discord, Klipy, Cloudflare, Vercel e PostHog podem
          tratar dados fora do país, de acordo com as próprias políticas e com as garantias previstas no art. 33 da LGPD.
        </p>
      ),
    },
    {
      id: "seguranca",
      title: "Segurança",
      body: (
        <ul>
          <li>Toda a comunicação usa conexões criptografadas (HTTPS e WebRTC criptografado).</li>
          <li>Tokens de sessão são guardados apenas como hash; tokens do Discord são criptografados (AES-256-GCM).</li>
          <li>Arquivos ficam em armazenamento privado e são entregues por links temporários.</li>
          <li>Limitamos o número de requisições e conferimos as permissões de cada ação no servidor.</li>
        </ul>
      ),
    },
    {
      id: "retencao",
      title: "Por quanto tempo guardamos",
      body: (
        <ul>
          <li>Dados da conta e do perfil: enquanto a conta existir; ao excluí-la, são apagados na hora.</li>
          <li>Mensagens e arquivos: até você ou um moderador do servidor apagá-los, ou até o servidor ser excluído.</li>
          <li>Denúncias: até serem analisadas e por mais 180 dias, mesmo que a mensagem ou a conta denunciada seja apagada.</li>
          <li>Tokens do Discord: até você desvincular a conta do Discord.</li>
          <li>Dados temporários e contagens por IP: apenas enquanto você está conectado ou durante a janela de limite.</li>
        </ul>
      ),
    },
    {
      id: "direitos",
      title: "Seus direitos",
      body: (
        <>
          <p>
            Pela LGPD (art. 18), você pode pedir a confirmação de que tratamos seus dados, acesso, correção, anonimização,
            portabilidade, exclusão, informações sobre compartilhamento e a revogação do consentimento. Também pode
            reclamar à Autoridade Nacional de Proteção de Dados (ANPD).
          </p>
          <p>Muita coisa você faz direto no app:</p>
          <ul>
            <li>Editar nome, pronomes, bio, foto e banner.</li>
            <li>Apagar suas mensagens e seus arquivos.</li>
            <li>Desvincular o Discord e desligar o compartilhamento de atividade e o Rich Presence.</li>
            <li>Sair de servidores, desfazer amizades e excluir servidores que você criou.</li>
            <li>
              <strong>Baixar uma cópia dos seus dados</strong> em Configurações → Visão geral → &quot;Baixar meus
              dados&quot;: um arquivo JSON com perfil, servidores, amizades, mensagens que você escreveu, reações, arquivos
              enviados e a conta do Discord vinculada (sem os tokens).
            </li>
            <li>
              <strong>Excluir sua conta</strong> em Configurações → Visão geral → &quot;Excluir conta&quot;.
            </li>
          </ul>
          <p>
            Ao excluir a conta, apagamos na hora seus dados de perfil, sessões, a conta do Discord vinculada e os tokens
            dela, amizades, participações em servidores, conversas diretas e os arquivos que você enviou. Mensagens enviadas
            em servidores continuam visíveis para os outros membros, mas passam a aparecer como &quot;Usuário
            removido&quot;; apague antes as que não quiser manter. Servidores em que só você está são excluídos junto. Se
            você for dono de um servidor com outras pessoas, passe a posse para alguém ou exclua o servidor antes de
            excluir a conta.
          </p>
          <p>
            Se não conseguir usar o app, ou para os demais pedidos, escreva para <ContactLink /> a partir do e-mail da sua
            conta. Respondemos em até 15 dias.{" "}
            Veja também como <Link href={localePath("pt-BR", "/delete-account")}>excluir a conta sem o app</Link>.
          </p>
        </>
      ),
    },
    {
      id: "menores",
      title: "Crianças e adolescentes",
      body: (
        <p>
          O Noxxie é destinado a pessoas com <strong>13 anos ou mais</strong>. Quem tem entre 13 e 17 anos só pode usar o
          app com autorização dos pais ou responsáveis. Se você souber de uma conta de alguém com menos de 13 anos,
          escreva para <ContactLink /> e vamos removê-la.
        </p>
      ),
    },
    {
      id: "alteracoes",
      title: "Alterações nesta política",
      body: (
        <p>
          Podemos atualizar esta política conforme o Noxxie evolui. Mudanças relevantes serão avisadas nas Novidades do
          app ou neste site, e a data no topo da página sempre indica a versão atual.
        </p>
      ),
    },
    {
      id: "contato",
      title: "Contato",
      body: (
        <p>
          Dúvidas, pedidos ou reclamações sobre privacidade: <ContactLink />. Veja também os{" "}
          <Link href={localePath("pt-BR", "/terms")}>Termos de Serviço</Link>.
        </p>
      ),
    },
  ],
};

const es: LegalDocument = {
  meta: {
    title: "Política de Privacidad — Noxxie",
    description: "Qué datos recopila Noxxie, para qué los usa, con quién los comparte y cómo ejerces tus derechos.",
  },
  title: "Política de Privacidad",
  intro: (
    <p>
      Esta política explica qué datos recopila Noxxie cuando usas la aplicación y este sitio, para qué se usan, con quién
      se comparten y cómo controlas todo esto.
    </p>
  ),
  sections: [
    {
      id: "quem-somos",
      title: "Quiénes somos",
      body: (
        <>
          <p>
            Noxxie es una aplicación de comunicación, en versión beta, para crear servidores, conversar por texto y voz y
            compartir la pantalla con amigos. La mantiene el <strong>equipo de Noxxie</strong>, que es el responsable de
            los datos personales tratados en la aplicación y en este sitio, en los términos de la Ley General de
            Protección de Datos de Brasil (Ley n.º 13.709/2018, la &quot;LGPD&quot;).
          </p>
          <p>
            Noxxie es un proyecto independiente y <strong>no tiene ningún vínculo con Discord Inc.</strong> Para hablar
            con nosotros sobre privacidad, escribe a <ContactLink />.
          </p>
        </>
      ),
    },
    {
      id: "dados-coletados",
      title: "Datos que recopilamos",
      body: (
        <>
          <h3>Datos de la cuenta</h3>
          <p>Entras en Noxxie con una cuenta de Google, de Discord o, en el iPhone, de Apple. De esos servicios, recibimos:</p>
          <ul>
            <li><strong>Google:</strong> identificador de la cuenta, correo electrónico verificado, nombre y foto de perfil.</li>
            <li><strong>Discord:</strong> identificador de la cuenta, nombre de usuario, nombre visible, avatar y correo electrónico verificado.</li>
            <li><strong>Apple:</strong> identificador de la cuenta, nombre y correo electrónico verificado (que puede ser la dirección oculta de Apple), y un token, guardado cifrado, usado solo para revocar el acceso cuando eliminas la cuenta.</li>
          </ul>
          <p>Nunca recibimos ni guardamos tu contraseña de Google o de Discord.</p>
          <p>También guardamos la versión de los términos que aceptaste y cuándo.</p>

          <h3>Perfil</h3>
          <p>Nombre, pronombres, biografía, color o GIF del banner, foto de perfil e idioma de la aplicación. El correo y el idioma solo los ves tú.</p>

          <h3>Contenido que creas</h3>
          <ul>
            <li>Mensajes en canales y mensajes directos, incluidas las ediciones, respuestas y mensajes fijados.</li>
            <li>Archivos enviados (hasta 15 MB cada uno y 1 GB por cuenta), con nombre, tipo y tamaño.</li>
            <li>Reacciones, servidores, canales, roles, invitaciones, amistades y personas que bloqueaste.</li>
            <li>Baneos aplicados en tus servidores, con el motivo indicado.</li>
            <li>Denuncias que envías, con el motivo, tu descripción y una copia del mensaje o perfil denunciado.</li>
            <li>Hasta qué mensaje has leído en cada canal, para mostrar lo que es nuevo.</li>
          </ul>

          <h3>Integración con Discord (opcional)</h3>
          <p>Si vinculas tu cuenta de Discord o importas un servidor, también tratamos:</p>
          <ul>
            <li>La lista de los servidores de Discord de los que formas parte, para que elijas qué importar.</li>
            <li>Los tokens de acceso de Discord, guardados cifrados y borrados cuando desvinculas la cuenta.</li>
            <li>La estructura del servidor importado: nombre, icono y canales de texto y de voz.</li>
            <li>
              Una copia única del historial de los canales de texto importados, con los archivos adjuntos y el nombre,
              avatar e identificador de quien escribió cada mensaje, incluso de personas que no tienen cuenta en Noxxie.
            </li>
            <li>Tu actividad en Discord (como &quot;Jugando a X&quot;), solo si activas compartir la actividad.</li>
          </ul>

          <h3>Datos temporales</h3>
          <p>
            Tu estado (en línea, ausente, no molestar), tu actividad, el estado de la sala de voz (micrófono, audio,
            cámara y pantalla) y los dibujos hechos sobre una pantalla compartida quedan solo en la memoria del servidor
            mientras estás conectado. No se graban en una base de datos.
          </p>

          <h3>Datos técnicos</h3>
          <ul>
            <li>
              <strong>Dirección IP en la aplicación:</strong> se usa solo en la memoria del servidor, durante un máximo de
              60 segundos, para limitar el número de solicitudes y proteger el servicio contra abusos. No guardamos la IP
              en una base de datos.
            </li>
            <li>
              <strong>Sesión:</strong> al entrar, recibes un token de sesión. Guardamos solo un resumen criptográfico
              (hash) de él, válido durante 30 días y renovado mientras usas la aplicación.
            </li>
            <li>
              <strong>En tu dispositivo:</strong> la aplicación guarda localmente el token de sesión y tus preferencias
              (tema, idioma, notificaciones, dispositivos de audio, atajos y otras opciones).
            </li>
          </ul>
        </>
      ),
    },
    {
      id: "nao-coletamos",
      title: "Lo que no recopilamos",
      body: (
        <ul>
          <li>
            <strong>No grabamos las llamadas.</strong> La voz, la cámara y la pantalla compartida se transmiten
            directamente entre los participantes (WebRTC) y no pasan por un servidor de medios nuestro.
          </li>
          <li>La aplicación no tiene telemetría, seguimiento de uso ni informes automáticos de errores.</li>
          <li>No mostramos anuncios y no vendemos ni alquilamos tus datos.</li>
        </ul>
      ),
    },
    {
      id: "finalidades",
      title: "Para qué los usamos y bases legales",
      body: (
        <ul>
          <li>
            <strong>Ejecución del contrato</strong> (LGPD, art. 7, V): crear y mantener tu cuenta, entregar mensajes y
            archivos, montar servidores y conectar las llamadas.
          </li>
          <li>
            <strong>Consentimiento</strong> (art. 7, I): vincular Discord, importar servidores, compartir tu actividad y
            mostrar en Discord que estás en una llamada de Noxxie (Rich Presence). Puedes desactivar cada uno de ellos
            cuando quieras.
          </li>
          <li>
            <strong>Interés legítimo</strong> (art. 7, IX): seguridad, prevención de abusos, límite de solicitudes y
            medición agregada de las visitas y del rendimiento de este sitio.
          </li>
          <li><strong>Cumplimiento de una obligación legal</strong> (art. 7, II): atender órdenes de las autoridades competentes.</li>
        </ul>
      ),
    },
    {
      id: "compartilhamento",
      title: "Con quién los compartimos",
      body: (
        <>
          <p>Compartimos datos solo con los proveedores necesarios para que el servicio funcione:</p>
          <ul>
            <li><strong>Amazon Web Services (AWS):</strong> servidores, base de datos y almacenamiento de archivos, en São Paulo.</li>
            <li><strong>Vercel:</strong> aloja este sitio y mide las visitas de forma agregada, sin cookies.</li>
            <li>
              <strong>PostHog:</strong> mide las visitas y el rendimiento de este sitio sin cookies, identificadores
              de cuenta ni grabaciones de sesiones. Usa la dirección IP y datos del navegador para contar visitas sin
              guardar la IP en los eventos de análisis.
            </li>
            <li><strong>Google y Discord:</strong> en el inicio de sesión y, en el caso de Discord, en la importación de servidores.</li>
            <li><strong>Apple:</strong> en el inicio de sesión desde el iPhone y, al eliminar la cuenta, para revocar el acceso.</li>
            <li><strong>Klipy:</strong> recibe el texto de las búsquedas de GIF y un identificador anónimo, nunca tu nombre ni tu correo.</li>
            <li>
              <strong>Cloudflare y Google:</strong> servidores que ayudan a conectar las llamadas (TURN y STUN). Cuando no
              es posible una conexión directa, el audio y el vídeo pasan cifrados por el servidor TURN.
            </li>
          </ul>
          <p>Otros puntos importantes:</p>
          <ul>
            <li>
              Como las llamadas son directas, los demás participantes de la sala pueden tener acceso técnico a tu
              dirección IP.
            </li>
            <li>
              Tu perfil, tus mensajes y tu estado son visibles para quienes participan en los mismos servidores o
              conversaciones, según los permisos de cada servidor.
            </li>
            <li>
              Si Rich Presence está activado, la aplicación informa al Discord instalado en tu ordenador el nombre del
              canal y del servidor de la llamada.
            </li>
            <li>Podemos facilitar datos a las autoridades cuando exista una obligación legal o una orden judicial.</li>
          </ul>
        </>
      ),
    },
    {
      id: "transferencia",
      title: "Transferencia internacional",
      body: (
        <p>
          Los datos de la aplicación están en servidores en Brasil. Google, Discord, Klipy, Cloudflare, Vercel y PostHog
          pueden tratar datos fuera del país, de acuerdo con sus propias políticas y con las garantías previstas en el
          art. 33 de la LGPD.
        </p>
      ),
    },
    {
      id: "seguranca",
      title: "Seguridad",
      body: (
        <ul>
          <li>Toda la comunicación usa conexiones cifradas (HTTPS y WebRTC cifrado).</li>
          <li>Los tokens de sesión se guardan solo como hash; los tokens de Discord están cifrados (AES-256-GCM).</li>
          <li>Los archivos están en un almacenamiento privado y se entregan mediante enlaces temporales.</li>
          <li>Limitamos el número de solicitudes y comprobamos los permisos de cada acción en el servidor.</li>
        </ul>
      ),
    },
    {
      id: "retencao",
      title: "Cuánto tiempo los guardamos",
      body: (
        <ul>
          <li>Datos de la cuenta y del perfil: mientras exista la cuenta; al eliminarla, se borran en el momento.</li>
          <li>Mensajes y archivos: hasta que tú o un moderador del servidor los borre, o hasta que se elimine el servidor.</li>
          <li>Denuncias: hasta que se revisen y durante 180 días más, aunque se borre el mensaje o la cuenta denunciada.</li>
          <li>Tokens de Discord: hasta que desvincules tu cuenta de Discord.</li>
          <li>Datos temporales y recuentos por IP: solo mientras estás conectado o durante la ventana del límite.</li>
        </ul>
      ),
    },
    {
      id: "direitos",
      title: "Tus derechos",
      body: (
        <>
          <p>
            Según la LGPD (art. 18), puedes solicitar la confirmación de que tratamos tus datos, el acceso, la
            corrección, la anonimización, la portabilidad, la eliminación, información sobre con quién se comparten y
            la revocación del consentimiento. También puedes presentar una reclamación ante la Autoridad Nacional de
            Protección de Datos de Brasil (ANPD).
          </p>
          <p>Mucho de esto lo haces directamente en la aplicación:</p>
          <ul>
            <li>Editar tu nombre, pronombres, biografía, foto y banner.</li>
            <li>Borrar tus mensajes y tus archivos.</li>
            <li>Desvincular Discord y desactivar compartir la actividad y Rich Presence.</li>
            <li>Salir de servidores, eliminar amistades y eliminar servidores que creaste.</li>
            <li>
              <strong>Descargar una copia de tus datos</strong> en Configuración → General → &quot;Descargar mis
              datos&quot;: un archivo JSON con tu perfil, servidores, amistades, mensajes que escribiste, reacciones,
              archivos enviados y la cuenta de Discord vinculada (sin los tokens).
            </li>
            <li>
              <strong>Eliminar tu cuenta</strong> en Configuración → General → &quot;Eliminar cuenta&quot;.
            </li>
          </ul>
          <p>
            Al eliminar la cuenta, borramos en el momento tus datos de perfil, sesiones, la cuenta de Discord vinculada y
            sus tokens, amistades, participaciones en servidores, mensajes directos y los archivos que enviaste. Los
            mensajes enviados en servidores siguen visibles para los demás miembros, pero pasan a aparecer como
            &quot;Usuário removido&quot; (usuario eliminado); borra antes los que no quieras conservar. Los servidores
            donde solo estás tú se eliminan junto con ella. Si eres dueño de un servidor con otras personas, transfiere
            la propiedad a alguien o elimina el servidor antes de eliminar la cuenta.
          </p>
          <p>
            Si no puedes usar la aplicación, o para las demás solicitudes, escribe a <ContactLink /> desde el correo de
            tu cuenta. Respondemos en un plazo de 15 días.{" "}
            Mira también cómo <Link href={localePath("es", "/delete-account")}>eliminar la cuenta sin la aplicación</Link>.
          </p>
        </>
      ),
    },
    {
      id: "menores",
      title: "Niños y adolescentes",
      body: (
        <p>
          Noxxie está dirigido a personas de <strong>13 años o más</strong>. Quienes tienen entre 13 y 17 años solo
          pueden usar la aplicación con la autorización de sus padres o tutores. Si sabes de una cuenta de alguien menor
          de 13 años, escribe a <ContactLink /> y la eliminaremos.
        </p>
      ),
    },
    {
      id: "alteracoes",
      title: "Cambios en esta política",
      body: (
        <p>
          Podemos actualizar esta política a medida que Noxxie evolucione. Los cambios relevantes se anunciarán en las
          Novedades de la aplicación o en este sitio, y la fecha en la parte superior de la página siempre indica la
          versión vigente.
        </p>
      ),
    },
    {
      id: "contato",
      title: "Contacto",
      body: (
        <p>
          Dudas, solicitudes o reclamaciones sobre privacidad: <ContactLink />. Consulta también los{" "}
          <Link href={localePath("es", "/terms")}>Términos del Servicio</Link>.
        </p>
      ),
    },
  ],
};

export const PRIVACY: Record<Locale, LegalDocument> = { en, "pt-BR": ptBR, es };
