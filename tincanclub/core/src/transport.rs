use anyhow::{Context, Result, bail, ensure};
use bytes::Bytes;
use std::{sync::Arc, time::Duration};
use tincanclub_protocol::{CHUNK, Control, Digest, Fixed, Id, signal::hash};
use tokio::{sync::mpsc, time::timeout};
use webrtc::{
    api::{APIBuilder, setting_engine::SettingEngine},
    data_channel::RTCDataChannel,
    dtls_transport::dtls_transport_state::RTCDtlsTransportState,
    ice_transport::{ice_candidate_type::RTCIceCandidateType, ice_server::RTCIceServer},
    peer_connection::{
        RTCPeerConnection, configuration::RTCConfiguration,
        peer_connection_state::RTCPeerConnectionState,
        sdp::session_description::RTCSessionDescription,
    },
};

const CONTROL: &str = "tcc-control-v1";
const FILE: &str = "tcc-file-v1";
// With application-side high-water marks, submission should be local and prompt.
// A dead peer can leave a stack lock or SCTP enqueue pending during shutdown.
const ENQUEUE_LIMIT: Duration = Duration::from_secs(2);
const HIGH: usize = 256 * 1024;
const LOW: usize = 64 * 1024;

pub fn validate_stun(url: &str) -> Result<()> {
    let endpoint = url.strip_prefix("stun:").context("STUN URLs required")?;
    ensure!(
        !endpoint.is_empty()
            && !endpoint.contains(['@', '/', '?', '#', '\\'])
            && !endpoint.chars().any(char::is_whitespace),
        "invalid STUN endpoint"
    );
    webrtc::ice::url::Url::parse_url(url)?;
    Ok(())
}
/// Only a single DTLS/SCTP application section is supported in TCC/1.
pub fn fingerprint(sdp: &str) -> Result<Digest> {
    let mut found = None;
    let mut media = 0;
    let mut candidates = 0;
    for line in sdp.lines() {
        if line.starts_with("m=") {
            let words: Vec<_> = line.split_ascii_whitespace().collect();
            ensure!(
                words.len() == 4
                    && words[0] == "m=application"
                    && words[1] != "0"
                    && words[2] == "UDP/DTLS/SCTP"
                    && words[3] == "webrtc-datachannel",
                "unsupported media"
            );
            media += 1;
        }
        if let Some(value) = line.strip_prefix("a=fingerprint:") {
            let value = value
                .strip_prefix("sha-256 ")
                .context("unsupported fingerprint")?;
            let mut parts = value.split(':');
            let mut digest = [0; 32];
            for byte in &mut digest {
                let part = parts.next().context("short fingerprint")?;
                ensure!(
                    part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit()),
                    "invalid fingerprint"
                );
                *byte = u8::from_str_radix(part, 16)?;
            }
            ensure!(
                parts.next().is_none() && found.is_none_or(|old| old == Fixed(digest)),
                "conflicting fingerprint"
            );
            found = Some(Fixed(digest));
        }
        if line.starts_with("a=candidate:") {
            let parts: Vec<_> = line.split_ascii_whitespace().collect();
            ensure!(
                parts.get(6) == Some(&"typ")
                    && matches!(parts.get(7), Some(&"host" | &"srflx" | &"prflx"))
                    && parts[2].eq_ignore_ascii_case("udp")
                    && !parts[8..].contains(&"typ"),
                "unsupported candidate"
            );
            candidates += 1;
        }
    }
    ensure!(media == 1 && candidates > 0, "no direct data path");
    found.context("missing fingerprint")
}

enum Event {
    Open(Arc<RTCDataChannel>),
    Control(Bytes),
    File(Bytes),
    Closed,
}
pub enum Incoming {
    Control(Control),
    File(Bytes),
}
async fn register(dc: Arc<RTCDataChannel>, tx: mpsc::Sender<Event>) {
    let file = dc.label() == FILE;
    if !(file || dc.label() == CONTROL)
        || !dc.ordered()
        || dc.max_packet_lifetime().is_some()
        || dc.max_retransmits().is_some()
        || dc.negotiated()
    {
        let _ = tx.send(Event::Closed).await;
        return;
    }
    dc.set_buffered_amount_low_threshold(LOW).await;
    let opened = tx.clone();
    let weak = Arc::downgrade(&dc);
    dc.on_open(Box::new(move || {
        Box::pin(async move {
            if let Some(dc) = weak.upgrade() {
                let _ = opened.send(Event::Open(dc)).await;
            }
        })
    }));
    let closed = tx.clone();
    dc.on_close(Box::new(move || {
        let tx = closed.clone();
        Box::pin(async move {
            let _ = tx.send(Event::Closed).await;
        })
    }));
    dc.on_message(Box::new(move |m| {
        let tx = tx.clone();
        Box::pin(async move {
            let event = if m.is_string {
                Event::Closed
            } else if file {
                Event::File(m.data)
            } else {
                Event::Control(m.data)
            };
            let _ = tx.send(event).await;
        })
    }));
}

pub struct Adapter {
    pc: Arc<RTCPeerConnection>,
    rx: mpsc::Receiver<Event>,
    tx: mpsc::Sender<Event>,
    expected_cert: Option<Digest>,
    loopback_only: bool,
}
// Timeouts and cancellation of a negotiation also release the peer's sockets and callbacks.
impl Drop for Adapter {
    fn drop(&mut self) {
        self.rx.close();
        let pc = self.pc.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = pc.close().await;
            });
        }
    }
}
impl Adapter {
    pub async fn new(stun: &[String], loopback_only: bool, offerer: bool) -> Result<Self> {
        ensure!(
            !loopback_only || stun.is_empty(),
            "local ICE requires no STUN servers"
        );
        for url in stun {
            validate_stun(url)?;
        }
        let mut settings = SettingEngine::default();
        settings.set_sctp_max_message_size_can_receive((CHUNK + 24) as u32);
        if loopback_only {
            settings.set_ice_multicast_dns_mode(webrtc::ice::mdns::MulticastDnsMode::Disabled);
            settings.set_include_loopback_candidate(true);
            settings.set_ip_filter(Box::new(|addr| addr.is_loopback()));
        }
        let api = APIBuilder::new().with_setting_engine(settings).build();
        let servers = stun
            .iter()
            .map(|url| RTCIceServer {
                urls: vec![url.clone()],
                ..Default::default()
            })
            .collect();
        let pc = Arc::new(
            api.new_peer_connection(RTCConfiguration {
                ice_servers: servers,
                ..Default::default()
            })
            .await?,
        );
        let (tx, rx) = mpsc::channel(16);
        let state_tx = tx.clone();
        pc.on_peer_connection_state_change(Box::new(move |s| {
            let tx = state_tx.clone();
            Box::pin(async move {
                if matches!(
                    s,
                    RTCPeerConnectionState::Disconnected
                        | RTCPeerConnectionState::Failed
                        | RTCPeerConnectionState::Closed
                ) {
                    let _ = tx.send(Event::Closed).await;
                }
            })
        }));
        let remote = tx.clone();
        pc.on_data_channel(Box::new(move |dc| {
            let tx = remote.clone();
            Box::pin(async move {
                if offerer {
                    let _ = tx.send(Event::Closed).await;
                } else {
                    register(dc, tx).await;
                }
            })
        }));
        Ok(Self {
            pc,
            rx,
            tx,
            expected_cert: None,
            loopback_only,
        })
    }
    pub async fn local_sdp(&self, offer: bool) -> Result<String> {
        let desc = if offer {
            for label in [CONTROL, FILE] {
                register(
                    self.pc.create_data_channel(label, None).await?,
                    self.tx.clone(),
                )
                .await;
            }
            self.pc.create_offer(None).await?
        } else {
            self.pc.create_answer(None).await?
        };
        let mut done = self.pc.gathering_complete_promise().await;
        self.pc.set_local_description(desc).await?;
        timeout(Duration::from_secs(8), done.recv())
            .await
            .context("ICE gathering timeout")?;
        let sdp = self
            .pc
            .local_description()
            .await
            .context("missing local SDP")?
            .sdp;
        fingerprint(&sdp)?;
        Ok(sdp)
    }
    pub async fn remote_sdp(&mut self, sdp: String, offer: bool) -> Result<()> {
        self.expected_cert = Some(fingerprint(&sdp)?);
        if self.loopback_only {
            for candidate in sdp.lines().filter(|l| l.starts_with("a=candidate:")) {
                let address = candidate
                    .split_ascii_whitespace()
                    .nth(4)
                    .context("missing candidate address")?
                    .parse::<std::net::IpAddr>()?;
                ensure!(address.is_loopback(), "non-local candidate");
            }
        }
        let desc = if offer {
            RTCSessionDescription::offer(sdp)?
        } else {
            RTCSessionDescription::answer(sdp)?
        };
        self.pc.set_remote_description(desc).await?;
        Ok(())
    }
    pub async fn ready(mut self, session: Id) -> Result<Session> {
        let mut control = None;
        let mut file = None;
        let mut hello = false;
        let mut sent = false;
        let mut types = None;
        loop {
            match self.rx.recv().await.context("connection closed")? {
                Event::Open(dc) => {
                    let slot = if dc.label() == FILE {
                        &mut file
                    } else {
                        &mut control
                    };
                    ensure!(slot.replace(dc).is_none(), "duplicate data lane");
                }
                Event::Control(b) => {
                    ensure!(
                        !hello
                            && matches!(Control::decode(&b)?,Control::Hello{ session:id } if id == session),
                        "invalid hello"
                    );
                    hello = true;
                }
                _ => bail!("connection closed before authentication"),
            }
            if let (Some(dc), Some(_)) = (&control, &file)
                && !sent
            {
                let dtls = self.pc.sctp().transport();
                let cert = dtls.get_remote_certificate().await;
                ensure!(
                    dtls.state() == RTCDtlsTransportState::Connected
                        && !cert.is_empty()
                        && Some(hash(&cert)) == self.expected_cert,
                    "certificate mismatch"
                );
                let pair = dtls
                    .ice_transport()
                    .get_selected_candidate_pair()
                    .await
                    .context("no selected ICE pair")?;
                for t in [pair.local.typ, pair.remote.typ] {
                    ensure!(
                        matches!(
                            t,
                            RTCIceCandidateType::Host
                                | RTCIceCandidateType::Srflx
                                | RTCIceCandidateType::Prflx
                        ),
                        "non-direct path"
                    );
                }
                types = Some((pair.local.typ.to_string(), pair.remote.typ.to_string()));
                dc.send(&Control::Hello { session }.encode()?.into())
                    .await?;
                sent = true;
            }
            if sent && hello {
                return Ok(Session {
                    adapter: self,
                    control: control.unwrap(),
                    file: file.unwrap(),
                    types: types.unwrap(),
                    throttled: false,
                });
            }
        }
    }
}
pub struct Session {
    adapter: Adapter,
    control: Arc<RTCDataChannel>,
    file: Arc<RTCDataChannel>,
    pub types: (String, String),
    throttled: bool,
}
impl Session {
    pub async fn recv(&mut self) -> Result<Incoming> {
        match self.adapter.rx.recv().await {
            Some(Event::Control(b)) => {
                let msg = Control::decode(&b)?;
                ensure!(!matches!(msg, Control::Hello { .. }), "duplicate hello");
                Ok(Incoming::Control(msg))
            }
            Some(Event::File(b)) => {
                tincanclub_protocol::file_frame(&b)?;
                Ok(Incoming::File(b))
            }
            _ => bail!("direct connection closed"),
        }
    }
    pub async fn send(&self, msg: Control) -> Result<()> {
        ensure!(!matches!(msg, Control::Hello { .. }), "duplicate hello");
        ensure!(
            timeout(ENQUEUE_LIMIT, self.control.buffered_amount()).await? < HIGH,
            "control queue full"
        );
        timeout(ENQUEUE_LIMIT, self.control.send(&msg.encode()?.into())).await??;
        Ok(())
    }
    pub async fn can_pump(&mut self) -> Result<bool> {
        let buffered = timeout(ENQUEUE_LIMIT, self.file.buffered_amount()).await?;
        if self.throttled {
            self.throttled = buffered >= LOW;
        } else {
            self.throttled = buffered + CHUNK + 24 > HIGH;
        }
        Ok(!self.throttled)
    }
    pub async fn chunk(&mut self, frame: Bytes) -> Result<()> {
        tincanclub_protocol::file_frame(&frame)?;
        ensure!(self.can_pump().await?, "file queue full");
        timeout(ENQUEUE_LIMIT, self.file.send(&frame)).await??;
        Ok(())
    }
    pub async fn close(self) {
        let _ = self.adapter.pc.close().await;
    }
}
