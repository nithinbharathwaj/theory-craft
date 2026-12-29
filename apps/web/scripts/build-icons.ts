import { mkdirSync, readFileSync, writeFileSync } from "node:fs";

import { ICONS, renderIcon } from "./icons.ts";

const sourceDir = new URL("../icons/", import.meta.url);
const outDir = new URL("../public/icons/", import.meta.url);

mkdirSync(outDir, { recursive: true });
for (const { name, size, source } of ICONS) {
  writeFileSync(
    new URL(name, outDir),
    renderIcon(readFileSync(new URL(source, sourceDir), "utf8"), size),
  );
}
