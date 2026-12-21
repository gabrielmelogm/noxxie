import type { ReactNode } from "react";
import type { Locale } from "@/i18n/config";
import { Wordmark } from "@/components/Brand";

// Texts of the home page (app/[lang]/page.tsx), of the app picture in its
// hero (components/AppMockup.tsx) and of the share image
// (app/[lang]/opengraph-image.tsx). English is the reference: the other
// languages must have the same keys.

/** The highlighted words of a heading. */
function Accent({ children }: { children: ReactNode }) {
  return <span className="text-brand-text">{children}</span>;
}

type Item = { title: string; text: string };

export type FeatureId = "servers" | "voice" | "screen" | "discord" | "alerts" | "themes";
export type SpeedId = "games" | "light" | "messages";

const en = {
  og: {
    /** Under the wordmark in the share image. */
    tagline: "Your crew, your voice, your screen.",
    alt: "Noxxie — Your crew, your voice, your screen.",
  },
  hero: {
    beta: "Beta",
    badge: "Free for Windows, Linux and macOS (beta)",
    title: "Your crew,",
    titleAccent: "your voice, your screen.",
    text: "Create servers, hop into a voice room with your friends and share your screen in one click. All in a light app, made to stay open all day.",
  },
  features: {
    eyebrow: "Features",
    title: "Everything a conversation needs",
    text: "From a quick chat to a whole night of gaming, no hassle.",
    items: {
      servers: { title: "A server for every crew", text: "Create servers with text and voice channels and invite your friends with a link." },
      voice: { title: "Clear voice, no effort", text: "Low-latency audio that shows who's talking, right in the room." },
      screen: { title: "Share your screen", text: "Show a game, some code or a presentation to the whole room in seconds." },
      discord: { title: "Bring your Discord servers", text: "Import the structure of your servers and see what your friends are up to." },
      alerts: { title: "Know who just joined", text: "Alerts when someone joins the voice room, and subtle sounds during the call." },
      themes: { title: "Your way", text: "Light or dark theme, or import community themes in your own colors." },
    } satisfies Record<FeatureId, Item>,
  },
  statement: {
    label: "Highlight",
    /** Huge, faint words behind the statement. */
    backdrop: ["voice · screen · friends · voice · screen", "servers · rooms · themes"],
    title: <>Made to stay <Accent>always open</Accent>, without weighing down your PC.</> as ReactNode,
    text: "Sign in with your Google account and you're done: your servers and friends are one click away.",
  },
  speed: {
    eyebrow: "Light and fast",
    title: "Fast inside, light on your PC.",
    text: "Noxxie is built in Rust, a language used to make fast, efficient programs. In practice: the app opens quickly and doesn't slow your computer down, even with a call going.",
    stat: "~25 ms",
    statText: "to prepare each frame of your screen. Faster than the blink of an eye.",
    items: {
      games: { title: "Play without stutters", text: "The call uses little of your computer, so your game, video or work keeps running smoothly." },
      light: { title: "Made to stay open", text: "Many apps carry a whole hidden browser. Noxxie doesn't, so it takes up less space and less memory." },
      messages: { title: "Messages right away", text: "Our servers are built in Rust too, so your messages and alerts arrive without delay." },
    } satisfies Record<SpeedId, Item>,
  },
  download: {
    title: <>Download <Wordmark /></> as ReactNode,
    text: "Free and in beta. Pick your system and call your crew.",
  },
  /** The app picture in the hero: sample server, channels and call. */
  mockup: {
    server: "The Crew",
    channels: ["# general", "# memes"],
    voiceRoom: "🔊 Voice room",
    gameRoom: "🔊 Game night",
    screenLabel: "Gabriel · screen",
    joined: "Gabriel joined the room",
    joinedWhen: "Voice room · now",
    sharing: "Sharing screen",
  },
};

export type HomeDictionary = typeof en;

const ptBR: HomeDictionary = {
  og: {
    tagline: "Sua turma, sua voz, sua tela.",
    alt: "Noxxie — Sua turma, sua voz, sua tela.",
  },
  hero: {
    beta: "Beta",
    badge: "Grátis para Windows, Linux e macOS (beta)",
    title: "Sua turma,",
    titleAccent: "sua voz, sua tela.",
    text: "Crie servidores, entre numa sala de voz com seus amigos e compartilhe a tela em um clique. Tudo num app leve, feito para ficar aberto o dia todo.",
  },
  features: {
    eyebrow: "Recursos",
    title: "Tudo que a conversa precisa",
    text: "Do papo rápido à noite inteira de jogatina, sem complicação.",
    items: {
      servers: { title: "Servidores para cada turma", text: "Crie servidores com canais de texto e de voz e convide seus amigos com um link." },
      voice: { title: "Voz clara, sem esforço", text: "Áudio de baixa latência com indicação de quem está falando, direto na sala." },
      screen: { title: "Compartilhe a tela", text: "Mostre um jogo, um código ou uma apresentação para a sala inteira em segundos." },
      discord: { title: "Traga seus servidores do Discord", text: "Importe a estrutura dos seus servidores e veja a atividade dos seus amigos." },
      alerts: { title: "Saiba quem chegou", text: "Alertas quando alguém entra na sala de voz e sons discretos durante a chamada." },
      themes: { title: "Do seu jeito", text: "Tema claro, escuro ou importe temas da comunidade com as suas cores." },
    },
  },
  statement: {
    label: "Destaque",
    backdrop: ["voz · tela · amigos · voz · tela", "servidores · salas · temas"],
    title: <>Feito para ficar <Accent>sempre aberto</Accent>, sem pesar no seu PC.</>,
    text: "Entre com sua conta Google e pronto: seus servidores e amigos estão a um clique.",
  },
  speed: {
    eyebrow: "Leve e rápido",
    title: "Rápido por dentro, leve no seu PC.",
    text: "O Noxxie é feito em Rust, uma linguagem usada para criar programas rápidos e econômicos. Na prática: o app abre rápido e não deixa seu computador lento, mesmo com a chamada rolando.",
    stat: "~25 ms",
    statText: "para preparar cada imagem da sua tela. Mais rápido que um piscar de olhos.",
    items: {
      games: { title: "Jogue sem travar", text: "A chamada usa pouco do seu computador, então o jogo, o vídeo ou o trabalho continuam fluindo." },
      light: { title: "Feito para ficar aberto", text: "Muitos apps carregam um navegador inteiro escondido. O Noxxie não, então ocupa menos espaço e menos memória." },
      messages: { title: "Mensagens na hora", text: "Nossos servidores também são feitos em Rust, para suas mensagens e avisos chegarem sem demora." },
    },
  },
  download: {
    title: <>Baixe o <Wordmark /></>,
    text: "Grátis e em beta. Escolha seu sistema e chame a turma.",
  },
  mockup: {
    server: "Os Amigos",
    channels: ["# geral", "# memes"],
    voiceRoom: "🔊 Sala de voz",
    gameRoom: "🔊 Jogatina",
    screenLabel: "Gabriel · tela",
    joined: "Gabriel entrou na sala",
    joinedWhen: "Sala de voz · agora",
    sharing: "Compartilhando tela",
  },
};

const es: HomeDictionary = {
  og: {
    tagline: "Tu gente, tu voz, tu pantalla.",
    alt: "Noxxie — Tu gente, tu voz, tu pantalla.",
  },
  hero: {
    beta: "Beta",
    badge: "Gratis para Windows, Linux y macOS (beta)",
    title: "Tu gente,",
    titleAccent: "tu voz, tu pantalla.",
    text: "Crea servidores, entra a una sala de voz con tus amigos y comparte tu pantalla con un clic. Todo en una app ligera, hecha para quedarse abierta todo el día.",
  },
  features: {
    eyebrow: "Funciones",
    title: "Todo lo que la charla necesita",
    text: "De una charla rápida a una noche entera de juego, sin complicaciones.",
    items: {
      servers: { title: "Un servidor para cada grupo", text: "Crea servidores con canales de texto y de voz e invita a tus amigos con un enlace." },
      voice: { title: "Voz clara, sin esfuerzo", text: "Audio de baja latencia que muestra quién está hablando, directo en la sala." },
      screen: { title: "Comparte tu pantalla", text: "Muestra un juego, código o una presentación a toda la sala en segundos." },
      discord: { title: "Trae tus servidores de Discord", text: "Importa la estructura de tus servidores y mira la actividad de tus amigos." },
      alerts: { title: "Entérate de quién llegó", text: "Avisos cuando alguien entra a la sala de voz y sonidos discretos durante la llamada." },
      themes: { title: "A tu manera", text: "Tema claro, oscuro o importa temas de la comunidad con tus colores." },
    },
  },
  statement: {
    label: "Destacado",
    backdrop: ["voz · pantalla · amigos · voz · pantalla", "servidores · salas · temas"],
    title: <>Hecho para estar <Accent>siempre abierto</Accent>, sin cargar tu PC.</>,
    text: "Entra con tu cuenta de Google y listo: tus servidores y amigos están a un clic.",
  },
  speed: {
    eyebrow: "Ligero y rápido",
    title: "Rápido por dentro, ligero en tu PC.",
    text: "Noxxie está hecho en Rust, un lenguaje que se usa para crear programas rápidos y eficientes. En la práctica: la app abre rápido y no vuelve lenta tu computadora, incluso en plena llamada.",
    stat: "~25 ms",
    statText: "para preparar cada imagen de tu pantalla. Más rápido que un parpadeo.",
    items: {
      games: { title: "Juega sin tirones", text: "La llamada usa poco de tu computadora, así que el juego, el video o el trabajo siguen fluyendo." },
      light: { title: "Hecho para quedarse abierto", text: "Muchas apps cargan un navegador entero escondido. Noxxie no, así que ocupa menos espacio y menos memoria." },
      messages: { title: "Mensajes al instante", text: "Nuestros servidores también están hechos en Rust, para que tus mensajes y avisos lleguen sin demora." },
    },
  },
  download: {
    title: <>Descarga <Wordmark /></>,
    text: "Gratis y en beta. Elige tu sistema y llama a tu gente.",
  },
  mockup: {
    server: "Los Amigos",
    channels: ["# general", "# memes"],
    voiceRoom: "🔊 Sala de voz",
    gameRoom: "🔊 Partida",
    screenLabel: "Gabriel · pantalla",
    joined: "Gabriel entró a la sala",
    joinedWhen: "Sala de voz · ahora",
    sharing: "Compartiendo pantalla",
  },
};

export const HOME: Record<Locale, HomeDictionary> = { en, "pt-BR": ptBR, es };
