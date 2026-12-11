// The plugin's single command, `/agenda`, like `/gcal` in other chat apps:
// what follows the name picks the action (`/agenda hoje`, `/agenda criar …`,
// `/agenda conectar`). The reply goes to the channel, in the language of the
// person who used the command.

import { GoogleError } from "./google.mjs";
import { localeOf, translator } from "./i18n.mjs";
import { clean, dayRange, describeLocal, formatEvent, parseEvent } from "./when.mjs";

const DAY_MS = 24 * 60 * 60_000;
/** Most events listed at once; a reply is one chat message. */
const MAX_LISTED = 15;
/** How far `/agenda` alone looks ahead, and the most `/agenda <days>` takes. */
const DEFAULT_DAYS = 7;
const MAX_DAYS = 14;
/** The calendar's time zone, kept a while so listing a day takes one request. */
const ZONE_TTL_MS = 60 * 60_000;

/**
 * The words of each action in the app's three languages, accents optional,
 * whatever language the person's app is in.
 */
const ACTIONS = {
  today: ["hoje", "today", "hoy"],
  tomorrow: ["amanha", "tomorrow", "manana"],
  week: ["semana", "week"],
  create: ["criar", "novo", "create", "new", "add", "crear", "nuevo"],
  connect: ["conectar", "ligar", "connect", "link", "vincular"],
  disconnect: ["desconectar", "desligar", "disconnect", "unlink", "desvincular"],
  help: ["ajuda", "help", "ayuda"],
};
const plain = word => word.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const ACTION_OF = new Map(Object.entries(ACTIONS).flatMap(([action, words]) => words.map(word => [word, action])));

/** The text typed after `/agenda`, whatever the option is called in the manifest. */
export function firstOption(options = {}) {
  return Object.values(options).find(value => value !== undefined && value !== null);
}

/**
 * Splits `/agenda criar amanhã 15:00 Reunião` into the action and the rest.
 * @returns {{ action: string, rest: string, days?: number }}
 */
export function readAction(text) {
  const input = String(text ?? "").trim();
  if (!input) return { action: "upcoming", rest: "", days: DEFAULT_DAYS };
  const [word, ...rest] = input.split(/\s+/);
  if (/^\d{1,2}$/.test(word)) return { action: "upcoming", rest: "", days: Math.min(MAX_DAYS, Math.max(1, Number(word))) };
  const action = ACTION_OF.get(plain(word));
  return action ? { action, rest: rest.join(" ") } : { action: "unknown", rest: word };
}

/**
 * @param {{ google: import("./google.mjs").Google, links: import("./links.mjs").Links,
 *   authorizations: import("./oauth.mjs").Authorizations, installationId: string, serverName?: string,
 *   log?: (...args: unknown[]) => void, now?: () => number }} context
 */
export function commands({ google, links, authorizations, installationId, serverName, log = () => {}, now = Date.now }) {
  /** @type {Map<string, { zone: string, until: number }>} by person */
  const zones = new Map();

  /** Google failures in words for the person; anything unexpected goes only to the log. */
  function explain(t, error, user) {
    if (error instanceof GoogleError && error.status === 401) {
      // Revoked in the Google account, or expired: the link is useless now.
      links.unlink(installationId, user.id);
      zones.delete(user.id);
      return t("revoked");
    }
    log("Google falhou:", error.message);
    return t("googleDown");
  }

  async function timeZoneOf(user, calendar) {
    const known = zones.get(user.id);
    if (known && known.until > now()) return known.zone;
    const { timeZone } = await calendar.events({ from: new Date(now()), to: new Date(now() + 60_000), max: 1 });
    zones.set(user.id, { zone: timeZone, until: now() + ZONE_TTL_MS });
    return timeZone;
  }

  /** `/agenda`, `/agenda 3`, `/agenda hoje`, `/agenda amanhã`, `/agenda semana`. */
  async function list(user, calendar, { t, locale }, { action, days }) {
    try {
      let range;
      let period;
      if (action === "today" || action === "tomorrow") {
        range = dayRange(await timeZoneOf(user, calendar), new Date(now()), action === "today" ? 0 : 1);
        period = t(action === "today" ? "periodToday" : "periodTomorrow");
      } else {
        const span = action === "week" ? DEFAULT_DAYS : days;
        range = { from: new Date(now()), to: new Date(now() + span * DAY_MS) };
        period = span === 1 ? t("periodDay") : t("periodDays", { days: span });
      }
      const found = await calendar.events({ ...range, max: MAX_LISTED + 1 });
      zones.set(user.id, { zone: found.timeZone, until: now() + ZONE_TTL_MS });
      if (!found.items.length) return t("nothing", { name: user.name, period });
      const lines = found.items.slice(0, MAX_LISTED).map(event => formatEvent(event, found.timeZone, locale, t));
      if (found.items.length > MAX_LISTED) lines.push(t("more"));
      return [t("agendaOf", { name: user.name, period }), ...lines].join("\n");
    } catch (error) { return explain(t, error, user); }
  }

  /** `/agenda criar amanhã 15:00 Reunião`. */
  async function create(user, calendar, { t, locale }, text) {
    try {
      const timeZone = await timeZoneOf(user, calendar);
      const parsed = parseEvent(text, { timeZone, now: new Date(now()), locale });
      if (parsed.error === "help" || parsed.error === "longTitle") return t(parsed.error === "help" ? "eventHelp" : "longTitle");
      if (parsed.error) return `${t(parsed.error, { value: clean(parsed.value, 40) })} ${t("eventHelp")}`;
      await calendar.insert({ ...parsed, timeZone });
      return t("created", { title: clean(parsed.summary), when: describeLocal(parsed.start, locale), name: user.name });
    } catch (error) { return explain(t, error, user); }
  }

  /** `/agenda conectar`: a one-time link to Google's consent screen, for this person only. */
  function connect(interaction, { t, locale }) {
    const url = authorizations.start({ installationId, user: interaction.user, serverName, interactionId: interaction.id, locale });
    const again = links.get(installationId, interaction.user.id) ? ` ${t("connectAgain")}` : "";
    return t("connectLink", { name: interaction.user.name, url }) + again;
  }

  async function disconnect(user, { t }) {
    const link = links.unlink(installationId, user.id);
    zones.delete(user.id);
    if (!link) return t("notLinked");
    // Ends the plugin's access in the Google account too.
    await google.revoke(link.refreshToken).catch(error => log("não deu para revogar o token:", error.message));
    return t("unlinkedDone", { name: user.name });
  }

  /** The reply for one interaction. */
  return async interaction => {
    const locale = localeOf(interaction);
    const context = { t: translator(locale), locale };
    const { t } = context;
    const { user } = interaction;
    const request = readAction(firstOption(interaction.options));
    switch (request.action) {
      case "help": return t("help");
      case "unknown": return `${t("unknownAction", { value: clean(request.rest, 40) })}\n\n${t("help")}`;
      case "connect": return connect(interaction, context);
      case "disconnect": return disconnect(user, context);
    }
    const link = links.get(installationId, user.id);
    if (!link) return t("unlinked");
    const calendar = google.calendar(link.refreshToken);
    if (request.action === "create") return create(user, calendar, context, request.rest);
    return list(user, calendar, context, request);
  };
}
