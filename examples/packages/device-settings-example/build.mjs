// SPDX-License-Identifier: MIT
// Builds the example's program and puts them in bin/, so this folder is a
// package Studio can install (Tools → Extensions → Browse… → package.toml).
//
//   node examples/packages/device-settings-example/build.mjs [--debug]
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repository = resolve(here, "../../..");
const debug = process.argv.includes("--debug");
const build = spawnSync(
  "cargo",
  ["build", "--locked", "-p", "example-relay", ...(debug ? [] : ["--release"])],
  { cwd: repository, stdio: "inherit", shell: false },
);
if (build.status !== 0) process.exit(build.status ?? 1);
const suffix = process.platform === "win32" ? ".exe" : "";
const built = join(repository, "target", debug ? "debug" : "release");
mkdirSync(join(here, "bin"), { recursive: true });
for (const name of ["example-relay"]) {
  copyFileSync(join(built, name + suffix), join(here, "bin", name + suffix));
  console.log(`bin/${name}${suffix}`);
}
