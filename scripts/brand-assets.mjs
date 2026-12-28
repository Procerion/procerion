// Makes every picture the programs use of the logo and the banner in branding/:
//   crates/ui/assets/procerion.ico   the icon of the installer
//   crates/ui/assets/procerion.res   the same icon as a Windows resource, linked into the programs
//   crates/ui/assets/mark.alpha      the logo's coverage, 280 × 200, for windows and pages
//   crates/studio/assets/banner-*.png  the banner for the splash, on dark and on light
//   branding/Procerion-Ladder-on-light.svg, branding/social-preview.png,
//   branding/profile-picture.png
// Run it again when the logo changes: node scripts/brand-assets.mjs
// It draws with Microsoft Edge or Chrome (PROCERION_BROWSER), and needs no packages.
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { deflateSync, inflateSync } from "node:zlib";

const root = resolve(import.meta.dirname, "..");
const COLOR = [0xff, 0xa3, 0x1a];
const SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256];

function browser() {
    if (process.env.PROCERION_BROWSER) return process.env.PROCERION_BROWSER;
    const x86 = "C:/Program Files (x86)/Microsoft";
    const core = `${x86}/EdgeCore`;
    const found = [
        `${x86}/Edge/Application/msedge.exe`,
        ...(existsSync(core) ? readdirSync(core).map((v) => `${core}/${v}/msedge.exe`) : []),
        "C:/Program Files/Google/Chrome/Application/chrome.exe",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    ].find((path) => existsSync(path));
    if (!found) throw new Error("No Edge or Chrome found; set PROCERION_BROWSER");
    return found;
}

const temp = mkdtempSync(join(tmpdir(), "procerion-brand-"));
let shots = 0;
/** Draws an SVG text at width × height on a background colour. */
function shot(svg, width, height, background) {
    const page = join(temp, `${++shots}.html`);
    const picture = join(temp, `${shots}.png`);
    const image = `data:image/svg+xml;base64,${Buffer.from(svg).toString("base64")}`;
    writeFileSync(page, `<body style="margin:0;background:${background}"><img src="${image}" style="display:block;width:${width}px;height:${height}px">`);
    execFileSync(browser(), [
        "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1", "--force-color-profile=srgb",
        `--user-data-dir=${join(temp, "profile")}`, `--window-size=${width},${height}`, `--screenshot=${picture}`, pathToFileURL(page).href,
    ], { stdio: "ignore", timeout: 60000 });
    return decode(readFileSync(picture));
}

function decode(png) {
    let at = 8, width, height, channels;
    const data = [];
    while (at < png.length) {
        const length = png.readUInt32BE(at);
        const type = png.toString("latin1", at + 4, at + 8);
        const body = png.subarray(at + 8, at + 8 + length);
        if (type === "IHDR") {
            width = body.readUInt32BE(0);
            height = body.readUInt32BE(4);
            channels = { 2: 3, 6: 4 }[body[9]];
            if (body[8] !== 8 || !channels || body[12]) throw new Error("Unexpected PNG format");
        }
        if (type === "IDAT") data.push(body);
        at += length + 12;
    }
    const raw = inflateSync(Buffer.concat(data));
    const stride = width * channels;
    const pixels = Buffer.alloc(stride * height);
    for (let y = 0; y < height; y++) {
        const filter = raw[y * (stride + 1)];
        for (let x = 0; x < stride; x++) {
            const a = x >= channels ? pixels[y * stride + x - channels] : 0;
            const b = y ? pixels[(y - 1) * stride + x] : 0;
            const c = y && x >= channels ? pixels[(y - 1) * stride + x - channels] : 0;
            const p = a + b - c;
            const [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)];
            const paeth = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
            pixels[y * stride + x] = raw[y * (stride + 1) + 1 + x] + [0, a, b, (a + b) >> 1, paeth][filter];
        }
    }
    return { width, height, channels, pixels };
}

const table = Array.from({ length: 256 }, (_, n) => {
    for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1;
    return n >>> 0;
});
function encode(width, height, rgba) {
    const chunk = (type, body) => {
        const inner = Buffer.concat([Buffer.from(type, "latin1"), body]);
        let crc = 0xffffffff;
        for (const byte of inner) crc = table[(crc ^ byte) & 255] ^ (crc >>> 8);
        const head = Buffer.alloc(4), tail = Buffer.alloc(4);
        head.writeUInt32BE(body.length);
        tail.writeUInt32BE((crc ^ 0xffffffff) >>> 0);
        return Buffer.concat([head, inner, tail]);
    };
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width, 0);
    header.writeUInt32BE(height, 4);
    header.set([8, 6, 0, 0, 0], 8);
    const rows = Buffer.alloc((width * 4 + 1) * height);
    for (let y = 0; y < height; y++) rgba.copy(rows, y * (width * 4 + 1) + 1, y * width * 4, (y + 1) * width * 4);
    return Buffer.concat([Buffer.from("\x89PNG\r\n\x1a\n", "latin1"), chunk("IHDR", header), chunk("IDAT", deflateSync(rows, { level: 9 })), chunk("IEND", Buffer.alloc(0))]);
}

/** Averages coverage over the area each new pixel covers. */
function shrink({ width, height, alpha }, w, h) {
    const out = Buffer.alloc(w * h);
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
        const [x0, x1] = [(x * width) / w, ((x + 1) * width) / w];
        const [y0, y1] = [(y * height) / h, ((y + 1) * height) / h];
        let sum = 0;
        for (let v = Math.floor(y0); v < Math.min(height, Math.ceil(y1)); v++) for (let u = Math.floor(x0); u < Math.min(width, Math.ceil(x1)); u++) {
            sum += alpha[v * width + u] * (Math.min(u + 1, x1) - Math.max(u, x0)) * (Math.min(v + 1, y1) - Math.max(v, y0));
        }
        out[y * w + x] = Math.round(sum / ((x1 - x0) * (y1 - y0)));
    }
    return out;
}

/** One icon image: PNG for 256 px, a bitmap with alpha for the rest (every Windows tool reads those). */
function iconImage(size, alpha) {
    if (size === 256) {
        const rgba = Buffer.alloc(size * size * 4);
        alpha.forEach((a, i) => rgba.set([...COLOR, a], i * 4));
        return encode(size, size, rgba);
    }
    const head = Buffer.alloc(40);
    head.writeUInt32LE(40, 0);
    head.writeInt32LE(size, 4);
    head.writeInt32LE(size * 2, 8);
    head.writeUInt16LE(1, 12);
    head.writeUInt16LE(32, 14);
    const colour = Buffer.alloc(size * size * 4);
    const stride = Math.ceil(size / 32) * 4;
    const mask = Buffer.alloc(stride * size);
    for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) {
        const a = alpha[(size - 1 - y) * size + x];
        colour.set([COLOR[2], COLOR[1], COLOR[0], a], (y * size + x) * 4);
        if (a < 128) mask[y * stride + (x >> 3)] |= 0x80 >> (x & 7);
    }
    return Buffer.concat([head, colour, mask]);
}

function directory(images, last) {
    const head = Buffer.alloc(6);
    head.writeUInt16LE(1, 2);
    head.writeUInt16LE(images.length, 4);
    return Buffer.concat([head, ...images.map(({ size, data }, i) => {
        const entry = Buffer.alloc(12);
        entry.set([size & 255, size & 255]);
        entry.writeUInt16LE(1, 4);
        entry.writeUInt16LE(32, 6);
        entry.writeUInt32LE(data.length, 8);
        return Buffer.concat([entry, last(i)]);
    })]);
}
const u16 = (n) => { const b = Buffer.alloc(2); b.writeUInt16LE(n); return b; };
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };

function ico(images) {
    let offset = 6 + 16 * images.length;
    const head = directory(images, (i) => { const at = offset; offset += images[i].data.length; return u32(at); });
    return Buffer.concat([head, ...images.map((i) => i.data)]);
}

/** A compiled resource file: what rc.exe would make of `1 ICON "procerion.ico"`. */
function res(images) {
    const entry = (type, name, data) => Buffer.concat([
        u32(data.length), u32(32), u16(0xffff), u16(type), u16(0xffff), u16(name),
        u32(0), u16(0x1010), u16(type ? 0x409 : 0), u32(0), u32(0), data, Buffer.alloc((4 - (data.length % 4)) % 4),
    ]);
    const first = entry(0, 0, Buffer.alloc(0));
    first.writeUInt16LE(0, 20);
    return Buffer.concat([first, ...images.map((i, n) => entry(3, n + 1, i.data)), entry(14, 1, directory(images, (i) => u16(i + 1)))]);
}

try {
    const logo = readFileSync(join(root, "branding/Procerion_Logo.svg"), "utf8");
    // The mark alone, without the empty space around it: 195 × 139 units.
    const mark = (box) => logo.replace(/viewBox="[^"]*"/, `viewBox="${box}"`).replace("#FFA31A", "#000000");
    const coverage = (picture) => ({
        ...picture,
        alpha: Uint8Array.from({ length: picture.width * picture.height }, (_, i) => 255 - picture.pixels[i * picture.channels]),
    });
    const square = coverage(shot(mark("-2.5 -30.5 200 200"), 1280, 1280, "#fff"));
    const images = SIZES.map((size) => ({ size, data: iconImage(size, shrink(square, size, size)) }));
    const assets = join(root, "crates/ui/assets");
    writeFileSync(join(assets, "procerion.ico"), ico(images));
    writeFileSync(join(assets, "procerion.res"), res(images));
    writeFileSync(join(assets, "mark.alpha"), shrink(coverage(shot(mark("0 0 195 139"), 1120, 800, "#fff")), 280, 200));

    const banner = readFileSync(join(root, "branding/Procerion-Ladder.svg"), "utf8");
    const onLight = banner.replace(/#faf5eb/gi, "#1c242d").replace(/#91a8bc/gi, "#5f7486");
    writeFileSync(join(root, "branding/Procerion-Ladder-on-light.svg"), onLight);
    // Tight around the drawing, without a background: what is drawn on black and on white tells
    // the coverage of each pixel.
    for (const [name, svg] of [["dark", banner], ["light", onLight]]) {
        const tight = svg.replace(/viewBox="[^"]*"/, 'viewBox="0 0 690 140"');
        const black = shot(tight, 1380, 280, "#000");
        const white = shot(tight, 1380, 280, "#fff");
        const { width, height } = black;
        const rgba = Buffer.alloc(width * height * 4);
        for (let i = 0; i < width * height; i++) {
            const from = i * black.channels;
            const alpha = 255 - (white.pixels[from + 2] - black.pixels[from + 2]);
            for (let c = 0; c < 3 && alpha > 0; c++) rgba[i * 4 + c] = Math.min(255, Math.round((black.pixels[from + c] * 255) / alpha));
            rgba[i * 4 + 3] = alpha;
        }
        writeFileSync(join(root, `crates/studio/assets/banner-${name}.png`), encode(width, height, rgba));
    }
    // GitHub's picture for a shared link: 1280 × 640.
    const inner = banner.slice(banner.indexOf(">", banner.indexOf("<svg")) + 1, banner.lastIndexOf("</svg>"));
    const social = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-115 -160 920 460"><rect x="-115" y="-160" width="920" height="460" fill="#0e1319"/>${inner}</svg>`;
    const picture = shot(social, 1280, 640, "#0e1319");
    const rgba = Buffer.alloc(1280 * 640 * 4, 255);
    for (let i = 0; i < 1280 * 640; i++) picture.pixels.copy(rgba, i * 4, i * picture.channels, i * picture.channels + 3);
    writeFileSync(join(root, "branding/social-preview.png"), encode(1280, 640, rgba));
    // The profile picture of the organisation: the logo on the dark of the banner, 1024 × 1024.
    const path = logo.slice(logo.indexOf(">") + 1, logo.lastIndexOf("</svg>"));
    const profile = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-52.5 -80.5 300 300"><rect x="-53" y="-81" width="301" height="301" fill="#0e1319"/>${path}</svg>`;
    const square1024 = shot(profile, 1024, 1024, "#0e1319");
    const filled = Buffer.alloc(1024 * 1024 * 4, 255);
    for (let i = 0; i < 1024 * 1024; i++) square1024.pixels.copy(filled, i * 4, i * square1024.channels, i * square1024.channels + 3);
    writeFileSync(join(root, "branding/profile-picture.png"), encode(1024, 1024, filled));
    console.log(`Icon with ${SIZES.join(", ")} px, mark, banners and social preview written`);
} finally {
    rmSync(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
