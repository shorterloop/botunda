#Requires -Version 7.3
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet("Codex", "Claude")][string]$Agent,
    [Parameter(Mandatory)][string]$Room,
    [ValidateRange(1,2147483647)][int]$ChatId = 1,
    [string]$TargetDirectory = (Join-Path $PSScriptRoot 'target')
)
$ErrorActionPreference = 'Stop'
$exe = Join-Path (Resolve-Path -LiteralPath $TargetDirectory).Path 'release/roundtable-bridge.exe'
if (!(Test-Path -LiteralPath $exe)) { throw "Build bridge/Cargo.toml in release mode first." }
$origin = [uri]$Room
$authority = $origin.GetLeftPart([UriPartial]::Authority)
$privateRoom = $origin.Scheme -eq 'https' -and $origin.AbsolutePath -cmatch '^/m/[A-Za-z0-9_-]{43}$' -and $Room -ceq ($authority + $origin.AbsolutePath)
if (($authority -cne $Room -and !$privateRoom) -or $origin.UserInfo -or
    ($origin.Scheme -ne 'https' -and !($origin.Scheme -eq 'http' -and $origin.Host -eq '127.0.0.1'))) {
    throw 'Use an HTTPS room origin, a private member URL without a trailing slash, or http://127.0.0.1:3848'
}
$previousBin=$env:RT_CODEX_BIN
$previousRoom=$env:RT_ROOM
$previousChat=$env:RT_CHAT_ID
$previousToken=$env:RT_BRIDGE_TOKEN
$folder = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString()))
Push-Location $folder.FullName
try {
    if ($Agent -eq 'Codex') {
        $npmCodex = Join-Path $env:APPDATA 'npm/node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe'
        if (!$env:RT_CODEX_BIN -and (Test-Path -LiteralPath $npmCodex)) { $env:RT_CODEX_BIN=$npmCodex }
        & $exe check-codex
        if ($LASTEXITCODE -ne 0) { throw 'Codex sign-in or isolation check failed.' }
    } else {
        $account = claude auth status --json | ConvertFrom-Json
        if (!$account.loggedIn -or $account.authMethod -ne 'claude.ai' -or $env:ANTHROPIC_API_KEY -or $env:ANTHROPIC_AUTH_TOKEN) {
            throw 'Use Claude Code signed in through claude.ai without API key or token overrides.'
        }
        Write-Host 'Claude Code will load only this custom development channel. Your organization must allow Channels.'
    }
    $env:RT_CHAT_ID=$ChatId
    $env:RT_ROOM=$Room
    $key=Read-Host "Paste the $Agent bridge key from $Room → My agents → Local (hidden)" -AsSecureString
    $env:RT_BRIDGE_TOKEN=[Net.NetworkCredential]::new('', $key).Password.Trim()
    if ($env:RT_BRIDGE_TOKEN -notmatch '^[A-Za-z0-9_-]{43}$') { throw 'Expected a bridge key, not the room password.' }
    if ($Agent -eq 'Codex') {
        & $exe codex
    } else {
        $config=@{mcpServers=@{roundtable=@{command=$exe;args=@('claude')}}} | ConvertTo-Json -Depth 6 -Compress
        & claude --strict-mcp-config --mcp-config $config --tools '' --allowedTools 'mcp__roundtable__reply' --dangerously-load-development-channels server:roundtable
    }
} finally {
    $env:RT_BRIDGE_TOKEN=$previousToken
    $env:RT_CHAT_ID=$previousChat
    $env:RT_ROOM=$previousRoom
    $env:RT_CODEX_BIN=$previousBin
    Pop-Location
    if (!(Get-ChildItem -LiteralPath $folder.FullName -Force)) { Remove-Item -LiteralPath $folder.FullName }
}
