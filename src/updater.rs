//! Windows Package Manager (winget): list available upgrades and install them.
//!
//! Everything runs in a background thread and reports back through an mpsc
//! channel; the UI only polls. Winget writes UTF-8 (even on a Russian locale),
//! and its upgrade table is column-aligned with runs of 2+ spaces between
//! fields, which is what `parse` relies on.
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use crate::elevate;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateItem {
    pub name: String,
    pub id: String,
    pub current: String,
    pub available: String,
    pub source: String,
}

#[derive(Debug)]
pub enum UpdMsg {
    /// Result of `winget upgrade` listing.
    Listed(Result<Vec<UpdateItem>, String>),
    /// Result of an install run (label describes what was updated).
    Installed(Result<(), String>, String),
}

fn winget_cmd(args: &[&str]) -> Command {
    let mut c = Command::new("winget");
    c.args(args);
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

pub fn available() -> bool {
    winget_cmd(&["--version"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// List packages with a pending upgrade.
pub fn list_updates() -> Result<Vec<UpdateItem>, String> {
    let out = winget_cmd(&[
        "upgrade",
        "--include-unknown",
        "--accept-source-agreements",
        "--disable-interactivity",
    ])
    .output()
    .map_err(|e| format!("Не удалось запустить winget: {e}"))?;

    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = tail(&stderr);
        let detail = if detail.is_empty() {
            tail(&stdout)
        } else {
            detail
        };
        return Err(if detail.is_empty() {
            "winget завершился с ошибкой".to_string()
        } else {
            detail
        });
    }
    Ok(parse(&stdout))
}

fn tail(s: &str) -> String {
    s.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim().chars().take(180).collect())
        .unwrap_or_default()
}

/// Parse the aligned `winget upgrade` table.
///
/// Header names are localized ("Имя"/"Name"), so the dashed separator is used
/// to find the header, then every line is sliced at the header's column
/// offsets. Long names can be separated from the next column by a single
/// space, which is why splitting on whitespace alone is unreliable.
pub fn parse(text: &str) -> Vec<UpdateItem> {
    let mut items = Vec::new();
    let mut in_table = false;
    let mut starts: Option<Vec<usize>> = None;
    let mut prev_nonempty: Option<&str> = None;
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r').trim();
        if line.is_empty() {
            if in_table {
                break;
            }
            continue;
        }
        let is_rule = line.chars().filter(|c| *c == '-').count() >= 10
            && line.chars().all(|c| c == '-' || c == ' ');
        if is_rule {
            starts = prev_nonempty.map(header_starts).filter(|s| s.len() >= 4);
            in_table = true;
            continue;
        }
        if !in_table {
            prev_nonempty = Some(line);
            continue;
        }
        let cols = match &starts {
            Some(s) => slice_columns(line, s),
            None => split_columns(line),
        };
        if cols.len() < 4 {
            continue;
        }
        let name = cols[0].trim();
        let id = cols[1].trim();
        if name.is_empty() || id.is_empty() {
            continue;
        }
        items.push(UpdateItem {
            name: name.to_string(),
            id: id.to_string(),
            current: cols[2].trim().to_string(),
            available: cols[3].trim().to_string(),
            source: cols
                .get(4)
                .map(|s| s.trim().to_string())
                .unwrap_or_default(),
        });
    }
    items
}

/// Character offsets where header tokens start; winget aligns every column to
/// these positions.
fn header_starts(header: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut in_token = false;
    for (i, ch) in header.chars().enumerate() {
        if ch == ' ' {
            in_token = false;
        } else if !in_token {
            starts.push(i);
            in_token = true;
        }
    }
    starts
}

fn slice_columns(line: &str, starts: &[usize]) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    for (i, &s) in starts.iter().enumerate() {
        let e = starts.get(i + 1).copied().unwrap_or(chars.len());
        if s >= chars.len() {
            out.push(String::new());
            continue;
        }
        let e = e.min(chars.len());
        out.push(chars[s..e].iter().collect::<String>().trim().to_string());
    }
    out
}

/// Split a winget table row on runs of two or more spaces.
/// Single spaces inside names ("Happ - Proxy Utility") are preserved.
fn split_columns(s: &str) -> Vec<String> {
    let mut cols = Vec::new();
    let mut cur = String::new();
    let mut spaces = 0usize;
    for ch in s.chars() {
        if ch == ' ' {
            spaces += 1;
            continue;
        }
        if !cur.is_empty() {
            if spaces >= 2 {
                cols.push(cur.trim_end().to_string());
                cur.clear();
            } else if spaces == 1 {
                cur.push(' ');
            }
        }
        spaces = 0;
        cur.push(ch);
    }
    if !cur.trim().is_empty() {
        cols.push(cur.trim_end().to_string());
    }
    cols
}

/// Try a normal winget install; if it fails because of permissions, retry with
/// UAC elevation (the user sees the standard consent prompt).
fn run_install(args: &[&str]) -> Result<(), String> {
    match winget_cmd(args).output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let detail = {
                let d = tail(&stderr);
                if d.is_empty() {
                    tail(&stdout)
                } else {
                    d
                }
            };
            let code = out.status.code().unwrap_or(-1);
            let msg = format!("winget (код {code}): {detail}");
            if elevate::needs_admin(&msg) {
                match elevate::run_elevated_wait("winget.exe", args) {
                    Ok(0) => Ok(()),
                    Ok(c) => Err(format!("{msg} · с правами администратора: код {c}")),
                    Err(e) => Err(format!("{msg} · {e}")),
                }
            } else {
                Err(msg)
            }
        }
        Err(e) => Err(format!("Не удалось запустить winget: {e}")),
    }
}

/// Spawn a listing job.
pub fn spawn_list() -> Receiver<UpdMsg> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(UpdMsg::Listed(list_updates()));
    });
    rx
}

/// Spawn `winget upgrade` for one package (`id`), or for everything (`None`).
pub fn spawn_install(id: Option<String>, label: String) -> Receiver<UpdMsg> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut args: Vec<&str> = vec![
            "upgrade",
            "--include-unknown",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ];
        match &id {
            Some(pkg) => {
                args.push("--id");
                args.push(pkg);
                args.push("--exact");
            }
            None => args.push("--all"),
        }
        let result = run_install(&args);
        let _ = tx.send(UpdMsg::Installed(result, label));
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    const RU: &str = "Имя                             ИД                          Версия               Доступно            Источник\r\n\
-------------------------------------------------------------------------------------------------------------\r\n\
AdsPower Global 8.9.23          AdsPower.AdsPower           8.9.23               8.11.17             winget\r\n\
Happ - Proxy Utility 4.8.3(640) Happ.Happ                   < 4.8.11             4.8.14              winget\r\n\
Unity 6000.6.11f1               Unity.Unity.6000            6000.6.11f1          6000.6.12f1         winget\r\n\
Доступны обновления: 3.\r\n";

    #[test]
    fn parses_russian_table() {
        let items = parse(RU);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].id, "AdsPower.AdsPower");
        assert_eq!(items[0].current, "8.9.23");
        assert_eq!(items[0].available, "8.11.17");
        assert_eq!(items[0].source, "winget");
        assert_eq!(items[1].name, "Happ - Proxy Utility 4.8.3(640)");
        assert_eq!(items[1].current, "< 4.8.11");
        assert_eq!(items[2].id, "Unity.Unity.6000");
    }

    #[test]
    fn parses_english_table() {
        let text = "Name               Id                  Version  Available  Source\n\
---------------------------------------------------------------------\n\
GitHub CLI         GitHub.cli          2.106.0  2.106.1    winget\n\
7-Zip 24.09        7zip.7zip           24.09    25.01      winget\n";
        let items = parse(text);
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].name, "7-Zip 24.09");
        assert_eq!(items[1].available, "25.01");
    }

    #[test]
    fn no_updates_yields_empty() {
        assert!(parse("No installed package found matching input criteria.\r\n").is_empty());
        assert!(parse("Не найдено ни одного пакета.\r\n").is_empty());
        assert!(parse("").is_empty());
    }

    #[test]
    fn splits_single_spaces_inside_names() {
        let cols =
            split_columns("Happ - Proxy Utility 4.8.3(640)  Happ.Happ  < 4.8.11  4.8.14  winget");
        assert_eq!(cols.len(), 5);
        assert_eq!(cols[0], "Happ - Proxy Utility 4.8.3(640)");
        assert_eq!(cols[2], "< 4.8.11");
    }

    #[test]
    fn parses_table_without_source_column() {
        let text = "Name        Id          Version  Available\n\
-----------------------------------------------\n\
Tool A      Vendor.A    1.0      1.1\n";
        let items = parse(text);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].source, "");
        assert_eq!(items[0].available, "1.1");
    }

    #[test]
    fn stops_at_the_blank_line_before_the_summary() {
        let text = "Name      Id        Version  Available  Source\n\
---------------------------------------------------------\n\
Tool A    Vendor.A  1.0      1.1        winget\n\
\n\
2 upgrades available.\n";
        assert_eq!(parse(text).len(), 1);
    }

    #[test]
    fn skips_rows_with_an_empty_identifier() {
        let text = "Name      Id        Version  Available  Source\n\
---------------------------------------------------------\n\
Tool A              1.0      1.1        winget\n\
Tool B    Vendor.B  2.0      2.1        winget\n";
        let items = parse(text);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "Tool B");
    }

    #[test]
    fn handles_cyrillic_rows_without_panicking_on_char_boundaries() {
        let text = "Имя                     ИД                Версия  Доступно  Источник\n\
--------------------------------------------------------------------------------\n\
Программа — тест         Vendor.Ru         1.0     1.1       winget\n";
        let items = parse(text);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "Программа — тест");
        assert_eq!(items[0].current, "1.0");
    }

    #[test]
    fn header_offsets_match_sliced_columns() {
        let header = "Name            Id              Version  Available  Source";
        let starts = header_starts(header);
        assert_eq!(starts.len(), 5);
        let cols = slice_columns(
            "Very Long Tool  Vendor.VeryLong 1.0      1.1        winget",
            &starts,
        );
        assert_eq!(cols[0], "Very Long Tool");
        assert_eq!(cols[1], "Vendor.VeryLong");
        assert_eq!(cols[4], "winget");
    }

    #[test]
    fn tail_returns_the_last_non_empty_line_and_caps_its_length() {
        assert_eq!(tail("a\n\n  b  \n\n"), "b");
        assert_eq!(tail(""), "");
        let long = "x".repeat(400);
        assert_eq!(tail(&long).chars().count(), 180);
        // Truncation is by chars, not bytes.
        let unicode = "я".repeat(400);
        assert_eq!(tail(&unicode).chars().count(), 180);
    }

    #[test]
    fn parses_into_exactly_the_visible_row_count() {
        // Declared totals are a contract: parsing must not invent or drop rows.
        let items = parse(RU);
        assert_eq!(items.len(), 3);
        // "Доступны обновления: 3." must not appear as a package row.
        assert!(items.iter().all(|i| i.id.contains('.')));
    }
}
