//! Messages exchanged over the Room WebSocket. TypeScript bindings are
//! generated into `client/src/protocol/` by `cargo test` (ts-rs).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Role {
    Host,
    Guest,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ParticipantStatus {
    Connected,
    Disconnected,
}

/// Why a Participant's microphone may not be reaching their Track.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MicProblem {
    /// The microphone track ended (device unplugged, permission revoked).
    Ended,
    /// The system muted the microphone track.
    Muted,
    /// The page is in the background; mobile systems often cut the microphone then.
    Hidden,
    /// Seconds of exact digital silence while recording.
    Silent,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ParticipantView {
    /// Fixed name set by the Host; unique in the Room.
    pub name: String,
    pub role: Role,
    pub status: ParticipantStatus,
    /// Coordinator clock minus Participant clock, as measured by the Participant.
    pub clock_offset_ms: Option<f64>,
    pub clock_rtt_ms: Option<f64>,
    /// Some of this Participant's Tracks still have audio pending upload.
    pub syncing: bool,
    pub mic_problem: Option<MicProblem>,
    /// Who muted this Participant (themselves or the Host); `None` when not Muted (ADR-0014).
    /// Their browser silences both the live conversation and their Track while it is set.
    pub muted_by: Option<String>,
    /// This Participant's Camera is on (ADR-0016). Off on every new connection.
    pub camera: bool,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrackView {
    pub participant: String,
    /// 1 for the Track recorded from T; 2, 3… for parts recorded after reconnecting (CU7).
    pub part: u32,
    pub file: String,
    pub bytes: u64,
    /// When this part's first sample was recorded, relative to T (the Sync tone). 0 for part 1.
    pub start_offset_ms: f64,
}

#[derive(Debug, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum ClientMessage {
    Ping {
        client_time: f64,
    },
    ClockOffset {
        offset_ms: f64,
        rtt_ms: f64,
    },
    /// The Participant's microphone status changed; `None` when it is fine again.
    MicStatus {
        problem: Option<MicProblem>,
    },
    /// While recording: `samples` recorded in the current part at Coordinator time `coordinator_time` (ms).
    /// Comparing marks over a long Take shows how far the Participant's audio clock drifts.
    DriftMark {
        take: u32,
        samples: u64,
        coordinator_time: f64,
        /// The clock estimate `coordinator_time` was computed with, to tell clock noise from audio drift.
        clock_offset_ms: f64,
        clock_rtt_ms: f64,
    },
    /// WebRTC signalling for the live conversation (ADR-0005), relayed as is to Participant `to`.
    Signal {
        to: String,
        data: String,
    },
    /// Mutes or unmutes Participant `name` (ADR-0014): oneself, or anyone for the Host.
    Mute {
        name: String,
        muted: bool,
    },
    /// A Chat message (ADR-0015): to the whole Room, or only to Participant `to`.
    Chat {
        to: Option<String>,
        text: String,
    },
    /// Turns one's own Camera on or off (ADR-0016). Nobody else can.
    Camera {
        on: bool,
    },
    /// Host only.
    Record,
    /// Host only.
    Stop,
    /// Host only: closes the Room (CU8), as from the backoffice.
    Close,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum ServerMessage {
    Welcome {
        name: String,
        role: Role,
        /// Frequency of this Participant's audible Sync tone: distinct per Participant, so each
        /// Track shows whose speakers it picked up (calibration tests in one room).
        tone_hz: f64,
        /// STUN and TURN for the live conversation; empty when the Coordinator runs no TURN.
        ice_servers: Vec<IceServer>,
    },
    /// WebRTC signalling from Participant `from` (see `ClientMessage::Signal`).
    Signal {
        from: String,
        data: String,
    },
    /// `coordinator_time` is milliseconds since the Unix epoch.
    Pong {
        client_time: f64,
        coordinator_time: f64,
    },
    Roster {
        participants: Vec<ParticipantView>,
    },
    /// Every Participant inserts the Sync tone and starts its Track at `start_time` (Coordinator clock, ms).
    /// `recorded_ms`: what the stopped Takes before it add up to, for the Room's total time.
    TakeStarted {
        take: u32,
        start_time: f64,
        recorded_ms: f64,
    },
    /// Every Participant ends its Track at `stop_time` (Coordinator clock, ms).
    /// `start_time` and `recorded_ms` (this Take included) let a late arrival show both timers.
    TakeStopped {
        take: u32,
        start_time: f64,
        stop_time: f64,
        recorded_ms: f64,
    },
    /// The same Invitation connected from somewhere else; this connection is closed and must not reconnect.
    Replaced,
    /// A Chat message (ADR-0015), sent to whoever may read it; `time` on the Coordinator clock (ms).
    /// On connecting, the ones still kept arrive again, so a reloaded page shows them.
    Chat {
        from: String,
        to: Option<String>,
        text: String,
        time: f64,
    },
    /// The Host closed the Room (CU8): Invitations have expired, so this connection is closed for good.
    RoomClosed,
    /// Complete Track parts of a Take; `pending` are the Participants who recorded it and still have audio to upload.
    TakeTracks {
        take: u32,
        expected: Vec<String>,
        pending: Vec<String>,
        tracks: Vec<TrackView>,
    },
}

// --- Backoffice (CU1, CU2, CU8, CU9): JSON over HTTP, for signed-in Accounts ---

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InvitationView {
    /// Fixed name, unique in the Room and part of the Track file names.
    pub name: String,
    pub role: Role,
    /// Secret of the personal link `/i/{token}`.
    pub token: String,
    pub status: ParticipantStatus,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RoomView {
    /// `<name>_<date>`: the Room folder and the prefix of every file in it.
    pub id: String,
    /// The slug: lowercase letters, digits and dashes.
    pub name: String,
    /// What the creator typed, to organize their Rooms; the slug for Rooms older than it.
    pub display_name: String,
    /// Creation date, `YYYY-MM-DD` (UTC).
    pub created: String,
    /// Exact creation instant, ms since the Unix epoch, shown in the viewer's local time.
    /// Unknown for Rooms of iteration 0a without Takes.
    pub created_at: Option<f64>,
    pub closed: bool,
    pub recording: bool,
    /// Takes started so far.
    pub takes: u32,
    /// Numbers of the Takes not deleted; deleting a Take never renumbers the others.
    pub take_numbers: Vec<u32>,
    /// Participants with audio not yet uploaded: closing now leaves their Tracks incomplete.
    pub pending: Vec<String>,
    pub invitations: Vec<InvitationView>,
    pub flac: FlacState,
}

/// Delivery conversion of a closed Room to FLAC (CU10), with drift corrected (ADR-0004).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FlacState {
    None,
    Converting,
    Ready,
    Failed,
}

/// Signs in as the initial Admin with `BACKOFFICE_TOKEN`, for a session cookie (ADR-0009, ADR-0011).
#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct SignIn {
    pub token: String,
}

/// Exchanges a Participant's Invitation for a session cookie (ADR-0009).
#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct Join {
    pub invite: String,
}

/// Whose session a cookie holds: the Room id and fixed name that `/ws` and the downloads take in
/// their query. Not secret: the cookie is what proves it.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Session {
    pub room: String,
    pub name: String,
}

#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateRoom {
    /// Free text; the Room's slug is derived from it.
    pub name: String,
    /// Fixed name of the Host, who gets the first Invitation.
    pub host: String,
}

#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateInvitation {
    pub name: String,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BackofficeError {
    /// A Room, Podcast, Episode or Account name with nothing usable in it.
    InvalidName,
    /// Participant names end up in file names: only letters, digits and `-`.
    InvalidParticipantName,
    NameTaken,
    /// A Room holds at most `MAX_PARTICIPANTS`.
    RoomFull,
    /// Stop the Take before closing the Room.
    Recording,
    Closed,
    /// Downloads, FLAC and deleting need a closed Room.
    Open,
    /// A Room cannot be deleted while its files are being converted.
    Converting,
    InvalidEmail,
    EmailTaken,
    /// Another Admin able to sign in must remain.
    LastAdmin,
    /// The enrolment link does not exist, was used or expired.
    InvalidEnrolment,
    /// `PUBLIC_URL` is not set, or too many sign-ins are under way.
    PasskeysUnavailable,
    /// No such Podcast or Episode.
    NotFound,
    /// Publishing needs `PUBLIC_URL` (ADR-0013).
    PublishingUnavailable,
    /// An upload of the wrong type, or too large for its kind.
    InvalidFile,
    /// A required field of a Podcast or Episode is empty or too long.
    InvalidDetails,
    /// The change could not be written to disk.
    NotSaved,
    /// Sending email needs `SMTP_URL` (ADR-0012).
    MailUnavailable,
    /// The mail server did not take the email; the link can still be copied.
    MailFailed,
    /// The email is not the one of that Account.
    WrongEmail,
}

// --- Accounts (ADR-0011) ---

/// What an Account may do across the instance; not to be confused with `Role`, inside a Room.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AccountRole {
    Host,
    Admin,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AccountView {
    pub id: String,
    pub name: String,
    /// Enough to recognise the email (`r•••@gmail.com`); the address itself is not kept (ADR-0012).
    pub email_hint: Option<String>,
    pub role: AccountRole,
    /// The initial Admin, who signs in with `BACKOFFICE_TOKEN`.
    pub initial: bool,
    pub passkeys: u32,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Me {
    pub name: String,
    pub role: AccountRole,
    pub initial: bool,
    /// `PUBLIC_URL` is set, so Podcasts can be published (ADR-0013).
    pub publishing: bool,
    /// `SMTP_URL` is set, so links can be sent by email (ADR-0012).
    pub mail: bool,
}

/// Where to send a link by email; the address is not kept (ADR-0012).
#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct SendInvitation {
    pub email: String,
}

/// An Enrolment link to send: it must be live and the email must be the Account's.
#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct SendEnrolment {
    pub token: String,
    pub email: String,
}

/// Space on the disk that holds `DATA_DIR`, in bytes: Tracks and Episodes fill it without warning.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Disk {
    /// What `DATA_DIR` holds: Rooms, Podcasts and Accounts. The rest of the disk is other software.
    pub used: f64,
    pub free: f64,
    pub total: f64,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct SignInOptions {
    /// The initial Admin still exists, so `BACKOFFICE_TOKEN` works.
    pub token: bool,
    pub passkeys: bool,
    /// `SMTP_URL` is set, so a Sign-in link can be asked for (ADR-0012).
    pub mail: bool,
}

/// Asks for a Sign-in link: the answer is the same whether an Account has that email or not.
#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct RequestSignInLink {
    pub email: String,
}

/// The secret of a Sign-in link, from the fragment of `/backoffice#sign-in={token}`.
#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct UseSignInLink {
    pub token: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct CreateAccount {
    pub name: String,
    pub email: String,
    pub role: AccountRole,
}

/// Secret of the link `/backoffice#enrol={token}`: one use, 72 h.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct EnrolmentLink {
    /// The Account it belongs to, to send the link by email.
    pub account: String,
    pub token: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct StartEnrolment {
    pub token: String,
}

/// A passkey ceremony under way; `options` are the browser's `publicKey` options, as JSON.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct PasskeyChallenge {
    pub ceremony: String,
    #[ts(type = "unknown")]
    pub options: serde_json::Value,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct FinishLogin {
    pub ceremony: String,
    #[ts(type = "unknown")]
    pub credential: webauthn_rs::prelude::PublicKeyCredential,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct FinishRegistration {
    pub ceremony: String,
    #[ts(type = "unknown")]
    pub credential: webauthn_rs::prelude::RegisterPublicKeyCredential,
}

/// Shaped like the browser's `RTCIceServer`.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IceServer {
    pub urls: Vec<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

/// `itunes:type` of a Podcast.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ShowType {
    #[default]
    Episodic,
    Serial,
}

/// `itunes:episodeType` of an Episode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum EpisodeType {
    #[default]
    Full,
    Trailer,
    Bonus,
}

/// What the backoffice edits of a Podcast: everything but its files and its slug.
#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PodcastDetails {
    pub title: String,
    pub description: String,
    /// BCP 47, e.g. `es` or `en-US`.
    pub language: String,
    /// One of Apple's top-level categories.
    pub category: String,
    pub author: String,
    /// `itunes:owner`: public in the feed; Apple writes to it to verify the Podcast.
    pub owner_email: String,
    pub explicit: bool,
    pub show_type: ShowType,
    pub copyright: String,
    /// Feed, pages and files only with a Subscription key; absent in Podcasts saved before it.
    #[serde(default)]
    pub private: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EpisodeDetails {
    pub title: String,
    /// Show notes: basic HTML.
    pub notes: String,
    /// ms since the Unix epoch. None: a draft; in the future: scheduled, in the feed once regenerated after it.
    pub published_at: Option<f64>,
    /// Seconds, read by the browser from the audio.
    pub duration: Option<f64>,
    /// None: the Podcast's.
    pub explicit: Option<bool>,
    pub episode_type: EpisodeType,
    pub season: Option<u32>,
    pub number: Option<u32>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct CreatePodcast {
    pub name: String,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PodcastView {
    pub slug: String,
    pub details: PodcastDetails,
    pub cover: bool,
    pub feed_url: String,
    /// Last time its files were generated, ms since the Unix epoch.
    pub generated_at: Option<f64>,
    /// Its Creator or an Admin; any Account edits it.
    pub can_delete: bool,
    pub episodes: Vec<EpisodeView>,
    pub keys: Vec<SubscriptionKeyView>,
}

/// A Subscription key as the backoffice lists it: never its secret, which is shown once.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SubscriptionKeyView {
    pub id: String,
    /// Who it was given to: a subscriber, an app.
    pub name: String,
    pub created_at: f64,
    /// Since the Coordinator started; None if not used since.
    pub last_used_at: Option<f64>,
    /// Distinct addresses that used it in the last 24 h: many hint at a shared key.
    pub addresses: u32,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct CreateSubscriptionKey {
    pub name: String,
}

/// The feed address with a new key in it: the only time the key is shown.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewSubscriptionKey {
    pub feed_url: String,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EpisodeView {
    pub slug: String,
    pub details: EpisodeDetails,
    /// Size of the mp3; None until it is uploaded.
    pub audio_bytes: Option<f64>,
    pub image: bool,
    pub transcript: bool,
    /// In the feed as last generated.
    pub live: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Result<ClientMessage, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn every_message_parses_from_its_wire_form() {
        assert!(matches!(
            parse(r#"{"type":"camera","on":true}"#),
            Ok(ClientMessage::Camera { on: true })
        ));
        assert!(matches!(
            parse(r#"{"type":"mute","name":"ana","muted":false}"#),
            Ok(ClientMessage::Mute { muted: false, .. })
        ));
        assert!(matches!(
            parse(r#"{"type":"chat","to":null,"text":"hi"}"#),
            Ok(ClientMessage::Chat { to: None, .. })
        ));
        assert!(matches!(
            parse(r#"{"type":"chat","to":"ana","text":"hi"}"#),
            Ok(ClientMessage::Chat { to: Some(_), .. })
        ));
        assert!(matches!(parse(r#"{"type":"record"}"#), Ok(ClientMessage::Record)));
        assert!(matches!(parse(r#"{"type":"stop"}"#), Ok(ClientMessage::Stop)));
        assert!(matches!(parse(r#"{"type":"close"}"#), Ok(ClientMessage::Close)));
        assert!(matches!(
            parse(r#"{"type":"ping","clientTime":1.5}"#),
            Ok(ClientMessage::Ping { .. })
        ));
        assert!(matches!(
            parse(r#"{"type":"clockOffset","offsetMs":-3,"rttMs":20}"#),
            Ok(ClientMessage::ClockOffset { .. })
        ));
        assert!(matches!(
            parse(r#"{"type":"signal","to":"ana","data":"{}"}"#),
            Ok(ClientMessage::Signal { .. })
        ));
        let drift =
            r#"{"type":"driftMark","take":1,"samples":96000,"coordinatorTime":1e12,"clockOffsetMs":0,"clockRttMs":0}"#;
        assert!(matches!(parse(drift), Ok(ClientMessage::DriftMark { .. })));
    }

    #[test]
    fn a_camera_message_needs_a_real_boolean() {
        for bad in [
            r#"{"type":"camera"}"#,
            r#"{"type":"camera","on":null}"#,
            r#"{"type":"camera","on":"true"}"#,
            r#"{"type":"camera","on":1}"#,
            r#"{"type":"camera","on":0}"#,
            r#"{"type":"camera","On":true}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn extra_fields_are_ignored() {
        assert!(matches!(
            parse(r#"{"type":"camera","on":true,"name":"host","extra":[1]}"#),
            Ok(ClientMessage::Camera { on: true })
        ));
    }

    #[test]
    fn a_message_without_a_known_type_is_refused() {
        for bad in [
            "",
            "null",
            "[]",
            "42",
            "\"camera\"",
            "{}",
            r#"{"on":true}"#,
            r#"{"type":null}"#,
            r#"{"type":5}"#,
            r#"{"type":"Camera","on":true}"#,
            r#"{"type":"camera ","on":true}"#,
            r#"{"type":"unknown"}"#,
            r#"{"type":"welcome"}"#,
            r#"{"type":"roster","participants":[]}"#,
            "{\"type\":\"camera\",\"on\":true",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn fields_are_camel_case_on_the_wire() {
        assert!(parse(r#"{"type":"ping","client_time":1}"#).is_err());
        assert!(parse(r#"{"type":"clockOffset","offset_ms":1,"rtt_ms":2}"#).is_err());
        assert!(parse(r#"{"type":"micStatus","problem":"ended"}"#).is_ok());
    }

    #[test]
    fn a_mute_needs_a_name_and_a_boolean() {
        for bad in [
            r#"{"type":"mute","muted":true}"#,
            r#"{"type":"mute","name":"ana"}"#,
            r#"{"type":"mute","name":null,"muted":true}"#,
            r#"{"type":"mute","name":5,"muted":true}"#,
            r#"{"type":"mute","name":"ana","muted":"yes"}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_chat_needs_text_and_a_string_or_null_recipient() {
        assert!(
            parse(r#"{"type":"chat","text":"hi"}"#).is_ok(),
            "a missing `to` is the whole Room"
        );
        for bad in [
            r#"{"type":"chat"}"#,
            r#"{"type":"chat","to":null}"#,
            r#"{"type":"chat","text":null}"#,
            r#"{"type":"chat","text":5}"#,
            r#"{"type":"chat","to":5,"text":"hi"}"#,
            r#"{"type":"chat","to":["ana"],"text":"hi"}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_mic_status_accepts_only_known_problems() {
        for (json, want) in [
            (r#"{"type":"micStatus","problem":"ended"}"#, Some(MicProblem::Ended)),
            (r#"{"type":"micStatus","problem":"muted"}"#, Some(MicProblem::Muted)),
            (r#"{"type":"micStatus","problem":"hidden"}"#, Some(MicProblem::Hidden)),
            (r#"{"type":"micStatus","problem":"silent"}"#, Some(MicProblem::Silent)),
            (r#"{"type":"micStatus","problem":null}"#, None),
            (r#"{"type":"micStatus"}"#, None),
        ] {
            match parse(json) {
                Ok(ClientMessage::MicStatus { problem }) => assert_eq!(problem, want, "{json}"),
                other => panic!("{json}: {other:?}"),
            }
        }
        for bad in [
            r#"{"type":"micStatus","problem":"Ended"}"#,
            r#"{"type":"micStatus","problem":"broken"}"#,
            r#"{"type":"micStatus","problem":0}"#,
            r#"{"type":"micStatus","problem":""}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_drift_mark_refuses_negative_fractional_or_missing_numbers() {
        let mark = |take: &str, samples: &str| {
            parse(&format!(
                r#"{{"type":"driftMark","take":{take},"samples":{samples},"coordinatorTime":1,"clockOffsetMs":0,"clockRttMs":0}}"#
            ))
        };
        assert!(mark("1", "0").is_ok());
        assert!(mark("1", "18446744073709551615").is_ok());
        for (take, samples) in [
            ("-1", "0"),
            ("1.5", "0"),
            ("4294967296", "0"),
            ("1", "-1"),
            ("1", "1.5"),
            ("\"1\"", "0"),
            ("null", "0"),
        ] {
            assert!(mark(take, samples).is_err(), "take={take} samples={samples}");
        }
        assert!(parse(r#"{"type":"driftMark","take":1,"samples":1}"#).is_err());
    }

    #[test]
    fn numbers_that_are_not_finite_are_refused_by_the_parser() {
        for bad in [
            r#"{"type":"ping","clientTime":NaN}"#,
            r#"{"type":"ping","clientTime":Infinity}"#,
            r#"{"type":"ping","clientTime":null}"#,
            r#"{"type":"ping","clientTime":"1"}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        // JSON numbers too big for f64 overflow to infinity rather than being refused.
        assert!(parse(r#"{"type":"ping","clientTime":1e999}"#).is_err());
    }

    #[test]
    fn a_signal_needs_both_strings() {
        assert!(parse(r#"{"type":"signal","to":"ana"}"#).is_err());
        assert!(parse(r#"{"type":"signal","data":"x"}"#).is_err());
        assert!(parse(r#"{"type":"signal","to":"ana","data":{"sdp":"x"}}"#).is_err());
    }

    #[test]
    fn a_text_with_escapes_and_non_ascii_is_kept_as_is() {
        let Ok(ClientMessage::Chat { text, .. }) = parse(r#"{"type":"chat","text":"a\u0000\n\"ñ😀"}"#) else {
            panic!("did not parse");
        };
        assert_eq!(text, "a\0\n\"ñ😀");
    }
}
