#!/usr/bin/env node
// Checks a release build the way a user's first Simulate goes: the tools come from their checked
// releases (install-toolchain.mjs on Linux and macOS; on Windows PROCERION_ZIG and
// PROCERION_COMPILER must name them), the built runtime makes a program of a small ST source with
// Zig and runs it for some scans, and the program must have counted them.
//
//   node scripts/release-smoke.mjs [--runtime target/release/procerion-runtime] [--tools DIR]
//
// Uses only Node.
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const option = (name) => (args.indexOf(name) >= 0 ? args[args.indexOf(name) + 1] : undefined);
const root = resolve(fileURLToPath(new URL("..", import.meta.url)));
const windows = process.platform === "win32";
const runtime = resolve(option("--runtime") ?? join(root, "target", "release", `procerion-runtime${windows ? ".exe" : ""}`));
const work = mkdtempSync(join(tmpdir(), "procerion-smoke-"));
const tools = resolve(option("--tools") ?? join(work, "tools"));

function fail(message) {
    console.error(`release-smoke: ${message}`);
    process.exit(1);
}

try {
    const env = { ...process.env };
    if (!windows) {
        const installer = join(root, "scripts", "install-toolchain.mjs");
        execFileSync(process.execPath, [installer, "strucpp", tools], { stdio: "inherit" });
        const zig = execFileSync(process.execPath, [installer, "zig", tools], { encoding: "utf8" }).trim().split("\n").pop();
        env.PROCERION_ZIG = zig;
        env.PROCERION_COMPILER = join(tools, "strucpp-0.8.1", "node_modules", "strucpp");
    } else if (!env.PROCERION_ZIG || !env.PROCERION_COMPILER) {
        fail("set PROCERION_ZIG and PROCERION_COMPILER on Windows");
    }
    delete env.PROCERION_VCVARS;
    delete env.PROCERION_CXX;
    // --cxx COMPILER builds with that g++ or clang++ instead of Zig.
    if (option("--cxx")) {
        delete env.PROCERION_ZIG;
        env.PROCERION_CXX = option("--cxx");
    }
    writeFileSync(join(work, "Main.st"), `PROGRAM Main
VAR
    Scans : DINT := 0;
END_VAR
Scans := Scans + 1;
END_PROGRAM
`);
    const built = JSON.parse(execFileSync(runtime, ["build", join(work, "Main.st"), join(work, "out"), "--interval-ms", "10"], { env, encoding: "utf8" }));
    writeFileSync(join(work, "runtime.json"), JSON.stringify({
        program: { library: built.library, debug_map: built.debug_map },
        io: { kind: "simulated" },
        run_switch: "none",
        status_log_s: 0,
        retain: { enabled: false },
    }));
    const run = ["--config", join(work, "runtime.json"), "--scans", "25", "--read", "MAININSTANCE.SCANS"];
    let ran;
    try {
        ran = JSON.parse(execFileSync(runtime, run, { cwd: work, encoding: "utf8" }));
    } catch (error) {
        // A crash says nothing by itself: where it happened, from gdb when the system has it.
        if (!windows && error.signal) {
            try {
                execFileSync("gdb", ["-q", "-batch", "-ex", "run", "-ex", "bt 30", "-ex", "info sharedlibrary", "--args", runtime, ...run], { cwd: work, stdio: "inherit" });
            } catch {
                console.error("release-smoke: no gdb for a backtrace");
            }
        }
        fail(`the runtime stopped (${error.signal ?? `exit ${error.status}`}): ${error.stderr ?? ""}`);
    }
    const scans = ran.values?.["MAININSTANCE.SCANS"];
    console.log(`release-smoke: ${process.platform}-${process.arch}: ${scans} scans counted`);
    // --scans waits until the runtime has run at least that many and then stops it, so a scan
    // more can come in between (the Mac's sleep is coarser).
    if (!(scans >= 25 && scans <= 27)) fail(`the program counted ${JSON.stringify(scans)} of 25 scans`);
} finally {
    rmSync(work, { recursive: true, force: true });
}
