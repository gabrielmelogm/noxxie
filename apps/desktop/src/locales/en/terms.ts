import type { Translation } from "@/i18n";
import type pt from "../pt-BR/terms";

export default {
  termsName: "Terms of Service",
  privacyName: "Privacy Policy",
  notice: "By signing in, you agree to the {terms} and the {privacy}.",
  seeAlso: "Read the {terms} and the {privacy}.",
  agree: "{terms} and {privacy}",
  agreeLabel: "I have read and agree.",
  title: "Before you continue",
  lede: "To use Noxxie, accept the rules that apply to everyone.",
  ruleRespect: "Harassment, threats and hate speech are not tolerated.",
  ruleContent: "Illegal content, or content that exploits minors, gets the account removed.",
  ruleReport: "The Noxxie team may remove content and suspend accounts that break the rules.",
  age: "I am 13 or older and, if under 18, I have permission from my parents or guardians.",
  accept: "Accept and continue",
  logout: "Sign out",
  legal: "Terms and privacy",
} satisfies Translation<typeof pt>;
