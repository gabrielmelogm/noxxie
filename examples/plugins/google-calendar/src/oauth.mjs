// Linking a person's Google account. `/agenda conectar` creates a one-time
// link bound to whoever asked; it opens a page of the plugin that says whose
// noxxie account the calendar will be linked to, then Google's consent screen,
// and Google sends the person back to `/oauth/callback`.
//
// The link shows up in the channel (plugins have no private replies), so the
// page names the person in large letters before anyone goes on to Google.

import { randomBytes } from "node:crypto";
import { pkce } from "./google.mjs";
import { translator } from "./i18n.mjs";

/** How long a link from `/agenda conectar` works. */
export const LINK_MS = 10 * 60_000;

const escape = text => String(text ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

/** Pages of the plugin: no scripts, no frames (the consent button can't be clickjacked), nothing cached. */
export const PAGE_HEADERS = {
  "Content-Type": "text/html; charset=utf-8",
  "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'; form-action https://accounts.google.com; frame-ancestors 'none'",
  "X-Frame-Options": "DENY",
  "Referrer-Policy": "no-referrer",
  "Cache-Control": "no-store",
};

function page(locale, title, body) {
  return `<!doctype html><html lang="${escape(locale)}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>${escape(title)}</title>
<style>body{font:16px/1.5 system-ui,sans-serif;background:#111318;color:#e8e9ee;display:grid;place-items:center;min-height:100vh;margin:0}
main{max-width:420px;padding:32px;background:#1b1e25;border-radius:16px;text-align:center}h1{font-size:22px;margin:0 0 12px}
strong{color:#fff}p{color:#b6b9c4}a.button{display:inline-block;margin-top:16px;padding:12px 20px;border-radius:10px;background:#5865f2;color:#fff;text-decoration:none;font-weight:600}</style>
</head><body><main><h1>${escape(title)}</h1>${body}</main></body></html>`;
}

export class Authorizations {
  /**
   * @param {{ google: import("./google.mjs").Google, links: import("./links.mjs").Links, publicUrl: string,
   *   log?: (...args: unknown[]) => void, onLinked?: (pending: Pending) => void, now?: () => number }} options
   * @typedef {{ installationId: string, user: { id: string, name: string }, serverName?: string,
   *   interactionId?: string, locale: string, verifier: string, challenge: string, expires: number }} Pending
   */
  constructor({ google, links, publicUrl, log = () => {}, onLinked = () => {}, now = Date.now }) {
    this.google = google;
    this.links = links;
    this.publicUrl = publicUrl.replace(/\/$/, "");
    this.log = log;
    this.onLinked = onLinked;
    this.now = now;
    /** @type {Map<string, Pending>} */
    this.pending = new Map();
  }

  /** A new link for the person; an older one of theirs on this server stops working. */
  start({ installationId, user, serverName, interactionId, locale }) {
    for (const [state, other] of this.pending) {
      if (other.expires < this.now() || (other.installationId === installationId && other.user.id === user.id)) this.pending.delete(state);
    }
    const state = randomBytes(24).toString("base64url");
    this.pending.set(state, { installationId, user, serverName, interactionId, locale, ...pkce(), expires: this.now() + LINK_MS });
    return `${this.publicUrl}/oauth/start?state=${state}`;
  }

  /** The link's request, if it is still valid. */
  find(state) {
    const found = this.pending.get(String(state ?? ""));
    if (found && found.expires < this.now()) this.pending.delete(state);
    return found && found.expires >= this.now() ? found : null;
  }

  /**
   * Answers `GET /oauth/start` and `GET /oauth/callback`.
   * @returns {Promise<{ status: number, body: string } | null>} null for other paths
   */
  async handle(url) {
    if (url.pathname === "/oauth/start") return this.confirmPage(url.searchParams.get("state"));
    if (url.pathname === "/oauth/callback") return this.callback(url.searchParams);
    return null;
  }

  expired(locale = "pt-BR") {
    const t = translator(locale);
    return { status: 410, body: page(locale, t("pageExpiredTitle"), `<p>${escape(t("pageExpired"))}</p>`) };
  }

  confirmPage(state) {
    const pending = this.find(state);
    if (!pending) return this.expired();
    const t = translator(pending.locale);
    const google = this.google.authUrl({ state, challenge: pending.challenge, locale: pending.locale });
    const body = `<p>${t("pageConfirm", { name: `<strong>${escape(pending.user.name)}</strong>`, server: `<strong>${escape(pending.serverName ?? "")}</strong>` })}</p>
<p>${escape(t("pageNotYou"))}</p><p>${escape(t("pageScope"))}</p><a class="button" href="${escape(google)}">${escape(t("pageContinue"))}</a>`;
    return { status: 200, body: page(pending.locale, t("pageConfirmTitle"), body) };
  }

  async callback(params) {
    const state = params.get("state");
    const pending = this.find(state);
    if (!pending) return this.expired();
    // One use: a link that came back from Google, right or wrong, is over.
    this.pending.delete(state);
    const t = translator(pending.locale);
    if (params.get("error") || !params.get("code")) {
      return { status: 200, body: page(pending.locale, t("pageCancelledTitle"), `<p>${escape(t("pageCancelled"))}</p>`) };
    }
    let refreshToken;
    try {
      refreshToken = await this.google.exchange(params.get("code"), pending.verifier);
    } catch (error) {
      this.log("OAuth falhou:", error.message);
      const message = error.status === 403 ? t("pageMissingScope") : t("pageFailed");
      return { status: 400, body: page(pending.locale, t("pageFailedTitle"), `<p>${escape(message)}</p>`) };
    }
    const replaced = this.links.set(pending.installationId, pending.user.id, refreshToken);
    if (replaced) this.google.revoke(replaced).catch(error => this.log("não deu para revogar o token antigo:", error.message));
    this.onLinked(pending);
    return { status: 200, body: page(pending.locale, t("pageDoneTitle"), `<p>${escape(t("pageDone", { name: pending.user.name }))}</p>`) };
  }
}
