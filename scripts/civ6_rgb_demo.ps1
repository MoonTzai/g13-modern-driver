<#
.SYNOPSIS
  Push a game RGB lighting event (e.g. Civilization VI turn ready / war alert) to the G13 daemon.
.EXAMPLE
  .\scripts\civ6_rgb_demo.ps1 -Preset TurnReady
  .\scripts\civ6_rgb_demo.ps1 -Preset WarAlert
#>
param(
    [ValidateSet("TurnReady", "WaitAi", "WarAlert", "GoldenAge")]
    [string]$Preset = "TurnReady",
    [int]$TtlMs = 8000,
    [int]$Port = 19130
)

$colors = @{
    TurnReady = @{ r = 32;  g = 230; b = 80 }
    WaitAi    = @{ r = 235; g = 175; b = 40 }
    WarAlert  = @{ r = 255; g = 25;  b = 25 }
    GoldenAge = @{ r = 255; g = 215; b = 80 }
}

$c = $colors[$Preset]
$payload = @{
    source = "civ6"
    r      = $c.r
    g      = $c.g
    b      = $c.b
    ttl_ms = $TtlMs
} | ConvertTo-Json -Compress

Invoke-RestMethod -Uri "http://127.0.0.1:$Port/rgb/game" -Method Post -ContentType "application/json" -Body $payload | Out-Null
Write-Output "Sent Civ6 RGB preset '$Preset' to G13 daemon."
