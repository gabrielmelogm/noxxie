import type { Locale } from "@/i18n/config";

// Texts shared by the privacy policy and the terms of service (the layout in
// `LegalPage`). English is the reference: the other languages must have the
// same keys.

const en = {
  eyebrow: "Legal",
  updated: "Last updated:",
  onThisPage: "On this page",
};

export type LegalDictionary = typeof en;

const ptBR: LegalDictionary = {
  eyebrow: "Legal",
  updated: "Última atualização:",
  onThisPage: "Nesta página",
};

const es: LegalDictionary = {
  eyebrow: "Legal",
  updated: "Última actualización:",
  onThisPage: "En esta página",
};

export const LEGAL: Record<Locale, LegalDictionary> = { en, "pt-BR": ptBR, es };
