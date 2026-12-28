import { useMemo, useState } from "react";
import { Lock, Search, Users } from "lucide-react";
import type { ChannelAccess, Role, ServerMember } from "@noxxie/shared";
import { compareText, lower, useT } from "@/i18n";
import { colorHex } from "@/lib/roles";
import { servers } from "@/locales/servers";
import { Avatar } from "@/shared/ui";
import styles from "./ChannelAccess.module.css";

/** Most roles and people a private channel lists (the API refuses more). */
export const MAX_ACCESS = 250;

export function sameAccess(a: ChannelAccess, b: ChannelAccess) {
  const same = (x: string[], y: string[]) => x.length === y.length && x.every(id => y.includes(id));
  return a.private === b.private && (!a.private || (same(a.roles, b.roles) && same(a.members, b.members)));
}

/** Who sees a channel with this access: the owner, the people chosen and whoever has one of the roles. */
export function audienceOf(access: ChannelAccess, members: ServerMember[], creatorId?: string) {
  if (!access.private) return members.length;
  const roles = new Set(access.roles);
  const people = new Set(access.members);
  return members.filter(m => m.owner || m.user.id === creatorId || people.has(m.user.id) || m.roles.some(r => roles.has(r))).length;
}

/**
 * "Quem pode ver" of a channel: public, or private to the roles and people
 * chosen. The owner always has access; `creatorId`, creating the channel,
 * keeps it too.
 */
export function ChannelAccessFields({ value, onChange, members, roles, creatorId, disabled, texts }: {
  value: ChannelAccess;
  onChange: (value: ChannelAccess) => void;
  members: ServerMember[];
  roles: Role[];
  /** Who is creating the channel: the API gives them access. */
  creatorId?: string;
  disabled?: boolean;
  /** Its words, when it isn't about a channel (a category). */
  texts?: { public: string; publicHint: string; private: string; privateHint: string; audience: (count: number) => string };
}) {
  const t = useT(servers);
  const [query, setQuery] = useState("");
  const pickable = useMemo(() => roles.filter(role => !role.everyone).sort((a, b) => b.position - a.position), [roles]);
  const people = useMemo(() => [...members].sort((a, b) =>
    Number(b.owner) - Number(a.owner) || Number(b.user.id === creatorId) - Number(a.user.id === creatorId) || compareText(a.user.name, b.user.name)), [members, creatorId]);
  const shown = people.filter(m => lower(m.user.name).includes(lower(query.trim())));
  const toggle = (list: "roles" | "members", id: string, on: boolean) => {
    const rest = value[list].filter(item => item !== id);
    onChange({ ...value, [list]: on ? [...rest, id].slice(0, MAX_ACCESS) : rest });
  };
  const count = audienceOf(value, members, creatorId);

  return <>
    <fieldset className={styles.visibility} disabled={disabled}><legend className="field-label">{t("whoCanSee")}</legend>
      <label className={!value.private ? "checked" : ""}>
        <input type="radio" name="channel-visibility" checked={!value.private} onChange={() => onChange({ ...value, private: false })} />
        <Users size={18} aria-hidden="true" /><span><strong>{texts?.public ?? t("publicChannel")}</strong><small>{texts?.publicHint ?? t("publicChannelHint")}</small></span>
      </label>
      <label className={value.private ? "checked" : ""}>
        <input type="radio" name="channel-visibility" checked={value.private} onChange={() => onChange({ ...value, private: true })} />
        <Lock size={18} aria-hidden="true" /><span><strong>{texts?.private ?? t("privateChannel")}</strong><small>{texts?.privateHint ?? t("privateChannelHint")}</small></span>
      </label>
    </fieldset>
    {value.private && <>
      <fieldset className={styles.roles} disabled={disabled}><legend className="field-label">{t("rolesWithAccess")}</legend>
        {pickable.length ? pickable.map(role => {
          const on = value.roles.includes(role.id);
          return <button key={role.id} type="button" className={`${styles.chip} ${on ? styles.on : ""}`} aria-pressed={on} onClick={() => toggle("roles", role.id, !on)}>
            <span className={styles.dot} style={{ background: role.color === null ? "var(--ink-subtle)" : colorHex(role.color) }} aria-hidden="true" />{role.name}
          </button>;
        }) : <p className="field-help">{t("noRolesToPick")}</p>}
      </fieldset>
      <fieldset className={styles.people} disabled={disabled}><legend className="field-label">{t("peopleWithAccess")}</legend>
        <div className="search-field"><Search size={16} aria-hidden="true" /><label className="sr-only" htmlFor="access-search">{t("searchPeople")}</label>
          <input id="access-search" className="search-input" maxLength={100} placeholder={t("searchPeople")} value={query} onChange={event => setQuery(event.target.value)} /></div>
        <ul>
          {shown.map(({ user, owner }) => {
            const locked = owner || user.id === creatorId;
            const checked = locked || value.members.includes(user.id);
            return <li key={user.id}><label className={locked ? styles.locked : ""}>
              <input type="checkbox" checked={checked} disabled={locked} onChange={event => toggle("members", user.id, event.target.checked)} />
              <Avatar name={user.name} src={user.avatar} still={user.avatarStill} size="sm" />
              <span><strong>{user.name}</strong>{locked && <small>{owner ? t("ownerAlwaysHasAccess") : t("youKeepAccess")}</small>}</span>
            </label></li>;
          })}
          {!shown.length && <li className="field-help">{t("noPeopleFound")}</li>}
        </ul>
      </fieldset>
      <p className={styles.audience} role="status"><Lock size={14} aria-hidden="true" />{texts?.audience(count) ?? t("privateAudience", { count })}</p>
    </>}
  </>;
}
