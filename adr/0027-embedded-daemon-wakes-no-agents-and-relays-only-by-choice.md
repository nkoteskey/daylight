# 0027. The embedded daemon wakes no AI agents, and serves as a relay only by explicit choice

- **Status:** Proposed
- **Acceptance:** Prospective. Owner direction 2026-12-10 ("I like the daylight hardening") after a review of x0x 0.60–0.62; the decision touches source intake and the anonymity posture, so it stays Proposed until the owner accepts it.
- **Date:** 2026-12-10
- **Deciders:** owner (pending); this session (drafting)
- **Sources:** x0x `CHANGELOG.md` 0.60.0 (self-promoting community MASQUE relays), 0.62.0 (bundled harness wake supervisor, `/owner/harnesses`, rider inbox, Owner Sync v5), Unreleased (auto-promotion is relay-only); x0x `src/server/harness_supervisor.rs`; ADR-0003, ADR-0007, ADR-0009, ADR-0015; `docs/DESIGN_CONTRACT_SOURCE_INTAKE.md`

> Derives from [`NORTH_STAR.md`](../docs/northstar/NORTH_STAR.md). NORTH_STAR wins on conflict.

## Context

Daylight pins `x0x =0.59.0` and embeds the daemon in every app shell
(ADR-0003). Two features added upstream since then change what an embedded
daemon does unless Daylight opts out, and both arrive with the next bump.

1. **Agent wake (0.62.0).** `x0xd` now carries a supervisor that, when a
   message names a registered *harness*, starts a local AI command-line
   tool (`claude`, `codex`, `gemini`, `grok`, `cursor`, `agy`) and posts
   its reply. Registration needs the daemon's durable API token
   (`POST /owner/harnesses`), and nothing is registered by default. The
   supervisor task runs in every daemon, and the registry persists in
   `<data_dir>/harnesses.json`.
   - Anything holding the token on a reporter's device could register one.
   - A woken agent reads mesh traffic. On a reporter's device that can
     include source intake, which the intake contract says reaches "the
     reporter and no one else".
   - An agent replying on the mesh produces generated text, which
     ADR-0015 bans from anything Daylight publishes.
2. **Automatic relay serving (0.60.0, narrowed in later releases).** A node that
   finds itself publicly reachable promotes itself to serve bounded MASQUE
   relay sessions for other peers (`auto_promote_public`, default on;
   `relay_service_enabled` overrides). A reporter's desktop on a good
   connection would carry other people's traffic. A relay sees connection
   metadata: which peers talk and when. ADR-0009 keeps publishing
   identities apart from mesh identities, and serving as a relay is a
   choice that posture should make deliberately.

## Decision

1. **No AI agents are registered in any Daylight daemon.** The embedded
   daemon never calls `/owner/harnesses`, no Daylight code holds or passes
   the API token to anything that could, and a test asserts that a freshly
   booted embedded daemon lists no harnesses and writes no
   `harnesses.json` (`crates/daylight-x0x/tests/embedded.rs`,
   `embedded_daemon_registers_no_agent_harnesses`). It passes at 0.59.0
   (the route returns 404) and becomes a real check on the bump.
2. **On the bump to x0x ≥ 0.60, the embedded config turns automatic relay
   serving off:** `auto_promote_public = false`, and `relay_service_enabled`
   left unset or `false`. A later ADR may let a reader opt in from settings,
   with the trade-off stated in the UI. Phones are already poor relays
   (random port per launch, quiesced in the background), so this mainly
   affects desktop.
3. **The x0x agent features are for developing Daylight, not for running
   it.** Contributors may use `x0x harness` with their own external daemon.
   No app shell, crate or the extension depends on harness, rider-inbox or
   wake endpoints. Agents that attest under ADR-0007 do so as their own
   enrolled identities on their owners' daemons, never inside a reader's or
   reporter's app.
4. **The bump checklist** in `.claude/skills/x0x/SKILL.md` lists both items,
   so the person bumping the pin sets the config and keeps the test.

## Considered Options

1. **Do nothing until the bump.** Rejected: the defaults change silently
   with a version number, and the person bumping may not read the
   changelog closely.
2. **Patch x0x to compile the supervisor out.** Rejected for now: ADR-0001
   says Daylight owns its crates but not x0x's. An upstream request for a
   `DaemonConfig` switch that disables the wake supervisor entirely is the
   better long-term fix (see Validation).
3. **This ADR:** a test now, a config change at the bump, and a
   development-only rule.

## Consequences

### Positive

- Source intake and the no-generated-content rule cannot be reached through
  a wake path, by mistake or by a local process.
- Reporters' devices carry no one else's traffic unless a reader chooses it.
- The bump turns from a silent behaviour change into a checked one.

### Negative

- Daylight contributes fewer relays to the mesh. Peers behind hard NATs
  that a reporter's desktop could have helped connect fall back to other
  relays, which can be slower.
- The supervisor task still runs, idle, in every daemon until upstream
  offers a switch: a little memory and one subscription, nothing more.
- A reader who wants to help the network has no setting for it until a
  follow-up ADR adds one.

### Neutral

- Contributors' own development use of x0x agents is unaffected.

## Validation

- `cargo test -p daylight-x0x --features embedded --test embedded` passes,
  including `embedded_daemon_registers_no_agent_harnesses`.
- At the bump: `EmbeddedDaemon::start_in_with` sets
  `network.auto_promote_public = false`, and `GET /diagnostics/gossip`
  never reports `participation.reason = "auto_promoted_relay"` on an
  embedded daemon.
- Open upstream ask (owner sends it): a `DaemonConfig` switch that disables
  the harness supervisor and the `/owner/harnesses` routes, so an embedder
  can remove them rather than only leave them empty.
