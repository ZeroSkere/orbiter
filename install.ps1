<#
.SYNOPSIS
  One-line installer for Orbiter (native Rust computer-use MCP engine, optimized for Antigravity + compatible with OpenAI Codex CLI).
.EXAMPLE
  irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
#>
$ErrorActionPreference = "Stop"

$Repo = "ZeroSkere/orbiter"
$PluginDir = Join-Path $env:USERPROFILE ".gemini\config\plugins\orbiter"
$BinDir = Join-Path $PluginDir "bin"
$SkillDir = Join-Path $PluginDir "skills\orbiter"
$ExePath = Join-Path $BinDir "orbiter.exe"

Write-Host "`n  ORBITER — Installing Native Rust Computer-Use MCP Engine..." -ForegroundColor DarkYellow

# Stop running orbiter MCP process if upgrading
Get-Process -Name "orbiter" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 250

New-Item -ItemType Directory -Force -Path $BinDir, $SkillDir | Out-Null

$ReleaseUrl = "https://github.com/$Repo/releases/latest/download/orbiter-windows-x64.exe"
$RawBase = "https://raw.githubusercontent.com/$Repo/main/antigravity-plugin"

Write-Host "  [1/5] Downloading latest orbiter-windows-x64.exe..." -ForegroundColor Gray
Invoke-WebRequest -Uri $ReleaseUrl -OutFile $ExePath -UseBasicParsing

Write-Host "  [2/5] Downloading Antigravity plugin manifest & skill..." -ForegroundColor Gray
Invoke-WebRequest -Uri "$RawBase/plugin.json" -OutFile (Join-Path $PluginDir "plugin.json") -UseBasicParsing
Invoke-WebRequest -Uri "$RawBase/skills/orbiter/SKILL.md" -OutFile (Join-Path $SkillDir "SKILL.md") -UseBasicParsing

Write-Host "  [3/5] Configuring Antigravity MCP (mcp_config.json)..." -ForegroundColor Gray
$ExePosix = $ExePath.Replace("\", "/")
$McpJson = @"
{
  "mcpServers": {
    "orbiter": {
      "command": "$ExePosix",
      "args": ["mcp", "--max-width", "1280"]
    }
  }
}
"@
Set-Content -Path (Join-Path $PluginDir "mcp_config.json") -Value $McpJson -Encoding UTF8

# Auto-configure OpenAI Codex CLI if ~/.codex exists or codex command is installed
$CodexDir = Join-Path $env:USERPROFILE ".codex"
$HasCodex = (Test-Path $CodexDir) -or [bool](Get-Command codex -ErrorAction SilentlyContinue)
if ($HasCodex) {
    Write-Host "  [4/5] OpenAI Codex CLI detected — registering [mcp_servers.orbiter] in ~/.codex/config.toml..." -ForegroundColor Gray
    New-Item -ItemType Directory -Force -Path $CodexDir | Out-Null
    $CodexCfg = Join-Path $CodexDir "config.toml"
    $Existing = if (Test-Path $CodexCfg) { Get-Content $CodexCfg -Raw } else { "" }
    if ($Existing -notmatch "\[mcp_servers\.orbiter\]") {
        $TomlBlock = @"

[mcp_servers.orbiter]
command = "$ExePosix"
args = ["mcp", "--max-width", "1280"]
"@
        Add-Content -Path $CodexCfg -Value $TomlBlock -Encoding UTF8
        Write-Host "        Added [mcp_servers.orbiter] to $CodexCfg" -ForegroundColor Green
    } else {
        Write-Host "        [mcp_servers.orbiter] already configured in $CodexCfg" -ForegroundColor Gray
    }
} else {
    Write-Host "  [4/5] Codex CLI not detected (optional: run 'codex mcp add orbiter -- $ExePosix mcp')" -ForegroundColor DarkGray
}

Write-Host "  [5/5] Running orbiter doctor..." -ForegroundColor Gray
& $ExePath doctor

Write-Host "`n  Orbiter installed in $PluginDir" -ForegroundColor Green
Write-Host "  Antigravity (recommended): Open a new chat or reload MCP Servers." -ForegroundColor Cyan
Write-Host "  OpenAI Codex CLI:          Run 'codex' and ask it to use Orbiter tools.`n" -ForegroundColor Cyan
