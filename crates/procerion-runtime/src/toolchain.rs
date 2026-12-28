//! Builds a runtime program from ST: STruC++ (0.8.1; 0.7.0 still works) generates C++, and a C++ compiler links it
//! with `abi/strucpp_glue.cpp` into a shared library that exports `procerion_program.h`.
//!
//! STruC++ is GPL-3.0 and runs as a separate build tool. Its runtime headers, which end up in
//! the program, are covered by the STruC++ Runtime Library Exception.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
//! Part of the compilation the STruC++ Runtime Library Exception looks at; see LICENSING.md.
use std::path::{Path, PathBuf};
use std::process::Command;

const HEADER: &str = include_str!("../abi/procerion_program.h");
const GLUE: &str = include_str!("../abi/strucpp_glue.cpp");
/// Serial ports and TCP connections for the `serial` library (runtime v0.82.0).
const SERIAL: &str = include_str!("../abi/procerion_serial.cpp");
/// Standard functions STruC++ lacks, included first in every C++ file (runtime v0.32.1).
const STANDARD: &str = include_str!("../abi/procerion_std.hpp");

/// A C++ compiler for the target.
#[derive(Clone, Debug)]
pub enum Cxx {
    /// Visual C++ through its `vcvars64.bat` (Windows development machines).
    Msvc { vcvars: PathBuf },
    /// `g++`, native or cross (Linux, WAGO SDK toolchain).
    Gcc { compiler: PathBuf },
    /// `zig c++` (Clang) for a `platform` (see [`zig_target`]): Linux targets such as WAGO
    /// PFC200 from Windows, and Windows itself (runtime v0.69.0), so a program is built with
    /// GPL-compatible tools only, as the STruC++ Runtime Library Exception asks. libc++ is
    /// linked statically, so the library needs only glibc on a Linux device.
    Zig { zig: PathBuf, platform: String },
}

impl Cxx {
    /// The compiler the environment names for this PC's platform: `PROCERION_ZIG` (zig c++,
    /// first since runtime v0.69.0, so a program is built with GPL-compatible tools only), else
    /// `PROCERION_VCVARS` (Visual C++), else `PROCERION_CXX` (g++).
    pub fn from_environment() -> Option<Cxx> {
        let platform = crate::bundle::current_target();
        if let Some(zig) = std::env::var_os("PROCERION_ZIG") {
            if zig_target(&platform).is_some() {
                return Some(Cxx::Zig {
                    zig: zig.into(),
                    platform,
                });
            }
        }
        if let Some(vcvars) = std::env::var_os("PROCERION_VCVARS") {
            return Some(Cxx::Msvc {
                vcvars: vcvars.into(),
            });
        }
        std::env::var_os("PROCERION_CXX").map(|compiler| Cxx::Gcc {
            compiler: compiler.into(),
        })
    }
}

/// The oldest glibc the programs and the runtime are linked against for Linux targets. WAGO
/// PFC200 firmware from FW 20 on has a newer one; 2.28 keeps older firmware working.
pub const LINUX_GLIBC: &str = "2.28";

/// Zig's target and CPU flags for a Procerion platform (`{os}-{arch}`, see
/// [`crate::bundle::current_target`]), or `None` if Zig is not used for it.
pub fn zig_target(platform: &str) -> Option<(String, &'static str)> {
    if platform == "windows-x86_64" {
        // MinGW-w64 ABI: the library exports only C functions, so the runtime (built with the
        // MSVC toolchain) loads it like any DLL; C++ exceptions stay inside it.
        return Some(("x86_64-windows-gnu".into(), "-mcpu=baseline"));
    }
    // macOS (runtime v0.86.0): for Simulate on a Mac; Zig brings libc++ and the system's stubs,
    // so no Xcode is needed. The library is a Mach-O dylib under the same name.
    match platform {
        "macos-aarch64" => return Some(("aarch64-macos".into(), "-mcpu=baseline")),
        "macos-x86_64" => return Some(("x86_64-macos".into(), "-mcpu=baseline")),
        _ => {}
    }
    let (triple, cpu) = match platform {
        // ARMv7-A with VFPv3 and NEON: Cortex-A8 (PFC200 G2) and Cortex-A9 (PLCnext AXC F 2152).
        "linux-arm" => (
            "arm-linux-gnueabihf",
            "-mcpu=generic+v7a+vfp3-d32+thumb2-neon",
        ),
        "linux-aarch64" => ("aarch64-linux-gnu", "-mcpu=baseline"),
        "linux-x86_64" => ("x86_64-linux-gnu", "-mcpu=baseline"),
        _ => return None,
    };
    Some((format!("{triple}.{LINUX_GLIBC}"), cpu))
}

/// The bus cycle task Studio names in the CONFIGURATION with a line
/// `// procerion:bus_task NAME` (Studio 0.999.119): an IEC identifier, or `None`.
pub fn bus_task(source: &str) -> Option<String> {
    source.lines().find_map(|line| {
        let name = line.trim().strip_prefix("// procerion:bus_task")?.trim();
        identifier(name).then(|| name.to_string())
    })
}

/// The source without its comments (`//`, nested `(* *)`) and with string literals blanked,
/// so declarations can be found by their words.
fn without_comments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'/' if bytes.get(index + 1) == Some(&b'/') => {
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            }
            b'(' if bytes.get(index + 1) == Some(&b'*') => {
                let mut depth = 0;
                while index < bytes.len() {
                    if bytes[index] == b'(' && bytes.get(index + 1) == Some(&b'*') {
                        depth += 1;
                        index += 2;
                    } else if bytes[index] == b'*' && bytes.get(index + 1) == Some(&b')') {
                        depth -= 1;
                        index += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        index += 1;
                    }
                }
                out.push(' ');
            }
            quote @ (b'\'' | b'"') => {
                index += 1;
                while index < bytes.len() && bytes[index] != quote {
                    index += if bytes[index] == b'$' { 2 } else { 1 };
                }
                index += 1;
                out.push_str("''");
            }
            _ => {
                let ch = source[index..].chars().next().unwrap_or(' ');
                out.push(ch);
                index += ch.len_utf8();
            }
        }
    }
    out
}

fn identifier(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().enumerate().all(|(index, byte)| {
            byte == b'_' || byte.is_ascii_alphabetic() || (index > 0 && byte.is_ascii_digit())
        })
}

/// The event tasks of the CONFIGURATION, `TASK name(SINGLE := variable, …)` as in IEC 61131-3
/// (runtime v0.20.0): (task, variable path), the variable a BOOL whose rising edge starts the
/// task. STruC++ accepts SINGLE but does not use it.
pub fn event_tasks(source: &str) -> Vec<(String, String)> {
    let text = without_comments(source);
    let upper = text.to_ascii_uppercase();
    let mut events = Vec::new();
    let mut from = 0;
    while let Some(found) = upper[from..].find("TASK") {
        let start = from + found;
        from = start + 4;
        let before = upper[..start].bytes().last();
        if before.is_some_and(|b| b == b'_' || b.is_ascii_alphanumeric()) {
            continue;
        }
        if !upper[from..].starts_with(|c: char| c.is_ascii_whitespace()) {
            continue;
        }
        let rest = &text[from..];
        let Some(open) = rest.find('(') else { continue };
        let name = rest[..open].trim();
        let Some(close) = rest[open..].find(')') else {
            continue;
        };
        if !identifier(name) {
            continue;
        }
        for setting in rest[open + 1..open + close].split(',') {
            let Some((key, value)) = setting.split_once(":=") else {
                continue;
            };
            let value = value.trim();
            if key.trim().eq_ignore_ascii_case("SINGLE") && value.split('.').all(identifier) {
                events.push((name.to_string(), value.to_string()));
            }
        }
    }
    events
}

#[derive(Clone, Debug)]
pub struct Toolchain {
    pub node: PathBuf,
    /// The STruC++ package (with `dist/index.js`).
    pub strucpp: PathBuf,
    /// Procerion's `scripts` directory (with `compile-openplc.mjs`).
    pub scripts: PathBuf,
    pub cxx: Cxx,
}

/// The task the program runs in.
#[derive(Clone, Debug)]
pub struct TaskSettings {
    pub interval_ms: u64,
    pub instance: String,
    pub name: String,
}

impl Default for TaskSettings {
    fn default() -> Self {
        Self {
            interval_ms: 10,
            instance: "MainInstance".into(),
            name: "MainTask".into(),
        }
    }
}

/// A built program, ready for [`crate::native::NativeProgram::load`].
#[derive(Clone, Debug)]
pub struct Built {
    pub library: PathBuf,
    pub debug_map: PathBuf,
    /// What the tools printed.
    pub log: String,
}

fn run(command: &mut Command, what: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        // No console window when started from a GUI.
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .output()
        .map_err(|e| format!("{what} could not start: {e}"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if output.status.success() {
        Ok(text)
    } else {
        Err(format!("{what} failed ({}):\n{text}", output.status))
    }
}

/// STruC++ 0.8.1 makes `REF_TO` point at an `IECVar<T>`, which a function block instance is not,
/// so `r := REF(Pump)` and `r^.Run()` do not compile. Its runtime picks the target type with the
/// trait `detail::ref_target`; this declares every class of the program (function blocks,
/// interfaces) as its own target, and adds `REF` for them (Studio 0.999.176). Older runtimes
/// without the trait are left alone.
fn allow_references_to_blocks(generated: &Path) -> Result<(), String> {
    let pointer = generated.join("strucpp_runtime/include/iec_pointer.hpp");
    let traits = std::fs::read_to_string(pointer).unwrap_or_default();
    if !traits.contains("struct ref_target") {
        return Ok(());
    }
    let path = generated.join("generated.hpp");
    let header = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if let Some(changed) = with_block_references(&header) {
        std::fs::write(&path, changed).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The header with the reference declarations after its first block of class declarations, or
/// `None` when the program has no classes but programs and configurations.
fn with_block_references(header: &str) -> Option<String> {
    let start = header.find("namespace strucpp {")? + "namespace strucpp {".len();
    let mut end = start;
    let mut classes = Vec::new();
    for line in header[start..].split_inclusive('\n') {
        let text = line.trim();
        if text.is_empty() && classes.is_empty() {
            end += line.len();
            continue;
        }
        let Some(name) = text
            .strip_prefix("class ")
            .and_then(|t| t.strip_suffix(';'))
        else {
            break;
        };
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            break;
        }
        if !name.starts_with("Program_") && !name.starts_with("Configuration_") {
            classes.push(name.to_string());
        }
        end += line.len();
    }
    if classes.is_empty() {
        return None;
    }
    let mut added = String::from(
        "\n// Procerion: REF_TO a function block points at the block itself.\n\
         namespace detail {\n\
         template <typename T> struct procerion_block : std::false_type {};\n",
    );
    for name in &classes {
        added.push_str(&format!(
            "template <> struct ref_target<{name}> {{ using type = {name}; }};\n\
             template <> struct procerion_block<{name}> : std::true_type {{}};\n"
        ));
    }
    added.push_str(
        "}  // namespace detail\n\
         template <typename T, typename std::enable_if<detail::procerion_block<T>::value, int>::type = 0>\n\
         inline IEC_REF_TO<T> REF(T &block) noexcept { return IEC_REF_TO<T>(&block); }\n",
    );
    Some(format!("{}{added}{}", &header[..end], &header[end..]))
}

impl Toolchain {
    /// Generates C++ into `out/generated` and builds the library there.
    pub fn build(&self, source: &Path, out: &Path, task: &TaskSettings) -> Result<Built, String> {
        let generated = out.join("generated");
        if generated.exists() {
            std::fs::remove_dir_all(&generated).map_err(|e| e.to_string())?;
        }
        let mut log = String::new();
        // Calls of Procerion's standard functions STruC++ would get wrong (runtime v0.34.0).
        let original = std::fs::read_to_string(source).map_err(|e| e.to_string())?;
        let rewritten = crate::std_calls::rewrite(&original)?;
        let compiled = if rewritten == original {
            source.to_path_buf()
        } else {
            std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
            let path = out.join("procerion-source.st");
            std::fs::write(&path, &rewritten).map_err(|e| e.to_string())?;
            path
        };
        log.push_str(&run(
            Command::new(&self.node)
                .arg(self.scripts.join("compile-openplc.mjs"))
                .arg(&self.strucpp)
                .arg(&compiled)
                .arg(&generated)
                .arg(task.interval_ms.to_string())
                .arg(&task.instance)
                .arg(&task.name),
            "STruC++",
        )?);
        std::fs::write(generated.join("procerion_program.h"), HEADER).map_err(|e| e.to_string())?;
        allow_references_to_blocks(&generated)?;
        let text = std::fs::read_to_string(source).map_err(|e| e.to_string())?;
        let mut glue = GLUE.to_string();
        let events = event_tasks(&text);
        if !events.is_empty() {
            let (_, variables) = crate::native::read_debug_map(&generated.join("debug-map.json"))?;
            let mut table = String::new();
            for (task, path) in &events {
                match variables.iter().find(|v| v.path.eq_ignore_ascii_case(path)) {
                    None => return Err(format!("task {task}: the event variable {path} is not in the program (SINGLE takes a global or a program instance's variable, for example Main_1.Start)")),
                    Some(variable) if !variable.kind.eq_ignore_ascii_case("BOOL") => {
                        return Err(format!("task {task}: the event variable {path} is {}, not BOOL", variable.kind))
                    }
                    Some(_) => table.push_str(&format!("{task}={path};")),
                }
            }
            // Task names and paths are identifiers with dots (checked by `event_tasks`).
            glue.push_str(&format!(
                "\nextern \"C\" PROCERION_EXPORT const char *procerion_event_tasks(void) {{ return \"{table}\"; }}\n"
            ));
        }
        if let Some(bus) = bus_task(&text) {
            // The name is an identifier (checked by `bus_task`), so it is safe in the literal.
            glue.push_str(&format!(
                "\nextern \"C\" PROCERION_EXPORT const char *procerion_bus_task(void) {{ return \"{bus}\"; }}\n"
            ));
        }
        // The POUs the profiler measures (runtime v0.90.0), checked names joined by ';'.
        let names = crate::profile::names_beside(&generated.join("debug-map.json"))?;
        if !names.is_empty() {
            glue.push_str(&format!(
                "\nextern \"C\" PROCERION_EXPORT const char *procerion_profile_names(void) {{ return \"{}\"; }}\n",
                names.join(";")
            ));
        }
        // The debugger's POUs and lines (runtime v0.91.0).
        if let Some(info) = crate::debug::DebugInfo::beside(&generated.join("debug-map.json"))? {
            glue.push_str(&info.glue());
        }
        std::fs::write(generated.join("procerion_glue.cpp"), glue).map_err(|e| e.to_string())?;
        std::fs::write(generated.join("procerion_std.hpp"), STANDARD).map_err(|e| e.to_string())?;
        std::fs::write(generated.join("procerion_serial.cpp"), SERIAL).map_err(|e| e.to_string())?;
        let mut sources: Vec<String> = std::fs::read_dir(&generated)
            .map_err(|e| e.to_string())?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".cpp"))
            .collect();
        sources.sort();
        let library = match &self.cxx {
            Cxx::Msvc { vcvars } => {
                let vcvars = vcvars.to_string_lossy();
                if vcvars.chars().any(|c| "&|<>\"^%!\r\n".contains(c)) {
                    return Err("vcvars path contains characters cmd.exe would interpret".into());
                }
                let script = format!(
                    "@echo off\r\ncall \"{vcvars}\" >nul || exit /b 1\r\n\
                     cl /nologo /utf-8 /std:c++17 /O2 /EHsc /LD /DSTRUCPP_THREADED /I. /Istrucpp_runtime\\include /FIprocerion_std.hpp {} ws2_32.lib /Feprogram.dll || exit /b 1\r\n",
                    sources.join(" ")
                );
                std::fs::write(generated.join("build.bat"), script).map_err(|e| e.to_string())?;
                log.push_str(&run(
                    Command::new("cmd.exe")
                        .args(["/d", "/c"])
                        .arg(generated.join("build.bat"))
                        .current_dir(&generated),
                    "Visual C++",
                )?);
                generated.join("program.dll")
            }
            Cxx::Gcc { compiler } => {
                log.push_str(&run(
                    Command::new(compiler)
                        .args([
                            "-std=c++17",
                            "-O2",
                            "-shared",
                            "-fPIC",
                            "-fvisibility=hidden",
                            "-pthread",
                            "-DSTRUCPP_THREADED",
                            "-I.",
                            "-Istrucpp_runtime/include",
                            "-include",
                            "procerion_std.hpp",
                        ])
                        .args(&sources)
                        .args(["-o", "libprogram.so"])
                        .current_dir(&generated),
                    "g++",
                )?);
                generated.join("libprogram.so")
            }
            Cxx::Zig { zig, platform } => {
                let (target, cpu) = zig_target(platform)
                    .ok_or_else(|| format!("Zig does not build for {platform}"))?;
                let windows = platform.starts_with("windows-");
                let output = if windows { "program.dll" } else { "libprogram.so" };
                let platform_flags: &[&str] = if windows {
                    // Windows sockets, for tcp:// in the serial library.
                    &["-lws2_32"]
                } else {
                    &["-fPIC", "-pthread"]
                };
                log.push_str(&run(
                    Command::new(zig)
                        .args(["c++", "-target", &target, cpu])
                        .args([
                            "-std=c++17",
                            "-O2",
                            "-s",
                            "-shared",
                            "-fvisibility=hidden",
                        ])
                        .args(platform_flags)
                        .args([
                            "-DSTRUCPP_THREADED",
                            "-I.",
                            "-Istrucpp_runtime/include",
                            "-include",
                            "procerion_std.hpp",
                        ])
                        .args(&sources)
                        .args(["-o", output])
                        .current_dir(&generated),
                    "zig c++",
                )?);
                generated.join(output)
            }
        };
        if !library.is_file() {
            return Err(format!("the compiler produced no {}", library.display()));
        }
        Ok(Built {
            library,
            debug_map: generated.join("debug-map.json"),
            log,
        })
    }
}

/// The symbol table Studio and the HMI gateway use: the readable variables of a build, with
/// the addresses the control port takes.
pub fn symbol_table(debug_map: &Path) -> Result<plc_runtime_client::SymbolTable, String> {
    let (program, mut variables, retained) = crate::native::read_debug_map_retained(debug_map)?;
    plc_runtime_client::validate_program(&program)?;
    variables.extend(crate::profile::variables(&crate::profile::names_beside(debug_map)?));
    let retained = retained
        .into_iter()
        .filter(|v| plc_runtime_client::width(&v.kind).is_some())
        .map(|v| v.path)
        .collect();
    Ok(plc_runtime_client::SymbolTable {
        schema_version: 1,
        runtime: PACKAGE_ID.into(),
        program,
        symbols: variables
            .into_iter()
            .filter(|v| plc_runtime_client::width(&v.kind).is_some())
            .map(|v| plc_runtime_client::Symbol {
                path: v.path,
                kind: v.kind,
                address: serde_json::json!({"array": v.array, "element": v.element}),
            })
            .collect(),
        retained: Some(retained),
    })
}

/// The package id of the Procerion runtime in Studio's package catalogue.
pub const PACKAGE_ID: &str = "org.procerion.runtime";

#[cfg(test)]
mod tests {
    use super::with_block_references;

    #[test]
    fn the_classes_of_a_program_become_their_own_reference_targets() {
        let header = "#include \"iec_pointer.hpp\"\nnamespace strucpp {\n\nclass IMOTOR;\nclass PUMP;\nclass Program_CHECK;\nclass Configuration_CONFIG0;\n\n// User-defined types\nclass PUMP;\n";
        let changed = with_block_references(header).unwrap();
        assert!(changed.contains("struct ref_target<PUMP> { using type = PUMP; };"));
        assert!(changed.contains("struct ref_target<IMOTOR>"));
        assert!(!changed.contains("ref_target<Program_CHECK>"));
        assert!(!changed.contains("ref_target<Configuration_CONFIG0>"));
        // After the first declarations, before the types.
        assert!(
            changed.find("ref_target<PUMP>").unwrap() < changed.find("// User-defined").unwrap()
        );
        assert!(
            changed.find("class Configuration_CONFIG0;").unwrap()
                < changed.find("ref_target").unwrap()
        );
        // A program with no blocks is left as it is.
        assert_eq!(
            with_block_references("namespace strucpp {\n\nclass Program_P;\n\nint x;\n"),
            None
        );
    }
}
