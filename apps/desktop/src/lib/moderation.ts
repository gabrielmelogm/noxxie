import type { Moderated } from "@noxxie/shared";
import { chat } from "@/locales/chat";

/** What shows in place of something an administrator removed for breaking the rules. */
export function moderatedText(moderated: Moderated) {
  return chat.t(moderated === "media" ? "moderatedMedia" : "moderatedMessage");
}
