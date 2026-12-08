//! Short-lived, fair rendezvous leases for pending invitations. The worker alone mutates the vault.
use crate::{
    connection::Endpoints,
    profile::{Enrollment, Stage},
};
use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::SigningKey;
use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tincanclub_protocol::{
    Fixed, Id, Key, Wire,
    enrollment::{self, Invite, Transcript},
    pairing::public,
};
use tokio::{
    net::TcpStream,
    sync::{Semaphore, mpsc, oneshot, watch},
    time,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
pub(crate) enum Operation {
    Submit,
    Claim {
        peer: Key,
        label: String,
    },
    Save {
        peer: Key,
        secret: Key,
        label: String,
    },
    Receipt {
        peer: Key,
    },
}
pub(crate) struct Request {
    pub id: Id,
    pub origin: String,
    pub transaction: Id,
    pub operation: Operation,
    pub result: oneshot::Sender<Option<Key>>,
}
struct Job {
    invite: Invite,
    origin: String,
    identity: Arc<SigningKey>,
    label: String,
    transaction: Option<Id>,
    requests: mpsc::Sender<Request>,
}
struct Listener {
    transaction: Option<Id>,
    _stop: oneshot::Sender<()>,
    registered: watch::Receiver<bool>,
    label: String,
}
#[derive(Default)]
pub(crate) struct Listeners {
    jobs: HashMap<(Id, String), Listener>,
    capacity: HashMap<String, Arc<Semaphore>>,
}
impl Listeners {
    pub fn available(&self, id: Id) -> bool {
        self.jobs
            .iter()
            .any(|((k, _), l)| *k == id && *l.registered.borrow())
    }
    pub fn sync(
        &mut self,
        pending: &[Enrollment],
        config: Endpoints,
        identity: &SigningKey,
        label: &str,
        requests: &mpsc::Sender<Request>,
    ) -> bool {
        let mut wanted = HashSet::new();
        let mut dirty = false;
        for e in pending {
            let tx = match e.state {
                Stage::Review { .. } => continue,
                Stage::Joining { transaction, .. } => Some(transaction),
                _ => None,
            };
            for origin in config
                .origins
                .iter()
                .filter(|o| e.invite.origins.contains(o))
            {
                let key = (e.invite.id, origin.clone());
                wanted.insert(key.clone());
                if let Some(l) = self.jobs.get_mut(&key)
                    && l.transaction == tx
                    && l.label == label
                {
                    dirty |= l.registered.has_changed().unwrap_or(false);
                    l.registered.borrow_and_update();
                    continue;
                }
                let capacity = self
                    .capacity
                    .entry(origin.clone())
                    .or_insert_with(|| Arc::new(Semaphore::new(2)))
                    .clone();
                let (stop, closed) = oneshot::channel();
                let (status, registered) = watch::channel(false);
                let job = Job {
                    invite: e.invite.clone(),
                    origin: origin.clone(),
                    identity: Arc::new(identity.clone()),
                    label: label.into(),
                    transaction: tx,
                    requests: requests.clone(),
                };
                tokio::spawn(job.listen(capacity, closed, status));
                self.jobs.insert(
                    key,
                    Listener {
                        transaction: tx,
                        _stop: stop,
                        registered,
                        label: label.into(),
                    },
                );
                dirty = true;
            }
        }
        let count = self.jobs.len();
        self.jobs.retain(|k, _| wanted.contains(k));
        self.capacity.retain(|o, _| config.origins.contains(o));
        dirty || self.jobs.len() != count
    }
}
async fn send(ws: &mut Socket, frame: Wire) -> Result<()> {
    ws.send(Message::Binary(frame.encode()?.into())).await?;
    Ok(())
}
async fn read(ws: &mut Socket) -> Result<Wire> {
    loop {
        match time::timeout(Duration::from_secs(45), ws.next())
            .await?
            .context("socket closed")??
        {
            Message::Binary(b) => return Wire::decode(&b),
            Message::Text(s) => return Wire::decode(s.as_bytes()),
            Message::Ping(b) => ws.send(Message::Pong(b)).await?,
            Message::Pong(_) => {}
            _ => bail!("socket closed"),
        }
    }
}
async fn encrypted_send(
    ws: &mut Socket,
    cipher: &mut snow::TransportState,
    bytes: &[u8],
) -> Result<()> {
    let mut buffer = [0; 512];
    let n = cipher.write_message(bytes, &mut buffer)?;
    send(ws, enrollment::signal(&buffer[..n])).await
}
async fn encrypted_read(ws: &mut Socket, cipher: &mut snow::TransportState) -> Result<Vec<u8>> {
    let bytes = enrollment::payload(read(ws).await?)?;
    let mut buffer = [0; 512];
    let n = cipher.read_message(&bytes, &mut buffer)?;
    Ok(buffer[..n].to_vec())
}
impl Job {
    async fn persist(&self, transaction: Id, operation: Operation) -> Result<Key> {
        let (result, rx) = oneshot::channel();
        self.requests
            .send(Request {
                id: self.invite.id,
                origin: self.origin.clone(),
                transaction,
                operation,
                result,
            })
            .await
            .map_err(|_| anyhow::anyhow!("worker closed"))?;
        rx.await?.context("enrollment closed")
    }
    async fn register(&self, status: &watch::Sender<bool>) -> Result<Socket> {
        let cfg = WebSocketConfig::default()
            .max_message_size(Some(4096))
            .max_frame_size(Some(4096));
        let url = format!("{}/v1/ws", self.origin.replacen("http", "ws", 1));
        let (mut ws, _) = connect_async_with_config(url, Some(cfg), true).await?;
        send(
            &mut ws,
            Wire::JoinEnrollment {
                room: self.invite.room(&self.origin),
                role: u8::from(self.transaction.is_some()),
            },
        )
        .await?;
        ensure!(
            matches!(read(&mut ws).await?, Wire::Registered),
            "registration refused"
        );
        status.send_replace(true);
        Ok(ws)
    }
    async fn wait_for_peer(
        &self,
        status: &watch::Sender<bool>,
        capacity: &Semaphore,
    ) -> Result<Socket> {
        let mut ws = time::timeout(Duration::from_secs(8), self.register(status)).await??;
        {
            let peer = async {
                ensure!(
                    matches!(read(&mut ws).await?, Wire::PeerPresent),
                    "peer unavailable"
                );
                Ok::<(), anyhow::Error>(())
            };
            tokio::pin!(peer);
            loop {
                let lease = rand::thread_rng().gen_range(5..=9);
                tokio::select! {
                    result=&mut peer=>{result?;break;}
                    _=time::sleep(Duration::from_secs(lease))=>{
                        ensure!(capacity.available_permits()>0,"rotate pending registration");
                    }
                }
            }
        }
        Ok(ws)
    }
    async fn listen(
        self,
        capacity: Arc<Semaphore>,
        mut closed: oneshot::Receiver<()>,
        status: watch::Sender<bool>,
    ) {
        let mut backoff = 1;
        loop {
            let permit = tokio::select! { _=&mut closed=>return, p=capacity.acquire()=>match p{Ok(p)=>p,Err(_)=>return}};
            // Rotate even when a peer is absent so later invitations obtain a slot.
            let max_lease = Duration::from_secs(rand::thread_rng().gen_range(45..=65));
            let result = tokio::select! {
                _=&mut closed=>return,
                r=time::timeout(max_lease,self.wait_for_peer(&status,&capacity))=>r
            };
            if let Ok(Ok(mut ws)) = result {
                // A durable save may remove the listener while its final receipt is in flight.
                let _ = time::timeout(Duration::from_secs(12), self.exchange(&mut ws)).await;
            }
            if status.send_replace(false) {
                backoff = 1;
            }
            drop(permit);
            let delay = rand::thread_rng().gen_range(350..=backoff * 1000);
            tokio::select! {_=&mut closed=>return, _=time::sleep(Duration::from_millis(delay))=>{}}
            backoff = (backoff * 2).min(20);
        }
    }
    async fn exchange(&self, ws: &mut Socket) -> Result<()> {
        let joining = self.transaction.is_some();
        let mut hs = self.invite.handshake(&self.origin, joining)?;
        let mut buffer = [0; 512];
        let (joiner, transaction) = if let Some(tx) = self.transaction {
            let mine = public(&self.identity);
            let mut hello = mine.0.to_vec();
            hello.extend(tx.0);
            let n = hs.write_message(&hello, &mut buffer)?;
            send(ws, enrollment::signal(&buffer[..n])).await?;
            let reply = enrollment::payload(read(ws).await?)?;
            ensure!(
                hs.read_message(&reply, &mut buffer)? == 0,
                "invalid response"
            );
            (mine, tx)
        } else {
            let hello = enrollment::payload(read(ws).await?)?;
            ensure!(hs.read_message(&hello, &mut buffer)? == 48, "invalid hello");
            let peer = Fixed(buffer[..32].try_into()?);
            let tx = Fixed(buffer[32..48].try_into()?);
            ensure!(peer != self.invite.author, "self claim");
            let n = hs.write_message(&[], &mut buffer)?;
            send(ws, enrollment::signal(&buffer[..n])).await?;
            (peer, tx)
        };
        let transcript = Transcript {
            hash: Fixed(hs.get_handshake_hash().try_into()?),
            author: self.invite.author,
            joiner,
            transaction,
        };
        let mut cipher = hs.into_transport_mode()?;
        let proof = transcript.proof(&self.identity, joining, &self.label);
        if joining {
            let label = transcript.verify(false, &encrypted_read(ws, &mut cipher).await?)?;
            self.persist(transaction, Operation::Submit).await?;
            encrypted_send(ws, &mut cipher, &proof).await?;
            let secret = Fixed(
                encrypted_read(ws, &mut cipher)
                    .await?
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("invalid pair material"))?,
            );
            self.persist(
                transaction,
                Operation::Save {
                    peer: self.invite.author,
                    secret,
                    label,
                },
            )
            .await?;
            encrypted_send(ws, &mut cipher, b"saved").await?;
        } else {
            encrypted_send(ws, &mut cipher, &proof).await?;
            let label = transcript.verify(true, &encrypted_read(ws, &mut cipher).await?)?;
            let secret = self
                .persist(
                    transaction,
                    Operation::Claim {
                        peer: joiner,
                        label,
                    },
                )
                .await?;
            encrypted_send(ws, &mut cipher, &secret.0).await?;
            ensure!(
                encrypted_read(ws, &mut cipher).await? == b"saved",
                "invalid receipt"
            );
            self.persist(transaction, Operation::Receipt { peer: joiner })
                .await?;
        }
        Ok(())
    }
}
