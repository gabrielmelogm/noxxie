import Link from "next/link";
import { ContactLink, type LegalDocument } from "@/components/LegalPage";
import { localePath, type Locale } from "@/i18n/config";

// How to delete a Noxxie account without the app installed. Google Play links
// here from the store page, so the address must not change. What is deleted
// must match `apps/api/src/account.rs` and the privacy policy.

/** Date of the current version, `YYYY-MM-DD`. */
export const DELETE_ACCOUNT_UPDATED = "2026-12-22";

/** The app in the browser: the same account, so nothing to install. */
const WEB_APP = "https://app.noxxie.io";

function WebApp() {
  return <a href={WEB_APP}>app.noxxie.io</a>;
}

const en: LegalDocument = {
  meta: {
    title: "Delete your account — Noxxie",
    description: "How to delete your Noxxie account and data, with or without the app installed.",
  },
  title: "Delete your Noxxie account",
  intro: <p>You can delete your account and its data at any time, without having the app installed.</p>,
  sections: [
    {
      id: "navegador",
      title: "In the browser",
      body: (
        <>
          <ol>
            <li>Open <WebApp /> and sign in with the same Google or Discord account you use on Noxxie. Signing in confirms that the account is yours.</li>
            <li>Open Settings → Overview.</li>
            <li>At the bottom of the page, choose &quot;Delete account&quot; and confirm.</li>
          </ol>
          <p>The account is deleted right away. This cannot be undone.</p>
        </>
      ),
    },
    {
      id: "aplicativo",
      title: "In the app",
      body: <p>On the computer, iPhone or Android, open your account settings and choose &quot;Delete account&quot;.</p>,
    },
    {
      id: "email",
      title: "By email",
      body: (
        <p>
          If you cannot sign in, write to <ContactLink /> from your account&apos;s email address, asking for the Noxxie
          account to be deleted. We may ask for a confirmation from that address, and we reply within 15 days.
        </p>
      ),
    },
    {
      id: "antes",
      title: "Before you delete",
      body: (
        <ul>
          <li>If you own a server with other people, hand it over to someone (when leaving the server) or delete it first. Servers with only you in them are deleted along with the account.</li>
          <li>Messages in servers stay after the account is gone. Delete the ones you don&apos;t want to keep first.</li>
          <li>To keep a copy, use Settings → Overview → &quot;Download my data&quot;.</li>
        </ul>
      ),
    },
    {
      id: "apagado",
      title: "What is deleted",
      body: (
        <ul>
          <li>Your email, name, picture, bio and the rest of your profile.</li>
          <li>Sessions on every device and the linked Discord account, with its tokens.</li>
          <li>Friendships, server memberships and direct conversations, with all their messages.</li>
          <li>The files you sent, including those in servers.</li>
        </ul>
      ),
    },
    {
      id: "mantido",
      title: "What is kept",
      body: (
        <>
          <p>
            Messages you sent in servers remain visible to the other members, without your name or picture: they appear
            as as &quot;Deleted user&quot;quot;Usuário removidoas &quot;Deleted user&quot;quot; (removed user). They stay until someone who moderates the server deletes them, or until the server is deleted.
          </p>
          <p>Details in the <Link href={localePath("en", "/privacy")}>Privacy Policy</Link>.</p>
        </>
      ),
    },
  ],
};

const ptBR: LegalDocument = {
  meta: {
    title: "Excluir sua conta — Noxxie",
    description: "Como excluir sua conta e seus dados do Noxxie, com ou sem o app instalado.",
  },
  title: "Excluir sua conta do Noxxie",
  intro: <p>Você pode excluir sua conta e os dados dela quando quiser, mesmo sem ter o app instalado.</p>,
  sections: [
    {
      id: "navegador",
      title: "Pelo navegador",
      body: (
        <>
          <ol>
            <li>Abra <WebApp /> e entre com a mesma conta do Google ou do Discord que você usa no Noxxie. O login confirma que a conta é sua.</li>
            <li>Abra Configurações → Visão geral.</li>
            <li>No fim da página, escolha &quot;Excluir conta&quot; e confirme.</li>
          </ol>
          <p>A conta é excluída na hora. Não dá para desfazer.</p>
        </>
      ),
    },
    {
      id: "aplicativo",
      title: "Pelo app",
      body: <p>No computador, no iPhone ou no Android, abra as configurações da sua conta e escolha &quot;Excluir conta&quot;.</p>,
    },
    {
      id: "email",
      title: "Por e-mail",
      body: (
        <p>
          Se não conseguir entrar, escreva para <ContactLink /> a partir do e-mail da sua conta, pedindo a exclusão da
          conta do Noxxie. Podemos pedir uma confirmação por esse endereço, e respondemos em até 15 dias.
        </p>
      ),
    },
    {
      id: "antes",
      title: "Antes de excluir",
      body: (
        <ul>
          <li>Se você é dono de um servidor com outras pessoas, passe a posse para alguém (ao sair do servidor) ou exclua o servidor antes. Servidores em que só você está são excluídos junto com a conta.</li>
          <li>As mensagens em servidores ficam depois que a conta some. Apague antes as que não quiser manter.</li>
          <li>Para guardar uma cópia, use Configurações → Visão geral → &quot;Baixar meus dados&quot;.</li>
        </ul>
      ),
    },
    {
      id: "apagado",
      title: "O que é apagado",
      body: (
        <ul>
          <li>Seu e-mail, nome, foto, bio e o restante do perfil.</li>
          <li>As sessões em todos os aparelhos e a conta do Discord vinculada, com os tokens dela.</li>
          <li>Amizades, participações em servidores e conversas diretas, com todas as mensagens delas.</li>
          <li>Os arquivos que você enviou, inclusive em servidores.</li>
        </ul>
      ),
    },
    {
      id: "mantido",
      title: "O que é mantido",
      body: (
        <>
          <p>
            As mensagens que você enviou em servidores continuam visíveis para os outros membros, sem o seu nome e a sua
            foto: aparecem como &quot;Usuário removido&quot;. Ficam até alguém que modera o servidor apagá-las, ou até o servidor ser excluído.
          </p>
          <p>Mais detalhes na <Link href={localePath("pt-BR", "/privacy")}>Política de Privacidade</Link>.</p>
        </>
      ),
    },
  ],
};

const es: LegalDocument = {
  meta: {
    title: "Eliminar tu cuenta — Noxxie",
    description: "Cómo eliminar tu cuenta y tus datos de Noxxie, con o sin la aplicación instalada.",
  },
  title: "Eliminar tu cuenta de Noxxie",
  intro: <p>Puedes eliminar tu cuenta y sus datos cuando quieras, incluso sin tener la aplicación instalada.</p>,
  sections: [
    {
      id: "navegador",
      title: "Desde el navegador",
      body: (
        <>
          <ol>
            <li>Abre <WebApp /> y entra con la misma cuenta de Google o de Discord que usas en Noxxie. El inicio de sesión confirma que la cuenta es tuya.</li>
            <li>Abre Configuración → General.</li>
            <li>Al final de la página, elige &quot;Eliminar cuenta&quot; y confirma.</li>
          </ol>
          <p>La cuenta se elimina en el momento. No se puede deshacer.</p>
        </>
      ),
    },
    {
      id: "aplicativo",
      title: "Desde la aplicación",
      body: <p>En el ordenador, el iPhone o Android, abre la configuración de tu cuenta y elige &quot;Eliminar cuenta&quot;.</p>,
    },
    {
      id: "email",
      title: "Por correo",
      body: (
        <p>
          Si no puedes entrar, escribe a <ContactLink /> desde el correo de tu cuenta y pide que se elimine la cuenta de
          Noxxie. Podemos pedir una confirmación desde esa dirección, y respondemos en un plazo de 15 días.
        </p>
      ),
    },
    {
      id: "antes",
      title: "Antes de eliminar",
      body: (
        <ul>
          <li>Si eres dueño de un servidor con otras personas, traspásalo a alguien (al salir del servidor) o elimínalo antes. Los servidores en los que solo estás tú se eliminan junto con la cuenta.</li>
          <li>Los mensajes en servidores permanecen después de eliminar la cuenta. Borra antes los que no quieras conservar.</li>
          <li>Para guardar una copia, usa Configuración → General → &quot;Descargar mis datos&quot;.</li>
        </ul>
      ),
    },
    {
      id: "apagado",
      title: "Qué se elimina",
      body: (
        <ul>
          <li>Tu correo, nombre, foto, biografía y el resto del perfil.</li>
          <li>Las sesiones en todos los dispositivos y la cuenta de Discord vinculada, con sus tokens.</li>
          <li>Amistades, participaciones en servidores y conversaciones directas, con todos sus mensajes.</li>
          <li>Los archivos que enviaste, también en servidores.</li>
        </ul>
      ),
    },
    {
      id: "mantido",
      title: "Qué se conserva",
      body: (
        <>
          <p>
            Los mensajes que enviaste en servidores siguen visibles para los demás miembros, sin tu nombre ni tu foto:
            aparecen como como &quot;Usuario eliminado&quot;quot;Usuário removidocomo &quot;Usuario eliminado&quot;quot; (usuario eliminado). Permanecen hasta que alguien que modere el servidor los borre, o hasta que se elimine el servidor.
          </p>
          <p>Más detalles en la <Link href={localePath("es", "/privacy")}>Política de Privacidad</Link>.</p>
        </>
      ),
    },
  ],
};

export const DELETE_ACCOUNT: Record<Locale, LegalDocument> = { en, "pt-BR": ptBR, es };
