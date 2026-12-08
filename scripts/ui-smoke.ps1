#requires -Version 5.1
<#
.SYNOPSIS
  Native Windows GUI smoke test for TuneForge (egui): 13 pages, six themes
  (Alloy default; Pulse and Ember new; Atelier, Aurora and Classic retained),
  restart persistence and two window sizes, with screenshots and a UIA dump.

.DESCRIPTION
  Launches its own TuneForge process (never attaches to an existing one) with
  `--config-dir <isolated temp dir>`, drives the UI through Windows UI
  Automation (Invoke pattern first, mouse by bounds as fallback), captures the
  window with Win32 PrintWindow and writes screenshots + UIA JSONL + report.

  Safety:
  * Only navigation items and the theme buttons on the Settings page are used.
    Destructive actions (cleanup, shredder, optimize, autostart, report save)
    are never clicked; every action is audited against an allow-list.
  * An isolated --config-dir is mandatory. A preflight launch seeds a throwaway
    config with one theme and verifies the app renders it before any theme
    button is clicked. If isolation is not honored the run aborts; the real
    %APPDATA%\TuneForge\settings.json is only ever read and hashed, and a hard
    check fails if its bytes change. The HKCU Run value is also verified
    unchanged. There is no fallback that writes real settings.

.PARAMETER Exe
  Path to tuneforge.exe. Default: <repo>\target\release\tuneforge.exe.

.PARAMETER OutDir
  Artifact directory. Default: <repo>\target\ui-smoke\<timestamp>.

.PARAMETER ConfigDir
  Isolated settings dir passed to the app. Default: temp\tf-ui-smoke-<guid>.

.PARAMETER Sizes
  Outer window sizes, e.g. 1200x820,1040x700.

.PARAMETER ThemeCycle
  Theme ids in switch order. Ids: Alloy, Pulse, Ember, Atelier, Aurora,
  Classic. Default ends by switching back to Alloy.

.PARAMETER ThemeButtonRects
  Optional bounds fallback: "Alloy=dx,dy;Pulse=dx,dy;Ember=dx,dy;...",
  offsets in physical pixels from the window's top-left corner. Requires
  -AllowThemeBounds; off by default so a missing accessible button fails
  safely instead of clicking an unknown control.

.PARAMETER AllowThemeBounds
  Allow card-area / coordinate fallbacks for theme buttons. Only enable after
  inspecting a uia-elements.jsonl dump for the build under test.

.PARAMETER SkipThemes
  Only run the 13-page x size matrix.

.PARAMETER KeepOpen
  Leave the app running at the end (for manual inspection of the last state).

.PARAMETER StrictThemePixels
  Treat accent-pixel verification of themes as a hard check.

.PARAMETER RequireThemeButtons
  Fail when a theme was applied through config injection instead of a real
  Settings-page button. Use for final-build acceptance runs.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\ui-smoke.ps1

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\ui-smoke.ps1 -Exe target\release\tuneforge.exe -ThemeCycle Pulse,Ember,Atelier,Aurora,Classic,Alloy
#>
[CmdletBinding()]
param(
  [string]$Exe = '',
  [string]$OutDir = '',
  [string]$ConfigDir = '',
  [string[]]$Sizes = @('1200x820', '1040x700'),
  [string[]]$ThemeCycle = @('Alloy', 'Pulse', 'Ember', 'Atelier', 'Aurora', 'Classic', 'Alloy'),
  [string]$ThemeButtonRects = '',
  [string]$StringsPath = '',
  [int]$WarmupMs = 1500,
  [int]$SettleMs = 450,
  [switch]$SkipThemes,
  [switch]$KeepOpen,
  [switch]$StrictThemePixels,
  [switch]$RequireThemeButtons,
  [switch]$AllowThemeBounds
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

# -File invocation delivers "a,b,c" as one string; normalize list parameters.
$ThemeCycle = @($ThemeCycle | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$Sizes = @($Sizes | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$script:ObservedTheme = ''

# ---------------------------------------------------------------- constants
$script:NavWidthMin = 180
$script:NavWidthMax = 240
$script:NavHeightMin = 28
$script:NavHeightMax = 33
$script:SettingsNavIndex = 11   # both shell layouts end with Settings, About
$script:DashboardNavIndex = 0

# ---------------------------------------------------------------- bootstrap
$script:RepoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($Exe)) {
  $Exe = Join-Path $script:RepoRoot 'target\release\tuneforge.exe'
}
$Exe = [IO.Path]::GetFullPath($Exe)
if (-not (Test-Path -LiteralPath $Exe)) {
  throw "TuneForge exe not found: $Exe. Build it first: cargo build --release"
}
if ([string]::IsNullOrWhiteSpace($StringsPath)) {
  $StringsPath = Join-Path $PSScriptRoot 'qa\ui-smoke-strings.json'
}
$StringsPath = [IO.Path]::GetFullPath($StringsPath)
if (-not (Test-Path -LiteralPath $StringsPath)) {
  throw "Strings file not found: $StringsPath"
}
$Strings = [IO.File]::ReadAllText($StringsPath, [Text.Encoding]::UTF8) | ConvertFrom-Json

# Theme ids and palettes are data-driven from ui-smoke-strings.json so adding
# or renaming a theme does not require a code change. `themes` is the canonical
# card order; `accents` holds the exact SVG accent for screenshot verification.
$script:ThemeIds = @($Strings.themes | Where-Object { $_ })
if ($script:ThemeIds.Count -eq 0) {
  $script:ThemeIds = @($Strings.accents.PSObject.Properties.Name)
}
if ($script:ThemeIds.Count -eq 0) { throw "No themes configured in $StringsPath" }
$script:DefaultTheme = [string]$Strings.defaultTheme
if ([string]::IsNullOrWhiteSpace($script:DefaultTheme)) { $script:DefaultTheme = 'Alloy' }
$script:LegacyThemes = @($Strings.legacyThemes | Where-Object { $_ })
$script:AccentTol = if ($null -ne $Strings.accentTolerance) { [int]$Strings.accentTolerance } else { 16 }
$script:MinAccentPixels = if ($null -ne $Strings.minAccentPixels) { [int]$Strings.minAccentPixels } else { 40 }
if ($script:ThemeIds -notcontains $script:DefaultTheme) {
  throw "defaultTheme '$($script:DefaultTheme)' is not in themes [$($script:ThemeIds -join ', ')]"
}
foreach ($id in $script:ThemeIds) {
  if ($null -eq $Strings.accents.$id) { throw "Missing accents entry for theme '$id' in $StringsPath" }
  if ([string]::IsNullOrWhiteSpace([string]$Strings.cardTitles.$id)) { throw "Missing cardTitles entry for theme '$id'" }
  if ([string]::IsNullOrWhiteSpace([string]$Strings.themeButtons.$id)) { throw "Missing themeButtons entry for theme '$id'" }
}
foreach ($id in @($ThemeCycle)) {
  if ($script:ThemeIds -notcontains $id) { throw "ThemeCycle id '$id' is not in themes [$($script:ThemeIds -join ', ')]" }
}
# Per-shell navigation order: the SVG designs paint nav labels, so pages are
# identified by their known document position rather than an accessible title.
$script:PageSlugs = @($Strings.pages | ForEach-Object { $_.slug })
$script:PageOrders = @{}
foreach ($prop in $Strings.pageOrders.PSObject.Properties) {
  $slugs = @($prop.Value | Where-Object { $_ })
  if ($slugs.Count -ne 13 -or @($slugs | Sort-Object -Unique).Count -ne 13) {
    throw "pageOrders.$($prop.Name) must list 13 unique page slugs"
  }
  $unknown = @($slugs | Where-Object { $script:PageSlugs -notcontains $_ })
  if ($unknown.Count -gt 0) { throw "pageOrders.$($prop.Name) has unknown slugs: $($unknown -join ', ')" }
  $script:PageOrders[$prop.Name] = $slugs
}
foreach ($id in $script:ThemeIds) {
  $key = [string]$Strings.themePageOrder.$id
  if ([string]::IsNullOrWhiteSpace($key)) { $key = 'standard' }
  if (-not $script:PageOrders.ContainsKey($key)) { throw "themePageOrder.$id points to unknown pageOrders key '$key'" }
}

if ([string]::IsNullOrWhiteSpace($OutDir)) {
  $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
  $OutDir = Join-Path $script:RepoRoot ("target\ui-smoke\$stamp")
}
$OutDir = [IO.Path]::GetFullPath($OutDir)
New-Item -ItemType Directory -Force -Path $OutDir, (Join-Path $OutDir 'pages'), (Join-Path $OutDir 'themes') | Out-Null

if ([string]::IsNullOrWhiteSpace($ConfigDir)) {
  $ConfigDir = Join-Path $env:TEMP ('tf-ui-smoke-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
}
$ConfigDir = [IO.Path]::GetFullPath($ConfigDir)
$realSettingsPath = Join-Path $env:APPDATA 'TuneForge\settings.json'
$script:RealSettingsPath = $realSettingsPath
$realSettingsDir = [IO.Path]::GetFullPath((Split-Path -Parent $realSettingsPath)).TrimEnd('\')
if ($ConfigDir.TrimEnd('\') -eq $realSettingsDir -or $ConfigDir.StartsWith($realSettingsDir + '\', [StringComparison]::OrdinalIgnoreCase)) {
  throw "ConfigDir '$ConfigDir' is inside the real settings directory '$realSettingsDir'. Refusing to run: the smoke test must never mutate real settings."
}
if ($ConfigDir.TrimEnd('\') -eq ([IO.Path]::GetPathRoot($ConfigDir)).TrimEnd('\')) {
  throw "ConfigDir '$ConfigDir' is a drive root; choose a dedicated empty directory."
}
New-Item -ItemType Directory -Force -Path $ConfigDir | Out-Null

$script:LogPath = Join-Path $OutDir 'ui-smoke.log'
$script:UiaLog = Join-Path $OutDir 'uia-elements.jsonl'
# A reused -OutDir (the final wrapper) starts clean so one run's log/UIA dump
# cannot be mistaken for another's.
[IO.File]::WriteAllText($script:LogPath, '')
[IO.File]::WriteAllText($script:UiaLog, '')
$script:Shots = New-Object System.Collections.ArrayList
$script:Checks = New-Object System.Collections.ArrayList
$script:PageResults = New-Object System.Collections.ArrayList
$script:ThemeResults = New-Object System.Collections.ArrayList
$script:App = $null
$script:RealSettingsGuard = $null
$script:RealSettingsMutated = $false
$script:AutostartBefore = $null
$script:Clicks = New-Object System.Collections.ArrayList
$script:ForbiddenNames = @($Strings.forbiddenActionNames | Where-Object { $_ })
$script:StartedAt = Get-Date

function Write-Log {
  param([string]$Message, [string]$Level = 'INFO')
  $line = '[{0}] {1,-5} {2}' -f (Get-Date -Format 'HH:mm:ss'), $Level, $Message
  Write-Host $line
  [IO.File]::AppendAllText($script:LogPath, $line + "`r`n", (New-Object Text.UTF8Encoding($false)))
}

function Add-Check {
  param([string]$Name, [bool]$Ok, [string]$Detail = '', [ValidateSet('hard', 'soft')][string]$Severity = 'hard')
  $null = $script:Checks.Add([pscustomobject]@{ Name = $Name; Ok = $Ok; Detail = $Detail; Severity = $Severity })
  $tag = if ($Ok) { 'PASS' } else { 'FAIL' }
  Write-Log ("{0}: {1} {2}" -f $tag, $Name, $Detail) $(if ($Ok) { 'INFO' } else { 'WARN' })
}

# Every UI action goes through Register-Action. Only 'nav' (sidebar row) and
# 'theme' (Settings theme button) are legitimate; anything else fails the run.
function Register-Action {
  param([ValidateSet('nav', 'theme')][string]$Kind, [string]$Target, [string]$Detail = '')
  $null = $script:Clicks.Add([pscustomobject]@{ Kind = $Kind; Target = $Target; Detail = $Detail; Time = (Get-Date).ToString('HH:mm:ss') })
  Write-Log ("action {0}: {1} {2}" -f $Kind, $Target, $Detail)
}

function Assert-SafeActionName {
  param([string]$Name, [string]$Context = 'control')
  if ([string]::IsNullOrWhiteSpace($Name)) { return }
  foreach ($token in $script:ForbiddenNames) {
    if ($Name.IndexOf($token, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
      throw "Refusing to activate $Context '$Name': contains destructive token '$token'."
    }
  }
}

function Get-RealSettingsState {
  $p = $script:RealSettingsPath
  if (Test-Path -LiteralPath $p) {
    return [pscustomobject]@{ Exists = $true; Hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $p).Hash; Length = (Get-Item -LiteralPath $p).Length }
  }
  return [pscustomobject]@{ Exists = $false; Hash = ''; Length = 0 }
}

function Test-RealSettingsUnchanged {
  param([string]$Phase)
  $before = $script:RealSettingsGuard
  if ($null -eq $before) { return $true }
  $now = Get-RealSettingsState
  $same = ($now.Exists -eq $before.Existed)
  if ($same -and $now.Exists) { $same = ($now.Hash -eq $before.Hash) }
  if (-not $same) { $script:RealSettingsMutated = $true }
  Add-Check ("real settings untouched ({0})" -f $Phase) $same ("path=" + $script:RealSettingsPath + " before=" + $(if ($before.Existed) { $before.Hash.Substring(0, 12) } else { 'absent' }) + " after=" + $(if ($now.Exists) { $now.Hash.Substring(0, 12) } else { 'absent' }))
  return $same
}

function Get-AutostartValue {
  try {
    $item = Get-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'TuneForge' -ErrorAction Stop
    return [string]$item.TuneForge
  } catch { return $null }
}

# ---------------------------------------------------------------- native
if (-not ('TfSmokeNative' -as [type])) {
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class TfSmokeNative {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int cmd);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
  [DllImport("shcore.dll")] public static extern int SetProcessDpiAwareness(int value);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hWnd);
  public const uint SWP_NOZORDER = 0x0004;
  public const int SW_RESTORE = 9;
  public const uint WM_CLOSE = 0x0010;
  public const uint MOUSEEVENTF_LEFTDOWN = 0x0002;
  public const uint MOUSEEVENTF_LEFTUP = 0x0004;
}
'@
}

try {
  [void][TfSmokeNative]::SetProcessDpiAwareness(2)
} catch {
  try { [void][TfSmokeNative]::SetProcessDPIAware() } catch { }
}

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

function Get-RelPath {
  param([string]$Base, [string]$Path)
  $baseFull = [IO.Path]::GetFullPath($Base).TrimEnd('\')
  $pathFull = [IO.Path]::GetFullPath($Path)
  if ($pathFull.StartsWith($baseFull, [StringComparison]::OrdinalIgnoreCase)) {
    return $pathFull.Substring($baseFull.Length).TrimStart('\')
  }
  return $pathFull
}

$script:AutomationElementType = [System.Windows.Automation.AutomationElement]
$script:InvokePatternType = [System.Windows.Automation.InvokePattern]
$script:TreeScope = [System.Windows.Automation.TreeScope]
$script:TrueCondition = [System.Windows.Automation.Condition]::TrueCondition

# ---------------------------------------------------------------- UIA helpers
function Get-AppWindow {
  param([int]$ProcessId, [int]$TimeoutMs = 20000)
  $deadline = (Get-Date).AddMilliseconds($TimeoutMs)
  while ((Get-Date) -lt $deadline) {
    try {
      $cond = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $ProcessId)
      $wins = $script:AutomationElementType::RootElement.FindAll($script:TreeScope::Children, $cond)
      $best = $null
      $bestArea = 0
      foreach ($w in $wins) {
        try {
          $b = $w.Current.BoundingRectangle
          if ($b.Width -ge 500 -and $b.Height -ge 300) {
            $area = [double]$b.Width * [double]$b.Height
            if ($area -gt $bestArea) { $best = $w; $bestArea = $area }
          }
        } catch { }
      }
      if ($null -ne $best) { return $best }
    } catch {
      # UIA can race with window creation; retry
    }
    Start-Sleep -Milliseconds 250
  }
  return $null
}

function Get-UiRect {
  param($Element)
  $b = $Element.Current.BoundingRectangle
  return [pscustomobject]@{
    L = [int][Math]::Round($b.X)
    T = [int][Math]::Round($b.Y)
    W = [int][Math]::Round($b.Width)
    H = [int][Math]::Round($b.Height)
    R = [int][Math]::Round($b.X + $b.Width)
    B = [int][Math]::Round($b.Y + $b.Height)
  }
}

function Get-UiSnapshot {
  param($Window)
  $list = New-Object System.Collections.ArrayList
  try {
    $all = $Window.FindAll($script:TreeScope::Descendants, $script:TrueCondition)
  } catch {
    return @()
  }
  foreach ($e in $all) {
    try {
      $b = $e.Current.BoundingRectangle
      if ($b.Width -le 0 -or $b.Height -le 0) { continue }
      $null = $list.Add([pscustomobject]@{
        Name = [string]$e.Current.Name
        Type = $e.Current.ControlType.ProgrammaticName
        X = [int][Math]::Round($b.X)
        Y = [int][Math]::Round($b.Y)
        W = [int][Math]::Round($b.Width)
        H = [int][Math]::Round($b.Height)
        Offscreen = [bool]$e.Current.IsOffscreen
        Element = $e
      })
    } catch { }
  }
  return @($list)
}

function Add-UiaLog {
  param([string]$Phase, [string]$Page = '', [string]$Theme = '', [string]$Size = '', $Window)
  try {
    $rect = Get-UiRect $Window
    $snap = Get-UiSnapshot $Window
    $items = @()
    foreach ($e in $snap) {
      $items += [pscustomobject]@{ name = $e.Name; type = $e.Type; x = $e.X; y = $e.Y; w = $e.W; h = $e.H; offscreen = $e.Offscreen }
    }
    $row = [pscustomobject]@{
      time = (Get-Date).ToString('o')
      phase = $Phase
      page = $Page
      theme = $Theme
      size = $Size
      pid = $script:App.Process.Id
      hwnd = $script:App.Hwnd.ToInt64()
      window = $rect
      count = $items.Count
      elements = $items
    }
    $line = $row | ConvertTo-Json -Compress -Depth 5
    [IO.File]::AppendAllText($script:UiaLog, $line + "`n", (New-Object Text.UTF8Encoding($false)))
  } catch {
    Write-Log "UIA dump failed: $($_.Exception.Message)" 'WARN'
  }
}

function Get-NavItems {
  param($Snapshot, $WinRect)
  $nav = @()
  $pageLabels = @($Strings.pages | ForEach-Object { $_.title })
  # DPI-aware bounds: the rail scales with the window, so allow up to 40% of
  # the outer width and 72 px row height instead of a fixed 100%-DPI box.
  $maxW = [Math]::Max(240, [int]($WinRect.W * 0.40))
  foreach ($e in $Snapshot) {
    if ($e.Type -ne 'ControlType.Custom') { continue }
    if ($e.W -lt $script:NavWidthMin -or $e.W -gt $maxW) { continue }
    if ($e.H -lt $script:NavHeightMin -or $e.H -gt 72) { continue }
    if ($e.X -lt ($WinRect.L + 5) -or $e.X -gt ($WinRect.L + 235)) { continue }
    # AccessKit nav rows are anonymous; if a build exposes a name it must be a
    # known page title. Unknown named controls are never clicked.
    if (-not [string]::IsNullOrWhiteSpace($e.Name) -and $pageLabels -notcontains $e.Name.Trim()) { continue }
    $nav += $e
  }
  # Design shells expose each row twice (224 px rail slot + 192 px inset
  # clickable pill). Collapse to one row per vertical position, keeping the
  # widest element, then restore top-to-bottom document order.
  $nav = @($nav | Group-Object Y | ForEach-Object {
      $_.Group | Sort-Object W -Descending | Select-Object -First 1
    } | Sort-Object Y)
  # Keep AccessKit document order (it follows the shell's page order and nav
  # groups) and drop the trailing wide "boost RAM" button which is also
  # 194x34 and can overlap off-screen nav rows at small window heights.
  if ($nav.Count -gt 13) { $nav = @($nav[0..12]) }
  return ,$nav
}

function Get-PageTitle {
  param($Snapshot, $WinRect)
  $labels = @($Strings.pages | ForEach-Object { $_.title })
  $cand = @()
  foreach ($e in $Snapshot) {
    if ($e.Type -ne 'ControlType.Text') { continue }
    if ([string]::IsNullOrWhiteSpace($e.Name)) { continue }
    if ($labels -notcontains $e.Name.Trim()) { continue }
    if ($e.X -le ($WinRect.L + 230)) { continue }
    if ($e.Y -lt ($WinRect.T + 20) -or $e.Y -gt ($WinRect.T + 300)) { continue }
    $cand += $e
  }
  $cand = @($cand | Sort-Object Y, X)
  if ($cand.Count -gt 0) { return $cand[0].Name.Trim() }
  return ''
}

function Get-PageSlug {
  param([string]$Title)
  foreach ($p in $Strings.pages) {
    if ($p.title -eq $Title) { return $p.slug }
  }
  return 'page-unknown'
}

function Get-PageOrderForTheme {
  param([string]$ThemeId)
  $key = [string]$Strings.themePageOrder.$ThemeId
  if ([string]::IsNullOrWhiteSpace($key)) { $key = 'standard' }
  $slugs = @($script:PageOrders[$key])
  $ordered = @()
  foreach ($slug in $slugs) {
    $page = @($Strings.pages | Where-Object { $_.slug -eq $slug })[0]
    if ($null -ne $page) { $ordered += [pscustomobject]@{ Title = [string]$page.title; Slug = [string]$slug } }
  }
  return ,$ordered
}

function Invoke-UiElement {
  param($Element)
  $pattern = $null
  try {
    if ($Element.TryGetCurrentPattern($script:InvokePatternType::Pattern, [ref]$pattern)) {
      $pattern.Invoke()
      return $true
    }
  } catch { }
  return $false
}

function Wait-PageTitle {
  param($App, [string]$Expected = '', [string]$NotEqual = '', [int]$TimeoutMs = 3000)
  $deadline = (Get-Date).AddMilliseconds($TimeoutMs)
  $last = ''
  while ((Get-Date) -lt $deadline) {
    try {
      $rect = Get-UiRect $App.Window
      $snap = @(Get-UiSnapshot $App.Window)
      $title = Get-PageTitle $snap $rect
      if (-not [string]::IsNullOrWhiteSpace($title)) { $last = $title }
      if (-not [string]::IsNullOrWhiteSpace($Expected) -and $last -eq $Expected) { return $last }
      if (-not [string]::IsNullOrWhiteSpace($NotEqual) -and -not [string]::IsNullOrWhiteSpace($last) -and $last -ne $NotEqual) { return $last }
    } catch { }
    Start-Sleep -Milliseconds 120
  }
  return $last
}

function Enter-Foreground {
  param($App)
  try {
    [void][TfSmokeNative]::ShowWindow($App.Hwnd, [TfSmokeNative]::SW_RESTORE)
    [void][TfSmokeNative]::SetForegroundWindow($App.Hwnd)
    Start-Sleep -Milliseconds 250
  } catch { }
}

function Click-Point {
  param([int]$X, [int]$Y)
  [void][TfSmokeNative]::SetCursorPos($X, $Y)
  Start-Sleep -Milliseconds 90
  [TfSmokeNative]::mouse_event([TfSmokeNative]::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 45
  [TfSmokeNative]::mouse_event([TfSmokeNative]::MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 120
}

function Click-Element {
  param($App, $Item)
  Enter-Foreground $App
  Click-Point ([int]($Item.X + $Item.W / 2)) ([int]($Item.Y + $Item.H / 2))
}

function Set-AppSize {
  param($App, [int]$Width, [int]$Height)
  $hwnd = $App.Hwnd
  [void][TfSmokeNative]::ShowWindow($hwnd, [TfSmokeNative]::SW_RESTORE)
  [void][TfSmokeNative]::SetWindowPos($hwnd, [IntPtr]::Zero, 60, 60, $Width, $Height, [TfSmokeNative]::SWP_NOZORDER)
  Start-Sleep -Milliseconds 250
  $rect = Get-UiRect $App.Window
  if ([Math]::Abs($rect.W - $Width) -gt 6 -or [Math]::Abs($rect.H - $Height) -gt 6) {
    # Retry once: some builds need an extra nudge after first show.
    [void][TfSmokeNative]::SetWindowPos($hwnd, [IntPtr]::Zero, 60, 60, $Width, $Height, [TfSmokeNative]::SWP_NOZORDER)
    Start-Sleep -Milliseconds 300
    $rect = Get-UiRect $App.Window
  }
  return $rect
}

# ---------------------------------------------------------------- image
function Get-ImageAnalysis {
  param([string]$Path)
  $bmp = [System.Drawing.Bitmap]::FromFile($Path)
  $result = [pscustomobject]@{
    W = $bmp.Width; H = $bmp.Height
    NonDark = 0; Samples = 0; NonDarkRatio = 0.0
    Accents = @{}
  }
  try {
    $rect = New-Object System.Drawing.Rectangle(0, 0, $bmp.Width, $bmp.Height)
    $data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    try {
      $stride = $data.Stride
      $bytes = New-Object byte[] ($stride * $bmp.Height)
      [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $bytes, 0, $bytes.Length)
      $targets = @{}
      foreach ($name in $script:ThemeIds) {
        $rgb = $Strings.accents.$name
        $targets[$name] = @([int]$rgb[0], [int]$rgb[1], [int]$rgb[2])
        $result.Accents[$name] = 0
      }
      $step = 3
      for ($y = 0; $y -lt $bmp.Height; $y += $step) {
        $row = $y * $stride
        for ($x = 0; $x -lt $bmp.Width; $x += $step) {
          $o = $row + ($x * 4)
          $b = $bytes[$o]; $g = $bytes[$o + 1]; $r = $bytes[$o + 2]
          $result.Samples++
          if (($r + $g + $b) -gt 45) { $result.NonDark++ }
          foreach ($name in $targets.Keys) {
            $t = $targets[$name]
            if ([Math]::Abs($r - $t[0]) -le $script:AccentTol -and [Math]::Abs($g - $t[1]) -le $script:AccentTol -and [Math]::Abs($b - $t[2]) -le $script:AccentTol) {
              $result.Accents[$name]++
            }
          }
        }
      }
    } finally {
      $bmp.UnlockBits($data)
    }
    if ($result.Samples -gt 0) { $result.NonDarkRatio = [double]$result.NonDark / [double]$result.Samples }
  } finally {
    $bmp.Dispose()
  }
  return $result
}

function Save-WindowPng {
  param($App, [string]$Path, [string]$Phase, [string]$Page = '', [string]$Theme = '', [string]$Size = '')
  $rect = Get-UiRect $App.Window
  if ($rect.W -lt 200 -or $rect.H -lt 150) { throw "Window too small to capture: $($rect.W)x$($rect.H)" }
  $bmp = New-Object System.Drawing.Bitmap($rect.W, $rect.H, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $method = 'printwindow'
  try {
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $hdc = $g.GetHdc()
    $ok = $false
    try {
      $ok = [TfSmokeNative]::PrintWindow($App.Hwnd, $hdc, 2)
    } finally {
      $g.ReleaseHdc($hdc)
      $g.Dispose()
    }
    $analysis = $null
    if ($ok) {
      $tmp = $Path + '.tmp.png'
      $bmp.Save($tmp, [System.Drawing.Imaging.ImageFormat]::Png)
      $analysis = Get-ImageAnalysis $tmp
      if ($analysis.NonDarkRatio -lt 0.01) { $ok = $false }
      if ($ok) { Move-Item -Force $tmp $Path } else { Remove-Item -Force $tmp -ErrorAction SilentlyContinue }
    }
    if (-not $ok) {
      $method = 'screen'
      Enter-Foreground $App
      $g2 = [System.Drawing.Graphics]::FromImage($bmp)
      try {
        $g2.CopyFromScreen($rect.L, $rect.T, 0, 0, (New-Object System.Drawing.Size($rect.W, $rect.H)))
      } finally { $g2.Dispose() }
      $bmp.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
      $analysis = Get-ImageAnalysis $Path
    }
  } finally {
    $bmp.Dispose()
  }
  $shot = [pscustomobject]@{
    Path = $Path; Phase = $Phase; Page = $Page; Theme = $Theme; Size = $Size
    Width = $analysis.W; Height = $analysis.H; NonDarkRatio = $analysis.NonDarkRatio
    Accents = $analysis.Accents; Method = $method
  }
  $null = $script:Shots.Add($shot)
  Write-Log ("shot {0} ({1}, {2}x{3}, nonDark={4:P1})" -f (Split-Path -Leaf $Path), $method, $analysis.W, $analysis.H, $analysis.NonDarkRatio)
  return $shot
}

# ---------------------------------------------------------------- app lifecycle
function Read-ConfigTheme {
  param([string]$Dir)
  $p = Join-Path $Dir 'settings.json'
  if (-not (Test-Path -LiteralPath $p)) { return '' }
  try {
    $json = [IO.File]::ReadAllText($p, [Text.Encoding]::UTF8) | ConvertFrom-Json
    if ($json.PSObject.Properties.Name -contains 'theme') { return [string]$json.theme }
  } catch { }
  return ''
}

function Write-ConfigTheme {
  param([string]$Dir, [string]$ThemeId)
  New-Item -ItemType Directory -Force -Path $Dir | Out-Null
  $p = Join-Path $Dir 'settings.json'
  $json = [pscustomobject]@{ theme = $ThemeId } | ConvertTo-Json
  [IO.File]::WriteAllText($p, $json, (New-Object Text.UTF8Encoding($false)))
}

function Wait-ConfigTheme {
  param([string]$Dir, [string]$Expected, [int]$TimeoutMs = 3500)
  $deadline = (Get-Date).AddMilliseconds($TimeoutMs)
  while ((Get-Date) -lt $deadline) {
    if ((Read-ConfigTheme $Dir) -eq $Expected) { return $true }
    Start-Sleep -Milliseconds 150
  }
  return $false
}

function Test-ConfigDirSupport {
  param([string]$ExePath)
  try {
    $bytes = [IO.File]::ReadAllBytes($ExePath)
    $text = [Text.Encoding]::GetEncoding(28591).GetString($bytes)
    return $text.Contains('--config-dir')
  } catch { return $false }
}

function Start-App {
  param([string]$ExePath, [string]$ConfigDirPath)
  $argList = @('--config-dir', ('"{0}"' -f $ConfigDirPath))
  Write-Log "Starting $ExePath $($argList -join ' ')"
  $p = Start-Process -FilePath $ExePath -ArgumentList $argList -PassThru
  $window = Get-AppWindow -ProcessId $p.Id
  if ($null -eq $window) {
    try { $p.Kill() } catch { }
    throw "TuneForge window did not appear (pid $($p.Id))"
  }
  $hwnd = [IntPtr]$window.Current.NativeWindowHandle
  $app = [pscustomobject]@{ Process = $p; Window = $window; Hwnd = $hwnd }
  $null = Start-Sleep -Milliseconds $WarmupMs
  $window = Get-AppWindow -ProcessId $p.Id
  if ($null -ne $window) { $app.Window = $window; $app.Hwnd = [IntPtr]$window.Current.NativeWindowHandle }
  Enter-Foreground $app
  Write-Log ("Window ready: pid={0} hwnd={1} title='{2}'" -f $app.Process.Id, $app.Hwnd.ToInt64(), $app.Window.Current.Name)
  return $app
}

function Stop-App {
  param($App)
  if ($null -eq $App) { return }
  try {
    Write-Log "Closing pid $($App.Process.Id)"
    [void][TfSmokeNative]::PostMessage($App.Hwnd, [TfSmokeNative]::WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $App.Process.WaitForExit(6000)) {
      Write-Log "Graceful close timed out, killing pid $($App.Process.Id)" 'WARN'
      $App.Process.Kill()
      [void]$App.Process.WaitForExit(3000)
    }
  } catch {
    try { if (-not $App.Process.HasExited) { $App.Process.Kill() } } catch { }
  }
}

function Restart-App {
  param($App, [int]$Width, [int]$Height)
  Stop-App $App
  $newApp = Start-App -ExePath $Exe -ConfigDirPath $ConfigDir
  $script:App = $newApp
  $null = Set-AppSize $newApp $Width $Height
  Start-Sleep -Milliseconds $SettleMs
  return $newApp
}

function Test-ConfigIsolation {
  # Mandatory preflight: seed a throwaway config with one theme, launch, and
  # verify the rendered dashboard uses that palette. This proves the build
  # honors --config-dir before any theme button is clicked, so real settings
  # are never at risk. Aborts the run on failure.
  $probeRoot = Join-Path $OutDir 'isolation-probe'
  $probeConfig = Join-Path $probeRoot 'config'
  New-Item -ItemType Directory -Force -Path $probeConfig | Out-Null
  $realTheme = Read-ConfigTheme (Split-Path -Parent $script:RealSettingsPath)
  # Never probe with the default theme: a build that ignores --config-dir would
  # still render its default and create a false positive when no real settings
  # exist yet. Pick a theme distinct from both the persisted and default theme.
  $exclude = @($realTheme, $script:DefaultTheme)
  $probeTheme = @($script:ThemeIds | Where-Object { $exclude -notcontains $_ })[0]
  if ([string]::IsNullOrWhiteSpace($probeTheme)) {
    $probeTheme = @($script:ThemeIds | Where-Object { $_ -ne $realTheme })[0]
  }
  if ([string]::IsNullOrWhiteSpace($probeTheme)) { $probeTheme = $script:DefaultTheme }
  Write-ConfigTheme $probeConfig $probeTheme
  Write-Log "Isolation probe: seeded '$probeTheme' in $probeConfig (real theme: '$realTheme')"
  $probeApp = Start-App -ExePath $Exe -ConfigDirPath $probeConfig
  $dashTitle = [string](($Strings.pages | Where-Object { $_.slug -eq 'obzor' } | Select-Object -First 1).title)
  $shot = Save-WindowPng $probeApp (Join-Path $probeRoot 'probe-dashboard.png') 'isolation-probe' $dashTitle $probeTheme 'probe'
  $winner = ''
  $best = -1
  foreach ($name in $shot.Accents.Keys) {
    if ($shot.Accents[$name] -gt $best) { $best = $shot.Accents[$name]; $winner = $name }
  }
  Stop-App $probeApp
  $afterProbe = Read-ConfigTheme $probeConfig
  $ok = ($winner -eq $probeTheme -and $best -ge $script:MinAccentPixels)
  Add-Check 'isolated --config-dir probe' $ok ("seeded=$probeTheme rendered=$winner pixels=$best config-after=$afterProbe")
  if (-not $ok) {
    throw "The build did not honor --config-dir: seeded '$probeTheme' but rendered '$winner'. Aborting before any theme click so real settings cannot be mutated."
  }
}

function Navigate-NavIndex {
  param($App, [int]$Index, [int]$SettleMs = 500)
  $rect = Get-UiRect $App.Window
  $snap = @(Get-UiSnapshot $App.Window)
  $nav = Get-NavItems $snap $rect
  if ($nav.Count -le $Index) {
    Write-Log "Navigation index $Index not available (found $($nav.Count))" 'WARN'
    return $false
  }
  $item = $nav[$Index]
  Assert-SafeActionName $item.Name "navigation row $Index"
  Register-Action 'nav' ("index=$Index") 'index-navigate'
  # Painted nav rows can advertise InvokePattern without performing the click,
  # so navigation is always a real mouse click in the row's centre.
  Click-Element $App $item
  Start-Sleep -Milliseconds $SettleMs
  return $true
}

# ---------------------------------------------------------------- navigation
function Go-ToNavIndex {
  param($App, [int]$Index, [string]$ExpectedTitle = '')
  $rect = Get-UiRect $App.Window
  $snap = @(Get-UiSnapshot $App.Window)
  $nav = Get-NavItems $snap $rect
  if ($nav.Count -le $Index) {
    Write-Log "Navigation index $Index not available (found $($nav.Count))" 'WARN'
    return ''
  }
  $before = Get-PageTitle $snap $rect
  $item = $nav[$Index]
  Assert-SafeActionName $item.Name "navigation row $Index"
  Register-Action 'nav' ("index=$Index") ("expected=" + $ExpectedTitle + " before=" + $before)
  $invoked = Invoke-UiElement $item.Element
  if (-not $invoked) { Click-Element $App $item }
  if (-not [string]::IsNullOrWhiteSpace($ExpectedTitle)) {
    $title = Wait-PageTitle $App -Expected $ExpectedTitle -TimeoutMs 3000
  } else {
    $title = Wait-PageTitle $App -NotEqual $before -TimeoutMs 3000
  }
  if ([string]::IsNullOrWhiteSpace($title) -or $title -eq $before) {
    # Retry with a real click by bounds (covers builds whose UIA invoke is inert).
    $snap = @(Get-UiSnapshot $App.Window)
    $nav = Get-NavItems $snap (Get-UiRect $App.Window)
    if ($nav.Count -gt $Index) {
      Click-Element $App $nav[$Index]
      if (-not [string]::IsNullOrWhiteSpace($ExpectedTitle)) {
        $title = Wait-PageTitle $App -Expected $ExpectedTitle -TimeoutMs 3000
      } else {
        $title = Wait-PageTitle $App -NotEqual $before -TimeoutMs 3000
      }
    }
  }
  # Fallback: scan the sidebar when a shell reorders its groups and Settings is
  # no longer at the historically fixed index.
  if (-not [string]::IsNullOrWhiteSpace($ExpectedTitle) -and $title -ne $ExpectedTitle) {
    $nav = Get-NavItems @(Get-UiSnapshot $App.Window) (Get-UiRect $App.Window)
    for ($j = 0; $j -lt $nav.Count; $j++) {
      if ($j -eq $Index) { continue }
      $snap = @(Get-UiSnapshot $App.Window)
      $nav = Get-NavItems $snap (Get-UiRect $App.Window)
      if ($nav.Count -le $j) { continue }
      Assert-SafeActionName $nav[$j].Name "navigation fallback row $j"
      Register-Action 'nav' ("index=$j") ("fallback for=" + $ExpectedTitle)
      $via = Invoke-UiElement $nav[$j].Element
      if (-not $via) { Click-Element $App $nav[$j] }
      $t = Wait-PageTitle $App -Expected $ExpectedTitle -TimeoutMs 1200
      if ($t -eq $ExpectedTitle) {
        Write-Log "Expected page '$ExpectedTitle' found at navigation index $j (configured $Index)" 'WARN'
        return $t
      }
    }
  }
  return $title
}

# ---------------------------------------------------------------- themes
function Get-ThemeTitles {
  param($Snapshot, $WinRect)
  $titles = @()
  foreach ($id in $script:ThemeIds) {
    $label = $Strings.cardTitles.$id
    $matches = @($Snapshot | Where-Object {
        $_.Type -eq 'ControlType.Text' -and $_.Name.Trim() -eq $label -and
        $_.X -gt ($WinRect.L + 230) -and $_.Y -lt ($WinRect.B - 40)
      } | Sort-Object Y, X)
    if ($matches.Count -gt 0) {
      $titles += [pscustomobject]@{ Id = $id; X = $matches[0].X; Y = $matches[0].Y }
    }
  }
  return ,$titles
}

function Find-ThemeButtonByName {
  param($Snapshot, [string]$ThemeId)
  $wanted = [string]$Strings.themeButtons.$ThemeId
  foreach ($e in $Snapshot) {
    if ([string]::IsNullOrWhiteSpace($e.Name)) { continue }
    if ($e.Name.Trim() -eq $wanted) { return $e }
  }
  return $null
}

function Find-ThemeButtonByBounds {
  param($Snapshot, $WinRect, [string]$ThemeId)
  $titles = Get-ThemeTitles $Snapshot $WinRect
  $column = $titles | Where-Object { $_.Id -eq $ThemeId } | Select-Object -First 1
  if ($null -eq $column) { return $null }
  $cands = @($Snapshot | Where-Object {
      ($_.Type -eq 'ControlType.Custom' -or $_.Type -eq 'ControlType.Button') -and
      $_.H -ge 24 -and $_.H -le 44 -and
      $_.W -ge 80 -and $_.W -le 500 -and
      $_.X -gt ($WinRect.L + 230) -and
      $_.Y -ge ($WinRect.T + 110) -and $_.Y -le ($WinRect.B - 40)
    })
  if ($cands.Count -eq 0) { return $null }
  # Six cards may wrap into two rows, so match both axes: stay in the card's
  # horizontal column and pick the control just below the title (not the row
  # above). The offset term tolerates layouts where the button is centred.
  $best = $null
  $bestScore = [double]::MaxValue
  foreach ($c in $cands) {
    $dx = [Math]::Abs($c.X - $column.X)
    $dy = $c.Y - $column.Y
    if ($dx -gt 90) { continue }
    if ($dy -lt 20 -or $dy -gt 300) { continue }
    $score = $dx + ([Math]::Abs($dy - 120) * 1.5)
    if ($score -lt $bestScore) { $bestScore = $score; $best = $c }
  }
  return $best
}

function Get-ThemeRectOverride {
  param([string]$ThemeId, $WinRect)
  if ([string]::IsNullOrWhiteSpace($ThemeButtonRects)) { return $null }
  foreach ($part in $ThemeButtonRects.Split(';')) {
    $kv = $part.Split('=', 2)
    if ($kv.Count -ne 2) { continue }
    if ($kv[0].Trim() -ne $ThemeId) { continue }
    $xy = $kv[1].Split(',')
    if ($xy.Count -ne 2) { continue }
    return [pscustomobject]@{
      X = $WinRect.L + [int]$xy[0].Trim()
      Y = $WinRect.T + [int]$xy[1].Trim()
      W = 2; H = 2
    }
  }
  return $null
}

function Switch-Theme {
  param($App, [string]$ThemeId)
  $current = Read-ConfigTheme $script:ThemeStateDir
  # The isolated config is seeded after the baseline, so a matching value is
  # authoritative. No observed-palette shortcut: isolation is mandatory.
  if ($current -eq $ThemeId) {
    Write-Log "Theme already active: $ThemeId"
    return $true, 'already'
  }
  $rect = Get-UiRect $App.Window
  $snap = @(Get-UiSnapshot $App.Window)
  $used = ''
  Assert-SafeActionName ([string]$Strings.themeButtons.$ThemeId) 'theme button'
  Register-Action 'theme' $ThemeId ("from=" + $current)
  $item = Find-ThemeButtonByName $snap $ThemeId
  if ($null -eq $item) {
    # Returning from another page can take a frame longer than the navigation
    # settle; poll briefly for the card's real button before failing.
    $deadline = (Get-Date).AddMilliseconds(2500)
    while ($null -eq $item -and (Get-Date) -lt $deadline) {
      Start-Sleep -Milliseconds 200
      $snap = @(Get-UiSnapshot $App.Window)
      $item = Find-ThemeButtonByName $snap $ThemeId
    }
  }
  if ($null -ne $item) {
    $used = 'uia-name'
    $ok = Invoke-UiElement $item.Element
    if (-not $ok) { $used = 'mouse-name'; Click-Element $App $item }
  } elseif ($AllowThemeBounds) {
    $item = Find-ThemeButtonByBounds $snap $rect $ThemeId
    if ($null -ne $item) {
      $used = 'bounds-card'
      $ok = Invoke-UiElement $item.Element
      if (-not $ok) { $used = 'mouse-card'; Click-Element $App $item }
    } else {
      $override = Get-ThemeRectOverride $ThemeId $rect
      if ($null -ne $override) {
        $used = 'bounds-override'
        Enter-Foreground $App
        Click-Point ($override.X + 1) ($override.Y + 1)
      }
    }
  } else {
    Write-Log "No accessible theme button named '$($Strings.themeButtons.$ThemeId)'; bounds fallback disabled (-AllowThemeBounds)." 'WARN'
  }

  if (-not [string]::IsNullOrWhiteSpace($used)) {
    if (Wait-ConfigTheme $script:ThemeStateDir $ThemeId 3500) {
      Write-Log "Theme switched to $ThemeId via $used"
      return $true, $used
    }
    Write-Log "Theme action ($used) did not update config; retrying with a mouse click" 'WARN'
    if ($null -ne $item) {
      Click-Element $App $item
      if (Wait-ConfigTheme $script:ThemeStateDir $ThemeId 3500) { return $true, 'mouse-retry' }
    }
    if ($AllowThemeBounds) {
      $snap = @(Get-UiSnapshot $App.Window)
      $retry = Find-ThemeButtonByBounds $snap $rect $ThemeId
      if ($null -ne $retry) {
        Click-Element $App $retry
        if (Wait-ConfigTheme $script:ThemeStateDir $ThemeId 3500) { return $true, 'mouse-retry-bounds' }
      }
    }
  }

  if ($RequireThemeButtons) {
    Write-Log "No usable UI theme button for $ThemeId; -RequireThemeButtons forbids config injection." 'WARN'
    return $false, 'no-button'
  }

  # Last resort: isolated config injection + restart. Still verifies rendering
  # and persistence, but does not exercise the button itself. Only the
  # isolated ConfigDir is written; real settings are never touched.
  Write-Log "No usable theme button for $ThemeId; injecting isolated config and restarting" 'WARN'
  Write-ConfigTheme $script:ThemeStateDir $ThemeId
  $winRect = Get-UiRect $App.Window
  $app = Restart-App $App $winRect.W $winRect.H
  $script:App = $app
  if ((Read-ConfigTheme $script:ThemeStateDir) -eq $ThemeId) { return $true, 'config-inject' }
  return $false, 'failed'
}

# ---------------------------------------------------------------- report
function Write-Report {
  param([int]$ExitCode)
  $hard = @($script:Checks | Where-Object { $_.Severity -eq 'hard' -and -not $_.Ok })
  $soft = @($script:Checks | Where-Object { $_.Severity -eq 'soft' -and -not $_.Ok })
  $summary = [pscustomobject]@{
    exe = $Exe
    exeSha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $Exe).Hash
    configDir = $ConfigDir
    configDirHonored = (Read-ConfigTheme $ConfigDir) -ne ''
    outDir = $OutDir
    started = $script:StartedAt.ToString('o')
    finished = (Get-Date).ToString('o')
    exitCode = $ExitCode
    hardFailures = $hard.Count
    softFailures = $soft.Count
    pages = @($script:PageResults)
    themes = @($script:ThemeResults)
    checks = @($script:Checks | ForEach-Object { [pscustomobject]@{ name = $_.Name; ok = $_.Ok; detail = $_.Detail; severity = $_.Severity } })
    safety = [pscustomobject]@{
      realSettingsPath = $script:RealSettingsPath
      realSettingsMutated = $script:RealSettingsMutated
      realAutostartBefore = $script:AutostartBefore
      realAutostartAfter = (Get-AutostartValue)
      actions = @($script:Clicks)
      clickedNav = @($script:Clicks | Where-Object { $_.Kind -eq 'nav' }).Count
      clickedTheme = @($script:Clicks | Where-Object { $_.Kind -eq 'theme' }).Count
    }
    screenshots = @($script:Shots | ForEach-Object {
        [pscustomobject]@{ path = $_.Path; phase = $_.Phase; page = $_.Page; theme = $_.Theme; size = $_.Size; width = $_.Width; height = $_.Height; method = $_.Method; nonDarkRatio = [Math]::Round($_.NonDarkRatio, 4) }
      })
  }
  $summaryPath = Join-Path $OutDir 'results.json'
  $summary | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $summaryPath -Encoding UTF8

  $md = New-Object System.Collections.ArrayList
  $null = $md.Add('# TuneForge UI smoke report')
  $null = $md.Add('')
  $null = $md.Add('- Exe: `' + $Exe + '`')
  $null = $md.Add('- SHA256: `' + $summary.exeSha256 + '`')
  $null = $md.Add('- Config dir: `' + $ConfigDir + '` (honored: ' + $summary.configDirHonored + ')')
  $null = $md.Add('- Real settings: `' + $script:RealSettingsPath + '` (mutated: ' + $script:RealSettingsMutated + ')')
  $null = $md.Add('- Real autostart: before=' + $(if ($null -eq $script:AutostartBefore) { '<absent>' } else { '`' + $script:AutostartBefore + '`' }) + ' unchanged check in Checks')
  $null = $md.Add('- Actions: ' + $script:Clicks.Count + ' allowed (nav + theme only)')
  $null = $md.Add('- Themes: ' + ($script:ThemeIds -join ', ') + ' (default: ' + $script:DefaultTheme + ')')
  $null = $md.Add('- Started: ' + $script:StartedAt.ToString('u'))
  $null = $md.Add('- Result: **' + $(if ($hard.Count -eq 0) { 'PASS' } else { 'FAIL' }) + '** (' + $hard.Count + ' hard, ' + $soft.Count + ' soft failures)')
  $null = $md.Add('')
  $null = $md.Add('## Pages')
  $null = $md.Add('')
  $null = $md.Add('| Size | # | Title | Screenshot | Non-dark |')
  $null = $md.Add('|---|---|---|---|---|')
  foreach ($p in $script:PageResults) {
    $rel = Get-RelPath $OutDir $p.Screenshot
    $null = $md.Add(('| {0} | {1} | {2} | `{3}` | {4} |' -f $p.Size, $p.Index, $p.Title, $rel, $p.NonDark))
  }
  $null = $md.Add('')
  $null = $md.Add('## Themes')
  $null = $md.Add('')
  $null = $md.Add('| Step | Target | Applied | Via | Config theme | Accent winner | Screenshot |')
  $null = $md.Add('|---|---|---|---|---|---|---|')
  foreach ($t in $script:ThemeResults) {
    $rel = if ($t.Screenshot) { Get-RelPath $OutDir $t.Screenshot } else { '' }
    $null = $md.Add(('| {0} | {1} | {2} | {3} | {4} | {5} | `{6}` |' -f $t.Step, $t.Target, $t.Applied, $t.Via, $t.ConfigTheme, $t.AccentWinner, $rel))
  }
  $null = $md.Add('')
  $null = $md.Add('## Checks')
  $null = $md.Add('')
  foreach ($c in $script:Checks) {
    $mark = if ($c.Ok) { 'PASS' } else { 'FAIL' }
    $null = $md.Add(('- **{0}** {1} ({2}) {3}' -f $mark, $c.Name, $c.Severity, $c.Detail))
  }
  $mdPath = Join-Path $OutDir 'report.md'
  [IO.File]::WriteAllLines($mdPath, $md, (New-Object Text.UTF8Encoding($false)))
  Write-Log "Report: $mdPath"
  Write-Log "Summary: $summaryPath"
}

# ---------------------------------------------------------------- cleanup
function Restore-RealSettings {
  if ($null -eq $script:RealSettingsGuard) { return }
  $guard = $script:RealSettingsGuard
  try {
    if ($guard.Existed) {
      $changed = $true
      if (Test-Path -LiteralPath $guard.Path) {
        $now = (Get-FileHash -Algorithm SHA256 -LiteralPath $guard.Path).Hash
        $changed = ($now -ne $guard.Hash)
      }
      if ($changed) {
        [IO.File]::WriteAllBytes($guard.Path, $guard.Bytes)
        Write-Log "Emergency restore of real settings.json after unexpected mutation" 'WARN'
      }
    } else {
      if (Test-Path -LiteralPath $guard.Path) {
        Remove-Item -LiteralPath $guard.Path -Force
        Write-Log "Removed real settings.json that appeared during testing" 'WARN'
      }
    }
  } catch {
    Write-Log "Could not restore real settings: $($_.Exception.Message)" 'ERROR'
  }
}

# ---------------------------------------------------------------- main
$exitCode = 0
try {
  Write-Log '=== TuneForge UI smoke ==='
  Write-Log ("OS: {0}; PowerShell: {1}; screen: {2}x{3}; DPI-aware startup" -f [Environment]::OSVersion.VersionString, $PSVersionTable.PSVersion, [System.Windows.Forms.SystemInformation]::VirtualScreen.Width, [System.Windows.Forms.SystemInformation]::VirtualScreen.Height)
  Write-Log ("Exe: {0} ({1:N1} MB)" -f $Exe, ((Get-Item -LiteralPath $Exe).Length / 1MB))
  Write-Log ("Out: {0}" -f $OutDir)
  Write-Log ("Config: {0}" -f $ConfigDir)

  $configSupport = Test-ConfigDirSupport $Exe
  Add-Check 'exe advertises --config-dir' $configSupport 'binary string hint; empirical probe below is authoritative' 'soft'
  # Isolation is mandatory; never route theme state into the real settings dir.
  $script:ThemeStateDir = $ConfigDir

  # Snapshot real settings and autostart before anything is launched. Bytes are
  # kept only for emergency restoration; any change is a hard failure.
  $realState = Get-RealSettingsState
  $guardBytes = $null
  if ($realState.Exists) { $guardBytes = [IO.File]::ReadAllBytes($script:RealSettingsPath) }
  $script:RealSettingsGuard = [pscustomobject]@{
    Path = $script:RealSettingsPath; Existed = $realState.Exists
    Bytes = $guardBytes; Hash = $realState.Hash
  }
  $script:AutostartBefore = Get-AutostartValue
  Write-Log ("Real settings: {0} (exists={1})" -f $script:RealSettingsPath, $realState.Exists)
  Write-Log ("Real autostart value: {0}" -f $(if ($null -eq $script:AutostartBefore) { '<absent>' } else { $script:AutostartBefore }))

  # Prove --config-dir isolation on a throwaway config before any theme click.
  Test-ConfigIsolation
  if (-not (Test-RealSettingsUnchanged 'isolation probe')) {
    throw 'Real settings changed during the isolation probe. Aborting before any theme click.'
  }

  # The isolated config dir starts empty, so the first launch exercises the
  # build's built-in default theme (Alloy). The config is seeded only after the
  # baseline capture so the later switch cycle stays deterministic.
  $defaultTheme = $script:DefaultTheme
  $preSeededTheme = Read-ConfigTheme $ConfigDir
  $initialTheme = if ([string]::IsNullOrWhiteSpace($preSeededTheme)) { $defaultTheme } else { $preSeededTheme }
  $settingsTitle = [string](($Strings.pages | Where-Object { $_.slug -eq 'nastrojki' } | Select-Object -First 1).title)
  $dashboardTitle = [string](($Strings.pages | Where-Object { $_.slug -eq 'obzor' } | Select-Object -First 1).title)
  Write-Log "Initial theme: $initialTheme"
  $script:App = Start-App -ExePath $Exe -ConfigDirPath $ConfigDir
  Add-Check 'launched own process' ($null -ne $script:App -and -not $script:App.Process.HasExited) ("pid=" + $script:App.Process.Id + " hwnd=" + $script:App.Hwnd.ToInt64())
  Add-UiaLog -Phase 'startup' -Theme $initialTheme -Size 'default' -Window $script:App.Window

  # Observe the real palette on the initial dashboard. This is also the
  # discovery baseline for screenshot colour verification.
  $baselinePath = Join-Path $OutDir 'themes\baseline-dashboard.png'
  $baselineShot = Save-WindowPng $script:App $baselinePath 'baseline-dashboard' $dashboardTitle $initialTheme 'default'
  $observed = ''
  $observedBest = -1
  foreach ($name in $baselineShot.Accents.Keys) {
    if ($baselineShot.Accents[$name] -gt $observedBest) { $observedBest = $baselineShot.Accents[$name]; $observed = $name }
  }
  $accentCounts = ($baselineShot.Accents.GetEnumerator() | ForEach-Object { "$($_.Key):$($_.Value)" }) -join ' '
  if ($observedBest -ge $script:MinAccentPixels -and -not [string]::IsNullOrWhiteSpace($observed)) {
    if ($observed -ne $initialTheme) {
      Write-Log "Configured theme '$initialTheme' but dashboard palette looks like '$observed'; using observed theme" 'WARN'
    }
    $initialTheme = $observed
    $script:ObservedTheme = $observed
  }
  Write-Log "Observed initial theme: $initialTheme (accent samples: $accentCounts)"

  if ([string]::IsNullOrWhiteSpace($preSeededTheme)) {
    # Empty config + no persisted theme => whatever rendered is the default.
    # A confident accent match makes a wrong default a hard failure; an
    # unreadable palette stays soft unless -StrictThemePixels is set.
    $confident = ($observedBest -ge $script:MinAccentPixels -and -not [string]::IsNullOrWhiteSpace($observed))
    $defaultSeverity = if ($confident -or $StrictThemePixels) { 'hard' } else { 'soft' }
    Add-Check ("default theme is $defaultTheme") ($observed -eq $defaultTheme) ("observed=" + $observed + " counts=" + $accentCounts) $defaultSeverity
  }

  if ([string]::IsNullOrWhiteSpace($preSeededTheme)) {
    # Seed the isolated config with what is actually on screen (normally the
    # default Alloy) so the first Switch-Theme target can report "already".
    # A caller-supplied config is left untouched so unrelated fields survive.
    $seedTheme = if (-not [string]::IsNullOrWhiteSpace($observed)) { $observed } else { $defaultTheme }
    Write-ConfigTheme $ConfigDir $seedTheme
  }

  # Phase A: every page at every size.
  $sizeTitles = @{}
  foreach ($sizeSpec in $Sizes) {
    $parts = $sizeSpec.ToLowerInvariant().Split('x')
    if ($parts.Count -ne 2) { throw "Bad size '$sizeSpec'; expected WIDTHxHEIGHT" }
    $width = [int]$parts[0]; $height = [int]$parts[1]
    Write-Log "--- size ${width}x${height} ---"
    $rect = Set-AppSize $script:App $width $height
    Start-Sleep -Milliseconds $SettleMs
    $actualSize = "$($rect.W)x$($rect.H)"
    Write-Log "Actual outer window: $actualSize"
    $settingsTitle = [string](($Strings.pages | Where-Object { $_.slug -eq 'nastrojki' } | Select-Object -First 1).title)
    $dashboardTitle = [string](($Strings.pages | Where-Object { $_.slug -eq 'obzor' } | Select-Object -First 1).title)
    Add-UiaLog -Phase 'size-baseline' -Theme $initialTheme -Size $actualSize -Window $script:App.Window

    $snap = @(Get-UiSnapshot $script:App.Window)
    $rect = Get-UiRect $script:App.Window
    $nav = Get-NavItems $snap $rect
    Add-Check ("navigation items at $actualSize") ($nav.Count -ge 13) ("found " + $nav.Count)
    $pageOrder = Get-PageOrderForTheme $initialTheme
    if ($pageOrder.Count -ne 13) { throw "Page order for theme '$initialTheme' has $($pageOrder.Count) entries, expected 13" }
    $titles = @()
    $hashes = @{}
    for ($i = 0; $i -lt 13; $i++) {
      # The SVG designs paint their page headings, so identity comes from the
      # shell's known navigation order (ui-smoke-strings.json pageOrders), not
      # from an accessible title. Distinct screenshots prove each click landed.
      $target = $pageOrder[$i]
      $navOk = Navigate-NavIndex $script:App $i 500
      Start-Sleep -Milliseconds $SettleMs
      if (-not $navOk) {
        $title = 'unknown-' + ($i + 1)
        $slug = 'page-unknown-' + ($i + 1)
      } else {
        $title = $target.Title
        $slug = $target.Slug
      }
      $titles += $title
      $shotPath = Join-Path $OutDir ('pages\{0}-{1}.png' -f $slug, $actualSize)
      $shot = Save-WindowPng $script:App $shotPath 'pages' $title $initialTheme $actualSize
      $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $shotPath).Hash
      if ($hashes.ContainsKey($hash)) {
        # One retry: a click can occasionally race a focus/shell repaint.
        Write-Log ("page screenshot at index $i ($title) duplicates '$($hashes[$hash])'; retrying navigation") 'WARN'
        [void](Navigate-NavIndex $script:App $i 600)
        Start-Sleep -Milliseconds $SettleMs
        $shot = Save-WindowPng $script:App $shotPath 'pages-retry' $title $initialTheme $actualSize
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $shotPath).Hash
        if ($hashes.ContainsKey($hash)) {
          Write-Log ("page screenshot at index $i ($title) still duplicates '$($hashes[$hash])'") 'WARN'
        }
      }
      if (-not $hashes.ContainsKey($hash)) { $hashes[$hash] = $title }
      $null = $script:PageResults.Add([pscustomobject]@{
          Size = $actualSize; Index = ($i + 1); Title = $title; Slug = $slug; Screenshot = $shotPath
          NonDark = [Math]::Round($shot.NonDarkRatio, 3); Method = $shot.Method; Hash = $hash
        })
      Add-UiaLog -Phase 'page' -Page $title -Theme $initialTheme -Size $actualSize -Window $script:App.Window
    }
    $sizeTitles[$actualSize] = $titles
    Add-Check ("13 pages captured at $actualSize") ($titles.Count -eq 13 -and @($titles | Where-Object { $_ -notlike 'unknown-*' }).Count -eq 13) ("titles=" + ($titles -join ', '))
    Add-Check ("page screenshots distinct at $actualSize") ($hashes.Count -eq 13) ("unique=$($hashes.Count)/13")
  }

  $capturedSizes = @($script:PageResults | ForEach-Object { $_.Size } | Sort-Object -Unique)
  Add-Check 'requested window sizes captured' ($capturedSizes.Count -eq @($Sizes | Sort-Object -Unique).Count) ($capturedSizes -join ', ')

  # Phase B: themes, switch/back, restart.
  if (-not $SkipThemes) {
    Write-Log '--- theme matrix ---'
    $firstParts = $Sizes[0].ToLowerInvariant().Split('x')
    $rw = [int]$firstParts[0]; $rh = [int]$firstParts[1]
    if (-not $settingsTitle) { $settingsTitle = [string](($Strings.pages | Where-Object { $_.slug -eq 'nastrojki' } | Select-Object -First 1).title) }
    if (-not $dashboardTitle) { $dashboardTitle = [string](($Strings.pages | Where-Object { $_.slug -eq 'obzor' } | Select-Object -First 1).title) }
    $rect = Set-AppSize $script:App $rw $rh
    Start-Sleep -Milliseconds $SettleMs
    $onSettings = Navigate-NavIndex $script:App $script:SettingsNavIndex 500
    Add-Check 'settings page reachable' $onSettings ("nav index=" + $script:SettingsNavIndex)
    $null = Save-WindowPng $script:App (Join-Path $OutDir ('themes\settings-baseline.png')) 'settings-baseline' $settingsTitle $initialTheme "$($rect.W)x$($rect.H)"

    # Six-card layout plus legacy retention: every configured theme must still
    # be offered on Settings, including Atelier/Aurora/Classic.
    $settingsSnap = @(Get-UiSnapshot $script:App.Window)
    $offered = @{}
    foreach ($id in $script:ThemeIds) {
      $cardLabel = [string]$Strings.cardTitles.$id
      $buttonLabel = [string]$Strings.themeButtons.$id
      foreach ($e in $settingsSnap) {
        if ([string]::IsNullOrWhiteSpace($e.Name)) { continue }
        $n = $e.Name.Trim()
        if ($n -eq $cardLabel -or $n -eq $buttonLabel) { $offered[$id] = $true; break }
      }
    }
    $missingThemes = @($script:ThemeIds | Where-Object { -not $offered.ContainsKey($_) })
    Add-Check ("all {0} theme cards on settings" -f $script:ThemeIds.Count) ($missingThemes.Count -eq 0) ("offered=" + (($offered.Keys | Sort-Object) -join ', ') + "; missing=" + ($missingThemes -join ', '))
    $missingLegacy = @($script:LegacyThemes | Where-Object { -not $offered.ContainsKey($_) })
    Add-Check 'legacy themes retained on settings' ($missingLegacy.Count -eq 0) ("legacy=" + ($script:LegacyThemes -join ', ') + "; missing=" + ($missingLegacy -join ', '))

    $step = 0
    $lastApplied = $initialTheme
    foreach ($target in $ThemeCycle) {
      $step++
      $app = $script:App
      # Settings is the last-but-one row in all three shell orders.
      [void](Navigate-NavIndex $app $script:SettingsNavIndex 350)
      $ok, $via = Switch-Theme $app $target
      # A config-injection fallback restarts on Dashboard; go back to Settings.
      $app = $script:App
      [void](Navigate-NavIndex $app $script:SettingsNavIndex 350)
      Start-Sleep -Milliseconds $SettleMs
      $configTheme = Read-ConfigTheme $script:ThemeStateDir
      Add-UiaLog -Phase 'theme' -Theme $target -Size "$rw`x$rh" -Window $script:App.Window

      $settingsPath = Join-Path $OutDir ('themes\{0}-settings.png' -f $target.ToLowerInvariant())
      $shot = Save-WindowPng $script:App $settingsPath 'theme-settings' $settingsTitle $target "$rw`x$rh"

      # Dashboard is the visual proof for the accent palette (no theme swatches).
      [void](Navigate-NavIndex $script:App $script:DashboardNavIndex 500)
      Start-Sleep -Milliseconds $SettleMs
      $dashPath = Join-Path $OutDir ('themes\{0}-dashboard.png' -f $target.ToLowerInvariant())
      $dashShot = Save-WindowPng $script:App $dashPath 'theme-dashboard' $dashboardTitle $target "$rw`x$rh"
      $accents = $dashShot.Accents
      $winner = ''
      $best = -1
      foreach ($name in $accents.Keys) {
        if ($accents[$name] -gt $best) { $best = $accents[$name]; $winner = $name }
      }
      $pixelOk = ($winner -eq $target -and $best -ge $script:MinAccentPixels)
      Add-Check ("theme accent $target") $pixelOk ("winner=" + $winner + " counts=" + (($accents.GetEnumerator() | ForEach-Object { "$($_.Key):$($_.Value)" }) -join ' ')) $(if ($StrictThemePixels) { 'hard' } else { 'soft' })
      if ($best -ge $script:MinAccentPixels) { $script:ObservedTheme = $winner }
      $applied = ($ok -and $configTheme -eq $target)
      Add-Check ("theme applied $target") $applied ("via=" + $via + " config=" + $configTheme + " observed=" + $script:ObservedTheme)
      if ($RequireThemeButtons) {
        $uiSwitch = ($via -notin @('config-inject', 'no-button', 'failed'))
        Add-Check ("theme switched via Settings button $target") $uiSwitch ("via=" + $via)
      }
      $null = $script:ThemeResults.Add([pscustomobject]@{
          Step = $step; Target = $target; Applied = $ok; Via = $via; ConfigTheme = $configTheme
          AccentWinner = $winner; Screenshot = $dashPath
        })
      if ($applied) { $lastApplied = $target }
      [void](Navigate-NavIndex $script:App $script:SettingsNavIndex 350)
    }

    # Restart persistence with the same isolated config dir.
    Write-Log '--- restart ---'
    $beforeTheme = Read-ConfigTheme $script:ThemeStateDir
    $app = Restart-App $script:App $rw $rh
    $afterTheme = Read-ConfigTheme $script:ThemeStateDir
    Start-Sleep -Milliseconds $SettleMs
    Add-Check 'restart kept theme in config' ($afterTheme -eq $beforeTheme -and -not [string]::IsNullOrWhiteSpace($afterTheme)) ("before=" + $beforeTheme + " after=" + $afterTheme)
    Add-UiaLog -Phase 'restart' -Theme $afterTheme -Size "$rw`x$rh" -Window $app.Window
    [void](Navigate-NavIndex $app $script:SettingsNavIndex 500)
    $restartSettings = Join-Path $OutDir ('themes\restart-{0}-settings.png' -f $afterTheme.ToLowerInvariant())
    $restartShot = Save-WindowPng $app $restartSettings 'restart-settings' $settingsTitle $afterTheme "$rw`x$rh"
    $dashRestart = Join-Path $OutDir ('themes\restart-{0}-dashboard.png' -f $afterTheme.ToLowerInvariant())
    [void](Navigate-NavIndex $app $script:DashboardNavIndex 500)
    $dashRestartShot = Save-WindowPng $app $dashRestart 'restart-dashboard' $dashboardTitle $afterTheme "$rw`x$rh"
    $winner = ''
    $best = -1
    foreach ($name in $dashRestartShot.Accents.Keys) {
      if ($dashRestartShot.Accents[$name] -gt $best) { $best = $dashRestartShot.Accents[$name]; $winner = $name }
    }
    if ($best -ge $script:MinAccentPixels) { $script:ObservedTheme = $winner }
    Add-Check 'restart rendered the persisted theme' ($winner -eq $afterTheme) ("winner=" + $winner + " expected=" + $afterTheme) $(if ($StrictThemePixels) { 'hard' } else { 'soft' })
    $null = $script:ThemeResults.Add([pscustomobject]@{
        Step = 'restart'; Target = $afterTheme; Applied = ($afterTheme -eq $beforeTheme); Via = 'relaunch'
        ConfigTheme = $afterTheme; AccentWinner = $winner; Screenshot = $dashRestart
      })

    # Sanity: the isolated config dir must actually be used.
    Add-Check 'config-dir isolated settings used' ((Read-ConfigTheme $ConfigDir) -eq $lastApplied) ("dir=" + $ConfigDir + " theme=" + (Read-ConfigTheme $ConfigDir))
  }

  # Every screenshot must have real pixels and a sensible size.
  $badShots = @($script:Shots | Where-Object { $_.NonDarkRatio -lt 0.01 -or $_.Width -lt 300 -or $_.Height -lt 300 })
  Add-Check 'all screenshots non-blank' ($badShots.Count -eq 0) ("bad=" + $badShots.Count)
  $count = $script:Shots.Count
  Add-Check 'screenshot count' ($count -ge (13 * $Sizes.Count)) ("captured=" + $count)

} catch {
  Write-Log ("FATAL: " + $_.Exception.Message + "`n" + $_.ScriptStackTrace) 'ERROR'
  Add-Check 'unhandled error' $false $_.Exception.Message
} finally {
  if (-not $KeepOpen -or $null -eq $script:App) {
    Stop-App $script:App
  } else {
    Write-Log ("Leaving app open: pid={0} hwnd={1}" -f $script:App.Process.Id, $script:App.Hwnd.ToInt64())
  }
  # Final safety audit: the app has exited, so any late settings write is visible.
  [void](Test-RealSettingsUnchanged 'final')
  $autoAfter = Get-AutostartValue
  $autoSame = (($null -eq $script:AutostartBefore -and $null -eq $autoAfter) -or ($script:AutostartBefore -eq $autoAfter))
  Add-Check 'real autostart untouched' $autoSame ("before=" + $(if ($null -eq $script:AutostartBefore) { '<absent>' } else { $script:AutostartBefore }) + " after=" + $(if ($null -eq $autoAfter) { '<absent>' } else { $autoAfter }))
  $badActions = @($script:Clicks | Where-Object { $_.Kind -notin @('nav', 'theme') })
  Add-Check 'only navigation/theme actions performed' ($badActions.Count -eq 0) ("actions=" + $script:Clicks.Count + " disallowed=" + $badActions.Count)
  if ($script:RealSettingsMutated) {
    Write-Log 'Real settings changed during the run; restoring snapshot after recording the hard failure.' 'ERROR'
    Restore-RealSettings
  }
  $hard = @($script:Checks | Where-Object { $_.Severity -eq 'hard' -and -not $_.Ok })
  $exitCode = if ($hard.Count -eq 0) { 0 } else { 1 }
  Write-Report -ExitCode $exitCode
  Write-Host ''
  Write-Host ("RESULT: {0} | {1} screenshots | artifacts: {2}" -f $(if ($exitCode -eq 0) { 'PASS' } else { 'FAIL' }), $script:Shots.Count, $OutDir)
}
exit $exitCode
