#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir, platform } from "node:os";
import { join } from "node:path";

const REPO = "ZeroSkere/orbiter";
const DRY_RUN = process.argv.includes("--dry-run");

async function download(url) {
  const res = await fetch(url, { redirect: "follow" });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status} downloading ${url}`);
  }
  return Buffer.from(await res.arrayBuffer());
}

async function main() {
  if (platform() !== "win32") {
    console.error("Orbiter currently supports Windows x64 (DXGI + UI Automation).");
    process.exit(1);
  }

  const pluginDir = join(homedir(), ".gemini", "config", "plugins", "orbiter");
  const binDir = join(pluginDir, "bin");
  const skillDir = join(pluginDir, "skills", "orbiter");
  const exePath = join(binDir, "orbiter.exe");

  console.log("\n  ORBITER — Installing Antigravity MCP Plugin...\n");

  if (DRY_RUN) {
    console.log(`  [dry-run] Target plugin dir: ${pluginDir}`);
    console.log(`  [dry-run] Would download latest orbiter-windows-x64.exe from github.com/${REPO}`);
    return;
  }

  mkdirSync(binDir, { recursive: true });
  mkdirSync(skillDir, { recursive: true });

  const releaseUrl = `https://github.com/${REPO}/releases/latest/download/orbiter-windows-x64.exe`;
  const rawBase = `https://raw.githubusercontent.com/${REPO}/main/antigravity-plugin`;

  console.log("  [1/4] Downloading latest orbiter-windows-x64.exe...");
  writeFileSync(exePath, await download(releaseUrl));

  console.log("  [2/4] Downloading Antigravity plugin manifest & skill...");
  writeFileSync(join(pluginDir, "plugin.json"), await download(`${rawBase}/plugin.json`));
  writeFileSync(join(skillDir, "SKILL.md"), await download(`${rawBase}/skills/orbiter/SKILL.md`));

  console.log("  [3/4] Writing mcp_config.json...");
  const mcpConfig = {
    mcpServers: {
      orbiter: {
        command: exePath.replace(/\\/g, "/"),
        args: ["mcp", "--max-width", "1280"],
      },
    },
  };
  writeFileSync(join(pluginDir, "mcp_config.json"), JSON.stringify(mcpConfig, null, 2) + "\n");

  console.log("  [4/4] Running orbiter doctor...\n");
  execFileSync(exePath, ["doctor"], { stdio: "inherit" });

  console.log(`\n  Orbiter installed in ${pluginDir}`);
  console.log("  Next step: Open a new chat or reload MCP Servers in Antigravity.\n");
}

main().catch((err) => {
  console.error("Install failed:", err.message);
  process.exit(1);
});
