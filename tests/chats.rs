use botunda_core::{Board, governor::Mode};

#[test]
fn memory_receipts_search_and_exports_are_chat_bound() {
    let mut board = Board::open(":memory:").unwrap();
    let old = board.owner_message("brief", "old secret", None).unwrap();
    let old_turn = board.catch_up("Claude").unwrap();
    let id = board.create_chat("New", &["Claude".into()]).unwrap();
    let new_turn = board
        .in_chat(id, |b| {
            assert!(b.recent()?.is_empty());
            assert!(b.markdown()?.find("old secret").is_none());
            assert!(b.handoff()?.is_empty());
            assert!(b.search("secret")?.is_empty());
            assert!(b.catch_up("ChatGPT").is_err());
            assert!(b.finish("Claude", &old_turn.turn, None).is_err());
            assert!(b.owner_message("decision", "wrong", Some(old)).is_err());
            b.owner_message("brief", "new secret", None)?;
            let c = b.catch_up("Claude")?;
            assert_eq!(c.untrusted_memory.len(), 1);
            assert_eq!(c.untrusted_memory[0].body, "new secret");
            assert!(c.untrusted_history.is_empty());
            assert_eq!(b.search("secret")?.len(), 1);
            Ok(c.turn)
        })
        .unwrap();
    assert!(board.finish("Claude", &new_turn, None).is_err());
    assert_eq!(board.recent().unwrap().len(), 1);
    board.set_bots(id, &[]).unwrap();
    assert!(
        board
            .in_chat(id, |b| b.finish("Claude", &new_turn, None))
            .is_err()
    );
    board.finish("Claude", &old_turn.turn, None).unwrap();
}

#[test]
fn delayed_replies_and_concurrent_rounds_stay_in_their_chat() {
    let mut b = Board::open(":memory:").unwrap();
    b.set_bridge("Claude", Some("key")).unwrap();
    b.set_bridge("Codex", Some("second")).unwrap();
    let id = b.create_chat("Next", &["Claude".into()]).unwrap();
    b.owner_message("brief", "legacy", None).unwrap();
    let original = b
        .discuss(
            Mode::Roundtable,
            "@Claude original",
            None,
            Default::default(),
        )
        .unwrap();
    b.in_chat(id, |b| {
        b.owner_message("post", "@Codex excluded", None)?;
        assert!(
            b.discuss(
                Mode::Review,
                "@Claude @Codex disallowed",
                None,
                Default::default()
            )
            .is_err()
        );
        b.discuss(Mode::Roundtable, "@Claude here", None, Default::default())?;
        assert!(b.stop_discussion(original).is_err());
        Ok(())
    })
    .unwrap();
    assert!(b.claim("Codex", "second").unwrap().is_none());
    let job = b.claim_for("Claude", "key", Some(id)).unwrap().unwrap();
    assert_eq!(job.chat_id, id);
    assert_eq!(job.quoted_context.len(), 1);
    assert_eq!(job.quoted_context[0].body, "@Codex excluded");
    assert!(!b.bridges().unwrap()[0].online);
    b.answer("Claude", "key", &job.lease, "[challenge] private")
        .unwrap();
    assert!(b.discussion().unwrap().unwrap().stopped.is_none());
    assert!(!b.markdown().unwrap().contains("private"));
    let other = b.claim("Claude", "key").unwrap().unwrap();
    assert_eq!(other.chat_id, 1);
    b.in_chat(id, |b| {
        assert_eq!(b.discussion()?.unwrap().challenges.len(), 1);
        b.owner_message("post", "@Claude late", None)?;
        Ok(())
    })
    .unwrap();
    b.answer("Claude", "key", &other.lease, "[support] ok")
        .unwrap();
    let late = b.claim("Claude", "key").unwrap().unwrap();
    b.set_bots(id, &[]).unwrap();
    assert!(b.answer("Claude", "key", &late.lease, "late").is_err());
    assert!(b.claim("Claude", "key").unwrap().is_none());
}

#[test]
fn existing_database_migrates_and_reopens() {
    let file = std::env::temp_dir().join(format!(
        "chat-test-{}-{}.db",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let old = rusqlite::Connection::open(&file).unwrap();
    old.execute_batch(include_str!("../src/schema.sql"))
        .unwrap();
    old.execute_batch(
        "CREATE UNIQUE INDEX one_discussion ON discussions((1)) WHERE stopped IS NULL;
 INSERT INTO entries(author,kind,body) VALUES('owner','post','existing')",
    )
    .unwrap();
    drop(old);
    let mut b = Board::open(&file).unwrap();
    let second = b.create_chat("Second", &[]).unwrap();
    drop(b);
    let mut b = Board::open(&file).unwrap();
    assert_eq!(b.chats().unwrap().len(), 2);
    assert_eq!(b.recent().unwrap()[0].body, "existing");
    assert!(b.in_chat(second, |b| b.recent()).unwrap().is_empty());
    drop(b);
    std::fs::remove_file(file).unwrap();
}
