import { existsSync } from "fs";
import { api, button, check, click, newSession, openSession, say, text, until } from "../helpers";

export default async function () {
  const labelled = (label: string) => document.querySelector<HTMLButtonElement>(`[aria-label="${label}"]`);
  const press = async (label: string) => (await until(() => labelled(label)))!.click();
  const back = () => (window as any).__prabuHandleBack() as boolean;
  const heading = () => document.querySelector(".session-heading")?.textContent;
  const row = (label: string) => until(() => button(new RegExp(`^${label}`)));
  const type = (input: Element, value: string) => {
    Object.getOwnPropertyDescriptor((window as any).HTMLInputElement.prototype, "value")!.set!.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  };

  const first = await newSession("First chat");
  await newSession("Second chat");
  await openSession("First chat");
  check("the header names the chat", !!(await until(() => heading() === "First chat")), heading());

  await press("Session actions");
  check("the menu opens", !!(await row("Rename chat")) && !!(await row("Handoff to another agent")));
  check("Back closes the menu", back() && !!(await until(() => !button(/^Rename chat/))));
  await press("Session actions");
  (await row("Rename chat"))!.click();
  const input = (await until(() => document.querySelector(".rename-input")))! as HTMLInputElement;
  check("renaming starts with the current name", input.value === "First chat", input.value);
  type(input, "Renamed chat");
  await press("Save title");
  check("the new name is shown", !!(await until(() => heading() === "Renamed chat")), heading());
  check("the new name is saved", (await api(`/api/sessions/${first.id}`)).title === "Renamed chat");
  await press("Session actions");
  (await row("Rename chat"))!.click();
  await until(() => document.querySelector(".rename-input"));
  await openSession("Second chat");
  check("another chat ends renaming", !document.querySelector(".rename-input") && heading() === "Second chat", heading());

  // The answer arrives live, and an unopened chat does not take over the page.
  await say(first, "hello");
  await until(async () => (await api(`/api/sessions/${first.id}`)).status !== "working");
  check("the open chat stays open", heading() === "Second chat", heading());

  await press("Open live preview");
  check("the preview opens", !!(await until(() => labelled("Back to chat"))));
  check("Back returns to the chat", back() && !!(await until(() => labelled("Open live preview"))));
  await press("Toggle split view");
  check("split view shows both", !!(await until(() => document.querySelector(".center-panes.is-split .split-right-bar"))));
  await press("Close split view");
  check("split view closes", !!(await until(() => !document.querySelector(".is-split"))));

  window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true }));
  check("Ctrl+K opens search", !!(await until(() => labelled("Command palette"))));
  check("Back closes search", back() && !!(await until(() => !labelled("Command palette"))));

  await press("Session actions");
  (await row("Handoff to another agent"))!.click();
  check("handoff opens", !!(await until(() => /Second chat/.test(document.querySelector(".modal")?.textContent ?? ""))), text().slice(-300));
  check("Back closes handoff", back() && !!(await until(() => !document.querySelector(".modal"))));

  const theme = document.documentElement.dataset.theme;
  await press(theme === "dark" ? "Switch to light mode" : "Switch to dark mode");
  check("the theme changes", !!(await until(() => document.documentElement.dataset.theme !== theme)));

  document.querySelector<HTMLElement>(".pane-sidebar .text-btn")!.click();
  const fields = await until(() => {
    const inputs = [...document.querySelectorAll<HTMLInputElement>(".modal .field input")];
    return inputs.length === 2 && inputs;
  });
  check("the project dialog opens", !!fields, text().slice(0, 500));
  if (fields) {
    type(fields[0], "My New App");
    check("the folder follows the name", !!(await until(() => /\/my-new-app$/.test(fields[1].value))), fields[1].value);
    const folder = `${process.env.TEST_HOME}/made`;
    type(fields[1], folder);
    await click("Open", () => document.querySelector(".modal"));
    await until(() => /Opened project "My New App"/.test(text()));
    check("the project is made and opened", existsSync(`${folder}/.git`) && !document.querySelector(".modal"), text().slice(-200));
  }
  check("Back at last leaves the app", back() === false);
}
