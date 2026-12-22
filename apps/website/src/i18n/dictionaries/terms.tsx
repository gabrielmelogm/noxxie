import Link from "next/link";
import { ContactLink, type LegalDocument } from "@/components/LegalPage";
import { localePath, type Locale } from "@/i18n/config";

// The terms of service in each language. Portuguese is the original text; the
// other languages are faithful translations of it. The section ids are the
// anchors in the URL and stay the same in every language.

/** Date of the current version (shown at the top of the page). */
export const TERMS_UPDATED = "2026-12-22";

const en: LegalDocument = {
  meta: {
    title: "Terms of Service — Noxxie",
    description: "The rules for using Noxxie: account, content, conduct, Discord import and responsibilities.",
  },
  title: "Terms of Service",
  intro: <p>These are the rules for using Noxxie. We kept the text short and direct so you know exactly what to expect.</p>,
  sections: [
    {
      id: "aceitacao",
      title: "Acceptance",
      body: (
        <p>
          These terms apply to the Noxxie app and to this website, maintained by the Noxxie team. By creating an account
          or using Noxxie, you agree to them and to the <Link href={localePath("en", "/privacy")}>Privacy Policy</Link>.
          If you do not agree, do not use the service. The app asks you to accept them and records the version and the date.
        </p>
      ),
    },
    {
      id: "servico",
      title: "The service",
      body: (
        <>
          <p>
            Noxxie lets you create servers, chat by text and voice, share your screen and import the structure of
            Discord servers. It is in <strong>beta</strong>:
          </p>
          <ul>
            <li>it is free and provided as is;</li>
            <li>it may change, become unstable, lose features or suffer interruptions;</li>
            <li>it may have bugs that affect messages, files or calls, so keep a copy of anything important.</li>
          </ul>
          <p>
            Noxxie is an independent project and <strong>is not affiliated with, sponsored or endorsed by Discord
            Inc.</strong> &quot;Discord&quot; is a trademark of its respective owners.
          </p>
        </>
      ),
    },
    {
      id: "conta",
      title: "Your account",
      body: (
        <ul>
          <li>
            You must be <strong>13 years of age or older</strong>. Between 13 and 17, only with the authorization of your
            parents or guardians, who are also responsible for your use.
          </li>
          <li>You sign in with a Google or Discord account. Keep that account and your devices secure.</li>
          <li>You are responsible for what happens in your account. If you notice unauthorized access, sign out of your sessions and let us know.</li>
          <li>Do not create accounts to impersonate someone else or to get around a suspension.</li>
        </ul>
      ),
    },
    {
      id: "conteudo",
      title: "Your content",
      body: (
        <>
          <p>
            Messages, files, images and other content you send remain yours. For the service to work, you grant us a
            free, non-exclusive and limited license to store, copy, process and display that content to the people you
            chose to share it with, only for as long as it is on Noxxie.
          </p>
          <p>
            You are responsible for what you post and you warrant that you have the right to share that content. People
            in a server or conversation can see, copy or pass on what you send there.
          </p>
        </>
      ),
    },
    {
      id: "regras",
      title: "Rules of use",
      body: (
        <>
          <p>On Noxxie, you may not:</p>
          <ul>
            <li>post illegal content, including any form of sexual abuse or exploitation of children and teenagers;</li>
            <li>harass, threaten or stalk people or groups, or incite hatred or violence against them;</li>
            <li>send spam, scams, phishing, viruses or any malicious software;</li>
            <li>infringe copyrights, trademarks or the privacy of other people;</li>
            <li>share your screen, record or disclose other people&apos;s conversations without their consent;</li>
            <li>impersonate another person, Noxxie or its team;</li>
            <li>
              try to get around the service&apos;s limits, permissions or security, overload it, or access it through
              automation and scraping without authorization.
            </li>
          </ul>
        </>
      ),
    },
    {
      id: "moderacao",
      title: "Servers and moderation",
      body: (
        <ul>
          <li>
            Owners and moderators set the rules of their own servers and can manage roles, delete messages, mute and ban
            members.
          </li>
          <li>
            The Noxxie team may remove content, limit features or suspend accounts and servers that violate these terms
            or the law, with or without prior notice, depending on the severity.
          </li>
          <li>
            To report a message or a person, use &quot;Report&quot; in the message or profile menu in the app, or write
            to <ContactLink />. The Noxxie team reviews reports and never tells the reported person who sent them.
          </li>
        </ul>
      ),
    },
    {
      id: "discord",
      title: "Discord import",
      body: (
        <ul>
          <li>You may only import Discord servers that you administer.</li>
          <li>
            The import copies the structure and the history of the text channels, including other people&apos;s
            messages and names. You are responsible for having the right to make this copy and for informing the members
            of your server.
          </li>
          <li>Your use of Discord remains subject to Discord&apos;s own terms and policies.</li>
        </ul>
      ),
    },
    {
      id: "terceiros",
      title: "Third-party services",
      body: (
        <p>
          Noxxie uses third-party services, such as Google and Discord for sign-in, Klipy for GIFs and Cloudflare to
          connect calls. The use of these services is also governed by each one&apos;s terms, and we are not responsible
          for their content or availability.
        </p>
      ),
    },
    {
      id: "limites",
      title: "Usage limits",
      body: (
        <p>
          To keep the service stable and fair, there are limits, such as 15 MB per file, 1 GB of files per account and a
          maximum number of actions per minute. These limits may change as Noxxie evolves.
        </p>
      ),
    },
    {
      id: "software",
      title: "Software and updates",
      body: (
        <ul>
          <li>The desktop app downloads and installs updates automatically to fix bugs and bring new features.</li>
          <li>
            Noxxie&apos;s code is available on{" "}
            <a href="https://github.com/gabrielmelogm/noxxie" target="_blank" rel="noopener noreferrer">GitHub</a>,
            subject to the license published there.
          </li>
          <li>The Noxxie name and brand may not be used in a way that misleads people about the origin of a product.</li>
        </ul>
      ),
    },
    {
      id: "responsabilidade",
      title: "Disclaimer and limitation of liability",
      body: (
        <>
          <p>
            To the extent permitted by law, Noxxie is provided without warranties of uninterrupted or error-free operation
            or of fitness for a particular purpose, and the Noxxie team is not liable for indirect damages, loss of data
            or profits, or for content posted by users.
          </p>
          <p>
            Nothing in these terms limits the rights you have under the Brazilian Consumer Protection Code (Código de
            Defesa do Consumidor) and the LGPD.
          </p>
        </>
      ),
    },
    {
      id: "encerramento",
      title: "Termination",
      body: (
        <p>
          You can stop using Noxxie at any time and delete your account in Settings → Overview (or ask by email at{" "}
          <ContactLink />), as explained in the{" "}
          <Link href={`${localePath("en", "/privacy")}#direitos`}>Privacy Policy</Link>. We may also terminate accounts
          that violate these terms or discontinue the service, giving advance notice whenever possible.
        </p>
      ),
    },
    {
      id: "alteracoes",
      title: "Changes to these terms",
      body: (
        <p>
          We may update these terms. Significant changes will be announced on the app&apos;s What&apos;s new page or on
          this website. Continuing to use Noxxie after that means you accept the new version.
        </p>
      ),
    },
    {
      id: "lei",
      title: "Governing law",
      body: (
        <p>
          These terms are governed by the laws of Brazil. The courts of the user&apos;s place of residence are chosen to
          settle any matter related to them.
        </p>
      ),
    },
    {
      id: "contato",
      title: "Contact",
      body: <p>Questions about these terms: <ContactLink />.</p>,
    },
  ],
};

const ptBR: LegalDocument = {
  meta: {
    title: "Termos de Serviço — Noxxie",
    description: "As regras para usar o Noxxie: conta, conteúdo, conduta, importação do Discord e responsabilidades.",
  },
  title: "Termos de Serviço",
  intro: <p>Estas são as regras para usar o Noxxie. Escrevemos o texto de forma curta e direta para que você saiba exatamente o que esperar.</p>,
  sections: [
    {
      id: "aceitacao",
      title: "Aceitação",
      body: (
        <p>
          Estes termos valem para o aplicativo Noxxie e para este site, mantidos pela equipe Noxxie. Ao criar uma conta ou
          usar o Noxxie, você concorda com eles e com a <Link href={localePath("pt-BR", "/privacy")}>Política de Privacidade</Link>. Se não
          concordar, não use o serviço. O app pede o seu aceite e registra a versão e a data.
        </p>
      ),
    },
    {
      id: "servico",
      title: "O serviço",
      body: (
        <>
          <p>
            O Noxxie permite criar servidores, conversar por texto e voz, compartilhar a tela e importar a estrutura de
            servidores do Discord. Ele está em <strong>beta</strong>:
          </p>
          <ul>
            <li>é gratuito e oferecido no estado em que se encontra;</li>
            <li>pode mudar, ficar instável, perder recursos ou passar por interrupções;</li>
            <li>pode ter bugs que afetem mensagens, arquivos ou chamadas, então guarde cópia do que for importante.</li>
          </ul>
          <p>
            O Noxxie é um projeto independente e <strong>não é afiliado, patrocinado nem aprovado pelo Discord Inc.</strong>{" "}
            &quot;Discord&quot; é marca de seus respectivos donos.
          </p>
        </>
      ),
    },
    {
      id: "conta",
      title: "Sua conta",
      body: (
        <ul>
          <li>
            Você precisa ter <strong>13 anos ou mais</strong>. Entre 13 e 17 anos, só com autorização dos pais ou
            responsáveis, que também respondem pelo uso.
          </li>
          <li>O acesso é feito com uma conta Google ou Discord. Mantenha essa conta e os seus dispositivos seguros.</li>
          <li>Você é responsável pelo que acontece na sua conta. Se perceber um acesso indevido, saia das sessões e nos avise.</li>
          <li>Não crie contas para se passar por outra pessoa ou para contornar uma suspensão.</li>
        </ul>
      ),
    },
    {
      id: "conteudo",
      title: "Seu conteúdo",
      body: (
        <>
          <p>
            Mensagens, arquivos, imagens e outros conteúdos que você envia continuam sendo seus. Para o serviço funcionar,
            você nos dá uma licença gratuita, não exclusiva e limitada para armazenar, copiar, processar e exibir esse
            conteúdo às pessoas com quem você escolheu compartilhá-lo, apenas enquanto ele estiver no Noxxie.
          </p>
          <p>
            Você é responsável pelo que publica e garante que tem o direito de compartilhar esse conteúdo. Quem participa
            de um servidor ou conversa pode ver, copiar ou repassar o que você envia ali.
          </p>
        </>
      ),
    },
    {
      id: "regras",
      title: "Regras de uso",
      body: (
        <>
          <p>No Noxxie, é proibido:</p>
          <ul>
            <li>publicar conteúdo ilegal, incluindo qualquer forma de abuso ou exploração sexual de crianças e adolescentes;</li>
            <li>assediar, ameaçar, perseguir ou incitar ódio ou violência contra pessoas ou grupos;</li>
            <li>enviar spam, golpes, phishing, vírus ou qualquer software malicioso;</li>
            <li>violar direitos autorais, marcas ou a privacidade de outras pessoas;</li>
            <li>compartilhar a tela, gravar ou divulgar conversas de outras pessoas sem o consentimento delas;</li>
            <li>se passar por outra pessoa, pelo Noxxie ou por sua equipe;</li>
            <li>
              tentar burlar limites, permissões ou a segurança do serviço, sobrecarregá-lo, ou acessá-lo por automação e
              scraping sem autorização.
            </li>
          </ul>
        </>
      ),
    },
    {
      id: "moderacao",
      title: "Servidores e moderação",
      body: (
        <ul>
          <li>
            Donos e moderadores definem as regras dos próprios servidores e podem gerenciar cargos, apagar mensagens,
            silenciar e banir membros.
          </li>
          <li>
            A equipe Noxxie pode remover conteúdo, limitar recursos ou suspender contas e servidores que violem estes
            termos ou a lei, com ou sem aviso prévio, conforme a gravidade.
          </li>
          <li>
            Para denunciar uma mensagem ou uma pessoa, use &quot;Denunciar&quot; no menu da mensagem ou do perfil no app,
            ou escreva para <ContactLink />. A equipe Noxxie analisa as denúncias e nunca conta à pessoa denunciada quem
            as enviou.
          </li>
        </ul>
      ),
    },
    {
      id: "discord",
      title: "Importação do Discord",
      body: (
        <ul>
          <li>Você só pode importar servidores do Discord que administra.</li>
          <li>
            A importação copia a estrutura e o histórico dos canais de texto, inclusive mensagens e nomes de outras
            pessoas. Você é responsável por ter o direito de fazer essa cópia e por avisar os membros do seu servidor.
          </li>
          <li>O uso do Discord continua sujeito aos termos e às políticas do próprio Discord.</li>
        </ul>
      ),
    },
    {
      id: "terceiros",
      title: "Serviços de terceiros",
      body: (
        <p>
          O Noxxie usa serviços de terceiros, como Google e Discord para o login, Klipy para os GIFs e Cloudflare para
          conectar as chamadas. O uso desses serviços também segue os termos de cada um, e não respondemos pelo
          conteúdo ou pela disponibilidade deles.
        </p>
      ),
    },
    {
      id: "limites",
      title: "Limites de uso",
      body: (
        <p>
          Para manter o serviço estável e justo, há limites, como 15 MB por arquivo, 1 GB de arquivos por conta e um
          número máximo de ações por minuto. Esses limites podem mudar conforme o Noxxie evolui.
        </p>
      ),
    },
    {
      id: "software",
      title: "Software e atualizações",
      body: (
        <ul>
          <li>O app para computador baixa e instala atualizações automaticamente para corrigir falhas e trazer novidades.</li>
          <li>
            O código do Noxxie está disponível no{" "}
            <a href="https://github.com/gabrielmelogm/noxxie" target="_blank" rel="noopener noreferrer">GitHub</a>, sujeito à
            licença publicada lá.
          </li>
          <li>O nome e a marca Noxxie não podem ser usados de forma que confunda as pessoas sobre a origem de um produto.</li>
        </ul>
      ),
    },
    {
      id: "responsabilidade",
      title: "Isenção e limitação de responsabilidade",
      body: (
        <>
          <p>
            Na medida permitida pela lei, o Noxxie é oferecido sem garantias de funcionamento ininterrupto, livre de erros
            ou adequado a uma finalidade específica, e a equipe Noxxie não responde por danos indiretos, perda de dados ou
            lucros, nem por conteúdo publicado por usuários.
          </p>
          <p>Nada nestes termos limita os direitos que você tem pelo Código de Defesa do Consumidor e pela LGPD.</p>
        </>
      ),
    },
    {
      id: "encerramento",
      title: "Encerramento",
      body: (
        <p>
          Você pode parar de usar o Noxxie a qualquer momento e excluir sua conta em Configurações → Visão geral (ou pedir
          pelo e-mail <ContactLink />), como explica a <Link href={`${localePath("pt-BR", "/privacy")}#direitos`}>Política de Privacidade</Link>. Também podemos encerrar contas
          que violem estes termos ou encerrar o serviço, avisando com antecedência sempre que possível.
        </p>
      ),
    },
    {
      id: "alteracoes",
      title: "Alterações nestes termos",
      body: (
        <p>
          Podemos atualizar estes termos. Mudanças relevantes serão avisadas nas Novidades do app ou neste site. Continuar
          usando o Noxxie depois disso significa aceitar a nova versão.
        </p>
      ),
    },
    {
      id: "lei",
      title: "Lei aplicável",
      body: (
        <p>
          Estes termos seguem as leis do Brasil. Fica eleito o foro do domicílio do usuário para resolver qualquer
          questão relacionada a eles.
        </p>
      ),
    },
    {
      id: "contato",
      title: "Contato",
      body: <p>Dúvidas sobre estes termos: <ContactLink />.</p>,
    },
  ],
};

const es: LegalDocument = {
  meta: {
    title: "Términos del Servicio — Noxxie",
    description: "Las normas para usar Noxxie: cuenta, contenido, conducta, importación desde Discord y responsabilidades.",
  },
  title: "Términos del Servicio",
  intro: <p>Estas son las normas para usar Noxxie. Escribimos el texto de forma breve y directa para que sepas exactamente qué esperar.</p>,
  sections: [
    {
      id: "aceitacao",
      title: "Aceptación",
      body: (
        <p>
          Estos términos se aplican a la aplicación Noxxie y a este sitio, mantenidos por el equipo de Noxxie. Al crear
          una cuenta o usar Noxxie, aceptas estos términos y la{" "}
          <Link href={localePath("es", "/privacy")}>Política de Privacidad</Link>. Si no estás de acuerdo, no uses el
          servicio. La aplicación te pide que los aceptes y registra la versión y la fecha.
        </p>
      ),
    },
    {
      id: "servico",
      title: "El servicio",
      body: (
        <>
          <p>
            Noxxie permite crear servidores, conversar por texto y voz, compartir la pantalla e importar la estructura de
            servidores de Discord. Está en <strong>beta</strong>:
          </p>
          <ul>
            <li>es gratuito y se ofrece en el estado en que se encuentra;</li>
            <li>puede cambiar, volverse inestable, perder funciones o sufrir interrupciones;</li>
            <li>puede tener errores que afecten a mensajes, archivos o llamadas, así que guarda una copia de lo que sea importante.</li>
          </ul>
          <p>
            Noxxie es un proyecto independiente y <strong>no está afiliado, patrocinado ni aprobado por Discord
            Inc.</strong> &quot;Discord&quot; es una marca de sus respectivos propietarios.
          </p>
        </>
      ),
    },
    {
      id: "conta",
      title: "Tu cuenta",
      body: (
        <ul>
          <li>
            Debes tener <strong>13 años o más</strong>. Entre los 13 y los 17 años, solo con la autorización de tus padres
            o tutores, que también responden por el uso.
          </li>
          <li>El acceso se hace con una cuenta de Google o de Discord. Mantén esa cuenta y tus dispositivos seguros.</li>
          <li>Eres responsable de lo que ocurre en tu cuenta. Si notas un acceso indebido, cierra las sesiones y avísanos.</li>
          <li>No crees cuentas para hacerte pasar por otra persona ni para eludir una suspensión.</li>
        </ul>
      ),
    },
    {
      id: "conteudo",
      title: "Tu contenido",
      body: (
        <>
          <p>
            Los mensajes, archivos, imágenes y demás contenidos que envías siguen siendo tuyos. Para que el servicio
            funcione, nos concedes una licencia gratuita, no exclusiva y limitada para almacenar, copiar, procesar y
            mostrar ese contenido a las personas con las que elegiste compartirlo, solo mientras esté en Noxxie.
          </p>
          <p>
            Eres responsable de lo que publicas y garantizas que tienes derecho a compartir ese contenido. Quienes
            participan en un servidor o conversación pueden ver, copiar o reenviar lo que envías allí.
          </p>
        </>
      ),
    },
    {
      id: "regras",
      title: "Normas de uso",
      body: (
        <>
          <p>En Noxxie, está prohibido:</p>
          <ul>
            <li>publicar contenido ilegal, incluida cualquier forma de abuso o explotación sexual de niños y adolescentes;</li>
            <li>acosar, amenazar, perseguir o incitar al odio o a la violencia contra personas o grupos;</li>
            <li>enviar spam, estafas, phishing, virus o cualquier software malicioso;</li>
            <li>vulnerar derechos de autor, marcas o la privacidad de otras personas;</li>
            <li>compartir la pantalla, grabar o divulgar conversaciones de otras personas sin su consentimiento;</li>
            <li>hacerse pasar por otra persona, por Noxxie o por su equipo;</li>
            <li>
              intentar eludir los límites, los permisos o la seguridad del servicio, sobrecargarlo o acceder a él mediante
              automatización y scraping sin autorización.
            </li>
          </ul>
        </>
      ),
    },
    {
      id: "moderacao",
      title: "Servidores y moderación",
      body: (
        <ul>
          <li>
            Los dueños y moderadores definen las normas de sus propios servidores y pueden gestionar roles, borrar
            mensajes, silenciar y banear a miembros.
          </li>
          <li>
            El equipo de Noxxie puede retirar contenido, limitar funciones o suspender cuentas y servidores que infrinjan
            estos términos o la ley, con o sin aviso previo, según la gravedad.
          </li>
          <li>
            Para denunciar un mensaje o a una persona, usa &quot;Denunciar&quot; en el menú del mensaje o del perfil en la
            aplicación, o escribe a <ContactLink />. El equipo de Noxxie revisa las denuncias y nunca le dice a la persona
            denunciada quién las envió.
          </li>
        </ul>
      ),
    },
    {
      id: "discord",
      title: "Importación desde Discord",
      body: (
        <ul>
          <li>Solo puedes importar servidores de Discord que administres.</li>
          <li>
            La importación copia la estructura y el historial de los canales de texto, incluidos los mensajes y nombres
            de otras personas. Eres responsable de tener el derecho a hacer esa copia y de avisar a los miembros de tu
            servidor.
          </li>
          <li>El uso de Discord sigue sujeto a los términos y políticas del propio Discord.</li>
        </ul>
      ),
    },
    {
      id: "terceiros",
      title: "Servicios de terceros",
      body: (
        <p>
          Noxxie usa servicios de terceros, como Google y Discord para el inicio de sesión, Klipy para los GIF y
          Cloudflare para conectar las llamadas. El uso de esos servicios también se rige por los términos de cada uno, y
          no respondemos por su contenido ni por su disponibilidad.
        </p>
      ),
    },
    {
      id: "limites",
      title: "Límites de uso",
      body: (
        <p>
          Para mantener el servicio estable y justo, hay límites, como 15 MB por archivo, 1 GB de archivos por cuenta y
          un número máximo de acciones por minuto. Estos límites pueden cambiar a medida que Noxxie evolucione.
        </p>
      ),
    },
    {
      id: "software",
      title: "Software y actualizaciones",
      body: (
        <ul>
          <li>La aplicación para ordenador descarga e instala actualizaciones automáticamente para corregir fallos y traer novedades.</li>
          <li>
            El código de Noxxie está disponible en{" "}
            <a href="https://github.com/gabrielmelogm/noxxie" target="_blank" rel="noopener noreferrer">GitHub</a>,
            sujeto a la licencia publicada allí.
          </li>
          <li>El nombre y la marca Noxxie no pueden usarse de forma que confunda a las personas sobre el origen de un producto.</li>
        </ul>
      ),
    },
    {
      id: "responsabilidade",
      title: "Exención y limitación de responsabilidad",
      body: (
        <>
          <p>
            En la medida permitida por la ley, Noxxie se ofrece sin garantías de funcionamiento ininterrumpido, libre de
            errores o adecuado para un fin específico, y el equipo de Noxxie no responde por daños indirectos, pérdida de
            datos o de beneficios, ni por el contenido publicado por los usuarios.
          </p>
          <p>
            Nada en estos términos limita los derechos que tienes según el Código de Defensa del Consumidor de Brasil
            (Código de Defesa do Consumidor) y la LGPD.
          </p>
        </>
      ),
    },
    {
      id: "encerramento",
      title: "Terminación",
      body: (
        <p>
          Puedes dejar de usar Noxxie en cualquier momento y eliminar tu cuenta en Configuración → General (o pedirlo por
          correo a <ContactLink />), como explica la{" "}
          <Link href={`${localePath("es", "/privacy")}#direitos`}>Política de Privacidad</Link>. También podemos cerrar
          cuentas que infrinjan estos términos o dar por terminado el servicio, avisando con antelación siempre que sea
          posible.
        </p>
      ),
    },
    {
      id: "alteracoes",
      title: "Cambios en estos términos",
      body: (
        <p>
          Podemos actualizar estos términos. Los cambios relevantes se anunciarán en las Novedades de la aplicación o en
          este sitio. Seguir usando Noxxie después de eso significa aceptar la nueva versión.
        </p>
      ),
    },
    {
      id: "lei",
      title: "Ley aplicable",
      body: (
        <p>
          Estos términos se rigen por las leyes de Brasil. Se elige el fuero del domicilio del usuario para resolver
          cualquier cuestión relacionada con ellos.
        </p>
      ),
    },
    {
      id: "contato",
      title: "Contacto",
      body: <p>Dudas sobre estos términos: <ContactLink />.</p>,
    },
  ],
};

export const TERMS: Record<Locale, LegalDocument> = { en, "pt-BR": ptBR, es };
