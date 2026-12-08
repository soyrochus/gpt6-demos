# TinCanClub

TinCanClub pairs two installations for direct text chat and accepted file transfers. The local development environment runs two native Iced windows and one in-memory rendezvous process on a single Linux machine.

<a href="../images/tincanclub.png"><img src="../images/tincanclub.png" alt="The Home window connected directly to Studio, with a conversation and controls to accept or decline session-notes.txt" width="640"></a>

## Run locally

Use Rust 1.100 or later, Python 3 and a Wayland or X11 session. On Ubuntu the build needs a C toolchain, pkg-config, libdbus-1-dev, libwayland-dev and libxkbcommon-dev. The desktop uses the XDG file chooser, with Zenity as a fallback.

From this directory, fetch the locked dependencies once on a new machine, then start the launcher.

```sh
cargo fetch --locked
./dev-local
```

The launcher builds offline. It binds rendezvous to loopback, gathers only loopback ICE candidates, disables ICE multicast DNS and uses an empty STUN list. It opens **Studio** and **Home**. On their first launch, the launcher hands one invitation from Studio to Home. The two native clients complete pairing through the running rendezvous. Subsequent launches reuse the identities and history. Closing one window lets you inspect the disconnected peer. Close both windows or press Ctrl+C in the launcher terminal to stop the environment.

Wait for **Connected direct** in both windows. Send a message. Choose **Attach** in either window and **Accept and save…** in the other. Choose a new destination filename. **Saved** means the receiver verified and published the file. **Received** on the sender means the receiver returned its matching receipt.

By default the two profiles live under `$XDG_DATA_HOME/tincanclub-dev/paired`, falling back to `~/.local/share/tincanclub-dev/paired`. Use `--profiles DIR` for another profile root or `--port 8788` if the default port is occupied.

### Exercise pairing by hand

```sh
./dev-local --manual
```

Manual mode uses a separate pair of persistent profiles. Choose a fresh `--profiles DIR` to repeat first run.

1. In Studio, choose **Invitations → Create invitation → Copy invitation**. Send this one value through a private channel you trust. The first device to use it can pair with yours.
2. In Home, choose **Invitations → Use an invitation**, paste, and choose **Join location**. The locations remember each other and connect automatically when both are online. **Connected direct** enables chat and file offers.
3. To try deferred pairing, quit Studio after copying. Home shows **Waiting for inviter**. Restart either installation with the same profile to resume. Studio lists its outstanding invitations until they expire after 24 hours, are revoked individually, or are used.

For an independent identity check, open **Verify contact** from the conversation details or **Connection settings** and compare the code on a separate trusted channel. To associate a replacement device with a saved location, open the original location’s settings, choose **Review a replacement key…**, paste its fresh invitation, and choose **Pair again** after checking the change. Earlier history stays under the old key.

Upgrade both clients and the rendezvous for new invitations. Existing established TCC/1 pairs keep their keys and history. Old pending invitations and incomplete manual exchanges require a fresh invitation.

## Run components separately

From this directory, start the server in one terminal and a client in another. Each script runs in the foreground.

```sh
./start-server.sh
```

```sh
./start-client.sh
```

For a second client, run `./start-client.sh home` in a third terminal. The default client is Studio. The two default profile directories are `$XDG_DATA_HOME/tcc-studio` and `$XDG_DATA_HOME/tcc-home`, with `~/.local/share` as the default data directory.

To choose specific profiles, run the following commands in separate client terminals.

```sh
./start-client.sh studio --profile "$HOME/.local/share/tcc-test/studio"
./start-client.sh home --profile "$HOME/.local/share/tcc-test/home"
```

Each running client needs its own directory. `--profile DIR` takes precedence over `TCC_PROFILE` and creates the directory on first use. Pair the two new locations using the manual steps above. Reuse those same paths on later runs to keep their identities and history.

The service exposes `GET /healthz` and the `/v1/ws` WebSocket endpoint. `TCC_ORIGIN` sets the initial local origin, which defaults to `http://127.0.0.1:8787`. `TCC_ENDPOINTS` can point to an endpoint configuration for a fresh profile. Change existing settings in the UI. The launcher sets its two development profiles to its chosen origin on each run. [Local endpoint example](examples/endpoints.local.json)

For a packaged release, provision the operator’s HTTPS rendezvous with `TCC_DEFAULT_ORIGIN` at build time or install the common endpoint configuration at `/etc/tincanclub/endpoints.json`. A runtime `TCC_ORIGIN` or `TCC_ENDPOINTS` can seed a fresh profile. The source launcher selects a provisioned HTTPS origin automatically. For a custom production endpoint file, run `./start-client.sh --remote` with `TCC_ENDPOINTS` set. The source distribution supplies a loopback service for development. It includes no hosted public rendezvous. An imported invite uses only origins already approved by the local installation.

Outside local mode, use HTTPS origins and explicitly configured `stun:` endpoints. The desktop accepts space-separated lists in Connection settings. It registers concurrently at up to eight independent origins, pins each peer locally and uses a single active conversation. TURN and relay candidates are rejected.

## Security and storage

Enrollment uses Noise_NNpsk0_25519_ChaChaPoly_SHA256 and signatures from both devices. A used invite cannot derive the saved pair’s secret. Pending invitations, incomplete joins and bounded recovery records persist in the existing credential store. [Enrollment protocol and acceptance criteria](specs/002-spec-simplify-invitation-and-connection.md)

TCC/1 uses Ed25519 identity keys, signed offer and answer transcripts, HKDF-SHA-256 direction keys and XChaCha20-Poly1305 signaling encryption. WebRTC DTLS/SCTP protects chat and file bytes. Before enabling Send, the adapter checks the selected ICE pair, hashes the actual remote DTLS certificate against the signed fingerprint and exchanges session-bound Hello messages on the control channel. The service receives a per-origin routing capability and encrypted setup messages. It can observe addresses, occupancy and timing.

**TCC/1 provides classical public-key security.** Its elliptic-curve DTLS key exchange and Ed25519 signatures do not provide post-quantum protection. Captured transport traffic is exposed to future attacks on classical key exchange. A post-quantum protocol revision would need interoperable key establishment, authentication and downgrade protection. [NIST ML-KEM](https://csrc.nist.gov/pubs/fips/203/final) · [NIST ML-DSA](https://csrc.nist.gov/pubs/fips/204/final)

Normal profiles use Linux Secret Service when available at creation. The explicit local development profile uses the file fallback. That fallback stores the signing seed, pending invitations and pair secrets in an atomically replaced 0600 file inside a 0700 directory. SQLite stores local chat and transfer history. The fallback and chat history are unencrypted at rest. Use disk encryption when local disk access is a threat. Protect backups and invitation clipboard contents as secrets.

The public identity marker binds a profile to its signing key and chosen credential backend. If a profile fails to open, first close any other process using it and unlock the configured credential store. Recover a damaged or missing identity by restoring the matching profile and credential from backup. To create a replacement identity, explicitly choose a fresh profile directory and re-pair after checking new fingerprints. The client refuses a mismatched key.

File snapshots use unnamed temporary files. A receiver writes into a private temporary file in the chosen directory, verifies length and SHA-256, syncs the data, publishes without overwriting an existing path and syncs the directory before sending the receipt. Startup checks recorded filenames and file identities before removing abandoned partials. Chats awaiting acknowledgments become **Unconfirmed** on interruption. Retry is a deliberate action using the original message ID.

## Workspace and verification

| Package | Purpose |
| --- | --- |
| `tincanclub-protocol` | TCC/1 wire types, bounds, signatures and independent transcript fixtures |
| `tincanclub-core` | Identity storage, SQLite history, WebRTC adapter, negotiation, transfers and shared UI worker |
| `tincanclub-desktop` | Iced application and native file choosers |
| `tincanclub-rendezvous` | Axum WebSockets, bounded in-memory roles, leases and forwarding |

The tested Rust floor is 1.100.0. The lockfile pins Iced 0.14.0, Tokio 1.54.1, Axum 0.8.9, webrtc-rs 0.17.3 and rusqlite 0.38.0. [Cargo.lock](Cargo.lock)

```sh
cargo fmt --all -- --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
cargo test --offline --locked --workspace
```

The headless harness starts two actual peer processes, uses the desktop worker, verifies simultaneous files and chat during bulk transfer, and reopens both histories. It includes a separate abrupt receiver-exit test. To exercise the 100 MiB boundary over the real transport, run the following.

```sh
TCC_HARNESS_MAX=1 cargo test --offline --locked -p tincanclub-core \
  --test local_processes two_processes_bulk_chat_and_restart -- --nocapture
```

See the [acceptance record](ACCEPTANCE.md) and [protocol fixtures](protocol/fixtures/tcc1.json).

## Single-instance deployment example

The local launcher includes everything needed for development. For an operator-managed origin, build the release rendezvous binary, install it at the path in the example unit, and terminate TLS at a reverse proxy pointing to its loopback listener. Run one service process per origin. Keep proxy access logging disabled. The service uses the TCP source address for its per-IP limit and ignores forwarded headers, so connections through the same proxy share that limit. [systemd unit](deploy/tincanclub-rendezvous.service) · [Caddy example](deploy/Caddyfile.example)

| Environment variable | Default |
| --- | --- |
| `TCC_LISTEN` | `127.0.0.1:8787` |
| `TCC_SOCKETS` | 512 |
| `TCC_PER_IP` | 8 |
| `TCC_SIGNALS_PER_MINUTE` | 120 |
| `TCC_MESSAGE_BYTES` | 65536 |

Limits can be tightened. Restart drops the room registry. An established direct session continues independently and a later connection obtains a fresh certificate, session ID and signed SDP.
