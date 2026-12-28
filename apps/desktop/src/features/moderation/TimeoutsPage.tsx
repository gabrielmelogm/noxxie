import { useEffect, useState } from "react";
import type { Role, Server, ServerTimeout } from "@noxxie/shared";
import { formatDate, useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { can, canChange, colorHex, hasBit, outranksRole, toggleBit, type Access } from "@/lib/roles";
import { durationText, endTimeout, leftText, loadServerTimeouts, useNow, useServerTimeouts, whenText } from "@/lib/timeouts";
import { useServerRoles } from "@/features/servers/ServerRoles";
import { canTimeoutUser } from "./Timeouts";
import { serverModeration } from "@/locales/serverModeration";
import { Avatar } from "@/shared/ui";
import styles from "./Moderation.module.css";

/** Server settings → Castigos: who is under one, the latest that ended and which roles give them. */
export function TimeoutsPage({ server, access }: { server: Server; access: Access }) {
  const t = useT(serverModeration);
  const roles = useServerRoles();
  const list = useServerTimeouts(server.id);
  const [error, setError] = useState("");
  const [done, setDone] = useState("");
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    void loadServerTimeouts(server.id, controller.signal)
      .catch(cause => { if (!controller.signal.aborted) setError(message(cause)); });
    return () => controller.abort();
  }, [server.id]);

  const now = useNow(list?.active.map(item => item.expiresAt) ?? []);
  const active = list?.active.filter(item => Date.parse(item.expiresAt) > now) ?? [];
  const detail = (item: ServerTimeout) => t("detailLine", {
    reason: item.reason, duration: durationText(item.durationSeconds), by: item.by?.name ?? t("deletedAccount"),
  });

  async function run(id: string, change: () => Promise<unknown>, after = "") {
    setBusy(id);
    setError("");
    setDone("");
    try { await change(); setDone(after); }
    catch (cause) { setError(message(cause)); }
    finally { setBusy(null); }
  }

  const toggle = (role: Role) => run(role.id, () =>
    api.updateRole(server.id, role.id, { permissions: toggleBit(role.permissions, "timeoutMembers", !hasBit(role.permissions, "timeoutMembers")) }));
  const editable = (role: Role) => can(access, "manageRoles") && outranksRole(access, role.position)
    && canChange(access, role.permissions, toggleBit(role.permissions, "timeoutMembers", !hasBit(role.permissions, "timeoutMembers")));
  const shown = roles.roles.filter(role => !role.everyone);

  return <div className={styles.page}>
    <p className={styles.lede}>{t("timeoutsLede")}</p>
    {error && <p className="inline-error" role="alert">{error}</p>}
    {done && <p className="field-success" role="status">{done}</p>}
    {!list && !error && <p className="muted" role="status">{t("loadingTimeouts")}</p>}
    {list && <>
      <section className={styles.card} aria-labelledby="timeouts-now">
        <div className={styles.cardHeading}><h3 id="timeouts-now">{t("now")}</h3>{active.length > 0 && <span className={styles.count}>{t("activeCount", { count: active.length })}</span>}</div>
        {!active.length ? <p className="muted">{t("nobodyActive")}</p>
          : <ul className={`people-list ${styles.people}`} aria-labelledby="timeouts-now">
            {active.map(item => <li key={item.id}><Avatar name={item.user.name} src={item.user.avatar} still={item.user.avatarStill} size="sm" />
              <div><strong>{item.user.name}</strong>
                <small>{t("endsLine", { when: whenText(item.expiresAt), left: leftText(item.expiresAt, now) })}</small>
                <small>{detail(item)}</small></div>
              <button type="button" className="button secondary small" aria-label={t("endNowOf", { name: item.user.name })}
                // Someone who left the server is no longer in the hierarchy: the API has the last word.
                disabled={busy === item.id || (!!roles.access[item.user.id] && !canTimeoutUser(roles, item.user.id))}
                onClick={() => void run(item.id, () => endTimeout(server.id, item.user), t("ended", { name: item.user.name }))}>{t("endNow")}</button>
            </li>)}
          </ul>}
      </section>
      <section className={styles.card} aria-labelledby="timeouts-history">
        <h3 id="timeouts-history">{t("history")}</h3>
        {!list.history.length ? <p className="muted">{t("noHistory")}</p>
          : <ul className={`people-list ${styles.people}`} aria-labelledby="timeouts-history">
            {list.history.map(item => <li key={item.id}><Avatar name={item.user.name} src={item.user.avatar} still={item.user.avatarStill} size="sm" />
              <div><strong>{item.user.name}</strong><small>{detail(item)}</small><small>{formatDate(item.createdAt, { day: "2-digit", month: "2-digit", year: "numeric" })}</small></div>
              <span className={styles.state}>{item.endedAt ? t("endedEarly", { by: item.endedBy?.name ?? t("deletedAccount") }) : t("endedOnTime")}</span>
            </li>)}
          </ul>}
      </section>
    </>}
    <section className={styles.card} aria-labelledby="timeouts-roles">
      <h3 id="timeouts-roles">{t("whoCan")}</h3>
      <p className="field-help">{t("whoCanHelp")}</p>
      {!shown.length ? <p className="muted">{t("noRoles")}</p> : <div className={styles.roles} role="group" aria-labelledby="timeouts-roles">
        {shown.map(role => <button key={role.id} type="button" className={styles.roleToggle} aria-pressed={hasBit(role.permissions, "timeoutMembers")}
          disabled={busy === role.id || !editable(role)} onClick={() => void toggle(role)}>
          <span className={styles.dot} style={role.color !== null ? { background: colorHex(role.color) } : undefined} aria-hidden="true" />{role.name}</button>)}
      </div>}
    </section>
  </div>;
}
