// Plays one song after another as a single Opus RTP stream: ffmpeg decodes
// each song and encodes it to Opus over RTP on a local UDP port; the packets
// are renumbered so the stream continues seamlessly from song to song, and
// handed to `onPacket` (the voice room sends them to every participant).

import { spawn } from "node:child_process";
import { createSocket } from "node:dgram";
import { EventEmitter } from "node:events";

/** Samples in one 20 ms Opus frame at 48 kHz. */
const FRAME = 960;

/**
 * Keeps sequence numbers and timestamps going up across songs: each ffmpeg
 * starts its own numbering, which receivers would take for packet loss or a
 * clock jump.
 */
export class RtpContinuity {
  constructor() {
    this.sequence = Math.floor(Math.random() * 0xffff);
    this.lastTimestamp = Math.floor(Math.random() * 0xffffffff);
    this.base = null;
    this.firstIn = 0;
  }

  /** The next song starts one frame after the last packet sent. */
  newSource() {
    this.base = null;
  }

  /** Rewrites a packet's sequence number and timestamp in place. */
  rewrite(packet) {
    if (packet.length < 12) return null;
    const timestamp = packet.readUInt32BE(4);
    if (this.base === null) {
      this.base = (this.lastTimestamp + FRAME) >>> 0;
      this.firstIn = timestamp;
    }
    const out = (this.base + ((timestamp - this.firstIn) >>> 0)) >>> 0;
    this.sequence = (this.sequence + 1) & 0xffff;
    packet.writeUInt16BE(this.sequence, 2);
    packet.writeUInt32BE(out, 4);
    this.lastTimestamp = out;
    return packet;
  }
}

/** The ffmpeg arguments that turn a song into Opus RTP at real-time speed. */
export function ffmpegArgs(url, port, volume) {
  return [
    "-hide_banner", "-loglevel", "error", "-nostdin",
    "-re", "-i", url,
    "-vn", "-ac", "2", "-ar", "48000", "-af", `volume=${volume}`,
    "-c:a", "libopus", "-b:a", "96k", "-application", "audio", "-frame_duration", "20",
    "-payload_type", "111",
    "-f", "rtp", `rtp://127.0.0.1:${port}?pkt_size=1200`,
  ];
}

/**
 * Events: `playing` (track, fromQueue: it followed the previous song),
 * `finished` (track, by the end of the song or a skip), `idle` (the queue is
 * over), `error` (track, error).
 */
export class Player extends EventEmitter {
  /** @param {{ onPacket: (packet: Buffer) => void, volume?: number, ffmpeg?: string }} options */
  constructor({ onPacket, volume = 0.35, ffmpeg = "ffmpeg" }) {
    super();
    this.onPacket = onPacket;
    this.volume = volume;
    this.ffmpeg = ffmpeg;
    /** @type {import("./audius.mjs").Track[]} */
    this.queue = [];
    this.current = null;
    this.process = null;
    this.continuity = new RtpContinuity();
    this.socket = null;
  }

  async open() {
    if (this.socket) return;
    this.socket = createSocket("udp4");
    this.socket.on("message", packet => {
      if (!this.current) return;
      const rewritten = this.continuity.rewrite(packet);
      if (rewritten) this.onPacket(rewritten);
    });
    await new Promise(resolve => this.socket.bind(0, "127.0.0.1", resolve));
  }

  /** Adds a song; it starts at once when nothing is playing. Returns its place (0: now). */
  async enqueue(track) {
    await this.open();
    if (!this.current) {
      this.play(track);
      return 0;
    }
    this.queue.push(track);
    return this.queue.length;
  }

  play(track, fromQueue = false) {
    this.current = track;
    this.continuity.newSource();
    const { port } = this.socket.address();
    const child = spawn(this.ffmpeg, ffmpegArgs(track.url, port, this.volume), { stdio: ["ignore", "ignore", "pipe"] });
    this.process = child;
    let errors = "";
    child.stderr.on("data", chunk => { errors = (errors + chunk).slice(-500); });
    child.on("error", error => this.emit("error", track, error));
    child.on("exit", code => {
      if (this.process !== child) return;
      this.process = null;
      if (code !== 0 && code !== null && !child.killedByUs) this.emit("error", track, new Error(errors.trim() || `ffmpeg saiu com ${code}`));
      this.emit("finished", track);
      this.next();
    });
    this.emit("playing", track, fromQueue);
  }

  next() {
    const track = this.queue.shift();
    if (track) {
      this.play(track, true);
      return;
    }
    this.current = null;
    this.emit("idle");
  }

  /** Ends the song playing now; the next one starts. */
  skip() {
    if (!this.process) return false;
    this.process.killedByUs = true;
    this.process.kill("SIGTERM");
    return true;
  }

  /** Stops everything and empties the queue. */
  stop() {
    this.queue = [];
    const child = this.process;
    this.process = null;
    this.current = null;
    if (child) { child.killedByUs = true; child.kill("SIGTERM"); }
  }

  close() {
    this.stop();
    this.socket?.close();
    this.socket = null;
  }
}
