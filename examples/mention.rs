//! A single bridge turn in memory, with no network or provider credentials.
use botunda_core::{Board, Result};

fn main() -> Result<()> {
    let mut room = Board::open(":memory:")?;
    let chat = room.create_chat("Checkout", &["Claude".into()])?;
    // Test fixture only. Real bridge credentials belong in the host, never in messages.
    let digest = "demo-only";
    room.set_bridge("Claude", Some(digest))?;
    room.in_chat(chat, |log| {
        log.owner_message("post", "Review the checkout flow.", None)?;
        Ok(())
    })?;
    assert!(room.claim("Claude", digest)?.is_none());

    let question = room.in_chat(chat, |log| {
        log.owner_message("question", "@Claude Can we retry a payment?", None)
    })?;
    let job = room.claim("Claude", digest)?.expect("one queued mention");
    assert_eq!(job.chat_id, chat);
    assert_eq!(job.question.id, question);

    // A real worker would ask the model here, outside the database transaction.
    let reply = "Reuse the payment ID to avoid charging twice.";
    room.answer("Claude", digest, &job.lease, reply)?;
    assert!(room.claim("Claude", digest)?.is_none());
    room.in_chat(chat, |log| {
        assert_eq!(log.recent()?.last().unwrap().reply_to, Some(question));
        println!("{}", log.markdown()?);
        Ok(())
    })
}
