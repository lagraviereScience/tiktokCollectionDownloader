#!/usr/bin/env node
// Verifies that Cargo.toml, frontend/package.json, and (optionally) a release
// git tag agree on the exact semantic version.

import fs from "node:fs";

const cargoToml = fs.readFileSync("Cargo.toml", "utf8");
const cargoMatch = cargoToml.match(/^\[package\][\s\S]*?^version\s*=\s*"([^"]+)"/m);
if (!cargoMatch) {
  console.error("Could not find [package] version in Cargo.toml");
  process.exit(1);
}
const cargoVersion = cargoMatch[1];

const semverRe = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;
if (!semverRe.test(cargoVersion)) {
  console.error(`Cargo.toml version '${cargoVersion}' is not valid semver (X.Y.Z or X.Y.Z-prerelease)`);
  process.exit(1);
}

const pkg = JSON.parse(fs.readFileSync("frontend/package.json", "utf8"));
if (pkg.version !== cargoVersion) {
  console.error(`Version mismatch: Cargo.toml=${cargoVersion}, frontend/package.json=${pkg.version}`);
  process.exit(1);
}

const tagArg = process.argv[2];
if (tagArg) {
  const normalized = tagArg.startsWith("v") ? tagArg.slice(1) : tagArg;
  if (normalized !== cargoVersion) {
    console.error(`Version mismatch: tag=${tagArg} (${normalized}), Cargo.toml=${cargoVersion}`);
    process.exit(1);
  }
  console.log(`Version check PASSED: tag=${tagArg}, Cargo.toml=${cargoVersion}, frontend/package.json=${pkg.version}`);
} else {
  console.log(`Version check PASSED: Cargo.toml=${cargoVersion}, frontend/package.json=${pkg.version}`);
}
