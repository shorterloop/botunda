use botunda_core::Board;

#[test]
fn one_lease_one_answer_and_no_bot_loops() {
    let mut board = Board::open(":memory:").unwrap();
    board.set_bridge("Claude", Some("a")).unwrap();
    board.set_bridge("Codex", Some("b")).unwrap();
    assert!(board.claim("Claude", "b").is_err());
    board
        .owner_message(
            "post",
            "user@Claude.example @Codex_extra @Claude-Code",
            None,
        )
        .unwrap();
    board
        .owner_message("brief", "@Claude @Codex", None)
        .unwrap();
    board.append("other", "question", "@Claude", None).unwrap();
    assert!(board.claim("Claude", "a").unwrap().is_none());
    assert!(board.claim("Codex", "b").unwrap().is_none());
    let id = board
        .owner_message("post", "@cLaUdE, @Codex? @Claude!", None)
        .unwrap();
    board.owner_message("post", "later", None).unwrap();
    let job = board.claim("Claude", "a").unwrap().unwrap();
    assert_eq!(job.question.id, id);
    assert!(job.quoted_context.iter().all(|e| e.id < id));
    assert!(board.claim("Claude", "a").unwrap().is_none());
    assert!(board.answer("Codex", "b", &job.lease, "forged").is_err());
    let answer = board.answer("Claude", "a", &job.lease, "@Codex").unwrap();
    assert_eq!(
        board.answer("Claude", "a", &job.lease, "@Codex").unwrap(),
        answer
    );
    assert!(
        board
            .answer("Claude", "a", &job.lease, "different")
            .is_err()
    );
    let second = board.claim("Codex", "b").unwrap().unwrap();
    assert_eq!(second.question.id, id);
    board
        .answer("Codex", "b", &second.lease, "@Claude")
        .unwrap();
    assert!(board.claim("Codex", "b").unwrap().is_none());
    assert!(board.claim("Claude", "a").unwrap().is_none());
    assert_eq!(board.recent().unwrap().last().unwrap().reply_to, Some(id));
}

#[test]
fn rotating_a_key_invalidates_leases_and_backlog() {
    let mut b = Board::open(":memory:").unwrap();
    b.set_bridge("Codex", Some("a")).unwrap();
    for _ in 0..2 {
        b.owner_message("post", "@Codex now", None).unwrap();
    }
    let job = b.claim("Codex", "a").unwrap().unwrap();
    assert_eq!(b.bridges().unwrap()[0].pending, 2);
    b.set_bridge("Codex", None).unwrap();
    assert!(b.answer("Codex", "a", &job.lease, "late answer").is_err());
    b.set_bridge("Codex", Some("b")).unwrap();
    assert!(b.claim("Codex", "b").unwrap().is_none());
    assert!(b.claim("Codex", "a").is_err());
}
