import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "@astryxdesign/core/Button";
import { TextInput } from "@astryxdesign/core/TextInput";
import { Badge } from "@astryxdesign/core/Badge";
import { Copy, X, Check } from "lucide-react";
export { Button, TextInput, Badge };
export const room =
  location.pathname.match(/^\/m\/[a-zA-Z0-9_-]{43}/)?.[0] || "";
export const hosted = location.protocol === "https:";
export const id = Number(new URLSearchParams(location.search).get("chat") || 1);
export function url(path: string) {
  return (
    room +
    path +
    (["/entries", "/discussion", "/handoff", "/bridges", "/export"].includes(
      path,
    )
      ? "?chat=" + id
      : "")
  );
}
export class RequestError extends Error {
  constructor(public status: number) {
    super(
      (
        {
          400: "Check the details and try again.",
          401: "Sign in again or check your credentials.",
          403: "This account does not have permission.",
          409: "The settings changed. Refresh and try again.",
          429: "Too many attempts. Try again later.",
          503: "This service is currently unavailable.",
        } as Record<number, string>
      )[status] || "Request failed. Please try again.",
    );
  }
}
export async function request<T>(
  path: string,
  data?: unknown,
  method = data === undefined ? "GET" : "POST",
): Promise<T> {
  const res = await fetch(path, {
    method,
    headers: data === undefined ? {} : { "Content-Type": "application/json" },
    body: JSON.stringify(data),
    redirect: "error",
  });
  if (!res.ok) throw new RequestError(res.status);
  return res.headers.get("content-type")?.includes("application/json")
    ? res.json()
    : (undefined as T);
}
export interface Member {
  name: string;
  room: string;
  personal?: boolean;
  organization?: string;
  admin?: boolean;
  members?: { id: string; name: string; status: string }[];
}
export type Chat = { id: number; title: string; bots: string[] | null };
export type Entry = {
  id: number;
  author: string;
  created: string;
  body: string;
  reply_to: number | null;
  kind: string;
};
export type Client = { label: string; callback: string; connected: boolean };
export type Bridge = {
  name: string;
  online: boolean;
  working: boolean;
  pending: number;
  managed: boolean;
};
export type Connections = { clients: Client[]; endpoint?: string };
export const manual = ["Claude", "ChatGPT", "Gemini"];
export function useResource<T>(path: string, interval = 0) {
  const [value, set] = useState<T>(),
    [error, fail] = useState(""),
    seq = useRef(0);
  async function refresh() {
    if (!path) return;
    const n = ++seq.current;
    try {
      const data = await request<T>(path);
      if (n === seq.current) {
        set((prev) =>
          JSON.stringify(prev) === JSON.stringify(data) ? prev : data,
        );
        fail("");
      }
    } catch (e) {
      if (n !== seq.current) return;
      if (
        room &&
        e instanceof RequestError &&
        (e.status === 401 || e.status === 404) &&
        path === url("/chats")
      ) {
        location.replace("/");
        return;
      }
      fail(e instanceof RequestError ? e.message : "Reconnecting…");
    }
  }
  useEffect(() => {
    refresh();
    const t = interval ? setInterval(refresh, interval) : undefined;
    return () => {
      seq.current++;
      clearInterval(t);
    };
  }, [path, interval]);
  return { value, error, refresh };
}
export function useAction() {
  const [error, setError] = useState(""),
    [busy, setBusy] = useState(false);
  async function run(fn: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await fn();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Try again.");
    } finally {
      setBusy(false);
    }
  }
  return { error, busy, run };
}
export function Brand() {
  return (
    <div className="brand">
      <svg width="32" height="32" viewBox="0 0 32 32" aria-hidden>
        <circle
          cx="16"
          cy="16"
          r="10"
          fill="none"
          stroke="currentColor"
          strokeWidth="3"
        />
        {[0, 120, 240].map((a) => (
          <circle
            key={a}
            cx="16"
            cy="6"
            r="5"
            transform={"rotate(" + a + " 16 16)"}
            fill="currentColor"
            stroke="var(--paper)"
            strokeWidth="1.7"
          />
        ))}
      </svg>
      Roundtable
    </div>
  );
}
export function Avatar({ name }: { name: string }) {
  const initials: Record<string, string> = {
    Claude: "Cl",
    ChatGPT: "G",
    Gemini: "Ge",
    Codex: "Cx",
  };
  return (
    <span aria-hidden className={"avatar a-" + name.replace(/[^a-zA-Z]/g, "")}>
      {Object.hasOwn(initials, name)
        ? initials[name]
        : name.slice(0, 1).toUpperCase()}
    </span>
  );
}
export function CopyButton({
  text,
  label = "Copy",
  onCopy,
}: {
  text: string;
  label?: string;
  onCopy?: () => void;
}) {
  const [done, set] = useState(false);
  return (
    <Button
      label={done ? "Copied" : label}
      icon={done ? <Check size={15} /> : <Copy size={15} />}
      variant="secondary"
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(text);
          set(true);
          setTimeout(() => set(false), 2200);
          onCopy?.();
        } catch {
          window.prompt("Copy this text", text);
        }
      }}
    />
  );
}
export function Modal({
  title,
  close,
  children,
}: {
  title: string;
  close: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current!;
    el.showModal();
    return () => el.close();
  }, []);
  return (
    <dialog ref={ref} aria-label={title} onCancel={close}>
      <div className="line">
        <h2>{title}</h2>
        <Button
          label="Close"
          isIconOnly
          variant="ghost"
          icon={<X size={18} />}
          onClick={close}
        />
      </div>
      {children}
    </dialog>
  );
}
export function Notice({ text }: { text?: string }) {
  return text ? (
    <p role="alert" className="notice">
      {text}
    </p>
  ) : null;
}
export async function logout(member?: Member) {
  await fetch(room || member ? "/members/logout" : "/logout", {
    method: "POST",
  }).then((r) => {
    if (r.ok || r.status === 401)
      location.replace(member && !member.personal ? "/members" : "/");
    else throw new RequestError(r.status);
  });
}
