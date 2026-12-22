// Message catalog: `en` is the base locale. Add another locale as a `Catalog` (TypeScript then
// reports any missing key) and list it in `catalogs`.
import type { AccountRole } from "./protocol/AccountRole.ts";
import type { ParticipantStatus } from "./protocol/ParticipantStatus.ts";
import type { Role } from "./protocol/Role.ts";

const en = {
  appTitle: "SimplyCaster",
  // Composed lines: templates, so another language can change the order and the separator.
  listSeparator: " · ",
  micProblemEntry: "⚠ {problem}",
  buildInfo: "build {build} UTC",
  noInvitation: "Open the personal link from your invitation to join the Room.",
  hostSignIn: "Sign in to manage Rooms",
  invalidInvitation:
    "This invitation is not valid, or its Room has been closed.",
  roomClosed: "The Host closed the Room. Thank you for recording!",
  whoAmI: "{name} · {role}",
  connecting: "Connecting…",
  reconnecting: "Connection lost. Reconnecting…",
  enableMicrophone: "Enable microphone",
  microphone: "Microphone",
  inputLevel: "Input level",
  micEnded:
    "Your microphone stopped. Choose it again, or reload the page and enable it.",
  micMuted: "The system muted your microphone: nothing is being recorded.",
  micHidden:
    "Keep this page in the foreground while recording: the system may cut the microphone.",
  micSilent: "Your microphone is sending no sound at all.",
  micEndedLabel: "microphone stopped",
  micMutedLabel: "microphone muted",
  micHiddenLabel: "page in background",
  micSilentLabel: "no sound",
  calibrate: "Calibrate latency",
  calibrateHint:
    "Plays a few clicks to measure your audio delay. Use the output you will record with: without headphones, keep the speakers on; with headphones, hold an earpiece against the microphone.",
  calibrating: "Calibrating… keep quiet for a few seconds.",
  latencyCalibrated: "Latency: {ms} ms (calibrated).",
  latencyEstimated: "Latency: {ms} ms (browser estimate, not calibrated).",
  calibrationFailed:
    "The clicks were not heard: using the browser estimate, {ms} ms. Turn the volume up and try again.",
  openedElsewhere:
    "This invitation was opened in another window or device. Reload this page to use it here.",
  useHeadphones:
    "Use headphones: you hear the other Participants live, and without headphones their voices leak into your Track and they hear their own echo.",
  liveConnecting: "live: connecting…",
  liveConnected: "live: you hear each other",
  liveInterrupted: "live: interrupted",
  liveFailed: "live: cannot connect",
  participants: "Participants",
  you: "{name} (you)",
  recording: "Recording",
  noTake: "No Take is being recorded.",
  takeTime: "Take",
  totalTime: "Total",
  yourMicrophone: "Your microphone",
  roleHost: "Host",
  roleGuest: "Guest",
  statusConnected: "connected",
  statusDisconnected: "disconnected",
  statusSyncing: "syncing",
  statusMuted: "muted",
  chat: "Chat",
  chatEmpty: "No messages yet. They are not saved: they go when the Room closes.",
  chatTo: "To",
  chatEveryone: "Everyone",
  chatMessage: "Message",
  chatSend: "Send",
  chatPrivateTo: "→ {name}",
  chatPrivateFrom: "{name} → you",
  chatUnread: "{from}: {text}",
  chatUnreadMore: "(+{count} more)",
  mute: "Mute",
  unmute: "Unmute",
  signalOf: "Signal from {name}",
  startCamera: "Start camera",
  stopCamera: "Stop camera",
  cameraOf: "Camera of {name}",
  cameraError: "Could not open the camera. Allow it for this site and try again. ({error})",
  disableVideo: "Disable video",
  enableVideo: "Enable video",
  youAreMuted: "You are muted: nobody hears you and your Track records silence.",
  hostMutedYou: "{name} muted you: nobody hears you and your Track records silence. Unmute when you are ready.",
  clockOffset: "clock offset {offset} ms (round trip {rtt} ms)",
  clockPending: "measuring clock…",
  micError:
    "Could not open the microphone. Allow it for this site and reload the page. ({error})",
  record: "Record",
  stop: "Stop",
  takeStarting: "Take {take} starts in a moment…",
  takeRecording: "Recording take {take}",
  takeStopped: "Take {take} stopped",
  notReadyToRecord:
    "Take {take} is being recorded: enable your microphone to join it.",
  takeRejoined: "Recording take {take} (continuing after reconnecting)",
  recordingError: "Recording failed. Reload the page to join again. ({error})",
  trackSyncing: "Sending the rest of your Track for take {take}…",
  trackUploaded: "Your Track for take {take} was sent.",
  takeHeading: "Take {take}",
  gatheringRecordings: "Gathering recordings… ({received}/{expected})",
  recordingsGathered: "All recordings gathered.",
  trackEntry: "{file} ({mb} MB)",
  trackPartEntry: "{file} ({mb} MB, starts {seconds} s after the Sync tone)",
  downloadAllZip: "Download all (zip)",
  backofficeTitle: "SimplyCaster backoffice",
  dashboard: "Dashboard",
  podcasts: "Podcasts",
  noPodcasts: "No Podcasts yet.",
  newPodcast: "New Podcast",
  podcastName: "Podcast name",
  createPodcast: "Create Podcast",
  podcastMeta: "{episodes} episodes · {live} in the feed",
  podcastLabel: "Label: {slug}",
  deletePodcast: "Delete",
  deletePodcastConfirm:
    "Delete Podcast {name}, its feed and every Episode for good? Subscribers will find nothing at its address. Copies may stay in the backups until they expire.",
  allPodcasts: "← All Podcasts",
  feed: "Feed",
  feeds: "Feeds",
  publicPage: "Public page",
  podcastPrivate: "Private",
  podcastPrivateHint:
    "Only people with a Subscription key can read the feed, the pages and the audio: for paid subscriptions or a paid app. Directories will not list it.",
  privateFeedHint:
    "This Podcast is private: each subscriber gets their own feed address, with their Subscription key in it.",
  subscriptionKeys: "Subscription keys",
  noKeys: "No Subscription keys yet: nobody can read this Podcast.",
  newKey: "New key",
  keyName: "Given to",
  createKey: "Create key",
  keyCreatedOnce:
    "Send this feed address to {name}. It is shown only now; if it is lost, revoke the key and create another.",
  keyCreated: "created {when}",
  keyNeverUsed: "not used since the server started",
  keyUsed: "last used {when} · {addresses} addresses in 24 h",
  revokeKey: "Revoke",
  revokeKeyConfirm:
    "Revoke the key of {name}? Their feed stops working at once.",
  jsonFeed: "JSON feed",
  regenerateFeed: "Regenerate feed",
  neverGenerated: "Not generated yet.",
  generatedAt:
    "Generated {when}. It is regenerated on every change; regenerate by hand when a scheduled Episode's time comes.",
  podcastMissing: "Apple Podcasts needs: {fields}.",
  podcastDetails: "Podcast details",
  podcastTitle: "Title",
  podcastDescription: "Description",
  podcastLanguage: "Language",
  podcastCategory: "Category",
  podcastAuthor: "Author",
  podcastOwnerEmail: "Owner email",
  podcastOwnerHint:
    "Public in the feed: Apple writes to it to verify the Podcast is yours.",
  podcastType: "Type",
  episodic: "Episodic (newest first)",
  serial: "Serial (in order)",
  podcastCopyright: "Copyright",
  podcastCover: "Cover",
  replaceCover: "Replace the cover",
  artworkHint: "Square JPEG or PNG, from 1400 to 3000 pixels a side.",
  imageUnreadable: "That image cannot be read.",
  imageSize:
    "The image is {width}×{height}: it must be square, from 1400 to 3000 pixels a side.",
  explicit: "Explicit content",
  explicitInherit: "Like the Podcast ({value})",
  yes: "Yes",
  no: "No",
  save: "Save",
  edit: "Edit",
  episodes: "Episodes",
  noEpisodes: "No Episodes yet.",
  newEpisode: "New Episode",
  editEpisode: "Edit Episode",
  createEpisode: "Create Episode",
  deleteEpisode: "Delete",
  deleteEpisodeConfirm:
    "Delete Episode {name} and its audio for good? It leaves the feed now.",
  episodeLive: "in the feed",
  episodeDraft: "draft",
  episodeNoAudio: "no audio",
  episodeScheduled: "scheduled",
  episodePending: "waiting to regenerate",
  episodeTitle: "Title",
  episodeNotes: "Show notes",
  episodeNotesHint:
    'Basic HTML: paragraphs <p>, links <a href="…">, lists <ul>.',
  episodeDate: "Publication date",
  episodeDateHint:
    "Empty: a draft, not in the feed. In the future: scheduled, in the feed once regenerated after that time.",
  episodeType: "Type",
  episodeFull: "Full episode",
  episodeTrailer: "Trailer",
  episodeBonus: "Bonus",
  episodeSeason: "Season",
  episodeNumber: "Number",
  episodeAudio: "Audio (mp3)",
  replaceAudio: "Replace the audio (mp3)",
  episodeImage: "Image (optional)",
  replaceImage: "Replace the image",
  episodeTranscript: "Transcript (optional, VTT or SRT)",
  replaceTranscript: "Replace the transcript",
  uploadedCover: "Current cover",
  uploadedImage: "Current image",
  uploadedTranscript: "Current transcript",
  removeFile: "Remove",
  removeFileConfirm: "Remove this file? The feed will stop including it.",
  cancel: "Cancel",
  openRooms: "Open Rooms",
  noOpenRooms: "No open Rooms.",
  disk: "Disk",
  diskData: "Recordings and podcasts: {used}",
  diskFree: "{free} free of {total} on the server disk",
  diskUsed: "Disk used",
  diskLow:
    "Little space left: a long Take may not fit. Download and delete closed Rooms to free some.",
  roomMeta: "{takes} · {created}",
  accountPasskeys: "{passkeys} passkeys",
  backofficeToken: "Installation token",
  signIn: "Sign in",
  signInPasskey: "Sign in with a passkey",
  signInLinkEmail: "Your email",
  askSignInLink: "Email me a sign-in link",
  signInLinkAsked:
    "If an Account uses that email, a sign-in link is on its way. It works once, for 15 minutes.",
  signInLinkTooMany:
    "Too many sign-in links asked for. Try again in a few minutes.",
  signInLinkTitle: "Sign in",
  signInLinkHint:
    "This link signs you in once. Add a passkey from the Dashboard to sign in faster next time.",
  signInLinkUsed:
    "That sign-in link has expired or was already used. Ask for a new one.",
  passkeysOff: "Passkeys are not available on this server: set PUBLIC_URL.",
  passkeyCancelled:
    "The passkey request was cancelled or timed out. Try again.",
  passkeyRefused: "That passkey was not accepted.",
  enrolTitle: "Set up your access",
  enrolHint:
    "Create a passkey to sign in from now on: your device keeps it, and you unlock it with your fingerprint, face or PIN.",
  enrolButton: "Create passkey",
  account: "Your account",
  addPasskey: "Add a passkey on this device",
  passkeyAdded: "Passkey added.",
  initialAdminName: "Initial Admin",
  initialAdminHint:
    "You signed in with the installation token. Create an Admin with a passkey; once it is registered, delete this Initial Admin to retire the token.",
  accounts: "Accounts",
  newAccount: "New Account",
  accountName: "Name",
  accountEmail: "Email",
  accountRole: "Role",
  createAccount: "Create Account",
  roleAccountHost: "Host",
  roleAccountAdmin: "Admin",
  enrolmentLink: "Send this link to {name}. It works once, for 72 hours:",
  enrolmentLinkLabel: "Enrolment link for {name}",
  newEnrolmentLink: "New link",
  deleteAccount: "Delete",
  deleteAccountConfirm:
    "Delete the Account of {name}? Its Rooms stay, and only an Admin will see them.",
  signOut: "Sign out",
  wrongBackofficeToken: "That token is not right.",
  newRoom: "New Room",
  roomName: "Room name",
  roomLabel: "Label: {slug}",
  hostName: "Host name",
  createRoom: "Create Room",
  nameHint:
    "Name it however helps you organize, for example “My show S01E01 - topic”. The file names use a short label made from it. Participant names get one too: “María José” becomes “maria-jose”.",
  rooms: "Rooms",
  noRooms: "No Rooms yet.",
  refresh: "Refresh",
  roomOpen: "open",
  roomRecording: "recording take {take}",
  roomClosedState: "closed",
  roomTakes: "{takes} takes",
  invitations: "Invitations",
  invitationEntry: "{name} ({role}, {status})",
  invitationLink: "Link for {name}",
  copy: "Copy",
  copied: "Copied",
  sendByEmail: "Send by email",
  sendLinkTo: "Send the link to {name}",
  send: "Send",
  recipientEmail: "Their email",
  mailSent: "Sent to {email}.",
  guestName: "Guest name",
  invite: "Invite",
  closeRoom: "Close Room",
  closeConfirm:
    "Close Room {name}? Its Invitations expire and it cannot be reopened.",
  closePending:
    "{names} still have audio not uploaded: closing now leaves those Tracks incomplete. Close Room {name} anyway?",
  recordWithoutMic:
    "Your microphone is not enabled, so your Track would miss the start of this Take. Record anyway?",
  closeHere:
    "Close the Room? Every Invitation expires and it cannot be reopened.",
  closeHerePending:
    "{names} still have audio not uploaded: closing now leaves those Tracks incomplete. Close the Room anyway?",
  deleteRoom: "Delete Room",
  deleteRoomConfirm:
    "Delete Room {name} and all its recordings for good? This cannot be undone here, and copies may stay in the backups until they expire.",
  takesHeading: "Takes",
  takeEntry: "Take {take}",
  deleteTake: "Delete",
  deleteTakeConfirm:
    "Delete Take {take} of Room {name} and its recordings for good? The other Takes keep their numbers. Copies may stay in the backups until they expire.",
  downloadRoom: "Download (Ogg)",
  convertFlac: "Convert to FLAC",
  convertingFlac: "Converting to FLAC…",
  downloadFlac: "Download (FLAC)",
  flacFailed: "The FLAC conversion failed.",
  flacHint:
    "FLAC opens in any editor: one file per Participant and Take, all as long as the Take, with each clock's drift corrected and silence where audio was lost. Place them all at zero.",
  requestFailed: "Request failed ({status}).",
  errorInvalidName:
    "That name is not valid: it needs some letters or digits.",
  errorInvalidParticipantName:
    "That Participant name is not valid: it needs some letters or digits.",
  errorNameTaken: "That name is already in this Room.",
  errorRoomFull: "A Room holds at most {max} Participants.",
  errorRecording: "A Take is being recorded: stop it before closing the Room.",
  errorClosed: "This Room is closed.",
  errorOpen: "Close the Room first.",
  errorConverting:
    "This Room is being converted to FLAC: wait until it finishes.",
  errorInvalidEmail: "That email address is not valid.",
  errorEmailTaken: "There is already an Account with that email.",
  errorLastAdmin:
    "Another Admin who can sign in must remain. Register a passkey for one first.",
  errorInvalidEnrolment:
    "This link is not valid: it was used already or has expired. Ask an Admin for a new one.",
  errorPasskeysUnavailable: "Passkeys are not available right now.",
  errorNotSaved: "The change could not be saved.",
  errorMailUnavailable:
    "Email is not set up on this instance: copy the link instead.",
  errorMailFailed:
    "The email could not be sent. Copy the link and send it yourself.",
  errorWrongEmail: "That is not the email of this Account.",
  errorNotFound: "It no longer exists: someone may have deleted it.",
  errorPublishingUnavailable: "Publishing needs PUBLIC_URL on this server.",
  errorInvalidFile:
    "That file is not accepted: check its type and size (mp3 up to 500 MB, images up to 10 MB, transcripts up to 5 MB).",
  errorInvalidDetails: "Some field is empty or too long: a title is required.",
};

export type MessageKey = keyof typeof en;
export type Catalog = Record<MessageKey, string>;

const catalogs: Record<string, Catalog> = { en };

/** The first of the browser's languages with a catalog, by full tag or by language; `en` otherwise. */
export function pickLocale(
  languages: readonly string[],
  available: readonly string[],
): string {
  for (const tag of languages) {
    const lower = tag.toLowerCase();
    const match =
      available.find((a) => a === lower) ??
      available.find((a) => a === lower.split("-")[0]);
    if (match) return match;
  }
  return "en";
}

const locale = pickLocale(
  globalThis.navigator?.languages ?? [],
  Object.keys(catalogs),
);

/** Sets the page language, for screen readers and hyphenation. */
export function applyLocale() {
  document.documentElement.lang = locale;
}

export function t(
  key: MessageKey,
  params: Record<string, string | number> = {},
): string {
  return catalogs[locale][key].replace(/\{(\w+)\}/g, (_, p) =>
    String(params[p] ?? `{${p}}`),
  );
}

/** Joins the parts of a composed line with the locale's separator. */
export function list(parts: string[]): string {
  return parts.join(t("listSeparator"));
}

export const ROLE_LABEL: Record<Role, MessageKey> = {
  host: "roleHost",
  guest: "roleGuest",
};
export const ACCOUNT_ROLE_LABEL: Record<AccountRole, MessageKey> = {
  host: "roleAccountHost",
  admin: "roleAccountAdmin",
};
export const STATUS_LABEL: Record<ParticipantStatus, MessageKey> = {
  connected: "statusConnected",
  disconnected: "statusDisconnected",
};
