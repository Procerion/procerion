#!/usr/bin/env node
// Puts a release of Procerion together from what the build left in the tree:
//
//   node scripts/release-assemble.mjs --out dist
//
// gives in --out
//   procerion-<studio version>-windows-x86_64.zip  Logic Studio as a portable folder: procerion.exe,
//       procerion-visu.exe, procerion-hmi-gateway.exe, procerion-mcp.exe, the packages of the
//       Procerion Runtime (adapter, toolchain scripts, the runtime for Simulate in
//       bin/runtime/windows-x86_64 and the PFC200 runtime package in bin/runtime/linux-arm) and of
//       the OpenPLC adapter, the templates, the libraries, the themes and the scripts Studio runs.
//       Without the installer's marker Studio keeps its settings in .studio beside itself.
//   procerion-<studio version>-linux-x86_64.tar.gz, procerion-<studio version>-macos-aarch64.tar.gz  the
//       same for Linux and macOS (put together on that system, see below).
//   procerion-runtime-<runtime version>-linux-arm.zip  the runtime package for the WAGO PFC200
//       (runtime, gateways, adapter, OPC UA server, bus drivers, runtime.toml).
//   procerion-runtime_<runtime version>_armhf.ipk  the same for the first installation on a PFC200
//       (WBM → Software Uploads), see scripts/release-pfc200-ipk.mjs.
//   SHA256SUMS  as sha256sum writes it.
// The runtime package is not signed here: scripts/sign-release.ps1 signs it (and SHA256SUMS) on
// the computer that has the key, never in CI.
//
// On Linux and macOS only that system’s folder is written (with SHA256SUMS over what is in --out): the PFC200
// package in it comes from a Windows build (release.yml), which also writes the PFC200 files.
//
// Before: cargo build --release of the root workspace (procerion-runtime, procerion-mcp) and of
// crates/studio, scripts/build-procerion-adapter.ps1 -Release, scripts/build-openplc.ps1 -Release
// and scripts/build-pfc200-runtime.ps1 -Package. Zips with tar (bsdtar on Windows); the Linux
// archive is written by scripts/release-tar.mjs.
//
// Uses only Node and tar.
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { tarGzFolder } from "./release-tar.mjs";

const args = process.argv.slice(2);
const option = (name) => (args.indexOf(name) >= 0 ? args[args.indexOf(name) + 1] : undefined);
const root = resolve(fileURLToPath(new URL("..", import.meta.url)));
const out = resolve(option("--out") ?? "dist");

function fail(message) {
    console.error(`release-assemble: ${message}`);
    process.exit(1);
}
const version = (manifest) =>
    readFileSync(join(root, manifest), "utf8").match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? fail(`no version in ${manifest}`);
const need = (path) => (existsSync(path) ? path : fail(`${path} is missing; build it first`));

const studio = version("crates/studio/Cargo.toml");
const runtime = version("crates/procerion-runtime/Cargo.toml");
const windows = process.platform === "win32";
// This PC as Studio and the runtime packages name it (std::env::consts OS-ARCH).
const host = {
    "win32-x64": "windows-x86_64",
    "linux-x64": "linux-x86_64",
    "darwin-arm64": "macos-aarch64",
    "darwin-x64": "macos-x86_64",
}[`${process.platform}-${process.arch}`] ?? fail(`no release for ${process.platform} on ${process.arch}`);
const exe = windows ? ".exe" : "";

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const name = `procerion-${studio}-${host}`;
const tree = join(out, name);
mkdirSync(tree);

// The programs.
const studioRelease = join(root, "crates", "studio", "target", "release");
const rootRelease = join(root, "target", "release");
cpSync(need(join(studioRelease, `plc-studio${exe}`)), join(tree, `procerion${exe}`));
for (const program of ["procerion-cli", "procerion-visu", "procerion-hmi-gateway"]) {
    cpSync(need(join(studioRelease, `${program}${exe}`)), join(tree, `${program}${exe}`));
}
cpSync(need(join(rootRelease, `procerion-mcp${exe}`)), join(tree, `procerion-mcp${exe}`));

// The packages: the runtime's with the runtime for Simulate beside the PFC200 package.
const runtimePackage = join(root, "packages", "org.procerion.runtime");
need(join(runtimePackage, "bin", "runtime", "linux-arm", "runtime.toml"));
const simulate = join(runtimePackage, "bin", "runtime", host);
mkdirSync(simulate, { recursive: true });
cpSync(need(join(rootRelease, `procerion-runtime${exe}`)), join(simulate, `procerion-runtime${exe}`));
for (const pkg of ["org.procerion.runtime", "org.procerion.openplc"]) {
    need(join(root, "packages", pkg, "bin"));
    cpSync(join(root, "packages", pkg), join(tree, "packages", pkg), { recursive: true });
}

// What Studio reads from its folder.
// Git and the repository's own folders (.github with its CI) are not part of the libraries.
const skipGit = (path) => ![".git", ".github", ".gitignore", ".gitattributes"].includes(basename(path));
for (const folder of ["templates", "themes"]) cpSync(need(join(root, folder)), join(tree, folder), { recursive: true });
need(join(root, "libraries", "LICENSE"));
cpSync(join(root, "libraries"), join(tree, "libraries"), { recursive: true, filter: skipGit });
mkdirSync(join(tree, "scripts"));
for (const file of readdirSync(join(root, "scripts"))) {
    // The scripts Studio and the adapters run: the ST language service, the compiler bridge and
    // what they import, the library checks, the toolchain installers.
    const runs = (file.endsWith(".mjs") && !file.endsWith(".test.mjs") && !/^(export-|public-|release-|third-party|iec-probes)/.test(file))
        || /^install-(strucpp|zig)\.ps1$/.test(file);
    if (runs) cpSync(join(root, "scripts", file), join(tree, "scripts", file));
}
for (const file of ["LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "LICENSING.md", "THIRD-PARTY-NOTICES.md", "README.md", "README.nb.md"]) {
    cpSync(need(join(root, file)), join(tree, file));
}

if (windows) {
    // Windows' own tar (bsdtar) writes zip files; a GNU tar earlier in PATH (Git Bash) does not.
    const tar = join(process.env.SystemRoot ?? "C:/Windows", "System32", "tar.exe");
    const zip = (folder, file, cwd) => execFileSync(need(tar), ["-a", "-c", "-f", join(out, file), "-C", cwd, folder], { stdio: "inherit" });
    zip(name, `${name}.zip`, out);
    const arm = `procerion-runtime-${runtime}-linux-arm`;
    zip("linux-arm", `${arm}.zip`, join(runtimePackage, "bin", "runtime"));
    // The first installation on a PFC200 through its web-based management (scripts/release-pfc200-ipk.mjs).
    execFileSync(process.execPath, [join(root, "scripts", "release-pfc200-ipk.mjs"), "--out", out], { stdio: "inherit" });
} else {
    writeFileSync(join(out, `${name}.tar.gz`), tarGzFolder(tree));
}
rmSync(tree, { recursive: true, force: true });

// SHA256SUMS over every file in --out, as sha256sum and procerion-runtime sign-sums write it.
const files = readdirSync(out).filter((file) => statSync(join(out, file)).isFile() && !file.startsWith("SHA256SUMS")).sort();
const sums = files.map((file) => `${createHash("sha256").update(readFileSync(join(out, file))).digest("hex")}  ${file}\n`).join("");
writeFileSync(join(out, "SHA256SUMS"), sums);
for (const file of files) console.log(`${file}  ${(statSync(join(out, file)).size / 1048576).toFixed(1)} MiB`);
console.log(`Procerion ${studio} (runtime ${runtime}) in ${out}; the runtime package is not signed yet.`);
