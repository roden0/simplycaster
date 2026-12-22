import "./styles.css";
import { applyLocale, list, ROLE_LABEL, STATUS_LABEL, t, type MessageKey } from "./i18n.ts";
import { el } from "./dom.ts";
import { estimateOffset, localNow, type ClockSample } from "./clock.ts";
import { createRecorder, type MicState, type Recorder, type WorkerEvent } from "./recorder.ts";
import { createLive, type Live } from "./live.ts";
import { createChat } from "./chat.ts";
import { clockTime, micProblem, parsePendingUploads, partPlan, type PendingUploads } from "./session.ts";
import type { MicProblem } from "./protocol/MicProblem.ts";
import type { ClientMessage } from "./protocol/ClientMessage.ts";
import type { Join } from "./protocol/Join.ts";
import type { Session } from "./protocol/Session.ts";
import type { ServerMessage } from "./protocol/ServerMessage.ts";
import type { ParticipantView } from "./protocol/ParticipantView.ts";
import type { TrackView } from "./protocol/TrackView.ts";

const CLOCK_PINGS = 20;
const CLOCK_PING_GAP_MS = 50;
/** Re-measure the clock offset so the system clock's own drift is not carried along a long Take. */
const CLOCK_RESYNC_MS = 30_000;
/**
 * The estimate uses the fastest ping of the last two bursts: more chances of one that met no
 * queue on the way. Older samples go stale as the clocks drift apart (~30 ppm seen: ~2 ms here).
 */
const CLOCK_WINDOW_MS = 65_000;
// Every 2 s, so a loss of audio is placed within ±1 s when realigning for the FLAC delivery (ADR-0010).
const DRIFT_MARK_MS = 2_000;
const RECONNECT_MS = 2000;
/** When joining a Take after T, the new part starts this long after now. */
const LATE_START_LEAD_MS = 300;
const PENDING_UPLOADS_KEY = "simplycaster.pendingUploads";

const app = document.querySelector<HTMLElement>("#app")!;
const invite = location.pathname.match(/^\/i\/([^/]+)$/)?.[1];

applyLocale();
document.title = t("appTitle");
const brand = el("span", t("appTitle"));
brand.className = "brand";
/** Who this Participant is, once welcomed. */
const who = el("span");
who.className = "who";
const bar = el("header");
bar.className = "bar";
bar.append(brand, who);
document.body.prepend(bar);
document.body.append(el("footer", t("buildInfo", { build: __BUILD_TIME__ })));
const status = app.appendChild(el("p"));
status.setAttribute("role", "status");
status.className = "lead";

/** A titled card of the Room page. */
function card(title: string, ...children: HTMLElement[]): HTMLElement {
  const section = el("section");
  section.className = "card";
  section.append(el("h2", title), ...children);
  return section;
}

// Recording first: the Take is what everyone watches; a microphone problem shows right above it.
const micWarning = el("p");
micWarning.setAttribute("role", "alert");
micWarning.className = "alert";
// Muted is a decision, not a fault: its own line, so a microphone problem does not overwrite it.
const muteNote = el("p");
muteNote.setAttribute("role", "status");
muteNote.className = "alert muted-note";
const takeStatus = el("p", t("noTake"));
takeStatus.setAttribute("role", "status");
takeStatus.className = "take-status";
const takeControls = el("div");
takeControls.className = "actions";
const takeTime = el("dd", clockTime(0));
const totalTime = el("dd", clockTime(0));
const timers = el("dl");
timers.className = "timers";
timers.append(el("dt", t("takeTime")), takeTime, el("dt", t("totalTime")), totalTime);
const recordingCard = card(t("recording"), timers, micWarning, muteNote, takeStatus, takeControls);
recordingCard.classList.add("take");
// Shown before the microphone is enabled: with the live conversation, no headphones means echo in every Track.
const headphonesNote = el("p", t("useHeadphones"));
headphonesNote.className = "alert";
const micRow = el("div");
const meterRow = el("div");
const calibrationRow = el("div");
const micCard = card(t("yourMicrophone"), headphonesNote, micRow, meterRow, calibrationRow);
const rosterList = el("ul");
rosterList.className = "plain roster";
const cameraNote = el("p");
cameraNote.setAttribute("role", "alert");
cameraNote.className = "alert";
const rosterCard = card(t("participants"), cameraNote, rosterList);
rosterCard.classList.add("people");
const takesList = el("div");
takesList.className = "takes";
const room = el("div");
room.className = "room";
room.append(recordingCard, micCard, rosterCard, takesList);
// The Chat (ADR-0015) beside the Room on wide screens, below it on narrow ones.
const chat = createChat({
  send: (msg) => send(msg),
  me: () => myName,
  clockOffsetMs: () => clockOffsetMs ?? 0,
});
const studio = el("div");
studio.className = "studio";
studio.append(room, chat.element);
if (invite) app.append(studio, chat.unreadBar);

/** Coordinator clock minus local clock; known after the first clock sync. */
let clockOffsetMs: number | undefined;
/** Round trip of the ping the offset came from: the offset is wrong by at most half of it. */
let clockRttMs: number | undefined;
let clockSamples: ClockSample[] = [];
let recorder: Recorder | undefined;
let myName = "";
let isHost = false;
/** This Invitation was opened somewhere else, or its Room was closed: never reconnect. */
let ended = false;
/** Frequency of this Participant's audible Sync tone, from the Coordinator. */
let toneHz = 1000;
/** The Take being recorded in the Room, from takeStarted until takeStopped. */
let activeTake: { take: number; startTime: number } | undefined;
/** The last Take, stopped or not, for the take timer; `recordedMs` is what the stopped Takes add up to. */
let timerTake: { startTime: number; stopTime?: number } | undefined;
let recordedMs = 0;
/** Take this browser is recording a part of (0 = none). */
let recordingTake = 0;
let send: (msg: ClientMessage) => void = () => {};
/** `?room=…&name=…` of this Participant's session, for the WebSocket and the Host's downloads. */
let sessionQuery = "";
/** The live conversation (0c), from the welcome message on. */
let live: Live | undefined;
let lastRoster: ParticipantView[] = [];
/** From welcome to the first roster: the Coordinator is replaying the Chat history. */
let catchingUp = false;
/** Who muted this Participant, from the roster (ADR-0014); undefined when not Muted. */
let mutedBy: string | undefined;
/** This Participant's Camera while it is on (ADR-0016). */
let camera: MediaStreamTrack | undefined;
/** Waiting for the camera permission: a second click must not open a second camera. */
let cameraStarting = false;
/** The Room's WebSocket is open: the Camera only goes on, and stays on, while it is (ADR-0016). */
let online = false;
/** One element per Participant, kept across roster renders so the picture does not restart. */
const videos = new Map<string, HTMLVideoElement>();
/** "Disable video" in the Participants card: stop receiving the others' Cameras. Local, never stored. */
let receiveVideo = true;
const videoToggle = el("button");
function showVideoToggle() {
  videoToggle.textContent = t(receiveVideo ? "disableVideo" : "enableVideo");
  if (receiveVideo) delete videoToggle.dataset.state;
  else videoToggle.dataset.state = "cut";
}
showVideoToggle();
videoToggle.onclick = () => {
  receiveVideo = !receiveVideo;
  showVideoToggle();
  live?.setReceiveVideo(receiveVideo);
  renderRoster(lastRoster);
};

if (!invite) {
  status.textContent = t("noInvitation");
  const signIn = el("a", t("hostSignIn"));
  signIn.href = "/backoffice";
  app.appendChild(el("p")).append(signIn);
} else {
  status.textContent = t("connecting");
  const enable = micRow.appendChild(el("button", t("enableMicrophone")));
  enable.className = "primary";
  enable.onclick = () => {
    enable.remove();
    setupMicrophone();
  };
  connect(invite);
}

// --- Room connection and clock sync (CU3) ---

/** Nothing to join: only the reason stays on the page. */
function invalidInvitation() {
  status.textContent = t("invalidInvitation");
  studio.remove();
}

/** Exchanges the Invitation for a session cookie (ADR-0009), then opens the Room's WebSocket with it. */
async function connect(invite: string) {
  let res: Response | undefined;
  try {
    res = await fetch("/api/session", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ invite } satisfies Join),
    });
  } catch {
    // Coordinator unreachable (a redeploy): keep trying, as a dropped socket does.
  }
  if (res?.status === 404) return invalidInvitation();
  if (!res?.ok) {
    status.textContent = t("reconnecting");
    setTimeout(() => connect(invite), RECONNECT_MS);
    return;
  }
  const session: Session = await res.json();
  sessionQuery = `?room=${encodeURIComponent(session.room)}&name=${encodeURIComponent(session.name)}`;
  const proto = location.protocol === "https:" ? "wss" : "ws";
  const ws = new WebSocket(`${proto}://${location.host}/ws${sessionQuery}`);
  // Only while open: send() throws on a socket still connecting. What is skipped is resent anyway:
  // the next drift mark in 2 s, the mic status on open, the live offers with the roster.
  send = (msg) => {
    if (ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify(msg));
  };
  let opened = false;
  /** Pongs still expected from the current burst. */
  let burstLeft = 0;
  const syncClock = () => {
    burstLeft = CLOCK_PINGS;
    for (let i = 0; i < CLOCK_PINGS; i++) {
      setTimeout(() => send({ type: "ping", clientTime: localNow() }), i * CLOCK_PING_GAP_MS);
    }
  };
  let resync: ReturnType<typeof setInterval>;

  ws.onopen = () => {
    opened = true;
    online = true;
    // The Coordinator forgets the microphone status on reconnect: tell it again.
    sentMicProblem = undefined;
    refreshMicProblem();
    syncClock();
    resync = setInterval(syncClock, CLOCK_RESYNC_MS);
  };

  ws.onmessage = (event) => {
    const msg: ServerMessage = JSON.parse(event.data);
    switch (msg.type) {
      case "welcome":
        myName = msg.name;
        catchingUp = true;
        chat.reset();
        status.textContent = "";
        who.textContent = t("whoAmI", { name: msg.name, role: t(ROLE_LABEL[msg.role]) });
        isHost = msg.role === "host";
        toneHz = msg.toneHz;
        live ??= createLive(
          msg.name,
          (to, data) => send({ type: "signal", to, data }),
          () => renderRoster(lastRoster),
        );
        live.setIceServers(msg.iceServers);
        if (recorder) live.setTrack(recorder.micTrack());
        cameraNote.before(videoToggle);
        if (isHost) renderHostControls();
        break;
      case "pong":
        clockSamples.push({ clientSend: msg.clientTime, clientReceive: localNow(), coordinatorTime: msg.coordinatorTime });
        clockSamples = clockSamples.filter((s) => s.clientSend > localNow() - CLOCK_WINDOW_MS);
        if (--burstLeft === 0) {
          const estimate = estimateOffset(clockSamples);
          clockOffsetMs = estimate.offsetMs;
          clockRttMs = estimate.rttMs;
          send({ type: "clockOffset", ...estimate });
          startTrack();
        }
        break;
      case "roster":
        catchingUp = false;
        chat.roster(msg.participants.map((p) => p.name));
        lastRoster = msg.participants;
        mutedBy = msg.participants.find((p) => p.name === myName)?.mutedBy ?? undefined;
        applyMute();
        renderRoster(msg.participants);
        live?.roster(msg.participants.filter((p) => p.status === "connected").map((p) => p.name));
        break;
      case "signal":
        live?.receive(msg.from, msg.data);
        break;
      case "takeStarted":
        activeTake = { take: msg.take, startTime: msg.startTime };
        timerTake = { startTime: msg.startTime };
        recordedMs = msg.recordedMs;
        showTakeState();
        startTrack();
        break;
      case "takeStopped":
        activeTake = undefined;
        timerTake = { startTime: msg.startTime, stopTime: msg.stopTime };
        recordedMs = msg.recordedMs;
        showTakeState();
        // Sent again on every reconnect: only act on the part being recorded.
        if (recordingTake !== msg.take) break;
        recordingTake = 0;
        recorder!.stop(msg.stopTime - clockOffsetMs!);
        takeStatus.textContent = t("takeStopped", { take: msg.take });
        break;
      case "replaced":
        ended = true;
        stopCamera();
        live?.leave();
        status.textContent = t("openedElsewhere");
        break;
      case "chat":
        chat.receive(msg, catchingUp);
        break;
      case "roomClosed":
        ended = true;
        chat.close();
        stopCamera();
        live?.leave();
        takeControls.replaceChildren();
        status.textContent = t("roomClosed");
        break;
      case "takeTracks":
        if (isHost) renderTakeTracks(msg.take, msg.expected, msg.pending, msg.tracks);
        break;
    }
  };

  ws.onclose = () => {
    clearInterval(resync);
    online = false;
    // The Coordinator already shows it off: stop it here too, not sending on while offline.
    stopCamera();
    // The Coordinator rejects unknown invitations before the upgrade, so the socket never opens.
    if (!opened) return invalidInvitation();
    // Reconnecting would only take the Invitation back from the other window, or find it expired.
    if (ended) return;
    status.textContent = t("reconnecting");
    setTimeout(() => connect(invite), RECONNECT_MS);
  };
}

function renderRoster(participants: ParticipantView[]) {
  // Only while it changes something: someone else's Camera is on, or video is already disabled.
  videoToggle.hidden = receiveVideo && !participants.some((p) => p.camera && p.name !== myName);
  // Rebuilt on every change: keep keyboard focus on the button that had it.
  const focused = (document.activeElement as HTMLElement | null)?.dataset.key;
  const shown = new Set<string>();
  rosterList.replaceChildren(
    ...participants.map((p) => {
      const connected = p.status === "connected";
      const clock =
        p.clockOffsetMs === null
          ? t("clockPending")
          : t("clockOffset", { offset: p.clockOffsetMs.toFixed(1), rtt: p.clockRttMs!.toFixed(1) });
      const liveState = p.name === myName ? undefined : live?.state(p.name);
      const liveLabel = liveState && LIVE_LABEL[liveState];
      const state = el("span", t(STATUS_LABEL[p.status]));
      state.className = `badge ${connected ? "on" : "off"}`;
      const head = el("div");
      head.className = "row-head";
      const name = el("strong", p.name === myName ? t("you", { name: p.name }) : p.name);
      const role = el("span", t(ROLE_LABEL[p.role]));
      role.className = "badge";
      head.append(name, role, state);
      if (p.syncing) head.append(Object.assign(el("span", t("statusSyncing")), { className: "badge" }));
      if (p.mutedBy) head.append(Object.assign(el("span", t("statusMuted")), { className: "badge muted" }));
      const item = el("li");
      item.append(head);
      if (connected) {
        // The signal: what arrives live from them, or this microphone for oneself. Filled by drawLevels.
        const meter = el("meter");
        meter.max = 1;
        meter.dataset.level = p.name;
        meter.setAttribute("aria-label", t("signalOf", { name: p.name }));
        item.append(meter);
      }
      const video = connected && p.camera ? cameraOf(p.name) : undefined;
      if (video) {
        item.append(video);
        shown.add(p.name);
      }
      if (p.micProblem) {
        const problem = el("p", t("micProblemEntry", { problem: t(MIC_PROBLEM_LABEL[p.micProblem]) }));
        problem.className = "warn";
        item.append(problem);
      }
      const details = [...(liveLabel ? [t(liveLabel)] : []), ...(connected ? [clock] : [])];
      if (details.length) item.append(Object.assign(el("p", list(details)), { className: "meta" }));
      const controls = el("div");
      controls.className = "actions";
      if (p.name === myName || isHost) {
        const muted = !!p.mutedBy;
        const toggle = el("button", t(muted ? "unmute" : "mute"));
        toggle.dataset.key = `mute:${p.name}`;
        if (muted) toggle.dataset.state = "cut";
        toggle.onclick = () => send({ type: "mute", name: p.name, muted: !muted });
        controls.append(toggle);
      }
      if (p.name === myName) {
        const toggle = el("button", t(camera ? "stopCamera" : "startCamera"));
        toggle.dataset.key = "camera";
        if (camera) toggle.dataset.state = "on";
        toggle.onclick = () => (camera ? stopCamera() : startCamera());
        controls.append(toggle);
      }
      if (controls.children.length) item.append(controls);
      return item;
    }),
  );
  if (focused) rosterList.querySelector<HTMLElement>(`[data-key="${CSS.escape(focused)}"]`)?.focus();
  // A picture no card shows any more (Camera off, Participant gone) lets go of its stream.
  for (const [name, video] of videos) {
    if (shown.has(name)) continue;
    video.srcObject = null;
    videos.delete(name);
  }
}

/** The picture for a card: mine from the camera, mirrored; theirs if it arrives and video is enabled. */
function cameraOf(name: string): HTMLVideoElement | undefined {
  const stream = name === myName ? camera && new MediaStream([camera]) : receiveVideo ? live?.video(name) : undefined;
  if (!stream) return undefined;
  let video = videos.get(name);
  if (!video) {
    video = el("video");
    video.muted = true;
    video.autoplay = true;
    video.playsInline = true;
    video.setAttribute("aria-label", t("cameraOf", { name }));
    if (name === myName) video.classList.add("mirror");
    videos.set(name, video);
  }
  const current = video.srcObject as MediaStream | null;
  if (current?.getTracks()[0] !== stream.getTracks()[0]) video.srcObject = stream;
  // Out of the page (Camera off, video disabled) the browser paused it, and autoplay does not resume.
  if (video.paused) video.play().catch(() => {});
  return video;
}

/** Turns the Camera on (ADR-0016): small and slow, so it never competes with the audio. */
async function startCamera() {
  if (camera || cameraStarting) return;
  cameraStarting = true;
  cameraNote.textContent = "";
  let track: MediaStreamTrack;
  try {
    const stream = await navigator.mediaDevices.getUserMedia({
      video: { width: { ideal: 320 }, height: { ideal: 240 }, frameRate: { ideal: 15, max: 15 } },
    });
    track = stream.getVideoTracks()[0];
  } catch (e) {
    cameraNote.textContent = t("cameraError", { error: (e as Error).name });
    return;
  } finally {
    cameraStarting = false;
  }
  // The Room ended, or the connection dropped, while the browser asked for permission.
  if (ended || !online) {
    track.stop();
    return;
  }
  camera = track;
  camera.onended = () => stopCamera();
  live?.setCamera(camera);
  send({ type: "camera", on: true });
  renderRoster(lastRoster);
}

function stopCamera() {
  if (!camera) return;
  camera.onended = null;
  camera.stop();
  camera = undefined;
  live?.setCamera(undefined);
  send({ type: "camera", on: false });
  renderRoster(lastRoster);
}

/** Fills every card's signal meter; one loop for all, so a new roster needs nothing more. */
(function drawLevels() {
  for (const meter of rosterList.querySelectorAll<HTMLMeterElement>("meter[data-level]")) {
    const name = meter.dataset.level!;
    meter.value = name === myName ? (recorder?.level() ?? 0) : (live?.level(name) ?? 0);
  }
  requestAnimationFrame(drawLevels);
})();

/**
 * Muted (ADR-0014): the microphone track off, so the live conversation and the Track both get
 * silence while the Track keeps its length. Applied again on every roster and microphone change.
 */
function applyMute() {
  const track = recorder?.micTrack();
  if (track) track.enabled = !mutedBy;
  muteNote.textContent = !mutedBy ? "" : mutedBy === myName ? t("youAreMuted") : t("hostMutedYou", { name: mutedBy });
  refreshMicProblem();
}

/** How the live conversation with each other Participant is going. */
const LIVE_LABEL: Partial<Record<RTCPeerConnectionState, MessageKey>> = {
  new: "liveConnecting",
  connecting: "liveConnecting",
  connected: "liveConnected",
  disconnected: "liveInterrupted",
  failed: "liveFailed",
};

// --- Takes (CU4, CU5) ---

let hostButtons: { record: HTMLButtonElement; stop: HTMLButtonElement; close: HTMLButtonElement } | undefined;

function renderHostControls() {
  const record = el("button", t("record"));
  record.className = "record";
  const stop = el("button", t("stop"));
  // Enabling the microphone mid-Take records a late part without the Sync tone: ask first.
  record.onclick = () => {
    if (recorder || confirm(t("recordWithoutMic"))) send({ type: "record" });
  };
  stop.onclick = () => send({ type: "stop" });
  // CU8 from inside the Room, with the same warning as the backoffice.
  const close = el("button", t("closeRoom"));
  close.className = "danger";
  close.onclick = () => {
    if (activeTake) {
      takeStatus.textContent = t("errorRecording");
      return;
    }
    const pending = lastRoster.filter((p) => p.syncing).map((p) => p.name);
    const question = pending.length ? t("closeHerePending", { names: list(pending) }) : t("closeHere");
    if (confirm(question)) send({ type: "close" });
  };
  takeControls.replaceChildren(record, stop, close);
  hostButtons = { record, stop, close };
  showTakeState();
}

/** Marks the Room as recording, and lets the Host press only what applies now. */
function showTakeState() {
  recordingCard.classList.toggle("live", !!activeTake);
  if (!hostButtons) return;
  hostButtons.record.disabled = !!activeTake;
  hostButtons.stop.disabled = !activeTake;
  hostButtons.close.disabled = !!activeTake;
}

/** Starts recording the active Take as soon as microphone and clock are ready (CU4, CU7). */
function startTrack() {
  if (!activeTake || recordingTake === activeTake.take) return;
  const { take, startTime } = activeTake;
  if (!recorder || clockOffsetMs === undefined) {
    takeStatus.textContent = t("notReadyToRecord", { take });
    return;
  }
  // Joining after T (reconnect, CU7): record a new part from now on, without the Sync tone.
  const { localStartMs: localStart, late } = partPlan(startTime, clockOffsetMs, localNow(), LATE_START_LEAD_MS);
  // Unique local name per part; the Coordinator names the files it stores.
  const fileName = `t${String(take).padStart(2, "0")}_${myName}_${Date.now()}.ogg`;
  recorder.start({
    fileName,
    localStartMs: localStart,
    startTime: localStart + clockOffsetMs,
    tone: !late,
    toneHz,
    take,
    invite: invite!,
    clockOffsetMs,
    clockRttMs: clockRttMs!,
  });
  recordingTake = take;
  takeStatus.textContent = t(late ? "takeRejoined" : "takeStarting", { take });
  if (!late) setTimeout(() => (takeStatus.textContent = t("takeRecording", { take })), localStart - localNow());
}

// Both timers read the Coordinator's clock, so everyone in the Room sees the same time.
setInterval(() => {
  if (timerTake) {
    const end = timerTake.stopTime ?? localNow() + (clockOffsetMs ?? 0);
    takeTime.textContent = clockTime(end - timerTake.startTime);
  }
  totalTime.textContent = clockTime(recordedMs);
}, 250);

setInterval(() => {
  const mark = recordingTake && clockOffsetMs !== undefined ? recorder?.driftMark() : undefined;
  if (mark)
    send({
      type: "driftMark",
      take: recordingTake,
      samples: mark.samples,
      coordinatorTime: mark.localMs + clockOffsetMs!,
      clockOffsetMs: clockOffsetMs!,
      clockRttMs: clockRttMs!,
    });
}, DRIFT_MARK_MS);

// --- Keeping the microphone alive ---

const MIC_PROBLEM_LABEL = {
  ended: "micEndedLabel",
  muted: "micMutedLabel",
  hidden: "micHiddenLabel",
  silent: "micSilentLabel",
} as const;
const MIC_PROBLEM_WARNING = {
  ended: "micEnded",
  muted: "micMuted",
  hidden: "micHidden",
  silent: "micSilent",
} as const;

let micState: MicState | undefined;
/** Last status told to the Coordinator; `undefined` forces sending it again. */
let sentMicProblem: MicProblem | null | undefined;

/** Shows the worst current microphone problem here and tells the Coordinator, so the Host sees it too. */
function refreshMicProblem() {
  // Muted silence is chosen: it is not a silent microphone.
  const problem = micProblem(mutedBy && micState ? { ...micState, silent: false } : micState, document.hidden);
  micWarning.textContent = problem ? t(MIC_PROBLEM_WARNING[problem]) : "";
  if (problem === sentMicProblem) return;
  sentMicProblem = problem;
  send({ type: "micStatus", problem });
}

// The screen turning off freezes the page on mobile, and the microphone with it.
// Held for the whole stay in the Room, not just while recording: a screen that turns off
// while waiting is already hidden at T, and a hidden page cannot take the lock.
async function keepAwake() {
  try {
    await navigator.wakeLock?.request("screen");
  } catch {
    // Not supported or refused: recording still works while the screen stays on.
  }
}

document.addEventListener("visibilitychange", () => {
  refreshMicProblem();
  // The system drops the wake lock when the page is hidden; take it again on return.
  if (!document.hidden && recorder) keepAwake();
});

// Uploads not yet confirmed by the Coordinator, so a reloaded page can finish them (CU7).
function pendingUploads(): PendingUploads {
  try {
    return parsePendingUploads(localStorage.getItem(PENDING_UPLOADS_KEY));
  } catch {
    return {}; // storage blocked: nothing to resume
  }
}

function updatePendingUploads(change: (p: PendingUploads) => void) {
  const p = pendingUploads();
  change(p);
  try {
    localStorage.setItem(PENDING_UPLOADS_KEY, JSON.stringify(p));
  } catch {
    // Storage unavailable: resuming after a reload will not work, recording still does.
  }
}

function onRecorderEvent(e: WorkerEvent) {
  if ("uploadStarted" in e) {
    updatePendingUploads((p) => (p[e.uploadStarted] = { uploadUrl: e.uploadUrl, take: e.take, invite: invite! }));
  } else if ("uploaded" in e) {
    updatePendingUploads((p) => delete p[e.fileName]);
    if (recordingTake !== e.uploaded) takeStatus.textContent = t("trackUploaded", { take: e.uploaded });
  } else if ("uploadLost" in e) {
    updatePendingUploads((p) => delete p[e.uploadLost]);
  } else if ("recorded" in e) {
    takeStatus.textContent = t("trackSyncing", { take: e.recorded });
  } else {
    takeStatus.textContent = t("recordingError", { error: e.error });
  }
}

/** Host only: what the Coordinator has gathered for a stopped Take. */
function renderTakeTracks(take: number, expected: string[], pending: string[], tracks: TrackView[]) {
  let section = takesList.querySelector<HTMLElement>(`[data-take="${take}"]`);
  if (!section) {
    section = el("section");
    section.className = "card";
    section.dataset.take = String(take);
    takesList.prepend(section);
  }
  const progress = el(
    "p",
    pending.length > 0
      ? t("gatheringRecordings", { received: expected.length - pending.length, expected: expected.length })
      : t("recordingsGathered"),
  );
  progress.setAttribute("role", "status");
  const list = el("ul");
  list.className = "plain";
  const query = sessionQuery;
  list.append(
    ...tracks.map((tr) => {
      const mb = (tr.bytes / 1e6).toFixed(1);
      const label =
        tr.part === 1
          ? t("trackEntry", { file: tr.file, mb })
          : t("trackPartEntry", { file: tr.file, mb, seconds: (tr.startOffsetMs / 1000).toFixed(3) });
      const link = el("a", label);
      link.href = `/takes/${take}/tracks/${encodeURIComponent(tr.file)}${query}`;
      const item = el("li");
      item.append(link);
      return item;
    }),
  );
  section.replaceChildren(el("h2", t("takeHeading", { take })), progress, list);
  if (tracks.length > 0) {
    const zip = el("a", t("downloadAllZip"));
    zip.className = "button";
    zip.href = `/takes/${take}/zip${query}`;
    section.append(zip);
  }
}

// --- Latency calibration (CU3) ---

let latencyText: HTMLElement | undefined;

function showLatency(failed = false) {
  const { ms, calibrated } = recorder!.latency();
  const key = calibrated ? "latencyCalibrated" : failed ? "calibrationFailed" : "latencyEstimated";
  latencyText!.textContent = t(key, { ms: ms.toFixed(0) });
}

function setupCalibration(rec: Recorder) {
  const button = el("button", t("calibrate"));
  latencyText = el("span");
  latencyText.setAttribute("role", "status");
  button.onclick = async () => {
    // Clicks during a Take would end up in the Track.
    if (recordingTake) return;
    button.disabled = true;
    latencyText!.textContent = t("calibrating");
    const trip = await rec.calibrate();
    button.disabled = false;
    showLatency(trip === undefined);
  };
  const row = el("div");
  row.className = "actions";
  row.append(button, latencyText);
  const hint = el("p", t("calibrateHint"));
  hint.className = "meta";
  calibrationRow.replaceChildren(row, hint);
  showLatency();
}

// --- Microphone choice and input level (CU3) ---

async function setupMicrophone() {
  headphonesNote.remove();
  const label = el("label", t("microphone"));
  label.className = "field";
  const select = el("select");
  label.append(select);
  const meterLabel = el("label", t("inputLevel"));
  meterLabel.className = "field";
  const meter = el("meter");
  meter.min = 0;
  meter.max = 1;
  meter.high = 0.8;
  meterLabel.append(meter);
  micRow.append(label);
  meterRow.append(meterLabel);

  try {
    const rec = await createRecorder(onRecorderEvent, (state) => {
      micState = state;
      refreshMicProblem();
    });
    const current = await rec.openMicrophone();
    const devices = (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === "audioinput");
    select.replaceChildren(
      ...devices.map((d) => {
        const o = el("option", d.label || d.deviceId);
        o.value = d.deviceId;
        o.selected = d.deviceId === current;
        return o;
      }),
    );
    select.onchange = async () => {
      await rec.openMicrophone(select.value);
      applyMute();
      live?.setTrack(rec.micTrack());
      showLatency(); // a new microphone needs a new calibration
    };
    recorder = rec;
    applyMute();
    live?.setTrack(rec.micTrack());
    keepAwake();
    setupCalibration(rec);
    for (const [fileName, p] of Object.entries(pendingUploads())) {
      if (p.invite === invite) rec.resumeUpload(fileName, p.uploadUrl, p.take, p.invite);
    }
    startTrack();
    (function draw() {
      meter.value = rec.level();
      requestAnimationFrame(draw);
    })();
  } catch (e) {
    micRow.append(el("p", t("micError", { error: String(e) })));
  }
}
