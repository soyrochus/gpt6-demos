use crate::{
    history::{History, Item},
    transfer::{Offer, Partial, Snapshot, basename},
    transport::{Incoming, Session},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tincanclub_protocol::{Control, Id, Key, Reason, file_frame, now};
use tokio::task::JoinHandle;

pub enum Action {
    Chat(String),
    Retry(Id),
    Attach(PathBuf),
    Accept(Id, PathBuf),
    Reject(Id),
    Cancel(Id),
}
static STAGING_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
struct Staging {
    id: Id,
    cancel: Arc<AtomicBool>,
    task: JoinHandle<Result<Snapshot>>,
}
impl Drop for Staging {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
struct Sending {
    snapshot: Snapshot,
    phase: Phase,
    last: Instant,
}
#[derive(PartialEq)]
enum Phase {
    Offered,
    Sending,
    Receipt,
}
struct Receiving {
    offer: Offer,
    partial: Option<Partial>,
    last: Instant,
}

pub struct Conversation {
    pub session: Session,
    peer: Key,
    dir: PathBuf,
    staging: Option<Staging>,
    out: Option<Sending>,
    incoming: Option<Receiving>,
}
impl Conversation {
    pub fn new(session: Session, peer: Key, dir: PathBuf) -> Self {
        Self {
            session,
            peer,
            dir,
            staging: None,
            out: None,
            incoming: None,
        }
    }
    pub fn busy(&self) -> bool {
        self.staging.is_some() || self.out.is_some() || self.incoming.is_some()
    }
    pub fn progress(&self) -> Vec<(Id, u64)> {
        let mut progress = Vec::with_capacity(2);
        if let Some(s) = &self.out {
            progress.push((s.snapshot.offer.id, s.snapshot.offset));
        }
        if let Some(s) = &self.incoming
            && let Some(p) = &s.partial
        {
            progress.push((s.offer.id, p.offset));
        }
        progress
    }
    pub fn can_attach(&self) -> bool {
        self.out.is_none() && self.staging.is_none()
    }
    fn item(
        &self,
        h: &History,
        mine: bool,
        id: Id,
        name: &str,
        length: u64,
        state: &str,
    ) -> Result<()> {
        ensure!(
            h.insert(
                self.peer,
                &Item {
                    id,
                    mine,
                    file: true,
                    text: name.into(),
                    length,
                    state: state.into(),
                    at: now() as i64
                }
            )?,
            "duplicate transfer ID"
        );
        Ok(())
    }
    fn outbound(&mut self, id: Id) -> Result<&mut Sending> {
        self.out
            .as_mut()
            .filter(|s| s.snapshot.offer.id == id)
            .context("unknown outbound transfer")
    }
    fn inbound(&mut self, id: Id) -> Result<&mut Receiving> {
        self.incoming
            .as_mut()
            .filter(|s| s.offer.id == id)
            .context("unknown inbound transfer")
    }
    fn clear_inbound(&mut self, h: &History, state: &str) -> Result<()> {
        if let Some(s) = self.incoming.take() {
            let path = s.partial.as_ref().map(|p| p.path().to_owned());
            let id = s.offer.id;
            drop(s);
            if let Some(path) = path {
                h.untrack(&path)?;
            }
            h.state(self.peer, false, id, state)?;
        }
        Ok(())
    }
    pub fn disconnect(&mut self, h: &History) -> Result<()> {
        self.clear_inbound(h, "Cancelled")?;
        self.staging.take();
        self.out.take();
        h.interrupt()
    }
    pub async fn act(&mut self, h: &History, action: Action) -> Result<()> {
        match action {
            Action::Chat(text) => {
                let id = Id::random();
                let msg = Control::Chat {
                    id,
                    text: text.clone(),
                };
                msg.encode()?;
                h.chat(self.peer, true, id, &text)?;
                self.send_chat(h, id, msg).await?;
            }
            Action::Retry(id) => {
                let text = h.retry_text(self.peer, id)?;
                h.state(self.peer, true, id, "Pending")?;
                self.send_chat(h, id, Control::Chat { id, text }).await?;
            }
            Action::Attach(path) => {
                ensure!(self.can_attach(), "outbound slot busy");
                let permit = STAGING_SLOT
                    .try_acquire()
                    .context("currently staging another file")?;
                let id = Id::random();
                self.item(h, true, id, &basename(&path)?, 0, "Hashing")?;
                let cancel = Arc::new(AtomicBool::new(false));
                let flag = cancel.clone();
                let dir = self.dir.clone();
                let task = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    Snapshot::stage(&dir, &path, id, &flag)
                });
                self.staging = Some(Staging { id, cancel, task });
            }
            Action::Accept(id, dest) => {
                let s = self.inbound(id)?;
                ensure!(s.partial.is_none(), "already accepted");
                match Partial::create(s.offer.clone(), &dest, h) {
                    Ok(p) => {
                        s.partial = Some(p);
                        s.last = Instant::now();
                        h.state(self.peer, false, id, "Receiving")?;
                        self.session.send(Control::FileAccept { id }).await?;
                    }
                    Err(_) => {
                        self.clear_inbound(h, "Failed")?;
                        self.session
                            .send(Control::FileError {
                                id,
                                reason: Reason::Storage,
                            })
                            .await?;
                        bail!("cannot create destination file");
                    }
                }
            }
            Action::Reject(id) => {
                ensure!(self.inbound(id)?.partial.is_none(), "already accepted");
                self.clear_inbound(h, "Rejected")?;
                self.session.send(Control::FileReject { id }).await?;
            }
            Action::Cancel(id) => {
                self.cancel(h, id, Reason::Cancelled).await?;
            }
        }
        Ok(())
    }
    async fn send_chat(&self, h: &History, id: Id, msg: Control) -> Result<()> {
        if let Err(e) = self.session.send(msg).await {
            h.state(self.peer, true, id, "Unconfirmed")?;
            return Err(e);
        }
        Ok(())
    }
    async fn cancel(&mut self, h: &History, id: Id, reason: Reason) -> Result<()> {
        if let Some(s) = &self.staging
            && s.id == id
        {
            s.cancel.store(true, Ordering::Relaxed);
            h.state(self.peer, true, id, "Cancelled")?;
            return Ok(());
        }
        if let Some(s) = &self.out
            && s.snapshot.offer.id == id
        {
            let state = if s.phase == Phase::Receipt {
                "Unconfirmed"
            } else {
                "Cancelled"
            };
            h.state(self.peer, true, id, state)?;
            self.out = None;
        } else {
            self.inbound(id)?;
            self.clear_inbound(h, "Cancelled")?;
        }
        self.session.send(Control::FileCancel { id, reason }).await
    }
    async fn finish_if_complete(&mut self, h: &History) -> Result<()> {
        if !self
            .incoming
            .as_ref()
            .and_then(|s| s.partial.as_ref())
            .is_some_and(Partial::complete)
        {
            return Ok(());
        }
        let mut s = self.incoming.take().unwrap();
        let p = s.partial.take().unwrap();
        let path = p.path().to_owned();
        let id = s.offer.id;
        h.state(self.peer, false, id, "Verifying")?;
        let result = p.publish();
        h.untrack(&path)?;
        if result.is_err() {
            h.state(self.peer, false, id, "Failed")?;
            self.session
                .send(Control::FileError {
                    id,
                    reason: Reason::Integrity,
                })
                .await?;
        } else {
            h.state(self.peer, false, id, "Saved")?;
            self.session
                .send(Control::FileReceipt {
                    id,
                    length: s.offer.length,
                    sha256: s.offer.digest,
                })
                .await?;
        }
        Ok(())
    }
    pub async fn receive(&mut self, h: &History, frame: Incoming) -> Result<()> {
        let msg = match frame {
            Incoming::Control(c) => c,
            Incoming::File(bytes) => {
                let (id, _, _) = file_frame(&bytes)?;
                let s = self.inbound(id)?;
                let p = s.partial.as_mut().context("file before acceptance")?;
                if p.write(&bytes).is_err() {
                    self.clear_inbound(h, "Failed")?;
                    self.session
                        .send(Control::FileError {
                            id,
                            reason: Reason::Invalid,
                        })
                        .await?;
                    return Ok(());
                }
                s.last = Instant::now();
                return self.finish_if_complete(h).await;
            }
        };
        match msg {
            Control::Hello { .. } => bail!("duplicate hello"),
            Control::Chat { id, text } => {
                h.chat(self.peer, false, id, &text)?;
                self.session.send(Control::ChatAck { id }).await?;
            }
            Control::ChatAck { id } => h.ack(self.peer, id)?,
            Control::FileOffer {
                id,
                name,
                length,
                sha256,
            } => {
                ensure!(
                    !self.out.as_ref().is_some_and(|s| s.snapshot.offer.id == id),
                    "conflicting transfer ID"
                );
                if self.incoming.is_some() {
                    self.session
                        .send(Control::FileError {
                            id,
                            reason: Reason::Busy,
                        })
                        .await?;
                    return Ok(());
                }
                self.item(h, false, id, &name, length, "Offered")?;
                self.incoming = Some(Receiving {
                    offer: Offer {
                        id,
                        name,
                        length,
                        digest: sha256,
                    },
                    partial: None,
                    last: Instant::now(),
                });
            }
            Control::FileAccept { id } => {
                let s = self.outbound(id)?;
                ensure!(s.phase == Phase::Offered, "unexpected accept");
                s.phase = Phase::Sending;
                s.last = Instant::now();
                h.state(self.peer, true, id, "Sending")?;
            }
            Control::FileReject { id } => {
                ensure!(
                    self.outbound(id)?.phase == Phase::Offered,
                    "unexpected rejection"
                );
                self.out = None;
                h.state(self.peer, true, id, "Rejected")?;
            }
            Control::FileFinish { id } => {
                let s = self.inbound(id)?;
                let p = s.partial.as_mut().context("finish before accept")?;
                ensure!(!p.finished, "duplicate finish");
                p.finished = true;
                s.last = Instant::now();
                self.finish_if_complete(h).await?;
            }
            Control::FileReceipt { id, length, sha256 } => {
                let s = self.outbound(id)?;
                ensure!(
                    s.phase == Phase::Receipt
                        && s.snapshot.offer.length == length
                        && s.snapshot.offer.digest == sha256,
                    "invalid receipt"
                );
                h.state(self.peer, true, id, "Received")?;
                self.out = None;
            }
            Control::FileCancel { id, .. } | Control::FileError { id, .. } => {
                let state = if matches!(msg, Control::FileCancel { .. }) {
                    "Cancelled"
                } else {
                    "Failed"
                };
                if self.out.as_ref().is_some_and(|s| s.snapshot.offer.id == id) {
                    self.out = None;
                    h.state(self.peer, true, id, state)?;
                } else if self.incoming.as_ref().is_some_and(|s| s.offer.id == id) {
                    self.clear_inbound(h, state)?;
                }
            }
        }
        Ok(())
    }
    pub async fn tick(&mut self, h: &History) -> Result<()> {
        if self.staging.as_ref().is_some_and(|s| s.task.is_finished()) {
            let mut stage = self.staging.take().unwrap();
            let result = (&mut stage.task).await?;
            if !stage.cancel.load(Ordering::Relaxed) {
                if let Ok(snapshot) = result {
                    h.file_size(self.peer, stage.id, snapshot.offer.length)?;
                    self.session.send(snapshot.offer.message()).await?;
                    h.state(self.peer, true, stage.id, "Waiting")?;
                    self.out = Some(Sending {
                        snapshot,
                        phase: Phase::Offered,
                        last: Instant::now(),
                    });
                } else {
                    h.state(self.peer, true, stage.id, "Failed")?;
                }
            }
        }
        if let Some(s) = &self.incoming
            && s.last.elapsed() >= Duration::from_secs(if s.partial.is_some() { 30 } else { 60 })
        {
            let id = s.offer.id;
            if s.partial.is_none() {
                self.act(h, Action::Reject(id)).await?;
            } else {
                self.cancel(h, id, Reason::Timeout).await?;
            }
        }
        let Some(s) = &mut self.out else {
            return Ok(());
        };
        let id = s.snapshot.offer.id;
        if s.last.elapsed() >= Duration::from_secs(if s.phase == Phase::Offered { 60 } else { 30 })
        {
            self.cancel(h, id, Reason::Timeout).await?;
            return Ok(());
        }
        if s.phase == Phase::Sending {
            for _ in 0..4 {
                if !self.session.can_pump().await? {
                    break;
                }
                if let Some(bytes) = s.snapshot.next_frame()? {
                    self.session.chunk(bytes).await?;
                    s.last = Instant::now();
                } else {
                    self.session.send(Control::FileFinish { id }).await?;
                    s.phase = Phase::Receipt;
                    s.last = Instant::now();
                    h.state(self.peer, true, id, "Waiting for receipt")?;
                    break;
                }
            }
        }
        Ok(())
    }
}
