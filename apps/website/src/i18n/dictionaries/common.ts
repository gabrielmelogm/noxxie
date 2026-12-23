import type { Locale } from "@/i18n/config";

// Texts shared by every page: the header, the footer and the site's
// metadata. English is the reference: the other languages must have the
// same keys.

const en = {
  meta: {
    title: "Noxxie — Your place for friends and communities",
    description: "Create servers, talk with your friends by voice and share your screen. Download Noxxie for Windows, Linux and macOS.",
    ogDescription: "Create servers, talk with your friends by voice and share your screen.",
  },
  header: {
    beta: "Beta",
    features: "Features",
    pro: "Pro",
    download: "Download",
    openApp: "Open Noxxie",
    language: "Language",
  },
  footer: {
    links: "Footer links",
    privacy: "Privacy",
    terms: "Terms",
    deleteAccount: "Delete account",
  },
};

export type CommonDictionary = typeof en;

const ptBR: CommonDictionary = {
  meta: {
    title: "Noxxie — Seu espaço para amigos e comunidades",
    description: "Crie servidores, converse por voz com seus amigos e compartilhe a tela. Baixe o Noxxie para Windows, Linux e macOS.",
    ogDescription: "Crie servidores, converse por voz com seus amigos e compartilhe a tela.",
  },
  header: {
    beta: "Beta",
    features: "Recursos",
    pro: "Pro",
    download: "Download",
    openApp: "Abrir Noxxie",
    language: "Idioma",
  },
  footer: {
    links: "Links do rodapé",
    privacy: "Privacidade",
    terms: "Termos",
    deleteAccount: "Excluir conta",
  },
};

const es: CommonDictionary = {
  meta: {
    title: "Noxxie — Tu espacio para amigos y comunidades",
    description: "Crea servidores, habla por voz con tus amigos y comparte tu pantalla. Descarga Noxxie para Windows, Linux y macOS.",
    ogDescription: "Crea servidores, habla por voz con tus amigos y comparte tu pantalla.",
  },
  header: {
    beta: "Beta",
    features: "Funciones",
    pro: "Pro",
    download: "Descargar",
    openApp: "Abrir Noxxie",
    language: "Idioma",
  },
  footer: {
    links: "Enlaces del pie de página",
    privacy: "Privacidad",
    terms: "Términos",
    deleteAccount: "Eliminar cuenta",
  },
};

export const COMMON: Record<Locale, CommonDictionary> = { en, "pt-BR": ptBR, es };
