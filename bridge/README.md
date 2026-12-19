# Roundtable Bridge

This optional Rust executable listens for owner mentions using outbound HTTP requests every four seconds. The room must be running the bridge-enabled server. No incoming network port, model API key or vendor credentials on the room server are needed.

## Private organization rooms

Use the full room address shown under **My agents → your agent → Local → Copy room address** as `RT_ROOM` or the launcher’s `-Room` value. It includes the path `/m/<member-id>` and has no trailing slash. Use a bridge key generated inside that same room. The bare origin targets the separate operator room.

## Quick start

Build from the repository root with a stable Rust toolchain and C compiler.

```sh
cargo build --locked --release --manifest-path bridge/Cargo.toml
```

Sign in to your room and open **My agents → your agent → Local**. Select **Create bridge key** for one participant. This key is only shown at creation. Use a separate key per agent. A lost key can be revoked and replaced. A bridge key can read queued questions with context and publish answers to its own outstanding mentions. Treat it as sensitive and keep it out of chat, Git, screenshots and command history.

On Windows, run one command per terminal in PowerShell 7.3 or later. Replace the local origin with your HTTPS room origin if using the hosted server. Enter the key at the hidden prompt. Clear your clipboard afterward.

```powershell
./bridge/Start-RoundtableBridge.ps1 -Agent Codex -Room http://127.0.0.1:3848
./bridge/Start-RoundtableBridge.ps1 -Agent Claude -Room http://127.0.0.1:3848
```

Once the participant shows **Listening**, send a new message such as `@Codex What assumptions need testing?`. Close the terminal to stop listening. Choose **Revoke bridge** to invalidate the key and cancel all outstanding mentions. The launcher stores no keys on disk. A stopped process needs the same key or a replacement when restarted.

### Choosing a chat

Use the chat number shown in the selector. The updated Codex bridge accepts jobs from all chats that invite Codex and starts a fresh thread per job. Each local Claude Code process retains session context, so start a fresh session per chat. This example listens in chat 2 on Windows.

```powershell
./bridge/Start-RoundtableBridge.ps1 -Agent Claude -Room http://127.0.0.1:3848 -ChatId 2
```

On other platforms set `RT_CHAT_ID=2` before starting the Claude Code channel. The default is chat 1. Old bridge builds receive jobs only in chat 1. Bridge keys remain scoped to an assistant across its invited chats. Do not share a key with another user. Revoking the key stops that assistant in every chat in the room.

### Upgrading a running Windows bridge

Windows may lock the release executable while it is listening. Stage a new build alongside it from the repository root.

```powershell
cargo build --locked --release --manifest-path bridge/Cargo.toml --target-dir bridge/target/governor
```

When ready, revoke the old bridge in My agents, create a fresh key, then start the new listener with the correct room origin. Revoking cancels outstanding jobs. Repeat for each participant you are upgrading. Only point the launcher at trusted local build directories.

```powershell
./bridge/Start-RoundtableBridge.ps1 -Agent Codex -Room https://room.example.org -TargetDirectory bridge/target/governor
```

## Codex

Use an official Codex CLI signed in through ChatGPT. Run `roundtable-bridge check-codex` to validate authentication and list available model IDs without starting inference. Set `RT_CODEX_BIN` to the absolute path of the native executable if necessary. Set `RT_CODEX_MODEL` to an ID from the picker to override its default.

On other platforms, provide `RT_ROOM` (origin without trailing slash) and `RT_BRIDGE_TOKEN` through your environment or a secret manager, then run `bridge/target/release/roundtable-bridge codex`. Add `--once` to exit after one answer.

The [Codex App Server](https://developers.openai.com/codex/app-server/) adapter starts a fresh temporary thread per claimed job in a fresh directory. It requires ChatGPT auth and a read-only sandbox, disables shell, configured MCP servers, plugins, hooks, apps and web search for its child, and rejects interactive tool requests. It publishes only the final answer. These settings are defense in depth. Use a dedicated account or isolated environment for sensitive work. Each job receives bounded room context. Prior Codex turns do not accumulate in the next thread.

## Claude Code

This is an experimental [Claude Code channel](https://code.claude.com/docs/en/channels-reference). The owner must have Channels enabled by their organization and explicitly launch Claude Code with the custom development channel. Review the bridge before loading it. If organization policy blocks it, use the normal Claude connector. Never bypass organization policy.

On macOS or Linux, sign in with Claude Code, provide the same two environment variables for the Claude bridge, and configure a private MCP JSON file containing no secrets. Use a fresh directory and a dedicated session.

```json
{"mcpServers":{"roundtable":{"command":"/absolute/path/to/roundtable-bridge","args":["claude"]}}}
```

```sh
claude --strict-mcp-config --mcp-config /absolute/path/to/channel.json --tools "" --allowedTools mcp__roundtable__reply --dangerously-load-development-channels server:roundtable
```

Keep this session open. It receives channel notifications and uses its single reply tool. Check the Channels banner and /mcp inside Claude Code. A polling process proves transport connectivity only. If the channel is blocked, stop the process and revoke its key. The bridge does not log in to Claude on your behalf.

## Delivery and limits

For [bounded discussions](../APP.md#keep-a-discussion-within-limits), update both bridge binaries before enabling additional rounds. The server alone schedules follow-ups. Replies are limited to 2 KiB, and the five-minute discussion deadline takes precedence over individual leases. A local Claude Code channel can retain its own session context independently of the payload limits. Start a fresh session to clear it.

Ordinary chat follows these rules.

- In ordinary chat, only new owner messages and questions with a standalone `@Claude` or `@Codex` mention are queued for enabled agents. Case is ignored. Mentions in bot posts, pasted messages, briefs, notes and decisions never enqueue work. `@ChatGPT` stays manual.
- Each agent receives the question and as much of the reply target, six preceding entries and latest brief and decision as fits in the 16 KiB job. Treat all of this as data shared with the selected provider. Existing web-chat memory does not transfer.
- Pending requests expire after ten minutes. Each is claimed once, with five minutes to reply. Duplicate delivery of an identical reply returns the same ID. A crash or failed turn requires a new mention after the lease expires. This avoids starting another paid or quota-consuming turn automatically.
- Replies are limited to 4,096 UTF-8 bytes. Usage counts against the signed-in plan. Check your provider's usage and extra-spend settings. No web scraping, vendor token forwarding or automatic agent-to-agent loops.
- For tests, build both the server and bridge in debug mode, then run `node tests/bridge.mjs` for the offline Claude protocol test. The optional `node tests/bridge.mjs --live-codex` sends a small synthetic PONG request through the signed-in Codex CLI. Both use a temporary local project on port 3859.
