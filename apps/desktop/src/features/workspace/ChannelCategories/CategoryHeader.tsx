import type { MouseEvent as ReactMouseEvent } from "react";
import { ChevronDown, Ellipsis, Lock, Plus } from "lucide-react";
import type { ChannelCategory } from "@noxxie/shared";
import { useT } from "@/i18n";
import { categories } from "@/locales/categories";
import styles from "./ChannelCategories.module.css";

/** A category's title in the channel list: closes and opens it, with its actions for who manages channels. */
export function CategoryHeader({ category, count, unread, onToggle, onCreate, onMenu }: {
  category: ChannelCategory;
  /** Channels in it. */
  count: number;
  /** Something unread inside, shown while closed. */
  unread: boolean;
  onToggle: () => void;
  onCreate?: () => void;
  onMenu?: (event: ReactMouseEvent) => void;
}) {
  const t = useT(categories);
  const { name, collapsed } = category;
  const meta = collapsed ? t("channelCount", { count }) : category.private && category.people ? t("privateMeta", { count: category.people }) : "";
  return <>
    <button type="button" className={styles.title} aria-expanded={!collapsed} aria-label={collapsed ? t("expand", { name }) : t("collapse", { name })} onClick={onToggle} onContextMenu={onMenu}>
      <ChevronDown size={14} className={collapsed ? styles.closed : ""} aria-hidden="true" />
      <span className={styles.name} title={name}>{name}</span>
      {category.private && <Lock size={12} aria-label={t("privateCategory")} />}
      {meta && <span className={styles.meta}>{meta}</span>}
      {collapsed && unread && <span className={styles.unread} role="img" aria-label={t("newMessages")} />}
    </button>
    {(onCreate || onMenu) && <span className={styles.tools}>
      {onCreate && <button type="button" className="icon-button small" aria-label={t("createIn", { name })} title={t("createHere")} onClick={onCreate}><Plus size={16} /></button>}
      {onMenu && <button type="button" className="icon-button small" aria-haspopup="menu" aria-label={t("options", { name })} title={t("options", { name })} onClick={onMenu}><Ellipsis size={16} /></button>}
    </span>}
  </>;
}
