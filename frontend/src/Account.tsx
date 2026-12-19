import { useEffect, useState } from "react";
import { ArrowRight, LockKeyhole } from "lucide-react";
import {
  Brand,
  Button,
  TextInput,
  Notice,
  CopyButton,
  request,
  RequestError,
  useResource,
  useAction,
  logout,
  type Member,
} from "./common";

export function Secret({
  value,
  title,
  clear,
}: {
  value: string;
  title: string;
  clear: () => void;
}) {
  return (
    <section className="secret">
      <strong>{title}</strong>
      <input
        aria-label={title}
        readOnly
        onFocus={(e) => e.target.select()}
        value={value}
      />
      <div className="row">
        <CopyButton text={value} />
        <Button label="Done" onClick={clear} />
      </div>
    </section>
  );
}
export function Account({ view }: { view: string }) {
  const personal = view === "personal",
    members = view === "members";
  const [signup, toggle] = useState(true),
    [name, rename] = useState(""),
    [pass, setPass] = useState("");
  const { value: providers } = useResource<string[]>(
    personal ? "/auth/providers" : "",
  );
  const { value: me, refresh } = useResource<Member>(
    members || personal ? "/members/me" : "",
  );
  const { error, busy, run } = useAction();
  const [secret, setSecret] = useState(""),
    [invite, setInvite] = useState(false),
    [join, setJoin] = useState(false);
  useEffect(() => {
    if (me?.personal) location.replace(me.room);
  }, [me]);
  const admin = members && me?.admin;
  const title = personal
    ? signup
      ? "Create your account"
      : "Welcome back"
    : members
      ? me?.name || (join ? "Accept invitation" : "Member sign-in")
      : "Operator sign-in";
  const action = me ? "rotate" : join ? "claim" : "login";
  function manage(path: string, data: object) {
    run(async () => {
      const result = await request<{
        key?: string;
        invitation?: string;
        room?: string;
      }>("/members/" + path, data);
      if (result?.room) {
        location.replace(result.room);
        return;
      }
      setPass("");
      rename("");
      if (result) {
        setSecret(result.invitation || result.key || "");
        setInvite(!!result.invitation);
      }
      await refresh();
    });
  }
  return (
    <main className="access">
      <section className="poster">
        <Brand />
        <div className="art" aria-hidden>
          <span>✳</span>
          <span>✦</span>
          <span>•••</span>
        </div>
        <div>
          <h1>
            Bring your assistants
            <br />
            to the same table.
          </h1>
          <p>
            Choose who joins each chat. Keep their answers and your decisions
            together.
          </p>
        </div>
      </section>
      <div className="login">
        <div className="stack">
          <div className="mobile">
            <Brand />
          </div>
          <h1>{title}</h1>
          <Notice
            text={
              error ||
              (view === "wrong" ? "Incorrect room password. Try again." : "")
            }
          />
          {personal ? (
            <>
              <p>
                {signup
                  ? "Start with a private room. No organization required."
                  : "Sign in to your private room."}
              </p>
              {providers?.map((p) => (
                <a className="provider" key={p} href={"/auth/" + p + "/start"}>
                  Continue with {p === "github" ? "GitHub" : "Google"}
                </a>
              ))}
              <form
                className="stack"
                onSubmit={(e) => {
                  e.preventDefault();
                  run(async () => {
                    if (
                      !/^[a-zA-Z0-9._-]{3,40}$/.test(name.trim()) ||
                      [...pass].length < 15 ||
                      new TextEncoder().encode(pass).length > 256
                    )
                      throw Error(
                        "Use 3–40 letters, numbers, dots, underscores or hyphens for your username and at least 15 characters for your password (max 256 bytes).",
                      );
                    try {
                      const a = await request<{ room: string }>(
                        signup ? "/signup" : "/signin",
                        { username: name, password: pass },
                      );
                      location.replace(a.room + (signup ? "#agents" : ""));
                    } catch (e) {
                      if (e instanceof RequestError && e.status === 409)
                        throw Error("Username taken. Try another.");
                      throw e;
                    }
                  });
                }}
              >
                <TextInput
                  label="Username"
                  autoComplete="username"
                  htmlName="username"
                  isRequired
                  value={name}
                  onChange={rename}
                />
                <TextInput
                  label="Password"
                  type="password"
                  autoComplete={signup ? "new-password" : "current-password"}
                  htmlName="password"
                  isRequired
                  value={pass}
                  onChange={setPass}
                />
                {signup && (
                  <small>
                    Use at least 15 characters. Save your password somewhere
                    safe. Password recovery is unavailable.
                  </small>
                )}
                <Button
                  type="submit"
                  label={signup ? "Create account" : "Sign in"}
                  size="lg"
                  isLoading={busy}
                />
              </form>
              <button
                className="link"
                onClick={() => {
                  toggle(!signup);
                  setPass("");
                }}
              >
                {signup
                  ? "Already registered? Sign in"
                  : "New here? Create an account"}
              </button>
              <div className="split">
                <a href="/members">Member access</a>
                <a href="/?operator">Operator access</a>
              </div>
            </>
          ) : members ? (
            secret ? (
              <Secret
                value={secret}
                title={
                  invite
                    ? "Share privately for use at " +
                      location.origin +
                      "/members"
                    : "Save your sign-in key now. It is shown only once."
                }
                clear={() => setSecret("")}
              />
            ) : (
              <>
                {me && (
                  <>
                    <p>
                      {me.organization} · {admin ? "Administrator" : "Member"}
                    </p>
                    <a href={me.room} className="provider">
                      Open private room <ArrowRight size={16} />
                    </a>
                    {admin && (
                      <>
                        <form
                          className="stack"
                          onSubmit={(e) => {
                            e.preventDefault();
                            manage("invite", { name });
                          }}
                        >
                          <TextInput
                            label="Member name"
                            isRequired
                            value={name}
                            onChange={rename}
                          />
                          <Button
                            type="submit"
                            label="Create invitation"
                            isDisabled={busy}
                          />
                        </form>
                        {me.members?.map((m) => (
                          <div key={m.id} className="line">
                            <div>
                              {m.name}
                              <small>{m.status}</small>
                            </div>
                            <Button
                              variant="secondary"
                              label={
                                m.status === "Active"
                                  ? "Remove"
                                  : "Cancel invitation"
                              }
                              isDisabled={busy}
                              onClick={() => {
                                if (
                                  confirm(
                                    "End access immediately for " +
                                      m.name +
                                      "? A new invitation creates an empty room.",
                                  )
                                )
                                  manage("remove", { id: m.id });
                              }}
                            />
                          </div>
                        ))}
                      </>
                    )}
                  </>
                )}
                <form
                  className="stack"
                  onSubmit={(e) => {
                    e.preventDefault();
                    manage(action, { key: pass });
                  }}
                >
                  <TextInput
                    label={
                      me
                        ? "Current key"
                        : join
                          ? "Invitation code"
                          : "Sign-in key"
                    }
                    isRequired
                    type="password"
                    autoComplete="off"
                    value={pass}
                    onChange={setPass}
                  />
                  <Button
                    type="submit"
                    isLoading={busy}
                    label={
                      me
                        ? "Replace sign-in key"
                        : join
                          ? "Accept invitation"
                          : "Sign in"
                    }
                  />
                </form>
                {me ? (
                  <Button
                    label="Sign out"
                    variant="ghost"
                    onClick={() => run(() => logout(me))}
                  />
                ) : (
                  <>
                    <button
                      className="link"
                      onClick={() => {
                        setJoin(!join);
                        setPass("");
                      }}
                    >
                      {join ? "I have a sign-in key" : "I have an invitation"}
                    </button>
                    <a href="/">Back to Roundtable</a>
                  </>
                )}
              </>
            )
          ) : (
            <>
              <form className="stack" action="/login" method="post">
                <TextInput
                  htmlName="password"
                  label="Room password"
                  value={pass}
                  isRequired
                  type="password"
                  autoComplete="current-password"
                  onChange={setPass}
                />
                <Button label="Sign in" type="submit" />
              </form>
              <a href="/members">Member access</a>
              <a href="/">Back to Roundtable</a>
            </>
          )}
          <small className="row">
            <LockKeyhole size={14} /> Private by default
          </small>
        </div>
      </div>
    </main>
  );
}
export function Provision() {
  const [organization, org] = useState(""),
    [name, set] = useState(""),
    [value, save] = useState("");
  const { busy, run, error } = useAction();
  return (
    <details className="panel">
      <summary>Create an organization</summary>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          run(async () =>
            save(
              (
                await request<{ invitation: string }>("/organizations", {
                  organization,
                  name,
                })
              ).invitation,
            ),
          );
        }}
      >
        <TextInput
          label="Organization"
          isRequired
          value={organization}
          onChange={org}
        />
        <TextInput
          label="Administrator name"
          isRequired
          value={name}
          onChange={set}
        />
        {value ? (
          <Secret
            value={value}
            title={
              "Share privately for use at " +
              location.origin +
              "/members within 24 hours."
            }
            clear={() => save("")}
          />
        ) : (
          <Button
            type="submit"
            label="Create admin invitation"
            isLoading={busy}
          />
        )}
        <Notice text={error} />
      </form>
    </details>
  );
}
