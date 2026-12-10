# Architecture Decision Records

The durable log of architecturally significant decisions for Daylight. An ADR
records *why* a decision was made — the alternatives on the table, why the
chosen one won, and what it costs — so a future session can understand the
shape of the system without reverse-engineering it.

> **Relationship to the North Star.** ADRs derive from
> [`docs/northstar/NORTH_STAR.md`](../docs/northstar/NORTH_STAR.md). The North
> Star says *what* Daylight is and what cannot drift; ADRs record the decisions
> that implement it. If an ADR conflicts with the North Star, the North Star
> wins until revised there, at which point the ADR is superseded, never edited.
> Every still-binding decision from the earlier, pre-ADR decision log has been
> re-stated here.

## Rules

- Files are `NNNN-kebab-case-title.md`, zero-padded, strictly sequential,
  never reused. Next number: `ls adr | grep -E '^[0-9]{4}-' | sort | tail -1`.
- Status is one of **Proposed · Accepted · Superseded by ADR-MMMM · Rejected ·
  Deprecated**. Acceptance is **Prospective** (human-reviewed first) or
  **Retrospective — ratified by shipped implementation**.
- **An Accepted ADR is immutable.** To change a decision, write a new ADR with
  `Supersedes: ADR-NNNN`, and change only the old one's Status line. The one
  exception is an attribution-only redaction under
  [ADR-0026](0026-attribution-only-redaction-of-accepted-adrs.md): removing
  names of private projects, people, local paths and pointers to private
  documents, without changing the decision or its rationale, with a one-line
  "Redacted per ADR-0026" note.
- Every ADR has a non-empty **Negative** section. A decision with no cost is
  an incomplete analysis.
- Owner-gated decisions (anything on the North Star's *Do Not Touch Without
  Approval* list) stay **Proposed** until the owner accepts them, and the code
  that depends on them carries a comment pointing here.
- An agent MUST NOT contradict an Accepted ADR without first drafting the
  superseding ADR.

## Index

| # | Title | Status |
|---|---|---|
| [0001](0001-daylight-owns-its-stack-crates.md) | Daylight owns its stack crates; an earlier private prototype is a read-only reference | Accepted |
| [0002](0002-identity-key-owns-devices.md) | The reporter is an identity key; x0xd agents are enrolled devices | Accepted |
| [0003](0003-embedded-x0xd-everywhere.md) | Every app shell embeds x0xd as a named `daylight` instance | Accepted |
| [0004](0004-canonical-json-and-shared-signing-dst.md) | RFC 8785 canonical JSON and the x0x external-signing DST for every signature | Accepted |
| [0005](0005-content-store-seam.md) | One content-store seam: immutable blobs plus a pointer index, opaque addresses | Accepted |
| [0006](0006-score-visualization-redesign.md) | The Score is rendered as the chain rule; the five-pillar contract stands | Accepted |
| [0007](0007-agents-attest-never-score.md) | Machine agents on the mesh may attest; they never score | Accepted |
| [0008](0008-two-app-shells-and-an-embed.md) | Two app shells (`daylight`, `daylight-source`) and a web embed package | Accepted |
| [0009](0009-transport-pseudonyms-and-anonymity-posture.md) | Publishing identities are separate from mesh identities; anonymity posture | Accepted |
| [0010](0010-accountability-bonds-slash-only-on-proof.md) | Accountability is an optional bond, slashed only on machine-provable offenses | Accepted |
| [0011](0011-key-rotation-and-social-recovery.md) | Rotation is authenticated by the retiring key; recovery is Shamir over a sealed copy | Accepted |
| [0012](0012-discourse-records-not-verdicts.md) | Challenges, responses and forecasts are signed records; nothing scores them | Accepted |
| [0013](0013-trust-seeds-from-records-no-allow-list.md) | Trust seeds derive from public records; no curated issuer allow-list | Accepted |
| [0014](0014-capture-tiers-and-c2pa-trust-list.md) | Capture Provenance grades media by capture tier; C2PA trust from the C2PA conformance list, replaceable by the reader | Proposed |
| [0015](0015-no-generated-content.md) | Daylight publishes no generated content; signed author declaration, publish refuses AI-declared media | Accepted |
| [0016](0016-open-verification-toolkit.md) | An open verification toolkit: one engine, a plug-in per scheme, on-device only, evidence never verdicts | Accepted |
| [0017](0017-platform-hooks-and-bounded-classical-key.md) | Platform hooks: a Mastodon bot and a Bluesky labeler whose classical key signs public labels only | Proposed |
| [0018](0018-capture-evidence-pairs-apple-tier-revocation.md) | Capture evidence: reference pairs with disclosed withholding, a pluggable Apple tier checked at read time, optional per-asset signatures | Accepted |
| [0019](0019-witnessed-history-and-forks.md) | Witnessed first-seen times and visible forks lower Edit Integrity; nothing is hidden or resolved | Proposed |
| [0020](0020-civic-transparency-layer.md) | Civic transparency layer: bills, votes, commitments and verified constituents as Daylight records; receipts, never verdicts; external fetch only in the CLI | Accepted (decision 5 superseded by 0025) |
| [0021](0021-bill-score-five-pillars-human-breakdown.md) | A bill's Daylight Score uses the five locked pillars and the same chain rule; no sixth pillar; breakdowns are human-authored and signed | Accepted |
| [0022](0022-text-watermark-signals-as-signed-claims.md) | AI watermark results from any vendor enter Daylight only as signed, attributed claims; shown for transparency, never run by readers, never judged or scored | Accepted |
| [0023](0023-civic-records-for-any-jurisdiction.md) | Civic records for any jurisdiction: one measure shape keyed by Open Civic Data division, the legislature's own ids and labels verbatim, one operator-side adapter per source | Accepted |
| [0024](0024-check-shows-signed-versus-editable-and-never-penalises-privacy.md) | Check an image shows signed details apart from editable metadata, a proof ladder instead of a new score, a privacy-stripped copy, and never counts privacy against the file | Accepted |
| [0025](0025-reader-fetches-from-official-government-hosts.md) | The reader fetches civic records straight from official government hosts, over HTTPS, from a fixed host list (supersedes ADR-0020 decision 5) | Accepted |
| [0026](0026-attribution-only-redaction-of-accepted-adrs.md) | Accepted ADRs may take attribution-only redactions; the decision and its rationale never change | Accepted |
| [0027](0027-embedded-daemon-wakes-no-agents-and-relays-only-by-choice.md) | The embedded daemon wakes no AI agents, and serves as a relay only by explicit choice | Accepted |
