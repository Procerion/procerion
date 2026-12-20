#!/usr/bin/env node
// Installs a tool of the Procerion Runtime's build into the tool cache, from the verified release
// archive, on Linux and macOS (on Windows the adapter runs install-strucpp.ps1 and install-zig.ps1,
// which install the same releases):
//
//   node install-toolchain.mjs strucpp <ToolRoot>   STruC++ 0.8.1 in <ToolRoot>/strucpp-0.8.1
//   node install-toolchain.mjs zig <ToolRoot>       Zig 0.17.1 in <ToolRoot>/zig-0.17.1; prints the path to zig
//
// Nothing is done when the tool is there already. Each archive is checked against the SHA-256 its
// project publishes (GitHub for STruC++, ziglang.org/download/index.json for Zig) before it is used.
// Needs Node.js 18 or later, npm (STruC++) and a tar that reads .tar.xz (Zig).
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const [tool, rootArgument] = process.argv.slice(2);
function fail(message) {
    console.error(`install-toolchain: ${message}`);
    process.exit(1);
}
if (!["strucpp", "zig"].includes(tool) || !rootArgument) fail("usage: install-toolchain.mjs strucpp|zig <ToolRoot>");
const root = resolve(rootArgument);

const STRUCPP = {
    version: "0.8.1",
    url: "https://github.com/Autonomy-Logic/STruCpp/releases/download/v0.8.1/strucpp-0.8.1.tgz",
    sha256: "dc964997e2b4c65f00ec0a11f079f073d52099731042646c8730815f0dc98aaf",
};
const ZIG = "0.17.1";
// The archives of Zig 0.17.1 for the hosts the adapter runs on, as ziglang.org publishes them.
const ZIG_ARCHIVES = {
    "x86_64-linux": "3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a",
    "aarch64-linux": "a1546d5646eb184437918d6635ca6b762a0e889eac09cef720ee7a1ed3fe7795",
    "x86_64-macos": "9af07b20319fbd0c92ee46ad23e81d6a782b1aaea2cfb8dcbff35f1d2c7ddbb7",
    "aarch64-macos": "75f1bc7a1e9852f17ec9a0c1895f767c4ec56d46bc8a834920eece1d0359dd8d",
};

async function download(url, sha256, file) {
    const response = await fetch(url);
    if (!response.ok) fail(`${url}: ${response.status} ${response.statusText}`);
    const data = Buffer.from(await response.arrayBuffer());
    if (createHash("sha256").update(data).digest("hex") !== sha256) fail(`${url} differs from the verified release`);
    writeFileSync(file, data);
}

if (tool === "strucpp") {
    const folder = join(root, `strucpp-${STRUCPP.version}`);
    if (existsSync(join(folder, "node_modules", "strucpp", "dist", "index.js"))) process.exit(0);
    mkdirSync(folder, { recursive: true });
    const archive = join(folder, `strucpp-${STRUCPP.version}.tgz`);
    console.log(`Downloading STruC++ ${STRUCPP.version}`);
    await download(STRUCPP.url, STRUCPP.sha256, archive);
    // On Windows npm is a .cmd, which Node starts only through the shell.
    const windows = process.platform === "win32";
    try {
        execFileSync(windows ? "npm.cmd" : "npm", ["install", "--prefix", `"${folder}"`, "--ignore-scripts", "--no-audit", "--no-fund", `"${archive}"`].map((a) => (windows ? a : a.replace(/^"|"$/g, ""))), { stdio: "inherit", shell: windows });
    } catch {
        fail("preparing the compiler failed (is npm installed?)");
    }
} else {
    const arch = { x64: "x86_64", arm64: "aarch64" }[process.arch];
    const os = { linux: "linux", darwin: "macos" }[process.platform];
    const host = arch && os ? `${arch}-${os}` : undefined;
    if (!host || !ZIG_ARCHIVES[host]) fail(`no verified Zig release for ${process.platform} on ${process.arch}`);
    const folder = join(root, `zig-${ZIG}`);
    const name = `zig-${host}-${ZIG}`;
    const zig = join(folder, name, "zig");
    if (!existsSync(zig)) {
        mkdirSync(folder, { recursive: true });
        const archive = join(folder, `${name}.tar.xz`);
        console.error(`Downloading Zig ${ZIG}`);
        await download(`https://ziglang.org/download/${ZIG}/${name}.tar.xz`, ZIG_ARCHIVES[host], archive);
        try {
            execFileSync("tar", ["-xJf", archive, "-C", folder], { stdio: "inherit" });
        } catch {
            fail("unpacking Zig failed (tar with xz is needed)");
        } finally {
            rmSync(archive, { force: true });
        }
        if (!existsSync(zig)) fail(`${zig} was not found after unpacking`);
    }
    console.log(zig);
}
