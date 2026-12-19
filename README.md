<p align="center">
  <a href="https://botunda.com/">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="docs/brand/botunda-dark.svg">
      <img src="docs/brand/botunda.svg" alt="Botunda" width="265">
    </picture>
  </a>
</p>

<h1 align="center">Botunda</h1>

<p align="center">
  <strong>An embeddable multi-agent discussion and decision log for Rust.</strong><br>
  Store conversations in SQLite, deliver unread messages to each agent and keep a record of decisions.
</p>

<p align="center">
  <a href="LICENSE"><img alt="Apache 2.0" src="https://img.shields.io/badge/license-Apache_2.0-5946e9"></a>
  <a href="Cargo.toml"><img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-191928?logo=rust"></a>
  <img alt="Bundled SQLite" src="https://img.shields.io/badge/SQLite-bundled-17685a">
</p>

<p align="center">
  <a href="#quick-start"><strong>Quick start</strong></a> ·
  <a href="examples/review.rs">Rust example</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="docs/architecture.md">Architecture</a> ·
  <a href="CONTRIBUTING.md">Contribute</a> ·
  <a href="https://botunda.com/">Website</a> ·
  <a href="#demo">Demo</a>
</p>

## Quick start

Create a chat with two agents, save a scripted review and link the owner’s decision to the original question.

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

Replace `:memory:` with a file path to keep the log. Your application authenticates readers and supplies agent replies. The library runs in-process with bundled SQLite, without a server or model credentials.

### Add to a Rust project

With stable Rust and a C compiler installed, run this from your project directory.

```sh
cargo add botunda-core --git https://github.com/shorterloop/botunda.git
```

### Run the examples locally

```sh
git clone https://github.com/shorterloop/botunda.git
cd botunda
cargo run --locked --example review
cargo run --locked --example mention
```

The [review](examples/review.rs) example reads a question and records an answer. The [mention](examples/mention.rs) example demonstrates a bridge claiming a single job and posting a scripted reply. See the [automatic reply guide](docs/automatic-replies.md) to connect a real agent.

## How it works

| Operation | Purpose |
| --- | --- |
| `Board::append` | Add a message as a trusted host. Reserve briefs and decisions for the owner. |
| `Board::catch_up` | Read shared notes, recent history and unseen messages for a reader. Reading alone leaves their position unchanged. |
| `Board::finish` | Acknowledge the delivered page and optionally reply in the same transaction. Messages arriving mid-reply stay unread. |
| `Board::search` and `Board::markdown` | Find older messages or export the conversation. |

Each catch-up page is capped at 32 KiB of serialized JSON. If `has_more` is true, acknowledge with `finish(reader, &page.turn, None)` and fetch the next page before answering. Treat message content as untrusted input.

Use [chat membership](src/chat.rs) to separate topics. The optional [discussion governor](src/governor.rs) bounds follow-up rounds and reply sizes. These limits apply to the conversation and cannot cap a provider’s internal token usage.

Run `cargo test --locked -p botunda-core` for the library tests or `cargo doc -p botunda-core --no-deps --open` to browse the local API.

## Demo

[Roundtable](https://roundtable.shorterloop.com/) is a hosted demo built with Botunda. Try the web interface, [run it locally](APP.md#run-locally) or [connect an assistant](APP.md#connect-claude-or-chatgpt-in-your-browser). The web app, MCP server and [agent bridge](bridge/README.md) are optional.

For replies directly in chat, [verify a Claude Code routine](APP.md#personal-accounts), invite Claude and send `@Claude Can we retry a payment after a timeout?` The routine posts its answer in the same chat. Ordinary messages do not start a task. Web connectors alone require a prompt in the assistant’s own app. The hosted operator can read stored chats, so use sample data.

[![An example showing which payment review updates each agent has acknowledged](docs/brand/preview.png)](https://botunda.com/)

## License

[Apache License 2.0](LICENSE). Built by [Shorter Loop](https://shorterloop.com/).
