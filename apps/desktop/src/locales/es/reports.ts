import type { Translation } from "@/i18n";
import type pt from "../pt-BR/reports";

export default {
  report: "Denunciar",
  reportMessage: "Denunciar mensaje",
  reportUser: "Denunciar persona",
  messageTitle: "Denunciar mensaje de {name}",
  userTitle: "Denunciar a {name}",
  lede: "El equipo de Noxxie lo revisará. La persona no sabrá que la denunciaste.",
  reason: "Motivo",
  chooseReason: "Elige un motivo",
  spam: "Spam o estafa",
  harassment: "Acoso o bullying",
  hate: "Discurso de odio",
  sexual: "Contenido sexual no deseado",
  minors: "Abuso o explotación de menores",
  violence: "Violencia o amenazas",
  impersonation: "Suplantación de identidad",
  other: "Otro motivo",
  details: "Detalles (opcional)",
  detailsPlaceholder: "Cuéntanos qué pasó",
  sendReport: "Enviar denuncia",
  sending: "Enviando…",
  sent: "Denuncia enviada. Gracias por avisar.",
  deletedUser: "Usuario eliminado",
  noContent: "Sin texto",
} satisfies Translation<typeof pt>;
