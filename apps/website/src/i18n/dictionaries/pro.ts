import type { Locale } from "@/i18n/config";

// Texts of the /pro page. The limits, sizes and price come from the API's
// plan configuration and are already formatted for the language when they
// reach these functions. English is the reference: the other languages must
// have the same keys.

const en = {
  meta: {
    title: "noxxie Pro — plans and pricing",
    description: "Share your screen in 1080p at 60 fps, keep more files in the cloud and fit more people in your servers' rooms.",
  },
  /** Billing period after the price: "R$5.00 every 30 days". */
  period: (days: number) => (days === 1 ? "per day" : `every ${days} days`),
  hero: {
    title: "Your screen in high quality, your rooms bigger",
    text: (height: number, fps: number, storage: string, people: number) =>
      `Share in ${height}p at ${fps} fps, keep up to ${storage} in the cloud and fit up to ${people} people per room in your servers.`,
  },
  offer: {
    beta: "Beta version",
    free: "Free",
    betaText: "noxxie Pro is free for as long as the app is in beta.",
    betaCta: "Download and try it for free",
    betaHow: (price: string, period: string) =>
      `In the app, open Settings → noxxie Pro and tap “Try it for free”. After the beta, ${price} ${period}.`,
    cta: "Download noxxie",
    checkout: (days: number) =>
      `Subscribe in the app, under Settings → noxxie Pro. It renews ${days} days after you subscribe; cancel anytime.`,
    soon: "Subscriptions are coming soon, right in the app.",
  },
  compare: {
    title: "What changes",
    feature: "Feature",
    free: "Free",
    pro: "Pro",
    resolution: "Shared screen resolution",
    fps: "Frames per second when sharing",
    storage: "Cloud storage",
    people: "People per room in servers you created",
    screens: "Screens shared at the same time per room",
    badge: "Pro badge on your profile",
    upTo: (n: number) => `Up to ${n}`,
    none: "—",
    badgePro: "Yes, if you want",
    note: (height: number, fps: number) => `Without Pro, every shared screen is limited to ${height}p and locked at ${fps} fps.`,
  },
  practice: {
    title: "In practice",
    screenTitle: "Your screen, sharp",
    screenText: (height: number, fps: number) =>
      `Games, code or slides in ${height}p at ${fps} fps, without blurring the small text.`,
    storageTitle: "Room to spare",
    storageText: (storage: string) => `${storage} in the cloud for the files, images and videos you send in your chats.`,
    roomsTitle: "Rooms for the whole crew",
    roomsText: (people: number, screens: number) =>
      `In the servers you created, rooms hold up to ${people} people and ${screens} screens at the same time.`,
  },
  faq: {
    title: "Frequently asked questions",
    whyFreeQ: "Why is Pro free?",
    whyFreeA: "noxxie is in beta. While it lasts, anyone can turn on Pro without paying anything and with no end date.",
    whoQ: "Who needs Pro for the room to be bigger?",
    whoA: "Whoever created the server. Rooms follow the server owner's plan, so everyone who joins benefits, even without Pro.",
    qualityQ: "What about screen quality?",
    qualityA: (height: number, fps: number) =>
      `It follows the plan of whoever is sharing. Without Pro, the screen goes up to ${height}p and is locked at ${fps} fps.`,
    filesQ: "What happens to my files if I leave Pro?",
    filesA: (storage: string) =>
      `They stay there. If they go over ${storage}, you just can't upload new ones until you delete some in the gallery.`,
  },
};

export type ProDictionary = typeof en;

const ptBR: ProDictionary = {
  meta: {
    title: "noxxie Pro — planos e preços",
    description: "Compartilhe a tela em 1080p a 60 fps, guarde mais arquivos na nuvem e receba mais gente nas salas dos seus servidores.",
  },
  period: days => (days === 1 ? "por dia" : `a cada ${days} dias`),
  hero: {
    title: "Sua tela em alta, suas salas maiores",
    text: (height, fps, storage, people) =>
      `Compartilhe em ${height}p a ${fps} fps, guarde até ${storage} na nuvem e receba até ${people} pessoas por sala nos seus servidores.`,
  },
  offer: {
    beta: "Versão beta",
    free: "Grátis",
    betaText: "O noxxie Pro fica grátis enquanto durar a versão beta do app.",
    betaCta: "Baixar e experimentar grátis",
    betaHow: (price, period) =>
      `No app, abra Configurações → noxxie Pro e toque em “Experimente grátis”. Depois do beta, ${price} ${period}.`,
    cta: "Baixar o noxxie",
    checkout: days =>
      `Assine no app, em Configurações → noxxie Pro. Renova ${days} dias após a contratação; cancele quando quiser.`,
    soon: "A assinatura chega em breve, direto no app.",
  },
  compare: {
    title: "O que muda",
    feature: "Recurso",
    free: "Grátis",
    pro: "Pro",
    resolution: "Resolução da tela compartilhada",
    fps: "Quadros por segundo ao compartilhar",
    storage: "Armazenamento na nuvem",
    people: "Pessoas por sala nos servidores que você criou",
    screens: "Telas compartilhadas ao mesmo tempo por sala",
    badge: "Selo Pro no perfil",
    upTo: n => `Até ${n}`,
    none: "—",
    badgePro: "Sim, se quiser",
    note: (height, fps) => `Sem o Pro, toda tela compartilhada fica em até ${height}p e fixa em ${fps} fps.`,
  },
  practice: {
    title: "Na prática",
    screenTitle: "Sua tela nítida",
    screenText: (height, fps) => `Jogo, código ou apresentação em ${height}p a ${fps} fps, sem borrar o texto miúdo.`,
    storageTitle: "Espaço de sobra",
    storageText: storage => `${storage} na nuvem para os arquivos, imagens e vídeos que você manda nas conversas.`,
    roomsTitle: "Salas para a turma toda",
    roomsText: (people, screens) =>
      `Nos servidores que você criou, as salas recebem até ${people} pessoas e ${screens} telas ao mesmo tempo.`,
  },
  faq: {
    title: "Perguntas frequentes",
    whyFreeQ: "Por que o Pro está grátis?",
    whyFreeA: "O noxxie está em versão beta. Enquanto ela durar, qualquer pessoa ativa o Pro sem pagar nada e sem data para acabar.",
    whoQ: "Quem precisa ter o Pro para a sala ficar maior?",
    whoA: "Quem criou o servidor. As salas seguem o plano do dono do servidor, então todo mundo que entra aproveita, mesmo sem o Pro.",
    qualityQ: "E a qualidade da tela?",
    qualityA: (height, fps) =>
      `Ela segue o plano de quem compartilha. Sem o Pro, a tela fica em até ${height}p e fixa em ${fps} fps.`,
    filesQ: "O que acontece com meus arquivos se eu sair do Pro?",
    filesA: storage =>
      `Eles continuam lá. Se passarem de ${storage}, você só não envia novos até apagar alguns na galeria.`,
  },
};

const es: ProDictionary = {
  meta: {
    title: "noxxie Pro — planes y precios",
    description: "Comparte tu pantalla en 1080p a 60 fps, guarda más archivos en la nube y recibe a más gente en las salas de tus servidores.",
  },
  period: days => (days === 1 ? "al día" : `cada ${days} días`),
  hero: {
    title: "Tu pantalla en alta calidad, tus salas más grandes",
    text: (height, fps, storage, people) =>
      `Comparte en ${height}p a ${fps} fps, guarda hasta ${storage} en la nube y recibe hasta ${people} personas por sala en tus servidores.`,
  },
  offer: {
    beta: "Versión beta",
    free: "Gratis",
    betaText: "noxxie Pro es gratis mientras dure la versión beta de la aplicación.",
    betaCta: "Descargar y probar gratis",
    betaHow: (price, period) =>
      `En la aplicación, abre Configuración → noxxie Pro y toca “Pruébalo gratis”. Después de la beta, ${price} ${period}.`,
    cta: "Descargar noxxie",
    checkout: days =>
      `Suscríbete en la aplicación, en Configuración → noxxie Pro. Se renueva ${days} días después de contratarlo; cancela cuando quieras.`,
    soon: "La suscripción llegará pronto, directamente en la aplicación.",
  },
  compare: {
    title: "Qué cambia",
    feature: "Función",
    free: "Gratis",
    pro: "Pro",
    resolution: "Resolución de la pantalla compartida",
    fps: "Fotogramas por segundo al compartir",
    storage: "Almacenamiento en la nube",
    people: "Personas por sala en los servidores que creaste",
    screens: "Pantallas compartidas a la vez por sala",
    badge: "Insignia Pro en el perfil",
    upTo: n => `Hasta ${n}`,
    none: "—",
    badgePro: "Sí, si quieres",
    note: (height, fps) => `Sin Pro, toda pantalla compartida llega hasta ${height}p y queda fija en ${fps} fps.`,
  },
  practice: {
    title: "En la práctica",
    screenTitle: "Tu pantalla nítida",
    screenText: (height, fps) => `Juegos, código o presentaciones en ${height}p a ${fps} fps, sin que se emborrone la letra pequeña.`,
    storageTitle: "Espacio de sobra",
    storageText: storage => `${storage} en la nube para los archivos, imágenes y vídeos que envías en tus conversaciones.`,
    roomsTitle: "Salas para todo el grupo",
    roomsText: (people, screens) =>
      `En los servidores que creaste, las salas reciben hasta ${people} personas y ${screens} pantallas a la vez.`,
  },
  faq: {
    title: "Preguntas frecuentes",
    whyFreeQ: "¿Por qué Pro es gratis?",
    whyFreeA: "noxxie está en versión beta. Mientras dure, cualquier persona activa Pro sin pagar nada y sin fecha de fin.",
    whoQ: "¿Quién necesita tener Pro para que la sala sea más grande?",
    whoA: "Quien creó el servidor. Las salas siguen el plan del dueño del servidor, así que todos los que entran lo aprovechan, aunque no tengan Pro.",
    qualityQ: "¿Y la calidad de la pantalla?",
    qualityA: (height, fps) =>
      `Depende del plan de quien comparte. Sin Pro, la pantalla llega hasta ${height}p y queda fija en ${fps} fps.`,
    filesQ: "¿Qué pasa con mis archivos si dejo Pro?",
    filesA: storage =>
      `Siguen ahí. Si superan los ${storage}, solo no podrás enviar más hasta que borres algunos en la galería.`,
  },
};

export const PRO: Record<Locale, ProDictionary> = { en, "pt-BR": ptBR, es };
