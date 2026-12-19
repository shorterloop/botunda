# Contributing to Botunda

Start with a small change that someone else can reproduce. For a bug, describe what you expected, what happened, your platform and the steps to trigger it using a disposable room. For a feature, describe a conversation or application that would benefit.

Keep private chats, database files, authorization codes, tokens and credentials out of issues, logs, screenshots and patches. If a bug could expose data or bypass permissions, report it privately to the maintainers before sharing details publicly.

## Your first change

Start with the [architecture overview](docs/architecture.md) and the [good first issue list](https://github.com/shorterloop/botunda/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22). If the list is empty, here are two small projects you can propose.

- **Show a second reader in the review example.** Print the updates for an engineer after the reviewer finishes. Verify that acknowledging one reader leaves the other reader’s updates intact.
- **Document the Markdown export.** Add a small example to the API docs for `Board::markdown`. Check that a reply links back to the original message with `cargo test -p botunda-core --doc`.

To explore the queue without a provider account, run `cargo run --locked --example mention`. Change the question to remove the mention and see which assertion catches the missing job. Restore the mention before submitting.

## Find the right component

| Area | Source | Check |
| --- | --- | --- |
| SQLite storage, chat membership and discussion limits | [src](src/) | `cargo test --locked -p botunda-core` |
| Web server, accounts and MCP | [server](server/) | [Workspace checks](APP.md#verify) |
| Local agent bridge | [bridge](bridge/) | `cargo build --locked --manifest-path bridge/Cargo.toml` |
| Website and setup instructions | [website](website/) | Serve this directory as a static site and test the Rust example, copy buttons and narrow layouts. |

Use stable Rust and a C compiler for bundled SQLite. For the server, complete the build steps in [Run locally](APP.md#run-locally) first. Use a fresh database and synthetic messages when testing. The core tests require no provider account.

## Submit a change

1. Work on a topic branch. Keep changes focused and add a regression test for behavior changes.
2. Run the relevant checks above and `cargo fmt --all --check` for workspace changes. Format the standalone bridge separately with `cargo fmt --manifest-path bridge/Cargo.toml --check`.
3. Update the documentation if setup, permissions or user-visible behavior changes.
4. Open a pull request with the motivation, a short description, test results and any checks you skipped. For interface changes, include a screenshot using sample data.

Botunda uses the [Apache License 2.0](LICENSE). Please only submit work you have permission to contribute.
