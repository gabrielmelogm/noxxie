// One installation of the plugin (one server): its live connection to the
// noxxie API, through which the commands arrive, and the replies.

import WebSocket from "ws";
import { commands } from "./commands.mjs";

export class Installation {
  /**
   * @param {{ id: string, serverId: string, serverName?: string, token: string }} data
   * @param {{ api: string, log: (...args: unknown[]) => void, google: import("./google.mjs").Google,
   *   links: import("./links.mjs").Links, authorizations: import("./oauth.mjs").Authorizations }} options
   */
  constructor(data, { api, log, google, links, authorizations }) {
    this.data = data;
    this.api = api.replace(/\/$/, "");
    this.log = (...args) => log(`[${data.serverName ?? data.serverId}]`, ...args);
    this.socket = null;
    this.closed = false;
    this.retry = 0;
    this.handle = commands({ google, links, authorizations, installationId: data.id, serverName: data.serverName, log: this.log });
  }

  connect() {
    if (this.closed) return;
    const url = `${this.api.replace(/^http/, "ws")}/plugin/v1/realtime`;
    const socket = new WebSocket(url, { headers: { Authorization: `Bearer ${this.data.token}` } });
    this.socket = socket;
    socket.on("open", () => { this.retry = 0; });
    socket.on("message", raw => {
      let event;
      try { event = JSON.parse(String(raw)); } catch { return; }
      this.event(event).catch(error => this.log("evento falhou:", error.message));
    });
    socket.on("unexpected-response", (_, response) => {
      // 401: the installation was removed or its token revoked.
      if (response.statusCode === 401) { this.log("token recusado; esta instalação acabou."); this.close(); }
    });
    socket.on("error", error => this.log("conexão:", error.message));
    socket.on("close", () => {
      if (this.closed) return;
      const wait = Math.min(30_000, 1000 * 2 ** this.retry++);
      setTimeout(() => this.connect(), wait);
    });
    clearInterval(this.ping);
    this.ping = setInterval(() => this.send({ type: "ping" }), 20_000);
  }

  send(message) {
    if (this.socket?.readyState === WebSocket.OPEN) this.socket.send(JSON.stringify(message));
  }

  close() {
    this.closed = true;
    clearInterval(this.ping);
    this.socket?.close();
  }

  async event(event) {
    switch (event.type) {
      case "ready":
        this.log("conectado ao noxxie");
        break;
      case "interaction.create":
        await this.reply(event.interaction, await this.handle(event.interaction));
        break;
      case "session.expired":
        this.log("a instalação foi removida.");
        this.close();
        break;
      case "error":
        this.log(`a API recusou ${event.operation}:`, event.message);
        break;
    }
  }

  /** Answers in the channel where the command was used (up to 5 replies in 15 minutes). */
  async reply(interaction, content) {
    try {
      const response = await fetch(`${this.api}/plugin/v1/interactions/${interaction.id}/reply`, {
        method: "POST",
        headers: { Authorization: `Bearer ${this.data.token}`, "Content-Type": "application/json" },
        body: JSON.stringify({ clientId: crypto.randomUUID(), content }),
        signal: AbortSignal.timeout(10_000),
      });
      if (!response.ok) {
        const body = await response.json().catch(() => null);
        throw new Error(body?.error ?? `A API respondeu ${response.status}`);
      }
    } catch (error) {
      this.log("não deu para responder:", error.message);
    }
  }
}
