#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, chmodSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { arch, homedir, platform } from "node:os";
import { join } from "node:path";

const REPO = "ZeroSkere/orbiter";
const DRY_RUN = process.argv.includes("--dry-run");
const FORCE_CODEX = process.argv.includes("--codex");
const FORCE_OPENCODE = process.argv.includes("--opencode");

async function download(url) {
  const res = await fetch(url, { redirect: "follow" });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status} downloading ${url}`);
  }
  return Buffer.from(await res.arrayBuffer());
}

async function main() {
  const os = platform();
  const cpu = arch();
  let assetName;
  let exeName;
  if (os === "win32") {
    assetName = "orbiter-windows-x64.exe";
    exeName = "orbiter.exe";
  } else if (os === "darwin") {
    assetName = cpu === "arm64" ? "orbiter-macos-arm64" : "orbiter-macos-x64";
    exeName = "orbiter";
  } else if (os === "linux") {
    assetName = "orbiter-linux-x64";
    exeName = "orbiter";
  } else {
    console.error(`Unsupported OS: ${os}`);
    process.exit(1);
  }

  const pluginDir = join(homedir(), ".gemini", "config", "plugins", "orbiter");
  const binDir = join(pluginDir, "bin");
  const skillDir = join(pluginDir, "skills", "orbiter");
  const exePath = join(binDir, exeName);
  const exePosix = exePath.replace(/\\/g, "/");

  const codexDir = join(homedir(), ".codex");
  const codexCfg = join(codexDir, "config.toml");

  const openCodeDir = join(homedir(), ".config", "opencode");
  const openCodeCfg = join(openCodeDir, "opencode.json");

  console.log(`\n  ORBITER - Installing Native Rust Computer-Use MCP Engine (${os}/${cpu})...\n`);

  if (DRY_RUN) {
    console.log(`  [dry-run] Antigravity plugin dir: ${pluginDir}`);
    console.log(`  [dry-run] Codex config path:      ${codexCfg} (configure=${FORCE_CODEX || existsSync(codexDir)})`);
    console.log(`  [dry-run] OpenCode config path:   ${openCodeCfg} (configure=${FORCE_OPENCODE || existsSync(openCodeDir)})`);
    console.log(`  [dry-run] Would download latest ${assetName} from github.com/${REPO}`);
    return;
  }

  mkdirSync(binDir, { recursive: true });
  mkdirSync(skillDir, { recursive: true });

  const releaseUrl = `https://github.com/${REPO}/releases/latest/download/${assetName}`;
  const rawBase = `https://raw.githubusercontent.com/${REPO}/main/antigravity-plugin`;

  console.log(`  [1/6] Downloading latest ${assetName}...`);
  const exeBuf = await download(releaseUrl);
  // Verify SHA-256 against SHA256SUMS.txt when available
  try {
    const sumsRes = await fetch(`https://github.com/${REPO}/releases/latest/download/SHA256SUMS.txt`, { redirect: "follow" });
    if (sumsRes.ok) {
      const sumsTxt = await sumsRes.text();
      const line = sumsTxt.split(/\r?\n/).find((l) => l.includes(assetName));
      if (line) {
        const expected = line.trim().split(/\s+/)[0].toLowerCase();
        const actual = createHash("sha256").update(exeBuf).digest("hex").toLowerCase();
        if (actual !== expected) {
          throw new Error(`SHA-256 mismatch for ${assetName}: expected ${expected}, got ${actual}`);
        }
        console.log(`        SHA-256 verified: ${actual.slice(0, 16)}...`);
      }
    }
  } catch (e) {
    if (String(e.message || "").includes("SHA-256 mismatch")) throw e;
  }
  const oldExe = `${exePath}.old`;
  if (existsSync(oldExe)) {
    try { rmSync(oldExe, { force: true }); } catch {}
  }
  if (existsSync(exePath)) {
    try {
      rmSync(exePath, { force: true });
    } catch {
      renameSync(exePath, oldExe);
    }
  }
  writeFileSync(exePath, exeBuf);
  if (os !== "win32") {
    chmodSync(exePath, 0o755);
  }

  console.log("  [2/6] Downloading Antigravity plugin manifest & skill...");
  writeFileSync(join(pluginDir, "plugin.json"), await download(`${rawBase}/plugin.json`));
  writeFileSync(join(skillDir, "SKILL.md"), await download(`${rawBase}/skills/orbiter/SKILL.md`));

  console.log("  [3/6] Writing Antigravity mcp_config.json...");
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
    console.log("  [4/6] Configuring OpenAI Codex CLI (~/.codex/config.toml)...");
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
    console.log("  [4/6] Codex CLI not detected (optional: pass --codex)");
  }

  if (FORCE_OPENCODE || existsSync(openCodeDir)) {
    console.log("  [5/6] Configuring OpenCode (~/.config/opencode/opencode.json)...");
    mkdirSync(openCodeDir, { recursive: true });
    let cfg = { $schema: "https://opencode.ai/config.json" };
    if (existsSync(openCodeCfg)) {
      try {
        cfg = JSON.parse(readFileSync(openCodeCfg, "utf8"));
      } catch {
        // Keep fresh config if existing file isn't valid JSON
      }
    }
    if (!cfg.mcp || typeof cfg.mcp !== "object") {
      cfg.mcp = {};
    }
    cfg.mcp.orbiter = {
      type: "local",
      command: [exePosix, "mcp", "--max-width", "1280"],
      enabled: true,
    };
    writeFileSync(openCodeCfg, JSON.stringify(cfg, null, 2) + "\n");
    console.log(`        Registered mcp.orbiter in ${openCodeCfg}`);
  } else {
    console.log("  [5/6] OpenCode not detected (optional: pass --opencode)");
  }

  console.log("  [6/6] Running orbiter doctor...\n");
  execFileSync(exePath, ["doctor"], { stdio: "inherit" });

  console.log(`\n  Orbiter installed in ${pluginDir}`);
  console.log("  Antigravity (recommended): Open a new chat or reload MCP Servers.");
  console.log("  OpenAI Codex CLI:          Run 'codex' and ask it to use Orbiter tools.");
  console.log("  OpenCode:                  Run 'opencode' and ask it to use Orbiter tools.\n");
}

main().catch((err) => {
  console.error("Install failed:", err.message);
  process.exit(1);
});
