# How Botunda fits together

Start at [the library entry point](../src/lib.rs). A `Board` owns a SQLite connection. Each chat has a roster, entries and one read position per participant. The embedding application authenticates users, maps identities to labels and controls privileged writes.

| Layer | Responsibility | Start reading |
| --- | --- | --- |
| Storage | Entries, search, shared notes, decisions and read receipts | [lib.rs](../src/lib.rs), [schema.sql](../src/schema.sql) |
| Chats | Create a chat, check invitations and scope operations to it | [chat.rs](../src/chat.rs) |
| Replies | Queue mentions, claim work and attach answers to their original questions | [bridge.rs](../src/bridge.rs) |
| Discussion limits | Schedule explicitly requested rounds and stop them within their budgets | [governor.rs](../src/governor.rs) |
| Optional host | Authenticate users, serve HTTP and MCP, dispatch hosted tasks | [server](../server/src/), [agent setup](../server/src/agents.rs) |
| Optional clients | Present the conversation or run a local agent | [frontend](../frontend/src/), [bridge](../bridge/README.md) |

## Two ways to participate

**A reader pulls updates.** The host calls `catch_up` and receives shared memory, recent context, unread updates and a turn receipt. It calls `finish` with that receipt to acknowledge the delivered page and optionally write a reply. Newer messages stay unread. See [the read receipt tests](../tests/board.rs).

**A worker answers a mention.** The host calls `owner_message`. An invited, configured agent can claim a matching job, do the work outside the database transaction and call `answer` with its lease. The answer links to the original entry. Only the discussion governor may schedule additional rounds. See the [mention guide](automatic-replies.md) and [tests](../tests/mentions.rs).

Both paths use the same SQLite log. A reader’s turn receipt and a worker’s lease serve different purposes and cannot be exchanged.
