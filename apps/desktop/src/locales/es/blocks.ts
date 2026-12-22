import type { Translation } from "@/i18n";
import type pt from "../pt-BR/blocks";

export default {
  block: "Bloquear",
  unblock: "Desbloquear",
  unblockName: "Desbloquear a {name}",
  blockTitle: "¿Bloquear a {name}?",
  blockLede: "Dejarán de ser amigos y no podrán enviarse mensajes directos, solicitudes de amistad ni llamadas. Sus mensajes quedan ocultos en los canales. No se le avisa.",
  conversationBlocked: "Bloqueaste a {name}. Desbloquea para conversar.",
  listTitle: "Personas bloqueadas",
  empty: "No has bloqueado a nadie.",
  since: "Desde el {date}",
  hiddenMessage: "Mensaje de alguien que bloqueaste.",
  show: "Mostrar",
} satisfies Translation<typeof pt>;
