// Dates and times in the calendar's own time zone: reading what people type
// in /agenda criar and writing the events back in the person's language.

const pad = number => String(number).padStart(2, "0");

/** Today's date (`{ year, month, day }`) in a time zone. */
export function today(timeZone, now = new Date()) {
  const [year, month, day] = new Intl.DateTimeFormat("en-CA", { timeZone, year: "numeric", month: "2-digit", day: "2-digit" })
    .format(now).split("-").map(Number);
  return { year, month, day };
}

function addDays({ year, month, day }, days) {
  const date = new Date(Date.UTC(year, month - 1, day + days));
  return { year: date.getUTCFullYear(), month: date.getUTCMonth() + 1, day: date.getUTCDate() };
}

function exists({ year, month, day }) {
  const date = new Date(Date.UTC(year, month - 1, day));
  return date.getUTCFullYear() === year && date.getUTCMonth() === month - 1 && date.getUTCDate() === day;
}

/** Milliseconds the time zone is ahead of UTC at an instant (negative in the Americas). */
function offset(instant, timeZone) {
  const parts = Object.fromEntries(new Intl.DateTimeFormat("en-US", {
    timeZone, hourCycle: "h23", year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "numeric", second: "numeric",
  }).formatToParts(instant).map(part => [part.type, Number(part.value)]));
  return Date.UTC(parts.year, parts.month - 1, parts.day, parts.hour, parts.minute, parts.second) - Math.floor(instant / 1000) * 1000;
}

/** The instant a local midnight happens in a time zone (DST included). */
function midnight({ year, month, day }, timeZone) {
  const guess = Date.UTC(year, month - 1, day);
  const first = guess - offset(guess, timeZone);
  return new Date(guess - offset(first, timeZone));
}

/**
 * A whole local day, `days` from today, as instants for the Google API:
 * `/agenda hoje` and `/agenda amanhã` show the day of the calendar's zone.
 */
export function dayRange(timeZone, now = new Date(), days = 0) {
  const date = addDays(today(timeZone, now), days);
  return { from: midnight(date, timeZone), to: midnight(addDays(date, 1), timeZone) };
}

const before = (a, b) => a.year !== b.year ? a.year < b.year : a.month !== b.month ? a.month < b.month : a.day < b.day;
const local = (date, minutes) => `${date.year}-${pad(date.month)}-${pad(date.day)}T${pad(Math.floor(minutes / 60))}:${pad(minutes % 60)}:00`;

/** "Today" and "tomorrow" in any of the app's languages, whatever the person's. */
const TODAY = new Set(["hoje", "today", "hoy"]);
const TOMORROW = new Set(["amanhã", "amanha", "tomorrow", "mañana", "manana"]);

/** English writes month/day (12/20); Portuguese and Spanish day/month (20/12). */
function readDate(word, now, locale) {
  const lower = word.toLowerCase();
  if (TODAY.has(lower)) return now;
  if (TOMORROW.has(lower)) return addDays(now, 1);
  const match = /^(\d{1,2})\/(\d{1,2})(?:\/(\d{4}))?$/.exec(word);
  if (!match) return null;
  const [first, second] = [Number(match[1]), Number(match[2])];
  const [month, day] = locale === "en" ? [first, second] : [second, first];
  const date = { year: Number(match[3] ?? now.year), month, day };
  // 05/01 typed in December is next year's.
  if (!match[3] && exists(date) && before(date, now)) date.year += 1;
  return exists(date) ? date : null;
}

/** `15:00`, `15h`, `15h30`, `3pm`, `3:30pm` → minutes since midnight. */
function readTime(text) {
  const clock = /^(\d{1,2})(?::(\d{2})|h(\d{2})?)$/i.exec(text ?? "");
  if (clock) {
    const hours = Number(clock[1]);
    const minutes = Number(clock[2] ?? clock[3] ?? 0);
    return hours < 24 && minutes < 60 ? hours * 60 + minutes : null;
  }
  const meridiem = /^(\d{1,2})(?::(\d{2}))?(am|pm)$/i.exec(text ?? "");
  if (!meridiem) return null;
  const hours = Number(meridiem[1]);
  const minutes = Number(meridiem[2] ?? 0);
  if (hours < 1 || hours > 12 || minutes > 59) return null;
  return ((hours % 12) + (meridiem[3].toLowerCase() === "pm" ? 12 : 0)) * 60 + minutes;
}

/**
 * What follows /agenda criar: `<date> <time>[-<end>] <title>`. Times are local to
 * the calendar; without an end the event lasts one hour.
 * @returns {{ summary: string, start: string, end: string }
 *   | { error: "help" | "badDate" | "badTime" | "longTitle", value?: string }}
 */
export function parseEvent(text, { timeZone, now = new Date(), locale = "pt-BR" }) {
  const [dateWord, timeWord, ...rest] = String(text ?? "").trim().split(/\s+/);
  const summary = rest.join(" ").trim();
  if (!dateWord || !timeWord || !summary) return { error: "help" };
  const date = readDate(dateWord, today(timeZone, now), locale);
  if (!date) return { error: "badDate", value: dateWord };
  const [from, to] = timeWord.split("-");
  const start = readTime(from);
  const end = to === undefined ? start + 60 : readTime(to);
  if (start === null || end === null) return { error: "badTime", value: timeWord };
  if (summary.length > 200) return { error: "longTitle" };
  // Ending before it starts means it goes past midnight (19h-1h).
  const endDate = end <= start ? addDays(date, 1) : date;
  return { summary, start: local(date, start), end: local(endDate, end % (24 * 60)) };
}

/** Text from the calendar shown in the chat: one line, no markdown that could break the reply. */
export function clean(text, max = 100) {
  const line = String(text ?? "").replace(/[*_`~|>]/g, "").replace(/[\p{Cc}\s]+/gu, " ").trim();
  return line.length > max ? `${line.slice(0, max - 1)}…` : line;
}

/**
 * One event as a line of /agenda. Events marked private or confidential in
 * Google show only as busy: the reply is public in the channel.
 * @param {(key: string) => string} t
 */
export function formatEvent(event, timeZone, locale, t) {
  const hidden = event.visibility === "private" || event.visibility === "confidential";
  const title = hidden ? t("busy") : clean(event.summary) || t("untitled");
  const day = { weekday: "short", day: "2-digit", month: "2-digit" };
  if (event.start?.date) {
    const [year, month, date] = event.start.date.split("-").map(Number);
    const when = new Intl.DateTimeFormat(locale, { ...day, timeZone: "UTC" }).format(new Date(Date.UTC(year, month - 1, date)));
    return `• ${when} · ${t("allDay")} — **${title}**`;
  }
  const start = new Date(event.start?.dateTime);
  const end = new Date(event.end?.dateTime);
  const time = new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit", timeZone });
  return `• ${new Intl.DateTimeFormat(locale, { ...day, timeZone }).format(start)} ${time.format(start)}–${time.format(end)} — **${title}**`;
}

/** A local time (`2026-12-12T15:00:00`) as the person's language writes it. */
export function describeLocal(value, locale) {
  return new Intl.DateTimeFormat(locale, { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit", timeZone: "UTC" })
    .format(new Date(`${value}Z`));
}
