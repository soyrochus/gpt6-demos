use crate::{
    connection::{Connected, Endpoints, Status, supervise},
    conversation::{Action, Conversation},
    history::Item,
    profile::Profile,
    transport::Incoming,
};
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tincanclub_protocol::{Id, Key, fingerprint};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
    time,
};

#[derive(Clone)]
pub struct Channel {
    pub key: Key,
    pub label: String,
    pub awaiting: bool,
    pub reply: Option<String>,
}
#[derive(Clone)]
pub struct View {
    pub label: String,
    pub fingerprint: String,
    pub channels: Vec<Channel>,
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
    Revoke,
    Inspect(String),
    Confirm {
        token: String,
        expected: String,
        label: String,
    },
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
    Token(String),
    Inspect(String),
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
        if let Some(peer) = key {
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
                awaiting: p.awaiting,
                reply: p.reply.clone(),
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
        Ok(View {
            label: self.profile.label().into(),
            fingerprint: fingerprint(self.profile.public()),
            channels,
            selected: self.selected,
            endpoints: self.profile.endpoints(),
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
            Command::Invite => Some(Event::Token(p.invite()?)),
            Command::Revoke => {
                p.revoke()?;
                Some(Event::Notice("Pending invitations revoked."))
            }
            Command::Inspect(token) => Some(Event::Inspect(fingerprint(p.inspect(&token)?))),
            Command::Confirm {
                token,
                expected,
                label,
            } => {
                let (peer, reply) = p.confirm(&token, &expected, label)?;
                self.select(Some(peer))?;
                Some(if let Some(reply) = reply {
                    Event::Token(reply)
                } else {
                    Event::Notice("Location paired.")
                })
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
enum Step {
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
    let first = profile.pairs().first().map(|p| p.peer);
    let mut w = Worker {
        profile,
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
    let mut dirty = true;
    loop {
        let busy = w.live.as_ref().is_some_and(|l| l.line.busy());
        let step = tokio::select! {
            c=commands.recv()=>Step::Command(c),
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
        dirty = true;
        let failure = match step {
            Step::Command(None) => break,
            Step::Command(Some(cmd)) => {
                let failed = match &cmd {
                    Command::Confirm { .. } | Command::Inspect(_) => {
                        "Pairing failed. Check the token, expiry and complete fingerprint."
                    }
                    Command::Configure(..) => {
                        "Settings were refused. Check the location label and endpoint URLs."
                    }
                    Command::Act {
                        action: Action::Accept(..),
                        ..
                    } => "Could not accept the file. Choose a new destination for a fresh offer.",
                    _ => "Action could not finish. Check the connection and local profile.",
                };
                let outcome = w.command(cmd).await.unwrap_or(Some(Event::Notice(failed)));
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
                w.profile.established(peer)?;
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
            Step::Refresh => unreachable!(),
        };
        if failure && let Some(mut live) = w.live.take() {
            live.line.disconnect(&w.profile.history)?;
        }
    }
    w.close()
}
