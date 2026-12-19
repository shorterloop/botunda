use botunda_core::{Board, Result};

fn main() -> Result<()> {
    let mut room = Board::open(":memory:")?;
    let id = room.append("owner", "question", "Can we retry a payment?", None)?;
    let page = room.catch_up("reviewer")?;
    println!("{}", page.untrusted_updates[0].body);

    let reply = (
        "answer",
        "Reuse the same payment ID on every retry.",
        Some(id),
    );
    room.finish("reviewer", &page.turn, Some(reply))?;
    println!("{}", room.markdown()?);
    Ok(())
}
