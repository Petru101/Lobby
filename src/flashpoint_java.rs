//! Java games in Flashpoint. Many name a browser with Java, which Flashpoint for Linux hasn't
//! got, and many more a class only browsers had. Lobby adds what shows them in the Java
//! Flashpoint does have: a script for the browser's, and the class (data/flashpoint-java).

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Java loads what's in this folder by itself, however a game is started.
const CLASS: (&str, &[u8]) = ("FPSoftware/Java/lib/ext/lobby-page.jar", include_bytes!("../data/flashpoint-java.jar"));
const BROWSER: &str = "FPSoftware/startJavaInBrowser.sh";
const MADE: &str = "# Made by Lobby";
/// The port is Flashpoint's, which a game's view swaps for its own.
const SCRIPT: &str = r#"#!/bin/sh
# Made by Lobby: shows a Java game meant for a browser in Flashpoint's own Java.
[ -d "$FP_PATH" ] || exit 1
page=$1
shift
for word; do
  shift
  set -- "$@" "-J$word"
done
for kind in http https ftp; do
  set -- "$@" "-J-D$kind.proxyHost=127.0.0.1" "-J-D$kind.proxyPort=22500"
done
exec "$FP_PATH/FPSoftware/Java/bin/appletviewer" "$@" "$page"
"#;

/// Puts both there. A script of Flashpoint's own, should it get one, stays.
pub fn serve(flashpoint: &Path) -> io::Result<()> {
    if !flashpoint.join("FPSoftware/Java/lib/ext").is_dir() {
        return Ok(());
    }
    write(&flashpoint.join(CLASS.0), CLASS.1, 0o644)?;
    let script = flashpoint.join(BROWSER);
    match fs::read_to_string(&script) {
        Ok(text) if !text.contains(MADE) => Ok(()),
        _ => write(&script, SCRIPT.as_bytes(), 0o755),
    }
}

/// Writes a file whole, if it isn't there already: a game may be reading it.
fn write(file: &Path, text: &[u8], mode: u32) -> io::Result<()> {
    if fs::read(file).is_ok_and(|t| t == text) {
        return Ok(());
    }
    let new = file.with_extension(format!("lobby-{}", std::process::id()));
    fs::write(&new, text)?;
    fs::set_permissions(&new, fs::Permissions::from_mode(mode))?;
    fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_what_java_games_need() {
        let dir = std::env::temp_dir().join(format!("lobby-java-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        serve(&dir).unwrap();
        assert!(!dir.exists());
        fs::create_dir_all(dir.join("FPSoftware/Java/lib/ext")).unwrap();
        serve(&dir).unwrap();
        assert_eq!(fs::read(dir.join(CLASS.0)).unwrap(), CLASS.1);
        let script = dir.join(BROWSER);
        assert_eq!(fs::metadata(&script).unwrap().permissions().mode() & 0o777, 0o755);
        fs::write(&script, "# Made by Lobby: an older one").unwrap();
        serve(&dir).unwrap();
        assert_eq!(fs::read_to_string(&script).unwrap(), SCRIPT);
        fs::write(&script, "Flashpoint's").unwrap();
        serve(&dir).unwrap();
        assert_eq!(fs::read_to_string(&script).unwrap(), "Flashpoint's");
        fs::remove_dir_all(dir).unwrap();
    }
}
