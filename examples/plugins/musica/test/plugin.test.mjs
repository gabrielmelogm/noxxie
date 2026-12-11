import assert from "node:assert/strict";
import { createHash, createHmac } from "node:crypto";
import { test } from "node:test";
import { formatDuration, toTrack } from "../src/audius.mjs";
import { ffmpegArgs, RtpContinuity } from "../src/player.mjs";
import { offersFirst, ufrag } from "../src/room.mjs";
import { verifyDelivery } from "../src/signature.mjs";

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
  assert.equal(verifyDelivery({ secret, body, timestamp: "abc", signature: "x", now }), false);
});

test("keeps the RTP stream continuous from song to song", () => {
  const continuity = new RtpContinuity();
  const packet = (sequence, timestamp) => {
    const buffer = Buffer.alloc(20);
    buffer[0] = 0x80;
    buffer[1] = 111;
    buffer.writeUInt16BE(sequence, 2);
    buffer.writeUInt32BE(timestamp, 4);
    return buffer;
  };
  const out = [];
  for (const [i, ts] of [[100, 5000], [101, 5960], [102, 6920]]) out.push(continuity.rewrite(packet(i, ts)));
  continuity.newSource();
  // The next song starts with its own random numbering.
  for (const [i, ts] of [[9, 123], [10, 1083]]) out.push(continuity.rewrite(packet(i, ts)));
  const sequences = out.map(p => p.readUInt16BE(2));
  const timestamps = out.map(p => p.readUInt32BE(4));
  for (let i = 1; i < out.length; i++) {
    assert.equal(sequences[i], (sequences[i - 1] + 1) & 0xffff);
    assert.equal((timestamps[i] - timestamps[i - 1]) >>> 0, 960);
  }
  assert.equal(continuity.rewrite(Buffer.alloc(4)), null);
});

test("follows noxxie's offer rule and reads the ICE username", () => {
  assert.equal(offersFirst("a1", "b2"), true);
  assert.equal(offersFirst("b2", "a1"), false);
  assert.equal(ufrag("v=0\r\na=ice-ufrag:AbCd\r\na=ice-pwd:x\r\n"), "AbCd");
  assert.equal(ufrag("v=0"), undefined);
});

test("asks ffmpeg for Opus RTP at real-time speed", () => {
  const args = ffmpegArgs("https://example.com/a.mp3", 5004, 0.35);
  assert.ok(args.includes("-re"));
  assert.deepEqual(args.slice(args.indexOf("-c:a"), args.indexOf("-c:a") + 2), ["-c:a", "libopus"]);
  assert.equal(args.at(-1), "rtp://127.0.0.1:5004?pkt_size=1200");
  assert.ok(args.includes("volume=0.35"));
});

test("searches for the /tocar text whatever the option is called", async () => {
  const { songQuery } = await import("../src/installation.mjs");
  assert.equal(songQuery({ musica: " lofi " }), "lofi");
  assert.equal(songQuery({ muaica: "jazz" }), "jazz");
  assert.equal(songQuery({}), "");
});

test("reads Audius tracks and formats durations", () => {
  const track = toTrack({ id: "9OoxA", title: "chill lofi set", duration: 2330, user: { name: "Lofi Army" }, permalink: "/lofiarmy/set" });
  assert.equal(track.artist, "Lofi Army");
  assert.equal(track.url, "https://api.audius.co/v1/tracks/9OoxA/stream?app_name=noxxie-musica");
  assert.equal(track.link, "https://audius.co/lofiarmy/set");
  assert.equal(formatDuration(187), "3:07");
  assert.equal(formatDuration(2330), "38:50");
  assert.equal(formatDuration(3725), "1:02:05");
});
