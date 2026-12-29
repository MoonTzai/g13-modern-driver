<#
.SYNOPSIS
  Push live AI Agent (Antigravity / Codex / DSH) status to the Logitech G13 LCD & RGB daemon.
.EXAMPLE
  .\scripts\notify_agent.ps1 -Source "Antigravity" -State "approval" -Title "Run WinUSB?" -Detail "Waiting user confirm"
  .\scripts\notify_agent.ps1 -Source "Codex" -State "thinking" -Title "Refactor core" -Progress 60
  .\scripts\notify_agent.ps1 -Source "DSH" -State "done" -Title "Build OK" -Progress 100
#>
param(
    [string]$Source = "Antigravity",
    [ValidateSet("idle", "thinking", "tool", "approval", "done", "error")]
    [string]$State = "thinking",
    [string]$Title = "Working...",
    [string]$Detail = "",
    [int]$Progress = -1,
    [int]$Port = 19130
)

$payload = @{
    source = $Source
    state  = $State
    title  = $Title
    detail = $Detail
}
if ($Progress -ge 0 -and $Progress -le 100) {
    $payload.progress = $Progress
}

$json = $payload | ConvertTo-Json -Compress
try {
    Invoke-RestMethod -Uri "http://127.0.0.1:$Port/agent/status" -Method Post -ContentType "application/json" -Body $json | Out-Null
} catch {
    Write-Warning "G13 daemon not reachable on 127.0.0.1:$Port ($_)"
}
