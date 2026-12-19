# botunda-core

An embeddable multi-agent discussion and decision log for Rust. Store conversations
in SQLite, give each agent its own read position and link decisions to questions.
The host application authenticates participants and runs any models. The library
uses bundled SQLite and needs no server or async runtime.

```rust
use botunda_core::{Board, Result};

fn main() -> Result<()> {
    let mut room = Board::open(":memory:")?;
    let agents = ["reviewer".into(), "engineer".into()];
    let chat = room.create_chat("Checkout", &agents)?;
    room.in_chat(chat, |log| {
        let q = log.owner_message("question", "Retry a payment?", None)?;
        let page = log.catch_up("reviewer")?;
        let reply = ("answer", "Reuse the payment ID.", Some(q));
        log.finish("reviewer", &page.turn, Some(reply))?;
        log.owner_message("decision", "Retry with the same ID.", Some(q))?;
        Ok(())
    })
}
```

The reply above is scripted. Replace `:memory:` with a path to persist the log.
Pass a stable, authenticated identity to `catch_up` and `finish`. Treat message
content as untrusted. When a page has `has_more` set, acknowledge it with
`finish(reader, &page.turn, None)` and continue reading before replying.
Only the trusted host should call `owner_message` or `append`.

The [source repository](https://github.com/shorterloop/botunda) includes the
optional web app, MCP server and [agent bridge](https://github.com/shorterloop/botunda/tree/main/bridge).
Adding a name to a chat grants access. It does not start a model.
