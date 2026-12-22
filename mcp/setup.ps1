<#
  One-time setup for the RapidRAW MCP connector.

  - Creates %APPDATA%\RapidRAW-MCP\config.json with a private random secret and the folders the
    agent may use. RapidRAW and the MCP server both read it, so no environment variables and no
    secrets in any client configuration.

  Examples:
    .\setup.ps1 -Roots 'C:\Users\me\Pictures\RapidRAW-MCP'
#>
param(
    [string[]]$Roots = @(),
    [string]$McpExe = (Join-Path $PSScriptRoot 'target\release\rapidraw-mcp.exe')
)
$ErrorActionPreference = 'Stop'

$dir = Join-Path $env:APPDATA 'RapidRAW-MCP'
New-Item -ItemType Directory -Force $dir | Out-Null
$file = Join-Path $dir 'config.json'
$config = if (Test-Path $file) { Get-Content $file -Raw | ConvertFrom-Json } else { [pscustomobject]@{} }

if (-not $config.secret -or $config.secret.Length -lt 32) {
    $bytes = New-Object byte[] 32
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
    $config | Add-Member -Force -MemberType NoteProperty -Name secret -Value (($bytes | ForEach-Object { $_.ToString('x2') }) -join '')
}

$existing = @($config.roots | Where-Object { $_ })
$wanted = @()
foreach ($root in $Roots) {
    New-Item -ItemType Directory -Force $root | Out-Null
    $wanted += (Resolve-Path $root).Path
}
$all = @($existing + $wanted | Select-Object -Unique)
$config | Add-Member -Force -MemberType NoteProperty -Name roots -Value ([string[]]$all)

[IO.File]::WriteAllText($file, ($config | ConvertTo-Json), (New-Object Text.UTF8Encoding($false)))
icacls $file /inheritance:r /grant:r "$($env:USERNAME):(R,W)" | Out-Null
Write-Host "Config: $file"
Write-Host ("Allowed folders: " + ($all -join '; '))
if ($all.Count -eq 0) { Write-Warning 'No folders yet: rerun with -Roots <folder> so the bridge can start.' }

Write-Host "MCP server command: $McpExe"
