<#
.SYNOPSIS
  One-line installer for Orbiter (native Rust computer-use MCP plugin for Antigravity).
.EXAMPLE
  irm https://raw.githubusercontent.com/ZeroSkere/orbiter/main/install.ps1 | iex
#>
$ErrorActionPreference = "Stop"

$Repo = "ZeroSkere/orbiter"
$PluginDir = Join-Path $env:USERPROFILE ".gemini\config\plugins\orbiter"
$BinDir = Join-Path $PluginDir "bin"
$SkillDir = Join-Path $PluginDir "skills\orbiter"
$ExePath = Join-Path $BinDir "orbiter.exe"

Write-Host "`n  ORBITER — Installing Antigravity MCP Plugin..." -ForegroundColor DarkYellow

# Stop running orbiter MCP process if upgrading
Get-Process -Name "orbiter" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 250

New-Item -ItemType Directory -Force -Path $BinDir, $SkillDir | Out-Null

$ReleaseUrl = "https://github.com/$Repo/releases/latest/download/orbiter-windows-x64.exe"
$RawBase = "https://raw.githubusercontent.com/$Repo/main/antigravity-plugin"

Write-Host "  [1/4] Downloading latest orbiter-windows-x64.exe..." -ForegroundColor Gray
Invoke-WebRequest -Uri $ReleaseUrl -OutFile $ExePath -UseBasicParsing

Write-Host "  [2/4] Downloading Antigravity plugin manifest & skill..." -ForegroundColor Gray
Invoke-WebRequest -Uri "$RawBase/plugin.json" -OutFile (Join-Path $PluginDir "plugin.json") -UseBasicParsing
Invoke-WebRequest -Uri "$RawBase/skills/orbiter/SKILL.md" -OutFile (Join-Path $SkillDir "SKILL.md") -UseBasicParsing

Write-Host "  [3/4] Writing mcp_config.json..." -ForegroundColor Gray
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

Write-Host "  [4/4] Running orbiter doctor..." -ForegroundColor Gray
& $ExePath doctor

Write-Host "`n  Orbiter installed in $PluginDir" -ForegroundColor Green
Write-Host "  Next step: Open a new chat or reload MCP Servers in Antigravity (Additional Options (...) > MCP Servers).`n" -ForegroundColor Cyan
