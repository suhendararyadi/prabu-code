// Shows the real app in a simulated browser window and runs one flow on it.
import { Window } from "happy-dom";

const base = process.env.TEST_URL!;
const token = process.env.TEST_TOKEN!;
const win = new Window({ url: `${base}/#cap=x`, width: 1280, height: 900 }) as any;
const NativeSocket = globalThis.WebSocket;
const nativeFetch = globalThis.fetch;
const g = globalThis as any;

for (const name of [
  "document", "navigator", "location", "history", "localStorage", "sessionStorage", "HTMLElement", "Element", "Node", "Event",
  "MouseEvent", "KeyboardEvent", "CustomEvent", "MutationObserver", "getComputedStyle", "DOMParser", "HTMLInputElement",
  "HTMLTextAreaElement", "HTMLIFrameElement", "SVGElement",
]) {
  Object.defineProperty(g, name, { value: win[name], configurable: true, writable: true });
}
Object.defineProperty(g, "window", { value: win, configurable: true, writable: true });
g.requestAnimationFrame = win.requestAnimationFrame = (f: () => void) => setTimeout(f, 0);
g.cancelAnimationFrame = win.cancelAnimationFrame = clearTimeout;
class NoObserver { observe() {} unobserve() {} disconnect() {} }
g.ResizeObserver = win.ResizeObserver = g.IntersectionObserver = win.IntersectionObserver = NoObserver;
g.matchMedia = win.matchMedia = (query: string) => ({
  matches: /min-width/.test(query), addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {},
});
win.Element.prototype.scrollIntoView = win.Element.prototype.scrollTo = () => {};
g.fetch = win.fetch = (path: string, init: RequestInit = {}) => {
  const headers = new Headers(init.headers);
  headers.set("Authorization", `Bearer ${token}`);
  return nativeFetch(path.startsWith("/") ? base + path : path, { ...init, credentials: undefined, headers });
};
export const sockets: WebSocket[] = [];
g.WebSocket = win.WebSocket = class extends NativeSocket {
  constructor(url: string) {
    super(`${url}${url.includes("?") ? "&" : "?"}token=${token}`);
    sockets.push(this);
  }
};

const errors: string[] = [];
win.addEventListener("error", (e: ErrorEvent) => errors.push(String(e.message)));

const { check, failures, api, until, text } = await import("./helpers");
await api("/api/projects", "POST", { name: "Test project", root_path: process.env.TEST_PROJECT, init_git: true });
document.body.innerHTML = '<div id="root"></div>';
const { createRoot } = await import("react-dom/client");
const { App } = await import("../src/App");
createRoot(document.getElementById("root")!).render(<App />);
check("the app shows the project", !!(await until(() => text().includes("Test project"))), text().slice(0, 300));

try {
  await (await import(`./flows/${process.argv[2]}.ts`)).default({ sockets });
} catch (error) {
  check("the flow runs to its end", false, String((error as Error).stack));
}
check("no script errors", errors.length === 0, errors.slice(0, 3).join("\n"));
process.exit(failures() ? 1 : 0);
