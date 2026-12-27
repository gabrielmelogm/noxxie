import type { Moderated } from "@noxxie/shared";
import { ShieldAlert } from "lucide-react";
import { useT } from "@/i18n";
import { moderatedText } from "@/lib/moderation";
import { chat } from "@/locales/chat";
import styles from "./ModeratedNotice.module.css";

/** The notice left in place of a message an administrator removed. */
export function ModeratedNotice({ moderated }: { moderated: Moderated }) {
  // Renders again when the language changes.
  useT(chat);
  return <p className={styles.moderated}><ShieldAlert size={16} aria-hidden="true" /><em>{moderatedText(moderated)}</em></p>;
}
