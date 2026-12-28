#!/usr/bin/env node
// Automated offline-purity and syntax checks for LocalApp (`offline-viewer/`).
// Ensures no accidental external CDNs, remote fonts, analytics, or network calls
// are introduced into the self-contained ZIP archive viewer.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const root = path.resolve(process.cwd(), "offline-viewer");
const requiredFiles = [
  "index.html",
  "assets/css/app.css",
  "assets/js/app.js",
  "assets/js/authors.js",
  "assets/js/stats.js",
  "assets/js/linktree_stats.js",
  "assets/js/theme.js",
];

const errors = [];

for (const rel of requiredFiles) {
  const full = path.join(root, rel);
  if (!fs.existsSync(full)) {
    errors.push(`Missing required offline viewer file: offline-viewer/${rel}`);
  }
}

// 1. Validate JS syntax for every script under offline-viewer/assets/js/
const jsDir = path.join(root, "assets/js");
if (fs.existsSync(jsDir)) {
  for (const name of fs.readdirSync(jsDir).sort()) {
    if (!name.endsWith(".js")) continue;
    const full = path.join(jsDir, name);
    try {
      execFileSync(process.execPath, ["--check", full], { stdio: "pipe" });
    } catch (err) {
      errors.push(`JS syntax error in offline-viewer/assets/js/${name}: ${err.stderr?.toString() || err.message}`);
    }
  }
}

// 2. Scan HTML, CSS, and JS for forbidden external resource loading or runtime network calls
const html = fs.existsSync(path.join(root, "index.html"))
  ? fs.readFileSync(path.join(root, "index.html"), "utf8")
  : "";

if (!html.includes("Content-Security-Policy")) {
  errors.push("offline-viewer/index.html is missing a Content-Security-Policy meta tag.");
}

// Forbidden HTML external resource tags (href/src pointing to http(s):// or //)
const externalHtmlAttr = /\b(?:src|href)\s*=\s*["']\s*(?:https?:)?\/\/[^"']+["']/gi;
for (const m of html.matchAll(externalHtmlAttr)) {
  errors.push(`External resource URL in offline-viewer/index.html: ${m[0]}`);
}

// Forbidden CSS @import or url(http...)
const cssPath = path.join(root, "assets/css/app.css");
if (fs.existsSync(cssPath)) {
  const css = fs.readFileSync(cssPath, "utf8");
  const cssExt = /@import\s+["']?(?:https?:)?\/\/|url\(\s*["']?(?:https?:)?\/\//gi;
  for (const m of css.matchAll(cssExt)) {
    errors.push(`External CSS resource in offline-viewer/assets/css/app.css: ${m[0]}`);
  }
}

// Forbidden JS runtime network APIs / analytics / CDNs
const forbiddenJsPatterns = [
  { name: "XMLHttpRequest", re: /\bXMLHttpRequest\b/g },
  { name: "WebSocket", re: /\bWebSocket\b/g },
  { name: "EventSource", re: /\bEventSource\b/g },
  { name: "sendBeacon", re: /\bsendBeacon\b/g },
  { name: "importScripts", re: /\bimportScripts\b/g },
  { name: "Google Fonts / analytics CDN", re: /fonts\.googleapis\.com|fonts\.gstatic\.com|googletagmanager|google-analytics|cdn\.jsdelivr\.net|unpkg\.com|cdnjs\.cloudflare\.com/gi },
];

if (fs.existsSync(jsDir)) {
  for (const name of fs.readdirSync(jsDir).sort()) {
    if (!name.endsWith(".js")) continue;
    const content = fs.readFileSync(path.join(jsDir, name), "utf8");
    for (const pat of forbiddenJsPatterns) {
      const hit = content.match(pat.re);
      if (hit) {
        errors.push(`Forbidden offline pattern (${pat.name}) in offline-viewer/assets/js/${name}: ${hit[0]}`);
      }
    }
    // Check fetch() calls strictly: allow none outside comments/strings describing CSP
    const lines = content.split(/\r?\n/);
    lines.forEach((line, idx) => {
      const trimmed = line.trim();
      if (trimmed.startsWith("//") || trimmed.startsWith("*")) return;
      if (/\bfetch\s*\(/.test(line)) {
        errors.push(`Unexpected fetch() call in offline-viewer/assets/js/${name}:${idx + 1}: ${trimmed.slice(0, 120)}`);
      }
    });
  }
}

if (errors.length > 0) {
  console.error("Offline viewer check FAILED:\n");
  for (const e of errors) console.error(`  - ${e}`);
  process.exit(1);
}

console.log(`Offline viewer check PASSED (${requiredFiles.length} required files, JS syntax & offline purity verified).`);
