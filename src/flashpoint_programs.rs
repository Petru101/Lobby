//! What starts each kind of game in Flashpoint: its Flash player, or the browsers, players and
//! scripts it brings for everything else (HTML5, Unity, Shockwave, Java...), chosen as its own
//! launcher does on Linux.

use std::fs;
use std::io;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

/// Flashpoint's server and the one for older games' files, as its programs have them written in.
const PROXY: &str = "22500";
const OLDER: &str = "22600";

#[derive(Debug, PartialEq)]
pub enum Program {
    /// The Flash player Lobby's own list plays in.
    Player,
    /// A Windows program, and a script, by their path in Flashpoint's folder.
    Windows(PathBuf),
    Script(PathBuf),
    /// A window of Flashpoint's launcher with only the game in it.
    Launcher,
}

/// Its launcher's own swaps on Linux (preferences.json, which only exists once it was opened).
const SWAPS: [(&str, &str); 9] = [
    ("Basilisk-Portable/Basilisk-Portable.exe", "startBasilisk.sh"),
    ("fpnavigator-portable/FPNavigator.exe", "startBasilisk.sh"),
    ("startChrome87.sh", "startChrome.sh"),
    ("startChrome_x64.sh", "startChrome.sh"),
    ("startNoteWorthyComposer.sh", "startScorch.sh"),
    ("FlashpointSecurePlayer.exe", "FlashpointSecurePlayer.sh"),
    ("startASAPWebshow.sh", "startNetscape.sh"),
    ("startBlaxxun44.sh", "startCosmo211.sh"),
    ("startSurroundVideo.sh", "startNetscape.sh"),
];

/// The settings of Flashpoint's browser, and what Lobby adds: a game stopped from Lobby counts as
/// a crash, and the next one would open with the last one's page beside it.
const BROWSER: &str = "FPSoftware/fpnavigator-portable/Bin/flashpointnavigator/mozilla.cfg";
const NO_OLD_PAGES: &str = "\ndefaultPref(\"browser.sessionstore.resume_from_crash\", false);\n";

/// What starts a game, from the program its catalogue names. None when Flashpoint has nothing
/// for it on Linux.
pub fn program(root: &Path, named: &str) -> Option<Program> {
    if named == ":browser-mode:" {
        return root.join("Launcher/flashpoint-launcher").is_file().then_some(Program::Launcher);
    }
    let named = named.replace('\\', "/");
    let mut path = named.strip_prefix("FPSoftware/")?.to_string();
    if path == "Flash/flashplayer_32_sa.exe" {
        return Some(Program::Player);
    }
    if let Some(name) = path.strip_suffix(".bat") {
        path = format!("{name}.sh");
    }
    if let Some((_, to)) = SWAPS.iter().find(|(from, _)| from.eq_ignore_ascii_case(&path)) {
        path = to.to_string();
    }
    let file = on_disk(root, Path::new("FPSoftware").join(path))?;
    match file.extension()?.to_str()? {
        "sh" => Some(Program::Script(file)),
        "exe" => Some(Program::Windows(file)),
        _ => None,
    }
}

/// A file's path as it's spelled on the disk: the catalogue's is Windows', in any case.
fn on_disk(root: &Path, path: PathBuf) -> Option<PathBuf> {
    let mut found = PathBuf::new();
    for part in path.iter() {
        if part == ".." {
            return None;
        }
        if !root.join(&found).join(part).exists() {
            let name = fs::read_dir(root.join(&found)).ok()?.flatten().map(|e| e.file_name()).find(|n| n.eq_ignore_ascii_case(part))?;
            found.push(name);
        } else {
            found.push(part);
        }
    }
    root.join(&found).is_file().then_some(found)
}

/// A game's command split into words as its launcher has a shell do it: nothing is special but
/// quotes, and an odd single quote outside double ones is an apostrophe.
pub fn words(command: &str) -> Vec<String> {
    let single = command.matches('\'').count() % 2 == 0;
    let (mut out, mut word, mut within) = (Vec::new(), None::<String>, None::<char>);
    for c in command.chars() {
        match within {
            Some(q) if c == q => within = None,
            None if c == '"' || (c == '\'' && single) => {
                within = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => out.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    out
}

/// Flashpoint's folder as one game sees it: links to the real one, but for the few files that
/// name its server's ports, written with this game's own. So a game runs beside Flashpoint, or
/// another game, and what its programs save goes where they save it for Flashpoint.
pub fn view(root: &Path, at: &Path, proxy: u16, older: u16) -> io::Result<()> {
    let _ = fs::remove_dir_all(at);
    open(root, at, Path::new("FPSoftware"))?;
    let in_software = |f: &Path| Path::new("FPSoftware").join(f);
    let mut ported: Vec<PathBuf> = ["preferences.json", BROWSER, "FPSoftware/Netscape4/Users/default/prefs.js"].map(PathBuf::from).into();
    let software = root.join("FPSoftware");
    for e in fs::read_dir(&software)?.flatten() {
        if e.path().extension().is_some_and(|x| x == "sh") {
            ported.push(in_software(Path::new(&e.file_name())));
        }
    }
    for e in fs::read_dir(software.join("Shockwave")).into_iter().flatten().flatten().filter(|e| e.path().is_dir()) {
        let player = Path::new("Shockwave").join(e.file_name());
        // Where Shockwave games keep what they save, made on the first save.
        fs::create_dir_all(software.join(&player).join("Prefs"))?;
        ported.push(in_software(&player.join("port.txt")));
    }
    // These look for the program they start, and for Flashpoint's settings, from the folder
    // they're started in, which must be the game's.
    for folder in ["FPSoftware/OldCPUSimulator", "Launcher"].map(Path::new) {
        if root.join(folder).is_dir() {
            open(root, at, folder)?;
        }
    }
    for file in ported.iter().filter(|f| root.join(f).is_file()) {
        let text = fs::read(root.join(file))?;
        let mut own = replace(&replace(&text, PROXY, proxy), OLDER, older);
        if file == Path::new(BROWSER) {
            own.extend(NO_OLD_PAGES.bytes());
        }
        if own == text {
            continue;
        }
        open(root, at, file.parent().unwrap_or(Path::new("")))?;
        fs::remove_file(at.join(file))?;
        fs::write(at.join(file), own)?;
        fs::set_permissions(at.join(file), fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Makes a folder of the view a real one, and those above it, with a link to each thing in them.
fn open(root: &Path, at: &Path, folder: &Path) -> io::Result<()> {
    // From the top: through a link above it, the real one would pass for the game's own.
    if let Some(above) = folder.parent() {
        open(root, at, above)?;
    }
    let own = at.join(folder);
    match fs::symlink_metadata(&own) {
        Ok(m) if m.is_dir() => return Ok(()),
        Ok(_) => fs::remove_file(&own)?,
        Err(_) => {}
    }
    fs::create_dir_all(&own)?;
    // (Not the folder the views themselves are in.)
    for e in fs::read_dir(root.join(folder))?.flatten().filter(|e| e.file_name() != "lobby-setups") {
        symlink(e.path(), own.join(e.file_name()))?;
    }
    Ok(())
}

/// Swaps a port in a file whose text may be in any encoding.
fn replace(text: &[u8], from: &str, to: u16) -> Vec<u8> {
    let (from, to, mut out, mut i) = (from.as_bytes(), to.to_string(), Vec::with_capacity(text.len()), 0);
    while i < text.len() {
        if text[i..].starts_with(from) {
            out.extend(to.bytes());
            i += from.len();
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flashpoint(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("lobby-fp-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (file, text) in [
            ("preferences.json", "\"browserModeProxy\": \"localhost:22500\""),
            ("FPSoftware/startBasilisk.sh", "wine"),
            ("FPSoftware/startChrome.sh", "--proxy-server='127.0.0.1:22500'"),
            ("FPSoftware/Shockwave/PJ101/SPR.exe", ""),
            ("FPSoftware/Shockwave/PJ101/port.txt", "22500"),
            ("FPSoftware/Flash/flashplayer_7_sa.exe", ""),
            ("FPSoftware/fpnavigator-portable/User/prefs.js", "22500"),
            ("FPSoftware/fpnavigator-portable/Bin/flashpointnavigator/mozilla.cfg", "pref(\"port\", 22500); // \u{e9} 22600"),
        ] {
            fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            fs::write(root.join(file), text).unwrap();
        }
        root
    }

    #[test]
    fn finds_what_starts_each_kind() {
        let root = flashpoint("kinds");
        let script = |f: &str| Some(Program::Script(format!("FPSoftware/{f}").into()));
        assert_eq!(program(&root, r"FPSoftware\Flash\flashplayer_32_sa.exe"), Some(Program::Player));
        assert_eq!(program(&root, r"FPSoftware\fpnavigator-portable\fpnavigator.exe"), script("startBasilisk.sh"));
        assert_eq!(program(&root, r"FPSoftware\StartChrome.bat"), script("startChrome.sh"));
        assert_eq!(program(&root, r"FPSoftware\startChrome_x64.bat"), script("startChrome.sh"));
        assert_eq!(program(&root, "FPSoftware/Shockwave/PJ101/SPR.exe"), Some(Program::Windows("FPSoftware/Shockwave/PJ101/SPR.exe".into())));
        for missing in [r"FPSoftware\startActiveX.bat", r"FPSoftware\..\..\evil.exe", ":message:", "", ":browser-mode:"] {
            assert_eq!(program(&root, missing), None, "{missing}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn splits_a_command_as_a_shell_would() {
        assert_eq!(words("5.x http://a.com/b.html?c=1&d=$2"), ["5.x", "http://a.com/b.html?c=1&d=$2"]);
        assert_eq!(words(r#""http://a.com/b c.dcr" --do "put 'x y' into \z" --e """#), ["http://a.com/b c.dcr", "--do", r"put 'x y' into \z", "--e", ""]);
        assert_eq!(words("http://a.com/it's.html"), ["http://a.com/it's.html"]);
    }

    #[test]
    fn a_games_view_has_its_own_ports() {
        let root = flashpoint("view");
        let at = root.join("lobby-setups/a/Flashpoint");
        for _ in 0..2 {
            view(&root, &at, 41001, 41002).unwrap();
        }
        let read = |f: &str| fs::read_to_string(at.join("FPSoftware").join(f)).unwrap();
        assert_eq!(read("startChrome.sh"), "--proxy-server='127.0.0.1:41001'");
        assert_eq!(read("Shockwave/PJ101/port.txt"), "41001");
        assert_eq!(read("../preferences.json"), "\"browserModeProxy\": \"localhost:41001\"");
        assert_eq!(fs::read_to_string(at.join(BROWSER)).unwrap(), format!("pref(\"port\", 41001); // \u{e9} 41002{NO_OLD_PAGES}"));
        // What's saved there is saved in Flashpoint, which is otherwise as it was.
        fs::write(at.join("FPSoftware/Shockwave/PJ101/Prefs/save.txt"), "1").unwrap();
        assert!(root.join("FPSoftware/Shockwave/PJ101/Prefs/save.txt").is_file());
        assert_eq!(fs::read_to_string(root.join("FPSoftware/Shockwave/PJ101/port.txt")).unwrap(), "22500");
        assert!(at.join("FPSoftware/fpnavigator-portable/User").is_symlink());
        fs::remove_dir_all(&root).unwrap();
    }
}
