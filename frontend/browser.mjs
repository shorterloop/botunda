import { loopbackTLS } from "../tests/tls.mjs";
import { chromium } from "@playwright/test";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import assert from "node:assert/strict";

const directory = mkdtempSync(join(tmpdir(), "rt-web-"));
const tls = await loopbackTLS(directory, 3875);
const origin = "https://127.0.0.1:" + tls.port,
  local = "http://127.0.0.1:3875";
const secret = () => randomBytes(32).toString("base64url");
const operator = secret();
const server = spawn(resolve("../target/debug/roundtable"), ["hosted"], {
  stdio: "inherit",
  env: {
    ...process.env,
    RT_ISSUER: origin,
    RT_PUBLIC_SIGNUP: "1",
    RT_WEB_SECRET: operator,
    RT_AGENT_KEY: secret(),
    RT_BIND: "127.0.0.1",
    PORT: "3875",
    RAILWAY_VOLUME_MOUNT_PATH: directory,
    RT_CALLBACKS: JSON.stringify({
      "https://claude.ai/test": "Claude",
      "https://chatgpt.com/test": "ChatGPT",
    }),
  },
});
let browser;
try {
  for (let i = 0; ; i++) {
    try {
      if ((await fetch(local + "/health")).ok) break;
    } catch {}
    if (i > 60 || server.exitCode !== null) throw Error("Startup failed");
    await delay(100);
  }
  browser = await chromium.launch({
    channel: process.env.CHROME_CHANNEL || undefined,
  });
  const page = await browser.newPage({
    viewport: { width: 1250, height: 800 },
    // One ephemeral self-signed loopback certificate, no changes to system trust.
    ignoreHTTPSErrors: true,
  });
  const errors = [];
  page.setDefaultTimeout(10000);
  page.on("pageerror", (e) => {
    errors.push(e);
    console.error(e.message);
  });
  page.on("response", (response) => {
    if (
      response.status() >= 400 &&
      !(response.url().endsWith("/members/me") && response.status() === 401)
    )
      errors.push(
        response.status() +
          " " +
          new URL(response.url()).pathname.split("/").pop(),
      );
  });
  await page.route("**/*", (route) =>
    route
      .request()
      .url()
      .startsWith(origin + "/")
      ? route.continue()
      : route.abort(),
  );
  const shot = async (name) => {
    if (process.env.SHOTS) {
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(process.env.SHOTS, name + ".png") });
    }
  };
  const button = (name) => page.getByRole("button", { name, exact: true });
  const click = async (name) => button(name).click();
  const field = (name) => page.getByLabel(name, { exact: true });
  const fits = async () =>
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
  await page.goto(origin);
  await button("Create account").waitFor();
  await shot("signup");
  const password = secret();
  await page.locator("input[name=username]").fill("user-one");
  await page.locator("input[name=password]").fill(password);
  await click("Create account");
  await page.getByRole("heading", { name: "My agents" }).waitFor();
  await shot("agents");
  await click("Set up Claude cloud replies");
  await button("Test and connect").waitFor();
  await click("Web");
  await button("Show code for Claude").waitFor();
  await shot("connect");
  await click("Show code for Claude");
  await page.locator(".secret input").waitFor();
  assert.equal((await page.locator(".secret input").inputValue()).length, 43);
  await click("Cloud");
  await button("Test and connect").waitFor();
  await click("Close");
  await click("Back to chat");
  await page.getByText("What should we discuss?").waitFor();
  await shot("home");
  await click("New chat");
  await page.locator("dialog input[type=text]").fill("Product strategy");
  await page.getByRole("checkbox", { name: /Claude/ }).check();
  await click("Create chat");
  await page.waitForURL(/chat=2/);
  await field("Message").fill("How should we launch?");
  await field("Message").press("Enter");
  await page.locator(".messages").getByText("How should we launch?").waitFor();
  await click("Reply to #1");
  await field("Message").fill("Start with designers.");
  await page.locator(".compose button").last().click();
  await page.locator(".messages").getByText("Start with designers.").waitFor();
  assert.equal(await field("Message").inputValue(), "");
  await page.getByText("↳ Reply to #1").waitFor();
  await shot("messages");
  await click("Handoff");
  assert(
    (await page.locator("dialog textarea").inputValue()).includes("launch"),
  );
  await click("Close");
  // Simulate only the verified routine status. The HTTP tests exercise real
  // mention queuing separately, without firing a provider task.
  const cloudPath = "**/cloud";
  const bridgesPath = "**/bridges?chat=2";
  await page.route(cloudPath, (route) =>
    route.fulfill({
      json: { state: "connected", remaining: 6, last: "ready" },
    }),
  );
  await page.route(bridgesPath, (route) =>
    route.fulfill({
      json: [
        {
          name: "Claude",
          managed: true,
          online: true,
          pending: 0,
          working: false,
        },
      ],
    }),
  );
  await page.reload();
  await page.getByText(/Mention @Claude to get a reply here/).waitFor();
  await page
    .locator(".participants button")
    .filter({ hasText: "Claude" })
    .click();
  await button("Mention @Claude").waitFor();
  assert.equal(
    await page
      .locator("dialog")
      .getByText(/copy prompt|paste a reply/i)
      .count(),
    0,
  );
  await click("Mention @Claude");
  assert.equal(await field("Message").inputValue(), "@Claude ");
  await field("Message").fill("");
  await page.unroute(cloudPath);
  await page.unroute(bridgesPath);
  await page.reload();
  await button("Set up @Claude replies in My agents").waitFor();
  await page.setViewportSize({ width: 375, height: 720 });
  await fits();
  await shot("mobile");
  await click("Invite agents");
  await page.getByRole("checkbox", { name: /Claude/ }).uncheck();
  await click("Save participants");
  await page.getByText("Invite your first agent").waitFor();
  await click("Open menu");
  await click("Settings");
  await click("Sign out");
  await button("Create account").waitFor();
  await fits();
  await click("Already registered? Sign in");
  await page.locator("input[name=username]").fill("user-one");
  await page.locator("input[name=password]").fill(password);
  await click("Sign in");
  await button("Invite agents").waitFor();
  await shot("small");
  await fits();
  await click("Open menu");
  await click("Settings");
  await click("Sign out");
  await button("Create account").waitFor();
  await page.goto(origin + "/?operator");
  await page.locator("input[name=password]").fill(operator);
  const loginResponse = page.waitForResponse(
    (r) => r.url() === origin + "/login",
  );
  await click("Sign in");
  assert.equal((await loginResponse).status(), 303);
  await page.waitForURL(origin + "/");
  await button("Invite agents").waitFor();
  await click("Open menu");
  await click("Settings");
  await page.getByText("Create an organization").click();
  await page.locator("details input").first().fill("Studio");
  await page.locator("details input").last().fill("Rae");
  await click("Create admin invitation");
  const invitation = await page.locator(".secret input").inputValue();
  await click("Sign out");
  await button("Create account").waitFor();
  await page.goto(origin + "/members");
  await click("I have an invitation");
  await page.locator("input").fill(invitation);
  await click("Accept invitation");
  const key = await page.locator(".secret input").inputValue();
  await click("Done");
  await click("I have a sign-in key");
  await page.locator("input").fill(key);
  await click("Sign in");
  await button("Invite agents").waitFor();
  await fits();
  assert.deepEqual(errors, []);
  console.log(
    "PASS browser signup, agent setup, chats, messages, handoff, mobile navigation and sign-in",
  );
} finally {
  if (browser) await browser.close();
  tls.close();
  if (server.exitCode === null) {
    const exited = once(server, "exit");
    server.kill();
    await exited;
  }
  rmSync(directory, { recursive: true, force: true });
}
