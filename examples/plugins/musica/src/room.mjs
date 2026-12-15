// The plugin as a participant of a noxxie voice room: one WebRTC connection
// to each person, carrying a single Opus track (the music). The apps never
// send the plugin anyone's microphone, so it only sends.
//
// noxxie's rules for a pair of peers: the smaller peerId (plain string
// comparison) makes the first offer; later offers may come from either side,
// and the larger peerId is the "polite" one on a collision. Signals travel as
// `voice.signal` with `{ description: { type, sdp } }` or
// `{ candidate: { candidate, sdpMid, sdpMLineIndex, usernameFragment } }`.

import { MediaStreamTrack, RTCPeerConnection, RTCRtpCodecParameters } from "werift";

/** The same Opus as noxxie's native engine (payload type 111, stereo allowed). */
export function opus() {
  return new RTCRtpCodecParameters({
    mimeType: "audio/opus",
    clockRate: 48000,
    channels: 2,
    payloadType: 111,
    parameters: "minptime=10;useinbandfec=1;stereo=1;sprop-stereo=1",
  });
}

/** The ICE username fragment of a session description. */
export function ufrag(sdp) {
  return /^a=ice-ufrag:(\S+)/m.exec(sdp ?? "")?.[1];
}

/** Whether this side makes the first offer to `peerId`. */
export function offersFirst(self, peerId) {
  return self < peerId;
}

export class Room {
  /**
   * @param {{
   *   channelId: string,
   *   iceServers: object[],
   *   signal: (peerId: string, data: object) => void,
   *   log?: (...args: unknown[]) => void,
   * }} options
   */
  constructor({ channelId, iceServers, signal, log = () => {} }) {
    this.channelId = channelId;
    this.iceServers = iceServers;
    this.signal = signal;
    this.log = log;
    this.self = "";
    /** @type {Map<string, Peer>} */
    this.peers = new Map();
    // One track for every connection: each packet goes to everyone at once.
    this.track = new MediaStreamTrack({ kind: "audio", streamId: "noxxie-plugin-audio" });
  }

  /** Our peerId and the people in the room, from `voice.joined` / `voice.participants`. */
  participants(self, list) {
    this.self = self;
    const others = new Set(list.map(p => p.peerId).filter(id => id !== self));
    for (const [id, peer] of this.peers) {
      if (!others.has(id)) { peer.close(); this.peers.delete(id); }
    }
    for (const id of others) {
      if (!this.peers.has(id)) this.peers.set(id, new Peer(this, id));
    }
    return others.size;
  }

  /** A `voice.signal` from someone in the room. */
  receive(peerId, data) {
    const peer = this.peers.get(peerId);
    if (!peer) return;
    peer.queue = peer.queue.then(() => peer.receive(data)).catch(error => this.log(`sinal de ${peerId} falhou:`, error.message));
  }

  /** Sends an RTP packet of the music to everyone. */
  write(packet) {
    this.track.writeRtp(packet);
  }

  close() {
    for (const peer of this.peers.values()) peer.close();
    this.peers.clear();
  }
}

class Peer {
  constructor(room, id) {
    this.room = room;
    this.id = id;
    this.polite = room.self > id;
    this.makingOffer = false;
    this.candidates = [];
    this.queue = Promise.resolve();
    const pc = new RTCPeerConnection({ iceServers: room.iceServers, codecs: { audio: [opus()], video: [] } });
    this.pc = pc;
    // Added with addTrack, so an offer from the other side reuses it for its
    // first audio line instead of us asking for a second one.
    pc.addTrack(room.track);
    pc.onIceCandidate.subscribe(candidate => {
      if (!candidate) return;
      const json = typeof candidate.toJSON === "function" ? candidate.toJSON() : candidate;
      room.signal(id, { candidate: { ...json, usernameFragment: ufrag(pc.localDescription?.sdp) } });
    });
    pc.connectionStateChange.subscribe(state => room.log(`conexão com ${id}: ${state}`));
    if (offersFirst(room.self, id)) this.queue = this.queue.then(() => this.offer()).catch(error => room.log("oferta falhou:", error.message));
  }

  async offer() {
    this.makingOffer = true;
    try {
      await this.pc.setLocalDescription(await this.pc.createOffer());
      this.send();
    } finally {
      this.makingOffer = false;
    }
  }

  send() {
    const { type, sdp } = this.pc.localDescription;
    this.room.signal(this.id, { description: { type, sdp } });
  }

  async receive(data) {
    if (data.description) {
      const { description } = data;
      const collision = description.type === "offer" && (this.makingOffer || this.pc.signalingState !== "stable");
      if (collision && !this.polite) return;
      if (collision) await this.pc.setLocalDescription({ type: "rollback" });
      if (description.type === "answer" && this.pc.signalingState !== "have-local-offer") return;
      await this.pc.setRemoteDescription(description);
      if (description.type === "offer") {
        await this.pc.setLocalDescription(await this.pc.createAnswer());
        this.send();
      }
      // Candidates of an older description (another ICE username) are dropped.
      const current = ufrag(description.sdp);
      for (const candidate of this.candidates.splice(0)) {
        if (!candidate.usernameFragment || candidate.usernameFragment === current) await this.pc.addIceCandidate(candidate).catch(() => {});
      }
      return;
    }
    if (data.candidate?.candidate) {
      if (!this.pc.remoteDescription) { this.candidates.push(data.candidate); return; }
      await this.pc.addIceCandidate(data.candidate).catch(() => {});
    }
  }

  close() {
    this.pc.close().catch?.(() => {});
  }
}
