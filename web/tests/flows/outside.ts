import { execFileSync } from "child_process";
import { mkdirSync, readFileSync, writeFileSync } from "fs";
import { api, button, check, click, newSession, openSession, say, text, until } from "../helpers";

export default async function () {
  const project = process.env.TEST_PROJECT!;
  const home = process.env.TEST_HOME!;
  execFileSync("git", ["init", "-q", `${home}/other`]);
  writeFileSync(`${home}/other/README.md`, "1\n");
  writeFileSync(`${home}/other/old.txt`, "1\n");
  mkdirSync(`${project}/src`, { recursive: true });
  for (let i = 0; i < 60; i++) writeFileSync(`${project}/src/f${i}.txt`, `content ${i}\n`);

  const session = await newSession("Outside session");
  await openSession("Outside session");
  await say(session, "work-outside");
  const card = () => [...document.querySelectorAll<HTMLElement>(".changes-card")].find((c) => /outside this project/.test(c.textContent!));
  await until(card);
  const summary = card()?.textContent ?? "";
  check("work outside the project gets a card", /3 files changed outside this project\. Undo does not cover them\./.test(summary), text().slice(-400));
  check("it names both folders, not the files", card()!.querySelectorAll(".changes-folder").length === 2 && !/new\.ts/.test(summary), summary);
  card()!.querySelector<HTMLElement>(".changes-toggle")!.click();
  await until(() => /src\/new\.ts/.test(card()!.textContent!));
  const opened = card()!.textContent!;
  check("the files open", /README\.md/.test(opened) && /notes\.txt/.test(opened) && !/old\.txt/.test(opened), opened);
  check("only the repository can be opened", card()!.querySelectorAll(".btn-sm").length === 1);
  check("Undo covers the file in the project", [...document.querySelectorAll(".changes-card")].some((c) => /1 file changed/.test(c.textContent!)));

  const other = await newSession("Second session");
  await say(other, "look", { context_from: session.id });
  const sent = await until(() => {
    const prompt = readFileSync(`${home}/prompt`, "utf8");
    return /Another Session/.test(prompt) && prompt;
  });
  const files = (sent || "").split("## Touched Files\n")[1]?.split("\n\n")[0] ?? "";
  check(
    "a session that gets the context learns every file",
    files.split("\n").length === 4 && /src\/c\.txt/.test(files) && /other\/src\/new\.ts/.test(files) && /home\/notes\.txt/.test(files),
    sent,
  );

  await click(/^Changes/);
  const row = await until(() => [...document.querySelectorAll<HTMLElement>(".changed-file-name")].find((b) => b.textContent!.trim() === "src/f7.txt"));
  check("Changes lists new files", !!row && /All of these files are new/.test(text()), text().slice(0, 600));
  row?.click();
  check("a new file shows its content", !!(await until(() => /\+content 7/.test(text()))));

  await click("Open as project", card);
  await until(() => /Opened project "other"/.test(text()));
  const projects = await api("/api/projects");
  check("the repository opens as a project", projects.length === 2 && projects.some((p: any) => p.name === "other"), JSON.stringify(projects));
  const again = await api("/api/projects", "POST", { name: "x", root_path: `${home}/../home/other`, init_git: false });
  check("the same folder is not added twice", (await api("/api/projects")).length === 2 && again.project.name === "other", JSON.stringify(again));
}
