use crate::{
    connection::{Connected, Endpoints, Status, supervise},
    conversation::{Action, Conversation},
    enrollment::{Listeners, Operation, Request},
    history::Item,
    profile::{Profile, Stage},
    transport::Incoming,
};
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tincanclub_protocol::{Id, Key, enrollment::safety_code, fingerprint};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
    time,
};

#[derive(Clone)]
pub struct Channel {
    pub key: Key,
    pub label: String,
    pub blocked: bool,
    pub verified: bool,
    pub safety_code: String,
}
#[derive(Clone)]
pub struct Pending {
    pub id: Id,
    pub token: Option<String>,
    pub expires: u64,
    pub status: &'static str,
    pub review: bool,
}
#[derive(Clone)]
pub struct View {
    pub label: String,
    pub fingerprint: String,
    pub channels: Vec<Channel>,
    pub pending: Vec<Pending>,
    pub migration_notice: bool,
    pub selected: Option<Key>,
    pub endpoints: Endpoints,
    pub status: Status,
    pub route: Option<(String, String)>,
    pub epoch: Option<Id>,
    pub items: Vec<Item>,
    pub can_attach: bool,
    pub progress: Vec<(Id, u64)>,
}
pub enum Command {
    Select(Key),
    Invite,
    CancelEnrollment(Id),
    Join {
        token: String,
        replace: Option<Key>,
    },
    PairAgain(Id),
    Verify(Key),
    Configure(String, Endpoints),
    Rename(Key, String),
    Forget(Key, bool),
    More,
    Act {
        peer: Key,
        epoch: Id,
        action: Action,
    },
}
pub enum Event {
    View(Box<View>),
    EnrollmentNotice(String),
    Created(Id),
    Notice(&'static str),
    Sent(Key, String),
    Fatal(&'static str),
}
struct Network {
    task: JoinHandle<Result<()>>,
    status: watch::Receiver<Status>,
    sessions: mpsc::Receiver<Connected>,
}
impl Drop for Network {
    fn drop(&mut self) {
        self.task.abort();
    }
}
struct Live {
    epoch: Id,
    line: Conversation,
    _lease: oneshot::Sender<()>,
}
struct Worker {
    profile: Profile,
    listeners: Listeners,
    selected: Option<Key>,
    network: Option<Network>,
    live: Option<Live>,
    limit: usize,
    seen_offers: Arc<std::sync::Mutex<tincanclub_protocol::signal::ReplayCache>>,
}
impl Worker {
    fn close(&mut self) -> Result<()> {
        self.network.take();
        if let Some(mut live) = self.live.take() {
            live.line.disconnect(&self.profile.history)?;
        }
        Ok(())
    }
    fn select(&mut self, key: Option<Key>) -> Result<()> {
        self.close()?;
        self.selected = key;
        self.limit = 100;
        if let Some(peer) = key
            && !self.profile.blocked(peer)
        {
            let pair = self
                .profile
                .pairs()
                .iter()
                .find(|p| p.peer == peer)
                .context("unknown pair")?;
            let (tx, sessions) = mpsc::channel(1);
            let (st, status) = watch::channel(Status::Disconnected);
            let task = tokio::spawn(supervise(
                self.profile.endpoints(),
                Arc::new(self.profile.key()),
                peer,
                pair.secret,
                self.seen_offers.clone(),
                st,
                tx,
            ));
            self.network = Some(Network {
                task,
                status,
                sessions,
            });
        }
        Ok(())
    }
    fn snapshot(&self) -> Result<View> {
        let channels = self
            .profile
            .pairs()
            .iter()
            .map(|p| Channel {
                key: p.peer,
                label: p.label.clone(),
                blocked: self.profile.blocked(p.peer),
                verified: p.verified,
                safety_code: safety_code(self.profile.public(), p.peer),
            })
            .collect();
        let items = self
            .selected
            .map(|key| self.profile.history.recent(key, self.limit))
            .transpose()?
            .unwrap_or_default();
        let progress = self
            .live
            .as_ref()
            .map(|l| l.line.progress())
            .unwrap_or_default();
        let mut status = self
            .network
            .as_ref()
            .map(|n| *n.status.borrow())
            .unwrap_or(Status::Disconnected);
        if self.live.is_some() {
            status = Status::Direct;
        } else if status == Status::Direct {
            status = Status::Disconnected;
        }
        let endpoints = self.profile.endpoints();
        Ok(View {
            label: self.profile.label().into(),
            fingerprint: fingerprint(self.profile.public()),
            channels,
            migration_notice: self.profile.migration_notice(),
            pending: self
                .profile
                .enrollments()
                .iter()
                .filter_map(|e| {
                    let online = self.listeners.available(e.invite.id);
                    let (token, status) = match e.state {
                        Stage::Won { .. } => return None,
                        Stage::Review { .. } => (None, "Location key changed"),
                        Stage::Issued => (
                            Some(e.invite.token(&self.profile.key())),
                            if online {
                                "Available · waiting for recipient"
                            } else {
                                "Waiting for connection"
                            },
                        ),
                        Stage::Joining {
                            submitted: true, ..
                        } if e.invite.expires <= tincanclub_protocol::now() => {
                            (None, "Recovering pairing confirmation")
                        }
                        Stage::Joining { .. } => (
                            None,
                            if online {
                                "Waiting for inviter"
                            } else {
                                "Waiting for connection"
                            },
                        ),
                    };
                    let status = if !e
                        .invite
                        .origins
                        .iter()
                        .any(|o| endpoints.origins.contains(o))
                    {
                        "No common rendezvous service. Check connection settings."
                    } else {
                        status
                    };
                    Some(Pending {
                        id: e.invite.id,
                        token,
                        expires: e.invite.expires,
                        status,
                        review: matches!(e.state, Stage::Review { .. }),
                    })
                })
                .collect(),
            selected: self.selected,
            endpoints,
            status,
            route: self.live.as_ref().map(|l| l.line.session.types.clone()),
            epoch: self.live.as_ref().map(|l| l.epoch),
            can_attach: self.live.as_ref().is_some_and(|l| l.line.can_attach()),
            items,
            progress,
        })
    }
    async fn command(&mut self, cmd: Command) -> Result<Option<Event>> {
        let p = &mut self.profile;
        Ok(match cmd {
            Command::Select(k) => {
                if self.selected != Some(k) {
                    self.select(Some(k))?;
                }
                None
            }
            Command::Invite => Some(Event::Created(p.issue()?)),
            Command::Join { token, replace } => {
                if let Some(peer) = p.join(&token, replace)? {
                    self.select(Some(peer))?;
                    Some(Event::Notice("Location already paired."))
                } else {
                    if replace.is_some() && self.selected == replace {
                        self.close()?;
                    }
                    Some(Event::Notice(if replace.is_some() {
                        "Review the new location key before pairing again."
                    } else {
                        "Invitation accepted."
                    }))
                }
            }
            Command::PairAgain(id) => {
                p.confirm_replacement(id)?;
                Some(Event::Notice("Pairing with the new key."))
            }
            Command::CancelEnrollment(id) => {
                p.cancel(id)?;
                if self.network.is_none() && self.selected.is_some() {
                    self.select(self.selected)?;
                }
                Some(Event::Notice("Invitation closed."))
            }
            Command::Verify(peer) => {
                p.verify(peer)?;
                Some(Event::Notice("Contact verified on this device."))
            }
            Command::Rename(peer, label) => {
                p.rename_peer(peer, label)?;
                Some(Event::Notice("Location label saved."))
            }
            Command::Configure(label, settings) => {
                let old = p.endpoints();
                p.configure(label, settings)?;
                if p.endpoints() != old {
                    self.select(self.selected)?;
                }
                Some(Event::Notice("Connection settings saved."))
            }
            Command::Forget(peer, history) => {
                self.close()?;
                self.profile.forget(peer, history)?;
                self.select(self.profile.pairs().first().map(|p| p.peer))?;
                Some(Event::Notice("Location forgotten."))
            }
            Command::More => {
                self.limit = self.limit.saturating_add(100);
                None
            }
            Command::Act {
                peer,
                epoch,
                action,
            } => {
                let line = self
                    .live
                    .as_mut()
                    .filter(|l| l.epoch == epoch && self.selected == Some(peer))
                    .context("disconnected")?;
                let sent = if let Action::Chat(s) = &action {
                    Some(Event::Sent(peer, s.clone()))
                } else {
                    None
                };
                line.line.act(&p.history, action).await?;
                sent
            }
        })
    }
}
impl Worker {
    fn enrollment_request(&mut self, r: &Request) -> Result<(Key, Option<Key>)> {
        ensure!(
            self.profile.endpoints().origins.contains(&r.origin),
            "service removed"
        );
        let p = &mut self.profile;
        let (id, tx) = (r.id, r.transaction);
        let mut selected = None;
        let value = match &r.operation {
            Operation::Submit => {
                p.mark_submitted(id, tx)?;
                p.public()
            }
            Operation::Claim { peer, label } => {
                let (secret, new) = p.accept_claim(id, tx, *peer, label.clone())?;
                if new {
                    selected = Some(*peer)
                }
                secret
            }
            Operation::Save {
                peer,
                secret,
                label,
            } => {
                p.finish_join(id, tx, *peer, *secret, label.clone())?;
                selected = Some(*peer);
                p.public()
            }
            Operation::Receipt { peer } => {
                p.acknowledge(id, tx, *peer)?;
                p.public()
            }
        };
        Ok((value, selected))
    }
}
enum Step {
    Enrollment(Request),
    Housekeeping,
    Command(Option<Command>),
    Connected(Connected),
    Status,
    Frame(Result<Incoming>),
    Pump,
    Refresh,
}
async fn network_event(net: &mut Option<Network>) -> Step {
    if let Some(n) = net {
        tokio::select! {
            Some(line)=n.sessions.recv()=>Step::Connected(line),
            Ok(())=n.status.changed()=>Step::Status,
            else => std::future::pending().await,
        }
    } else {
        std::future::pending().await
    }
}
async fn next_frame(line: &mut Option<Live>) -> Step {
    if let Some(l) = line {
        Step::Frame(l.line.session.recv().await)
    } else {
        std::future::pending().await
    }
}
pub async fn run(
    dir: PathBuf,
    local_files: bool,
    defaults: Option<Endpoints>,
    label: Option<String>,
    mut commands: mpsc::Receiver<Command>,
    events: mpsc::Sender<Event>,
) -> Result<()> {
    let mut profile = Profile::open(&dir, local_files)?;
    if let Some(mut settings) = defaults {
        settings.validate()?;
        if profile.endpoints().origins.is_empty() {
            profile.configure(label.unwrap_or_else(|| profile.label().into()), settings)?;
        } else if local_files {
            let mut existing = profile.endpoints();
            existing.local_test = true;
            existing.validate()?;
            if !profile.endpoints().local_test {
                profile.configure(profile.label().into(), existing)?;
            }
        }
    }
    let first = profile
        .pairs()
        .iter()
        .find(|p| !profile.blocked(p.peer))
        .or_else(|| profile.pairs().first())
        .map(|p| p.peer);
    let mut w = Worker {
        profile,
        listeners: Listeners::default(),
        selected: None,
        network: None,
        live: None,
        limit: 100,
        seen_offers: Default::default(),
    };
    w.select(first)?;
    let mut pump = time::interval(Duration::from_millis(3));
    pump.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
    let mut refresh = time::interval(Duration::from_millis(90));
    let (requests, mut enroll_events) = mpsc::channel(32);
    let mut upkeep = time::interval(Duration::from_millis(400));
    let mut dirty = true;
    loop {
        if w.profile.write_failed {
            let _ = events
                .send(Event::Fatal(
                    "Could not save the local pairing credential. Reopen the profile to recover.",
                ))
                .await;
            break;
        }
        let busy = w.live.as_ref().is_some_and(|l| l.line.busy());
        let step = tokio::select! {
            c=commands.recv()=>Step::Command(c),
            Some(r)=enroll_events.recv()=>Step::Enrollment(r),
            _=upkeep.tick()=>Step::Housekeeping,
            step=network_event(&mut w.network)=>step,
            step=next_frame(&mut w.live)=>step,
            _=pump.tick(),if busy=>Step::Pump,
            _=refresh.tick(),if dirty=>Step::Refresh,
        };
        if matches!(step, Step::Refresh) {
            if events
                .send(Event::View(Box::new(w.snapshot()?)))
                .await
                .is_err()
            {
                break;
            }
            dirty = false;
            continue;
        }
        if matches!(step, Step::Housekeeping) {
            let removed = w.profile.prune()?;
            dirty |= removed;
            dirty |= w.listeners.sync(
                w.profile.enrollments(),
                w.profile.endpoints(),
                &w.profile.key(),
                w.profile.label(),
                &requests,
            );
            if removed {
                if w.network.is_none() && w.selected.is_some() {
                    w.select(w.selected)?;
                }
                if events
                    .send(Event::Notice(
                        "Invitation expired or recovery window closed.",
                    ))
                    .await
                    .is_err()
                {
                    break;
                }
            }
            continue;
        }
        dirty = true;
        let failure = match step {
            Step::Enrollment(r) => {
                let result = w.enrollment_request(&r);
                let new_peer = result.as_ref().ok().and_then(|(_, peer)| *peer);
                let _ = r.result.send(result.ok().map(|(value, _)| value));
                if let Some(peer) = new_peer {
                    // Preserve an active conversation and transfer. The new contact is available in the sidebar.
                    if w.live.is_none() || w.selected == Some(peer) {
                        w.select(Some(peer))?;
                    }
                    if events
                        .send(Event::Notice("Location paired."))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                false
            }
            Step::Command(None) => break,
            Step::Command(Some(cmd)) => {
                let failed = match &cmd {
                    Command::Configure(..) => {
                        "Settings were refused. Check the location label and endpoint URLs."
                    }
                    Command::Act {
                        action: Action::Accept(..),
                        ..
                    } => "Could not accept the file. Choose a new destination for a fresh offer.",
                    _ => "Action could not finish. Check the connection and local profile.",
                };
                let enrollment = matches!(
                    cmd,
                    Command::Invite
                        | Command::Join { .. }
                        | Command::PairAgain(_)
                        | Command::CancelEnrollment(_)
                );
                let outcome = w.command(cmd).await.unwrap_or_else(|error| {
                    Some(if enrollment {
                        Event::EnrollmentNotice(error.to_string())
                    } else {
                        Event::Notice(failed)
                    })
                });
                if let Some(event) = outcome
                    && events.send(event).await.is_err()
                {
                    break;
                }
                false
            }
            Step::Connected(connection) => {
                let peer = w.selected.context("missing channel")?;
                ensure!(w.live.is_none(), "duplicate session");
                w.live = Some(Live {
                    epoch: Id::random(),
                    line: Conversation::new(connection.session, peer, w.profile.dir.clone()),
                    _lease: connection.release,
                });
                false
            }
            Step::Frame(Ok(frame)) => w
                .live
                .as_mut()
                .unwrap()
                .line
                .receive(&w.profile.history, frame)
                .await
                .is_err(),
            Step::Frame(Err(_)) => true,
            Step::Pump => w
                .live
                .as_mut()
                .unwrap()
                .line
                .tick(&w.profile.history)
                .await
                .is_err(),
            Step::Status => false,
            Step::Refresh | Step::Housekeeping => unreachable!(),
        };
        if failure && let Some(mut live) = w.live.take() {
            live.line.disconnect(&w.profile.history)?;
        }
    }
    w.close()
}
