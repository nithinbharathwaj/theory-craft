import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const here = new URL(".", import.meta.url);
const lock = readFileSync(new URL("../../../../../../harness/pob.lock.toml", here), "utf8");

function pinned(name: string): string {
  const value = new RegExp(`^${name} = "([^"]+)"$`, "m").exec(lock)?.[1];
  if (value === undefined) throw new Error(`harness/pob.lock.toml has no ${name}`);
  return value;
}

const { values } = parseArgs({ options: { pob: { type: "string" } } });
if (values.pob === undefined) throw new Error("--pob <PathOfBuilding-PoE2 checkout> is required");
const commit = pinned("commit");
const source = execFileSync("git", [
  "-C",
  values.pob,
  "show",
  `${commit}:src/Modules/BuildDisplayStats.lua`,
]);
const dir = mkdtempSync(join(tmpdir(), "tc-display-stats-"));
try {
  writeFileSync(join(dir, "BuildDisplayStats.lua"), source);
  copyFileSync(fileURLToPath(new URL("dumpDisplayStats.lua", here)), join(dir, "dump.lua"));
  const rows: unknown = JSON.parse(
    execFileSync(
      "docker",
      [
        "run",
        "--rm",
        "--network",
        "none",
        "--read-only",
        "--mount",
        `type=bind,source=${dir},target=/in,readonly`,
        pinned("image"),
        "luajit",
        "/in/dump.lua",
        "/in/BuildDisplayStats.lua",
      ],
      { encoding: "utf8" },
    ),
  );
  const fixture = `${JSON.stringify({ pob: commit, rows }, null, 2)}\n`;
  writeFileSync(new URL("displayStats.pob.json", here), fixture);
} finally {
  rmSync(dir, { recursive: true });
}
