# Local acceptance record

## Single-invitation enrollment · 2026-12-08

On Linux with Rust 1.100.1, two native Iced clients on an isolated X11 display completed **Create invitation → Copy invitation → Join location** using the system clipboard. Each profile contained one saved peer. The Home window showed **Connected direct** with host/host ICE candidates. This run used the local rendezvous and loopback network.

The native worker tests cover a join while the inviter is absent, restart of a waiting recipient, loss of the encrypted commit after the inviter’s durable write, and recovery after restarting both clients. Two claimants using separate origins produced one winning device. Storage tests cover per-invite revocation, expired admissions, post-expiry recovery by the winner, migration of TCC/1 profiles, local verification and explicit key replacement with separate history. The byte-level interoperability check uses an independent Python fixture for Noise and the signed invitation. [Enrollment tests](core/tests/enrollment.rs) · [Storage tests](core/tests/storage.rs) · [Protocol fixture](protocol/fixtures/enrollment2.json)

## Initial TCC/1 acceptance · 2026-12-07

Tested on 2026-12-07 on the Slimbook, Ubuntu 26.04.1 LTS, Linux x86_64, with rustc and Cargo 1.100.0. Implementation revision `4e8eae09ed3ba98b3aad6791f7143da55e3e0acd`.

**Transport verdict.** Two independent location processes reached Connected direct through the local rendezvous. Each adapter reported **host / host** from its selected ICE pair, verified the actual remote certificate against the signed fingerprint and exchanged session-bound Hello frames. ICE used loopback interfaces only, with STUN, TURN and multicast discovery disabled.

## Completed checks

| Check | Observed result |
| --- | --- |
| Native desktop on X11 | Two Iced windows on a private Xvfb display exchanged chat through their composers. Both SQLite histories recorded both messages as Received. The sender used the native Open dialog, the receiver used Accept and the native Save dialog, and the saved bytes matched the source. |
| Native desktop on Wayland | The launcher opened two clients on a private GNOME Shell Wayland compositor. The awaiting location completed the authenticated session and cleared its pending pairing state. |
| Authentication and privacy | A validly signed substituted fingerprint failed to reach Ready. Tests rejected a wrong pin or signal key, tampered signature, stale transcript, repeated offer ID, swapped answer binding, untrusted TLS certificate and invalid frame sizes. Knowledge of the room alone failed to establish a session. |
| Rendezvous captures | During the two-process transfer the local test observer saw the expected Join and encrypted Signal messages. It checked for the fixture keys, pairing secret, SDP markers, chat and attachment markers in forwarded bytes. The server process produced empty stdout and stderr in the restart test. |
| Presence and caps | Duplicate roles were refused. Different rooms remained isolated. Sending to an absent peer produced PeerAbsent and no later backlog. Exceeding a connection’s signal rate or WS message limit released its role. |
| Multiple origins | Peers with disjoint origins stayed unavailable. A common backup origin connected. One pair secret produced distinct room codes on different origins. |
| Service restart | The service process was killed, chat crossed the established direct session during the outage, and the restarted process supported a fresh session after the old session closed. The service also passed with filesystem mutation denied by Linux Landlock and an empty, read-only working directory. |
| Concurrent transfers | Two processes exchanged independent synthetic files. The boundary run sent 100 MiB and 8 MiB in opposite directions. Chat acknowledgments arrived while each outbound transfer was still sending. Destination digests and persisted receipt states matched. |
| File boundaries and failures | Zero-byte publication and receipt, oversized source rejection, stable snapshots, decline, cancellation, invalid digest, offset and ID, ENOSPC on write, destination creation failure, and a publication-time filename collision were exercised. The collision preserved the pre-existing file. |
| Interrupted delivery | Terminating the receiver mid-file left the sender Unconfirmed. Reopening the receiver removed its recorded partial and showed Cancelled. Dropping a real receipt for a successfully saved zero-byte file left Saved on the receiver and Unconfirmed on the sender. |
| Identity and history | Tests covered manual fingerprint confirmation through the pairing API, one-time invitation consumption, expired and self invitations, revocation, corrupt identity refusal, private-file permissions, deduplication, history retention on forget and restart readback. |
| Build | Locked offline workspace build, rustfmt, Clippy with warnings denied, and the full local test suite passed. |

## Reproduce

Run the following in `tincanclub/` after fetching dependencies. The two environment switches exercise the maximum-size transfer and apply filesystem write restrictions to the rendezvous subprocess. The latter requires a Linux kernel with Landlock and a version of `setpriv` supporting `--landlock-access`.

```sh
cargo fmt --all -- --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
TCC_HARNESS_MAX=1 TCC_READ_ONLY=1 cargo test --offline --locked --workspace
./dev-local
```

To exercise the GUI manually, send a message from each window and inspect both receipt labels. Offer a different file from each side, choose new destination paths and send chat during transfer. Close one client during a larger transfer and relaunch using the same profile directory. The manual invitation flow is available through `./dev-local --manual`. [Run and pairing instructions](README.md)

## Remaining external checks

The HX90/Slimbook cross-network run is outside this local development pass. No NAT traversal result, remote candidate type, public deployment or deployed reverse-proxy behavior was measured here. The native file-chooser exercise used X11. The Wayland run covered startup and pairing completion. The local runs used the private-file credential backend. The production Secret Service backend and its unlock dialogs require a separate desktop check.
