// Text must be readable on every surface of both themes: 4.5:1 (WCAG AA).
// Sizes of text and corners come from the scales at the top of styles.css.
import { readFileSync } from "fs";
import { join } from "path";
import { check, failures } from "./helpers";

const css = readFileSync(join(import.meta.dir, "../src/styles.css"), "utf8");
const surfaces = ["bg-canvas", "bg-shell", "bg-panel", "bg-card", "bg-elevated", "bg-hover"];
const texts = ["text-primary", "text-secondary", "text-muted"];

function luminance(hex: string) {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

for (const [theme, selector] of [["dark", ":root"], ["light", '[data-theme="light"]']]) {
  const start = css.indexOf(`${selector} {`);
  const block = css.slice(start, css.indexOf("}", start));
  const color = (name: string) => {
    const hex = block.match(new RegExp(`--${name}: (#[0-9a-f]{6});`))?.[1];
    if (!hex) throw new Error(`no colour --${name} in the ${theme} theme`);
    return hex;
  };
  for (const name of texts) {
    for (const surface of surfaces) {
      const [light, dark] = [luminance(color(name)), luminance(color(surface))].sort((a, b) => b - a);
      const ratio = (light + 0.05) / (dark + 0.05);
      check(`${theme}: ${name} on ${surface} is ${ratio.toFixed(2)}`, ratio >= 4.5, "needs 4.5");
    }
  }
}
const rules = css.slice(css.indexOf('[data-theme="light"]'));
const raw = [...rules.matchAll(/(?:font-size|radius): [^;]*?([\d.]+)px[^;]*/g)].filter((m) => !["0", "2"].includes(m[1]));
check("text and corners use the scales", raw.length === 0, raw.map((m) => m[0]).join(", "));
process.exit(failures() ? 1 : 0);
