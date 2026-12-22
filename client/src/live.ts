// Live conversation (iteration 0c, ADR-0005): a WebRTC mesh where every Participant hears the
// others. The Coordinator only relays the signalling; audio goes browser to browser, or through
// its TURN. It sends the same raw microphone as the Track, so headphones are needed.
// The Camera (ADR-0016) rides the same connections, capped and at a lower priority than the audio.

import type { IceServer } from "./protocol/IceServer.ts";

type Signal = {
  /** Sender's connection, so signals of a connection that was replaced are told apart. */
  id: string;
  description?: RTCSessionDescriptionInit;
  candidate?: RTCIceCandidateInit;
};

type Peer = {
  pc: RTCPeerConnection;
  /** This side's id for the connection, and the other side's once known. */
  id: string;
  remoteId?: string;
  makingOffer: boolean;
  ignoreOffer: boolean;
  audio: HTMLAudioElement;
  audioSender: RTCRtpSender;
  /** The sender of this side's Camera, from the first time it was on with them. */
  videoSender?: RTCRtpSender;
  /** Their Camera, as it arrives; it has no frames while their Camera is off. */
  video?: MediaStream;
  /** Measures what arrives from them, for the signal on their card (ADR-0014). */
  analyser?: AnalyserNode;
};

export type Live = ReturnType<typeof createLive>;

export function createLive(myName: string, send: (to: string, data: string) => void, onChange: () => void) {
  const peers = new Map<string, Peer>();
  /** Remote connection ids we have left behind: their late signals are ignored. */
  const dead = new Set<string>();
  let iceServers: IceServer[] = [];
  let track: MediaStreamTrack | undefined;
  let camera: MediaStreamTrack | undefined;
  /** "Disable video": the others stop sending their Camera to this browser. */
  let receiveVideo = true;
  let connected: string[] = [];
  /** Signals that arrived before we joined: answered once we do, or an offer would wait forever. */
  let early: [string, string][] = [];
  /** Signals are handled one at a time, in order: a candidate needs its description set first. */
  let queue = Promise.resolve();
  /** Only for measuring: playback stays on the audio elements. Created after the page's first click. */
  let meterCtx: AudioContext | undefined;

  function open(name: string): Peer {
    const pc = new RTCPeerConnection({ iceServers });
    // Not Web Audio: browsers only cancel echo, and some only play, WebRTC audio through an element.
    const audio = new Audio();
    audio.autoplay = true;
    const audioSender = pc.addTrack(track!);
    const peer: Peer = { pc, id: crypto.randomUUID(), makingOffer: false, ignoreOffer: false, audio, audioSender };
    peers.set(name, peer);
    const signal = (data: Omit<Signal, "id">) => send(name, JSON.stringify({ id: peer.id, ...data }));
    pc.ontrack = (e) => {
      if (e.track.kind === "video") {
        peer.video = new MediaStream([e.track]);
        onChange();
        return;
      }
      const stream = new MediaStream([e.track]);
      audio.srcObject = stream;
      audio.play().catch(() => {});
      meterCtx ??= new AudioContext();
      meterCtx.resume().catch(() => {});
      peer.analyser?.disconnect();
      peer.analyser = meterCtx.createAnalyser();
      meterCtx.createMediaStreamSource(stream).connect(peer.analyser);
    };
    pc.onicecandidate = (e) => {
      if (e.candidate) signal({ candidate: e.candidate.toJSON() });
    };
    pc.onnegotiationneeded = async () => {
      try {
        peer.makingOffer = true;
        await pc.setLocalDescription();
        signal({ description: pc.localDescription!.toJSON() });
      } catch (e) {
        console.warn(`live ${name}:`, e);
      } finally {
        peer.makingOffer = false;
      }
    };
    pc.onconnectionstatechange = () => {
      if (pc.connectionState === "failed") pc.restartIce();
      onChange();
    };
    if (camera) sendCamera(peer);
    onChange();
    return peer;
  }

  /** Starts or stops sending this side's Camera to one peer. */
  function sendCamera(peer: Peer) {
    if (peer.videoSender) peer.videoSender.replaceTrack(camera ?? null).catch((e) => console.warn("live camera:", e));
    else if (camera) peer.videoSender = peer.pc.addTrack(camera);
    setDirections(peer);
  }

  /**
   * Each video transceiver sends only with the Camera on, and receives only while video is enabled:
   * a change renegotiates, so the other side really stops sending.
   */
  function setDirections({ pc, videoSender }: Peer) {
    for (const tr of pc.getTransceivers()) {
      if (tr.receiver.track.kind !== "video" || tr.currentDirection === "stopped") continue;
      // By sender, not by its track: `replaceTrack` sets that a moment later.
      const send = !!camera && tr.sender === videoSender;
      const direction = send ? (receiveVideo ? "sendrecv" : "sendonly") : receiveVideo ? "recvonly" : "inactive";
      if (tr.direction !== direction) tr.direction = direction;
    }
  }

  /** The audio first: video gives way to it on a busy link, and stays small (ADR-0016). */
  async function setLimits({ audioSender, videoSender }: Peer) {
    const limit = async (sender: RTCRtpSender | undefined, encoding: RTCRtpEncodingParameters) => {
      const params = sender?.getParameters();
      // shortcut: no encodings until negotiated; set again after every negotiation.
      if (!sender || !params?.encodings?.length) return;
      params.encodings = params.encodings.map((e) => ({ ...e, ...encoding }));
      await sender.setParameters(params).catch((e) => console.warn("live limits:", e));
    };
    await limit(audioSender, { priority: "high", networkPriority: "high" });
    await limit(videoSender, { priority: "very-low", networkPriority: "very-low", maxBitrate: 150_000, maxFramerate: 15 });
  }

  function close(name: string) {
    const peer = peers.get(name);
    if (!peer) return;
    if (peer.remoteId) dead.add(peer.remoteId);
    peer.pc.close();
    peer.audio.srcObject = null;
    peer.analyser?.disconnect();
    peer.video = undefined;
    peers.delete(name);
    onChange();
  }

  /** Opens a connection to every other connected Participant, and drops those who left. */
  function sync() {
    if (!track) return;
    for (const name of connected) if (name !== myName && !peers.has(name)) open(name);
    for (const name of [...peers.keys()]) if (!connected.includes(name)) close(name);
  }

  return {
    setIceServers(servers: IceServer[]) {
      iceServers = servers;
    },

    /** Joins the conversation with this microphone, or switches to another one. */
    async setTrack(t: MediaStreamTrack | undefined) {
      track = t;
      for (const { audioSender } of peers.values()) audioSender.replaceTrack(t ?? null);
      sync();
      const pending = early;
      early = [];
      for (const [from, data] of pending) await receive(from, data);
    },

    /** Sends this Camera to everyone, or stops sending it. */
    setCamera(t: MediaStreamTrack | undefined) {
      camera = t;
      for (const peer of peers.values()) sendCamera(peer);
    },

    /** Whether the others send their Camera to this browser ("Disable video"). */
    setReceiveVideo(on: boolean) {
      receiveVideo = on;
      for (const peer of peers.values()) setDirections(peer);
    },

    /** The Camera arriving from `name`, if any has arrived. */
    video: (name: string): MediaStream | undefined => peers.get(name)?.video,

    roster(names: string[]) {
      connected = names;
      sync();
    },

    receive,

    state: (name: string): RTCPeerConnectionState | undefined => peers.get(name)?.pc.connectionState,

    /** Peak of the audio arriving from `name` right now, 0–1; 0 with no live connection. */
    level(name: string): number {
      const analyser = peers.get(name)?.analyser;
      if (!analyser) return 0;
      const buf = new Float32Array(analyser.fftSize);
      analyser.getFloatTimeDomainData(buf);
      return buf.reduce((m, v) => Math.max(m, Math.abs(v)), 0);
    },

    leave() {
      track = undefined;
      camera = undefined;
      early = [];
      for (const name of [...peers.keys()]) close(name);
    },
  };

  function receive(from: string, data: string) {
    // A failed signal must not stall the ones behind it.
    queue = queue.then(() => handle(from, data)).catch((e) => console.warn(`live ${from}:`, e));
    return queue;
  }

  /** Perfect negotiation (W3C WebRTC example): on colliding offers the polite side yields. */
  async function handle(from: string, data: string) {
    if (!track) {
      early = [...early.slice(-200), [from, data]];
      return;
    }
    const msg: Signal = JSON.parse(data);
    if (dead.has(msg.id)) return;
    let peer = peers.get(from);
    // A new connection from them (page reloaded, or they dropped ours): start over.
    if (peer?.remoteId && peer.remoteId !== msg.id) {
      close(from);
      peer = undefined;
    }
    peer ??= open(from);
    peer.remoteId = msg.id;
    const { pc } = peer;
    const polite = myName > from;
    try {
      if (msg.description) {
        const collision = msg.description.type === "offer" && (peer.makingOffer || pc.signalingState !== "stable");
        peer.ignoreOffer = !polite && collision;
        if (peer.ignoreOffer) return;
        await pc.setRemoteDescription(msg.description);
        if (msg.description.type === "offer") {
          // Their offer may bring a video transceiver: answer it as this side wants it.
          setDirections(peer);
          await pc.setLocalDescription();
          send(from, JSON.stringify({ id: peer.id, description: pc.localDescription!.toJSON() }));
        }
        await setLimits(peer);
      } else if (msg.candidate) {
        await pc.addIceCandidate(msg.candidate).catch((e) => {
          if (!peer.ignoreOffer) throw e;
        });
      }
    } catch (e) {
      console.warn(`live ${from}:`, e);
    }
  }
}
