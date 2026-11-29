# Security: WPA2

> **This implementation has not been independently reviewed.** Study it; do not trust it with anything that matters.

Radio is audible to everyone nearby. WPA2 with a pre-shared key gives each station its own encryption key, proves
that both ends know the pass-phrase without sending it, and detects forged or repeated frames.

(Some radio services forbid encryption. US amateur rules, for example, generally prohibit messages encoded to obscure
their meaning; the access point therefore also runs open networks.)

## From pass-phrase to key

```rust,ignore
{{#include ../../../crates/wifi-mac/src/security/kdf.rs:from_passphrase}}
```

The 4096 rounds make each guess slower. That is modest protection: anyone who records one handshake can try guesses
offline, so the pass-phrase's length is what protects the network.

## The four-way handshake

Both ends now hold the same master key, but using it directly for every session would be fragile. Each side
contributes a fresh random number (a **nonce**), and both derive the session's keys:

```rust,ignore
{{#include ../../../crates/wifi-mac/src/security/kdf.rs:prf}}

{{#include ../../../crates/wifi-mac/src/security/kdf.rs:pairwise}}
```

| Message | Direction | Carries | Protected by |
|---|---|---|---|
| 1 | AP to station | AP's nonce | nothing |
| 2 | station to AP | station's nonce, its security choices | a check value |
| 3 | AP to station | the AP's security element, the group key (encrypted) | a check value |
| 4 | station to AP | confirmation | a check value |

The check values are computed with part of the derived key, so message 2 proves the station knows the pass-phrase, and
message 3 proves the access point does. The security elements are repeated under that protection so that nobody can
have talked the two ends into weaker choices than they would make.

```rust,ignore
{{#include ../../../crates/wifi-mac/src/security/authenticator.rs:receive}}
```

Comparing check values must take the same time whether the first or the last octet differs, or the timing leaks how
close a forgery came:

```rust,ignore
{{#include ../../../crates/wifi-mac/src/security/eapol.rs:verify}}
```

### The lost fourth message

If message 4 is lost, the access point repeats message 3. By then the station has installed its key, and it may send
the repeated message 4 *encrypted*, to an access point that has not installed the key yet. The first version of this
code rejected that frame; the handshake would then have failed on a noisy link. It now accepts exactly that case, and
nothing else, under the pending key.

## CCMP: encrypting frames

Data is protected with AES in **CCM** mode, which encrypts and authenticates at once. Two inputs matter besides the
key:

- the **nonce**, built from the transmitter's address and a **packet number** that goes up with every frame. Using one
  packet number twice under one key destroys the secrecy of both frames. (The 2017 "KRACK" attacks made devices do
  exactly that by replaying handshake messages; here a key is installed once.)
- the **additional authenticated data**, the parts of the header that must not be altered but cannot be encrypted.
  Fields that legitimately change between retransmissions are masked.

```rust,ignore
{{#include ../../../crates/wifi-mac/src/security/ccmp.rs:additional_data}}

{{#include ../../../crates/wifi-mac/src/security/ccmp.rs:encrypt}}
```

The receiver remembers the last packet number it accepted and refuses anything not larger, which stops **replay**.

## What we use and what we wrote

The primitives (AES, SHA-1, HMAC, PBKDF2, CCM, key wrap) come from the RustCrypto project's libraries; writing one's
own ciphers is how timing leaks happen. The protocol around them is ours and is tested against the standard's example
values (Annex J) for key derivation and one encrypted frame, and RFC 3394 for key wrap.

## Exercises

1. Why do both sides contribute a nonce?
2. A recording of a handshake lets an attacker test pass-phrases. Estimate the time to try all 8-character lowercase
   pass-phrases at one million guesses a second.
3. Why is the group key sent inside the handshake rather than derived by each station?
4. What can an attacker who knows the pass-phrase learn about other stations' traffic?
5. WPA3 replaces this handshake's key agreement. What weakness above does it address?
