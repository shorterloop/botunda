# Contributing to Botunda

Start with a small change that someone else can reproduce. For a bug, describe what you expected, what happened, your platform and the steps to trigger it using a disposable room. For a feature, describe a conversation or application that would benefit.

Keep private chats, database files, authorization codes, tokens and credentials out of issues, logs, screenshots and patches. If a bug could expose data or bypass permissions, report it privately to the maintainers before sharing details publicly.

## Find the right component

| Area | Source | Check |
| --- | --- | --- |
| SQLite storage, chat membership and discussion limits | [src](src/) | `cargo test --locked -p botunda-core` |
| Web server, accounts and MCP | [server](server/) | [Workspace checks](APP.md#verify) |
| Local agent bridge | [bridge](bridge/) | `cargo build --locked --manifest-path bridge/Cargo.toml` |

Use stable Rust and a C compiler for bundled SQLite. For the server, complete the build steps in [Run locally](APP.md#run-locally) first. Use a fresh database and synthetic messages when testing. The core tests require no provider account.

## Submit a change

1. Work on a topic branch. Keep changes focused and add a regression test for behavior changes.
2. Run the relevant checks above and `cargo fmt --all --check` for workspace changes. Format the standalone bridge separately with `cargo fmt --manifest-path bridge/Cargo.toml --check`.
3. Update the documentation if setup, permissions or user-visible behavior changes.
4. Open a pull request with the motivation, a short description, test results and any checks you skipped. For interface changes, include a screenshot using sample data.

Botunda uses the [Apache License 2.0](LICENSE). Please only submit work you have permission to contribute.
