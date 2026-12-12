---
name: x0x
description: Baseline for building on the x0x mesh daemon (x0xd) from a Tauri/Rust app — embedded daemon lifecycle on mobile and desktop, filesystem config discovery, self-healing REST client, SSE/WS event streams, /agent/sign domain separation, KV store write-authority, DMs, honest limits, and version pins. Invoke before touching any code that starts, discovers, talks to, or subscribes to x0xd, or before bumping the x0x crate. Distilled from earlier mobile/desktop work on x0x (incidents dated inline) and Daylight's daylight-x0x crate.
---

# x0x baseline

**What x0x is.** `x0xd` is Saorsa Labs' post-quantum mesh daemon: ML-DSA-65
agent identity, QUIC transport with NAT traversal, PlumTree gossip pub/sub,
ML-KEM-768-sealed durable direct messages, replicated CRDT KV stores and task
lists, GSS/TreeKEM encrypted named groups, and a loopback REST + SSE + WS
control plane. Apps never link crypto or networking themselves; they run or
find a daemon and speak HTTP to `127.0.0.1`. The crate on crates.io is
`x0x`; since 0.35 the whole daemon is also a library (`x0x::server::serve`).

**Re-source before trusting this file.** The surface moves ~30 releases a
quarter. The authority is `docs/api-reference.md` and `docs/adr/` at the
pinned release tag (`github.com/saorsa-labs/x0x`, tag `v<ver>`); the
published crate no longer ships `docs/` (checked at 0.59.0), only
`CHANGELOG.md`. Anything here that disagrees with the pinned version is
wrong here.

## 1. Two postures, one config

| | Embedded (in-process) | External daemon |
|---|---|---|
| Who starts it | the app, via `x0x::server::serve(DaemonConfig)` | the user / a supervisor: `x0xd --name <instance>` |
| Where state lives | `<app-data>/x0x-<instance>/` | `<platform data dir>/x0x-<instance>/` |
| When to use | mobile always; desktop when the app should be zero-install | dev machines; hosts that already run a fleet daemon |
| Discovery | identical: read `api.port` + `api-token` from the instance dir | identical |

The embedded server writes the same two files an external daemon writes, into
`data_dir`. Put `data_dir` at `<base>/x0x-<instance>/` and **every existing
discovery call site works against either posture**. Register `<base>` once at
boot (`set_discovery_base`) so later `Config::discover()` calls in the process
find the embedded daemon.

Exemplars: Daylight `crates/daylight-x0x/src/{config,embedded}.rs` (embeds
everywhere, ADR-0003); the alternative is a split lifecycle
(external on desktop via a macOS LaunchAgent — no Linux/Windows path —
embedded on mobile).

## 2. Embedded daemon contract (upstream ADR-0057 + field lessons)

```rust
let mut cfg = x0x::server::DaemonConfig::default();
cfg.api_address   = "127.0.0.1:0".parse()?;   // real port from handle.local_addr()
cfg.bind_address  = "[::]:0".parse()?;        // RANDOM QUIC port — see below
cfg.data_dir      = base.join(format!("x0x-{instance}"));
cfg.identity_dir  = Some(cfg.data_dir.join("identity"));   // no ~/.x0x fallback
cfg.instance_name = Some(instance.into());
cfg.network_id    = None;                     // prod plane; tests set their own
cfg.bootstrap_peers = if offline { Some(vec![]) } else { None }; // Some([]) = no seeds, None = global
let handle = x0x::server::serve(cfg).await?;  // self-update OFF in library mode
```

- **Random QUIC port per launch.** Upstream defaults to a fixed port. A phone
  relaunches constantly and must never collide with its own not-yet-released
  socket, a co-resident desktop daemon, or another embedded instance. NAT
  mappings do not survive app death on mobile anyway.
- **Relaunch races (retry, bounded).** `shutdown_and_wait()` can return before
  the QUIC socket is released (`Address already in use`, found 2026-08-02) and
  before the durable-history SQLite lock drops (`database is locked`, found
  2026-09-04). Retry `serve()` on either up to ~20 × 300 ms; anything longer
  is a real error.
- **Read `api-token` after `serve()` returns**, from `data_dir`; the port from
  `handle.local_addr()`. Empty token = fail, shut the handle down.
- **One process-wide daemon behind a mutex.** `ensure_embedded_daemon()` is a
  *health-checked* ensure: probe `/health` with a 2 s timeout; if the held
  daemon does not answer, shut it down and start a fresh one in place. A
  once-only cell that serves a dead daemon forever was the 2026-08-03 iOS bug
  ("Unreachable after backgrounding, only force-quit recovered").
- **Stop subscribers before the daemon.** SSE readers and WS clients drop
  first, then `shutdown()`. Otherwise they spin reconnecting into a dead port.
- **Version floor.** Pinned `x0x =0.59.0` (`rust-version = 1.95.0`; pin the
  toolchain) with `saorsa-pqc =0.5.2`, exactly one `saorsa-pqc` in the graph.
  `x0x` links `rusqlite`/`libsqlite3-sys` (`links = "sqlite3"`, exactly one
  version per graph) and `zip` (`links = "lzma"`; use deflate-only zip
  elsewhere). Cold `cargo check` of the daemon ≈ 2 min; a test binary ≈ 4 min.
- **One process per data dir (≥ 0.42).** The daemon holds
  `<data_dir>/instance.lock` and an identity-dir lock until its supervisor
  drain finishes, so a restart in place must await `shutdown_and_wait`
  before serving again.
- **Named instances and `network_id` (≥ 0.46).** The `x0xd` binary refuses
  a named instance whose config file sets no top-level `network_id`. The
  library `serve()` path has no config file and only warns, joining the
  production network; `tests/embedded.rs` pins that.
- **Network defaults that changed under you.** A Leaf with global direct
  reachability auto-promotes to Full gossip (`[network] auto_promote_public`,
  default on since 0.58; `DaemonNetworkConfig.auto_promote_public`). Leaf
  upload is capped at 3 Mbps by default (`max_upload_mbps`, 0.54). A Leaf
  without `relay_service_enabled` no longer relays for others, and the seed
  list dropped from 24 to 16 (both 0.49). `x0x::bootstrap` is gone (0.48).

## 3. Mobile lifecycle (the part that only breaks on a phone)

| Event | Do |
|---|---|
| App boot (Tauri `setup`) | `set_discovery_base(app_data_dir)`; `ensure_embedded_daemon` with retry 2 s → ×2 → cap 60 s (first boot races the filesystem); write every failure somewhere a human can read it in Settings |
| `WindowEvent::Resumed` in `on_window_event` (**not** `RunEvent::Resumed` — corrected 2026-09-05: on Tauri 2 mobile, tauri-runtime-wry 2.11.4 re-emits tao's Resumed/Suspended as `WindowEvent::Resumed`/`WindowEvent::Suspended`; `RunEvent::Resumed` is the desktop `StartCause::Poll` path and never fires on iOS) | `ensure_embedded_daemon` immediately (iOS killed the sockets on suspend); emit a webview event so page hooks refetch — events emitted while the webview was frozen are lost |
| `WindowEvent::Suspended` in `on_window_event` (primary, 2026-09-05); keep `WindowEvent::Focused(false)` only as a secondary trigger — it does not fire on backgrounding under the legacy UIApplication-delegate path | `quiesce_embedded_daemon()` unless a send is in flight. Founder battery incident 2026-08-19: 47 min on-screen vs 5 h 12 min background with the mesh churning on poor cellular |
| Watchdog (every ~20 s while foregrounded) | `ensure_embedded_daemon`; skip while backgrounded so it does not undo the quiesce |
| iOS `BGProcessingTask` | register it as the **first** statement of `setup` (Apple requires registration before `applicationDidFinishLaunching` returns); the handler never touches x0x |

Android Doze and iOS suspension behaviour of the daemon itself is inherited
from upstream and **must be verified on a device**; no CI target sees it.
`aarch64-apple-ios-sim` compiling is not proof `aarch64-apple-ios` does — gate
both.

## 4. Client resilience

- **Hold one `Arc<Client>` for the process life**, with a shared
  `RwLock<Endpoint>` inside so every holder sees a heal.
- **Heal only on transport errors** (`is_connect() || is_timeout()`), never on
  4xx/5xx. On transport error: re-read `api.port`/`api-token`; if changed,
  retry once on the new address; if unchanged, sleep ~900 ms and retry once
  anyway (mid-restart on the same port is the common mobile transient,
  2026-08-12).
- **`pool_max_idle_per_host(0)`.** A pooled loopback connection the daemon
  already closed fails a body-carrying request *and* the retry (2026-08-15).
- **10 s request timeout on REST; connect-timeout only on streams.** A body
  timeout aborts an SSE stream before the first event.
- **`create_store` 409 is success.** The store already exists on every
  relaunch; propagating it disabled x0x on every phone launch (2026-08-04).

## 5. Events

- `GET /events` (gossip) frames: `event: message`, `data:
  {"type":"message","data":{subscription_id,topic,payload(b64),sender,verified,trust_level}}`.
- `GET /direct/events` (DMs) frames are **flat**:
  `{sender,machine_id,payload,received_at,verified,trust_decision}`; add
  `?backfill=N` to replay stored rows first, then a `live` marker.
- Authenticate streams with the `Authorization: Bearer` **header**. The
  `?token=` query form is for browser `EventSource` with a 10-minute session
  token only; the durable token in a URL is rejected (≥ 0.30) — this silently
  disabled a DM integration once (2026-07-18).
- **No replay on gossip.** The SSE broadcast delivers only to attached
  clients; subscriptions die with the daemon. A reader loops forever:
  reconnect with backoff 2 s → 5 min, **re-discover the address and
  re-subscribe on every attempt** (one-shot readers die permanently on every
  fresh phone boot).
- **Direct-message events carry no authoritative trust annotation.** Resolve
  the sender through your own policy before acting on a DM.
- WS (`/ws`, `/ws/direct`) is an alternative with a JSON type-tagged protocol;
  if you use it, tear the reader down when the writer fails (full-duplex TCP
  lets the read side idle forever after writes die, 2026-08-29).
- **Response envelopes are not uniform.** `GET /agent/card` returns
  `{ok, card:{…}, link}`, not a flat card; store create/join returns
  `{ok, id, ownership_info}` with **no `topic`** (only `GET /stores` adds
  it). Do not assume the "flattened" rule for every route; check
  `src/server/routes/*.rs` in the pinned crate (found 2026-09-05, F-1).

## 6. Signing: `/agent/sign` and domain separation

- Request `{ "context": "<app>.<record>.v<n>", "payload_b64": … }`; `context`
  is **mandatory**, `[a-z0-9._-]{1,64}`, and a denylist rejects internal
  domain names. Payload ≤ 64 KiB (sign hashes/canonical records, not blobs).
  Durable-owner token only (a session or rider token gets 403).
- The daemon signs the DST
  `[0xF0] ‖ "x0x.external-agent-sign.v1" ‖ len(context):u32 BE ‖ context ‖ payload`
  (ADR-0054). It is provably disjoint from every internal x0x signing input.
- `/agent/verify` verifies any ML-DSA-65 signature over that DST given the
  public key — stateless, no key access.
- **Use the same DST for signatures you make in-process** (Daylight does, with
  `saorsa-pqc`): one verifier for device-key and app-key signatures, and the
  daemon can verify either. Do not invent a second framing; an older
  client-side `domain || 0x00 || payload` inside the payload is a legacy of
  the pre-#133 API and broke live signing when the daemon changed (a
  2026-06 incident).
- Canonicalize structured payloads yourself (RFC 8785 JSON in Daylight) and
  **verify the bytes as received**, never a re-serialized struct.

## 7. KV stores

- Policies: `signed` (owner-only writes, keys mutable), `append_only`
  (owner-only, keys immutable once observed), `self_keyed` (**no owner**;
  each agent writes only keys prefixed with its own 64-hex agent id —
  `<agent_id>` or `<agent_id>/…`; join with `policy: "self_keyed"` and no
  `expected_owner`). `self_keyed` is the open-directory primitive
  (x0x #340, shipped 0.41); before it, directories had to be hand-rolled
  anti-entropy over gossip (~700 lines in earlier work, all deletable now).
- `AccessPolicy::Encrypted` is **fail-closed and unusable** until encrypted
  sync lands (#341); never select it expecting confidentiality.
- Stores are LWW per key; task lists are OR-Set + LWW. Eventual, not
  immediate, across agents.
- A fresh joiner trusts the owner's current signed snapshot; rewrite
  detection for fresh joiners needs content chaining above the store.
- Snapshots persist to `<data_dir>/kv-stores/<id>.bin`; a failed snapshot
  write returns 500 and refuses further local writes (durability before
  announcement).
- Live-verified 2026-09-05 (F-1): join with `{"policy":"self_keyed"}`;
  409 "already joined" is success; keys are `<agent_id>` and
  `<agent_id>/<sub>` (`%2F`-encode the slash); a write under a foreign
  prefix is **403**; `GET /stores/:id/keys` returns
  `{ok, keys:[{key, content_type, content_hash, size, updated_at}]}`.
  Quotas: 64 keys / 256 KiB per agent; 64 KiB per value. Never trust a
  value unverified: `daylight-x0x::directory::verify_entry` checks both
  signatures and that the enrollment's agent id equals the key prefix.
- Deleting a key this replica does not hold answers **404** `key not found`
  (≥ 0.49; it was 500).

## 8. Direct messages

- `POST /direct/send` is **durable by default** (≥ 0.38): 200 means the
  recipient committed to its history store. `409
  recipient_ack_semantics_unavailable` = peer needs upgrading or you must
  send `require_durable_app_ack: false`; `409 idempotency_conflict` = same
  `logical_id`, different bytes, will never succeed — do not conflate the
  two. `409 recipient_capability_pending` / `recipient_capability_unavailable`
  (≥ 0.49) only hit payloads that carry a durable obligation (share grants,
  relays, offers), never ordinary DMs: nothing was sent; retry later.
- `logical_id` (`[a-z0-9._:-]{1,128}`) makes a resend after timeout/restart
  *the same request*. Only valid on durable sends.
- Payload cap ≈ 48 KiB (`dm::MAX_PAYLOAD_BYTES = 49_152`, unchanged at 0.59); chunk
  above it. Content bytes belong on Autonomi, not in DMs.
- `404 recipient_key_unavailable`: stranger with no KEM key or card.

## 9. Identity layers

`user.key` (owner, opt-in, never auto-generated) → `agent.key` (per daemon
instance; `agent_id` = domain-separated hash of the ML-DSA-65 key) →
`machine.key`. No key rotation keeps an `agent_id`; no recovery; the owner
key-move ceremony ships **disabled** (`/agent/move*` → 501). An app that
needs a rotatable, recoverable principal owns that key itself and *enrolls*
agents under it (Daylight ADR-0002; per-binary app keys are another option).
Four-word addresses come from `four-word-networking`'s `IdentityEncoder`
over the 32-byte id; pin the encoder version to x0xd's (2.7.0) so words
match across apps. Display only, never a key.

**Getting the agent's signing key (2026-09-05).** `GET /agent` returns
`agent_id`, `machine_id`, `user_id` and `kem_public_key_b64` only; the
ML-DSA-65 public key comes from `GET /agent/card` → `card.agent_public_key`
(**hex**) or from a `/agent/sign` response (`public_key_b64`).
`agent_id = SHA-256("AUTONOMI_PEER_ID_V2:" || pubkey)` (ant-quic
`derive_peer_id_from_public_key`); `daylight-x0x::enroll::agent_id_for_public_key`
reproduces it and the embedded test asserts it against the live daemon.
Re-check on every x0x bump.

## 10. Privacy and topics

- Gossip is **plaintext to every subscriber on the mesh**. Anything
  proprietary or personal goes in a sealed DM, a GSS group, or stays local.
- `local:` topics (≥ 0.22.1) never leave the daemon: same-machine IPC over
  the same `/publish` `/subscribe` `/events` API.
- Topic convention is dot-separated: `x0x.<ns>.<thing>.v<n>`; the `v<n>`
  is part of the contract.
- Daylight puts **pointers only** on gossip: a `Notice` (kind, content
  ref, thread root, supersedes, author, time) capped at 2 KiB, one topic
  per kind (`daylight.{publications,attestations,challenges,corrections,
  forecasts}.v1`, `daylight-x0x::notices`). The `author` in a notice is
  unverified until the record is fetched; `sender` is the agent.
- Named groups: GSS shared-secret epochs (rekey on remove; no per-message
  forward secrecy within an epoch) unless TreeKEM is enabled (ADR-0012);
  `/mls/*` paths are labels, check which plane the pinned version runs.

## 11. Honest limits (mirror these in product copy)

**x0x relays for reachability, not anonymity.** Three paths cross other
machines: the ant-quic MASQUE transport relay (always-on fallback for
symmetric NAT; forwards ciphertext; the far end sees the relay's IP, the
relay sees yours), gossip-inbox DMs (the default DM path; no direct
connection needed, so the recipient sees the last hop's IP — but every
forwarding peer sees the inbox topic and the envelope's cleartext
`sender_agent_id` / `sender_machine_id` / timestamp), and the ADR-0051
application peer relay (one hop, off by default, signed header names
source and destination). Identity announcements carry agent id, machine
id and reachable addresses; an opt-in `observed_prefix` reports a masked
/24. No path hides your IP from your first hop (often the operator
bootstrap fleet for NAT'd phones), none hides who-wrote-to-whom from
forwarders, and there is no mixing or cover traffic. ADR-0035's "Tor"
references are about relay seniority. The daemon exposes
no route to sign arbitrary bytes with the owner `user.key` — only
`/agent/sign` with the per-install agent key. Apps that need
unlinkability separate *what they publish as* from *the mesh identity
they publish through*, and treat the mesh identity as a rotatable
transport pseudonym (a fresh instance dir is a fresh agent).


No identity recovery or rotation at the agent layer · no offline queueing
for gossip · no total ordering · gossip trust annotations but none on DMs
· no global reputation · file transfer state is in-memory only, no resume,
no streaming · KV is LWW · no voice/video in the daemon.

## 12. Checklist before merging x0x-touching code

- [ ] Discovery reads `api.port` + `api-token`; nothing hardcodes a port.
- [ ] Embedded boot uses `127.0.0.1:0`, `[::]:0`, app-owned `data_dir` +
      `identity_dir`, bounded relaunch retry.
- [ ] `ensure` is health-checked; `Resumed` heals; `Focused(false)` quiesces.
- [ ] One `Arc<Client>`; transport-only heal; no idle pool; stream client has
      no body timeout.
- [ ] Event readers re-discover + re-subscribe on reconnect; DM senders
      resolved by policy.
- [ ] `/agent/sign` calls pass a context; in-process signatures use the same
      DST; verifiers check bytes as received **and** the signer binding.
- [ ] Directory data uses `self_keyed`; `Encrypted` never selected.
- [ ] `create_store` 409 treated as success; durable-DM 409s handled as two
      distinct states.
- [ ] `x0x`, `four-word-networking`, toolchain pinned; api-reference re-read
      on bump; any new endpoint shape tolerant of extra fields.
- [ ] Device-target build (`aarch64-apple-ios`, `aarch64-linux-android`) in
      the gate, not just the simulator.
- [ ] Bumping to x0x ≥ 0.60 (ADR-0027): the embedded config sets
      `network.auto_promote_public = false` and leaves
      `relay_service_enabled` unset or `false`, so no reporter device
      becomes a relay by itself.
- [ ] Bumping to x0x ≥ 0.62 (ADR-0027): nothing registers an AI agent
      harness (`/owner/harnesses`); `embedded_daemon_registers_no_agent_harnesses`
      still passes and still asserts an empty list. Harness, rider-inbox and
      wake endpoints stay development-only.
- [ ] Bumping to x0x ≥ 0.60 (anonymity, ADR-0009): the embedded config sets
      `port_mapping_enabled = false` (no UPnP/NAT-PMP/PCP router ports opened
      without the person knowing) and `mdns_enabled = false` (the daemon does
      not announce itself to everyone on the same Wi-Fi). Both are
      `pub(super)` on `DaemonConfig` at 0.62, so set them through serde
      (serialize the default, patch the keys, deserialize) until upstream
      exposes them; assert both in `tests/embedded.rs`.
- [ ] Bumping to x0x ≥ 0.61: review address advertising (relay public
      address in signed announcements, presence beacons, dial-back probes)
      against ADR-0009 before merging; a follow-up ADR if it widens what
      peers learn about a reporter or source device.
