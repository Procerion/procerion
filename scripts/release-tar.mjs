#!/usr/bin/env node
// Writes a folder as a .tar.gz for Linux and macOS, with the same file modes on any computer:
//
//   node scripts/release-tar.mjs <folder> <file.tar.gz>
//
// The archive holds the folder itself (its name first in every path). A file that starts like a
// program (ELF, Mach-O or "#!") gets mode 755, every other file 644, folders 755, owner 0. The modes
// come from the contents, not from the file system, so scripts/sign-release.ps1 can unpack the Linux
// release on Windows, put the signed runtime package in and write it again without losing them.
// Links are not written. Paths longer than ustar allows are refused. Uses only Node.
import { lstatSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const PROGRAM_STARTS = [
    [0x7f, 0x45, 0x4c, 0x46], // ELF
    [0xcf, 0xfa, 0xed, 0xfe], // Mach-O 64-bit
    [0xca, 0xfe, 0xba, 0xbe], // Mach-O universal
    [0x23, 0x21], // #!
];

/// Whether `data` is a program by its first bytes.
export function isProgram(data) {
    return PROGRAM_STARTS.some((start) => start.every((byte, i) => data[i] === byte));
}

function header(path, { mode, size = 0, type = "0", mtime }) {
    const block = Buffer.alloc(512);
    const put = (text, at, length) => block.write(text, at, length, "utf8");
    const octal = (value, at, length) => put(value.toString(8).padStart(length - 1, "0") + "\0", at, length);
    let name = path;
    let prefix = "";
    if (Buffer.byteLength(name) > 100) {
        // ustar: the path is split at a slash into a prefix (≤ 155 bytes) and a name (≤ 100).
        const slashes = [...path.matchAll(/\//g)].map((match) => match.index);
        const at = slashes.find((index) => Buffer.byteLength(path.slice(0, index)) <= 155 && Buffer.byteLength(path.slice(index + 1)) <= 100);
        if (at === undefined) throw new Error(`${path}: the path is too long for a tar archive`);
        prefix = path.slice(0, at);
        name = path.slice(at + 1);
    }
    put(name, 0, 100);
    octal(mode, 100, 8);
    octal(0, 108, 8);
    octal(0, 116, 8);
    octal(size, 124, 12);
    octal(mtime, 136, 12);
    block.fill(" ", 148, 156);
    put(type, 156, 1);
    put("ustar\0", 257, 6);
    put("00", 263, 2);
    put(prefix, 345, 155);
    let sum = 0;
    for (const byte of block) sum += byte;
    put(sum.toString(8).padStart(6, "0") + "\0 ", 148, 8);
    return block;
}

/// The .tar.gz of `folder`, with the folder's own name first in each path.
export function tarGzFolder(folder) {
    const parts = [];
    const walk = (from, path) => {
        const stat = lstatSync(from);
        const mtime = Math.floor(stat.mtimeMs / 1000);
        if (stat.isDirectory()) {
            parts.push(header(`${path}/`, { mode: 0o755, type: "5", mtime }));
            for (const name of readdirSync(from).sort()) walk(join(from, name), `${path}/${name}`);
        } else if (stat.isFile()) {
            const data = readFileSync(from);
            parts.push(header(path, { mode: isProgram(data) ? 0o755 : 0o644, size: data.length, mtime }));
            parts.push(data, Buffer.alloc((512 - (data.length % 512)) % 512));
        }
    };
    walk(resolve(folder), basename(resolve(folder)));
    parts.push(Buffer.alloc(1024));
    return gzipSync(Buffer.concat(parts), { level: 9 });
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
    const [folder, file] = process.argv.slice(2);
    if (!folder || !file) {
        console.error("usage: release-tar.mjs <folder> <file.tar.gz>");
        process.exit(1);
    }
    writeFileSync(file, tarGzFolder(folder));
}
