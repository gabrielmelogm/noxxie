import assert from "node:assert/strict";
import { createHash, createHmac } from "node:crypto";
import { test } from "node:test";
import { commands, firstOption, readAction } from "../src/commands.mjs";
import { Google, GoogleError, pkce, SCOPE } from "../src/google.mjs";
import { LOCALES, localeOf, MESSAGE_KEYS, translator } from "../src/i18n.mjs";
import { Links } from "../src/links.mjs";
import { Authorizations, LINK_MS } from "../src/oauth.mjs";
import { verifyDelivery } from "../src/signature.mjs";
import { clean, dayRange, describeLocal, formatEvent, parseEvent } from "../src/when.mjs";

const TZ = "America/Sao_Paulo";
// Thursday, 11/12/2026, 10:00 in São Paulo (UTC-3).
const NOW = Date.parse("2026-12-11T13:00:00Z");

test("accepts only deliveries signed with the plugin's secret, and recent", () => {
  const secret = "nxs_segredo";
  const body = JSON.stringify({ type: "installation.created", token: "nxp_x" });
  const now = 1_800_000_000;
  const sign = (key, timestamp) => `sha256=${createHmac("sha256", createHash("sha256").update(key).digest("hex")).update(`${timestamp}.${body}`).digest("hex")}`;
  const timestamp = String(now);
  assert.equal(verifyDelivery({ secret, body, timestamp, signature: sign(secret, timestamp), now }), true);
  assert.equal(verifyDelivery({ secret, body, timestamp, signature: sign("nxs_outro", timestamp), now }), false);
  assert.equal(verifyDelivery({ secret, body: body + " ", timestamp, signature: sign(secret, timestamp), now }), false);
  const old = String(now - 600);
  assert.equal(verifyDelivery({ secret, body, timestamp: old, signature: sign(secret, old), now }), false);
});

test("reads the date, time and title of /agenda criar in the calendar's time zone", () => {
  const now = new Date(NOW);
  assert.deepEqual(parseEvent("amanhã 15:00 Reunião de planejamento", { timeZone: TZ, now }),
    { summary: "Reunião de planejamento", start: "2026-12-12T15:00:00", end: "2026-12-12T16:00:00" });
  assert.deepEqual(parseEvent("hoje 9h30 Café", { timeZone: TZ, now }),
    { summary: "Café", start: "2026-12-11T09:30:00", end: "2026-12-11T10:30:00" });
  // Past midnight, and a day/month already gone this year is next year's.
  assert.deepEqual(parseEvent("20/12 19h-1h Festa", { timeZone: TZ, now }),
    { summary: "Festa", start: "2026-12-20T19:00:00", end: "2026-12-21T01:00:00" });
  assert.equal(parseEvent("05/01 10:00 Volta", { timeZone: TZ, now }).start, "2027-01-05T10:00:00");
  // At 23:30 in São Paulo it is already tomorrow in UTC: "hoje" is São Paulo's.
  assert.equal(parseEvent("hoje 23:45 Tarde", { timeZone: TZ, now: new Date("2026-12-12T02:30:00Z") }).start, "2026-12-11T23:45:00");
  for (const wrong of ["", "amanhã", "amanhã 15:00", "31/02 10:00 X", "ontem 10:00 X", "amanhã 25:00 X", "amanhã 15 X", "amanhã 15: X", "amanhã 13pm X"]) {
    assert.ok(parseEvent(wrong, { timeZone: TZ, now }).error, wrong);
  }
  assert.deepEqual(parseEvent("ontem 10:00 X", { timeZone: TZ, now }), { error: "badDate", value: "ontem" });
  assert.deepEqual(parseEvent("amanhã", { timeZone: TZ, now }), { error: "help" });
});

test("reads English and Spanish dates: month/day in English, day/month in Spanish", () => {
  const now = new Date(NOW);
  assert.deepEqual(parseEvent("tomorrow 3pm-4:30pm Meeting", { timeZone: TZ, now, locale: "en" }),
    { summary: "Meeting", start: "2026-12-12T15:00:00", end: "2026-12-12T16:30:00" });
  assert.equal(parseEvent("12/20 7pm Dinner", { timeZone: TZ, now, locale: "en" }).start, "2026-12-20T19:00:00");
  assert.equal(parseEvent("20/12 19h Cena", { timeZone: TZ, now, locale: "es" }).start, "2026-12-20T19:00:00");
  assert.equal(parseEvent("mañana 12am Medianoche", { timeZone: TZ, now, locale: "es" }).start, "2026-12-12T00:00:00");
  assert.equal(parseEvent("20/12 19h Dinner", { timeZone: TZ, now, locale: "en" }).error, "badDate");
});

test("lists events without leaking private ones or breaking the message", () => {
  const timed = { summary: "Dentista", start: { dateTime: "2026-12-12T15:00:00-03:00" }, end: { dateTime: "2026-12-12T16:00:00-03:00" } };
  const pt = translator("pt-BR");
  assert.equal(formatEvent(timed, TZ, "pt-BR", pt), "• sáb., 12/12 15:00–16:00 — **Dentista**");
  assert.equal(formatEvent({ ...timed, visibility: "private" }, TZ, "pt-BR", pt), "• sáb., 12/12 15:00–16:00 — **Ocupado**");
  const allDay = { summary: "Férias", start: { date: "2026-12-24" }, end: { date: "2026-12-25" } };
  assert.equal(formatEvent(allDay, TZ, "pt-BR", pt), "• qui., 24/12 · dia todo — **Férias**");
  assert.equal(formatEvent({ ...timed, visibility: "confidential" }, TZ, "en", translator("en")), "• Sat, 12/12 03:00 PM–04:00 PM — **Busy**");
  assert.equal(formatEvent(allDay, TZ, "es", translator("es")), "• jue, 24/12 · todo el día — **Férias**");
  assert.equal(clean("**negrito**\n`código` > citação"), "negrito código citação");
  assert.equal(clean("x".repeat(150)).length, 100);
});

test("speaks every language of the app, with the same messages in each", () => {
  for (const locale of LOCALES) assert.deepEqual(MESSAGE_KEYS[locale], MESSAGE_KEYS["pt-BR"], locale);
  assert.equal(localeOf({ locale: "es" }), "es");
  assert.equal(localeOf({ locale: "fr" }), "pt-BR");
  assert.equal(localeOf({}), "pt-BR");
  assert.equal(translator("en")("nothing", { name: "Ana", period: "today" }), "📅 Ana has nothing on the calendar today.");
  assert.equal(translator("en")("pageDone", { name: "Ana" }), "All set, Ana! You can close this page and go back to noxxie.");
  assert.equal(translator("fr")("busy"), "Ocupado");
  assert.equal(describeLocal("2026-12-12T15:00:00", "pt-BR"), "12/12, 15:00");
  assert.equal(describeLocal("2026-12-12T15:00:00", "en"), "12/12, 03:00 PM");
});

test("reads the action after /agenda in any of the app's languages", () => {
  assert.deepEqual(readAction(""), { action: "upcoming", rest: "", days: 7 });
  assert.deepEqual(readAction(undefined), { action: "upcoming", rest: "", days: 7 });
  assert.deepEqual(readAction("3"), { action: "upcoming", rest: "", days: 3 });
  assert.deepEqual(readAction("99"), { action: "upcoming", rest: "", days: 14 });
  for (const word of ["hoje", "Today", "hoy"]) assert.equal(readAction(word).action, "today");
  for (const word of ["amanhã", "amanha", "tomorrow", "MAÑANA"]) assert.equal(readAction(word).action, "tomorrow");
  assert.deepEqual(readAction("criar amanhã 15:00 Reunião"), { action: "create", rest: "amanhã 15:00 Reunião" });
  assert.deepEqual(readAction("crear  mañana 15:00 Cena"), { action: "create", rest: "mañana 15:00 Cena" });
  assert.deepEqual(readAction("connect"), { action: "connect", rest: "" });
  for (const word of ["desconectar", "disconnect", "desvincular"]) assert.equal(readAction(word).action, "disconnect");
  for (const word of ["ajuda", "help", "ayuda"]) assert.equal(readAction(word).action, "help");
  assert.deepEqual(readAction("reunião amanhã"), { action: "unknown", rest: "reunião" });
});

test("takes a whole day in the calendar's time zone, daylight saving included", () => {
  // 10:00 in São Paulo: today is 11/12, from 03:00 UTC to 03:00 UTC.
  assert.deepEqual(dayRange(TZ, new Date(NOW)), { from: new Date("2026-12-11T03:00:00Z"), to: new Date("2026-12-12T03:00:00Z") });
  assert.deepEqual(dayRange(TZ, new Date(NOW), 1).from, new Date("2026-12-12T03:00:00Z"));
  // New York switches to daylight saving on 08/03/2026: that day has 23 hours.
  const range = dayRange("America/New_York", new Date("2026-03-08T12:00:00Z"));
  assert.deepEqual(range, { from: new Date("2026-03-08T05:00:00Z"), to: new Date("2026-03-09T04:00:00Z") });
});

test("sends people to Google's consent screen with PKCE, asking only for events", () => {
  const { verifier, challenge } = pkce();
  assert.equal(challenge, createHash("sha256").update(verifier).digest("base64url"));
  const google = new Google({ clientId: "client", clientSecret: "secret", redirectUri: "http://localhost:8788/oauth/callback" });
  const url = new URL(google.authUrl({ state: "s1", challenge, locale: "es" }));
  assert.equal(url.origin + url.pathname, "https://accounts.google.com/o/oauth2/v2/auth");
  const params = Object.fromEntries(url.searchParams);
  assert.equal(params.scope, SCOPE);
  assert.equal(params.scope, "https://www.googleapis.com/auth/calendar.events");
  assert.deepEqual([params.access_type, params.prompt, params.code_challenge_method, params.state, params.hl], ["offline", "consent", "S256", "s1", "es"]);
  assert.equal(params.redirect_uri, "http://localhost:8788/oauth/callback");
  assert.equal(params.client_secret, undefined);
});

/** Google's token endpoint, answering with `answers` in order; keeps what was asked. */
function fakeTokenFetch(...answers) {
  const asked = [];
  const fetch = async (url, init) => {
    asked.push({ url: String(url), body: Object.fromEntries(new URLSearchParams(String(init.body ?? ""))) });
    const [status, body] = answers.shift() ?? [200, {}];
    return new Response(JSON.stringify(body), { status });
  };
  return { fetch, asked };
}

test("trades the code for a refresh token and refreshes access tokens", async () => {
  const { fetch, asked } = fakeTokenFetch(
    [200, { access_token: "a1", refresh_token: "r1", expires_in: 3600, scope: `openid ${SCOPE}` }],
    [400, { error: "invalid_grant" }],
  );
  const google = new Google({ clientId: "client", clientSecret: "secret", redirectUri: "http://localhost/cb", fetch });
  assert.equal(await google.exchange("code1", "verifier1"), "r1");
  assert.deepEqual(asked[0].body, { client_id: "client", client_secret: "secret", grant_type: "authorization_code", code: "code1", code_verifier: "verifier1", redirect_uri: "http://localhost/cb" });
  // The access token from the exchange is reused while valid.
  assert.equal(await google.accessToken("r1"), "a1");
  assert.equal(asked.length, 1);
  // Revoked in the Google account: 401, so the link is dropped.
  await assert.rejects(google.accessToken("r-revogado"), error => error instanceof GoogleError && error.status === 401);

  const partial = new Google({ ...google, fetch: fakeTokenFetch([200, { access_token: "a", refresh_token: "r", scope: "openid" }]).fetch });
  await assert.rejects(partial.exchange("c", "v"), error => error.status === 403);
});

/** An OAuth client that accepts code `ok-<token>`, and the calendars of each refresh token. */
function fakeGoogle() {
  const calendars = new Map();
  const revoked = [];
  const requests = [];
  const google = {
    revoked, requests, calendars,
    authUrl: ({ state, locale }) => `https://accounts.google.com/o/oauth2/v2/auth?state=${state}&hl=${locale}`,
    async exchange(code) {
      if (code === "sem-escopo") throw new GoogleError(403, "sem escopo");
      if (!code.startsWith("ok-")) throw new GoogleError(400, "invalid_grant");
      const token = code.slice(3);
      if (!calendars.has(token)) calendars.set(token, []);
      return token;
    },
    async revoke(token) { revoked.push(token); },
    calendar(token) {
      if (!calendars.has(token)) calendars.set(token, []);
      const events = calendars.get(token);
      return {
        async events({ from, to }) {
          if (token.startsWith("revogado")) throw new GoogleError(401, "invalid_grant");
          requests.push({ token, from, to });
          const items = events.filter(event => !event.start.dateTime || (new Date(event.start.dateTime) >= from && new Date(event.start.dateTime) < to));
          // Google sorts them (`orderBy=startTime`).
          items.sort((a, b) => String(a.start.dateTime).localeCompare(String(b.start.dateTime)));
          return { timeZone: TZ, items };
        },
        async insert({ summary, start, end }) {
          events.push({ summary, start: { dateTime: `${start}-03:00` }, end: { dateTime: `${end}-03:00` } });
        },
      };
    },
  };
  return google;
}

function setup({ clock = () => NOW } = {}) {
  const google = fakeGoogle();
  const links = new Links(null);
  const linked = [];
  const authorizations = new Authorizations({ google, links, publicUrl: "http://localhost:8788/", onLinked: pending => linked.push(pending), now: clock });
  const run = commands({ google, links, authorizations, installationId: "inst1", serverName: "Playground", now: clock });
  const agenda = (user, acao, locale) => run({ id: `i-${user.id}`, command: "agenda", user, options: acao ? { acao } : {}, locale });
  return { google, links, linked, authorizations, run, agenda };
}
const stateOf = reply => new URL(/(http:\/\/localhost:8788\/oauth\/start\?state=\S+)/.exec(reply)[1]).searchParams.get("state");
const callback = (authorizations, query) => authorizations.handle(new URL(`http://localhost:8788/oauth/callback?${new URLSearchParams(query)}`));

test("links a Google account through a one-time link of whoever asked", async () => {
  const { google, links, linked, authorizations, agenda } = setup();
  const ana = { id: "u-ana", name: "Ana <b>" };

  assert.match(await agenda(ana), /ainda não ligou.*\/agenda conectar/);
  const reply = await agenda(ana, "conectar");
  assert.match(reply, /^🔗 Ana <b>, abra este link .*\nEle é só seu, vale por 10 minutos/);
  const state = stateOf(reply);

  // The page names the person (escaped) before anyone goes on to Google.
  const confirm = await authorizations.handle(new URL(`http://localhost:8788/oauth/start?state=${state}`));
  assert.equal(confirm.status, 200);
  assert.match(confirm.body, /<strong>Ana &lt;b&gt;<\/strong>/);
  assert.match(confirm.body, /<strong>Playground<\/strong>/);
  assert.match(confirm.body, /href="https:\/\/accounts\.google\.com\/o\/oauth2\/v2\/auth\?state=[^"]+&amp;hl=pt-BR"/);
  assert.doesNotMatch(confirm.body, /<script/);

  const done = await callback(authorizations, { state, code: "ok-token-ana" });
  assert.equal(done.status, 200);
  assert.match(done.body, /Agenda ligada/);
  assert.deepEqual(links.get("inst1", "u-ana"), { refreshToken: "token-ana" });
  assert.deepEqual(linked.map(p => [p.user.id, p.interactionId, p.locale]), [["u-ana", "i-u-ana", "pt-BR"]]);
  // One use only.
  assert.equal((await callback(authorizations, { state, code: "ok-outro" })).status, 410);
  assert.equal((await authorizations.handle(new URL(`http://localhost:8788/oauth/start?state=${state}`))).status, 410);
  assert.equal(links.get("inst1", "u-ana").refreshToken, "token-ana");
  // Another server where the plugin is installed does not see Ana's calendar.
  assert.equal(links.get("inst2", "u-ana"), null);
  assert.equal(await authorizations.handle(new URL("http://localhost:8788/outra")), null);

  // Linking again switches the account and revokes the old token.
  const again = await agenda(ana, "conectar");
  assert.match(again, /já está ligada/);
  await callback(authorizations, { state: stateOf(again), code: "ok-token-novo" });
  assert.equal(links.get("inst1", "u-ana").refreshToken, "token-novo");
  assert.deepEqual(google.revoked, ["token-ana"]);
});

test("refuses links that expired, were replaced, cancelled or lack the permission", async () => {
  let clock = NOW;
  const { links, authorizations, agenda } = setup({ clock: () => clock });
  const bia = { id: "u-bia", name: "Bia" };
  const first = stateOf(await agenda(bia, "conectar"));
  const second = stateOf(await agenda(bia, "conectar"));
  // Only the newest link of a person works.
  assert.equal((await callback(authorizations, { state: first, code: "ok-x" })).status, 410);
  const cancelled = await callback(authorizations, { state: second, error: "access_denied" });
  assert.match(cancelled.body, /Nada foi ligado/);
  assert.equal(links.get("inst1", "u-bia"), null);

  const scope = await callback(authorizations, { state: stateOf(await agenda(bia, "conectar", "en")), code: "sem-escopo" });
  assert.equal(scope.status, 400);
  assert.match(scope.body, /check the permission to see and edit events/);
  const failed = await callback(authorizations, { state: stateOf(await agenda(bia, "conectar")), code: "falso" });
  assert.match(failed.body, /O Google não confirmou/);

  const late = stateOf(await agenda(bia, "conectar"));
  clock += LINK_MS + 1;
  const expired = await callback(authorizations, { state: late, code: "ok-y" });
  assert.equal(expired.status, 410);
  assert.match(expired.body, /Link expirado/);
  assert.equal(links.get("inst1", "u-bia"), null);
  assert.equal((await callback(authorizations, { code: "ok-z" })).status, 410);
});

test("lists and creates events in the linked calendar", async () => {
  const { google, links, agenda } = setup();
  const ana = { id: "u-ana", name: "Ana" };
  links.set("inst1", "u-ana", "token-ana");

  assert.match(await agenda(ana, "criar amanhã 15:00 Reunião"), /Criei \*\*Reunião\*\* em 12\/12, 15:00/);
  assert.match(await agenda(ana, "criar hoje 20h Jantar"), /Criei \*\*Jantar\*\*/);
  assert.match(await agenda(ana, "criar amanhã"), /Escreva a data/);
  assert.match(await agenda(ana, "3"), /Agenda de Ana nos próximos 3 dias:\n.*Jantar\*\*\n.*15:00–16:00 — \*\*Reunião\*\*/);
  assert.match(await agenda(ana, "hoje"), /^📅 Agenda de Ana hoje:\n• .*20:00–21:00 — \*\*Jantar\*\*$/);
  assert.match(await agenda(ana, "amanhã"), /^📅 Agenda de Ana amanhã:\n• .*\*\*Reunião\*\*$/);
  assert.match(await agenda(ana, "semana"), /nos próximos 7 dias/);
  assert.match(await agenda(ana), /nos próximos 7 dias/);
  assert.match(await agenda(ana, "reunião"), /^Não entendi “reunião”\.\n\n📅 \*\*Google Agenda\*\*/);
  assert.match(await agenda(ana, "ajuda"), /`\/agenda conectar` — liga a sua conta do Google/);
  // The zone is looked up once for both events, then only the 5 listings.
  assert.equal(google.requests.filter(r => r.token === "token-ana").length, 6);
  // Each person sees only their own calendar.
  assert.match(await agenda({ id: "u-caio", name: "Caio" }), /ainda não ligou/);
});

test("answers in the language of whoever used the command", async () => {
  const { links, agenda } = setup();
  const ana = { id: "u-ana", name: "Ana" };
  links.set("inst1", "u-ana", "token-ana");
  assert.match(await agenda(ana, "create tomorrow 3pm Standup", "en"),
    /^📅 I created \*\*Standup\*\* on 12\/12, 03:00 PM in Ana's calendar\.$/);
  assert.match(await agenda(ana, "", "es"), /^📅 Calendario de Ana en los próximos 7 días:\n• sáb, 12\/12 15:00–16:00 — \*\*Standup\*\*$/);
  assert.match(await agenda(ana, "mañana", "es"), /^📅 Calendario de Ana mañana:/);
  assert.match(await agenda({ id: "u-caio", name: "Caio" }, "", "en"), /haven't linked your calendar.*\/agenda connect/);
  assert.match(await agenda(ana, "crear ayer 10h X", "es"), /^No entendí la fecha “ayer”\. Escribe la fecha/);
  assert.match(await agenda(ana, "conectar", "es"), /^🔗 Ana, abre este enlace/);
  // The words of any language work, the reply follows the app.
  assert.match(await agenda(ana, "hoje", "en"), /^📅 Ana has nothing on the calendar today\.$/);
});

test("drops a revoked account, revokes on disconnect and hides unexpected errors", async () => {
  const { google, links, agenda } = setup();
  const ana = { id: "u-ana", name: "Ana" };
  links.set("inst1", "u-ana", "revogado-1");
  assert.match(await agenda(ana, "hoje"), /foi revogado ou expirou/);
  assert.equal(links.get("inst1", "u-ana"), null);

  links.set("inst1", "u-ana", "token-ana");
  assert.match(await agenda(ana, "desconectar"), /revoguei o acesso/);
  assert.deepEqual(google.revoked, ["token-ana"]);
  assert.match(await agenda(ana, "desconectar"), /não estava ligada/);

  const logged = [];
  const broken = { ...fakeGoogle(), calendar: () => ({ events: async () => { throw new Error("socket hang up"); } }) };
  const run = commands({ google: broken, links, authorizations: null, installationId: "inst1", now: () => NOW, log: (...args) => logged.push(args.join(" ")) });
  links.set("inst1", "u-ana", "token-ana");
  const reply = await run({ command: "agenda", user: ana, options: { acao: "semana" } });
  assert.match(reply, /Não consegui falar com o Google/);
  assert.doesNotMatch(reply, /socket/);
  assert.match(logged.join(), /socket hang up/);
});

test("forgets every linked account when the plugin leaves a server", () => {
  const links = new Links(null);
  links.set("inst1", "u-ana", "t1");
  links.set("inst1", "u-caio", "t2");
  links.set("inst2", "u-ana", "t3");
  assert.deepEqual(links.forgetInstallation("inst1"), ["t1", "t2"]);
  assert.equal(links.get("inst1", "u-ana"), null);
  assert.deepEqual(links.get("inst2", "u-ana"), { refreshToken: "t3" });
  assert.deepEqual(links.forgetInstallation("inst1"), []);
  assert.equal(firstOption({ acao: "hoje" }), "hoje");
  assert.equal(firstOption({}), undefined);
});
