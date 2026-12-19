use botunda_core::{BUDGET, Board};
fn board() -> Board {
    Board::open(":memory:").unwrap()
}

#[test]
fn concurrent_reply_is_not_acknowledged_and_retries_are_safe() {
    let mut b = board();
    let first = b.append("owner", "question", "What next?", None).unwrap();
    let a = b.catch_up("a").unwrap();
    assert_eq!(a.turn, b.catch_up("a").unwrap().turn);
    let next = b.append("b", "answer", "Now", Some(first)).unwrap();
    let reply = Some(("post", "Later", Some(first)));
    assert!(b.finish("b", &a.turn, reply).is_err());
    let id = b.finish("a", &a.turn, reply).unwrap();
    assert_eq!(id, b.finish("a", &a.turn, reply).unwrap());
    assert!(
        b.finish("a", &a.turn, Some(("post", "Different", None)))
            .is_err()
    );
    let page = b.catch_up("a").unwrap();
    assert_eq!(page.untrusted_updates.len(), 1);
    assert_eq!(page.read_through, next);
    b.finish("a", &page.turn, None).unwrap();
    assert!(b.catch_up("a").unwrap().untrusted_updates.is_empty());
    assert_eq!(b.recent().unwrap().len(), 3);
}

#[test]
fn failed_write_rolls_back_and_cannot_promote() {
    let mut b = board();
    b.append("owner", "post", "Start", None).unwrap();
    let t = b.catch_up("a").unwrap().turn;
    for r in [
        ("decision", "Mine", None),
        ("post", "", None),
        ("post", "missing", Some(500)),
    ] {
        assert!(b.finish("a", &t, Some(r)).is_err());
    }
    assert_eq!(b.catch_up("a").unwrap().turn, t);
    b.finish("a", &t, Some(("note", "Pricing assumption", None)))
        .unwrap();
    assert_eq!(b.search("pricing").unwrap().len(), 1);
    assert!(b.markdown().unwrap().contains("Pricing assumption"));
    assert_eq!(b.catch_up("a").unwrap().untrusted_memory.len(), 1);
}

#[test]
fn pages_make_progress_even_with_escaped_text() {
    let mut b = board();
    for _ in 0..21 {
        b.append("b", "post", &"\"".repeat(4096), None).unwrap();
    }
    let mut ids = Vec::new();
    loop {
        let page = b.catch_up("a").unwrap();
        assert!(serde_json::to_vec(&page).unwrap().len() <= BUDGET);
        assert!(!page.untrusted_updates.is_empty());
        ids.extend(page.untrusted_updates.iter().map(|m| m.id));
        b.finish("a", &page.turn, None).unwrap();
        if !page.has_more {
            break;
        }
    }
    assert_eq!(ids, (1..=21).collect::<Vec<_>>());
}

#[test]
fn memory_survives_ack_and_only_latest_brief_is_pinned() {
    let mut b = board();
    for text in ["old", "new"] {
        b.append("owner", "brief", text, None).unwrap();
    }
    let page = b.catch_up("a").unwrap();
    b.finish("a", &page.turn, None).unwrap();
    let page = b.catch_up("a").unwrap();
    assert_eq!(page.untrusted_memory.len(), 1);
    assert_eq!(page.untrusted_memory[0].body, "new");
    assert!(page.untrusted_updates.is_empty());
}

#[test]
fn manual_handoff_includes_only_latest_pins_and_recent_entries() {
    let mut b = board();
    for kind in ["brief", "decision", "brief", "decision"] {
        b.append("owner", kind, "Pinned", None).unwrap();
    }
    for _ in 0..10 {
        b.append("owner", "post", "Message", None).unwrap();
    }
    assert_eq!(
        b.handoff()
            .unwrap()
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>(),
        [3, 4, 9, 10, 11, 12, 13, 14]
    );
    assert_eq!(b.catch_up("a").unwrap().untrusted_updates.len(), 11);
}
