#!/usr/bin/env node
// Writes THIRD-PARTY-NOTICES.md: the licence texts of every Rust crate Procerion
// is built from (Studio, the HMI gateway, the runtime, the adapters and the bus
// drivers, on every target in scripts/third-party/about.toml), and the other
// third-party parts that are distributed with it.
//
//   node scripts/third-party-notices.mjs [--check]
//
// Needs cargo-about (cargo install --locked cargo-about). --check writes nothing
// and fails when the file is not up to date.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const config = join(root, "scripts", "third-party", "about.toml");
const output = join(root, "THIRD-PARTY-NOTICES.md");
// Studio's graph has the crates of crates/i18n and crates/modbus too.
const manifests = ["Cargo.toml", "crates/studio/Cargo.toml", "cnc/Cargo.toml"];

function run(program, args) {
    return execFileSync(program, args, { cwd: root, encoding: "utf8", maxBuffer: 256 * 1024 * 1024,
        stdio: ["ignore", "pipe", "inherit"] });
}

// Procerion's own crates are not third-party parts.
const own = new Set();
for (const manifest of manifests) {
    const metadata = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--manifest-path", manifest]));
    for (const id of metadata.workspace_members) own.add(metadata.packages.find((p) => p.id === id).name);
    for (const p of metadata.packages) if (p.source === null) own.add(p.name);
}

// Licence texts, joined over both workspaces: same licence and same text = one entry.
const entries = new Map();
for (const manifest of manifests) {
    const report = JSON.parse(run("cargo", ["about", "generate", "--format", "json", "-c", config,
        "--manifest-path", manifest]));
    for (const licence of report.licenses) {
        const users = licence.used_by.map((u) => u.crate).filter((c) => !own.has(c.name));
        if (users.length === 0) continue;
        const text = licence.text.replace(/\r\n/g, "\n").trim();
        const key = `${licence.id}\n${text}`;
        const entry = entries.get(key) ?? { id: licence.id, name: licence.name, text, crates: new Map() };
        for (const c of users) entry.crates.set(`${c.name} ${c.version}`, c.repository || `https://crates.io/crates/${c.name}`);
        entries.set(key, entry);
    }
}

const sorted = [...entries.values()].sort((a, b) => a.id.localeCompare(b.id) || b.crates.size - a.crates.size);
const counts = new Map();
const crates = new Set();
for (const entry of sorted) {
    counts.set(entry.id, (counts.get(entry.id) ?? 0) + entry.crates.size);
    for (const name of entry.crates.keys()) crates.add(name);
}

const lines = [];
lines.push("# Third-party notices", "");
lines.push("Procerion Logic Studio, the Procerion Runtime, the HMI gateway, the adapters and the bus drivers");
lines.push("are built from the third-party parts below. Each keeps its own licence; the licence texts follow.");
lines.push("Procerion's own licences are in [LICENSING.md](LICENSING.md).", "");
lines.push("This file is made by `node scripts/third-party-notices.mjs` with cargo-about and covers every");
lines.push("target in `scripts/third-party/about.toml`. Do not edit it by hand.", "");
lines.push("## Other parts", "");
lines.push("- **Lucide icons** (ISC, parts MIT): drawn in Studio's HMI widgets; the licence is in");
lines.push("  [crates/studio/src/visu_lucide.LICENSE](crates/studio/src/visu_lucide.LICENSE).");
lines.push("- **STruC++** (GPL-3.0 with a runtime library exception): the ST compiler of the Procerion Runtime.");
lines.push("  It is downloaded by `scripts/install-strucpp.ps1` and not distributed with Procerion. Its runtime");
lines.push("  headers are compiled into PLC programs under the runtime library exception.");
lines.push("- **Zig** (MIT), with libc++ and libunwind (Apache-2.0 WITH LLVM-exception): the build tool for");
lines.push("  Linux targets, downloaded by `scripts/install-zig.ps1`. libc++ and libunwind are linked into PLC");
lines.push("  programs built for those targets.");
lines.push("- **Node.js** runs the build scripts and the ST language service; on Windows `scripts/install-node.ps1` downloads it from nodejs.org when the PC has none; it is not distributed with Procerion.", "");
lines.push(`## Rust crates (${crates.size})`, "");
for (const [id, count] of [...counts].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))) {
    lines.push(`- ${id}: ${count}`);
}
lines.push("");
for (const entry of sorted) {
    lines.push(`### ${entry.name} (${entry.id})`, "", "Used by:", "");
    for (const [name, link] of [...entry.crates].sort((a, b) => a[0].localeCompare(b[0]))) {
        lines.push(`- [${name}](${link})`);
    }
    lines.push("", "```text", entry.text.replace(/```/g, "'''"), "```", "");
}
const text = lines.join("\n");

if (process.argv.includes("--check")) {
    const now = existsSync(output) ? readFileSync(output, "utf8").replace(/\r\n/g, "\n") : "";
    if (now !== text) {
        console.error("THIRD-PARTY-NOTICES.md is not up to date: run node scripts/third-party-notices.mjs");
        process.exit(1);
    }
    console.log("THIRD-PARTY-NOTICES.md is up to date");
} else {
    writeFileSync(output, text);
    console.log(`THIRD-PARTY-NOTICES.md: ${crates.size} crates, ${sorted.length} licence texts`);
}
