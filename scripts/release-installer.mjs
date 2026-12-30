#!/usr/bin/env node
// Makes the Windows installer of Procerion (Inno Setup) from the portable folder that
// release-assemble.mjs puts in the Windows zip, and from the package zips of the extensions and
// CNC repositories:
//
//   node scripts/release-installer.mjs --tree <procerion-<version>-windows-x86_64> --out dist \
//       [--packages <folder with org.procerion.*.zip>] [--iscc <ISCC.exe>] [--script-only]
//
// The user chooses in the installer: Logic Studio (always), the Procerion Runtime package, the
// OpenPLC adapter, each function block library, and each extension package that is there (OCPP,
// Apple Home, Home Assistant, CNC). The installer writes procerion-install.toml beside Studio, so
// Studio keeps its settings in the user's data folder (%LOCALAPPDATA%\Procerion); it installs per
// machine (Program Files) or, when the user chooses so, for the user alone. An upgrade removes the
// libraries and packages it installed before, so one that is no longer chosen goes. Gives
// <out>/procerion-<version>-setup.exe.
//
// Uses Node, Windows' tar and Inno Setup 6 (ISCC.exe from --iscc, PATH or its usual folders).
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const option = (name) => (args.indexOf(name) >= 0 ? args[args.indexOf(name) + 1] : undefined);
function fail(message) {
    console.error(`release-installer: ${message}`);
    process.exit(1);
}
const root = resolve(fileURLToPath(new URL("..", import.meta.url)));
const tree = resolve(option("--tree") ?? fail("--tree is needed: the portable Studio folder"));
const out = resolve(option("--out") ?? "dist");
if (!existsSync(join(tree, "procerion.exe"))) fail(`${tree} has no procerion.exe`);
const version = option("--version")
    ?? readFileSync(join(root, "crates", "studio", "Cargo.toml"), "utf8").match(/^version\s*=\s*"([^"]+)"/m)?.[1]
    ?? fail("no version");

function iscc() {
    const given = option("--iscc");
    if (given) return existsSync(given) ? given : fail(`${given} is missing`);
    const places = [
        join(process.env["ProgramFiles(x86)"] ?? "C:/Program Files (x86)", "Inno Setup 6", "ISCC.exe"),
        join(process.env.ProgramFiles ?? "C:/Program Files", "Inno Setup 6", "ISCC.exe"),
        join(process.env.LOCALAPPDATA ?? "", "Programs", "Inno Setup 6", "ISCC.exe"),
    ];
    return places.find((place) => existsSync(place)) ?? "ISCC.exe";
}

// The staging folder: the marker, and the extension packages unpacked.
const stage = join(out, ".installer");
rmSync(stage, { recursive: true, force: true });
mkdirSync(join(stage, "packages"), { recursive: true });
writeFileSync(join(stage, "procerion-install.toml"),
    "# Written by the Procerion installer: Studio keeps its settings in the user's data folder.\nformat = 1\n");
const tar = join(process.env.SystemRoot ?? "C:/Windows", "System32", "tar.exe");
const extensions = [];
const packagesDir = option("--packages");
if (packagesDir && existsSync(packagesDir)) {
    for (const file of readdirSync(packagesDir).filter((f) => /^org\.procerion\.[a-z0-9.-]+-[0-9][0-9A-Za-z.+-]*\.zip$/.test(f)).sort()) {
        execFileSync(tar, ["-x", "-f", join(packagesDir, file), "-C", join(stage, "packages")], { stdio: "inherit" });
    }
    for (const id of readdirSync(join(stage, "packages")).sort()) {
        const manifest = readFileSync(join(stage, "packages", id, "package.toml"), "utf8");
        const name = manifest.match(/^name\s*=\s*"([^"]+)"/m)?.[1] ?? id;
        const nb = manifest.match(/^\[i18n\.nb\][^[]*?^name\s*=\s*"([^"]+)"/ms)?.[1] ?? name;
        extensions.push({ id, name, nb, component: `extensions\\${id.replace(/^org\.procerion\./, "").replace(/[^A-Za-z0-9]/g, "_")}` });
    }
}

// The libraries, each a component, named after its newest version.
const libraries = readdirSync(join(tree, "libraries"), { withFileTypes: true }).filter((e) => e.isDirectory() && !e.name.startsWith(".")).map((entry) => {
    const versions = readdirSync(join(tree, "libraries", entry.name)).filter((v) => existsSync(join(tree, "libraries", entry.name, v, "library.toml")))
        .sort((a, b) => a.split(".").map(Number).reduce((r, n, i) => r || n - Number(b.split(".")[i] ?? 0), 0));
    const newest = versions[versions.length - 1];
    const manifest = newest ? readFileSync(join(tree, "libraries", entry.name, newest, "library.toml"), "utf8") : "";
    const name = manifest.match(/^name\s*=\s*"([^"]+)"/m)?.[1] ?? entry.name;
    return { folder: entry.name, name: `${name} ${newest ?? ""}`.trim(), component: `libraries\\${entry.name.replace(/[^A-Za-z0-9]/g, "_")}` };
});

// The licence as plain text for the wizard: what it says in short, then the MIT License. The
// files are wrapped at about 80 characters and the wizard's narrower box would wrap each line
// again, so each paragraph becomes one line.
function licenseText() {
    const paragraphs = readFileSync(join(tree, "LICENSE-MIT"), "utf8").replace(/\r\n/g, "\n").split(/\n\s*\n/)
        .map((p) => p.split("\n").map((l) => l.trim()).filter(Boolean).join(" ")).filter(Boolean);
    const intro = "Procerion is open source, under the MIT License below or the Apache License, Version 2.0, at your option. "
        + "The Apache License (LICENSE-APACHE), LICENSING.md and the licences of the third-party parts (THIRD-PARTY-NOTICES.md) are installed with the program.";
    const file = join(stage, "LICENSE.txt");
    writeFileSync(file, [intro, ...paragraphs].join("\r\n\r\n") + "\r\n");
    return file;
}

const quote = (text) => text.replace(/"/g, '""');
const lines = [];
const push = (...more) => lines.push(...more);
push(
    "; Generated by scripts/release-installer.mjs; do not edit.",
    "[Setup]",
    "AppId={{6E0F2B7A-4C19-4E5B-9A0D-7C2E8F1B3D54}",
    "AppName=Procerion",
    `AppVersion=${version}`,
    `AppVerName=Procerion ${version}`,
    "AppPublisher=Procerion",
    "AppPublisherURL=https://github.com/Procerion",
    "AppSupportURL=https://github.com/Procerion/procerion/issues",
    "DefaultDirName={autopf}\\Procerion",
    "DefaultGroupName=Procerion",
    "DisableProgramGroupPage=yes",
    "PrivilegesRequired=admin",
    "PrivilegesRequiredOverridesAllowed=dialog",
    `OutputDir=${out}`,
    `OutputBaseFilename=procerion-${version}-setup`,
    "Compression=lzma2/max",
    "SolidCompression=yes",
    "ArchitecturesAllowed=x64compatible",
    "ArchitecturesInstallIn64BitMode=x64compatible",
    `LicenseFile=${licenseText()}`,
    "WizardStyle=modern",
    `SetupIconFile=${join(root, "crates", "ui", "assets", "procerion.ico")}`,
    "UninstallDisplayIcon={app}\\procerion.exe",
    "UninstallDisplayName=Procerion",
    "ShowLanguageDialog=auto",
    "",
    "[Languages]",
    'Name: "en"; MessagesFile: "compiler:Default.isl"',
    'Name: "nb"; MessagesFile: "compiler:Languages\\Norwegian.isl"',
    'Name: "de"; MessagesFile: "compiler:Languages\\German.isl"',
    'Name: "fr"; MessagesFile: "compiler:Languages\\French.isl"',
    "",
    "[CustomMessages]",
);
const messages = {
    TypeFull: ["Full installation", "Full installasjon", "Vollständige Installation", "Installation complète"],
    TypeCompact: ["Logic Studio and the Procerion Runtime", "Logic Studio og Procerion Runtime", "Logic Studio und Procerion Runtime", "Logic Studio et Procerion Runtime"],
    TypeCustom: ["Custom installation", "Egendefinert installasjon", "Benutzerdefinierte Installation", "Installation personnalisée"],
    Studio: ["Procerion Logic Studio (with Visu, the HMI gateway, project templates, the command line and the MCP server)", "Procerion Logic Studio (med Visu, HMI-gatewayen, prosjektmaler, kommandolinjen og MCP-serveren)", "Procerion Logic Studio (mit Visu, HMI-Gateway, Projektvorlagen, Befehlszeile und MCP-Server)", "Procerion Logic Studio (avec Visu, la passerelle HMI, les modèles de projet, la ligne de commande et le serveur MCP)"],
    Runtime: ["Procerion Runtime: adapter, runtime for Simulate, runtime package for the WAGO PFC200", "Procerion Runtime: adapter, runtime for Simuler, runtimepakke for WAGO PFC200", "Procerion Runtime: Adapter, Runtime für Simulieren, Runtime-Paket für WAGO PFC200", "Procerion Runtime : adaptateur, runtime pour Simuler, paquet runtime pour WAGO PFC200"],
    OpenPlc: ["OpenPLC adapter (OpenPLC itself is not included)", "OpenPLC-adapter (OpenPLC følger ikke med)", "OpenPLC-Adapter (OpenPLC selbst ist nicht enthalten)", "Adaptateur OpenPLC (OpenPLC n'est pas inclus)"],
    Libraries: ["Function block libraries (ST)", "Funksjonsblokkbiblioteker (ST)", "Funktionsbaustein-Bibliotheken (ST)", "Bibliothèques de blocs fonctionnels (ST)"],
    Extensions: ["PLC extensions", "Utvidelser for PLS-en", "SPS-Erweiterungen", "Extensions de l'automate"],
    Desktop: ["Create a desktop shortcut", "Lag snarvei på skrivebordet", "Desktop-Verknüpfung erstellen", "Créer un raccourci sur le bureau"],
    Start: ["Start Procerion Logic Studio", "Start Procerion Logic Studio", "Procerion Logic Studio starten", "Démarrer Procerion Logic Studio"],
};
for (const [key, texts] of Object.entries(messages)) {
    ["en", "nb", "de", "fr"].forEach((language, at) => push(`${language}.${key}=${texts[at]}`));
}
push(
    "",
    "[Types]",
    'Name: "full"; Description: "{cm:TypeFull}"',
    'Name: "compact"; Description: "{cm:TypeCompact}"',
    'Name: "custom"; Description: "{cm:TypeCustom}"; Flags: iscustom',
    "",
    "[Components]",
    'Name: "studio"; Description: "{cm:Studio}"; Types: full compact custom; Flags: fixed',
    'Name: "runtime"; Description: "{cm:Runtime}"; Types: full compact',
    'Name: "openplc"; Description: "{cm:OpenPlc}"; Types: full',
    'Name: "libraries"; Description: "{cm:Libraries}"; Types: full compact',
    ...libraries.map((l) => `Name: "${l.component}"; Description: "${quote(l.name)}"; Types: full compact`),
);
if (extensions.length > 0) {
    push('Name: "extensions"; Description: "{cm:Extensions}"; Types: full');
    push(...extensions.map((e) => `Name: "${e.component}"; Description: "${quote(e.name)}"; Types: full`));
}
push(
    "",
    "[Tasks]",
    'Name: "desktopicon"; Description: "{cm:Desktop}"; Flags: unchecked',
    "",
    "; An upgrade starts from a clean slate for what the components hold, so a library or a package",
    "; that is no longer chosen goes, and old adapter versions do not stay behind.",
    "[InstallDelete]",
    // The Sustainable Use License of versions up to 0.999.364.
    'Type: files; Name: "{app}\\LICENSE"',
    'Type: filesandordirs; Name: "{app}\\libraries"',
    'Type: filesandordirs; Name: "{app}\\packages\\org.procerion.runtime"',
    'Type: filesandordirs; Name: "{app}\\packages\\org.procerion.openplc"',
    ...extensions.map((e) => `Type: filesandordirs; Name: "{app}\\packages\\${e.id}"`),
    "",
    "[Files]",
    `Source: "${tree}\\*"; DestDir: "{app}"; Excludes: "\\packages\\*,\\libraries\\*"; Flags: recursesubdirs createallsubdirs ignoreversion; Components: studio`,
    `Source: "${join(stage, "procerion-install.toml")}"; DestDir: "{app}"; Flags: ignoreversion; Components: studio`,
    `Source: "${join(tree, "libraries", "LICENSE")}"; DestDir: "{app}\\libraries"; Flags: ignoreversion; Components: studio`,
    `Source: "${join(tree, "packages", "org.procerion.runtime")}\\*"; DestDir: "{app}\\packages\\org.procerion.runtime"; Flags: recursesubdirs createallsubdirs ignoreversion; Components: runtime`,
    `Source: "${join(tree, "packages", "org.procerion.openplc")}\\*"; DestDir: "{app}\\packages\\org.procerion.openplc"; Flags: recursesubdirs createallsubdirs ignoreversion; Components: openplc`,
    ...libraries.map((l) => `Source: "${join(tree, "libraries", l.folder)}\\*"; DestDir: "{app}\\libraries\\${l.folder}"; Flags: recursesubdirs createallsubdirs ignoreversion; Components: ${l.component}`),
    ...extensions.map((e) => `Source: "${join(stage, "packages", e.id)}\\*"; DestDir: "{app}\\packages\\${e.id}"; Flags: recursesubdirs createallsubdirs ignoreversion; Components: ${e.component}`),
    "",
    "[Icons]",
    'Name: "{autoprograms}\\Procerion Logic Studio"; Filename: "{app}\\procerion.exe"; WorkingDir: "{app}"',
    'Name: "{autodesktop}\\Procerion Logic Studio"; Filename: "{app}\\procerion.exe"; WorkingDir: "{app}"; Tasks: desktopicon',
    "",
    "[Run]",
    'Filename: "{app}\\procerion.exe"; WorkingDir: "{app}"; Description: "{cm:Start}"; Flags: nowait postinstall skipifsilent',
    "",
);

const script = join(stage, "procerion.iss");
// Inno Setup reads a script with a byte order mark as UTF-8.
writeFileSync(script, "\uFEFF" + lines.join("\r\n"));
if (args.includes("--script-only")) {
    console.log(`${script} (not compiled)`);
    process.exit(0);
}
execFileSync(iscc(), ["/Q", script], { stdio: "inherit" });
rmSync(stage, { recursive: true, force: true });
const setup = join(out, `procerion-${version}-setup.exe`);
if (!existsSync(setup)) fail(`${basename(setup)} was not written`);
console.log(`${setup}: ${libraries.length} libraries, ${extensions.length} extension package(s).`);
