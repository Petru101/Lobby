//! The Steam runtime Windows games run in outside Steam (umu keeps it in ~/.local/share/umu),
//! kept up to date before a protected start. umu updates it itself at every start, but a game's
//! sandbox has only a throwaway layer over that folder: the update (175 MB) was downloaded at
//! every start and lost each time. So it's updated here, outside the sandbox, and the game's
//! umu is told to leave it alone.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Whether a command's word is umu-run: the system's, or a copy of gamefix's or Lobby's, whose
/// real name ends in its version (umu-run-1.4.4).
pub fn is_umu(word: &str) -> bool {
    let name = word.rsplit('/').next().unwrap_or_default();
    name == "umu-run" || name.strip_prefix("umu-run-").is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
}

/// umu's folder for a runtime and its name in VERSIONS.txt, by the number a Proton asks for.
fn runtime(appid: &str) -> Option<(&'static str, &'static str)> {
    match appid {
        "1391110" => Some(("steamrt2", "soldier")),
        "1628350" => Some(("steamrt3", "sniper")),
        "4183110" => Some(("steamrt4", "steamrt4")),
        _ => None,
    }
}

/// The runtime a Proton folder's toolmanifest.vdf asks for.
fn asked_for(manifest: &str) -> Option<(&'static str, &'static str)> {
    let line = manifest.lines().find(|l| l.contains("\"require_tool_appid\""))?;
    runtime(line.split('"').nth(3)?)
}

/// A runtime's version in its VERSIONS.txt.
fn version(versions: &str, name: &str) -> Option<String> {
    versions.lines().filter_map(|l| l.split_once('\t')).find(|(n, _)| n.trim() == name).and_then(|(_, rest)| Some(rest.split('\t').next()?.trim().to_string()))
}

/// "4.0.20261209.273066" as numbers, to compare; None for anything else.
fn numbers(version: &str) -> Option<Vec<u64>> {
    version.trim().split('.').map(|n| n.parse().ok()).collect()
}

fn installed(dir: &Path, name: &str) -> Option<Vec<u64>> {
    numbers(&version(&fs::read_to_string(dir.join("VERSIONS.txt")).ok()?, name)?)
}

/// Whether a program runs from the runtime now. umu replaces the whole folder: a game still
/// loading files from the old one would miss them. By the end of the path: a home is also
/// reached by other names (Bazzite's /home and /var/home).
fn in_use(folder: &str) -> bool {
    let within = format!("/.local/share/umu/{folder}/");
    fs::read_dir("/proc").into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().parse::<u32>().is_ok()).any(|e| {
        fs::read_link(e.path().join("exe")).is_ok_and(|x| x.to_string_lossy().contains(&within)) || fs::read(e.path().join("cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains(&within))
    })
}

/// Updates (or first installs) the runtime the command's Proton needs, when there's a newer one
/// and no game uses it. `tools`: the folders Protons are in, for one given by name only.
/// Whatever fails here, the game starts with the runtime there is.
pub fn update(words: &[String], env: &[(String, String)], home: &Path, tools: &[PathBuf]) {
    let Some(umu) = words.iter().find(|w| is_umu(w)) else { return };
    let var = |name: &str| {
        let word = words.iter().take_while(|w| *w != umu).filter_map(|w| w.split_once('=')).filter(|(k, _)| *k == name).last().map(|(_, v)| v.to_string());
        word.or_else(|| env.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())).or_else(|| std::env::var(name).ok())
    };
    if var("UMU_RUNTIME_UPDATE").as_deref() == Some("0") {
        return;
    }
    let Some(proton) = var("PROTONPATH").filter(|p| !p.is_empty()) else { return };
    let manifest = std::iter::once(PathBuf::from(&proton)).filter(|p| p.is_absolute()).chain(tools.iter().map(|t| t.join(&proton))).find_map(|p| fs::read_to_string(p.join("toolmanifest.vdf")).ok());
    let Some((folder, name)) = manifest.as_deref().and_then(asked_for) else { return };
    let dir = home.join(".local/share/umu").join(folder);
    let url = format!("https://repo.steampowered.com/{folder}/images/latest-public-beta.txt");
    let out = Command::new("curl").args(["-fsSL", "--max-time", "5"]).arg(&url).stdin(Stdio::null()).stderr(Stdio::null()).output();
    let Some(latest) = out.ok().filter(|o| o.status.success()).and_then(|o| numbers(&String::from_utf8_lossy(&o.stdout))) else { return };
    let before = installed(&dir, name);
    if before.as_ref().is_some_and(|b| *b >= latest) {
        return;
    }
    if in_use(folder) {
        crate::log::line(&format!("{folder}: a newer one is out, updated once no game uses it"));
        return;
    }
    eprintln!("Updating the Steam runtime Windows games run in ({folder})...");
    // Any program will do: umu updates the runtime first, then runs it there.
    let done = crate::log::timed(&format!("{folder}: update"), || {
        Command::new(umu)
            .arg("true")
            .envs(env.iter().cloned())
            .env("PROTONPATH", &proton)
            .env("UMU_NO_PROTON", "1")
            .env("GAMEID", "umu-default")
            .env("WINEPREFIX", std::env::temp_dir().join("lobby-no-prefix"))
            .stdin(Stdio::null())
            .output()
    });
    if installed(&dir, name).is_some_and(|now| now >= latest) {
        eprintln!("Updated.");
        return;
    }
    let said = done.map(|o| String::from_utf8_lossy(&o.stderr).into_owned()).unwrap_or_else(|e| e.to_string());
    let why = said.lines().rev().find(|l| l.contains("rror")).or(said.lines().next_back()).unwrap_or_default();
    eprintln!("It couldn't be updated: the one there is used.");
    crate::log::line(&format!("{folder}: not updated: {why}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn umu_by_any_of_its_names() {
        assert!(["umu-run", "/usr/bin/umu-run", "/h/.local/share/lobby/tools/umu-run-1.4.4"].iter().all(|w| is_umu(w)));
        assert!(["/g/umu-runner.exe", "X=umu", "/h/umu-run-1.4.4/game.exe"].iter().all(|w| !is_umu(w)));
    }

    #[test]
    fn versions() {
        let text = "#Name\tVersion\t\tRuntime\tRuntime_Version\tComment\ndepot\t4.0.20261110.268882\t\t\t# Overall version number\nscripts\t0.20261110.0\t\t\t# x\nsteamrt4\t4.0.20261110.268882\tsteamrt4\t4.0.20261110.268882\t# y\n";
        let here = numbers(&version(text, "steamrt4").unwrap()).unwrap();
        assert!(here < numbers("4.0.20261209.273066\n").unwrap());
        assert!(here >= numbers("4.0.20261110.268882").unwrap());
        assert_eq!(version(text, "sniper"), None);
        assert_eq!(numbers("<html>"), None);
    }

    #[test]
    fn what_a_proton_asks_for() {
        assert_eq!(asked_for("\"manifest\"\n{\n  \"version\" \"2\"\n  \"require_tool_appid\" \"4183110\"\n}"), Some(("steamrt4", "steamrt4")));
        assert_eq!(asked_for("  \"require_tool_appid\" \"1628350\""), Some(("steamrt3", "sniper")));
        assert_eq!(asked_for("\"version\" \"2\""), None);
    }
}
