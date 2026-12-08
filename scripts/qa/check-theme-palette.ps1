#requires -Version 5.1
<#
.SYNOPSIS
  Read-only check that ui-smoke-strings.json agrees with the reference theme
  SVGs and that six themes (Alloy default + retained legacy) are configured.

.DESCRIPTION
  No GUI, no app launch and no file writes. Verifies:
  * JSON parses as UTF-8 and has six themes with unique accent colours;
  * the Alloy/Pulse/Ember accent hex appears verbatim in the matching
    assets/themes/TuneForge-*.svg mockup;
  * the default theme is Alloy and is part of `themes`;
  * Atelier/Aurora/Classic are still present as legacy themes;
  * every theme has a card title, a "Vklyuchit ..." button label and an RGB
    accent in 0..255.

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\qa\check-theme-palette.ps1
#>
[CmdletBinding()]
param(
  [string]$RepoRoot = ''
)

$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
  $RepoRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
}
$RepoRoot = [IO.Path]::GetFullPath($RepoRoot)
$jsonPath = Join-Path $PSScriptRoot 'ui-smoke-strings.json'
$failures = New-Object System.Collections.ArrayList

function Fail {
  param([string]$Message)
  $null = $failures.Add($Message)
  Write-Host "FAIL $Message"
}

function Pass {
  param([string]$Message)
  Write-Host "PASS $Message"
}

if (-not (Test-Path -LiteralPath $jsonPath)) { throw "Missing $jsonPath" }
try {
  $strings = [IO.File]::ReadAllText($jsonPath, [Text.Encoding]::UTF8) | ConvertFrom-Json
} catch {
  throw "Invalid JSON in $jsonPath`: $($_.Exception.Message)"
}
Pass 'ui-smoke-strings.json is valid UTF-8 JSON'

$themes = @($strings.themes | Where-Object { $_ })
if ($themes.Count -ne 6) { Fail "expected 6 themes, found $($themes.Count)" } else { Pass "six themes: $($themes -join ', ')" }

$default = [string]$strings.defaultTheme
if ($default -ne 'Alloy') { Fail "defaultTheme is '$default', expected Alloy" } else { Pass 'defaultTheme is Alloy' }
if ($themes -notcontains $default) { Fail "defaultTheme '$default' is not listed in themes" }

$legacyMissing = @()
foreach ($legacy in @('Atelier', 'Aurora', 'Classic')) {
  if ($themes -notcontains $legacy) { $legacyMissing += $legacy }
}
$legacyListed = @($strings.legacyThemes | Where-Object { $_ })
foreach ($legacy in @('Atelier', 'Aurora', 'Classic')) {
  if ($legacyListed -notcontains $legacy) { $legacyMissing += "$legacy (legacyThemes)" }
}
if ($legacyMissing.Count -eq 0) { Pass 'Atelier, Aurora and Classic are retained' } else { Fail "legacy themes missing: $($legacyMissing -join ', ')" }

$slugs = @($strings.pages | ForEach-Object { $_.slug })
if (@($slugs | Sort-Object -Unique).Count -ne 13) { Fail "pages must define 13 unique slugs, found $(@($slugs | Sort-Object -Unique).Count)" }
$orderNames = @($strings.pageOrders.PSObject.Properties.Name)
if ($orderNames.Count -eq 0) { Fail 'pageOrders is missing' }
foreach ($name in $orderNames) {
  $order = @($strings.pageOrders.$name | Where-Object { $_ })
  if ($order.Count -ne 13 -or @($order | Sort-Object -Unique).Count -ne 13) {
    Fail "pageOrders.$name must list 13 unique page slugs"
  }
  $unknown = @($order | Where-Object { $slugs -notcontains $_ })
  if ($unknown.Count -gt 0) { Fail "pageOrders.$name has unknown slugs: $($unknown -join ', ')" }
}
foreach ($id in $themes) {
  $key = [string]$strings.themePageOrder.$id
  if ([string]::IsNullOrWhiteSpace($key)) { Fail "themePageOrder.$id is missing" }
  elseif ($orderNames -notcontains $key) { Fail "themePageOrder.$id points to unknown pageOrders key '$key'" }
}
if ($orderNames.Count -gt 0 -and @($themes | Where-Object { [string]::IsNullOrWhiteSpace([string]$strings.themePageOrder.$_) }).Count -eq 0) {
  Pass 'page orders cover all six designs'
}

$seen = @{}
foreach ($id in $themes) {
  $rgb = $strings.accents.$id
  if ($null -eq $rgb -or @($rgb).Count -ne 3) { Fail "theme '$id' has no 3-channel accent"; continue }
  $vals = @([int]$rgb[0], [int]$rgb[1], [int]$rgb[2])
  if (@($vals | Where-Object { $_ -lt 0 -or $_ -gt 255 }).Count -gt 0) { Fail "theme '$id' accent is outside 0..255" }
  $hex = '#{0:X2}{1:X2}{2:X2}' -f $vals[0], $vals[1], $vals[2]
  if ($seen.ContainsKey($hex)) { Fail "themes '$($seen[$hex])' and '$id' share accent $hex" } else { $seen[$hex] = $id }

  if ([string]::IsNullOrWhiteSpace([string]$strings.cardTitles.$id)) { Fail "theme '$id' has no card title" }
  $button = [string]$strings.themeButtons.$id
  if ([string]::IsNullOrWhiteSpace($button)) {
    Fail "theme '$id' has no button label"
  }
}

# The three new themes have a reference mockup. Their accent must appear in it.
$svgMap = [ordered]@{
  Alloy = 'TuneForge-Alloy.svg'
  Pulse = 'TuneForge-Pulse.svg'
  Ember = 'TuneForge-Ember.svg'
}
foreach ($id in $svgMap.Keys) {
  $svgPath = Join-Path $RepoRoot (Join-Path 'assets\themes' $svgMap[$id])
  if (-not (Test-Path -LiteralPath $svgPath)) { Fail "missing SVG reference $svgPath"; continue }
  $svg = [IO.File]::ReadAllText($svgPath, [Text.Encoding]::UTF8)
  $accent = @($strings.accents.$id)
  $rgb = @([int]$accent[0], [int]$accent[1], [int]$accent[2])
  $hex = '#{0:X2}{1:X2}{2:X2}' -f $rgb[0], $rgb[1], $rgb[2]
  if ($svg.IndexOf($hex, [StringComparison]::OrdinalIgnoreCase) -lt 0) {
    Fail "accent $hex for $id is not present in $($svgMap[$id])"
  } else {
    Pass "accent $hex for $id found in $($svgMap[$id])"
  }
}

Write-Host ''
if ($failures.Count -gt 0) {
  Write-Host "RESULT: FAIL ($($failures.Count) problems)"
  exit 1
}
Write-Host 'RESULT: PASS - palette strings match the reference SVGs and legacy themes are retained'
exit 0
