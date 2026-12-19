//! One program's keys in a Windows setup's registry (user.reg, Wine's text file): read to back up
//! a Unity game's progress kept there, and put back.
//!
//! The file is sections: `[Software\\\\Company\\\\Game] 1792432430`, `#time=...`, `"name"=value`
//! lines (a long value goes on over lines ending in a backslash), an empty line.

use std::fs;
use std::path::Path;

/// The sections of `text` with whether each is `key` or inside it.
fn sections<'a>(text: &'a str, key: &str) -> Vec<(bool, &'a str)> {
    let want = key.replace('\\', "\\\\").to_lowercase();
    let mut starts: Vec<usize> = text.match_indices("\n[").map(|(i, _)| i + 1).collect();
    if text.starts_with('[') {
        starts.insert(0, 0);
    }
    let first = starts.first().copied().unwrap_or(text.len());
    let mut out = vec![(false, &text[..first])];
    for (i, &at) in starts.iter().enumerate() {
        let part = &text[at..starts.get(i + 1).copied().unwrap_or(text.len())];
        let head = part.lines().next().unwrap_or_default();
        let name = head[1..].rfind(']').map_or("", |end| &head[1..=end]).to_lowercase();
        out.push((name == want || name.strip_prefix(&want).is_some_and(|r| r.starts_with("\\\\")), part));
    }
    out
}

/// The file as text, one character a byte, so nothing in it changes.
fn load(prefix: &Path) -> std::io::Result<String> {
    Ok(fs::read(prefix.join("user.reg"))?.into_iter().map(char::from).collect())
}

/// The key's sections, as they are in the file. None when it has none.
pub fn read(prefix: &Path, key: &str) -> Option<String> {
    let text = load(prefix).ok()?;
    let found: String = sections(&text, &as_file(key)).into_iter().filter(|(ours, _)| *ours).map(|(_, s)| s).collect();
    (!found.is_empty()).then_some(found)
}

/// A name as the file writes it: characters past ASCII as \xNNNN.
fn as_file(key: &str) -> String {
    key.chars().map(|c| if c.is_ascii() { c.to_string() } else { format!("\\x{:04x}", c as u32) }).collect()
}

/// Whether the game keeps anything of its own there, not only what every Unity game does (the
/// window's size, its statistics).
pub fn has_own_values(text: &str) -> bool {
    text.lines().filter_map(|l| l.strip_prefix('"')).any(|l| {
        let name = l.to_lowercase();
        !["unity", "screenmanager", "addressables", "volume"].iter().any(|n| name.starts_with(n))
    })
}

/// Puts the key's sections back as they were. Nothing may be running in the setup: Wine keeps
/// the registry in memory and writes it over the file when it ends.
pub fn write(prefix: &Path, key: &str, saved: &str) -> Result<(), String> {
    if crate::import::in_use(prefix) {
        return Err("Something is still running in its Windows setup. Close the game and try again.".into());
    }
    let file = prefix.join("user.reg");
    let text = load(prefix).map_err(|e| format!("{}: {e}", file.display()))?;
    let bytes: Vec<u8> = put(&text, &as_file(key), saved).chars().map(|c| c as u8).collect();
    let new = prefix.join("user.reg.lobby-new");
    fs::write(&new, bytes).and_then(|()| fs::set_permissions(&new, fs::metadata(&file)?.permissions())).and_then(|()| fs::rename(&new, &file)).map_err(|e| format!("{}: {e}", file.display()))
}

fn put(text: &str, key: &str, saved: &str) -> String {
    let mut out: String = sections(text, key).into_iter().filter(|(ours, _)| !*ours).map(|(_, s)| s).collect();
    if !out.ends_with("\n\n") {
        out.push_str(if out.ends_with('\n') { "\n" } else { "\n\n" });
    }
    out.push_str(saved);
    out
}

/// A backup's copy of the key, as bytes and back.
pub fn to_bytes(text: &str) -> Vec<u8> {
    text.chars().map(|c| c as u8).collect()
}

pub fn from_bytes(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_games_keys_out_and_back() {
        let text = "WINE REGISTRY Version 2\n;; All keys\n\n[Software\\\\Us\\\\Game] 17\n#time=1\n\"level_h1\"=hex:01,\\\n  02\n\n[Software\\\\Us\\\\Game 2] 18\n\"other\"=\"[x]\"\n\n[Software\\\\Us\\\\Game\\\\Sub] 19\n\"a\"=\"b\"\n\n";
        let key = "Software\\Us\\Game";
        let ours: String = sections(text, key).into_iter().filter(|s| s.0).map(|s| s.1).collect();
        assert!(ours.contains("level_h1") && ours.contains("  02") && ours.contains("Sub]") && !ours.contains("other"));
        assert!(has_own_values(&ours));
        assert!(!has_own_values("\"Screenmanager Is Fullscreen mode_h3981298716\"=dword:1\n\"unity.cloud_userid_h2665564582\"=hex:0\n"));
        let newer = text.replace("hex:01", "hex:09");
        let back = put(&newer, key, &ours);
        assert!(back.contains("hex:01") && !back.contains("hex:09") && back.contains("Game 2] 18") && back.starts_with("WINE REGISTRY"));
        // Into a setup that has none of it yet.
        assert!(put("WINE REGISTRY Version 2\n", key, &ours).contains("\n\n[Software\\\\Us\\\\Game] 17"));
    }
}
