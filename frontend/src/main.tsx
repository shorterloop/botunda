import { createRoot } from "react-dom/client";
import { useState, useEffect } from "react";
import { Theme } from "@astryxdesign/core/theme";
import { neutralTheme } from "@astryxdesign/theme-neutral/built";
import {
  MessageSquare,
  Plus,
  Users,
  Settings,
  Menu,
  MessagesSquare,
  UserPlus,
  Download,
  LogOut,
  ArrowLeft,
  X,
  LockKeyhole,
} from "lucide-react";
import {
  Avatar,
  Badge,
  Brand,
  Button,
  Modal,
  Notice,
  TextInput,
  room,
  hosted,
  id,
  manual,
  request,
  url,
  useResource,
  useAction,
  logout,
  type Member,
  type Chat,
  type Connections,
  type Bridge,
} from "./common";
import { Account, Provision } from "./Account";
import { Agents, status } from "./Agents";
import { Conversation } from "./Conversation";
import "./styles.css";

function Setup({
  chat,
  names,
  close,
  refresh,
  bridges,
  clients,
  leave,
}: {
  chat?: Chat;
  names: string[];
  close: () => void;
  refresh: () => Promise<void>;
  bridges: Bridge[];
  clients: Connections["clients"];
  leave: () => boolean;
}) {
  const [title, set] = useState(""),
    [bots, update] = useState(chat ? chat.bots || names : []);
  const { run, busy, error } = useAction();
  return (
    <Modal title={chat ? "Invite agents" : "New chat"} close={close}>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          if (!chat && !leave()) return;
          run(async () => {
            if (new TextEncoder().encode(title).length > 120)
              throw Error("Use a shorter title (120 bytes maximum).");
            const saved = await request<number>(
              url("/chats"),
              chat
                ? { id, bots }
                : { title: title.trim() || "Untitled chat", bots },
            );
            if (!chat) {
              location.assign("?chat=" + saved);
              return;
            }
            await refresh();
            close();
          });
        }}
      >
        {!chat && (
          <TextInput
            value={title}
            onChange={set}
            label="Chat name"
            placeholder="Untitled chat"
            hasAutoFocus
          />
        )}
        <p>
          {chat
            ? "Invited agents can read this chat’s history. Removing one cancels its pending replies."
            : "Start with a blank history. Choose agents now or invite them later."}
        </p>
        <div>
          {names.map((n) => (
            <label key={n} className="choice">
              <Avatar name={n} />
              <div>
                <b>{n}</b>
                <small>{status(n, bridges, clients)}</small>
              </div>
              <input
                type="checkbox"
                checked={bots.includes(n)}
                onChange={(e) =>
                  update(
                    e.target.checked
                      ? [...bots, n]
                      : bots.filter((b) => b !== n),
                  )
                }
              />
            </label>
          ))}
        </div>
        <small>
          Only invited agents can access this chat. Connect them separately in
          My agents.
        </small>
        <Notice text={error} />
        <Button
          label={chat ? "Save participants" : "Create chat"}
          type="submit"
          isLoading={busy}
        />
      </form>
    </Modal>
  );
}
function Board() {
  const page = () =>
    location.hash === "#agents"
      ? "agents"
      : location.hash === "#settings"
        ? "settings"
        : "chat";
  const [tab, setTab] = useState(page),
    [drawer, open] = useState(false),
    [modal, show] = useState(""),
    [draft, write] = useState("");
  const chats = useResource<Chat[]>(url("/chats"), 10000);
  const me = useResource<Member>(room ? "/members/me" : "");
  const connections = useResource<Connections>(url("/connections"), 5000);
  const bridges = useResource<Bridge[]>(url("/bridges"), 5000);
  const { error, run } = useAction();
  const member = me.value,
    chat = chats.value?.find((c) => c.id === id);
  const clients = connections.value?.clients || [],
    workers = bridges.value || [];
  const names = Array.from(
    new Set([
      ...manual,
      "Codex",
      ...clients.map((c) => c.label),
      ...(chat?.bots || []),
    ]),
  );
  const invited = chat?.bots ?? names;
  const account =
    member?.name ||
    (room ? "Private room" : hosted ? "Operator" : "Local room");
  function leave() {
    return !draft || confirm("Leave this chat and discard your unsent draft?");
  }
  function go(next: string) {
    open(false);
    location.hash = next === "chat" ? "" : next;
  }
  useEffect(() => {
    const update = () => setTab(page());
    window.addEventListener("hashchange", update);
    return () => window.removeEventListener("hashchange", update);
  }, []);
  useEffect(() => {
    if (chats.value && !chat) location.replace(location.pathname);
    document.title =
      (tab === "agents"
        ? "My agents"
        : tab === "settings"
          ? "Settings"
          : chat?.title || "Private room") + " · Roundtable";
  }, [chat, tab, chats.value]);
  useEffect(() => {
    function escape(e: KeyboardEvent) {
      if (e.key === "Escape") open(false);
    }
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, []);
  const manage = () => go("agents"),
    invite = () => show("invite");
  return (
    <div className="shell">
      {drawer && (
        <button
          className="scrim"
          onClick={() => open(false)}
          aria-label="Close menu"
        />
      )}
      <aside className={drawer ? "opened" : ""}>
        <div className="line">
          <Brand />
          <button
            className="mobile"
            onClick={() => open(false)}
            aria-label="Close sidebar"
          >
            <X />
          </button>
        </div>
        <Button
          label="New chat"
          icon={<Plus size={18} />}
          size="lg"
          onClick={() => {
            open(false);
            show("create");
          }}
        />
        <button
          className={"nav " + (tab === "agents" ? "active" : "")}
          onClick={manage}
        >
          <Users />
          My agents
          <span className="count">
            {
              names.filter(
                (n) => status(n, workers, clients) !== "Not connected",
              ).length
            }
          </span>
        </button>
        <h4>Conversations</h4>
        <nav>
          {chats.value?.map((c) => (
            <button
              key={c.id}
              title={c.title + " · #" + c.id}
              className={
                "nav " + (tab === "chat" && c.id === id ? "active" : "")
              }
              onClick={() => {
                if (c.id === id) go("chat");
                else if (leave()) location.assign("?chat=" + c.id);
              }}
            >
              <MessageSquare />
              <span>{c.title}</span>
            </button>
          ))}
        </nav>
        <button
          className={"nav profile " + (tab === "settings" ? "active" : "")}
          onClick={() => go("settings")}
          aria-label="Settings"
        >
          <Avatar name={account} />
          <span>
            {account}
            <small>{member?.organization || "Private workspace"}</small>
          </span>
          <Settings />
        </button>
      </aside>
      <main className="workspace">
        <header>
          <button
            className="mobile"
            aria-label="Open menu"
            onClick={() => open(true)}
          >
            <Menu size={21} />
          </button>
          {tab === "chat" ? (
            <>
              <div className="chatTitle">
                <b>{chat?.title || "Private room"}</b>
                <small>
                  <LockKeyhole size={12} /> Private · #{id}
                </small>
              </div>
              <div className="row">
                <Button
                  label="Invite agents"
                  variant="secondary"
                  icon={<UserPlus size={16} />}
                  onClick={invite}
                  isDisabled={!chat}
                />
                <a
                  aria-label="Export chat"
                  title="Export chat"
                  href={url("/export")}
                  download
                >
                  <Download size={18} />
                </a>
              </div>
            </>
          ) : (
            <Button
              label="Back to chat"
              icon={<ArrowLeft size={17} />}
              variant="ghost"
              onClick={() => go("chat")}
            />
          )}
        </header>
        <Notice text={chats.error || me.error || error} />
        {chat && (
          <div className="chatview" hidden={tab !== "chat"}>
            <Conversation
              personal={!!member?.personal}
              names={names}
              invited={invited}
              invite={invite}
              agents={manage}
              clients={clients}
              bridges={workers}
              draft={draft}
              write={write}
            />
          </div>
        )}
        {tab === "agents" && (
          <Agents
            member={member}
            names={names}
            connections={connections.value}
            bridges={workers}
            refresh={() => {
              bridges.refresh();
              connections.refresh();
            }}
            error={bridges.error || connections.error}
          />
        )}
        {tab === "settings" && (
          <div className="page">
            <div className="stack">
              <h1>Settings</h1>
              <section className="panel stack">
                <div className="row">
                  <Avatar name={account} />
                  <h2>{account}</h2>
                  <Badge label="Private" />
                </div>
                {member?.organization && (
                  <a href="/members">
                    Manage membership · {member.organization}
                  </a>
                )}
                <Button
                  label="My agents"
                  variant="secondary"
                  icon={<Users size={16} />}
                  onClick={manage}
                />
                <Button
                  label="Return to chat"
                  icon={<MessagesSquare size={16} />}
                  variant="ghost"
                  onClick={() => go("chat")}
                />
                <a href="/ui/licenses" target="_blank" rel="noreferrer">
                  Open-source licenses
                </a>
                {hosted && (
                  <Button
                    label="Sign out"
                    icon={<LogOut size={16} />}
                    variant="ghost"
                    onClick={() => {
                      if (leave()) run(() => logout(member));
                    }}
                  />
                )}
              </section>
              {!room && hosted && <Provision />}
            </div>
          </div>
        )}
      </main>
      {modal && (
        <Setup
          chat={modal === "invite" ? chat : undefined}
          close={() => show("")}
          refresh={chats.refresh}
          names={names}
          bridges={workers}
          clients={clients}
          leave={leave}
        />
      )}
    </div>
  );
}
window.addEventListener("pageshow", (e) => {
  if (e.persisted) location.reload();
});
const root = document.getElementById("root")!;
const view = root.dataset.view!;
createRoot(root).render(
  <Theme theme={neutralTheme} mode="light">
    {view === "board" ? <Board /> : <Account view={view} />}
  </Theme>,
);
