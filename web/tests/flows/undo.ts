import { existsSync, mkdirSync, readFileSync, writeFileSync } from "fs";
import { api, button, check, click, newSession, openSession, say, text, until } from "../helpers";

export default async function () {
  const project = process.env.TEST_PROJECT!;
  const read = (file: string) => (existsSync(`${project}/${file}`) ? readFileSync(`${project}/${file}`, "utf8") : null);
  const prompt = () => readFileSync(`${process.env.TEST_HOME}/prompt`, "utf8");
  const cards = () => [...document.querySelectorAll<HTMLElement>(".changes-card")];
  const card = (i: number) => cards()[i];
  const question = (i: number) => card(i)?.querySelector(".changes-confirm");
  mkdirSync(`${project}/src`, { recursive: true });
  writeFileSync(`${project}/src/a.txt`, "one\nthree\n");
  writeFileSync(`${project}/README.md`, "hello\n");

  const session = await newSession("Undo session");
  await openSession("Undo session");
  await say(session, "change-first");
  check("a turn with changes gets a card", !!(await until(() => cards().length === 1)), text().slice(-300));
  check("the card counts files and lines", /2 files changed\+2−1/.test(card(0).textContent!), card(0).textContent);
  card(0).querySelector<HTMLElement>(".changes-toggle")!.click();
  await until(() => card(0).querySelectorAll(".changes-file").length === 2);
  card(0).querySelector<HTMLElement>(".changes-file")!.click();
  await until(() => card(0).querySelector(".changes-diff .add"));
  check("the diff of a file opens", /-one[\s\S]*\+two/.test(card(0).querySelector(".changes-diff")?.textContent ?? ""), card(0).textContent);
  check("the diff has no Git header", !/diff --git/.test(card(0).textContent!));

  await say(session, "change-second");
  await until(() => cards().length === 2);
  check("only the latest turn says Undo", !!button("Go back", card(0)) && !!button("Undo", card(1)));

  await click("Undo", () => card(1));
  await until(() => question(1));
  const asked = question(1)?.textContent ?? "";
  check("it says what will happen", /README\.md comes back/.test(asked) && /src\/a\.txt changes back/.test(asked), asked);
  await click("Cancel", () => card(1));
  check("Cancel changes nothing", !!(await until(() => !question(1))) && read("README.md") === null);
  await click("Undo", () => card(1));
  await click("Put 2 files back", () => card(1));
  await until(() => cards().length === 3);
  check("the files are back", read("README.md") === "hello\n" && read("src/a.txt") === "two\nthree\n", read("src/a.txt"));
  check("putting back has a card too", /2 files put back/.test(card(2).textContent!) && !!button("Undo", card(2)), card(2).textContent);
  check("the undone turn is marked", /Undone/.test(card(1).textContent!) && !button("Undo", card(1)), card(1).textContent);

  await click("Go back", () => card(0));
  await until(() => question(0));
  check("going further back says so", /src\/b\.txt is deleted/.test(question(0)?.textContent ?? ""), question(0)?.textContent);
  await click("Put 2 files back", () => card(0));
  await until(() => cards().length === 4);
  check("everything is as before the chat", read("src/a.txt") === "one\nthree\n" && read("src/b.txt") === null, read("src/a.txt"));
  await click("Undo", () => card(3));
  await click("Put 2 files back", () => card(3));
  await until(() => cards().length === 5);
  check("going back can be undone", read("src/a.txt") === "two\nthree\n" && read("src/b.txt") === "new\n");

  await say(session, "take-long");
  await until(() => /take-long/.test(prompt()));
  check("no Undo while the agent works", !!(await until(() => button("Undo", card(4))?.disabled)));
  await api(`/api/sessions/${session.id}/cancel`, "POST");
  check("Undo is back afterwards", !!(await until(() => button("Undo", card(4))?.disabled === false)));
  check("the agent is told", /earlier version: README\.md, src\/a\.txt, src\/b\.txt/.test(prompt()), prompt());
  const events = JSON.stringify(await api(`/api/sessions/${session.id}/events`));
  check("the chat does not show that note", !/Note from Prabu/.test(events) && !/Note from Prabu/.test(text()));
}
