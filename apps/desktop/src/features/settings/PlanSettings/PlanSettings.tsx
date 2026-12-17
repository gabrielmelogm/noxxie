import { useState } from "react";
import type { PlanLimits, User } from "@noxxie/shared";
import { fileSize } from "@/features/chat/MessageContent";
import { formatDate, useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { isPro } from "@/lib/plans";
import { plans } from "@/locales/plans";
import { ProTag, Switch } from "@/shared/ui";
import styles from "./PlanSettings.module.css";

/** What a plan includes, one line each. */
export function PlanLimitsList({ limits }: { limits: PlanLimits }) {
  const t = useT(plans);
  return <dl className={styles.limits}>
    <div><dt>{t("limitScreen")}</dt><dd>{t("limitScreenValue", { height: limits.screenMaxHeight, fps: limits.screenMaxFps })}</dd></div>
    <div><dt>{t("limitStorage")}</dt><dd>{fileSize(limits.storageBytes)}</dd></div>
    <div><dt>{t("limitRoom")}</dt><dd>{limits.roomCapacity}</dd></div>
    <div><dt>{t("limitScreens")}</dt><dd>{limits.roomScreens}</dd></div>
  </dl>;
}

/**
 * The user's plan on the profile page: for Pro, until when it lasts and whether
 * the badge shows; for Free, what the plan includes. Older servers tell no plan.
 */
export function PlanSettings({ user, onUserChange }: { user: User; onUserChange: (user: User) => void }) {
  const t = useT(plans);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  // Shown at once; back to the saved value if the API refuses.
  const [badge, setBadge] = useState<boolean | null>(null);
  if (!user.plan) return null;
  const pro = isPro(user);
  const showBadge = badge ?? user.showProBadge !== false;

  async function changeBadge(showProBadge: boolean) {
    setBadge(showProBadge); setSaving(true); setError("");
    try { onUserChange(await api.updateProfile({ showProBadge })); }
    catch (cause) { setError(message(cause)); }
    finally { setBadge(null); setSaving(false); }
  }

  return <section aria-labelledby="plan-title">
    <div className={styles.heading}>
      <h2 id="plan-title" className="settings-section-title">{t("planTitle")}</h2>
      {pro ? <ProTag /> : <span className="status-chip brand">{t("planFree")}</span>}
    </div>
    {pro && <>
      <p className="field-help">{t("proActive")} {user.proUntil ? t("proUntil", { date: formatDate(user.proUntil) }) : t("proNoEnd")}</p>
      <div className="switch-list">
        <Switch id="show-pro-badge" checked={showBadge} disabled={saving} onChange={value => void changeBadge(value)}
          label={t("showBadge")} description={t("showBadgeHelp")} />
      </div>
      {error && <p className="inline-error" role="alert">{error}</p>}
    </>}
    {user.limits && <>
      <p className="field-help">{t(pro ? "proLede" : "freeLede")}</p>
      <PlanLimitsList limits={user.limits} />
    </>}
  </section>;
}
