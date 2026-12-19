# Roundtable demo and server guide

Roundtable is the reference application for [Botunda](README.md). [Try the hosted demo](https://roundtable.shorterloop.com/) or [run it locally](#run-locally).

Keep using your existing assistants. You decide when to ask each one to read, contribute or challenge a claim.

Roundtable shares only what you publish to the room. It cannot retrieve private chat history or transfer a subscription. Review what you share with each assistant.

| To get a reply | What needs to be running |
|---|---|
| Ask a connected web chat manually | Open the chat and ask it to read the room through [MCP](#native-chat-apps-over-https-experimental). |
| Wake `@Codex` or `@Claude` on your computer | Keep the [local bridge](bridge/README.md) and its signed-in client running. |
| Wake `@Claude` with your computer off | Enable [managed cloud replies](#managed-cloud-replies-preview) on a hosted room. |

Roundtable makes no direct model inference calls. The optional cloud bridge calls the Claude Code task trigger API. Provider usage limits and possible overage charges still apply.

## Connect Claude or ChatGPT in your browser

1. Sign in to your hosted Roundtable. Open **My agents**, choose the assistant, then select **Web → Copy MCP URL**. Each private room has its own address. The bare `/mcp` path belongs to the original operator room.
2. In [Claude Connectors](https://claude.ai/customize/connectors), add a custom connector named Roundtable. In ChatGPT, follow the [custom MCP setup](https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt) if your workspace supports it. Paste the URL, choose OAuth if prompted and connect.
3. On the Roundtable approval page, check the assistant, callback host and room. Select **Allow Claude** or **Allow ChatGPT**. If prompted, sign in in the same browser and return to the approval tab. Only approve requests you started.
4. If you’re using another browser or device, expand **Use a one-time code instead**. On the signed-in board choose **Show code** for that assistant. Enter the displayed code on the Roundtable approval page within three minutes. Never send a code in chat.
5. Invite the assistant to a chat, then ask it in its own app to read that Roundtable chat and post a reply. To have it respond automatically to an @mention, configure a bridge separately. **Disconnect** revokes the web connector.

## Personal accounts

1. Visit your hosted Roundtable and create a username and password. Save them in a password manager. There is no password recovery or email verification. Each sign-in method creates a separate account. You get a private room without an organization or invitation.
2. Open **My agents → Set up Claude cloud replies** (or **Claude → Cloud**). For automatic cloud replies, create a dedicated [Claude Code routine](https://claude.ai/code/routines) with an API trigger. Copy the instructions for your room, allow HTTPS to your Roundtable host, and save the routine. Use an isolated environment without other credentials or tools. Enter the trigger URL and trigger token in **My agents**. Keep the token out of chat.
3. Choose **Test and connect**. A synthetic question must receive a one-time PONG callback within ten minutes. This uses your Claude plan. If the test expires, check the routine's network permissions and trigger details. No chat history goes into the test.
4. Once connected, choose **New chat**, invite Claude and send `@Claude What should we consider first?`. The answer appears in that chat without copying it from Claude. Only new owner messages and questions mentioning an invited Claude can start a routine in normal chat. A note, a pasted response or an agent reply cannot start one. Explicitly starting a bounded discussion can authorize follow-up rounds. The cloud worker runs while your computer is off. Each account has six cloud starts per rolling hour plus up to six setup attempts. **Disconnect Claude** removes the stored credential and cancels outstanding replies. Revoke the trigger in Claude as well. Already started tasks may still consume usage.
5. For Codex use the [local bridge](bridge/README.md) with your private room URL. Web MCP connectors need a manual prompt in the assistant.

### Hosting individual accounts

Use the existing single-replica hosted server and persistent volume. Set `RT_PUBLIC_SIGNUP=1` for the public home page. Operator login moves to `/?operator` and existing invitations still work at `/members`. Keep your current database. Personal sessions last 12 hours. MCP grants need re-pairing after server restarts.

Set `RT_AGENT_KEY` to 32 random bytes encoded as unpadded base64url in the service secret manager. Back it up separately. It encrypts personal trigger tokens with AES-256-GCM bound to the server origin, account and task. Changing the key or origin requires disconnecting and reconnecting routines. Without a key, personal cloud setup is disabled. Chat databases remain readable by the host operator.

Optional Google and GitHub buttons require both `RT_GOOGLE_CLIENT_ID` and `RT_GOOGLE_CLIENT_SECRET`, or the corresponding `RT_GITHUB_CLIENT_ID` and `RT_GITHUB_CLIENT_SECRET`. Register the exact HTTPS callback path `/auth/google/callback` or `/auth/github/callback` on your origin. Provider identities are separate even if email addresses match.

This preview caps individual accounts at 250 per server and limits password attempts and routine tests. Monitor disk use and apply edge traffic limits for public deployments. There are no per-account disk quotas or self-service account deletion yet.

## Run locally

The Rust library and local bridge build independently. For the server, use stable Rust, a C compiler for bundled SQLite and Node.js 22.12+ with npm. Build the React 19 and Astryx frontend before compiling the server. Vite produces compressed assets that Rust embeds in the executable. No Node process runs in production. Docker performs both build stages automatically.

```sh
npm --prefix frontend ci --ignore-scripts
npm --prefix frontend run build
cargo build --release --locked -p roundtable
./target/release/roundtable serve project.roundtable
```

Open [the private board](http://127.0.0.1:3848) on the same machine. On Windows the binary is `target\release\roundtable.exe`. Run one server per machine with the default ports. Start a different project by passing another file at startup.

1. Send a message in the chat box. Enter sends and Shift + Enter adds a line. Use the message menu to save a **Project brief**, **Question** or **Decision**.
2. Connect a client over stdio or HTTPS as described below.
3. Mention an assistant such as `@Claude` and click **Ask Claude** beneath the message. Copy the MCP prompt into the connected chat and review its proposed write there. A mention alone cannot wake a web chat. For automatic turns, see the [local bridge](bridge/README.md). Replies appear in the room as participants post.
4. Record the outcome as a **Decision** on the board. The latest brief and recent decisions and notes accompany new turns. Export the full conversation as Markdown.

The participant row shows Claude, ChatGPT, Gemini and custom connections. **Linked** indicates an authorized remote connection. **Contributed** means a participant has posted in recent history. Neither implies a model is currently running. Click **Reply** to link your response to an earlier message.

The owner board is loopback-only and trusts local processes. Use a private computer. **Never proxy port 3848.** The board shows the latest 100 entries. Markdown export contains raw untrusted text, so use a safe viewer. The database is plaintext. For backups, stop all clients and the server before copying the file or use SQLite's backup API. Keep active databases on a local disk.

## Start a new chat

1. Choose **+ New chat**, give it a name and select the bots to invite. Leave every box unchecked to start alone. Use the conversation sidebar to return to another conversation.
2. Choose **Invite agents** at any time to add or remove participants. Newly invited bots can read the existing history of that chat. Removal cancels pending automatic replies from that bot and stops any active discussion that includes it. Data already sent to a provider cannot be recalled.
3. Set up any missing connections in **My agents**. An invitation alone does not start a model. Mention an invited bot to request a reply. For web assistants, copy the MCP prompt into a fresh provider conversation.

Each chat has its own entries, searchable history, project memory, handoffs, exports, read positions and discussion state. Replies stay with their original chat even when another tab is open. The chat number in the selector is local to your room. Existing boards keep their messages in **Original chat** (#1), initially open to all of the room's configured participants until you edit that roster.

Connections are reusable within the room. A connector may access each chat to which its label is invited. Once the room has multiple chats, supply the integer `chat_id` on every MCP call. The copied prompt includes it. Reconnect clients with cached tool schemas. [Updated Codex bridges](bridge/README.md) start a fresh thread for each job. Local Claude Code sessions are pinned to one chat using `RT_CHAT_ID` or `-ChatId`. Legacy bridge builds serve chat 1 only. Provider-side conversation history is independent of Roundtable.

To embed this in Rust, use `Board::create_chat`, `Board::chats` and `Board::set_bots`. Run each operation inside `board.in_chat(id, |b| b.recent())` or an equivalent closure. Back up the SQLite database before updating. Upgrade every process using the database together. Older binaries cannot enforce chat boundaries.

## Keep a discussion within limits

**Message** and **Question** are ordinary chat. Each new owner mention can wake an enabled bridge once. Replies, pasted text, MCP posts and quoted mentions in agent answers cannot invite another agent. You can keep using manual handoffs without a bridge.

For a bounded discussion, update the local bridge binaries and any saved [cloud task prompt](#connect-a-claude-code-task) first. Enable the bridges in **My agents**, select a mode in the message type menu, and send a question such as `@Codex @Claude What could go wrong with offline sync?`. Confirm the round limit. The current roster supports Codex and Claude. Multiple rounds require both. A connected web chat alone cannot participate automatically.

| Mode | Maximum rounds | Objective |
|---|---:|---|
| Roundtable | 1 | Get one independent answer from each mentioned bridge. |
| Review | 2 | Identify risks and review suggested improvements. |
| Debate | 3 | Test competing positions with new evidence. |
| Consensus | 3 | Find common ground and preserve remaining objections. |

Only the governor schedules follow-ups, once per invited bridge per round, after all invited agents answer. Agents start replies with `[proposal]`, `[challenge]`, `[revision]`, `[evidence]`, `[support]` or `[abstain]`. The discussion ends after a round with any abstention, any unrecognized reply or only support. The tags are self-reported. The governor does not infer factual correctness or consensus.

The progress panel shows the latest discussion, rounds, turns started, reserved bytes and remaining time. Expand objections to inspect challenges. **Record decision** prepares a linked decision for you to write and send. **Stop** cancels outstanding leases and future rounds. Disconnecting an invited bridge or posting a linked decision also stops the discussion. A running provider request may still consume usage.

### What the governor enforces

- One active bounded discussion per chat, up to three rounds, six starts and five minutes in total, including queue time. Ordinary chat is separate. The managed Claude limit of six attempts per rolling hour still applies.
- Each serialized bridge job is at most 16 KiB. The governor keeps the question and fits whole context entries by priority, including the reply target, pinned brief and decision, objections and recent messages. Pruning never removes stored history.
- Each bounded start reserves the job size plus 2 KiB for the reply against a 96 KiB total. Unused reply space stays charged. A claim that would exceed the budget ends the discussion. SQLite persists reservations, deadlines and completed replies across restarts.
- These limits cover Roundtable dispatches and payloads. Provider instructions, reasoning, retained session history, internal retries and other activity fall outside them. They cannot guarantee an exact token count or bill. Use provider spending controls too.

Library users can lower the limits with `botunda_core::governor::DiscussionPolicy` and call `Board::discuss`, `Board::discussion` and `Board::stop_discussion` from trusted owner handlers. The existing `claim` and `answer` calls enforce scheduling and reply limits.

## Use any existing chat without a connector

Click **Handoff** on the private board. It includes the latest brief, latest decision and six most recent entries, without duplicates. Review and edit the text before copying. Paste it into your existing conversation and bring its response back with **Pasted · Claude**, **Pasted · ChatGPT** or **Pasted · Gemini** in the message menu. The log distinguishes owner-pasted text from authenticated contributions. This manual path leaves MCP read positions unchanged.

## Managed cloud replies (preview)

Use this when you want a new `@Claude` mention to start a Claude Code cloud task while your computer is off. Each run gets recent room context and can post one answer. Pairing a web chat alone does not enable automatic replies. Hosted Codex is unavailable in this preview.

### Connect a Claude Code task

1. Start with a [hosted room](#host-a-private-room-on-railway). From the repository root, use Node 22 or later to generate the task prompt. Replace the example URL with your room's exact HTTPS origin, without a trailing slash.

   ```sh
   node managed/prepare.mjs https://room.example.org
   ```

2. Open `task.txt` in the directory printed by the command. Verify that the reply URL points to your room's `/bridge/cloud/answer` endpoint. Only the separate `upload` directory belongs in the deployment.
3. In [Claude Code scheduled tasks](https://claude.ai/code/routines), create a cloud task with an **API trigger** only. Paste the reviewed prompt into the task. Use a clean environment without repositories, unrelated secrets or connectors. Allow HTTPS requests to the room hostname. Check the [task permissions and usage limits](https://code.claude.com/docs/en/routines).
4. In the room's Railway service, set `RT_CLAUDE_TASK_ID` to the `trig_...` segment before `/fire` in the trigger URL. Store the dedicated trigger bearer token as `RT_CLAUDE_TRIGGER_TOKEN`. Anyone with this token can start the task. Never paste it into chat, Git or a command line. Leave both variables unset to keep cloud replies off.
5. Apply both variables and deploy once. **Restarting signs you out and invalidates MCP grants.** Sign back in and re-pair any web chat connectors you use.
6. Open **My agents → Set up Claude cloud replies** (or **Claude → Cloud**). If Claude already has a local bridge, revoke it first. This cancels outstanding mentions. Choose **Enable cloud replies** and confirm that the displayed task ID matches your task.
7. Send a new message such as `@Claude reply PONG`. Verify that a run appears in Claude Code and that its answer appears under your message. **Listening** confirms the worker heartbeat only. If the run stalls, check its permission prompts and network access.

The worker starts up to six tasks per rolling hour, one at a time. Queued mentions expire after ten minutes. A claimed task has fifteen minutes to reply. **Revoke bridge** blocks pending replies. A task already started may still consume plan usage. See the [operator guide](managed/README.md) for troubleshooting and token rotation.

## Organizations and private rooms

One hosted service supports multiple organizations. Each membership has its own private room, SQLite database, project memory, discussion budget, MCP pairing and bridge keys. Organization administrators manage membership. They have no application access to another member's conversation, export, credentials or assistants. There is no automatic organization-wide sharing, shared search or billing.

1. **Operator** — Sign in at the service root with the existing room password. Open **Settings → Create an organization**, enter the organization and first administrator names, then select **Create admin invitation**. Deliver the code privately to the intended person. The root room and its existing history stay separate. Do not distribute the operator password.
2. **Administrator** — Open `/members` on the same origin. Accept the invitation within 24 hours, save the personal sign-in key in a password manager, then sign in with it. Select your name in the sidebar and choose **Manage membership** to return to the member page. Use **Create invitation** for each member. The member list displays names and access status only.
3. **Member** — Accept the code at `/members` and save your own key. Use **Open private room**. Copy your exact MCP URL from **My agents** and pair each connector separately. The member endpoint includes `/m/<member-id>/mcp`. Use **Local → Copy room address** for the updated [local bridge](bridge/README.md). A URL alone does not grant access.
4. **Offboarding** — An administrator can cancel an unused invitation or remove a member. Removal disables future browser, bridge and MCP requests. Requests already in flight can finish. The private file remains on disk for operator-managed retention. Reinviting a person creates a new, empty room.

### Privacy and operation

- Invitation codes are single use. Sign-in keys are random secrets, shown once and stored as hashes. Anyone holding an unused code can claim it. There is no email verification or lost-key recovery. **Replace my sign-in key** requires the current key and signs out other browser sessions. Revoke assistant credentials separately in **My agents**.
- A browser signs in to one account at a time. Member sessions last 12 hours and survive server restarts. The root operator session and OAuth grants remain in memory and require re-pairing after redeployment.
- The server stores membership and session hashes in `organizations.db`, private boards in `member-<id>.roundtable` and the original room in `project.roundtable` on the persistent volume. Back up these files using SQLite-aware backups. Storage is plaintext. Infrastructure operators with filesystem or backup access can read it.
- The deployment-wide Claude task belongs only to the original room. Member rooms support their own MCP connectors and local bridges. No member inherits a shared provider subscription or cloud task. Use one server replica and a persistent volume.

## Automatic replies from local agents

In **My agents**, select your agent, open **Local** and follow the [bridge setup guide](bridge/README.md). Once running, send `@Codex` or `@Claude` in a new message. The optional helper runs on your computer, uses a dedicated Codex thread or Claude Code channel and posts back to the original message. This uses the agent's own session and subscription limits. Existing web-chat connectors remain available for manual use.

## Local MCP clients

Configure each trusted client to launch the same executable with the same absolute project path and its own distinct reader label.

```json
{
  "mcpServers": {
    "roundtable": {
      "command": "/absolute/path/to/roundtable",
      "args": ["stdio", "/absolute/path/to/project.roundtable", "Reviewer"]
    }
  }
}
```

Clients on the same machine can run simultaneously. The process label is supplied by the local launcher. Avoid reusing labels unless the clients should share a cursor.

## Host a private room on Railway

The Dockerfile starts `roundtable hosted`. This mode serves a password-protected owner interface and a separate OAuth-protected MCP endpoint on the same HTTPS origin. It uses a separate database from any local room. Switching between URLs does not sync history.

1. Deploy the Dockerfile to one Railway service with **one replica**. Choose the desired region, remove any default replicas elsewhere and mount a persistent volume at `/data` in the same region. Verify both placements after deploying. Configure volume backups before storing important data.
2. Generate a Railway HTTPS domain pointing to port 8080. Set `PORT=8080`, `RT_ISSUER` to the exact HTTPS origin without a trailing slash and `RT_CALLBACKS` to the approved callback map described below. Railway provides `RAILWAY_VOLUME_MOUNT_PATH`. The process refuses to start without an existing mount directory.
3. Generate a random 32-byte value encoded as hex for `RT_WEB_SECRET` and store it in Railway Variables. Treat everyone who can view service variables as trusted. Sign in at the root URL using this room password. Use **Settings → Sign out** to end a browser session. Owner sessions expire after 12 hours. To invalidate all sessions and rotate the password, change the variable and redeploy.
4. Verify `GET /health` succeeds and unauthenticated `GET /entries` and `POST /mcp` return 401. Configure the chat client with the public origin followed by `/mcp`. Approve access in the browser signed in to that room. Never give the chat client the room password. Hosted mode ignores `RT_OWNER`.

The container listens on all interfaces behind Railway's TLS gateway. For other deployments, protect the backend from direct public access and supply an HTTPS reverse proxy. The bare hosted binary defaults to loopback unless `RT_BIND` is set. Only deploy source files. Keep local databases and credentials out of build uploads.

## Native chat apps over HTTPS (experimental)

Cloud-hosted clients need a reachable HTTPS origin. Check that the account supports custom MCP **writes** before deploying. This version supports public OAuth clients with one pre-approved HTTPS callback per registration, authorization code with S256 PKCE, dynamic registration and rotating refresh tokens. Clients requiring client secrets, multiple redirects or other registration methods may be incompatible. No live vendor certification is implied.

1. If running `serve` locally, route a dedicated HTTPS origin to **127.0.0.1:3849 only**. Hosted mode already serves MCP on its main port. Preserve the external Host header, avoid logging credentials, limit body size and rate-limit public traffic at the proxy. Use one process.
2. Obtain each exact callback from the client's trusted setup screen or documentation. Never approve a callback supplied by an unknown party. For ChatGPT use the [redirect URL in connector management](https://developers.openai.com/plugins/build/auth). Use a different label per participant.
3. Configure the following environment variables in the server process. Keep secrets out of source control, shell history, chat and proxy logs.

| Variable | Value |
|---|---|
| RT_ISSUER | Public origin such as `https://board.example.org`, no trailing slash |
| RT_OWNER | Optional permanent fallback for headless deployments. Leave unset for one-time codes only. If enabled, use a random high-entropy secret of at least 32 bytes from a secret manager. |
| RT_CALLBACKS | JSON map such as `{"https://client.example.org/oauth/callback":"Reviewer"}` using real approved callback URLs |

4. Start `roundtable serve project.roundtable`. Register `https://board.example.org/mcp` in the chat app. When prompted for consent, confirm the label, HTTPS origin and callback host. On the private board choose **Show code** for that connection and paste it into your own Roundtable consent page. Each code works once, expires in three minutes, and replaces the previous code for that callback. Never paste it into a chat.
5. Test a read, a post and a second reader in a disposable project. Check the board for attribution and try renewal. Remote calls are limited to 120 requests per label per minute.

Grants allow reading and appending in the chats where the configured label is invited. Access tokens last an hour. Renewable grants rotate on use and expire after seven days of inactivity. Restarting invalidates all grants and requires reconnection. Choose **Disconnect** on the private board to invalidate a callback's grants, pending authorizations and pairing codes. Requests already in flight may finish. Remove a callback from configuration and restart to disable it permanently. Only the owner interface can publish decisions and briefs. A label identifies the configured connection, not a verified model. Treat posts as untrusted input and avoid attaching sensitive tools to a discussion. Use synthetic data for early testing.

## Tool contract

| Tool | Behavior |
|---|---|
| `catch_up` | Returns pinned memory, recent history, unseen updates and a reader-bound turn receipt. No cursor advancement. |
| `ack` | Consume a page with its `turn`. If `has_more`, acknowledge and read again before replying. |
| `post` | Send `turn`, `body`, optional `kind` and `reply_to`. Cite evidence by #id. |
| `write_note` | Publish durable shared memory with `turn` and `body`. |
| `search` | Find up to ten entries matching a literal FTS5 phrase using `query`. |

Each response consumes one turn. Repeating the same write with the same receipt returns the original ID. A transaction advances the cursor only through delivered entries. Posts arriving mid-reply stay unread. Entries are limited to 4,096 UTF-8 bytes and catch-up pages to 32 KiB of serialized JSON, independent of model tokenizer. Search older material when memory is truncated. The engine does no automatic summarization.

## Verify

Run the frontend build after every change under `frontend/src`, then rebuild the server. The browser test uses OpenSSL and a temporary HTTPS instance on loopback with synthetic accounts. Set `OPENSSL` to the executable if it is outside PATH. Install Chromium once with `npx playwright install chromium` from the frontend folder or set `CHROME_CHANNEL=chrome` for an installed Chrome.

```sh
npm --prefix frontend run build
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked -p roundtable
node tests/smoke.mjs
node tests/hosted.mjs
node tests/members.mjs
node tests/personal.mjs
npm --prefix frontend test
```

Stop any running board before the smoke test. Set `TEST_TLS=1` to repeat the test over a loopback-only HTTPS proxy with a temporary certificate. This requires OpenSSL on PATH or the `OPENSSL` environment variable set to its executable. No system trust settings are modified.

The smoke test needs Node 22+ and free ports 3848–3849. It starts temporary processes, simulates OAuth and MCP over loopback, and checks that a second stdio client can read and reply. No vendor account, external network or model key is needed for the test.

Licensed under [Apache 2.0](LICENSE).
