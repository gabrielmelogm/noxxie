import { useId, useRef, useState, type KeyboardEvent } from "react";
import { useT } from "@/i18n";
import type { Realtime } from "@/lib/realtime";
import { AdminReports } from "@/features/reports";
import { admin } from "@/locales/admin";
import { Badge } from "@/shared/ui";
import { Overview } from "./Overview";
import { PlansEditor, PricingEditor } from "./PlansEditor";
import { ProUsers } from "./ProUsers";
import { useAdminOverview } from "./useAdminOverview";
import styles from "./AdminSettings.module.css";

const TABS = [
  { id: "overview", label: "tabOverview" },
  { id: "reports", label: "tabReports" },
  { id: "users", label: "tabUsers" },
  { id: "plans", label: "tabPlans" },
] as const;
type AdminTab = typeof TABS[number]["id"];

/** The administration page: the app's numbers, reports, who has Pro, and the plans (remote configuration). */
export function AdminSettings({ realtime }: { realtime?: Realtime }) {
  const t = useT(admin);
  const id = useId();
  const [tab, setTab] = useState<AdminTab>("overview");
  /** The plans stay mounted once opened, so changing tabs keeps what was typed. */
  const [plansOpened, setPlansOpened] = useState(false);
  const buttons = useRef(new Map<AdminTab, HTMLButtonElement>());
  const { overview, error, refresh } = useAdminOverview(tab === "overview");
  const open = overview?.reports.open ?? 0;

  function select(next: AdminTab) {
    setTab(next);
    if (next === "plans") setPlansOpened(true);
  }

  function onKeyDown(event: KeyboardEvent) {
    const index = TABS.findIndex(item => item.id === tab);
    const next = event.key === "ArrowRight" ? (index + 1) % TABS.length
      : event.key === "ArrowLeft" ? (index - 1 + TABS.length) % TABS.length
      : event.key === "Home" ? 0 : event.key === "End" ? TABS.length - 1 : -1;
    if (next < 0) return;
    event.preventDefault();
    select(TABS[next].id);
    buttons.current.get(TABS[next].id)?.focus();
  }

  const panel = (name: AdminTab) => ({ id: `${id}-${name}-panel`, role: "tabpanel", "aria-labelledby": `${id}-${name}`, className: styles.panel });
  return <div className={styles.admin}>
    <div className={styles.tabs} role="tablist" aria-label={t("sections")} onKeyDown={onKeyDown}>
      {TABS.map(item => <button key={item.id} ref={element => { if (element) buttons.current.set(item.id, element); else buttons.current.delete(item.id); }}
        type="button" role="tab" id={`${id}-${item.id}`} aria-selected={tab === item.id} aria-controls={tab === item.id ? `${id}-${item.id}-panel` : undefined}
        tabIndex={tab === item.id ? 0 : -1} className={tab === item.id ? "active" : ""} onClick={() => select(item.id)}>
        {t(item.label)}{item.id === "reports" && <Badge count={open} label={t("openReports", { count: open })} />}
      </button>)}
    </div>
    {tab === "overview" && <div {...panel("overview")}><Overview overview={overview} error={error} onRetry={() => void refresh()} onReports={() => {
      select("reports");
      // The button that had the focus is gone.
      buttons.current.get("reports")?.focus();
    }} /></div>}
    {tab === "reports" && <div {...panel("reports")}><AdminReports counts={overview?.reports} onChange={() => void refresh()} /></div>}
    {tab === "users" && <div {...panel("users")}><ProUsers totals={overview?.users} onChange={() => void refresh()} /></div>}
    {(tab === "plans" || plansOpened) && <div {...panel("plans")} hidden={tab !== "plans"}>
      <PlansEditor realtime={realtime} />
      <PricingEditor realtime={realtime} />
    </div>}
  </div>;
}
