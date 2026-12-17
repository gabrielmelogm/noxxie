import { useEffect, useState } from "react";
import type { FileGallery, ProBadgePlace, ProfileUpdate, User } from "@noxxie/shared";
import { fileSize } from "@/features/chat/MessageContent";
import { ProfileBanner } from "@/features/profile/ProfileCard";
import { useRemoteConfig } from "@/hooks/useRemoteConfig";
import { formatDate, formatTime, useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { BADGE_PLACES, formatPrice, showsProBadge, toggleBadgePlace } from "@/lib/plans";
import type { Realtime } from "@/lib/realtime";
import { plans as planMessages } from "@/locales/plans";
import { Avatar, ProTag, SoonTag, Switch } from "@/shared/ui";
import styles from "./ProBadgeSettings.module.css";

const PLACE_LABELS = { profile: "placeProfile", messages: "placeMessages", members: "placeMembers" } as const satisfies Record<ProBadgePlace, string>;
/** Where the badge shows when the server does not tell (older servers). */
const DEFAULT_PLACES: ProBadgePlace[] = ["profile"];

/** The "Pro badge" page, for Pro members: whether and where others see the badge, and the subscription. */
export function ProBadgeSettings({ user, onUserChange, realtime, onPlan }: {
  user: User;
  onUserChange: (user: User) => void;
  realtime?: Realtime;
  /** Opens the "noxxie Pro" page. */
  onPlan: () => void;
}) {
  const t = useT(planMessages);
  // Shown at once; back to the saved value if the API refuses.
  const [pending, setPending] = useState<Pick<ProfileUpdate, "showProBadge" | "proBadgeIn"> | null>(null);
  const [error, setError] = useState("");
  const showBadge = pending?.showProBadge ?? user.showProBadge !== false;
  const places = pending?.proBadgeIn ?? user.proBadgeIn ?? DEFAULT_PLACES;

  async function save(changes: Pick<ProfileUpdate, "showProBadge" | "proBadgeIn">) {
    setPending(changes); setError("");
    try { onUserChange(await api.updateProfile(changes)); }
    catch (cause) { setError(message(cause)); }
    finally { setPending(null); }
  }

  // The account as others see it, with the choices on screen.
  const preview: User = { ...user, showProBadge: showBadge, proBadgeIn: places };
  return <div className={styles.layout}>
    <div className={styles.controls}>
      <section aria-labelledby="badge-title">
        <h2 id="badge-title" className="settings-section-title">{t("badgeSection")}</h2>
        <div className="switch-list">
          <Switch id="show-pro-badge" checked={showBadge} disabled={!!pending} onChange={value => void save({ showProBadge: value })}
            label={t("showBadge")} description={t("showBadgeHelp")} />
        </div>
        <h3 className="eyebrow">{t("whereTitle")}</h3>
        <div className="switch-list" role="group" aria-label={t("whereTitle")}>
          {BADGE_PLACES.map(place => <Switch key={place} id={`pro-badge-${place}`} checked={places.includes(place)}
            disabled={!showBadge || !!pending} label={t(PLACE_LABELS[place])}
            onChange={on => void save({ proBadgeIn: toggleBadgePlace(places, place, on) })} />)}
        </div>
        {error && <p className="inline-error" role="alert">{error}</p>}
      </section>
      <Subscription user={user} realtime={realtime} onPlan={onPlan} />
    </div>
    <aside className={styles.previewColumn} aria-labelledby="badge-preview-title">
      <h2 id="badge-preview-title" className="eyebrow">{t("previewTitle")}</h2>
      <Preview user={preview} />
    </aside>
  </div>;
}

function Subscription({ user, realtime, onPlan }: { user: User; realtime?: Realtime; onPlan: () => void }) {
  const t = useT(planMessages);
  const { config } = useRemoteConfig(realtime);
  const [gallery, setGallery] = useState<FileGallery | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    api.files(controller.signal).then(result => { if (!controller.signal.aborted) setGallery(result); }).catch(() => {});
    return () => controller.abort();
  }, []);

  const pricing = config?.pricing;
  const percent = gallery ? Math.min(100, (gallery.used / Math.max(1, gallery.quota)) * 100) : 0;
  // Free while the app is in beta: no price and nothing to manage.
  const beta = user.proSource === "beta";
  const renews = user.proUntil
    ? t("renewsOn", { date: formatDate(user.proUntil), count: pricing?.periodDays ?? 30 })
    : t("proNoEnd");
  const dates = beta
    ? user.proSince ? t("betaActivatedOn", { date: formatDate(user.proSince) }) : t("betaFreeWhile")
    : user.proSince ? `${t("subscribedOn", { date: formatDate(user.proSince) })} · ${renews}` : renews;
  return <section className={styles.subscription} aria-labelledby="subscription-title">
    <h2 id="subscription-title" className="settings-section-title">{t("subscriptionTitle")}</h2>
    <dl className={styles.rows}>
      {beta ? <div><dt>{t("subscriptionPlan")}</dt><dd>{t("betaPlan")}</dd></div>
        : pricing && <div><dt>{t("subscriptionPlan")}</dt><dd>{formatPrice(pricing)} {t("pricePeriod", { count: pricing.periodDays })}</dd></div>}
      {gallery && <div><dt>{t("subscriptionStorage")}</dt><dd>{t("storageUsed", { used: fileSize(gallery.used), quota: fileSize(gallery.quota) })}</dd></div>}
    </dl>
    {gallery && <div className={styles.usage} role="meter" aria-label={t("subscriptionStorage")} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(percent)}>
      <span style={{ width: `${percent}%` }} />
    </div>}
    <p className={styles.dates}>{dates}</p>
    <div className="button-row">
      {!beta && <>
        <button type="button" className="button secondary small" disabled aria-describedby="manage-subscription-soon">{t("manageSubscription")}</button>
        <span id="manage-subscription-soon"><SoonTag /></span>
      </>}
      <button type="button" className="link-button" onClick={onPlan}>{t("seeWhatProIncludes")}</button>
    </div>
  </section>;
}

/** The profile card, a message and a row of the people list, as others see them. */
function Preview({ user }: { user: User }) {
  const t = useT(planMessages);
  const subtitle = user.pronouns;
  return <div className={styles.preview}>
    <div className={`profile-preview ${styles.previewCard}`} data-testid="badge-preview-profile">
      <ProfileBanner user={user} />
      <Avatar name={user.name} src={user.avatar} still={user.avatarStill} size="xl" status="online" className="profile-avatar" />
      <strong>{user.name}{showsProBadge(user, "profile") && <ProTag />}</strong>
      {subtitle && <span>{subtitle}</span>}
    </div>
    <div className={styles.previewList}>
      <div className={styles.previewMessage} data-testid="badge-preview-message">
        <Avatar name={user.name} src={user.avatar} still={user.avatarStill} size="sm" />
        <div>
          <p className={styles.previewMeta}><strong>{user.name}</strong>{showsProBadge(user, "messages") && <ProTag />}
            <time>{t("previewToday", { time: formatTime(new Date(2026, 0, 1, 9, 25)) })}</time></p>
          <p>{t("previewMessage")}</p>
        </div>
      </div>
      <div className={styles.previewMember} data-testid="badge-preview-member">
        <Avatar name={user.name} src={user.avatar} still={user.avatarStill} size="sm" status="online" />
        <strong>{user.name}</strong>{showsProBadge(user, "members") && <ProTag />}
        <small>{t("previewMembers")}</small>
      </div>
    </div>
  </div>;
}
