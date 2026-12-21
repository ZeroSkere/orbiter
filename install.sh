#!/usr/bin/env bash
set -euo pipefail

REPO="ZeroSkere/orbiter"
OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
ARCH="$(uname -m)"

case "$OS" in
  darwin)
    if [ "$ARCH" = "arm64" ]; then
      ASSET="orbiter-macos-arm64"
    else
      ASSET="orbiter-macos-x64"
    fi
    ;;
  linux)
    ASSET="orbiter-linux-x64"
    ;;
  *)
    echo "Unsupported OS: $OS (use install.ps1 on Windows)"
    exit 1
    ;;
esac

PLUGIN_DIR="$HOME/.gemini/config/plugins/orbiter"
BIN_DIR="$PLUGIN_DIR/bin"
SKILL_DIR="$PLUGIN_DIR/skills/orbiter"
BIN_PATH="$BIN_DIR/orbiter"
RAW_BASE="https://raw.githubusercontent.com/$REPO/main/antigravity-plugin"
RELEASE_URL="https://github.com/$REPO/releases/latest/download/$ASSET"

echo ""
echo "  ORBITER - Installing Native Rust Computer-Use MCP Engine ($OS/$ARCH)..."
mkdir -p "$BIN_DIR" "$SKILL_DIR"

echo "  [1/6] Downloading $ASSET (or building from source if unavailable)..."
if curl -fsSL "$RELEASE_URL" -o "$BIN_PATH" 2>/dev/null; then
  chmod +x "$BIN_PATH"
  SUMS_URL="https://github.com/$REPO/releases/latest/download/SHA256SUMS.txt"
  if SUMS_TXT="$(curl -fsSL "$SUMS_URL" 2>/dev/null)"; then
    EXPECTED="$(printf '%s\n' "$SUMS_TXT" | awk -v f="$ASSET" '$2 == f || $2 == "*"f {print tolower($1); exit}')"
    if [ -n "$EXPECTED" ]; then
      if command -v sha256sum >/dev/null 2>&1; then
        ACTUAL="$(sha256sum "$BIN_PATH" | awk '{print tolower($1)}')"
      elif command -v shasum >/dev/null 2>&1; then
        ACTUAL="$(shasum -a 256 "$BIN_PATH" | awk '{print tolower($1)}')"
      else
        ACTUAL=""
      fi
      if [ -n "$ACTUAL" ] && [ "$ACTUAL" != "$EXPECTED" ]; then
        rm -f "$BIN_PATH"
        echo "Error: SHA-256 mismatch! Expected $EXPECTED, got $ACTUAL"
        exit 1
      fi
      [ -n "$ACTUAL" ] && echo "        SHA-256 verified: ${ACTUAL:0:16}..."
    fi
  fi
elif command -v cargo >/dev/null 2>&1; then
  echo "        Prebuilt binary not published yet for $ASSET — building via cargo..."
  TMP_DIR="$(mktemp -d)"
  git clone --depth 1 "https://github.com/$REPO.git" "$TMP_DIR/orbiter"
  (cd "$TMP_DIR/orbiter" && cargo build --release)
  cp "$TMP_DIR/orbiter/target/release/orbiter" "$BIN_PATH"
  chmod +x "$BIN_PATH"
  rm -rf "$TMP_DIR"
else
  echo "Error: Could not download $ASSET and 'cargo' is not installed. Install Rust via https://rustup.rs and re-run."
  exit 1
fi

echo "  [2/6] Downloading Antigravity plugin manifest & skill..."
curl -fsSL "$RAW_BASE/plugin.json" -o "$PLUGIN_DIR/plugin.json"
curl -fsSL "$RAW_BASE/skills/orbiter/SKILL.md" -o "$SKILL_DIR/SKILL.md"

echo "  [3/6] Configuring Antigravity MCP (mcp_config.json)..."
cat > "$PLUGIN_DIR/mcp_config.json" <<EOF
{
  "mcpServers": {
    "orbiter": {
      "command": "$BIN_PATH",
      "args": ["mcp", "--max-width", "1280"]
    }
  }
}
EOF

# Auto-configure OpenAI Codex CLI if ~/.codex or codex exists
CODEX_DIR="$HOME/.codex"
if [ -d "$CODEX_DIR" ] || command -v codex >/dev/null 2>&1; then
  echo "  [4/6] OpenAI Codex CLI detected - registering [mcp_servers.orbiter]..."
  mkdir -p "$CODEX_DIR"
  CODEX_CFG="$CODEX_DIR/config.toml"
  touch "$CODEX_CFG"
  if ! grep -q '\[mcp_servers\.orbiter\]' "$CODEX_CFG"; then
    cat >> "$CODEX_CFG" <<EOF

[mcp_servers.orbiter]
command = "$BIN_PATH"
args = ["mcp", "--max-width", "1280"]
EOF
  fi
else
  echo "  [4/6] Codex CLI not detected (optional: npx -y github:$REPO --codex)"
fi

# Auto-configure OpenCode if ~/.config/opencode or opencode exists
OC_DIR="$HOME/.config/opencode"
if [ -d "$OC_DIR" ] || command -v opencode >/dev/null 2>&1; then
  echo "  [5/6] OpenCode detected - registering mcp.orbiter..."
  mkdir -p "$OC_DIR"
  OC_CFG="$OC_DIR/opencode.json"
  if command -v node >/dev/null 2>&1; then
    OC_CFG="$OC_CFG" BIN_PATH="$BIN_PATH" node -e '
      const fs = require("fs");
      const p = process.env.OC_CFG;
      const bin = process.env.BIN_PATH;
      let cfg = { $schema: "https://opencode.ai/config.json" };
      if (fs.existsSync(p)) { try { cfg = JSON.parse(fs.readFileSync(p, "utf8")); } catch {} }
      cfg.mcp = cfg.mcp || {};
      cfg.mcp.orbiter = { type: "local", command: [bin, "mcp", "--max-width", "1280"], enabled: true };
      fs.writeFileSync(p, JSON.stringify(cfg, null, 2) + "\n");
    '
  fi
else
  echo "  [5/6] OpenCode not detected (optional: npx -y github:$REPO --opencode)"
fi

echo "  [6/6] Running orbiter doctor..."
"$BIN_PATH" doctor || true

echo ""
echo "  Orbiter installed in $PLUGIN_DIR"
echo "  Antigravity (recommended): Open a new chat or reload MCP Servers."
echo "  OpenAI Codex CLI:          Run 'codex' and ask it to use Orbiter tools."
echo "  OpenCode:                  Run 'opencode' and ask it to use Orbiter tools."
echo ""
