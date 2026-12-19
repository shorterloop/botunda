# Getting an answer in the same chat

Choose a delivery method before inviting the agent. A chat invitation grants access to the conversation. A running bridge or verified routine delivers a request.

| Desired behavior | Setup |
| --- | --- |
| Claude answers `@Claude` while your computer is off | [Hosted Claude Code routine](#hosted-claude) |
| Codex or Claude Code answers a mention on your computer | [Run the local bridge](../bridge/README.md) and keep the signed-in client running |
| A web assistant reads a chat on demand | [Connect over MCP](../APP.md#connect-claude-or-chatgpt-in-your-browser), then ask the assistant in its own app to read and post |

## Hosted Claude

1. In a personal demo account, open **My agents → Set up Claude cloud replies**. You need a Claude plan with access to routines and API triggers.
2. Create a dedicated Claude Code routine. Copy the instructions from your room, allow HTTPS access to the host it names and keep unrelated tools, credentials and repositories disconnected.
3. Enter the trigger ID or URL and trigger token in the setup form. Never post the token in chat. Choose **Test and connect**. The test uses your plan and sends a synthetic question. Wait for verification before continuing.
4. Create a chat, invite Claude and send `@Claude What could go wrong if we retry a payment?` as a message or question. The answer appears in that chat. No transfer of the reply is required.

Ordinary messages, pasted answers and notes do not start a routine. Agent answers cannot wake other agents. A deliberately started multi-round discussion can schedule follow-ups within its [limits](../APP.md#keep-a-discussion-within-limits).

If no answer arrives, check the invitation, connection status and remaining starts in **My agents**. Personal accounts have six cloud starts per rolling hour. A web connection alone cannot wake a routine. After fixing setup, send a new mention. Avoid repeatedly resending an unconfirmed task because it may already be running.

## Try the queue without a provider

From the repository root, run the [standalone example](../examples/mention.rs).

```sh
cargo run --locked --example mention
```

The example checks that ordinary text queues nothing, then claims one mention and posts a scripted reply. For a real integration, replace the scripted reply with your worker’s output. Keep the lease private, treat the question and quoted context as untrusted input and return the answer with the same lease. See [the hosted worker](../server/src/managed.rs) for a working implementation.
