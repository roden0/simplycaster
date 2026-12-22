//! A Room and its rules: Invitations, Takes, Track parts and what `room.json` records of them.
//! Tested without a network: messages go out through each Participant's channel.

use std::path::PathBuf;

use tokio::sync::mpsc;

use crate::protocol::{
    BackofficeError, ClientMessage, FlacState, IceServer, InvitationView, ParticipantStatus, ParticipantView, Role,
    RoomView, ServerMessage, TrackView,
};
use crate::room_file::{self, InvitationFile, ParticipantFile, RoomFile, TakeFile};
use crate::{MAX_SIGNAL_BYTES, flac, now_ms, random_token, realign, tus, utc_date};

/// A Room holds the Host and up to four Guests.
pub(crate) const MAX_PARTICIPANTS: usize = 5;
/// Lead time so the TakeStarted message reaches everyone before T.
pub(crate) const START_LEAD_MS: f64 = 1500.0;
/// Lead time so everyone ends the Track at the same Coordinator instant.
pub(crate) const STOP_LEAD_MS: f64 = 500.0;

pub(crate) struct Participant {
    /// Secret of this Participant's Invitation link, `/i/{token}`.
    pub(crate) token: String,
    pub(crate) view: ParticipantView,
    /// Live connection: (connection id, outbound queue). `None` when disconnected.
    pub(crate) conn: Option<(u64, mpsc::UnboundedSender<ServerMessage>)>,
}

impl Participant {
    /// A disconnected Participant with a fresh Invitation token.
    pub(crate) fn new(name: &str, role: Role) -> Self {
        Participant {
            token: random_token(),
            view: ParticipantView {
                name: name.into(),
                role,
                status: ParticipantStatus::Disconnected,
                clock_offset_ms: None,
                clock_rtt_ms: None,
                syncing: false,
                mic_problem: None,
                muted_by: None,
                camera: false,
            },
            conn: None,
        }
    }
}

pub(crate) struct Room {
    /// `<name>_<date>`: the folder name and the prefix of every file in it.
    pub(crate) id: String,
    /// The slug.
    pub(crate) name: String,
    pub(crate) display_name: Option<String>,
    /// Not used as a key yet (ADR-0011).
    pub(crate) uuid: Option<String>,
    /// The Account that created it, which is all a Room knows of Accounts.
    pub(crate) creator: Option<String>,
    pub(crate) created: String,
    pub(crate) created_at: Option<f64>,
    /// Closed Rooms are immutable and their Invitations have expired (CU8, ADR-0002).
    pub(crate) closed: bool,
    pub(crate) flac: FlacState,
    pub(crate) participants: Vec<Participant>,
    pub(crate) next_conn_id: u64,
    pub(crate) recording: bool,
    /// Index = Take number - 1.
    pub(crate) takes: Vec<Take>,
    /// Folder where this Room's Tracks are stored.
    pub(crate) dir: PathBuf,
    pub(crate) uploads: Vec<tus::Upload>,
    /// The last `CHAT_HISTORY` Chat messages, oldest first; only in memory (ADR-0015).
    pub(crate) chat: std::collections::VecDeque<ServerMessage>,
}

/// Chat messages kept in memory for whoever connects (ADR-0015); never written to disk.
const CHAT_HISTORY: usize = 100;
/// Longest Chat message, in characters.
const MAX_CHAT_CHARS: usize = 500;

/// Drift marks received for a part before room.json is written again.
const MARKS_PER_SAVE: usize = 5;

pub(crate) struct Take {
    /// T, the instant of the Sync tone (Coordinator clock, ms).
    pub(crate) start_time: f64,
    pub(crate) stop_time: Option<f64>,
    /// Deleted from the closed Room: its Tracks and FLACs are gone, its number stays taken.
    pub(crate) deleted: bool,
}

impl Room {
    pub(crate) fn new(id: String, name: String, dir: PathBuf) -> Self {
        Room {
            id,
            name,
            display_name: None,
            uuid: None,
            creator: None,
            created: utc_date(now_ms()),
            created_at: Some(now_ms()),
            closed: false,
            flac: FlacState::None,
            participants: Vec::new(),
            next_conn_id: 0,
            recording: false,
            takes: Vec::new(),
            dir,
            uploads: Vec::new(),
            chat: Default::default(),
        }
    }

    /// Creates an Invitation (CU2): a new Participant with its own secret link.
    pub(crate) fn invite(&mut self, name: &str, role: Role) -> Result<(), BackofficeError> {
        if self.closed {
            return Err(BackofficeError::Closed);
        }
        if !valid_name(name) {
            return Err(BackofficeError::InvalidParticipantName);
        }
        if self.participants.iter().any(|p| p.view.name == name) {
            return Err(BackofficeError::NameTaken);
        }
        if self.participants.len() >= MAX_PARTICIPANTS {
            return Err(BackofficeError::RoomFull);
        }
        self.participants.push(Participant::new(name, role));
        self.save_invitations();
        self.broadcast_roster();
        Ok(())
    }

    fn save_invitations(&self) {
        let list: Vec<_> = self
            .participants
            .iter()
            .map(|p| InvitationFile {
                name: p.view.name.clone(),
                role: p.view.role,
                token: p.token.clone(),
            })
            .collect();
        if let Err(e) = room_file::write_invitations(&self.dir, &list) {
            eprintln!("{}: cannot write the Invitations: {e}", self.id);
        }
    }

    /// A Room from its folder after a restart. Open if it was open and its Invitations were saved
    /// (ADR-0007): same links, and a Take being recorded goes on. Otherwise closed, as a closed Room is
    /// never reopened (ADR-0002). Rooms of iteration 0a lack name, date and participants.
    pub(crate) fn load(dir: PathBuf) -> Result<Room, String> {
        let saved = RoomFile::read(&dir)?;
        let invitations = if saved.closed {
            None
        } else {
            room_file::read_invitations(&dir)
        };
        let id = dir.file_name().unwrap().to_string_lossy().into_owned();
        let mut room = Room::new(id.clone(), saved.room.unwrap_or(id), dir);
        room.closed = invitations.is_none();
        room.display_name = saved.display_name;
        room.uuid = saved.uuid;
        room.creator = saved.creator;
        room.created = saved
            .created
            .or_else(|| saved.takes.first().map(|t| utc_date(t.start_time)))
            .unwrap_or_default();
        // Saved since the time was shown; older Rooms only know their date.
        room.created_at = saved.created_at;
        let mut takes = saved.takes;
        takes.sort_by_key(|t| t.take);
        for (i, t) in takes.into_iter().enumerate() {
            let take = i as u32 + 1;
            room.takes.push(Take {
                start_time: t.start_time,
                stop_time: t.stop_time,
                deleted: t.deleted,
            });
            room.uploads
                .extend(t.tracks.into_iter().map(|p| tus::Upload::from_file(take, p)));
        }
        // FLACs are renamed into place only when complete, so all present means converted.
        let flacs = room.flac_files();
        if !flacs.is_empty() && flacs.iter().all(|(_, path)| path.is_file()) {
            room.flac = FlacState::Ready;
        }
        // room.json may lag behind the disk: resume each unfinished part from what the file holds,
        // or a client resuming from the stale offset would write its bytes twice.
        for u in room.uploads.iter_mut().filter(|u| !u.is_complete()) {
            if let Ok(m) = std::fs::metadata(room.dir.join(u.file())) {
                u.offset = m.len();
            }
        }
        if let Some(list) = invitations {
            room.recording = room.takes.last().is_some_and(|t| t.stop_time.is_none());
            for i in list {
                let mut p = Participant::new(&i.name, i.role);
                p.token = i.token;
                room.participants.push(p);
            }
            return Ok(room);
        }
        let mut people = saved.participants.unwrap_or_default();
        for u in &room.uploads {
            if !people.iter().any(|p| p.name == u.participant) {
                // In 0a the Host was always "host".
                let role = if u.participant == "host" {
                    Role::Host
                } else {
                    Role::Guest
                };
                people.push(ParticipantFile {
                    name: u.participant.clone(),
                    role,
                });
            }
        }
        for p in people {
            room.participants.push(Participant::new(&p.name, p.role));
        }
        Ok(room)
    }

    /// Number of the last Take started (0 = none yet).
    pub(crate) fn take_count(&self) -> u32 {
        self.takes.len() as u32
    }

    /// Where the FLAC of a Participant's Track of a Take goes: named like its first part (ADR-0010).
    pub(crate) fn flac_path(&self, take: u32, name: &str) -> PathBuf {
        flac::path(&self.dir, &track_stem(&self.id, take, name, 1))
    }

    /// Zip entry and file of every FLAC of the Room: one per Participant and Take.
    pub(crate) fn flac_files(&self) -> Vec<(String, PathBuf)> {
        (1..=self.take_count())
            .flat_map(|take| self.take_expected(take).into_iter().map(move |name| (take, name)))
            .map(|(take, name)| {
                let path = self.flac_path(take, &name);
                let file = path.file_name().unwrap().to_string_lossy().into_owned();
                (format!("{}/{file}", self.id), path)
            })
            .collect()
    }

    /// How the FLAC delivery builds each Track (ADR-0010): its parts placed from T to the end of the
    /// Take, with silence where audio went missing.
    pub(crate) fn flac_jobs(&self) -> Vec<flac::Job> {
        let mut jobs = Vec::new();
        for take in 1..=self.take_count() {
            let t = &self.takes[take as usize - 1];
            for name in self.take_expected(take) {
                let mut parts: Vec<&tus::Upload> = self
                    .uploads
                    .iter()
                    .filter(|u| u.take == take && u.participant == name)
                    .collect();
                parts.sort_by_key(|u| u.part);
                let planned: Vec<realign::Part> = parts
                    .iter()
                    .map(|u| {
                        let a = u.analysis();
                        realign::Part {
                            start_offset_ms: u.start_time - t.start_time,
                            duration_ms: u.duration_ms,
                            drift_ppm: a.drift_ppm,
                            gaps: a.gaps,
                        }
                    })
                    .collect();
                // A Take without a stop (closed while recording is refused, but 0a Rooms may lack it) ends
                // with its last audio.
                let take_ms = t.stop_time.map(|stop| stop - t.start_time).unwrap_or_else(|| {
                    planned
                        .iter()
                        .map(|p| p.start_offset_ms + p.duration_ms.unwrap_or(0.0))
                        .fold(0.0, f64::max)
                });
                let pieces = realign::plan(&planned, take_ms);
                let drift: Vec<_> = planned.iter().map(|p| p.drift_ppm).collect();
                jobs.push(flac::Job {
                    parts: parts.iter().map(|u| self.dir.join(u.file())).collect(),
                    graph: realign::filter_graph(&drift, &pieces, take_ms),
                    flac: self.flac_path(take, &name),
                });
            }
        }
        jobs
    }

    pub(crate) fn find(&mut self, name: &str) -> Option<&mut Participant> {
        self.participants.iter_mut().find(|p| p.view.name == name)
    }

    /// Audible Sync tone frequency of a Participant: 1000 Hz, 1500 Hz… in Invitation order.
    pub(crate) fn tone_hz(&self, name: &str) -> f64 {
        let i = self.participants.iter().position(|p| p.view.name == name).unwrap_or(0);
        1000.0 + 500.0 * i as f64
    }

    /// A new connection of a Participant: welcomes it and catches it up. A new connection with the same
    /// Invitation replaces the old one (reconnect, CU7); the old one is told and closed, so it does not
    /// linger without updates. Returns the connection id and the Participant's role.
    pub(crate) fn connect(
        &mut self,
        name: &str,
        tx: mpsc::UnboundedSender<ServerMessage>,
        ice_servers: Vec<IceServer>,
    ) -> (u64, Role) {
        self.next_conn_id += 1;
        let conn_id = self.next_conn_id;
        let tone_hz = self.tone_hz(name);
        let p = self.find(name).expect("the Invitation was just found in this Room");
        if let Some((_, old)) = p.conn.replace((conn_id, tx.clone())) {
            let _ = old.send(ServerMessage::Replaced);
        }
        p.view.status = ParticipantStatus::Connected;
        p.view.mic_problem = None;
        p.view.camera = false;
        let role = p.view.role;
        let _ = tx.send(ServerMessage::Welcome {
            name: name.into(),
            role,
            tone_hz,
            ice_servers,
        });
        for msg in self.chat.iter().filter(|m| chat_visible_to(m, name)) {
            let _ = tx.send(msg.clone());
        }
        // Catch up with the current Take (CU7): keep recording in a new part, or stop.
        if let Some(t) = self.takes.last() {
            let (take, recorded_ms, start_time) = (self.take_count(), self.recorded_ms(), t.start_time);
            let _ = tx.send(match t.stop_time {
                None => ServerMessage::TakeStarted {
                    take,
                    start_time,
                    recorded_ms,
                },
                Some(stop_time) => ServerMessage::TakeStopped {
                    take,
                    start_time,
                    stop_time,
                    recorded_ms,
                },
            });
        }
        if role == Role::Host {
            for take in 1..=self.take_count() {
                let _ = tx.send(self.take_tracks_message(take));
            }
        }
        self.broadcast_roster();
        (conn_id, role)
    }

    /// A connection ended. Only marks the Participant disconnected if no newer connection took over.
    pub(crate) fn disconnect(&mut self, name: &str, conn_id: u64) {
        let Some(p) = self.find(name) else { return };
        if p.conn.as_ref().is_some_and(|(id, _)| *id == conn_id) {
            p.conn = None;
            p.view.status = ParticipantStatus::Disconnected;
            p.view.camera = false;
            self.broadcast_roster();
        }
    }

    /// A message from connection `conn_id`. Ignored unless it is the Participant's current connection:
    /// a replaced socket's late message, or one read after disconnecting, must not change anything.
    pub(crate) fn on_message_from(&mut self, conn_id: u64, name: &str, role: Role, msg: ClientMessage) {
        if self.find(name).and_then(|p| p.conn.as_ref()).map(|(id, _)| *id) != Some(conn_id) {
            eprintln!("{} {name}: ignoring a message from a stale connection", self.id);
            return;
        }
        self.on_message(name, role, msg);
    }

    /// What a message from a connected Participant does. `Ping` is answered by the socket itself.
    pub(crate) fn on_message(&mut self, name: &str, role: Role, msg: ClientMessage) {
        match msg {
            ClientMessage::Ping { .. } => {}
            ClientMessage::ClockOffset { offset_ms, rtt_ms } => {
                let Some(p) = self.find(name) else { return };
                p.view.clock_offset_ms = Some(offset_ms);
                p.view.clock_rtt_ms = Some(rtt_ms);
                self.broadcast_roster();
            }
            ClientMessage::MicStatus { problem } => {
                let Some(p) = self.find(name) else { return };
                p.view.mic_problem = problem;
                self.broadcast_roster();
            }
            ClientMessage::Mute { name: target, muted } => {
                if target != name && role != Role::Host {
                    eprintln!("{} {name}: only the Host can mute others", self.id);
                    return;
                }
                let Some(p) = self.find(&target) else { return };
                p.view.muted_by = muted.then(|| name.to_string());
                self.broadcast_roster();
            }
            ClientMessage::Chat { to, text } => {
                // Closed: the Chat is gone (ADR-0015), so nothing new is kept.
                if self.closed {
                    return;
                }
                let text = text.trim();
                let to_ok = to
                    .as_ref()
                    .is_none_or(|to| to != name && self.participants.iter().any(|p| &p.view.name == to));
                if text.is_empty() || text.chars().count() > MAX_CHAT_CHARS || !to_ok {
                    eprintln!("{} {name}: ignoring an invalid Chat message", self.id);
                    return;
                }
                let msg = ServerMessage::Chat {
                    from: name.into(),
                    to,
                    text: text.into(),
                    time: now_ms(),
                };
                for (_, tx) in self
                    .participants
                    .iter()
                    .filter(|p| chat_visible_to(&msg, &p.view.name))
                    .filter_map(|p| p.conn.as_ref())
                {
                    let _ = tx.send(msg.clone());
                }
                if self.chat.len() == CHAT_HISTORY {
                    self.chat.pop_front();
                }
                self.chat.push_back(msg);
            }
            ClientMessage::Camera { on } => {
                let Some(p) = self.find(name) else { return };
                p.view.camera = on;
                self.broadcast_roster();
            }
            ClientMessage::DriftMark {
                take,
                samples,
                coordinator_time,
                clock_offset_ms,
                clock_rtt_ms,
            } => {
                // Marks belong to the part being recorded: the latest one of this Participant.
                if let Some(u) = self
                    .uploads
                    .iter_mut()
                    .rev()
                    .find(|u| u.take == take && u.participant == name)
                {
                    u.drift_marks.push(tus::DriftMark {
                        samples,
                        coordinator_time,
                        clock_offset_ms,
                        clock_rtt_ms,
                    });
                    // Marks live in memory: a restart mid-Take loses at most this many (~2 s apart).
                    if u.drift_marks.len() % MARKS_PER_SAVE == 0 {
                        self.save_metadata();
                    }
                }
            }
            ClientMessage::Signal { to, data } => {
                if data.len() > MAX_SIGNAL_BYTES {
                    eprintln!("{} {name}: ignoring a signal of {} bytes", self.id, data.len());
                    return;
                }
                let peer = self.participants.iter().find(|p| p.view.name == to);
                if let Some((_, tx)) = peer.and_then(|p| p.conn.as_ref()) {
                    let _ = tx.send(ServerMessage::Signal {
                        from: name.into(),
                        data,
                    });
                }
            }
            ClientMessage::Record | ClientMessage::Stop | ClientMessage::Close if role != Role::Host => {
                eprintln!("{} {name}: only the Host can record, stop or close", self.id);
            }
            ClientMessage::Record => self.start_take(),
            ClientMessage::Stop => self.stop_take(),
            // The Host's page warns about pending uploads and refuses while recording, like the backoffice.
            ClientMessage::Close => {
                if let Err(e) = self.close() {
                    eprintln!("{} {name}: cannot close: {e:?}", self.id);
                }
            }
        }
    }

    pub(crate) fn broadcast_roster(&self) {
        self.broadcast(ServerMessage::Roster {
            participants: self.participants.iter().map(|p| p.view.clone()).collect(),
        });
    }

    /// Participants that recorded (part of) a Take, in the order they started.
    pub(crate) fn take_expected(&self, take: u32) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for u in self.uploads.iter().filter(|u| u.take == take) {
            if !names.contains(&u.participant) {
                names.push(u.participant.clone());
            }
        }
        names
    }

    /// Participants with some part of this Take not yet fully uploaded.
    pub(crate) fn take_pending(&self, take: u32) -> Vec<String> {
        let mut names = self.take_expected(take);
        names.retain(|n| {
            self.uploads
                .iter()
                .any(|u| u.take == take && &u.participant == n && !u.is_complete())
        });
        names
    }

    /// Participants with audio of any Take not yet uploaded.
    pub(crate) fn pending(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for n in (1..=self.take_count()).flat_map(|t| self.take_pending(t)) {
            if !names.contains(&n) {
                names.push(n);
            }
        }
        names
    }

    pub(crate) fn take_tracks(&self, take: u32) -> Vec<TrackView> {
        let t = &self.takes[take as usize - 1];
        self.uploads
            .iter()
            .filter(|u| u.take == take && u.is_complete())
            .map(|u| TrackView {
                participant: u.participant.clone(),
                part: u.part,
                file: u.file(),
                bytes: u.offset,
                start_offset_ms: u.start_time - t.start_time,
            })
            .collect()
    }

    pub(crate) fn take_tracks_message(&self, take: u32) -> ServerMessage {
        ServerMessage::TakeTracks {
            take,
            expected: self.take_expected(take),
            pending: self.take_pending(take),
            tracks: self.take_tracks(take),
        }
    }

    /// A Participant is syncing while a stopped Take still has audio of theirs pending upload.
    pub(crate) fn refresh_syncing(&mut self) {
        let stopped = if self.recording {
            self.take_count() - 1
        } else {
            self.take_count()
        };
        let pending: Vec<String> = (1..=stopped).flat_map(|t| self.take_pending(t)).collect();
        for p in &mut self.participants {
            p.view.syncing = pending.contains(&p.view.name);
        }
    }

    pub(crate) fn start_take(&mut self) {
        if self.recording || self.closed {
            return;
        }
        self.recording = true;
        let start_time = now_ms() + START_LEAD_MS;
        self.takes.push(Take {
            start_time,
            stop_time: None,
            deleted: false,
        });
        self.broadcast(ServerMessage::TakeStarted {
            take: self.take_count(),
            start_time,
            recorded_ms: self.recorded_ms(),
        });
    }

    /// How long the stopped Takes last together.
    fn recorded_ms(&self) -> f64 {
        self.takes
            .iter()
            .filter(|t| !t.deleted)
            .filter_map(|t| Some(t.stop_time? - t.start_time))
            .sum()
    }

    pub(crate) fn stop_take(&mut self) {
        if !self.recording {
            return;
        }
        self.recording = false;
        let (take, stop_time) = (self.take_count(), now_ms() + STOP_LEAD_MS);
        self.takes[take as usize - 1].stop_time = Some(stop_time);
        let (start_time, recorded_ms) = (self.takes[take as usize - 1].start_time, self.recorded_ms());
        self.broadcast(ServerMessage::TakeStopped {
            take,
            start_time,
            stop_time,
            recorded_ms,
        });
        self.broadcast_take_tracks(take);
        self.save_metadata();
        self.refresh_syncing();
        self.broadcast_roster();
    }

    /// Closes the Room (CU8): what has not been uploaded stays incomplete, and every Invitation expires.
    pub(crate) fn close(&mut self) -> Result<(), BackofficeError> {
        if self.closed {
            return Err(BackofficeError::Closed);
        }
        // Closing mid-Take would cut every Track short: the Host stops first.
        if self.recording {
            return Err(BackofficeError::Recording);
        }
        self.closed = true;
        self.chat.clear();
        if let Err(e) = room_file::remove_invitations(&self.dir) {
            eprintln!("{}: cannot remove the Invitations: {e}", self.id);
        }
        // Parts left incomplete stop growing now: read what they hold, once.
        for i in 0..self.uploads.len() {
            if !self.uploads[i].is_complete() {
                self.uploads[i].duration_ms = self.uploads[i].read_duration_ms(&self.dir);
            }
        }
        self.save_metadata();
        self.broadcast(ServerMessage::RoomClosed);
        Ok(())
    }

    /// Whether `take` was started and not deleted.
    pub(crate) fn has_take(&self, take: u32) -> bool {
        take >= 1 && self.takes.get(take as usize - 1).is_some_and(|t| !t.deleted)
    }

    /// Deletes a Take of a closed Room: its Tracks and FLACs leave room.json, and the files to remove
    /// are returned, to delete outside the lock. The other Takes keep their numbers.
    pub(crate) fn delete_take(&mut self, take: u32) -> Result<Vec<PathBuf>, BackofficeError> {
        if !self.closed {
            return Err(BackofficeError::Open);
        }
        if self.flac == FlacState::Converting {
            return Err(BackofficeError::Converting);
        }
        let mut files: Vec<PathBuf> = self
            .take_expected(take)
            .iter()
            .map(|name| self.flac_path(take, name))
            .collect();
        files.extend(
            self.uploads
                .iter()
                .filter(|u| u.take == take)
                .map(|u| self.dir.join(u.file())),
        );
        self.uploads.retain(|u| u.take != take);
        self.takes[take as usize - 1].deleted = true;
        if self.flac_files().is_empty() {
            self.flac = FlacState::None;
        }
        self.save_metadata();
        Ok(files)
    }

    pub(crate) fn view(&self) -> RoomView {
        RoomView {
            id: self.id.clone(),
            name: self.name.clone(),
            display_name: self.display_name.clone().unwrap_or_else(|| self.name.clone()),
            created: self.created.clone(),
            created_at: self.created_at,
            closed: self.closed,
            recording: self.recording,
            takes: self.take_count(),
            take_numbers: (1..=self.take_count())
                .filter(|&n| !self.takes[n as usize - 1].deleted)
                .collect(),
            pending: self.pending(),
            flac: self.flac,
            invitations: self
                .participants
                .iter()
                .map(|p| InvitationView {
                    name: p.view.name.clone(),
                    role: p.view.role,
                    token: p.token.clone(),
                    status: p.view.status,
                })
                .collect(),
        }
    }

    /// Writes `room.json` next to the Tracks: what an editor needs to align them.
    // shortcut: rewritten whole on every change; fine for a handful of Takes.
    pub(crate) fn save_metadata(&self) {
        let takes = (1..=self.take_count())
            .map(|take| {
                let t = &self.takes[take as usize - 1];
                let tracks = self
                    .uploads
                    .iter()
                    .filter(|u| u.take == take)
                    .map(|u| u.to_file(t.start_time, self.tone_hz(&u.participant)))
                    .collect();
                TakeFile {
                    take,
                    start_time: t.start_time,
                    stop_time: t.stop_time,
                    tracks,
                    deleted: t.deleted,
                }
            })
            .collect();
        let participants = self
            .participants
            .iter()
            .map(|p| ParticipantFile {
                name: p.view.name.clone(),
                role: p.view.role,
            })
            .collect();
        let file = RoomFile {
            display_name: self.display_name.clone(),
            uuid: self.uuid.clone(),
            creator: self.creator.clone(),
            ..RoomFile::new(
                &self.name,
                &self.created,
                self.created_at,
                self.closed,
                participants,
                takes,
            )
        };
        if let Err(e) = file.write(&self.dir) {
            eprintln!("{}: cannot write room.json: {e}", self.id);
        }
    }

    pub(crate) fn broadcast_take_tracks(&self, take: u32) {
        self.broadcast(self.take_tracks_message(take));
    }

    pub(crate) fn broadcast(&self, msg: ServerMessage) {
        for (_, tx) in self.participants.iter().filter_map(|p| p.conn.as_ref()) {
            let _ = tx.send(msg.clone());
        }
    }
}

/// A Chat message to the whole Room reaches everyone; a private one, only its writer and its reader.
fn chat_visible_to(msg: &ServerMessage, name: &str) -> bool {
    matches!(msg, ServerMessage::Chat { from, to, .. }
        if from == name || to.as_deref().is_none_or(|to| to == name))
}

/// Fixed names end up in file names and URLs: lowercase letters, digits and single `-` between them,
/// starting and ending with a letter or digit ("ana", "maria-jose"; never "-", "a--b" or "-ana").
pub(crate) fn valid_name(name: &str) -> bool {
    let alnum = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    (1..=40).contains(&name.len())
        && name.bytes().all(|c| alnum(c) || c == b'-')
        && name.split('-').all(|word| !word.is_empty())
}

/// File stem of a Track part: `<room>_t01_ana`, then `<room>_t01_ana_p2`… after reconnecting.
pub(crate) fn track_stem(room: &str, take: u32, participant: &str, part: u32) -> String {
    match part {
        1 => format!("{room}_t{take:02}_{participant}"),
        _ => format!("{room}_t{take:02}_{participant}_p{part}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::MicProblem;

    type Inbox = mpsc::UnboundedReceiver<ServerMessage>;

    /// A Room with a Host and Ana, both connected; their inboxes are already drained.
    fn connected_room() -> (Room, Inbox, Inbox) {
        let dir = std::env::temp_dir().join(random_token());
        std::fs::create_dir_all(&dir).unwrap();
        let mut room = Room::new("r_2026-11-06".into(), "r".into(), dir);
        room.invite("host", Role::Host).unwrap();
        room.invite("ana", Role::Guest).unwrap();
        let (host_tx, mut host) = mpsc::unbounded_channel();
        let (ana_tx, mut ana) = mpsc::unbounded_channel();
        room.connect("host", host_tx, vec![]);
        room.connect("ana", ana_tx, vec![]);
        drain(&mut host);
        drain(&mut ana);
        (room, host, ana)
    }

    fn drain(inbox: &mut Inbox) -> Vec<ServerMessage> {
        std::iter::from_fn(|| inbox.try_recv().ok()).collect()
    }

    fn status(room: &Room, name: &str) -> ParticipantStatus {
        room.participants
            .iter()
            .find(|p| p.view.name == name)
            .unwrap()
            .view
            .status
    }

    #[test]
    fn only_the_host_records_and_stops() {
        let (mut room, _host, mut ana) = connected_room();
        room.on_message("ana", Role::Guest, ClientMessage::Record);
        assert!(!room.recording && room.take_count() == 0);
        room.on_message("host", Role::Host, ClientMessage::Record);
        assert!(room.recording);
        assert!(
            drain(&mut ana)
                .iter()
                .any(|m| matches!(m, ServerMessage::TakeStarted { take: 1, .. }))
        );
        room.on_message("ana", Role::Guest, ClientMessage::Stop);
        assert!(room.recording);
        room.on_message("host", Role::Host, ClientMessage::Stop);
        assert!(!room.recording);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn reconnecting_replaces_the_old_connection() {
        let (mut room, _host, mut old) = connected_room();
        let old_id = room.next_conn_id;
        let (tx, mut new) = mpsc::unbounded_channel();
        let (new_id, role) = room.connect("ana", tx, vec![]);
        assert_eq!(role, Role::Guest);
        assert!(drain(&mut old).iter().any(|m| matches!(m, ServerMessage::Replaced)));
        assert!(matches!(drain(&mut new).first(), Some(ServerMessage::Welcome { .. })));
        // The old socket ends after the new one took over: Ana stays connected.
        room.disconnect("ana", old_id);
        assert_eq!(status(&room, "ana"), ParticipantStatus::Connected);
        room.disconnect("ana", new_id);
        assert_eq!(status(&room, "ana"), ParticipantStatus::Disconnected);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn chat_reaches_whoever_may_read_it_now_and_on_connecting() {
        let (mut room, mut host, mut ana) = connected_room();
        room.invite("bea", Role::Guest).unwrap();
        let (bea_tx, mut bea) = mpsc::unbounded_channel();
        room.connect("bea", bea_tx, vec![]);
        drain(&mut host);
        drain(&mut ana);
        drain(&mut bea);
        let chat = |to: Option<&str>, text: &str| ClientMessage::Chat {
            to: to.map(Into::into),
            text: text.into(),
        };
        let texts = |inbox: &mut Inbox| -> Vec<String> {
            drain(inbox)
                .into_iter()
                .filter_map(|m| match m {
                    ServerMessage::Chat { text, .. } => Some(text),
                    _ => None,
                })
                .collect()
        };
        room.on_message("host", Role::Host, chat(None, " hello "));
        room.on_message("host", Role::Host, chat(Some("ana"), "slow down"));
        // Ignored: empty, too long, to oneself, to nobody in the Room.
        room.on_message("ana", Role::Guest, chat(None, "  "));
        room.on_message("ana", Role::Guest, chat(None, &"x".repeat(MAX_CHAT_CHARS + 1)));
        room.on_message("ana", Role::Guest, chat(Some("ana"), "me"));
        room.on_message("ana", Role::Guest, chat(Some("zoe"), "who"));
        assert_eq!(texts(&mut host), ["hello", "slow down"]);
        assert_eq!(texts(&mut ana), ["hello", "slow down"]);
        assert_eq!(texts(&mut bea), ["hello"]);
        // A reloaded page gets what it may read again.
        let (tx, mut again) = mpsc::unbounded_channel();
        room.connect("bea", tx, vec![]);
        assert_eq!(texts(&mut again), ["hello"]);
        // Never past the Room: closing forgets it.
        room.close().unwrap();
        assert!(room.chat.is_empty());
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn only_the_host_mutes_others() {
        let (mut room, _host, _ana) = connected_room();
        let mute = |name: &str, muted| ClientMessage::Mute {
            name: name.into(),
            muted,
        };
        let muted_by = |room: &mut Room, name: &str| room.find(name).unwrap().view.muted_by.clone();
        room.on_message("ana", Role::Guest, mute("host", true));
        assert_eq!(muted_by(&mut room, "host"), None);
        room.on_message("ana", Role::Guest, mute("ana", true));
        assert_eq!(muted_by(&mut room, "ana").as_deref(), Some("ana"));
        room.on_message("host", Role::Host, mute("ana", false));
        assert_eq!(muted_by(&mut room, "ana"), None);
        room.on_message("host", Role::Host, mute("ana", true));
        assert_eq!(muted_by(&mut room, "ana").as_deref(), Some("host"));
        // Kept across a reconnection: the browser applies it again before recording.
        let (tx, _inbox) = mpsc::unbounded_channel();
        room.connect("ana", tx, vec![]);
        assert_eq!(muted_by(&mut room, "ana").as_deref(), Some("host"));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn the_camera_is_ones_own_and_off_on_reconnecting() {
        let (mut room, _host, _ana) = connected_room();
        let camera = |room: &mut Room, name: &str| room.find(name).unwrap().view.camera;
        room.on_message("ana", Role::Guest, ClientMessage::Camera { on: true });
        assert!(camera(&mut room, "ana"));
        assert!(!camera(&mut room, "host"));
        let (tx, _inbox) = mpsc::unbounded_channel();
        room.connect("ana", tx, vec![]);
        assert!(!camera(&mut room, "ana"));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn the_total_adds_up_the_stopped_takes_only() {
        let (mut room, _host, _ana) = connected_room();
        let take = |start_time, stop_time, deleted| Take {
            start_time,
            stop_time,
            deleted,
        };
        room.takes = vec![
            take(1000.0, Some(4000.0), false),
            take(5000.0, Some(6000.0), true),
            take(7000.0, Some(8500.0), false),
            take(9000.0, None, false),
        ];
        assert_eq!(room.recorded_ms(), 4500.0);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_reconnection_mid_take_catches_up_with_it() {
        let (mut room, _host, _ana) = connected_room();
        room.on_message("host", Role::Host, ClientMessage::Record);
        let (tx, mut inbox) = mpsc::unbounded_channel();
        room.connect("ana", tx, vec![]);
        assert!(
            drain(&mut inbox)
                .iter()
                .any(|m| matches!(m, ServerMessage::TakeStarted { take: 1, .. }))
        );
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_drift_mark_goes_to_the_latest_part() {
        let (mut room, _host, _ana) = connected_room();
        room.on_message("host", Role::Host, ClientMessage::Record);
        for part in [1, 2] {
            let saved = format!(
                r#"{{"participant":"ana","part":{part},"file":"p{part}.ogg","complete":false,"bytes":0,
                "startTime":0,"sampleRate":48000}}"#
            );
            room.uploads
                .push(tus::Upload::from_file(1, serde_json::from_str(&saved).unwrap()));
        }
        let mark = ClientMessage::DriftMark {
            take: 1,
            samples: 480_000,
            coordinator_time: 1e12,
            clock_offset_ms: 0.0,
            clock_rtt_ms: 40.0,
        };
        room.on_message("ana", Role::Guest, mark);
        let marks: Vec<_> = room.uploads.iter().map(|u| u.drift_marks.len()).collect();
        assert_eq!(marks, [0, 1]);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn drift_marks_reach_room_json_while_recording() {
        let (mut room, _host, _ana) = connected_room();
        room.on_message("host", Role::Host, ClientMessage::Record);
        let saved = r#"{"participant":"ana","part":1,"file":"p1.ogg","complete":false,"bytes":0,
            "startTime":0,"sampleRate":48000}"#;
        room.uploads
            .push(tus::Upload::from_file(1, serde_json::from_str(saved).unwrap()));
        for i in 0..MARKS_PER_SAVE as u64 {
            let mark = ClientMessage::DriftMark {
                take: 1,
                samples: 96_000 * i,
                coordinator_time: 1e12 + 2000.0 * i as f64,
                clock_offset_ms: 0.0,
                clock_rtt_ms: 40.0,
            };
            room.on_message("ana", Role::Guest, mark);
        }
        let after_restart = Room::load(room.dir.clone()).unwrap();
        assert_eq!(after_restart.uploads[0].drift_marks.len(), MARKS_PER_SAVE);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn only_the_host_closes_the_room_and_not_while_recording() {
        let (mut room, mut host, _ana) = connected_room();
        room.on_message("ana", Role::Guest, ClientMessage::Close);
        assert!(!room.closed);
        room.on_message("host", Role::Host, ClientMessage::Record);
        room.on_message("host", Role::Host, ClientMessage::Close);
        assert!(!room.closed);
        room.on_message("host", Role::Host, ClientMessage::Stop);
        drain(&mut host);
        room.on_message("host", Role::Host, ClientMessage::Close);
        assert!(room.closed);
        assert!(drain(&mut host).iter().any(|m| matches!(m, ServerMessage::RoomClosed)));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn names_safe_for_files() {
        assert!(valid_name("ana"));
        assert!(valid_name("prueba-sync-2"));
        for bad in ["", "Ana", "a b", "../x", "a_b", &"x".repeat(41)] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    /// A Room folder named `id` holding `json` as its room.json.
    fn room_folder(id: &str, json: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(random_token()).join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("room.json"), json).unwrap();
        dir
    }

    fn saved_json(dir: &std::path::Path) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(dir.join("room.json")).unwrap()).unwrap()
    }

    #[test]
    fn a_0a_room_loads_with_what_it_lacks_derived() {
        // 0a saved no name, date nor participants: they come from the folder, the first Take and the parts.
        let dir = room_folder("prueba", include_str!("testdata/room-0a.json"));
        let room = Room::load(dir.clone()).unwrap();
        assert!(room.closed);
        assert_eq!((room.id.as_str(), room.name.as_str()), ("prueba", "prueba"));
        assert_eq!((room.created.as_str(), room.created_at), ("2026-11-04", None));
        let people: Vec<_> = room
            .participants
            .iter()
            .map(|p| (p.view.name.as_str(), p.view.role))
            .collect();
        assert_eq!(people, [("host", Role::Host), ("ana", Role::Guest)]);
        assert_eq!(room.take_count(), 1);
        let parts: Vec<_> = room
            .uploads
            .iter()
            .map(|u| (u.id.as_str(), u.part, u.is_complete()))
            .collect();
        assert_eq!(
            parts,
            [("t01_host", 1, true), ("t01_ana", 1, false), ("t01_ana_p2", 2, true)]
        );
        assert_eq!(room.uploads[0].drift_marks.len(), 1);
        assert_eq!(room.uploads[1].calibrated_round_trip_ms, Some(180.0));

        // Saved again it gains the current fields, and loads the same.
        room.save_metadata();
        let again = Room::load(dir.clone()).unwrap();
        assert_eq!((again.name.as_str(), again.created.as_str()), ("prueba", "2026-11-04"));
        assert_eq!(again.participants.len(), 2);
        assert_eq!(again.uploads.len(), 3);
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_current_room_is_saved_back_unchanged() {
        let original = include_str!("testdata/room-current.json");
        let dir = room_folder("directo_2026-11-05", original);
        let room = Room::load(dir.clone()).unwrap();
        room.save_metadata();
        // Every field survives a load and a save, as the editor reading room.json expects.
        assert_eq!(
            saved_json(&dir),
            serde_json::from_str::<serde_json::Value>(original).unwrap()
        );
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn invitations_are_unique_and_limited() {
        let dir = std::env::temp_dir().join(random_token());
        std::fs::create_dir_all(&dir).unwrap();
        let mut room = Room::new("r_2026-11-05".into(), "r".into(), dir.clone());
        room.invite("host", Role::Host).unwrap();
        assert_eq!(room.invite("host", Role::Guest), Err(BackofficeError::NameTaken));
        for n in ["a", "b", "c", "d"] {
            room.invite(n, Role::Guest).unwrap();
        }
        assert_eq!(room.invite("e", Role::Guest), Err(BackofficeError::RoomFull));
        let tokens: Vec<_> = room.participants.iter().map(|p| &p.token).collect();
        assert!(tokens.iter().all(|t| t.len() == 32) && tokens[0] != tokens[1]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_open_room_survives_a_restart() {
        let (mut room, _host, _ana) = connected_room();
        room.on_message("host", Role::Host, ClientMessage::Record);
        let saved = r#"{"participant":"ana","part":1,"file":"t01_ana.ogg","complete":false,"bytes":3,"startTime":0,"sampleRate":48000}"#;
        room.uploads
            .push(tus::Upload::from_file(1, serde_json::from_str(saved).unwrap()));
        room.save_metadata();
        // More bytes reached the disk after room.json was last written.
        std::fs::write(room.dir.join("t01_ana.ogg"), b"OggS-audio").unwrap();

        let back = Room::load(room.dir.clone()).unwrap();
        assert!(!back.closed && back.recording);
        let tokens = |r: &Room| {
            r.participants
                .iter()
                .map(|p| (p.view.name.clone(), p.token.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(tokens(&back), tokens(&room));
        assert_eq!(back.uploads[0].offset, 10);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn closing_removes_the_invitation_secrets() {
        let (mut room, _host, _ana) = connected_room();
        assert!(room.dir.join("invitations.json").is_file());
        room.close().unwrap();
        assert!(!room.dir.join("invitations.json").exists());
        let back = Room::load(room.dir.clone()).unwrap();
        assert!(back.closed);
        assert!(
            back.participants
                .iter()
                .all(|p| room.participants.iter().all(|q| q.token != p.token))
        );
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn closing_waits_for_the_take_to_stop() {
        let dir = std::env::temp_dir().join(random_token());
        std::fs::create_dir_all(&dir).unwrap();
        let mut room = Room::new("r_2026-11-05".into(), "r".into(), dir.clone());
        room.start_take();
        assert_eq!(room.close(), Err(BackofficeError::Recording));
        room.stop_take();
        room.close().unwrap();
        assert_eq!(room.invite("late", Role::Guest), Err(BackofficeError::Closed));

        // After a restart it comes back closed, from its room.json, even with a half-written leftover.
        assert!(!dir.join("room.json.tmp").exists());
        std::fs::write(dir.join("room.json.tmp"), b"{\"room\":").unwrap();
        let past = Room::load(dir.clone()).unwrap();
        assert!(past.closed);
        assert_eq!((past.name.as_str(), past.take_count()), ("r", 1));
        std::fs::remove_dir_all(dir).unwrap();
    }

    // ---- Edge cases: Camera, Mute, MicStatus, Chat, connections ----

    fn camera(room: &mut Room, name: &str) -> bool {
        room.find(name).unwrap().view.camera
    }

    fn rosters(inbox: &mut Inbox) -> usize {
        drain(inbox)
            .iter()
            .filter(|m| matches!(m, ServerMessage::Roster { .. }))
            .count()
    }

    fn chat_texts(inbox: &mut Inbox) -> Vec<String> {
        drain(inbox)
            .into_iter()
            .filter_map(|m| match m {
                ServerMessage::Chat { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }

    fn say(to: Option<&str>, text: &str) -> ClientMessage {
        ClientMessage::Chat {
            to: to.map(Into::into),
            text: text.into(),
        }
    }

    #[test]
    fn a_camera_change_reaches_everyone_in_the_roster() {
        let (mut room, mut host, mut ana) = connected_room();
        room.on_message("ana", Role::Guest, ClientMessage::Camera { on: true });
        for inbox in [&mut host, &mut ana] {
            let roster = drain(inbox).into_iter().find_map(|m| match m {
                ServerMessage::Roster { participants } => Some(participants),
                _ => None,
            });
            let ana_view = roster.unwrap().into_iter().find(|p| p.name == "ana").unwrap();
            assert!(ana_view.camera);
        }
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn turning_the_camera_off_twice_is_harmless() {
        let (mut room, _host, _ana) = connected_room();
        room.on_message("ana", Role::Guest, ClientMessage::Camera { on: false });
        room.on_message("ana", Role::Guest, ClientMessage::Camera { on: true });
        room.on_message("ana", Role::Guest, ClientMessage::Camera { on: true });
        room.on_message("ana", Role::Guest, ClientMessage::Camera { on: false });
        room.on_message("ana", Role::Guest, ClientMessage::Camera { on: false });
        assert!(!camera(&mut room, "ana"));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn the_host_cannot_turn_on_a_guests_camera() {
        // The message carries no target: the host's `Camera` only ever touches the host.
        let (mut room, _host, _ana) = connected_room();
        room.on_message("host", Role::Host, ClientMessage::Camera { on: true });
        assert!(camera(&mut room, "host"));
        assert!(!camera(&mut room, "ana"));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_camera_message_from_an_unknown_name_changes_nothing() {
        let (mut room, mut host, _ana) = connected_room();
        room.on_message("ghost", Role::Guest, ClientMessage::Camera { on: true });
        assert!(!camera(&mut room, "ana") && !camera(&mut room, "host"));
        assert_eq!(rosters(&mut host), 0);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn the_camera_goes_off_when_the_participant_disconnects() {
        let (mut room, mut host, _ana) = connected_room();
        let ana_conn = room.find("ana").unwrap().conn.as_ref().unwrap().0;
        room.on_message("ana", Role::Guest, ClientMessage::Camera { on: true });
        drain(&mut host);
        room.disconnect("ana", ana_conn);
        assert!(!camera(&mut room, "ana"));
        assert_eq!(rosters(&mut host), 1);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_late_disconnect_of_the_old_connection_keeps_the_new_ones_camera() {
        let (mut room, _host, _ana) = connected_room();
        let old_id = room.find("ana").unwrap().conn.as_ref().unwrap().0;
        let (tx, _new) = mpsc::unbounded_channel();
        room.connect("ana", tx, vec![]);
        room.on_message("ana", Role::Guest, ClientMessage::Camera { on: true });
        room.disconnect("ana", old_id);
        assert!(camera(&mut room, "ana"));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_stale_disconnect_does_not_broadcast() {
        let (mut room, mut host, _ana) = connected_room();
        room.disconnect("ana", 9999);
        room.disconnect("ghost", 1);
        assert_eq!(rosters(&mut host), 0);
        assert_eq!(status(&room, "ana"), ParticipantStatus::Connected);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn disconnecting_twice_is_harmless() {
        let (mut room, mut host, _ana) = connected_room();
        let id = room.find("ana").unwrap().conn.as_ref().unwrap().0;
        room.disconnect("ana", id);
        drain(&mut host);
        room.disconnect("ana", id);
        assert_eq!(rosters(&mut host), 0);
        assert_eq!(status(&room, "ana"), ParticipantStatus::Disconnected);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_replaced_connection_cannot_turn_the_camera_back_on() {
        let (mut room, _host, _ana) = connected_room();
        let old = room.find("ana").unwrap().conn.as_ref().unwrap().0;
        let (tx, _inbox) = mpsc::unbounded_channel();
        let (new, _) = room.connect("ana", tx, vec![]);
        room.on_message_from(old, "ana", Role::Guest, ClientMessage::Camera { on: true });
        assert!(!camera(&mut room, "ana"), "the old socket's late message is ignored");
        room.on_message_from(new, "ana", Role::Guest, ClientMessage::Camera { on: true });
        assert!(camera(&mut room, "ana"));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_disconnected_participant_cannot_turn_the_camera_on() {
        let (mut room, _host, _ana) = connected_room();
        let id = room.find("ana").unwrap().conn.as_ref().unwrap().0;
        room.disconnect("ana", id);
        room.on_message_from(id, "ana", Role::Guest, ClientMessage::Camera { on: true });
        assert!(!camera(&mut room, "ana"), "a Disconnected card must not show a camera");
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_disconnected_participant_cannot_report_a_mic_problem() {
        let (mut room, _host, _ana) = connected_room();
        let id = room.find("ana").unwrap().conn.as_ref().unwrap().0;
        room.disconnect("ana", id);
        room.on_message_from(
            id,
            "ana",
            Role::Guest,
            ClientMessage::MicStatus {
                problem: Some(MicProblem::Ended),
            },
        );
        assert_eq!(room.find("ana").unwrap().view.mic_problem, None);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn the_mic_problem_is_set_cleared_and_forgotten_on_reconnecting() {
        let (mut room, _host, _ana) = connected_room();
        let problem = |room: &mut Room| room.find("ana").unwrap().view.mic_problem;
        room.on_message(
            "ana",
            Role::Guest,
            ClientMessage::MicStatus {
                problem: Some(MicProblem::Muted),
            },
        );
        assert_eq!(problem(&mut room), Some(MicProblem::Muted));
        room.on_message(
            "ana",
            Role::Guest,
            ClientMessage::MicStatus {
                problem: Some(MicProblem::Silent),
            },
        );
        assert_eq!(problem(&mut room), Some(MicProblem::Silent));
        room.on_message("ana", Role::Guest, ClientMessage::MicStatus { problem: None });
        assert_eq!(problem(&mut room), None);
        room.on_message(
            "ana",
            Role::Guest,
            ClientMessage::MicStatus {
                problem: Some(MicProblem::Hidden),
            },
        );
        let (tx, _inbox) = mpsc::unbounded_channel();
        room.connect("ana", tx, vec![]);
        assert_eq!(problem(&mut room), None);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn muting_an_unknown_name_is_ignored_even_for_the_host() {
        let (mut room, mut host, _ana) = connected_room();
        room.on_message(
            "host",
            Role::Host,
            ClientMessage::Mute {
                name: "zoe".into(),
                muted: true,
            },
        );
        room.on_message(
            "host",
            Role::Host,
            ClientMessage::Mute {
                name: "Ana".into(),
                muted: true,
            },
        );
        assert!(room.participants.iter().all(|p| p.view.muted_by.is_none()));
        assert_eq!(rosters(&mut host), 0);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_refused_mute_does_not_broadcast() {
        let (mut room, mut host, _ana) = connected_room();
        room.on_message(
            "ana",
            Role::Guest,
            ClientMessage::Mute {
                name: "host".into(),
                muted: true,
            },
        );
        room.on_message(
            "ana",
            Role::Guest,
            ClientMessage::Mute {
                name: "nobody".into(),
                muted: true,
            },
        );
        assert_eq!(rosters(&mut host), 0);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn the_host_can_mute_and_unmute_themselves() {
        let (mut room, _host, _ana) = connected_room();
        let by = |room: &mut Room| room.find("host").unwrap().view.muted_by.clone();
        room.on_message(
            "host",
            Role::Host,
            ClientMessage::Mute {
                name: "host".into(),
                muted: true,
            },
        );
        assert_eq!(by(&mut room).as_deref(), Some("host"));
        room.on_message(
            "host",
            Role::Host,
            ClientMessage::Mute {
                name: "host".into(),
                muted: false,
            },
        );
        assert_eq!(by(&mut room), None);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn muting_an_already_muted_participant_is_idempotent_and_takes_the_last_author() {
        let (mut room, _host, _ana) = connected_room();
        let by = |room: &mut Room| room.find("ana").unwrap().view.muted_by.clone();
        room.on_message(
            "host",
            Role::Host,
            ClientMessage::Mute {
                name: "ana".into(),
                muted: true,
            },
        );
        room.on_message(
            "host",
            Role::Host,
            ClientMessage::Mute {
                name: "ana".into(),
                muted: true,
            },
        );
        assert_eq!(by(&mut room).as_deref(), Some("host"));
        room.on_message(
            "ana",
            Role::Guest,
            ClientMessage::Mute {
                name: "ana".into(),
                muted: true,
            },
        );
        assert_eq!(by(&mut room).as_deref(), Some("ana"));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn the_mute_survives_a_disconnection() {
        let (mut room, _host, _ana) = connected_room();
        room.on_message(
            "host",
            Role::Host,
            ClientMessage::Mute {
                name: "ana".into(),
                muted: true,
            },
        );
        let id = room.find("ana").unwrap().conn.as_ref().unwrap().0;
        room.disconnect("ana", id);
        assert_eq!(room.find("ana").unwrap().view.muted_by.as_deref(), Some("host"));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_chat_of_exactly_the_limit_goes_through_and_one_more_does_not() {
        let (mut room, mut host, mut ana) = connected_room();
        room.on_message("ana", Role::Guest, say(None, &"x".repeat(MAX_CHAT_CHARS)));
        room.on_message("ana", Role::Guest, say(None, &"x".repeat(MAX_CHAT_CHARS + 1)));
        assert_eq!(chat_texts(&mut host).len(), 1);
        assert_eq!(chat_texts(&mut ana).len(), 1);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn the_chat_limit_counts_characters_not_bytes() {
        let (mut room, mut host, _ana) = connected_room();
        room.on_message("ana", Role::Guest, say(None, &"ñ".repeat(MAX_CHAT_CHARS)));
        room.on_message("ana", Role::Guest, say(None, &"😀".repeat(MAX_CHAT_CHARS + 1)));
        let got = chat_texts(&mut host);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].chars().count(), MAX_CHAT_CHARS);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn padding_does_not_count_against_the_chat_limit() {
        let (mut room, mut host, _ana) = connected_room();
        let padded = format!("  \n{}\t ", "x".repeat(MAX_CHAT_CHARS));
        room.on_message("ana", Role::Guest, say(None, &padded));
        assert_eq!(chat_texts(&mut host), ["x".repeat(MAX_CHAT_CHARS)]);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_chat_keeps_inner_line_breaks_and_unicode_whitespace_only_text_is_empty() {
        let (mut room, mut host, _ana) = connected_room();
        room.on_message("ana", Role::Guest, say(None, "a\nb"));
        room.on_message("ana", Role::Guest, say(None, "\u{00a0}\u{2003}\n"));
        room.on_message("ana", Role::Guest, say(None, ""));
        assert_eq!(chat_texts(&mut host), ["a\nb"]);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_private_chat_needs_the_exact_name_of_someone_in_the_room() {
        let (mut room, mut host, _ana) = connected_room();
        room.on_message("ana", Role::Guest, say(Some("Host"), "case"));
        room.on_message("ana", Role::Guest, say(Some(""), "empty"));
        room.on_message("ana", Role::Guest, say(Some(" host"), "space"));
        assert!(chat_texts(&mut host).is_empty());
        assert!(room.chat.is_empty());
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_private_chat_to_someone_offline_is_read_when_they_come_back_and_by_nobody_else() {
        let (mut room, mut host, _ana) = connected_room();
        room.invite("bea", Role::Guest).unwrap();
        room.on_message("host", Role::Host, say(Some("bea"), "welcome"));
        room.on_message("host", Role::Host, say(None, "all"));
        drain(&mut host);
        let (tx, mut bea) = mpsc::unbounded_channel();
        room.connect("bea", tx, vec![]);
        assert_eq!(chat_texts(&mut bea), ["welcome", "all"]);
        // Ana was online for "all" only; reconnecting must not show her Bea's private line.
        let (tx, mut ana) = mpsc::unbounded_channel();
        room.connect("ana", tx, vec![]);
        assert_eq!(chat_texts(&mut ana), ["all"]);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn the_chat_history_keeps_the_last_hundred_in_order() {
        let (mut room, _host, _ana) = connected_room();
        for i in 0..(CHAT_HISTORY + 5) {
            room.on_message("host", Role::Host, say(None, &format!("m{i}")));
        }
        assert_eq!(room.chat.len(), CHAT_HISTORY);
        let (tx, mut again) = mpsc::unbounded_channel();
        room.connect("ana", tx, vec![]);
        let got = chat_texts(&mut again);
        assert_eq!(got.len(), CHAT_HISTORY);
        assert_eq!((got[0].as_str(), got[CHAT_HISTORY - 1].as_str()), ("m5", "m104"));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn nothing_is_kept_when_chatting_in_a_closed_room() {
        let (mut room, _host, _ana) = connected_room();
        room.close().unwrap();
        room.on_message("ana", Role::Guest, say(None, "late"));
        assert!(room.chat.is_empty());
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_chat_is_stamped_with_its_writer_not_with_what_the_message_claims() {
        let (mut room, mut host, _ana) = connected_room();
        room.on_message("ana", Role::Guest, say(None, "hi"));
        let from = drain(&mut host).into_iter().find_map(|m| match m {
            ServerMessage::Chat { from, .. } => Some(from),
            _ => None,
        });
        assert_eq!(from.as_deref(), Some("ana"));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_dropped_receiver_does_not_break_broadcasting() {
        let (mut room, mut host, ana) = connected_room();
        drop(ana);
        room.on_message("host", Role::Host, say(None, "anyone?"));
        room.on_message("host", Role::Host, ClientMessage::Record);
        assert_eq!(chat_texts(&mut host), ["anyone?"]);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_reconnection_sends_welcome_first_and_the_new_id_is_higher() {
        let (mut room, _host, mut old) = connected_room();
        let before = room.next_conn_id;
        let (tx, mut new) = mpsc::unbounded_channel();
        let (id, _) = room.connect("ana", tx, vec![]);
        assert_eq!(id, before + 1);
        assert!(matches!(drain(&mut new).first(), Some(ServerMessage::Welcome { .. })));
        let old_msgs = drain(&mut old);
        assert_eq!(
            old_msgs.iter().filter(|m| matches!(m, ServerMessage::Replaced)).count(),
            1
        );
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn connecting_over_a_dead_connection_does_not_panic() {
        let (mut room, _host, old) = connected_room();
        drop(old);
        let (tx, _new) = mpsc::unbounded_channel();
        room.connect("ana", tx, vec![]);
        assert_eq!(status(&room, "ana"), ParticipantStatus::Connected);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_host_reconnecting_gets_the_tracks_of_every_take_a_guest_does_not() {
        let (mut room, _host, _ana) = connected_room();
        for _ in 0..2 {
            room.on_message("host", Role::Host, ClientMessage::Record);
            room.on_message("host", Role::Host, ClientMessage::Stop);
        }
        let count = |room: &mut Room, name: &str| {
            let (tx, mut inbox) = mpsc::unbounded_channel();
            room.connect(name, tx, vec![]);
            drain(&mut inbox)
                .iter()
                .filter(|m| matches!(m, ServerMessage::TakeTracks { .. }))
                .count()
        };
        assert_eq!(count(&mut room, "host"), 2);
        assert_eq!(count(&mut room, "ana"), 0);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn record_twice_makes_one_take_and_stop_without_recording_does_nothing() {
        let (mut room, mut host, _ana) = connected_room();
        room.on_message("host", Role::Host, ClientMessage::Stop);
        assert!(drain(&mut host).is_empty());
        room.on_message("host", Role::Host, ClientMessage::Record);
        room.on_message("host", Role::Host, ClientMessage::Record);
        assert_eq!(room.take_count(), 1);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_closed_room_does_not_start_takes_and_cannot_be_closed_twice() {
        let (mut room, _host, _ana) = connected_room();
        room.close().unwrap();
        room.on_message("host", Role::Host, ClientMessage::Record);
        assert!(!room.recording && room.take_count() == 0);
        assert_eq!(room.close(), Err(BackofficeError::Closed));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_signal_at_the_limit_is_relayed_and_one_byte_more_is_not() {
        let (mut room, _host, mut ana) = connected_room();
        let signal = |len| ClientMessage::Signal {
            to: "ana".into(),
            data: "s".repeat(len),
        };
        room.on_message("host", Role::Host, signal(MAX_SIGNAL_BYTES));
        room.on_message("host", Role::Host, signal(MAX_SIGNAL_BYTES + 1));
        let got = drain(&mut ana);
        assert_eq!(
            got.iter().filter(|m| matches!(m, ServerMessage::Signal { .. })).count(),
            1
        );
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_signal_to_nobody_or_to_someone_offline_is_dropped_quietly() {
        let (mut room, _host, _ana) = connected_room();
        room.invite("bea", Role::Guest).unwrap();
        for to in ["bea", "zoe", ""] {
            room.on_message(
                "host",
                Role::Host,
                ClientMessage::Signal {
                    to: to.into(),
                    data: "x".into(),
                },
            );
        }
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_drift_mark_for_an_unknown_take_or_another_participant_is_dropped() {
        let (mut room, _host, _ana) = connected_room();
        room.on_message("host", Role::Host, ClientMessage::Record);
        let saved = r#"{"participant":"ana","part":1,"file":"p1.ogg","complete":false,"bytes":0,
            "startTime":0,"sampleRate":48000}"#;
        room.uploads
            .push(tus::Upload::from_file(1, serde_json::from_str(saved).unwrap()));
        let mark = |take| ClientMessage::DriftMark {
            take,
            samples: 1,
            coordinator_time: 1.0,
            clock_offset_ms: 0.0,
            clock_rtt_ms: 0.0,
        };
        room.on_message("ana", Role::Guest, mark(2));
        room.on_message("ana", Role::Guest, mark(0));
        room.on_message("host", Role::Host, mark(1));
        assert!(room.uploads[0].drift_marks.is_empty());
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_clock_offset_from_an_unknown_name_is_ignored() {
        let (mut room, mut host, _ana) = connected_room();
        room.on_message(
            "ghost",
            Role::Guest,
            ClientMessage::ClockOffset {
                offset_ms: 1.0,
                rtt_ms: 2.0,
            },
        );
        assert_eq!(rosters(&mut host), 0);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn name_validation_at_the_boundaries() {
        assert!(valid_name(&"x".repeat(40)));
        assert!(valid_name("0"));
        assert!(valid_name("a-1"));
        for bad in [
            " ", "ana ", "ñ", "ana\n", "a.b", "a/b", "ANA", "é", "\0", "-", "--", "-ana", "ana-", "a--b",
        ] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn track_stems_number_parts_after_the_first() {
        assert_eq!(track_stem("r_2026-11-06", 1, "ana", 1), "r_2026-11-06_t01_ana");
        assert_eq!(track_stem("r", 12, "ana", 2), "r_t12_ana_p2");
        assert_eq!(track_stem("r", 100, "ana", 1), "r_t100_ana");
        assert_eq!(track_stem("r", 1, "ana", 0), "r_t01_ana_p0");
    }

    #[test]
    fn has_take_rejects_zero_unknown_and_deleted() {
        let (mut room, _host, _ana) = connected_room();
        room.on_message("host", Role::Host, ClientMessage::Record);
        assert!(room.has_take(1));
        assert!(!room.has_take(0) && !room.has_take(2) && !room.has_take(u32::MAX));
        room.takes[0].deleted = true;
        assert!(!room.has_take(1));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_take_cannot_be_deleted_from_an_open_room() {
        let (mut room, _host, _ana) = connected_room();
        room.on_message("host", Role::Host, ClientMessage::Record);
        room.on_message("host", Role::Host, ClientMessage::Stop);
        assert_eq!(room.delete_take(1), Err(BackofficeError::Open));
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn the_sync_tone_follows_invitation_order_and_defaults_for_strangers() {
        let (room, _host, _ana) = connected_room();
        assert_eq!((room.tone_hz("host"), room.tone_hz("ana")), (1000.0, 1500.0));
        assert_eq!(room.tone_hz("zoe"), 1000.0);
        std::fs::remove_dir_all(&room.dir).unwrap();
    }

    #[test]
    fn a_room_that_is_full_still_refuses_after_a_participant_is_disconnected() {
        let dir = std::env::temp_dir().join(random_token());
        std::fs::create_dir_all(&dir).unwrap();
        let mut room = Room::new("r_2026-11-05".into(), "r".into(), dir.clone());
        for n in ["a", "b", "c", "d", "e"] {
            room.invite(n, Role::Guest).unwrap();
        }
        assert_eq!(room.invite("f", Role::Guest), Err(BackofficeError::RoomFull));
        assert_eq!(
            room.invite("A", Role::Guest),
            Err(BackofficeError::InvalidParticipantName)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
