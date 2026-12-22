import type { Translation } from "@/i18n";
import type pt from "../pt-BR/blocks";

export default {
  block: "Block",
  unblock: "Unblock",
  unblockName: "Unblock {name}",
  blockTitle: "Block {name}?",
  blockLede: "You will no longer be friends, and neither of you can send direct messages, friend requests or calls to the other. Their messages are hidden in channels. They won't be told.",
  conversationBlocked: "You blocked {name}. Unblock them to chat.",
  listTitle: "Blocked people",
  empty: "You haven't blocked anyone.",
  since: "Since {date}",
  hiddenMessage: "Message from someone you blocked.",
  show: "Show",
} satisfies Translation<typeof pt>;
