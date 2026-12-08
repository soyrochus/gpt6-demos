"""Regenerate the public TCC-I2 fixture with Python cryptography (no Rust code)."""
import base64
import hashlib
import hmac
import json
import struct
from pathlib import Path

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ed25519, x25519
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives.kdf.hkdf import HKDF


def field(value):
    return struct.pack(">I", len(value)) + value


def b64(value):
    return base64.urlsafe_b64encode(value).rstrip(b"=").decode()


def public(key):
    return key.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)


def sha256(value):
    return hashlib.sha256(value).digest()


def derive(chaining_key, value, count):
    key = hmac.digest(chaining_key, value, "sha256")
    outputs = []
    previous = b""
    for index in range(1, count + 1):
        previous = hmac.digest(key, previous + bytes([index]), "sha256")
        outputs.append(previous)
    return outputs


inviter, joiner = [ed25519.Ed25519PrivateKey.from_private_bytes(bytes([n]) * 32) for n in (1, 2)]
origin = b"https://meet.example.org"
secret = bytes([3]) * 32
tx = bytes([6]) * 16
body = (b"TCC/invite2" + bytes([4]) * 16 + public(inviter) + secret
        + struct.pack(">QB", 2000000000, 1) + field(origin))
prologue = b"TCC/enroll2" + sha256(body) + field(origin)
room = HKDF(algorithm=hashes.SHA256(), length=32, salt=b"TCC/room2", info=prologue).derive(secret)

# Noise revision 34, NNpsk0. Each MixKey resets the AEAD counter.
name = b"Noise_NNpsk0_25519_ChaChaPoly_SHA256"
ck = sha256(name) if len(name) > 32 else name.ljust(32, b"\0")
h = sha256(ck + prologue)
ck, mix, _ = derive(ck, secret, 3)
h = sha256(h + mix)
initiator, responder = [x25519.X25519PrivateKey.from_private_bytes(bytes([n]) * 32) for n in (7, 8)]
messages = []
for key, data in [(initiator, public(joiner) + tx), (responder, b"")]:
    ephemeral = public(key)
    h = sha256(h + ephemeral)
    ck, cipher_key = derive(ck, ephemeral, 2)
    if key is responder:
        ck, cipher_key = derive(ck, responder.exchange(initiator.public_key()), 2)
    ciphertext = ChaCha20Poly1305(cipher_key).encrypt(bytes(12), data, h)
    h = sha256(h + ciphertext)
    messages.append(b64(ephemeral + ciphertext))

proof = b"TCC/proof2" + h + public(inviter) + public(joiner) + tx + bytes([1]) + field(b"Home")
fixture = dict(token="tcc2." + b64(body + inviter.sign(body)), room=b64(room),
               messages=messages, handshake_hash=b64(h), joiner_proof=b64(joiner.sign(proof) + b"Home"),
               code=sha256(b"TCC/contact2" + b"".join(sorted((public(inviter), public(joiner))))).hex().upper())
Path(__file__).with_name("enrollment2.json").write_text(json.dumps(fixture, indent=2) + "\n")
