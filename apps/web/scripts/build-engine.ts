import { execFileSync } from "node:child_process";
import { cpSync, rmSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { DATA_ROOT, engineDataDir } from "./engineData.ts";

const repo = fileURLToPath(new URL("../../../", import.meta.url));
const pkgDir = fileURLToPath(new URL("../src/engine/wasm/pkg/", import.meta.url));
const publicData = new URL("../public/data/", import.meta.url);

function run(command: string, args: readonly string[]): void {
  execFileSync(command, args, { cwd: repo, stdio: "inherit" });
}

run("cargo", [
  "build",
  "--locked",
  "--release",
  "--target",
  "wasm32-unknown-unknown",
  "-p",
  "tc-wasm",
]);
const targetDir = resolve(repo, process.env.CARGO_TARGET_DIR ?? "target");
const module = resolve(targetDir, "wasm32-unknown-unknown/release/tc_wasm.wasm");
rmSync(pkgDir, { recursive: true, force: true });
run("wasm-bindgen", ["--target", "web", "--out-dir", pkgDir, module]);

const dir = engineDataDir();
rmSync(publicData, { recursive: true, force: true });
cpSync(new URL(`${dir}/`, DATA_ROOT), new URL(`${dir}/`, publicData), { recursive: true });
