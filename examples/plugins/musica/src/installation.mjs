// One installation of the plugin (one server): its live connection to the
// noxxie API, the commands people use there and the music it plays.

import WebSocket from "ws";
import { formatDuration, search } from "./audius.mjs";
import { Player } from "./player.mjs";
import { Room } from "./room.mjs";

/**
 * What to search for in `/tocar`: the `musica` option, or the first text
 * option whatever its name, so a manifest that calls it otherwise still works.
 */
export function songQuery(options = {}) {
  const text = options.musica ?? Object.values(options).find(value => typeof value === "string") ?? "";
  return String(text).trim();
}

/** How long the plugin stays alone in a room before leaving. */
const ALONE_MS = 60_000;

export class Installation {
  /**
   * @param {{ id: string, serverId: string, token: string }} data
   * @param {{ api: string, log: (...args: unknown[]) => void, volume?: number }} options
   */
  constructor(data, { api, log, volume }) {
    this.data = data;
    this.api = api.replace(/\/$/, "");
    this.log = (...args) => log(`[${data.serverName ?? data.serverId}]`, ...args);
    this.volume = volume;
    this.socket = null;
    this.peerId = "";
    this.room = null;
    this.closed = false;
    this.retry = 0;
    /** The text channel where the music was last asked for, to announce the next songs. */
    this.announceIn = null;
    this.player = new Player({ volume, onPacket: packet => this.room?.write(packet) });
    // The first song is announced by the /tocar answer; the next ones here.
    this.player.on("playing", (track, fromQueue) => {
      if (fromQueue) this.say(`▶️ Tocando agora: **${track.title}** — ${track.artist} (${formatDuration(track.duration)})`);
    });
    this.player.on("error", (track, error) => this.log(`erro tocando ${track.title}:`, error.message));
    this.player.on("idle", () => { this.say("⏹️ A fila acabou. Até a próxima!"); this.leave(); });
  }

  // ---------- connection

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
      // The API takes the plugin out of its room when the connection drops.
      this.player.stop();
      this.leaveRoom();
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
    clearTimeout(this.aloneTimer);
    this.player.close();
    this.leaveRoom();
    this.socket?.close();
  }

  async request(path, options = {}) {
    const response = await fetch(`${this.api}${path}`, {
      ...options,
      headers: { Authorization: `Bearer ${this.data.token}`, "Content-Type": "application/json", ...options.headers },
      signal: AbortSignal.timeout(10_000),
    });
    const body = await response.json().catch(() => null);
    if (!response.ok) throw new Error(body?.error ?? `A API respondeu ${response.status}`);
    return body;
  }

  // ---------- events

  async event(event) {
    switch (event.type) {
      case "ready":
        this.peerId = event.peerId;
        this.log("conectado ao noxxie");
        break;
      case "interaction.create":
        await this.command(event.interaction);
        break;
      case "voice.joined":
        this.peerId = event.peerId;
        this.participants(event.participants);
        break;
      case "voice.participants":
        if (this.room && event.channelId === this.room.channelId) this.participants(event.participants);
        break;
      case "voice.signal":
        if (this.room && event.channelId === this.room.channelId) this.room.receive(event.peerId, event.data);
        break;
      case "voice.left":
        // Taken out of the room it is in (moved, disconnected, room deleted);
        // a `voice.left` of a room it already left (switching rooms) changes nothing.
        if (this.room?.channelId !== event.channelId) break;
        this.player.stop();
        this.leaveRoom();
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

  participants(list) {
    if (!this.room) return;
    const others = this.room.participants(this.peerId, list);
    clearTimeout(this.aloneTimer);
    // Alone in the room: nobody to play for.
    if (!others) this.aloneTimer = setTimeout(() => { this.player.stop(); this.leave(); }, ALONE_MS);
  }

  // ---------- voice room

  async join(channelId) {
    if (this.room?.channelId === channelId) return;
    this.leaveRoom();
    const { iceServers } = await this.request("/plugin/v1/voice/config");
    this.room = new Room({
      channelId, iceServers,
      signal: (peerId, data) => this.send({ type: "voice.signal", peerId, data }),
      log: (...args) => this.log(...args),
    });
    this.send({ type: "voice.join", channelId });
  }

  leave() {
    if (!this.room) return;
    this.send({ type: "voice.leave" });
    this.leaveRoom();
  }

  leaveRoom() {
    clearTimeout(this.aloneTimer);
    this.room?.close();
    this.room = null;
  }

  // ---------- commands

  async reply(interaction, content) {
    try {
      await this.request(`/plugin/v1/interactions/${interaction.id}/reply`, { method: "POST", body: JSON.stringify({ content }) });
    } catch (error) {
      this.log("não deu para responder:", error.message);
    }
  }

  /** Announces in the channel where the music was asked for (needs `messages.send`). */
  say(content) {
    if (!this.announceIn) return;
    this.request(`/plugin/v1/channels/${this.announceIn}/messages`, {
      method: "POST", body: JSON.stringify({ clientId: crypto.randomUUID(), content }),
    }).catch(error => this.log("não deu para avisar no canal:", error.message));
  }

  async command(interaction) {
    this.announceIn = interaction.channelId;
    switch (interaction.command) {
      case "tocar": return this.play(interaction);
      case "pular": {
        const next = this.player.queue[0];
        if (!this.player.skip()) return this.reply(interaction, "Não estou tocando nada agora.");
        return this.reply(interaction, next ? `⏭️ Pulando para **${next.title}**.` : "⏭️ Pulando.");
      }
      case "fila": {
        const { current, queue } = this.player;
        if (!current) return this.reply(interaction, "A fila está vazia. Peça uma música com /tocar.");
        const lines = [`▶️ **${current.title}** — ${current.artist}`, ...queue.slice(0, 10).map((t, i) => `${i + 1}. ${t.title} — ${t.artist}`)];
        if (queue.length > 10) lines.push(`… e mais ${queue.length - 10}.`);
        return this.reply(interaction, lines.join("\n"));
      }
      case "parar":
        this.player.stop();
        this.leave();
        return this.reply(interaction, "⏹️ Parei a música e saí da sala.");
      default:
        return this.reply(interaction, "Não conheço esse comando.");
    }
  }

  async play(interaction) {
    const query = songQuery(interaction.options);
    const room = interaction.voiceChannelId;
    if (!room) return this.reply(interaction, "Entre numa sala de voz e peça de novo, para eu saber onde tocar. 🎧");
    if (this.room && this.room.channelId !== room && this.player.current) {
      return this.reply(interaction, "Já estou tocando em outra sala deste servidor. Use /parar lá primeiro.");
    }
    let track;
    try { track = await search(query); }
    catch (error) {
      this.log("busca falhou:", error.message);
      return this.reply(interaction, "Não consegui buscar músicas agora. Tente de novo daqui a pouco.");
    }
    if (!track) return this.reply(interaction, `Não achei nada para “${query}”.`);
    await this.join(room);
    const place = await this.player.enqueue(track);
    return this.reply(interaction, place === 0
      ? `▶️ Tocando **${track.title}** — ${track.artist} (${formatDuration(track.duration)}), pedido por ${interaction.user.name}.`
      : `➕ **${track.title}** — ${track.artist} entrou na fila (posição ${place}).`);
  }
}
