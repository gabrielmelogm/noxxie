// Para testar o plugin sem o app: entra numa sala de voz como uma pessoa,
// pede uma música com /tocar e conta os pacotes de áudio que chegam do plugin.
//
//   NOXXIE_API_URL=http://127.0.0.1:3001/api NOXXIE_SESSION=<token de sessão> \
//   CANAL=<canal de texto> SALA=<sala de voz> PLUGIN=<id do plugin> \
//   node tools/ouvir.mjs "lofi"
//
// Sai com 0 quando chegaram pelo menos 3 segundos de música.

import WebSocket from "ws";
import { MediaStreamTrack, RTCPeerConnection } from "werift";
import { opus, ufrag } from "../src/room.mjs";

const api = (process.env.NOXXIE_API_URL ?? "http://127.0.0.1:3001/api").replace(/\/$/, "");
const session = process.env.NOXXIE_SESSION ?? "";
const { CANAL: channel, SALA: room, PLUGIN: plugin } = process.env;
const query = process.argv[2] ?? "lofi";
const WANTED = 150; // 3 s of 20 ms packets
if (!session || !channel || !room || !plugin) {
  console.error("Defina NOXXIE_SESSION, CANAL, SALA e PLUGIN.");
  process.exit(2);
}

const socket = new WebSocket(`${api.replace(/^http/, "ws")}/realtime`);
const send = message => socket.send(JSON.stringify(message));
const peers = new Map();
let self = "";
let packets = 0;

function peer(id) {
  if (peers.has(id)) return peers.get(id);
  const pc = new RTCPeerConnection({ codecs: { audio: [opus()], video: [] } });
  const state = { pc, candidates: [] };
  peers.set(id, state);
  pc.onIceCandidate.subscribe(candidate => {
    if (candidate) send({ type: "voice.signal", peerId: id, data: { candidate: { ...candidate.toJSON(), usernameFragment: ufrag(pc.localDescription?.sdp) } } });
  });
  pc.onTrack.subscribe(track => {
    console.log(`recebendo áudio de ${id}`);
    track.onReceiveRtp.subscribe(() => {
      packets++;
      if (packets === WANTED) {
        console.log(`✔ ${WANTED} pacotes de Opus recebidos (3 s de música).`);
        fetch(`${api}/channels/${channel}/commands`, {
          method: "POST",
          headers: { Authorization: `Bearer ${session}`, "Content-Type": "application/json" },
          body: JSON.stringify({ pluginId: plugin, command: "parar", options: {} }),
        }).finally(() => setTimeout(() => process.exit(0), 1000));
      }
    });
  });
  // As a browser does: the smaller peerId offers first, with a line to receive on.
  console.log(self < id ? "eu faço a primeira oferta" : "o plugin faz a primeira oferta");
  if (self < id) {
    pc.addTransceiver(new MediaStreamTrack({ kind: "audio" }), { direction: "recvonly" });
    pc.createOffer().then(offer => pc.setLocalDescription(offer)).then(() => {
      send({ type: "voice.signal", peerId: id, data: { description: { type: "offer", sdp: pc.localDescription.sdp } } });
    });
  }
  return state;
}

async function signal(id, data) {
  const { pc, candidates } = peer(id);
  if (data.description) {
    await pc.setRemoteDescription(data.description);
    if (data.description.type === "offer") {
      await pc.setLocalDescription(await pc.createAnswer());
      send({ type: "voice.signal", peerId: id, data: { description: { type: "answer", sdp: pc.localDescription.sdp } } });
    }
    for (const candidate of candidates.splice(0)) await pc.addIceCandidate(candidate).catch(() => {});
  } else if (data.candidate?.candidate) {
    if (pc.remoteDescription) await pc.addIceCandidate(data.candidate).catch(() => {});
    else candidates.push(data.candidate);
  }
}

socket.on("open", () => send({ type: "authenticate", token: session }));
socket.on("message", async raw => {
  const event = JSON.parse(String(raw));
  if (event.type === "ready") send({ type: "voice.join", channelId: room, muted: true, deafened: false });
  if (event.type === "voice.joined") {
    self = event.peerId;
    console.log(`na sala; pedindo /tocar ${query}`);
    const response = await fetch(`${api}/channels/${channel}/commands`, {
      method: "POST",
      headers: { Authorization: `Bearer ${session}`, "Content-Type": "application/json" },
      body: JSON.stringify({ pluginId: plugin, command: "tocar", options: { musica: query } }),
    });
    console.log(`/tocar: ${response.status}`, await response.text());
  }
  if (event.type === "voice.participants" || event.type === "voice.joined") {
    for (const p of event.participants) if (p.peerId !== self && p.user?.plugin) peer(p.peerId);
  }
  if (event.type === "voice.signal") await signal(event.peerId, event.data).catch(error => console.error("sinal:", error.message));
  if (event.type === "message.created" && event.message?.author?.plugin) console.log(`💬 ${event.message.author.name}: ${event.message.content}`);
  if (event.type === "error") console.error("erro:", event.message);
});

setTimeout(() => {
  console.error(`✘ só chegaram ${packets} pacotes em 60 s.`);
  process.exit(1);
}, 60_000);
