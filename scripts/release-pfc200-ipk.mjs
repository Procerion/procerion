#!/usr/bin/env node
// Makes the first installation of the Procerion Runtime on a WAGO PFC200 a package the PFC's
// web-based management installs (WBM → Software Uploads → Upload → Activate, which runs opkg):
//
//   node scripts/release-pfc200-ipk.mjs --out dist [--package <runtime package folder>]
//
// gives <out>/procerion-runtime_<version>_armhf.ipk from the PFC200 runtime package
// (packages/org.procerion.runtime/bin/runtime/linux-arm by default, made by
// scripts/build-pfc200-runtime.ps1 -Package) and the shell scripts in scripts/pfc200/. It installs
// in /home/procerion, like scripts/procerion-pfc200-lab.ps1 -Autostart:
//   - the runtime, gateways, adapter, OPC UA server and bus drivers;
//   - runtime.json with the K-bus, the control port 7400 with TLS and the PFC's own users (admin)
//     for logging in; an existing runtime.json is kept;
//   - a TLS certificate for the control port the first time, for the PFC's addresses and name;
//   - /etc/init.d/procerion, /etc/rc.d/S99_procerion and the hook that follows the PLC runtime
//     chosen in WBM: "none" starts Procerion, "CODESYS V3" stops it. WAGO's files are not changed.
// Programs, users, certificates and settings in /home/procerion stay when the package is updated or
// removed. Later versions come from Studio (signed runtime updates) or from a newer .ipk.
//
// An .ipk is an ar archive with debian-binary, control.tar.gz and data.tar.gz; written here so the
// owners (root) and the file modes are right on any computer. Uses only Node.
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, posix, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const args = process.argv.slice(2);
const option = (name) => (args.indexOf(name) >= 0 ? args[args.indexOf(name) + 1] : undefined);
function fail(message) {
    console.error(`release-pfc200-ipk: ${message}`);
    process.exit(1);
}
const root = resolve(fileURLToPath(new URL("..", import.meta.url)));
const packageDir = resolve(option("--package") ?? join(root, "packages", "org.procerion.runtime", "bin", "runtime", "linux-arm"));
const out = resolve(option("--out") ?? "dist");
const shared = join(root, "scripts", "pfc200");
const DIR = "/home/procerion";

const manifest = existsSync(join(packageDir, "runtime.toml")) ? readFileSync(join(packageDir, "runtime.toml"), "utf8") : fail(`${packageDir} has no runtime.toml; run scripts/build-pfc200-runtime.ps1 -Package`);
const version = manifest.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? fail("no version in runtime.toml");
if (manifest.match(/^target\s*=\s*"([^"]+)"/m)?.[1] !== "linux-arm") fail("the runtime package is not for linux-arm");

// --- tar (ustar) and ar --------------------------------------------------------------------------
const MTIME = Math.floor(Date.UTC(2026, 0, 1) / 1000);
function header(name, { mode, size = 0, type = "0", link = "" }) {
    const block = Buffer.alloc(512);
    const put = (text, at, length) => block.write(text, at, length, "utf8");
    const octal = (value, at, length) => put(value.toString(8).padStart(length - 1, "0") + "\0", at, length);
    if (Buffer.byteLength(name) > 100) fail(`${name}: name too long for the tar`);
    put(name, 0, 100);
    octal(mode, 100, 8);
    octal(0, 108, 8);
    octal(0, 116, 8);
    octal(size, 124, 12);
    octal(MTIME, 136, 12);
    block.fill(" ", 148, 156);
    put(type, 156, 1);
    put(link, 157, 100);
    put("ustar\0", 257, 6);
    put("00", 263, 2);
    put("root", 265, 32);
    put("root", 297, 32);
    let sum = 0;
    for (const byte of block) sum += byte;
    put(sum.toString(8).padStart(6, "0") + "\0 ", 148, 8);
    return block;
}
/// entries: [{ name ("./…", directories end with /), mode, data?, link? }]
function tarGz(entries) {
    const parts = [];
    for (const entry of entries) {
        if (entry.link !== undefined) {
            parts.push(header(entry.name, { mode: entry.mode, type: "2", link: entry.link }));
        } else if (entry.name.endsWith("/")) {
            parts.push(header(entry.name, { mode: entry.mode, type: "5" }));
        } else {
            parts.push(header(entry.name, { mode: entry.mode, size: entry.data.length }));
            parts.push(entry.data, Buffer.alloc((512 - (entry.data.length % 512)) % 512));
        }
    }
    parts.push(Buffer.alloc(1024));
    return gzipSync(Buffer.concat(parts), { level: 9 });
}
function ar(members) {
    const parts = [Buffer.from("!<arch>\n")];
    for (const [name, data] of members) {
        const field = (text, length) => text.padEnd(length, " ");
        parts.push(Buffer.from(field(`${name}/`, 16) + field(String(MTIME), 12) + field("0", 6) + field("0", 6) + field("100644", 8) + field(String(data.length), 10) + "`\n"));
        parts.push(data);
        if (data.length % 2) parts.push(Buffer.from("\n"));
    }
    return Buffer.concat(parts);
}

// --- what is installed ---------------------------------------------------------------------------
const text = (value) => Buffer.from(value.replace(/\r\n/g, "\n"), "utf8");
const script = (name) => text(readFileSync(join(shared, name), "utf8"));
const data = [];
const dirs = new Set();
function dir(path) {
    const parts = path.split("/").filter(Boolean);
    for (let i = 1; i <= parts.length; i++) {
        const name = `./${parts.slice(0, i).join("/")}/`;
        if (!dirs.has(name)) {
            dirs.add(name);
            data.push({ name, mode: 0o755 });
        }
    }
}
function file(path, contents, mode) {
    dir(posix.dirname(path));
    data.push({ name: `.${path}`, mode, data: contents });
}
// The runtime package as it is (programs 700, data 644); update-signature.json and runtime.toml
// stay, so the folder is the same as after an update from Studio.
function walk(from, to) {
    for (const name of readdirSync(from).sort()) {
        const source = join(from, name);
        const target = `${to}/${name}`;
        if (lstatSync(source).isDirectory()) {
            walk(source, target);
        } else {
            const executable = !/\.(toml|json|txt|md)$/.test(name);
            file(target, readFileSync(source), executable ? 0o700 : 0o644);
        }
    }
}
walk(packageDir, DIR);
file(`${DIR}/runtime.json.default`, text(`{
  "programs_dir": "programs",
  "io": { "kind": "kbus" },
  "realtime_priority": 55,
  "control": { "listen": "0.0.0.0:7400", "tls": { "certificate": "tls/server.pem", "key": "tls/server.key" }, "system_users": ["admin"] }
}
`), 0o600);
for (const name of ["start.sh", "start-background.sh", "stop.sh", "autostart-remove.sh"]) file(`${DIR}/${name}`, script(name), 0o700);
file("/etc/init.d/procerion", text(script("procerion-init.sh").toString("utf8").replaceAll("@DIR@", DIR)), 0o755);
file("/etc/config-tools/events/codesys/procerion", script("procerion-hook.sh"), 0o755);
// opkg must not create these folders' owners or modes anew; they belong to the firmware.
const own = data.filter((entry) => !["./etc/", "./etc/init.d/", "./etc/config-tools/", "./etc/config-tools/events/", "./etc/config-tools/events/codesys/", "./home/"].includes(entry.name));

// --- control -------------------------------------------------------------------------------------
const control = `Package: procerion-runtime
Version: ${version}
Architecture: armhf
Maintainer: Procerion <https://github.com/Procerion>
Section: base
Priority: optional
Homepage: https://github.com/Procerion/procerion
Description: Procerion Runtime for the WAGO PFC200
 The Procerion PLC runtime with its gateways, OPC UA server and bus drivers, in ${DIR}.
 It runs when the PLC runtime in the web-based management is "none" (Configuration > PLC Runtime);
 "CODESYS V3" stops it. Log in from Procerion Logic Studio with a PFC user (admin) at
 tls://<address>:7400.
`;
// Stops a running runtime before its files are replaced or removed.
const prerm = `#!/bin/sh
if [ -x /etc/init.d/procerion ]; then /etc/init.d/procerion stop; elif [ -f ${DIR}/stop.sh ]; then sh ${DIR}/stop.sh; fi
exit 0
`;
const preinst = prerm;
const postinst = `#!/bin/sh
# Settings, certificate and autostart after the files are in place.
set -e
cd ${DIR}
[ -f runtime.json ] || cp runtime.json.default runtime.json
chown root:root runtime.json
chmod 600 runtime.json
mkdir -p programs
# Before v0.16.1 the init script and the hook were called procerion-runtime.
rm -f /etc/rc.d/S99_procerion-runtime /etc/config-tools/events/codesys/procerion-runtime /etc/init.d/procerion-runtime
ln -sf /etc/init.d/procerion /etc/rc.d/S99_procerion
if [ ! -f tls/server.pem ]; then
    hosts="--host 127.0.0.1"
    for address in $(ip -4 addr 2>/dev/null | sed -n 's/.*inet \\([0-9.]*\\).*/\\1/p'); do
        [ "$address" = 127.0.0.1 ] || hosts="$hosts --host $address"
    done
    name=$(hostname 2>/dev/null || true)
    [ -n "$name" ] && hosts="$hosts --host $name"
    ./procerion-runtime certificate tls $hosts
fi
echo "Procerion Runtime $(./procerion-runtime --version) is installed in ${DIR}."
if [ "$(cat /etc/specific/rtsversion 2>/dev/null)" = 0 ]; then
    detach=; command -v setsid >/dev/null 2>&1 && detach=setsid
    $detach /etc/init.d/procerion start </dev/null >/dev/null 2>&1 &
    echo "It starts now: the PLC runtime in WBM is 'none'."
else
    echo "Choose it in WBM: Configuration > PLC Runtime > PLC runtime version 'none' (this stops CODESYS)."
fi
exit 0
`;
const postrm = `#!/bin/sh
# Removed (not upgraded): the autostart goes; programs, users and certificates in ${DIR} stay.
if [ "$1" = remove ] || [ "$1" = purge ]; then
    rm -f /etc/rc.d/S99_procerion
fi
exit 0
`;
const controlTar = tarGz([
    { name: "./", mode: 0o755 },
    { name: "./control", mode: 0o644, data: text(control) },
    { name: "./preinst", mode: 0o755, data: text(preinst) },
    { name: "./prerm", mode: 0o755, data: text(prerm) },
    { name: "./postinst", mode: 0o755, data: text(postinst) },
    { name: "./postrm", mode: 0o755, data: text(postrm) },
]);
const dataTar = tarGz([{ name: "./", mode: 0o755 }, ...own]);

mkdirSync(out, { recursive: true });
const target = join(out, `procerion-runtime_${version}_armhf.ipk`);
writeFileSync(target, ar([["debian-binary", Buffer.from("2.0\n")], ["control.tar.gz", controlTar], ["data.tar.gz", dataTar]]));
console.log(`${target}: ${own.filter((e) => e.data).length} files, ${(readFileSync(target).length / 1048576).toFixed(1)} MiB`);
