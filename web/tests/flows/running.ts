import { api, button, check, click, newSession, openSession, say, text, until } from "../helpers";

export default async function () {
  const port = process.env.TEST_SERVER_PORT!;
  const program = `http.server ${port}`;
  const session = await newSession("Running session");
  const status = async () => (await api(`/api/sessions/${session.id}`)).status;
  const row = (...words: string[]) =>
    [...document.querySelectorAll(".running-row")].find((r) => words.every((word) => r.textContent!.includes(word)));
  const server = () => row(program);
  const agent = () => row("Claude Code", "Running session");

  await say(session, "start-server");
  const found = await until(async () => (await api("/api/preview/servers")).some((s: any) => String(s.port) === port));
  check("Preview finds the server", !!found, JSON.stringify(await api("/api/preview/servers")));
  await until(async () => (await status()) !== "working");
  await say(session, "take-long");
  await openSession("Running session");
  const settings = await until(() => document.querySelector<HTMLElement>('[aria-label="Settings"],[title="Settings"]') || button(/^Settings/));
  settings?.click();
  await click("Running");
  await until(server);
  const shown = server()?.textContent ?? "";
  check("the server is listed with its chat", new RegExp(`localhost:${port} · \\d+ MB · \\d+ s`).test(shown) && /From “Running session”/.test(shown), text().slice(-900));
  await until(agent);
  check("the agent is listed as working", /Working/.test(agent()?.textContent ?? ""), text().slice(-900));

  await click(/^Stop/, server);
  check("Stop asks first", !!(await until(() => button("Stop now", server()))) && !!button("Keep", server()));
  await click("Keep", server);
  await click("Stop", server);
  await click("Stop now", server);
  check("a stopped server leaves the list", !!(await until(() => !server())));
  check("its port is closed", await fetch(`http://127.0.0.1:${port}/`).then(() => false, () => true));
  await click("Stop", agent);
  await click("Stop now", agent);
  check("a stopped agent leaves the list", !!(await until(() => !agent())), text().slice(-600));
  check("its chat is ready again", !!(await until(async () => (await status()) === "idle")), await status());
  check("no error is shown", !document.querySelector(".error-banner"), document.querySelector(".error-banner")?.textContent);
}
