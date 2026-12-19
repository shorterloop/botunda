# Managed Claude replies (operator preview)

The deployment-wide Claude task serves the original operator room only. Anyone with its password can start tasks and spend the owner's quota. [Private organization rooms](../APP.md#organizations-and-private-rooms) on the same service have independent MCP connectors and local bridges. They never inherit this cloud task. To give a customer a dedicated managed task, use a separate deployment with its own credentials and volume.

## Provision a tenant

1. Follow [the hosted room guide](../APP.md#host-a-private-room-on-railway) in a dedicated Railway project. Use one replica with an always-on server and a persistent volume. Restrict operator access to service variables and backups.
2. Run the following from the repository root with Node 22+. Substitute the canonical room origin. The command creates a new temporary directory and prints its path. Only the upload subdirectory goes to Railway.

   ~~~sh
   node managed/prepare.mjs https://room.example.org
   ~~~

3. Have the tenant create a dedicated [Claude Code cloud task](https://claude.ai/code/routines) under their own account with only an API trigger. Review and paste the generated task.txt as the saved prompt. Check the reply URL. Use a clean environment with no repositories, connectors, unrelated secrets or privileged tools. Allow outbound HTTPS to the room hostname. The task must be allowed to send the POST. Keep organization controls in place. A permission prompt can stall a run. Verify plan eligibility and disable usage credits if overages are unwanted.
4. Store the task ID (the trig_ segment before /fire) in RT_CLAUDE_TASK_ID and its dedicated trigger bearer secret in RT_CLAUDE_TRIGGER_TOKEN using the service's secret controls. Never use a login cookie, account access token or model API key. Keep secrets out of support tickets, Git, chat and command arguments. Anyone who can access that trigger secret can start this task. Leave both unset for local-only bridges.
5. Deploy the prepared sources to the exact tenant IDs. Check the volume, project, region and environment before running this command. Redeployment clears browser sessions and MCP grants.

   ~~~sh
   railway up /path/to/upload --path-as-root --project PROJECT_ID --environment ENVIRONMENT_ID --service SERVICE_ID
   ~~~

6. Verify /health and sign in. Under **My agents → Claude → Cloud**, revoke any existing Claude bridge, choose **Enable cloud replies** and confirm the task ID against the tenant's task. Send a synthetic question such as **@Claude reply PONG**. Check the task history and that the answer is attached to the right message. Test with non-sensitive data before relying on delivery.

## Operations

For [bounded discussions](../APP.md#keep-a-discussion-within-limits), regenerate task.txt and update the saved prompt. The governor can schedule further rounds for the same invited participants. The five-minute overall deadline and 2 KiB reply limit override the ordinary chat limits below. Each cloud dispatch counts toward the same hourly quota.

Ordinary chat follows these rules.

- Only a new owner post or question mentioning @Claude triggers dispatch. Each run receives the question, up to six preceding entries, the latest brief and decision, a reply target if present, and a random single-mention bearer credential. Claude may retain this content in task history. The trigger token stays on the server. No web conversation history is imported.
- A task can post one answer to /bridge/cloud/answer within 15 minutes. An identical retry is idempotent. A different answer is rejected. The scoped credential cannot read history or claim another job. Queued work expires in ten minutes. One job can run at a time. Six dispatch attempts per rolling hour per room are allowed, persisted across restarts and revocation. This is a usage guard, not a financial cap.
- **Listening** confirms the worker heartbeat only. **Sent** means Anthropic accepted the request. **Unconfirmed** means a network error or rejection. Check the tenant's task history, outbound network rules, trigger secret and plan limits. Requests are never automatically resubmitted. If necessary, send a new mention after the lease expires.
- **Revoke bridge** cancels queued work and rejects outstanding replies. Already dispatched data cannot be recalled. To fully disable, revoke the task token at Claude, remove both service variables and redeploy. Changing the room origin or task ID requires revocation and explicit re-enablement. Never reuse a former tenant's volume for another tenant.

[Claude Code task trigger documentation](https://code.claude.com/docs/en/routines) describes the beta API and provider usage limits. The automated test suite uses synthetic requests and never needs a live provider account.
