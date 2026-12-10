#!/usr/bin/env node

const { spawnSync } = require("node:child_process");

// Keep this mapping in sync with release-targets.json: every native release
// target has exactly one platform package that carries its binary.
const packages = {
  "linux-x64": "@yorha-agents/enva-linux-x64",
  "linux-arm64": "@yorha-agents/enva-linux-arm64",
  "darwin-x64": "@yorha-agents/enva-darwin-x64",
  "darwin-arm64": "@yorha-agents/enva-darwin-arm64",
  "win32-x64": "@yorha-agents/enva-win32-x64",
  "win32-arm64": "@yorha-agents/enva-win32-arm64",
};

const key = `${process.platform}-${process.arch}`;
const packageName = packages[key];

if (!packageName) {
  console.error(`@yorha-agents/enva does not support ${key}.`);
  console.error("Supported platforms: Linux x64/arm64, macOS x64/arm64, Windows x64/arm64.");
  process.exit(1);
}

const binaryName = process.platform === "win32" ? "enva.exe" : "enva";

let binary;
try {
  binary = require.resolve(`${packageName}/bin/${binaryName}`);
} catch {
  console.error(`The native package ${packageName} is not installed for ${key}.`);
  console.error("Try reinstalling @yorha-agents/enva on a supported platform.");
  process.exit(1);
}

const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
if (result.error) {
  console.error(`Failed to start Enva: ${result.error.message}`);
  process.exit(1);
}
process.exit(result.status === null ? 1 : result.status);
