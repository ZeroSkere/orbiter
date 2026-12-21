# Orbiter one-line installer for Windows x64
# Native Rust computer-use MCP engine (Antigravity, OpenAI Codex CLI, OpenCode)

if ($env:ORBITER_INSTALLING -eq "1") { return }
$env:ORBITER_INSTALLING = "1"

try {
    $ErrorActionPreference = "Stop"
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

    $Utf8NoBom = New-Object System.Text.UTF8Encoding $false
    $Repo = "ZeroSkere/orbiter"
    $PluginDir = Join-Path $env:USERPROFILE ".gemini\config\plugins\orbiter"
    $BinDir = Join-Path $PluginDir "bin"
    $SkillDir = Join-Path $PluginDir "skills\orbiter"
    $ExePath = Join-Path $BinDir "orbiter.exe"
    $ExePosix = $ExePath.Replace("\", "/")

    Write-Host "`n  ORBITER - Installing Native Rust Computer-Use MCP Engine..." -ForegroundColor DarkYellow

    # Stop running orbiter MCP process if upgrading
    Get-Process -Name "orbiter" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 250

    New-Item -ItemType Directory -Force -Path $BinDir, $SkillDir | Out-Null

    # Safely move aside locked binary if still held by a host process
    $OldExe = "$ExePath.old"
    if (Test-Path $OldExe) { Remove-Item $OldExe -Force -ErrorAction SilentlyContinue }
    if (Test-Path $ExePath) {
        try {
            Remove-Item $ExePath -Force -ErrorAction Stop
        } catch {
            Move-Item $ExePath $OldExe -Force
        }
    }

    $ReleaseUrl = "https://github.com/$Repo/releases/latest/download/orbiter-windows-x64.exe"
    $ChecksumsUrl = "https://github.com/$Repo/releases/latest/download/SHA256SUMS.txt"
    $RawBase = "https://raw.githubusercontent.com/$Repo/main/antigravity-plugin"

    Write-Host "  [1/6] Downloading latest orbiter-windows-x64.exe..." -ForegroundColor Gray
    Invoke-WebRequest -Uri $ReleaseUrl -OutFile $ExePath -UseBasicParsing

    # Verify SHA-256 integrity against SHA256SUMS.txt when published in release
    try {
        $Sums = (Invoke-WebRequest -Uri $ChecksumsUrl -UseBasicParsing).Content
        $Match = ($Sums -split "`n") | Where-Object { $_ -match "orbiter-windows-x64\.exe" } | Select-Object -First 1
        if ($Match) {
            $Expected = ($Match.Trim() -split "\s+")[0].ToLower()
            $Actual = (Get-FileHash -Path $ExePath -Algorithm SHA256).Hash.ToLower()
            if ($Actual -ne $Expected) {
                Remove-Item $ExePath -Force -ErrorAction SilentlyContinue
                throw "SHA-256 mismatch! Expected $Expected, got $Actual"
            }
            Write-Host "        SHA-256 verified: $($Actual.Substring(0, 16))..." -ForegroundColor Green
        }
    } catch {
        if ($_.Exception.Message -like "SHA-256 mismatch*") { throw }
    }

    Write-Host "  [2/6] Downloading Antigravity plugin manifest & skill..." -ForegroundColor Gray
    Invoke-WebRequest -Uri "$RawBase/plugin.json" -OutFile (Join-Path $PluginDir "plugin.json") -UseBasicParsing
    Invoke-WebRequest -Uri "$RawBase/skills/orbiter/SKILL.md" -OutFile (Join-Path $SkillDir "SKILL.md") -UseBasicParsing

    Write-Host "  [3/6] Configuring Antigravity MCP (mcp_config.json)..." -ForegroundColor Gray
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
    [System.IO.File]::WriteAllText((Join-Path $PluginDir "mcp_config.json"), "$McpJson`n", $Utf8NoBom)

    # Auto-configure OpenAI Codex CLI if ~/.codex exists or codex is installed
    $CodexDir = Join-Path $env:USERPROFILE ".codex"
    $HasCodex = (Test-Path $CodexDir) -or [bool](Get-Command codex -ErrorAction SilentlyContinue)
    if ($HasCodex) {
        Write-Host "  [4/6] OpenAI Codex CLI detected - registering [mcp_servers.orbiter]..." -ForegroundColor Gray
        New-Item -ItemType Directory -Force -Path $CodexDir | Out-Null
        $CodexCfg = Join-Path $CodexDir "config.toml"
        $Existing = if (Test-Path $CodexCfg) { [System.IO.File]::ReadAllText($CodexCfg) } else { "" }
        if ($Existing -notmatch "\[mcp_servers\.orbiter\]") {
            $TomlBlock = "`n[mcp_servers.orbiter]`ncommand = `"$ExePosix`"`nargs = [`"mcp`", `"--max-width`", `"1280`"]`n"
            [System.IO.File]::WriteAllText($CodexCfg, ($Existing + $TomlBlock), $Utf8NoBom)
            Write-Host "        Added [mcp_servers.orbiter] to $CodexCfg" -ForegroundColor Green
        } else {
            Write-Host "        [mcp_servers.orbiter] already present in $CodexCfg" -ForegroundColor Gray
        }
    } else {
        Write-Host "  [4/6] Codex CLI not detected (optional: npx -y github:ZeroSkere/orbiter --codex)" -ForegroundColor DarkGray
    }

    # Auto-configure OpenCode if ~/.config/opencode exists or opencode is installed
    $OpenCodeDir = Join-Path $env:USERPROFILE ".config\opencode"
    $HasOpenCode = (Test-Path $OpenCodeDir) -or [bool](Get-Command opencode -ErrorAction SilentlyContinue)
    if ($HasOpenCode) {
        Write-Host "  [5/6] OpenCode detected - registering mcp.orbiter in ~/.config/opencode/opencode.json..." -ForegroundColor Gray
        New-Item -ItemType Directory -Force -Path $OpenCodeDir | Out-Null
        $OcCfgPath = Join-Path $OpenCodeDir "opencode.json"
        $OcObj = if (Test-Path $OcCfgPath) {
            try {
                [System.IO.File]::ReadAllText($OcCfgPath) | ConvertFrom-Json
            } catch {
                [PSCustomObject]@{ '$schema' = "https://opencode.ai/config.json" }
            }
        } else {
            [PSCustomObject]@{ '$schema' = "https://opencode.ai/config.json" }
        }
        if (-not ($OcObj.PSObject.Properties.Name -contains "mcp")) {
            $OcObj | Add-Member -NotePropertyName "mcp" -NotePropertyValue ([PSCustomObject]@{})
        }
        $OrbiterOc = [PSCustomObject]@{
            type    = "local"
            command = @($ExePosix, "mcp", "--max-width", "1280")
            enabled = $true
        }
        $OcObj.mcp | Add-Member -NotePropertyName "orbiter" -NotePropertyValue $OrbiterOc -Force
        $OcJson = ($OcObj | ConvertTo-Json -Depth 10) + "`n"
        [System.IO.File]::WriteAllText($OcCfgPath, $OcJson, $Utf8NoBom)
        Write-Host "        Registered mcp.orbiter in $OcCfgPath" -ForegroundColor Green
    } else {
        Write-Host "  [5/6] OpenCode not detected (optional: npx -y github:ZeroSkere/orbiter --opencode)" -ForegroundColor DarkGray
    }

    Write-Host "  [6/6] Running orbiter doctor..." -ForegroundColor Gray
    & $ExePath doctor

    Write-Host "`n  Orbiter installed in $PluginDir" -ForegroundColor Green
    Write-Host "  Antigravity (recommended): Open a new chat or reload MCP Servers." -ForegroundColor Cyan
    Write-Host "  OpenAI Codex CLI:          Run 'codex' and ask it to use Orbiter tools." -ForegroundColor Cyan
    Write-Host "  OpenCode:                  Run 'opencode' and ask it to use Orbiter tools.`n" -ForegroundColor Cyan
} finally {
    Remove-Item Env:ORBITER_INSTALLING -ErrorAction SilentlyContinue
}
