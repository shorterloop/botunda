import { useEffect, useState } from "react";
import { ChevronRight, Cloud, ExternalLink, Monitor, Plug } from "lucide-react";
import {
  Avatar,
  Badge,
  Button,
  CopyButton,
  TextInput,
  Notice,
  Modal,
  hosted,
  id,
  room,
  url,
  request,
  useResource,
  useAction,
  type Connections,
  type Bridge,
  type Client,
  type Member,
} from "./common";
import { Secret } from "./Account";
import { instructions } from "./routine";

export type CloudStatus = {
  state?: string;
  last?: string;
  remaining?: number;
  task?: string;
  enabled?: boolean;
};
type Props = {
  names: string[];
  connections?: Connections;
  bridges: Bridge[];
  member?: Member;
  refresh: () => void;
  error: string;
};
export function status(name: string, bridges: Bridge[], clients: Client[]) {
  const b = bridges.find((b) => b.name === name);
  return b
    ? b.working
      ? "Answering"
      : b.pending
        ? "Queued"
        : b.managed
          ? "Cloud"
          : b.online
            ? "Listening"
            : "Offline"
    : clients.some((c) => c.label === name && c.connected)
      ? "Web · manual"
      : "Not connected";
}
export function Agents({
  names,
  connections,
  bridges,
  member,
  refresh,
  error,
}: Props) {
  const [active, select] = useState<string>();
  const [method, choose] = useState("");
  const cloud = useResource<CloudStatus>(
    member?.personal ? url("/cloud") : !room && hosted ? "/managed" : "",
    5000,
  );
  const clients = connections?.clients || [];
  const local = ["Codex", "Claude"];
  function sync() {
    refresh();
    cloud.refresh();
  }
  const options = active ? clients.filter((c) => c.label === active) : [];
  const hasCloud =
    active === "Claude" && (member?.personal || (!room && hosted));
  return (
    <div className="page">
      <div className="stack">
        <div>
          <h1>My agents</h1>
          <p>Connect once, then invite agents to individual chats.</p>
        </div>
        <Notice text={error || cloud.error} />
        {member?.personal && cloud.value?.state === "off" && (
          <section className="panel stack">
            <h2>Automatic replies with Claude</h2>
            <p>
              Connect a dedicated Claude Code routine once. Then invite Claude
              and send @Claude a question. The answer appears in your chat, even
              with your computer off. Each request uses your Claude plan.
            </p>
            <Button
              label="Set up Claude cloud replies"
              onClick={() => {
                choose("cloud");
                select("Claude");
              }}
            />
          </section>
        )}
        <div className="grid">
          {names.map((name) => {
            const text = status(name, bridges, clients);
            const web = clients.some((c) => c.label === name);
            return (
              <button
                className="agent"
                disabled={!connections && !error}
                key={name}
                onClick={() => {
                  choose(
                    name === "Claude" &&
                      member?.personal &&
                      cloud.value?.state !== "disabled" &&
                      cloud.value?.state !== "local"
                      ? "cloud"
                      : web
                        ? "web"
                        : local.includes(name)
                          ? "local"
                          : "manual",
                  );
                  select(name);
                }}
              >
                <div className="line">
                  <Avatar name={name} />
                  <ChevronRight size={17} />
                </div>
                <h2>{name}</h2>
                <p>
                  {[
                    web && "Web connector",
                    name === "Claude" &&
                      (member?.personal || (!room && hosted)) &&
                      "Cloud",
                    local.includes(name) && "Local bridge",
                  ]
                    .filter(Boolean)
                    .join(" · ") || "Manual handoff"}
                </p>
                <Badge
                  label={text}
                  variant={
                    ["Listening", "Cloud", "Answering"].includes(text)
                      ? "success"
                      : "neutral"
                  }
                />
              </button>
            );
          })}
        </div>
        <section className="panel stack">
          <h3>How replies work</h3>
          <div className="info">
            <Plug />
            <div>
              <b>Web connector</b>
              <p>
                Ask your assistant in its own app to read a chat and post a
                reply. Connecting alone won’t start it.
              </p>
            </div>
          </div>
          <div className="info">
            <Cloud />
            <div>
              <b>Cloud replies</b>
              <p>
                Mention @Claude in a message or question. A verified Claude Code
                routine posts its reply here. Ordinary messages do not start a
                task.
              </p>
            </div>
          </div>
          <div className="info">
            <Monitor />
            <div>
              <b>Local bridge</b>
              <p>
                Keep a signed-in client and the bridge running on your computer
                to answer @mentions.
              </p>
            </div>
          </div>
        </section>
      </div>
      {active && (
        <Modal title={"Connect " + active} close={() => select(undefined)}>
          <div className="tabs">
            {[
              options.length > 0 && "web",
              hasCloud && "cloud",
              local.includes(active) && "local",
              "manual",
            ].map(
              (m) =>
                m && (
                  <button
                    key={m}
                    aria-pressed={method === m}
                    onClick={() => choose(m)}
                  >
                    {
                      {
                        web: "Web",
                        cloud: "Cloud",
                        local: "Local",
                        manual: "Manual",
                      }[m]
                    }
                  </button>
                ),
            )}
          </div>
          {method === "web" &&
            options.map((c) => (
              <Web
                key={c.callback}
                client={c}
                endpoint={connections!.endpoint!}
                sync={sync}
              />
            ))}
          {method === "cloud" && <CloudSetup cloud={cloud.value} sync={sync} />}
          {method === "local" && (
            <Local
              name={active}
              bridge={bridges.find((b) => b.name === active)}
              sync={sync}
            />
          )}
          {method === "manual" && (
            <div className="stack">
              <p>
                Invite {active} to the chat. Open <b>Handoff</b> under your
                message, review what you want to share, then copy it into{" "}
                {active}.
              </p>
              <p>
                Bring the response back here using{" "}
                {["Claude", "ChatGPT", "Gemini"].includes(active)
                  ? "Pasted · " + active + " in the message menu."
                  : "a note with the assistant’s name."}
              </p>
            </div>
          )}
        </Modal>
      )}
    </div>
  );
}
function Web({
  client: { label, callback, connected },
  endpoint,
  sync,
}: {
  client: Client;
  endpoint: string;
  sync: () => void;
}) {
  const [code, set] = useState("");
  const { busy, run, error } = useAction();
  useEffect(() => {
    if (!code) return;
    const t = setTimeout(() => set(""), 180000);
    return () => clearTimeout(t);
  }, [code]);
  const guide =
    label === "Claude"
      ? "https://claude.ai/customize/connectors"
      : label === "ChatGPT"
        ? "https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt"
        : "";
  return (
    <div className="stack">
      <div className="line">
        <small>{new URL(callback).hostname}</small>
        <Badge
          variant={connected ? "success" : "neutral"}
          label={connected ? "Connected" : "Not connected"}
        />
      </div>
      {connected ? (
        <>
          <p>
            Invite {label} to a chat, then ask it to open that Roundtable chat
            in its own app.
          </p>
          <Button
            variant="secondary"
            label={"Disconnect " + label}
            isDisabled={busy}
            onClick={() => {
              if (confirm("Revoke access and pending codes for " + label + "?"))
                run(async () => {
                  await request(url("/revoke"), { callback });
                  set("");
                  sync();
                });
            }}
          />
        </>
      ) : (
        <>
          <b>1. Copy your private MCP URL</b>
          <input
            readOnly
            aria-label="MCP URL"
            value={endpoint}
            onClick={(e) => e.currentTarget.select()}
          />
          <CopyButton text={endpoint} label="Copy MCP URL" />
          <b>2. Add Roundtable in {label}</b>
          <p>
            Paste this URL into a new custom{" "}
            {label === "ChatGPT" ? "MCP app" : "connector"}. Choose OAuth if
            prompted.
          </p>
          {guide && (
            <a href={guide} target="_blank" rel="noreferrer">
              Open{" "}
              {label === "Claude" ? "Claude Connectors" : "ChatGPT setup guide"}{" "}
              <ExternalLink size={14} />
            </a>
          )}
          <b>3. Approve access</b>
          <p>
            {hosted
              ? "Stay signed in to this room in the same browser. Select Allow " +
                label +
                " on the Roundtable page."
              : "Use the one-time code below on the Roundtable approval page."}
          </p>
        </>
      )}
      {code ? (
        <Secret
          title="Expires in three minutes. Only enter on the Roundtable approval page."
          value={code}
          clear={() => set("")}
        />
      ) : (
        <>
          <small>
            {hosted ? "On another device or browser?" : "One-time verification"}
          </small>
          <Button
            variant="secondary"
            label={"Show code for " + label}
            isLoading={busy}
            onClick={() =>
              run(async () =>
                set(
                  (await request<{ code: string }>(url("/pair"), { callback }))
                    .code,
                ),
              )
            }
          />
        </>
      )}
      <Notice text={error} />
    </div>
  );
}
function CloudSetup({
  cloud,
  sync,
}: {
  cloud?: CloudStatus;
  sync: () => void;
}) {
  const [task, setTask] = useState(""),
    [token, setToken] = useState("");
  const { busy, run, error } = useAction();
  if (!cloud) return <p>Checking connection…</p>;
  const state = cloud.state;
  const testing = state === "testing";
  return (
    <div className="stack">
      {!room ? (
        cloud.enabled ? (
          <p>Cloud replies enabled. Revoke the bridge under Local to stop.</p>
        ) : cloud.task ? (
          <Button
            label="Enable cloud replies"
            onClick={() => {
              if (
                confirm(
                  "Send new mentions and recent context to " +
                    cloud.task +
                    "? This uses your Claude plan.",
                )
              )
                run(async () => {
                  await request("/managed", {
                    enable: "Claude",
                    task: cloud.task,
                  });
                  sync();
                });
            }}
          />
        ) : (
          <p>Configure a dedicated Claude Code task on this server first.</p>
        )
      ) : state === "off" ? (
        <>
          <b>1. Create a dedicated routine</b>
          <p>
            Use an API trigger. Allow HTTPS to {location.hostname}. Keep other
            tools, credentials and repositories disconnected.
          </p>
          <a
            href="https://claude.ai/code/routines"
            target="_blank"
            rel="noreferrer"
          >
            Open Claude Code routines <ExternalLink size={14} />
          </a>
          <b>2. Paste these instructions into the routine and save it</b>
          <CopyButton label="Copy routine instructions" text={instructions} />
          <b>3. Verify your trigger</b>
          <TextInput
            label="Trigger ID or URL"
            value={task}
            onChange={setTask}
            autoComplete="off"
          />
          <TextInput
            label="Trigger token"
            type="password"
            autoComplete="off"
            value={token}
            onChange={setToken}
          />
          <small>
            Use only the routine token. It is stored encrypted. Testing sends a
            sample question and uses your plan. After verification, mentions
            send recent context from that chat.
          </small>
          <Button
            label="Test and connect"
            isDisabled={!token.trim() || !task.trim()}
            isLoading={busy}
            onClick={() =>
              run(async () => {
                setToken("");
                await request(url("/cloud"), { task, token });
                sync();
              })
            }
          />
        </>
      ) : state === "local" ? (
        <p>Revoke the local Claude bridge first.</p>
      ) : state === "disabled" ? (
        <p>Cloud setup is disabled on this server.</p>
      ) : (
        <>
          <p>
            {testing
              ? "Waiting up to ten minutes for a test reply. Check your trigger and network permissions if it expires."
              : state === "connected"
                ? "Verified. Return to your chat, invite Claude and send @Claude a question. The answer will appear in the same chat."
                : "Connection unavailable. Disconnect to set up again."}
          </p>
          <Button
            label={testing ? "Cancel test" : "Disconnect Claude"}
            variant="secondary"
            isDisabled={busy}
            onClick={() => {
              if (
                confirm(
                  "Remove the routine and cancel queued cloud replies in all chats?",
                )
              )
                run(async () => {
                  await request(url("/cloud"), undefined, "DELETE");
                  sync();
                });
            }}
          />
        </>
      )}
      {cloud.last && (
        <small>
          {cloud.remaining} of 6 starts left this hour · {cloud.last}
        </small>
      )}
      <Notice text={error} />
    </div>
  );
}
function Local({
  name,
  bridge,
  sync,
}: {
  name: string;
  bridge?: Bridge;
  sync: () => void;
}) {
  const [key, set] = useState("");
  const { busy, run, error } = useAction();
  if (bridge?.managed && room)
    return (
      <p>
        Cloud replies are enabled. Disconnect them under Cloud before using a
        local bridge.
      </p>
    );
  return (
    <div className="stack">
      <p>
        Use this room address with the {name} bridge. Keep the bridge and
        signed-in client running.
        {name === "Claude"
          ? " Start a new session with -ChatId " + id + " for this chat."
          : ""}
      </p>
      <CopyButton text={location.origin + room} label="Copy room address" />
      <a
        href="https://github.com/shorterloop/botunda/blob/main/bridge/README.md"
        target="_blank"
        rel="noreferrer"
      >
        Bridge setup guide <ExternalLink size={14} />
      </a>
      {bridge && (
        <p>
          {bridge.working
            ? "Answering"
            : bridge.online
              ? "Listening"
              : "Offline"}{" "}
          · {bridge.pending} pending
        </p>
      )}
      {key ? (
        <Secret
          title="Save this bridge key now. Never paste it into chat."
          value={key}
          clear={() => set("")}
        />
      ) : (
        <Button
          label={bridge ? "Revoke bridge" : "Create bridge key"}
          isLoading={busy}
          onClick={() => {
            if (
              bridge &&
              !confirm(
                "Stop " +
                  name +
                  " and cancel outstanding mentions in every chat?",
              )
            )
              return;
            run(async () => {
              const r = await request<{ token?: string }>(url("/bridges"), {
                name,
                enable: !bridge,
              });
              set(r.token || "");
              sync();
            });
          }}
        />
      )}
      <Notice text={error} />
    </div>
  );
}
