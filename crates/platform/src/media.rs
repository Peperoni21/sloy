//! What is playing, from whichever app plays it.
use crate::image::{self, Pixels};
use crate::Post;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::Instant;
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::*;

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

#[derive(Clone, Debug)]
pub struct Track {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    /// Seconds at the moment `at`.
    pub position: f64,
    pub duration: f64,
    pub at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    /// How many apps offer something to play.
    pub sources: usize,
}
impl Track {
    pub fn now(&self) -> f64 {
        let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && (&self.app, &self.title, &self.artist, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek, self.sources)
                == (&o.app, &o.title, &o.artist, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek, o.sources)
            && (self.now() - o.now()).abs() < 1.5
    }
}

use smooth_core::media::{cycle, valid, Selection, Target};

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Sessions,
    Changed,
    Song(u64),
    List(bool),
    Select(Selection),
    Other,
    Press(Target, Button),
    Seek(Target, f64),
    Preview(u64, Button),
    Metadata(Target, String, String),
    Cover(Target, Arc<Pixels>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub selection: Selection,
    pub target: Option<Target>,
    pub players: Vec<Player>,
    pub track: Option<Track>,
    pub rejected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// Window previews need only the transport state, even for players that are not current.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub key: u64,
    pub title: String,
    pub app: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

struct Transport {
    key: u64,
    app: String,
    session: Session,
    playback: Option<i64>,
    properties: Option<i64>,
    timeline: Option<i64>,
    revision: u64,
    song: (String, String, Option<Arc<Pixels>>),
    detailed: bool,
    requested: bool,
}

impl Transport {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Self {
        let app = session.SourceAppUserModelId().map(|s| s.to_string()).unwrap_or_default();
        let send = tx.clone();
        let playback = session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = send.send(Cmd::Changed);
                Ok(())
            }))
            .ok();
        Self { key, app, session, playback, properties: None, timeline: None, revision: 0, song: Default::default(), detailed: false, requested: false }
    }
    fn target(&self) -> Target {
        Target(self.key, self.revision)
    }
    fn invalidate(&mut self) {
        self.revision += 1;
        self.song = Default::default();
        self.requested = false;
    }
    fn watch(&mut self, current: bool, list: bool, tx: &Sender<Cmd>, images: &Sender<(Target, AgileReference<IRandomAccessStreamReference>)>) {
        let s = &self.session;
        if current && self.timeline.is_none() {
            let send = tx.clone();
            self.timeline = s
                .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = send.send(Cmd::Changed);
                    Ok(())
                }))
                .ok();
        } else if !current {
            if let Some(t) = self.timeline.take() {
                let _ = s.RemoveTimelinePropertiesChanged(t);
            }
        }
        if !current && !list {
            if let Some(t) = self.properties.take() {
                let _ = s.RemoveMediaPropertiesChanged(t);
            }
            if self.requested {
                self.invalidate();
            }
            self.detailed = false;
            return;
        }
        if self.properties.is_none() {
            let send = tx.clone();
            let key = self.key;
            self.properties = s
                .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = send.send(Cmd::Song(key));
                    Ok(())
                }))
                .ok();
        }
        if current != self.detailed {
            self.detailed = current;
            self.invalidate();
        }
        if self.requested {
            return;
        }
        let target = self.target();
        let send = tx.clone();
        let images = images.clone();
        self.requested = self
            .session
            .TryGetMediaPropertiesAsync()
            .and_then(|op| {
                op.when(move |result| {
                    if let Ok(p) = result {
                        let title = p.Title().map(|v| v.to_string()).unwrap_or_default();
                        let artist = p.Artist().map(|v| v.to_string()).unwrap_or_default();
                        let _ = send.send(Cmd::Metadata(target, title, artist));
                        if current {
                            if let Ok(image) = p.Thumbnail().and_then(|r| AgileReference::new(&r)) {
                                let _ = images.send((target, image));
                            }
                        }
                    }
                })
            })
            .is_ok();
    }
    fn state(&self) -> Player {
        let info = self.session.GetPlaybackInfo().ok();
        let playing = info.as_ref().and_then(|i| i.PlaybackStatus().ok()) == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
        let c = info.and_then(|i| i.Controls().ok());
        Player {
            key: self.key,
            app: self.app.clone(),
            title: self.song.0.clone(),
            playing,
            can_play_pause: c.as_ref().is_some_and(|c| c.IsPlayPauseToggleEnabled().unwrap_or(false) || if playing { c.IsPauseEnabled() } else { c.IsPlayEnabled() }.unwrap_or(false)),
            can_prev: c.as_ref().is_some_and(|c| c.IsPreviousEnabled().unwrap_or(false)),
            can_next: c.is_some_and(|c| c.IsNextEnabled().unwrap_or(false)),
        }
    }
    fn press(&self, cmd: &Cmd) -> Result<bool> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        let op = match *cmd {
            Cmd::Seek(_, t) if t.is_finite() && t >= 0. && c.IsPlaybackPositionEnabled()? => s.TryChangePlaybackPositionAsync((t * TICKS) as i64)?,
            Cmd::Press(_, button) | Cmd::Preview(_, button) => match button {
                Button::Previous if c.IsPreviousEnabled()? => s.TrySkipPreviousAsync()?,
                Button::Next if c.IsNextEnabled()? => s.TrySkipNextAsync()?,
                Button::Pause if playing && c.IsPauseEnabled()? => s.TryPauseAsync()?,
                Button::Play if !playing && c.IsPlayEnabled()? => s.TryPlayAsync()?,
                Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => s.TryTogglePlayPauseAsync()?,
                _ => return Ok(false),
            },
            _ => return Ok(false),
        };
        let (send, recv) = channel();
        op.when(move |r| {
            let _ = send.send(r.unwrap_or(false));
        })?;
        Ok(recv.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(false))
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        if let Some(t) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(t);
        }
        if let Some(t) = self.properties {
            let _ = self.session.RemoveMediaPropertiesChanged(t);
        }
        if let Some(t) = self.timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(t);
        }
    }
}

const TICKS: f64 = 1e7;

fn cover(r: &IRandomAccessStreamReference) -> Option<Pixels> {
    let s = r.OpenReadAsync().ok()?.join().ok()?;
    let n = s.Size().ok()?;
    if n == 0 || n > 20_000_000 {
        return None;
    }
    let rd = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    rd.LoadAsync(n as u32).ok()?.join().ok()?;
    let mut b = vec![0u8; n as usize];
    rd.ReadBytes(&mut b).ok()?;
    image::decode(&b, 400).ok()
}

fn read(s: &Session, song: &(String, String, Option<Arc<Pixels>>), sources: usize) -> Result<Track> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let t = s.GetTimelineProperties().ok();
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let end = t.as_ref().and_then(|v| Some((v.EndTime().ok()?.Duration as f64 - v.StartTime().ok()?.Duration as f64) / TICKS)).unwrap_or_default();
    let position = t.as_ref().and_then(|v| v.Position().ok()).map_or(0., |p| p.Duration as f64 / TICKS);
    // The position is as old as its timestamp says.
    let stamp = t.and_then(|v| v.LastUpdatedTime().ok()).map_or(0., |v| v.UniversalTime as f64 / TICKS - 11_644_473_600.0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    Ok(Track {
        app: s.SourceAppUserModelId()?.to_string(),
        title: song.0.clone(),
        artist: song.1.clone(),
        cover: song.2.clone(),
        playing,
        position: (position + age).max(0.0),
        duration: end.max(0.0),
        at: Instant::now(),
        can_next: c.IsNextEnabled()?,
        can_prev: c.IsPreviousEnabled()?,
        can_seek: c.IsPlaybackPositionEnabled()? && end > 0.0,
        sources,
    })
}

fn sessions(manager: &Manager) -> Result<Vec<Session>> {
    let list = manager.GetSessions()?;
    (0..list.Size()?).map(|i| list.GetAt(i)).collect()
}

pub fn start(post: Post<Snapshot>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("media", move || {
        let Ok(m) = Manager::RequestAsync().and_then(|a| a.join()) else { return };
        let send = own.clone();
        let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let send = own.clone();
        let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let (images, requests) = channel::<(Target, AgileReference<IRandomAccessStreamReference>)>();
        let send = own.clone();
        crate::util::thread("album art", move || {
            while let Ok((target, image)) = requests.recv() {
                if let Some(pixels) = image.resolve().ok().and_then(|r| cover(&r)) {
                    let _ = send.send(Cmd::Cover(target, Arc::new(pixels)));
                }
            }
        });
        let mut transports: Vec<Transport> = vec![];
        let mut sequence = 0;
        let mut list = false;
        let mut selection = Selection::Auto;
        let mut last = Snapshot::default();
        let _ = own.send(Cmd::Sessions);
        while let Ok(mut cmd) = rx.recv() {
            while cmd == Cmd::Changed {
                if let Ok(c) = rx.try_recv() {
                    cmd = c;
                } else {
                    break;
                }
            }
            let action = matches!(cmd, Cmd::Press(..) | Cmd::Seek(..) | Cmd::Preview(..) | Cmd::Select(_) | Cmd::Other);
            if action || cmd == Cmd::Sessions || cmd == Cmd::List(true) {
                let Ok(all) = sessions(&m) else {
                    if action {
                        post(Snapshot { rejected: true, ..last.clone() });
                    }
                    continue;
                };
                let mut old = std::mem::take(&mut transports);
                for s in all {
                    if let Some(i) = old.iter().position(|t| t.session == s) {
                        transports.push(old.swap_remove(i));
                    } else {
                        sequence += 1;
                        transports.push(Transport::new(sequence, s, &own));
                    }
                }
            }
            let keys: Vec<_> = transports.iter().map(|p| p.key).collect();
            let current = if action || cmd == Cmd::Sessions || cmd == Cmd::List(true) {
                m.GetCurrentSession().ok().and_then(|s| transports.iter().find(|t| t.session == s).map(|p| p.key))
            } else {
                last.target.map(|t| t.0)
            };
            let mut rejected = false;
            match &cmd {
                Cmd::List(on) => list = *on,
                Cmd::Select(Selection::Selected(k)) if !keys.contains(k) => rejected = true,
                Cmd::Select(mode) => selection = *mode,
                Cmd::Other => {
                    if let Some(k) = cycle(&keys, last.target.map(|t| t.0)) {
                        selection = Selection::Selected(k);
                    }
                }
                Cmd::Song(k) => {
                    if let Some(t) = transports.iter_mut().find(|p| p.key == *k) {
                        t.invalidate();
                    }
                }
                Cmd::Metadata(target, title, artist) => {
                    let Some(t) = transports.iter_mut().find(|p| p.target() == *target) else { continue };
                    t.song.0 = title.clone();
                    t.song.1 = artist.clone();
                }
                Cmd::Cover(target, image) => {
                    let Some(t) = transports.iter_mut().find(|p| p.target() == *target && p.detailed) else { continue };
                    t.song.2 = Some(image.clone());
                }
                _ => {}
            }
            let chosen = selection.resolve(&keys, current);
            for t in &mut transports {
                t.watch(Some(t.key) == chosen, list, &own, &images);
            }
            let active = transports.iter().find(|p| Some(p.key) == chosen);
            let target = active.map(Transport::target);
            if matches!(cmd, Cmd::Press(..) | Cmd::Seek(..) | Cmd::Preview(..)) {
                let destination = match cmd {
                    Cmd::Preview(k, _) => transports.iter().find(|p| p.key == k),
                    Cmd::Press(expected, _) | Cmd::Seek(expected, _) if valid(expected, target) => active,
                    _ => None,
                };
                rejected = !destination.is_some_and(|p| p.press(&cmd).unwrap_or(false));
            }
            let players = transports.iter().map(Transport::state).collect();
            let track = active.and_then(|t| read(&t.session, &t.song, keys.len()).ok()).map(|mut t| {
                if t.title.is_empty() {
                    t.title = t.app.clone();
                }
                t
            });
            let next = Snapshot { players, selection, target, track, rejected };
            if next != last || rejected || matches!(cmd, Cmd::Seek(..)) {
                post(next.clone());
                last = Snapshot { rejected: false, ..next };
            }
        }
    });
    tx
}
