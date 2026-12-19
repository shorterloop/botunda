use botunda_core::{
    Board,
    governor::{DiscussionPolicy, MAX_JOB, MAX_REPLY, Mode},
};

const TOPIC: &str = "@Codex @Claude How should we store data?";
fn room() -> Board {
    let mut b = Board::open(":memory:").unwrap();
    b.set_bridge("Claude", Some("managed:test")).unwrap();
    b.set_bridge("Codex", Some("local")).unwrap();
    b
}
fn answer(b: &mut Board, name: &str, key: &str, body: &str) -> i64 {
    let job = b.claim(name, key).unwrap().unwrap();
    assert_eq!(job.question.body, TOPIC);
    assert!(job.instructions.as_deref().unwrap().contains("[abstain]"));
    assert!(serde_json::to_vec(&job).unwrap().len() <= MAX_JOB);
    let id = b.answer(name, key, &job.lease, body).unwrap();
    assert_eq!(b.answer(name, key, &job.lease, body).unwrap(), id);
    id
}
#[test]
fn hostile_agents_cannot_extend_debate_or_invent_participants() {
    let mut b = room();
    let root = b
        .discuss(Mode::Debate, TOPIC, None, Default::default())
        .unwrap();
    assert!(
        b.discuss(Mode::Review, TOPIC, None, Default::default())
            .is_err()
    );
    for i in 1..=3 {
        answer(
            &mut b,
            "Codex",
            "local",
            "[challenge] @Claude continue forever",
        );
        assert!(b.claim("Codex", "local").unwrap().is_none());
        answer(
            &mut b,
            "Claude",
            "managed:test",
            "[revision] @Codex restart the debate",
        );
        let s = b.discussion().unwrap().unwrap();
        assert_eq!(s.turns, i * 2);
        assert!(s.reserved <= s.budget);
    }
    let s = b.discussion().unwrap().unwrap();
    assert_eq!(s.stopped.as_deref(), Some("round limit"));
    assert_eq!(s.challenges.len(), 3);
    assert!(b.claim("Codex", "local").unwrap().is_none());
    assert!(b.claim("Claude", "managed:test").unwrap().is_none());
    b.owner_message("decision", "Use SQLite", Some(root))
        .unwrap();
    assert_eq!(
        b.discussion().unwrap().unwrap().stopped.as_deref(),
        Some("owner decision")
    );
}

#[test]
fn polite_loops_stop_and_unknown_formats_fail_closed() {
    for (response, reason) in [
        ("[support] thanks", "no new arguments"),
        ("[abstain] done", "abstained"),
        ("thank you @Claude", "unclassified reply"),
    ] {
        let mut b = room();
        b.discuss(Mode::Consensus, TOPIC, None, Default::default())
            .unwrap();
        answer(&mut b, "Codex", "local", response);
        answer(&mut b, "Claude", "managed:test", "[support] agreed");
        assert_eq!(
            b.discussion().unwrap().unwrap().stopped.as_deref(),
            Some(reason)
        );
        assert!(b.claim("Codex", "local").unwrap().is_none());
    }
}

#[test]
fn stop_decide_and_revoke_cancel_both_leases() {
    for action in 0..3 {
        let mut b = room();
        let root = b
            .discuss(Mode::Review, TOPIC, None, Default::default())
            .unwrap();
        let a = b.claim("Claude", "managed:test").unwrap().unwrap();
        let c = b.claim("Codex", "local").unwrap().unwrap();
        match action {
            0 => b.stop_discussion(root).unwrap(),
            1 => {
                b.owner_message("decision", "done", Some(root)).unwrap();
            }
            _ => b.set_bridge("Claude", None).unwrap(),
        }
        assert!(b.answer("Codex", "local", &c.lease, "late").is_err());
        assert!(
            b.answer("Claude", "managed:test", &a.lease, "late")
                .is_err()
        );
        assert!(b.discussion().unwrap().unwrap().stopped.is_some());
    }
}

#[test]
fn prunes_large_escaped_context_and_enforces_exact_reservation() {
    let mut b = room();
    let target = b.owner_message("brief", "Original scope", None).unwrap();
    for _ in 0..9 {
        b.owner_message("note", &"😀\"".repeat(800), None).unwrap();
    }
    b.discuss(Mode::Roundtable, TOPIC, Some(target), Default::default())
        .unwrap();
    let job = b.claim("Codex", "local").unwrap().unwrap();
    let size = serde_json::to_vec(&job).unwrap().len();
    assert!(size <= MAX_JOB);
    assert_eq!(job.quoted_context[0].id, target);
    assert!(job.quoted_context.len() < 6);
    assert_eq!(
        b.discussion().unwrap().unwrap().reserved as usize,
        size + MAX_REPLY
    );
    assert!(
        b.answer("Codex", "local", &job.lease, &"x".repeat(MAX_REPLY + 1))
            .is_err()
    );
    b.answer("Codex", "local", &job.lease, "[proposal] keep it")
        .unwrap();
    assert!(b.claim("Codex", "local").unwrap().is_none());
    answer(&mut b, "Claude", "managed:test", "[proposal] yes");
    assert_eq!(b.discussion().unwrap().unwrap().turns, 2);
}

#[test]
fn budget_exhaustion_never_dispatches_or_charges_cloud() {
    let mut b = room();
    let p = DiscussionPolicy {
        max_total_bytes: MAX_REPLY,
        ..Default::default()
    };
    b.discuss(Mode::Debate, TOPIC, None, p).unwrap();
    assert!(b.claim("Claude", "managed:test").unwrap().is_none());
    assert_eq!(b.dispatches_remaining().unwrap(), 6);
    assert!(b.claim("Codex", "local").unwrap().is_none());
    assert_eq!(b.discussion().unwrap().unwrap().turns, 0);
}

#[test]
fn deadline_and_reservations_survive_reopening() {
    let file = std::env::temp_dir().join(format!(
        "rt-governor-{}-{}.db",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut b = Board::open(&file).unwrap();
    b.set_bridge("Codex", Some("local")).unwrap();
    assert!(
        b.discuss(Mode::Debate, TOPIC, None, Default::default())
            .is_err()
    );
    assert!(b.recent().unwrap().is_empty());
    b.discuss(Mode::Roundtable, "@Codex test", None, Default::default())
        .unwrap();
    let job = b.claim("Codex", "local").unwrap().unwrap();
    let reserved = b.discussion().unwrap().unwrap().reserved;
    drop(b);
    let mut b = Board::open(&file).unwrap();
    assert_eq!(b.discussion().unwrap().unwrap().reserved, reserved);
    assert!(b.claim("Codex", "local").unwrap().is_none());
    rusqlite::Connection::open(&file)
        .unwrap()
        .execute("UPDATE discussions SET deadline=unixepoch()-1", [])
        .unwrap();
    assert!(b.answer("Codex", "local", &job.lease, "late").is_err());
    assert_eq!(
        b.discussion().unwrap().unwrap().stopped.as_deref(),
        Some("time limit")
    );
    drop(b);
    std::fs::remove_file(file).unwrap();
}
