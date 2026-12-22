import type { Translation } from "@/i18n";
import type pt from "../pt-BR/terms";

export default {
  termsName: "Términos de Servicio",
  privacyName: "Política de Privacidad",
  notice: "Al entrar, aceptas los {terms} y la {privacy}.",
  seeAlso: "Lee los {terms} y la {privacy}.",
  agree: "{terms} y {privacy}",
  agreeLabel: "He leído y acepto.",
  title: "Antes de continuar",
  lede: "Para usar Noxxie, acepta las reglas que valen para todos.",
  ruleRespect: "No se toleran el acoso, las amenazas ni el discurso de odio.",
  ruleContent: "El contenido ilegal o que explote a menores lleva a eliminar la cuenta.",
  ruleReport: "El equipo de Noxxie puede eliminar contenido y suspender cuentas que rompan las reglas.",
  age: "Tengo 13 años o más y, si soy menor de 18, tengo permiso de mis padres o tutores.",
  accept: "Aceptar y continuar",
  logout: "Cerrar sesión",
  legal: "Términos y privacidad",
} satisfies Translation<typeof pt>;
