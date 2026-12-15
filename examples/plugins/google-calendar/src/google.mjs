// Google Calendar through OAuth: each person authorizes the plugin once, in
// Google's own consent screen, and the plugin keeps a refresh token to read
// and write events in that person's calendar.

import { createHash, randomBytes } from "node:crypto";

const AUTH_URL = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL = "https://oauth2.googleapis.com/token";
const REVOKE_URL = "https://oauth2.googleapis.com/revoke";
const CALENDAR_URL = "https://www.googleapis.com/calendar/v3";
/** Only events: the plugin never touches the person's calendar list, settings or sharing. */
export const SCOPE = "https://www.googleapis.com/auth/calendar.events";

/** A Google error the plugin can explain to the person (access revoked, etc.). */
export class GoogleError extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

/** PKCE (RFC 7636): the code from the redirect is useless without this verifier. */
export function pkce() {
  const verifier = randomBytes(32).toString("base64url");
  return { verifier, challenge: createHash("sha256").update(verifier).digest("base64url") };
}

export class Google {
  /**
   * @param {{ clientId: string, clientSecret: string, redirectUri: string, fetch?: typeof fetch }} client
   */
  constructor({ clientId, clientSecret, redirectUri, fetch: fetcher = fetch }) {
    this.clientId = clientId;
    this.clientSecret = clientSecret;
    this.redirectUri = redirectUri;
    this.fetch = fetcher;
    /** @type {Map<string, { token: string, expires: number }>} access tokens by refresh token */
    this.tokens = new Map();
  }

  /** Google's consent screen; `offline` + `consent` so a refresh token always comes back. */
  authUrl({ state, challenge, locale }) {
    const url = new URL(AUTH_URL);
    url.search = new URLSearchParams({
      client_id: this.clientId, redirect_uri: this.redirectUri, response_type: "code", scope: SCOPE,
      access_type: "offline", prompt: "consent", include_granted_scopes: "false",
      state, code_challenge: challenge, code_challenge_method: "S256", hl: locale,
    }).toString();
    return url.toString();
  }

  async token(params) {
    const response = await this.fetch(TOKEN_URL, {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({ client_id: this.clientId, client_secret: this.clientSecret, ...params }),
      signal: AbortSignal.timeout(10_000),
    });
    const body = await response.json().catch(() => null);
    if (!response.ok || !body?.access_token) {
      // invalid_grant: the person revoked the access, or the token expired.
      throw new GoogleError(body?.error === "invalid_grant" ? 401 : response.status, `O Google recusou o token (${response.status}): ${body?.error ?? "sem detalhes"}`);
    }
    return body;
  }

  /** Trades the code from the redirect for the person's tokens. */
  async exchange(code, verifier) {
    const body = await this.token({ grant_type: "authorization_code", code, code_verifier: verifier, redirect_uri: this.redirectUri });
    if (!body.refresh_token) throw new GoogleError(400, "O Google não devolveu um refresh token.");
    if (!String(body.scope ?? "").split(" ").includes(SCOPE)) throw new GoogleError(403, "A pessoa não autorizou o acesso aos eventos.");
    this.tokens.set(body.refresh_token, { token: body.access_token, expires: Date.now() + (Number(body.expires_in ?? 3600) - 60) * 1000 });
    return body.refresh_token;
  }

  async accessToken(refreshToken) {
    const cached = this.tokens.get(refreshToken);
    if (cached && Date.now() < cached.expires) return cached.token;
    const body = await this.token({ grant_type: "refresh_token", refresh_token: refreshToken });
    // A minute early, so a token never expires in the middle of a request.
    this.tokens.set(refreshToken, { token: body.access_token, expires: Date.now() + (Number(body.expires_in ?? 3600) - 60) * 1000 });
    return body.access_token;
  }

  /** Ends the plugin's access to the person's account (`/agenda desconectar`). */
  async revoke(refreshToken) {
    this.tokens.delete(refreshToken);
    await this.fetch(REVOKE_URL, {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({ token: refreshToken }),
      signal: AbortSignal.timeout(10_000),
    });
  }

  /** The person's main calendar, with their refresh token. */
  calendar(refreshToken) {
    const request = async (path, { method = "GET", query, body } = {}) => {
      const url = new URL(`${CALENDAR_URL}/calendars/primary${path}`);
      for (const [key, value] of Object.entries(query ?? {})) if (value !== undefined) url.searchParams.set(key, String(value));
      const response = await this.fetch(url, {
        method,
        headers: { Authorization: `Bearer ${await this.accessToken(refreshToken)}`, ...(body ? { "Content-Type": "application/json" } : {}) },
        body: body ? JSON.stringify(body) : undefined,
        signal: AbortSignal.timeout(10_000),
      });
      if (response.status === 204) return null;
      const data = await response.json().catch(() => null);
      if (!response.ok) throw new GoogleError(response.status, data?.error?.message ?? `O Google respondeu ${response.status}`);
      return data;
    };
    return {
      /** Events between two instants, recurring ones expanded, in start order, with the calendar's time zone. */
      async events({ from, to, max = 20 }) {
        const data = await request("/events", {
          query: { timeMin: from.toISOString(), timeMax: to.toISOString(), singleEvents: true, orderBy: "startTime", maxResults: max },
        });
        return { timeZone: data?.timeZone ?? "UTC", items: data?.items ?? [] };
      },
      /** `start` and `end` are local times (`2026-12-12T15:00:00`) in `timeZone`. */
      insert({ summary, start, end, timeZone }) {
        return request("/events", { method: "POST", body: { summary, start: { dateTime: start, timeZone }, end: { dateTime: end, timeZone } } });
      },
    };
  }
}
