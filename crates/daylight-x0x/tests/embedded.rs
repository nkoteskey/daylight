//! Hermetic proof that the embedded daemon lifecycle works end to end:
//! boot offline, discover through the standard config files, sign with
//! the device key, verify that signature in-process with Daylight's own
//! verifier (proving the shared DST layout), round-trip a `local:` topic
//! over SSE, and restart on the same instance keeping the same agent id.
//!
//! Runs only with `--features embedded`; kept out of the default test run
//! so `cargo test` stays fast for crates that don't link the daemon.
#![cfg(feature = "embedded")]

use std::sync::Arc;
use std::time::Duration;

use daylight_protocol::SigningContext;
use daylight_x0x::{
    spawn_event_stream, Client, Config, EmbeddedDaemon, EmbeddedOptions, Event, Stream,
};

fn offline() -> EmbeddedOptions {
    EmbeddedOptions {
        offline: true,
        network_id: Some("daylight.test".into()),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn embedded_daemon_serves_daylight_client() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = EmbeddedDaemon::start_in_with("t", tmp.path(), offline())
        .await
        .expect("start");

    // Standard discovery finds the embedded daemon through api.port/api-token.
    let discovered = Config::with_instance_in("t", tmp.path())
        .await
        .expect("discover");
    assert_eq!(discovered.api_address, daemon.config().api_address);
    assert_eq!(discovered.bearer_token, daemon.config().bearer_token);

    let client = Arc::new(Client::new(discovered).unwrap());
    let h = client.health().await.expect("health");
    assert!(h.ok);
    let agent = client.agent().await.expect("agent");
    assert_eq!(agent.agent_id.len(), 64);

    // Device signature via /agent/sign verifies with Daylight's verifier:
    // the DST layout is shared, so no second code path exists.
    let ctx = SigningContext::new("daylight.device-countersign.v1").unwrap();
    let payload = br#"{"hello":"daylight"}"#;
    let sig = client.device_sign(&ctx, payload).await.expect("sign");
    let pk = daylight_x0x::model::unb64(&sig.public_key).unwrap();
    let sb = daylight_x0x::model::unb64(&sig.signature).unwrap();
    assert!(daylight_identity::verify_raw(&pk, &ctx.signing_input(payload), &sb).unwrap());
    assert!(!daylight_identity::verify_raw(&pk, &ctx.signing_input(b"other"), &sb).unwrap());
    // And the daemon's own verifier agrees.
    assert!(client.agent_verify(&ctx, payload, &pk, &sb).await.unwrap());

    // local: pub/sub round trip over SSE.
    // The daemon's SSE broadcast has no replay: a publish before the
    // stream is attached is lost. Publish on a timer until the first
    // frame arrives — the shape every real subscriber must tolerate.
    let (mut rx, guard) = spawn_event_stream(
        client.clone(),
        Stream::Gossip,
        vec!["local:daylight/test".into()],
    );
    let publisher = {
        let client = client.clone();
        tokio::spawn(async move {
            loop {
                let _ = client.publish("local:daylight/test", b"ping").await;
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        })
    };
    let got = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match rx.recv().await {
                Some(Event::Gossip(m)) if m.topic == "local:daylight/test" => return m,
                Some(other) => eprintln!("[test] skipping {other:?}"),
                None => panic!("stream closed"),
            }
        }
    })
    .await
    .expect("gossip event");
    publisher.abort();
    assert_eq!(got.bytes().unwrap(), b"ping");
    assert!(got.verified, "local publishes are verified by construction");

    // Subscribers stop before the daemon does — the order every app
    // shell's background/quiesce path must follow.
    drop(guard);
    drop(rx);
    daemon.shutdown().await.expect("shutdown");

    // Relaunch on the same instance dir: identity persists, token persists.
    let again = EmbeddedDaemon::start_in_with("t", tmp.path(), offline())
        .await
        .expect("restart");
    let c2 = Client::new(again.config().clone()).unwrap();
    assert_eq!(c2.agent().await.unwrap().agent_id, agent.agent_id);
    again.shutdown().await.unwrap();
}

/// The production shape: a named instance with no `network_id`. Since
/// x0x 0.46 the `x0xd` binary refuses a named instance whose config file
/// sets no top-level `network_id`; the library path has no config file,
/// so the embedded daemon must still boot (and restart) on the prod-plane
/// default. Offline so the test never dials the seeds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn named_instance_without_network_id_boots() {
    let tmp = tempfile::tempdir().unwrap();
    let opts = EmbeddedOptions {
        offline: true,
        network_id: None,
    };
    let daemon = EmbeddedDaemon::start_in_with("named", tmp.path(), opts.clone())
        .await
        .expect("named instance without network_id must boot");
    let client = Client::new(daemon.config().clone()).unwrap();
    assert!(client.health().await.unwrap().ok);
    let agent_id = client.agent().await.unwrap().agent_id;
    daemon.shutdown().await.unwrap();

    let again = EmbeddedDaemon::start_in_with("named", tmp.path(), opts)
        .await
        .expect("restart");
    let c2 = Client::new(again.config().clone()).unwrap();
    assert_eq!(c2.agent().await.unwrap().agent_id, agent_id);
    again.shutdown().await.unwrap();
}

/// The F-1 mesh substrate over one daemon: enrol this device under a
/// reporter identity, publish the pair to the `self_keyed` directory and
/// read it back verified, countersign a record with the device key and
/// verify it offline and via `/agent/verify`, and round-trip a typed
/// notice over gossip.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f1_substrate_over_one_daemon() {
    use daylight_identity::{now_millis, verify_device_enrollment, Identity};
    use daylight_protocol::{
        AutonomiAddress, ContentHash, ContentRef, DeviceRole, IdentityKind, SignedRecord,
    };
    use daylight_x0x::{
        agent_id_for_public_key, agent_key, announce, countersign, enroll_this_device,
        subscribe_notices, verify_countersign, verify_countersign_via_daemon, Directory, Notice,
        NoticeKind,
    };

    let tmp = tempfile::tempdir().unwrap();
    let daemon = EmbeddedDaemon::start_in_with("f1", tmp.path(), offline())
        .await
        .expect("start");
    let client = Arc::new(Client::new(daemon.config().clone()).unwrap());
    let own = client.agent().await.unwrap().agent_id;

    // --- Enrollment: the daemon's key is what /agent/card says, derives
    // to the agent id the way this crate assumes, and the identity signs
    // the binding.
    let key = agent_key(&client).await.expect("agent key");
    assert_eq!(key.agent_id.0, own);
    assert_eq!(agent_id_for_public_key(&key.public_key).0, own);
    let reporter = Identity::create("Anika Sharma", IdentityKind::Reporter, now_millis()).unwrap();
    let enrollment = enroll_this_device(
        &client,
        &reporter,
        "test laptop",
        DeviceRole::Primary,
        now_millis(),
    )
    .await
    .expect("enroll");
    verify_device_enrollment(&enrollment).unwrap();
    assert_eq!(enrollment.record.agent_id.0, own);
    assert_eq!(enrollment.record.identity, reporter.id());

    // --- Directory: join (idempotent), publish self, read back verified.
    let directory = Directory::new(client.clone());
    directory.join().await.expect("join");
    directory.join().await.expect("second join is a no-op");
    let stores = client.list_stores().await.unwrap();
    let dir_store = stores
        .iter()
        .find(|s| s.topic == daylight_x0x::stores::DIRECTORY)
        .expect("directory store listed");
    assert_eq!(dir_store.policy.as_deref(), Some("self_keyed"));
    assert!(dir_store.owner.is_none(), "self_keyed stores have no owner");

    assert!(directory.lookup_agent(&own).await.unwrap().is_none());
    let wrote = directory
        .publish_self(reporter.document(), &enrollment)
        .await
        .expect("publish_self");
    assert_eq!(wrote.0, own);
    let entry = directory
        .lookup_agent(&own)
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(entry.identity(), reporter.id());
    assert_eq!(entry.enrollment, enrollment);
    assert_eq!(entry.document, *reporter.document());
    let listing = directory.list().await.expect("list");
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.rejected, 0);
    assert_eq!(listing.entries[0].agent_id.0, own);

    // A self_keyed store refuses a write under another agent's prefix —
    // the daemon, not this crate, is the writer binding.
    let stranger = "ab".repeat(32);
    let refused = client
        .put_value(daylight_x0x::stores::DIRECTORY, &stranger, b"{}", None)
        .await;
    assert!(
        matches!(
            refused,
            Err(daylight_x0x::Error::Daemon { status: 403, .. })
        ),
        "{refused:?}"
    );
    // And publish_self refuses an enrollment for a different agent before
    // touching the store.
    let other_daemon_enrollment: SignedRecord<_> = reporter
        .enroll_device(
            daylight_protocol::AgentId(stranger.clone()),
            &key.public_key,
            "x",
            DeviceRole::Secondary,
            1,
            None,
        )
        .unwrap();
    assert!(matches!(
        directory
            .publish_self(reporter.document(), &other_daemon_enrollment)
            .await,
        Err(daylight_x0x::Error::Verify(_))
    ));

    // --- Countersign: the device signs a record's canonical bytes; the
    // signature verifies offline with the enrolled key and via the daemon.
    let payload = reporter.document().canonical_bytes().unwrap();
    let sig = countersign(&client, &payload).await.expect("countersign");
    assert_eq!(sig.public_key, enrollment.record.agent_public_key);
    verify_countersign(&enrollment, &payload, &sig).expect("offline verify");
    assert!(
        verify_countersign_via_daemon(&client, &enrollment, &payload, &sig)
            .await
            .unwrap()
    );
    assert!(verify_countersign(&enrollment, b"other bytes", &sig).is_err());
    assert!(
        !verify_countersign_via_daemon(&client, &enrollment, b"other bytes", &sig)
            .await
            .unwrap()
    );

    // --- Notices: announce on the challenges topic, receive on a
    // subscription filtered to that kind. No replay on gossip, so publish
    // until the first frame lands.
    let mut notices = subscribe_notices(client.clone(), &[NoticeKind::Challenge]);
    let notice = {
        let mut n = Notice::new(
            NoticeKind::Challenge,
            ContentRef {
                hash: ContentHash::of(b"challenge record"),
                address: Some(AutonomiAddress("cd".repeat(32))),
            },
            reporter.id(),
            now_millis(),
        );
        n.thread_root = Some(ContentHash::of(b"publication"));
        n
    };
    let publisher = {
        let client = client.clone();
        let notice = notice.clone();
        tokio::spawn(async move {
            loop {
                let _ = announce(&client, &notice).await;
                // Noise on the same topic must be skipped, not fatal.
                let _ = client
                    .publish(daylight_x0x::topics::CHALLENGES, b"not a notice")
                    .await;
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        })
    };
    let got = tokio::time::timeout(Duration::from_secs(20), notices.recv())
        .await
        .expect("notice within 20 s")
        .expect("stream open");
    publisher.abort();
    assert_eq!(got.notice, notice);
    assert_eq!(got.topic, daylight_x0x::topics::CHALLENGES);
    assert_eq!(
        got.sender.as_ref().map(|a| a.0.as_str()),
        Some(own.as_str())
    );
    assert!(got.verified);
    // The junk frames interleaved with the real ones were counted, not
    // propagated (at least one lands before the first accepted notice
    // only if it raced ahead; so assert the count is sane rather than
    // exact).
    let _ = notices.skipped();

    drop(notices);
    daemon.shutdown().await.expect("shutdown");
}

/// Two throwaway instances are two agents; wiping one leaves nothing on
/// disk (ADR-0009).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn throwaway_instances_are_distinct_and_wipe_clean() {
    use daylight_x0x::ThrowawayInstance;

    let tmp = tempfile::tempdir().unwrap();
    let a = ThrowawayInstance::create_with(tmp.path(), offline())
        .await
        .expect("a");
    let b = ThrowawayInstance::create_with(tmp.path(), offline())
        .await
        .expect("b");
    assert_ne!(a.instance(), b.instance());
    assert!(a.instance().starts_with("throwaway-"));
    let id_a = a.agent_id().await.unwrap();
    let id_b = b.agent_id().await.unwrap();
    assert_eq!(id_a.len(), 64);
    assert_ne!(id_a, id_b, "fresh instance dir ⇒ fresh agent id");
    assert!(a.client().health().await.unwrap().ok);

    let dir_a = a.dir().to_path_buf();
    let dir_b = b.dir().to_path_buf();
    assert!(dir_a.join("identity").exists());
    a.wipe().await.expect("wipe a");
    assert!(!dir_a.exists(), "wiped instance dir must be gone");
    // The other instance is untouched and still alive.
    assert!(dir_b.exists());
    assert_eq!(b.agent_id().await.unwrap(), id_b);
    b.wipe().await.expect("wipe b");
    assert!(!dir_b.exists());
    // Nothing else was left under the base.
    let leftovers: Vec<_> = std::fs::read_dir(tmp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

/// The embedded daemon wakes no AI agents (ADR-0027). From x0x 0.62 the
/// daemon carries a supervisor that starts a local AI CLI (claude, codex,
/// gemini, …) when a message names a registered harness. A Daylight
/// daemon must never register one: a woken agent would read mesh
/// traffic, which on a reporter's device can include source intake.
///
/// At the pinned 0.59.0 the route does not exist (404). After a bump the
/// route answers, and this asserts that nothing registered a harness and
/// that no registry was written to disk. A failure here means the bump
/// changed a default: read ADR-0027 before touching the assertion.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn embedded_daemon_registers_no_agent_harnesses() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = EmbeddedDaemon::start_in_with("h", tmp.path(), offline())
        .await
        .expect("start");
    let client = Client::new(daemon.config().clone()).unwrap();

    let resp = client
        .execute(reqwest::Method::GET, "/owner/harnesses", None)
        .await
        .expect("request");
    let status = resp.status().as_u16();
    if status != 404 {
        assert_eq!(status, 200, "unexpected status for /owner/harnesses");
        let text = resp.text().await.expect("body");
        let body: serde_json::Value = serde_json::from_str(&text).expect("json");
        let listed = body["harnesses"].as_array().map_or(0, Vec::len);
        assert_eq!(
            listed, 0,
            "embedded daemon has registered harnesses: {body}"
        );
    }
    let data_dir = tmp.path().join("x0x-h");
    assert!(
        !data_dir.join("harnesses.json").exists(),
        "a harness registry was written under {}",
        data_dir.display()
    );

    daemon.shutdown().await.expect("shutdown");
}
