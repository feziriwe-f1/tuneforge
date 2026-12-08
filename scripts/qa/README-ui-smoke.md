# TuneForge native UI smoke test

`scripts/ui-smoke.ps1` is a repeatable Windows-native GUI smoke test for
TuneForge (egui). It launches its **own** process, drives the UI through
Windows UI Automation, captures the real window with Win32 `PrintWindow`, and
writes screenshots plus a machine-readable report.

## What it covers

- All 13 pages at two outer window sizes (default `1200x820` and `1040x700`).
- Six designs on the Settings page: **Alloy** (default), **Pulse**, **Ember**
  and the retained legacy **Atelier**, **Aurora**, **Classic**. The cycle is
  **Alloy -> Pulse -> Ember -> Atelier -> Aurora -> Classic -> Alloy**
  (switch through all six and back to the default), using the
  `Включить ...` buttons.
- Default check: the isolated config dir starts empty, so the first launch
  must render **Alloy** without any persisted theme.
- Legacy retention: all three old theme cards and buttons must still be
  present on Settings.
- Restart with the same isolated settings directory, verifies the theme was
  persisted and rendered again.
- Per-state UI Automation dump for discovery/debugging (`uia-elements.jsonl`).
- Screenshot palette checks from the exact `TuneForge-SVG.zip` accents:
  teal `#12675E` (Alloy), cyan `#6CE0FA` (Pulse), peach `#FFBA94` (Ember),
  plus gold `#D4B986` (Atelier), violet `#8B5CF6` (Aurora) and orange
  `#FF8A3D` (Classic), in addition to reading the saved settings JSON.

## Safety guarantees

- **Isolation is validated before any theme click.** A throwaway config is
  seeded with a non-default theme, the app is launched with
  `--config-dir <that dir>`, and the dashboard palette must match the seeded
  theme. If it does not, the run aborts. There is no fallback that writes the
  real `%APPDATA%\TuneForge\settings.json`.
- The real settings file is snapshotted and hashed, never written. A hard
  check fails if its bytes change, including after the app exits. The HKCU
  `Run\TuneForge` autostart value is checked unchanged too.
- `ConfigDir` is rejected if it points inside `%APPDATA%\TuneForge` or is a
  drive root.
- Every action is recorded and must be either a sidebar navigation row or a
  theme button. Destructive labels (`Очистить`, `Удалить`, `Применить`,
  `Сохранить`, `Запустить`, `Оптимизировать`, ...) are refused by name.
- Cleanup, shredder, optimize, autostart, report-save and uninstall actions
  are never touched.
- Bounds/coordinate clicking for theme cards is **off by default**; a missing
  accessible button fails instead of clicking an unknown control. Enable only
  after inspecting a UIA dump with `-AllowThemeBounds`.

## Requirements

- Windows 10/11, Windows PowerShell 5.1 (or PowerShell 7).
- A built `tuneforge.exe` that supports `--config-dir <dir>` for full
  isolation. Builds without it are rejected by the preflight probe.
- Files: `scripts/ui-smoke.ps1`, `scripts/qa/ui-smoke-strings.json` and
  `scripts/qa/check-theme-palette.ps1` (page titles, theme labels, accents and
  forbidden action names live in the JSON so they are easy to adjust).

Build first:

```powershell
cargo build --release
```

Static palette check (no GUI, no app launch):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\qa\check-theme-palette.ps1
```

It parses `ui-smoke-strings.json`, confirms the six designs and Alloy default,
checks the retained legacy set, and verifies that the Alloy/Pulse/Ember accents
appear verbatim in `assets/themes/*.svg`. Run it before the GUI smoke test.

## Final-build invocation

Run the acceptance wrapper from the repository root:

```bat
scripts\qa\run-final-smoke.cmd
```

That is equivalent to:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\ui-smoke.ps1 `
  -Exe target\release\tuneforge.exe `
  -OutDir target\ui-smoke\final `
  -Sizes 1200x820,1040x700 `
  -ThemeCycle Alloy,Pulse,Ember,Atelier,Aurora,Classic,Alloy `
  -StrictThemePixels `
  -RequireThemeButtons
```

`-StrictThemePixels` makes accent mismatches and a wrong default theme hard
failures. `-RequireThemeButtons` forbids the config-injection fallback, so
every design must switch through a real Settings button. Exit code `0` means
every hard check passed; `1` means at least one failed. An optional first
argument to the `.cmd` sets a different artifact directory.

## Usage

From the repository root:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\ui-smoke.ps1
```

Default artifacts go to `target\ui-smoke\<timestamp>\` (git-ignored).

Common options:

```powershell
# explicit exe / artifact dir / isolated config dir
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\ui-smoke.ps1 `
  -Exe target\release\tuneforge.exe `
  -OutDir target\ui-smoke\my-run `
  -ConfigDir "$env:TEMP\tf-smoke-manual"

# one size, custom theme order: new themes first, legacy retained last
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\ui-smoke.ps1 `
  -Sizes 1200x820 -ThemeCycle Pulse,Ember,Alloy,Atelier,Aurora,Classic,Alloy

# pages only, leave the app open on the last state
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\ui-smoke.ps1 -SkipThemes -KeepOpen

# bounds fallback only if a future custom-painted theme button exposes no UIA
# name; opt in explicitly. Offsets are physical pixels from the window's
# top-left corner.
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\ui-smoke.ps1 `
  -AllowThemeBounds `
  -ThemeButtonRects "Alloy=420,300;Pulse=760,300;Ember=1100,300;Atelier=420,560;Aurora=760,560;Classic=1100,560"
```

Run via cmd wrapper if that is more convenient:

```bat
scripts\qa\run-ui-smoke.cmd -OutDir target\ui-smoke\manual
```

## How clicking works

1. Navigation: mouse click on the 13 sidebar rows in AccessKit document order.
   The SVG designs paint their nav labels and page headings, so a page is
   identified by its position in `pageOrders` (per shell), not by an
   accessible title. Rows are only accepted inside the left rail with the
   expected size; a named row must be a known page title.
2. Theme buttons: accessible name (`Включить Alloy`, `Включить Pulse`,
   `Включить Ember`, `Включить Atelier`, `Включить Aurora`,
   `Включить Классику`) first, `InvokePattern` or mouse. If a build
   custom-paints them without accessibility names, `-AllowThemeBounds` maps
   the clickable card-area controls to the theme title columns by bounds
   (both axes, so a two-row six-card grid works). `-ThemeButtonRects` is the
   final explicit override when that flag is enabled.
3. Each switch is verified by the theme value in the isolated
   `settings.json` and by counting accent pixels in the dashboard screenshot.
4. `-RequireThemeButtons` (used by the final wrapper) fails any theme that
   needed config injection instead of a real button.

## Artifacts

```
target\ui-smoke\<timestamp>\
  report.md                 human-readable summary + PASS/FAIL checks
  results.json              structured results (pages, themes, checks, safety)
  ui-smoke.log              full run log
  uia-elements.jsonl        UIA tree per page/theme state (discovery baseline)
  isolation-probe\probe-dashboard.png
  pages\<slug>-<size>.png   13 pages x 2 sizes
  themes\baseline-dashboard.png
  themes\settings-baseline.png
  themes\<theme>-settings.png
  themes\<theme>-dashboard.png
  themes\restart-<theme>-settings.png
  themes\restart-<theme>-dashboard.png
```

`results.json` includes a `safety` block: real settings path and mutation
flag, autostart before/after, and the audited action list.

Exit code `0` means all hard checks passed; `1` means a hard check failed.
Soft failures (for example an unreadable accent sample when not using
`-StrictThemePixels`) do not change the exit code but are listed in the report.

## Adjusting labels

`scripts/qa/ui-smoke-strings.json` contains:

- `defaultTheme` – theme a fresh install must start with (`Alloy`),
- `themes` – canonical theme order on the Settings page,
- `pages` – title -> filename slug for all 13 pages,
- `pageOrders` / `themePageOrder` – per-shell sidebar order for the design,
  Atelier and standard shells; each list must contain 13 unique page slugs,
- `cardTitles` / `themeButtons` – theme card names and button accessible
  names for all six designs,
- `legacyThemes` – themes that must remain available (`Atelier`, `Aurora`,
  `Classic`),
- `legacyApplyButton` – old builds' "Применить" text (informational),
- `forbiddenActionNames` – substrings that are never activated,
- `accents` – exact SVG accent RGB per theme for screenshot verification,
- `accentTolerance` / `minAccentPixels` – palette-match tolerance and the
  minimum sample count for a confident winner.

If a future UI renames a page or theme button, update the JSON; no code edit
is needed. Keep the file UTF-8.
