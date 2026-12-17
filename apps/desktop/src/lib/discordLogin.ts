import type { AuthSession } from "@noxxie/shared";
import { api } from "./api";
import { challenge, native, random, signInThroughBrowser } from "./loopback";
import { auth } from "@/locales/auth";

// Sign in with Discord. The API holds the client secret and talks to Discord;
// when Discord sends the browser back, the API forwards it to the app with a
// one-time ticket the app exchanges for a session.
//  - Desktop: the app's temporary loopback server receives the ticket.
//  - Browser: the page comes back to CALLBACK_PATH.

export const CALLBACK_PATH = "/auth/discord/callback";
const FLOW_KEY = "noxxie.discord";
const VERIFIER_KEY = "noxxie.discord.verifier";

/** Checks the redirect from the API and exchanges its ticket. */
function finish(params: URLSearchParams, state: string, verifier?: string) {
  if (params.get("state") !== state) throw new Error(auth.t("invalidResponse"));
  const error = params.get("error");
  if (error) throw new Error(error);
  const ticket = params.get("ticket");
  if (!ticket) throw new Error(auth.t("invalidResponse"));
  return api.discordLogin(ticket, verifier);
}

/**
 * Starts signing in with Discord. On desktop it resolves with the session;
 * in the browser the page navigates to Discord and the promise never settles.
 */
export async function signInWithDiscord(signal?: AbortSignal): Promise<AuthSession> {
  const state = random(24);
  if (!native()) {
    const verifier = random(32);
    const { url } = await api.discordAuthStart({ platform: "web", state, challenge: await challenge(verifier) });
    sessionStorage.setItem(FLOW_KEY, state);
    sessionStorage.setItem(VERIFIER_KEY, verifier);
    window.location.assign(url);
    return new Promise<never>(() => {});
  }
  return signInThroughBrowser({
    authorize: async port => (await api.discordAuthStart({ platform: "desktop", port, state })).url,
    finish: url => finish(url.searchParams, state),
    expired: auth.t("discordExpired"),
    signal,
  });
}

export function isDiscordCallback() {
  return !native() && window.location.pathname === CALLBACK_PATH;
}

let completing: Promise<AuthSession> | null = null;

/** Finishes the browser flow after the API redirects back to CALLBACK_PATH. */
export function completeDiscordRedirect(): Promise<AuthSession> {
  // Memoized: the ticket works once, and React may run effects twice.
  completing ??= (async () => {
    const params = new URLSearchParams(window.location.hash.slice(1));
    const state = sessionStorage.getItem(FLOW_KEY);
    const verifier = sessionStorage.getItem(VERIFIER_KEY);
    sessionStorage.removeItem(FLOW_KEY);
    sessionStorage.removeItem(VERIFIER_KEY);
    window.history.replaceState(null, "", "/");
    if (!state || !verifier) throw new Error(auth.t("loginExpired"));
    return finish(params, state, verifier);
  })().finally(() => { completing = null; });
  return completing;
}
