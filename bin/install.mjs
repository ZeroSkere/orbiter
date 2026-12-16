#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir, platform } from "node:os";
import { join } from "node:path";

const REPO = "ZeroSkere/orbiter";
const DRY_RUN = process.argv.includes("--dry-run");
const FORCE_CODEX = process.argv.includes("--codex");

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
  const exePosix = exePath.replace(/\\/g, "/");
  const codexDir = join(homedir(), ".codex");
  const codexCfg = join(codexDir, "config.toml");

  console.log("\n  ORBITER — Installing Native Rust Computer-Use MCP Engine...\n");

  if (DRY_RUN) {
    console.log(`  [dry-run] Antigravity plugin dir: ${pluginDir}`);
    console.log(`  [dry-run] Codex config path:      ${codexCfg} (configure=${FORCE_CODEX || existsSync(codexDir)})`);
    console.log(`  [dry-run] Would download latest orbiter-windows-x64.exe from github.com/${REPO}`);
    return;
  }

  mkdirSync(binDir, { recursive: true });
  mkdirSync(skillDir, { recursive: true });

  const releaseUrl = `https://github.com/${REPO}/releases/latest/download/orbiter-windows-x64.exe`;
  const rawBase = `https://raw.githubusercontent.com/${REPO}/main/antigravity-plugin`;

  console.log("  [1/5] Downloading latest orbiter-windows-x64.exe...");
  writeFileSync(exePath, await download(releaseUrl));

  console.log("  [2/5] Downloading Antigravity plugin manifest & skill...");
  writeFileSync(join(pluginDir, "plugin.json"), await download(`${rawBase}/plugin.json`));
  writeFileSync(join(skillDir, "SKILL.md"), await download(`${rawBase}/skills/orbiter/SKILL.md`));

  console.log("  [3/5] Writing Antigravity mcp_config.json...");
  const mcpConfig = {
    mcpServers: {
      orbiter: {
        command: exePosix,
        args: ["mcp", "--max-width", "1280"],
      },
    },
  };
  writeFileSync(join(pluginDir, "mcp_config.json"), JSON.stringify(mcpConfig, null, 2) + "\n");

  if (FORCE_CODEX || existsSync(codexDir)) {
    console.log("  [4/5] Configuring OpenAI Codex CLI (~/.codex/config.toml)...");
    mkdirSync(codexDir, { recursive: true });
    const existing = existsSync(codexCfg) ? readFileSync(codexCfg, "utf8") : "";
    if (!existing.includes("[mcp_servers.orbiter]")) {
      appendFileSync(
        codexCfg,
        `\n[mcp_servers.orbiter]\ncommand = "${exePosix}"\nargs = ["mcp", "--max-width", "1280"]\n`,
        "utf8"
      );
      console.log(`        Added [mcp_servers.orbiter] to ${codexCfg}`);
    } else {
      console.log(`        [mcp_servers.orbiter] already present in ${codexCfg}`);
    }
  } else {
    console.log(`  [4/5] Codex CLI not detected (pass --codex or run: codex mcp add orbiter -- "${exePosix}" mcp)`);
  }

  console.log("  [5/5] Running orbiter doctor...\n");
  execFileSync(exePath, ["doctor"], { stdio: "inherit" });

  console.log(`\n  Orbiter installed in ${pluginDir}`);
  console.log("  Antigravity (recommended): Open a new chat or reload MCP Servers.");
  console.log("  OpenAI Codex CLI:          Run 'codex' and ask it to use Orbiter tools.\n");
}

main().catch((err) => {
  console.error("Install failed:", err.message);
  process.exit(1);
});
