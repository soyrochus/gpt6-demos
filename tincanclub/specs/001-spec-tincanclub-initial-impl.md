# TinCanClub — initial implementation specification

Status: implementation baseline · Protocol: TCC/1 · Target: Linux desktop first

## 1. Product and scope

TinCanClub is a native Rust desktop messenger for two paired **locations**. A location in v1 is one installation and one signing key, not a user account, geographic claim, household directory, or multi-device identity. Users assign friendly labels locally, such as “Studio” and “Home”. A private channel is a 1:1 conversation between two pinned locations. The application opens to chat; attachments travel in the same conversation and either side may send a file at any time.

The two endpoints must be online and directly reachable at the same time. Neither endpoint depends on a mailbox, message server or file store. The only public service in scope is a lightweight rendezvous server for live presence and connection negotiation. “Stateless” here means **no durable application state**: active sockets, leases, rate counters and transient signal forwarding exist only in RAM, and are lost on restart.

| Required | Explicitly out of scope |
|---|---|
| Rust desktop client; Linux x86_64 on Wayland and X11 | Mobile/web client, multi-device location identity |
| Invite-only channels, direct text chat, local history | Groups, threads, federation, account directory |
| Bidirectional, user-accepted file transfer, including concurrent sends in opposite directions | Offline delivery, silent retry, resumable transfers, previews or auto-open |
| Authenticated WebRTC, STUN, direct path only | TURN, transport relay, calls, media streaming |
| Rust rendezvous service, one deployable instance in v1 | Database, durable queues, cross-instance state |
| Configuration and protocol support for more than one independent rendezvous service | Automatic server discovery and coordinated multi-server failover guarantees |

**Evidence already available:** the HX90 and Slimbook exchanged authenticated UDP test packets in both directions across their existing networks using STUN discovery, without a relay or firewall changes. This is not a WebRTC, chat, file-transfer, or security acceptance result.

## 2. Implementation architecture

Create an isolated Cargo workspace under tincanclub; do not modify sibling demos. Suggested packages:

| Package | Responsibility |
|---|---|
| tincanclub-protocol | Versioned signaling and data messages, framed encoding, input limits, error codes, signature inputs, protocol fixtures |
| tincanclub-core | Pairing, channel and transfer state machines, WebRTC transport adapter, persistence interfaces |
| tincanclub-desktop | Iced desktop UI, Tokio worker integration, native file dialogs, local storage adapters |
| tincanclub-rendezvous | Axum/Tokio HTTP and WebSocket binary; in-memory presence and transient signaling only |

Use Rust stable, Iced for the desktop, Tokio for async I/O, Axum WebSockets for rendezvous, and one maintained Rust WebRTC stack behind an adapter. Commit Cargo.lock and record the selected versions and the tested minimum Rust version once the spike passes. Prefer SQLite for local non-secret state. Use established Rust libraries for Ed25519, HKDF-SHA-256, XChaCha20-Poly1305, OS randomness and SHA-256. Do not implement cryptographic primitives.

~~~text
                  HTTPS / WSS                 HTTPS / WSS
Location A  ----------------> Rendezvous <----------------  Location B
    |                         RAM only                           |
    |       ICE/STUN discovers and tests candidate paths         |
    +<========= authenticated DTLS/SCTP, direct only ==========>+
                chat/control lane + attachment data lane
~~~

STUN and rendezvous are separate functions. The client uses explicit STUN configuration; rendezvous does not serve STUN or operate as a proxy for it. No TURN URLs, credentials or relay candidates are allowed. A verified direct session may continue while rendezvous is down; a disconnected session needs fresh negotiation.

### Gate 0: prove the adapter before expanding the UI

Run two headless test peers using the **same core and adapter** the GUI will use. Establish a direct data channel using the proposed rendezvous protocol, report the actual selected ICE candidate types, exchange bytes both ways, and close. Prove the remote DTLS certificate is bound to the peer's signed SDP fingerprint and that a substituted fingerprint cannot reach Ready. The stack must expose the selected candidate pair and buffer/backpressure information, or provide an equivalent enforceable check. Do not infer directness from a successful WebSocket or socket write. If the stack cannot meet these gates, report the blocker and select another Rust stack; do not weaken the authentication model. Use local loopback first; repeat on the HX90/Slimbook for the actual cross-network check.

## 3. Location identity and pairing

1. On first run, generate an Ed25519 keypair using the OS CSPRNG. The fingerprint is SHA-256 of the raw 32-byte public key, shown as a grouped human-readable value with a copy-full-fingerprint action. A user rename never changes the key.
2. A creates a one-time invitation with version, random 128-bit invite ID, A public key, random 256-bit pairing secret, and expiry (default 24 h). A signs these fields. The app exports a copyable invite for an **already trusted, confidential out-of-band channel**. The invite is secret: no analytics, URL query string, or logs. B imports it and confirms A's fingerprint against the expected value conveyed out of band.
3. B creates a reply containing the invite ID, A and B public keys and the expiry, signed by B. B sends the reply over the trusted channel; A imports it and confirms B's fingerprint. Each side pins the other's key. Invitations are stored locally only as needed and consumed once on A; rejected, expired, self and already consumed invites cannot authorize a different key. B is “Awaiting peer” until A completes pairing. A signature demonstrates possession; the out-of-band check establishes trust.
4. Save the pinned key, pair secret and local labels. Assign role 0 or 1 by lexicographic order of the raw public keys. Pairing is not based on IP, display name, server lookup or trust on first connection. Key change means explicit re-pairing with a new secret; never replace a pin automatically. Forget closes sessions and deletes pairing secrets. Ask separately whether to delete local history; it cannot erase another location's copy.

Store private keys and pairing secrets in the OS credential store when available. On Linux without a credential store, permit a documented local fallback: private app directory mode 0700, secret files mode 0600, atomic writes and no secret in SQLite, diagnostics or repo. Explicitly document that the fallback and local chat history are not encrypted at rest by TinCanClub; recommend disk encryption for that threat. Detect corrupt keys and require explicit recovery; never silently create a replacement.

## 4. Private rendezvous and session handshake

### 4.1 Meeting code versus key

Neither location's stable public key nor its friendly name is registered with the service. Canonical service ID is the configured HTTPS origin: lower-case scheme and ASCII host, default port omitted, explicit nondefault port retained, no path or trailing slash. Reject other URL forms in production; permit explicitly configured localhost HTTP only in test mode.

Derive the following from the 32-byte pair secret via HKDF-SHA-256; salt is the ASCII string TCC/1, each info field is independently domain-separated, variable fields use a 4-byte unsigned big-endian length prefix:

- Meeting code: 32 bytes from purpose “room” and canonical service ID; base64url without padding on the wire. Both peers derive the same code on a given service and different codes on another.
- Signal keys: 32 bytes from purpose “signal”, canonical service ID and sender role (one byte). Used only to protect signaling; never reused as identity keys.

A meeting code is an unguessable routing capability, not identity or authentication. Never log it. The signal keys stay on the devices. Servers can observe IP, timing and opaque room occupancy; peers learn connection addresses. Do not claim anonymity or metadata protection against correlation.

### 4.2 WebSocket protocol and limits

Expose GET /healthz and GET /v1/ws. Validate TLS certificates in clients. Use a configured TLS reverse proxy or native TLS for production; certificates/config are deployment inputs, not stored user state. No HTTP room listing or public lookup.

- The first WebSocket message within 5 s is Join(version, room, role). Enforce one active socket per role per room; duplicate role gets RoomUnavailable, with no silent eviction. When both slots are occupied, emit PeerPresent; a socket loss emits PeerLeft. PeerPresent is a hint, not authentication.
- Allow only Signal(version, opaque nonce, opaque ciphertext) after Join, and WebSocket ping/pong for liveness. Forward signals only to the opposite live socket in the same room. No backlog, disk writes, outbound webhook, or plaintext offer inspection. Signal to an absent peer yields PeerAbsent, with no enqueue. Never put meeting codes or secrets into HTTP paths. No user-visible identity assertions from this service.
- WebSocket ping every 15 s, drop an unresponsive socket after 45 s; remove slots immediately on disconnect and delete empty rooms. Use bounded queues (8 outbound frames per socket); a slow peer is disconnected and the sender gets no false delivery acknowledgment. Default caps: 64 KiB complete WS message, 512 active sockets, 8 sockets per source IP, 120 signal frames/minute per socket. Configuration can tighten these caps; use a trusted proxy's client IP handling only when explicitly configured. No content/identifiers/IP in application logs; ensure proxy access logging is disabled or explicitly documented. Counters and slots expire in memory, and health output contains no identifiers.
- Run one process per independent origin. Connecting through multiple replicas of one origin without shared room routing is unsupported. Restart deliberately drops all presence. Clients reconnect with jittered backoff (1–30 s), rejoin using their locally derived codes and do not replay old signals.

### 4.3 Session negotiation

In v1, role 0 is the offerer to avoid simultaneous offers; both clients can send once ready. Register concurrently on configured origins, select one shared origin with live presence at a time (lexicographically sorted among known shared origins), and bound each attempt to 20 s before trying another. Role 1 accepts one in-flight offer per pair, releases it on failure or timeout, and refuses duplicate attempts while Connected. No parallel live sessions for the same pair; no server synchronization. A connection made over one origin does not change the pinned identity.

Create a new RTCPeerConnection and fresh ephemeral DTLS certificate per attempt. Use non-trickle ICE for v1: finish bounded candidate gathering before sending each complete SDP, fail clearly on timeout, and reject relay candidates. Sign the offer and answer with the long-term Ed25519 keys:

- Base transcript fields in fixed order: protocol version, message kind, service ID, 32-byte room code, fresh 128-bit session ID, offerer public key, answerer public key, issue time in Unix seconds, and exact SDP bytes. The answer additionally includes SHA-256 of the canonical signed offer bytes, including its signature. Use length-prefixed byte fields (4-byte big-endian length) and fixed-width big-endian integers with explicit version/domain tags. Sign the exact bytes; do not sign reserialized JSON.
- Encrypt the signed transcript to the peer via XChaCha20-Poly1305 with a fresh random 24-byte nonce, the direction's signal key and associated data containing the version, service ID, room code and role. Do not publish the pinned public keys, certificate fingerprint or SDP in clear to rendezvous. Bind service ID and role consistently in both derivation and authentication.
- Before accepting SDP, verify framing, AEAD, pinned key, signature, role, recipient, time window (±120 s), and matching live session ID and offer hash. Reject repeated offer IDs within 5 min using a bounded cache; no stable session reuse across restart. Neither old SDP nor a stale offer may cause a Ready state. Log only coarse failure codes. Include signed transcript test vectors in implementation.
- Require the signed SDP DTLS fingerprint and rely on the transport to verify the peer certificate against it. Reject conflicted fingerprints or unsupported SDP configurations. Call the channel Ready only after the actual non-relay pair is selected, authenticated DTLS/SCTP is established, and both endpoints exchange a versioned Hello carrying the expected session ID. If ICE fails, show “Online, but no direct path”. Do not fall back silently, and do not treat presence as proof of trust.

See [ICE (RFC 8445)](https://www.rfc-editor.org/rfc/rfc8445), [WebRTC security (RFC 8827)](https://www.rfc-editor.org/rfc/rfc8827.html) and [WebRTC data channels (RFC 8831)](https://www.rfc-editor.org/rfc/rfc8831).

## 5. Desktop experience and data protocol

Single window: left sidebar lists paired channels and their status; main pane shows the conversation, file cards and timestamps; composer at bottom has text input and Attach. Screens for first run, pairing, connection settings and forget/re-pair are secondary. Friendly labels are local only. Use keyboard navigation, obvious focus and accessible text status (never color alone). The network worker sends typed events through a bounded queue; the UI thread never reads files, performs hashing or calls the network.

Use two reliable ordered RTC data channels negotiated by the offerer with labels tcc-control-v1 and tcc-file-v1. One conversation in the UI, two data lanes so attachment work does not block the composer. File bulk frames use bounded chunks and pumping; acceptance must demonstrate control messages are responsive under load, not assume streams alone eliminate transport head-of-line blocking. Before Ready, allow only Hello on the control lane and no application payload. File messages before acceptance, unknown channel labels, excess lengths and invalid protocol versions fail closed.

Control frames use bounded UTF-8 JSON with version/type and explicit fields; max 16 KiB, text max 8 KiB UTF-8. Reject duplicate required fields and malformed IDs. Generate unpredictable 128-bit message/transfer IDs using OS randomness. Control types:

| Type | Fields and behavior |
|---|---|
| Hello | Session ID and protocol version |
| Chat | Message ID and plain text; display untrusted text without markup execution |
| ChatAck | Message ID; send after successful insert into recipient's local history |
| FileOffer | Transfer ID, display basename, exact byte length and SHA-256 |
| FileAccept / FileReject | Transfer ID; sender sends no chunks until accepted |
| FileFinish | Transfer ID; sender has queued all chunks; may arrive before final file frame |
| FileReceipt | Transfer ID, verified length and SHA-256; only after successful destination commit |
| FileCancel / FileError | Transfer ID, bounded reason code; reject trailing frames for it |

Deduplicate chats by channel, sender and message ID in SQLite. Never append duplicates on retransmission; acknowledge a valid previous insert. If an acknowledgment is lost, status is **unconfirmed**, not proof of failure or receipt. No automatic application-level retries across sessions. Composer remains editable when disconnected; Send and Attach are unavailable. Previously sent items may become unconfirmed on disconnect; allow deliberate user retry, not an offline queue. History persists locally; no cross-device replay. UI states distinguish disconnected, peer present, negotiating, connected direct, and no direct path.

## 6. Bidirectional attachments

- V1 limit: 100 MiB per file, one active outbound and one active inbound per channel, and only one live conversation in the first UI implementation. An offer is quoted in chat; explicit Accept requires choosing a destination. Default rejection/expiry after 60 s without acceptance. Distinguish offered, hashing, waiting, sending/receiving, verifying, saved, rejected, cancelled, failed and unconfirmed.
- Before offering, obtain a stable local snapshot in a private temporary directory and hash it with a bounded streaming reader. Copy at most the allowed size, reject if size is exceeded, and enforce a local cap on concurrent staging. Never accept incoming files automatically, open them, extract archives or follow paths supplied by the peer.
- File lane binary frame = transfer ID (16 bytes), byte offset (unsigned 64-bit big-endian), then 1–16 KiB payload. Enforce strictly sequential offsets, declared byte count, known accepted transfer ID and per-frame cap; zero-byte files use no binary frames. Throttle at a 256 KiB transport high-water mark and resume below 64 KiB, keeping control messages independent. No unbounded task creation, buffering or whole-file reads.
- Treat the offered name as display metadata: validate length, reject controls and path separators, and never turn it into a path without explicit local chooser output. Write exclusively to a private partial file in the chosen destination directory, stream SHA-256, and check finish marker, byte count and hash. Because the lanes are independent, wait for both the finish marker and complete payload. Atomically publish with **no overwrite**, failing on a destination race; flush/sync before claiming the file is saved. Then send FileReceipt. Sender displays Received only after a matching receipt. If saved but the receipt is lost, receiver shows Saved and sender shows Unconfirmed. Inactivity timeout 30 s during data transfer; explicit cancel or disconnect closes handles and cleans up partial/staged files. Startup cleans only the application's own abandoned staging files and recorded partials after validation; never delete arbitrary files.

## 7. Build order and acceptance

1. **Transport spike:** no GUI beyond optional harness; loopback, real pair, authentication, direct selected pair, no TURN configuration. Document actual tested networks and candidate types without publishing addresses. If neither direct path works, the test must fail clearly; no network or firewall changes are part of the task.
2. **Thin chat slice:** fresh profiles, pairing and pinning, two Rust processes using rendezvous, one text in each direction, correct persisted delivery state, restart readback and disconnect behavior. Ship this slice before adding attachment polish.
3. **Attachments:** simultaneous opposite-direction sends of different synthetic files, chat while bulk is active, receiver choice, SHA-256 match and truthful status. Test zero-byte and maximum-size fixtures, too-large rejection, user decline, cancelled transfer, disk-write failure, invalid digest/offset, collision, lost receipt and interruption mid-file.
4. **Resilience and privacy:** reject wrong key, tampered signed offer, replay, swapped answer, wrong fingerprint, untrusted TLS and oversized signaling. Unpaired device cannot establish Ready even if it knows a meeting code. Verify room A cannot receive room B events. Verify different service codes for the same pair, reconnection on restart, process with read-only filesystem and no data volume, and established chat continuing during rendezvous restart. Verify server logs and captured application signaling contain no names, keys, filenames, plaintext text or file bytes. Test no-common-origin as unavailable and common backup origin as connectable.
5. **Desktop acceptance on the HX90 and Slimbook:** run on the separate networks with TURN off, show both apps in Connected direct state, send chat and verified files both ways, terminate one client mid-transfer and inspect both histories. Relaunch both; confirm prior local chat but no offline delivery. Record OS/display stack, source revision, exact transport verdict, and any untested target. Never report a mocked or same-host run as the cross-network result.

Repository deliverables after implementation: workspace sources, Cargo.lock, README with local run/pairing instructions, endpoint configuration example, simple single-instance deployment example, protocol test vectors, a headless integration harness and an acceptance checklist. CI runs format, clippy, unit and loopback integration checks; the live two-host check stays opt-in. This specification does not authorize deploying a public service or changing either device's network configuration.
