# TCC/1 fixtures

[tcc1.json](tcc1.json) uses deterministic, public test seeds. The offer and answer were generated independently with Python cryptography and checked byte-for-byte against the Rust implementation. The short SDP strings exercise transcript encoding only. The loopback tests generate complete SDP and real certificates.

Integers are unsigned big-endian. A variable byte field begins with a four-byte length. Fixed-width fields have no length prefix. The version and sender role each occupy one byte.

| Encoding | Fields in order |
| --- | --- |
| HKDF info for room | Length-prefixed ASCII `room`, length-prefixed canonical origin |
| HKDF info for signal key | Length-prefixed ASCII `signal`, length-prefixed canonical origin, sender role |
| Signed transcript | Literal `TCC/sdp`, version, kind (0 offer or 1 answer), length-prefixed origin, 32-byte room, 16-byte session, two sorted 32-byte public keys, eight-byte Unix time, length-prefixed exact SDP, then the 32-byte signed-offer hash for answers |
| Signed bytes | Transcript followed by the 64-byte Ed25519 signature |
| AEAD associated data | Literal `TCC/signal`, version, length-prefixed origin, 32-byte room, sender role |
| Invitation | Literal `TCC/invite`, version, 16-byte invite ID, inviter public key, 32-byte secret, eight-byte expiry, signature |
| Reply | Literal `TCC/reply`, version, 16-byte invite ID, inviter public key, responder public key, eight-byte expiry, signature |

HKDF uses SHA-256 and the salt `TCC/1`. The two direction keys have independent info inputs. The XChaCha20-Poly1305 nonce has 24 random bytes. In the fixture, fields labeled `hex`, digests, seeds, public keys and signal keys use hexadecimal for inspection. Room codes and all binary JSON wire fields use unpadded base64url.

Signaling and control messages use UTF-8 JSON in a versioned envelope. For example, this synthetic control frame carries a 16-byte all-zero session ID.

```json
{"version":1,"body":{"type":"Hello","session":"AAAAAAAAAAAAAAAAAAAAAA"}}
```

The control and file channels carry binary SCTP messages. A file frame begins with a raw 16-byte transfer ID followed by an eight-byte offset and one to 16384 payload bytes. The complete WebSocket and control limits apply to encoded bytes. [Protocol definitions](../src/lib.rs)


The TCC-I2 fixture in [enrollment2.json](enrollment2.json) covers the signed invitation, room, deterministic Noise handshake messages and channel binding, Ed25519 device proof and symmetric safety code. Regenerate it with Python and the cryptography package using [make_enrollment2.py](make_enrollment2.py). All seeds, ephemerals and secrets in this fixture are public test values.
