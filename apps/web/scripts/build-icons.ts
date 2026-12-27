import { chromium } from "@playwright/test";
import { mkdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const font = readFileSync(new URL("../public/fonts/cinzel/Cinzel-wght.ttf", import.meta.url));
const outDir = new URL("../public/icons/", import.meta.url);

const ICONS = [
  { name: "favicon-32.png", size: 32, bleed: false },
  { name: "apple-touch-icon.png", size: 180, bleed: true },
  { name: "icon-192.png", size: 192, bleed: false },
  { name: "icon-512.png", size: 512, bleed: false },
  { name: "maskable-512.png", size: 512, bleed: true },
] as const;

function page(size: number, bleed: boolean): string {
  const radius = bleed ? 0 : size * 0.3;
  const text = size * (bleed ? 0.34 : 0.43);
  return `<!doctype html><style>
@font-face { font-family: Cinzel; src: url("data:font/ttf;base64,${font.toString("base64")}"); font-weight: 400 900; }
body { margin: 0; background: transparent; }
#icon { display: grid; place-items: center; width: ${String(size)}px; height: ${String(size)}px;
  border-radius: ${String(radius)}px; background: linear-gradient(135deg, #ebb353 0%, #ef7f2b 100%);
  color: #1a1209; font: 700 ${String(text)}px/1 Cinzel; }
</style><div id="icon">tc</div>`;
}

mkdirSync(outDir, { recursive: true });
const browser = await chromium.launch();
try {
  const tab = await browser.newPage({ deviceScaleFactor: 1 });
  for (const { name, size, bleed } of ICONS) {
    await tab.setContent(page(size, bleed));
    await tab.evaluate("document.fonts.ready.then(() => undefined)");
    await tab
      .locator("#icon")
      .screenshot({ path: fileURLToPath(new URL(name, outDir)), omitBackground: true });
  }
} finally {
  await browser.close();
}
