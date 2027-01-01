//! The plugins some games in Flashpoint need beyond the ones it comes with (PopCap's,
//! Silverlight ...). Its launcher gets them with a Windows program, which it can't start on
//! Linux: the game's page then opens without the game. Lobby gets them, for the games it
//! starts and for Flashpoint itself, whose launcher finds Lobby where it looks for that
//! program (`serve`, `manage`).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const LIST: &str = "https://nexus-dev.flashpointarchive.org/repository/stable/components.xml";
/// The list's part with the plugins. The rest is Flashpoint itself in its Windows version, which
/// must never go over this one.
const PLUGINS: &str = "supportpack-";
/// Flashpoint for Linux can't play these, nor what needs them.
const ACTIVEX: &str = "supportpack-activex";
/// Flashpoint for Linux has its own of these, which it doesn't say.
const OWN: [(&str, &str); 2] = [("supportpack-java", "FPSoftware/Java/bin/appletviewer"), ("supportpack-x3d", "FPSoftware/X3D/view3dscene")];

#[derive(Debug, PartialEq)]
struct Plugin {
    id: String,
    /// The kind of game it's for, as the catalogue names it.
    title: String,
    /// Where in Flashpoint's folder its files go.
    path: String,
    crc: u32,
    size: String,
    needs: Vec<String>,
}

/// Where the plugins' files are, and the plugins Linux can use.
fn plugins(xml: &str) -> (String, Vec<Plugin>) {
    let (mut url, mut within, mut out) = (String::new(), Vec::new(), Vec::new());
    for tag in xml.split('<').skip(1) {
        let attribute = |name: &str| {
            let from = tag.split_once(&format!(" {name}=\""))?.1;
            Some(from.split('"').next()?.replace("&#39;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"))
        };
        if tag.starts_with("list ") {
            url = attribute("url").unwrap_or_default();
        } else if tag.starts_with("category ") {
            within.push(attribute("id").unwrap_or_default());
        } else if tag.starts_with("/category") {
            within.pop();
        } else if tag.starts_with("component ") {
            let id = within.iter().cloned().chain(attribute("id")).collect::<Vec<_>>().join("-");
            let needs: Vec<String> = attribute("depends").unwrap_or_default().split_whitespace().map(String::from).collect();
            let Some(crc) = attribute("hash").and_then(|h| u32::from_str_radix(&h, 16).ok()) else { continue };
            if id.starts_with(PLUGINS) && is_name(&id) && id != ACTIVEX && !needs.iter().any(|n| n == ACTIVEX) {
                out.push(Plugin { id, title: attribute("title").unwrap_or_default(), path: attribute("path").unwrap_or_default(), crc, size: attribute("install-size").unwrap_or_default(), needs });
            }
        }
    }
    (url, out)
}

fn is_name(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn here(flashpoint: &Path, id: &str) -> bool {
    flashpoint.join("Components").join(id).is_file() || OWN.iter().any(|(own, file)| *own == id && flashpoint.join(file).is_file())
}

/// These plugins and what they need, without what's here; what's needed first.
fn missing<'a>(flashpoint: &Path, all: &'a [Plugin], wanted: impl Iterator<Item = &'a Plugin>) -> Vec<&'a Plugin> {
    fn add<'a>(p: &'a Plugin, by_id: &HashMap<&str, &'a Plugin>, seen: &mut Vec<&'a str>, flashpoint: &Path, out: &mut Vec<&'a Plugin>) {
        if seen.contains(&p.id.as_str()) || here(flashpoint, &p.id) {
            return;
        }
        seen.push(&p.id);
        for need in p.needs.iter().filter_map(|n| by_id.get(n.as_str())) {
            add(need, by_id, seen, flashpoint, out);
        }
        out.push(p);
    }
    let by_id: HashMap<&str, &Plugin> = all.iter().map(|p| (p.id.as_str(), p)).collect();
    let (mut seen, mut out) = (Vec::new(), Vec::new());
    for p in wanted {
        add(p, &by_id, &mut seen, flashpoint, &mut out);
    }
    out
}

fn list() -> Result<(String, Vec<Plugin>), String> {
    let out = curl().args(["--max-time", "15", LIST]).output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("Flashpoint's list of plugins didn't come ({}).", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let (url, all) = plugins(&String::from_utf8_lossy(&out.stdout));
    if url.starts_with("https://") && !all.is_empty() { Ok((url, all)) } else { Err("Flashpoint's list of plugins isn't as Lobby knows it.".into()) }
}

fn curl() -> Command {
    let mut c = Command::new("curl");
    c.args(["-fsSL", "--retry", "1", "--connect-timeout", "6"]).stdin(Stdio::null());
    c
}

/// Gets what a game of these kinds ("HTML5; PopCap Plugin") needs and isn't here yet.
pub fn get(flashpoint: &Path, kinds: &str) -> Result<(), String> {
    let kinds: Vec<&str> = kinds.split(';').map(str::trim).filter(|k| !k.is_empty()).collect();
    // Most plugins' ids are their kind's name: no need to ask for the list.
    let usual = |k: &str| PLUGINS.to_string() + &k.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    if kinds.iter().all(|k| here(flashpoint, &usual(k))) {
        return Ok(());
    }
    let (url, all) = list()?;
    download(flashpoint, &url, &all, all.iter().filter(|p| kinds.iter().any(|k| p.title.eq_ignore_ascii_case(k))))
}

fn download<'a>(flashpoint: &Path, url: &str, all: &'a [Plugin], wanted: impl Iterator<Item = &'a Plugin>) -> Result<(), String> {
    // One at a time: another game, or Flashpoint itself, may be getting the same.
    let lock = fs::File::create(flashpoint.join("lobby-plugins.lock")).map_err(|e| format!("Flashpoint's folder: {e}"))?;
    lock.lock().map_err(|e| format!("Flashpoint's folder: {e}"))?;
    for p in missing(flashpoint, all, wanted) {
        crate::log::line(&format!("Flashpoint plugin: {}", p.id));
        let at = flashpoint.join(format!("lobby-plugin-{}", p.id));
        let _ = fs::remove_dir_all(&at);
        let done = (|| {
            fs::create_dir_all(at.join("files")).map_err(|e| format!("{}: {e}", at.display()))?;
            let zip = at.join("plugin.zip");
            let out = curl().args(["--speed-limit", "1000", "--speed-time", "60", "-o"]).arg(&zip).arg(format!("{url}{}.zip", p.id)).output().map_err(|e| format!("curl: {e}"))?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
            }
            if crc32(&fs::read(&zip).unwrap_or_default()) != p.crc {
                return Err("what was downloaded isn't whole (its checksum differs)".into());
            }
            crate::install::unpack(&zip, &at.join("files"))?;
            put(flashpoint, p, &at.join("files")).map_err(|e| e.to_string())
        })();
        let _ = fs::remove_dir_all(&at);
        done.map_err(|e: String| format!("The {} plugin couldn't be installed: {e}.", p.title))?;
    }
    Ok(())
}

/// Moves a plugin's files into Flashpoint, then notes them as Flashpoint's own program does
/// (its Manager removes a plugin by that). A file already there stays: Flashpoint's own, maybe
/// the Linux version of it.
fn put(flashpoint: &Path, p: &Plugin, files: &Path) -> std::io::Result<()> {
    let sub = Path::new(&p.path);
    if !sub.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return Err(std::io::Error::other(format!("{} isn't a folder of Flashpoint's", p.path)));
    }
    let mut note = format!("{:08x} {}", p.crc, [&[p.size.clone()][..], &p.needs].concat().join(" "));
    for file in files_in(files)? {
        let to = flashpoint.join(sub).join(&file);
        if fs::symlink_metadata(&to).is_ok() {
            continue;
        }
        fs::create_dir_all(to.parent().unwrap_or(flashpoint))?;
        fs::rename(files.join(&file), &to)?;
        note.push_str(&format!("\n{}", sub.join(&file).display().to_string().replace('/', "\\")));
    }
    fs::create_dir_all(flashpoint.join("Components"))?;
    fs::write(flashpoint.join("Components").join(&p.id), note)
}

/// The files in a folder and its folders, by their path in it. Not links.
fn files_in(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let (mut out, mut left) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(dir) = left.pop() {
        for e in fs::read_dir(folder.join(&dir))? {
            let e = e?;
            let (at, kind) = (dir.join(e.file_name()), e.file_type()?);
            if kind.is_dir() {
                left.push(at);
            } else if kind.is_file() {
                out.push(at);
            }
        }
    }
    out.sort();
    Ok(out)
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, b| (0..8).fold(crc ^ u32::from(*b), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }))
}

/// What Flashpoint's launcher runs for its plugins: the list (fpm.exe), and the download it
/// offers before a game that needs one (FlashpointManager.exe).
const PROGRAMS: [&str; 2] = ["fpm.exe", "FlashpointManager.exe"];

/// Puts Lobby where Flashpoint's launcher looks for those, each time it's opened: Lobby may
/// have moved. The Windows ones stay where they are.
pub fn serve(flashpoint: &Path, lobby: &str) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    // Flashpoint's own libraries aren't Lobby's.
    let text = format!("#!/bin/sh\n# Made by Lobby: gets the plugins games need.\nunset LD_LIBRARY_PATH GTK_MODULES GDK_PIXBUF_MODULE_FILE GSETTINGS_SCHEMA_DIR LIBGL_DRIVERS_PATH\nPATH=/usr/local/bin:/usr/bin:/bin\nexport PATH\nexec '{}' flashpoint-plugins \"$@\"\n", lobby.replace('\'', r"'\''"));
    for name in PROGRAMS {
        let file = flashpoint.join("Libraries/bin").join(name);
        if fs::read_to_string(&file).is_ok_and(|t| t == text) {
            continue;
        }
        fs::write(&file, &text)?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Answers Flashpoint's launcher, which asks as it would its own programs: `list verbose`, or
/// `/notemp /download "<plugin> <plugin>"`. Nothing else: its Manager's updates are for Windows.
pub fn manage(flashpoint: &Path, words: &[String]) -> Result<(), String> {
    let (url, all) = list()?;
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["list", ..] => {
            for p in &all {
                // Ended as on Windows: its launcher cuts two characters off.
                print!("{} {} ({})\r\n", if here(flashpoint, &p.id) { '*' } else { ' ' }, p.id, p.title);
            }
            Ok(())
        }
        [.., "/download", ids] => {
            let ids: Vec<&str> = ids.split_whitespace().collect();
            if let Some(other) = ids.iter().find(|id| !all.iter().any(|p| p.id == **id)) {
                return Err(format!("{other} isn't a plugin Lobby can get."));
            }
            download(flashpoint, &url, &all, all.iter().filter(|p| ids.contains(&p.id.as_str())))
        }
        _ => Err("Lobby only gets plugins for Flashpoint.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0"?>
<list url="https://x/stable/">
	<category id="core" title="Core"><component id="launcher" title="Launcher" path="Launcher" hash="00000001"></component></category>
	<category id="supportpack" title="Support Packs">
		<category id="common" title="Common Files">
			<component id="fpnavigator" title="Flashpoint Navigator" install-size="5" path="FPSoftware" hash="01a56ce3"></component>
			<component id="netscape" title="Netscape" install-size="6" path="FPSoftware" depends="supportpack-common-fpnavigator" hash="01a56ce4"></component>
		</category>
		<component id="activex" title="ActiveX" path="FPSoftware" hash="00000002"></component>
		<component id="3dx" title="3DX Player" path="FPSoftware" depends="supportpack-activex" hash="00000003"></component>
		<component id="java" title="Java" path="FPSoftware" hash="00000004"></component>
		<component id="popcapplugin" title="PopCap&#39;s &amp; Plugin" install-size="7" path="FPSoftware" depends="supportpack-common-netscape" hash="d9c92bb2"></component>
	</category>
</list>"#;

    fn flashpoint(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lobby-plugins-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for d in ["Components", "FPSoftware/Java/bin", "Libraries/bin"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        dir
    }

    #[test]
    fn only_plugins_linux_can_use() {
        let (url, all) = plugins(XML);
        assert_eq!(url, "https://x/stable/");
        assert_eq!(all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["supportpack-common-fpnavigator", "supportpack-common-netscape", "supportpack-java", "supportpack-popcapplugin"]);
        assert_eq!((all[3].title.as_str(), all[3].crc), ("PopCap's & Plugin", 0xd9c9_2bb2));
    }

    #[test]
    fn what_is_missing() {
        let (dir, all) = (flashpoint("missing"), plugins(XML).1);
        let ids = |wanted: &str| missing(&dir, &all, all.iter().filter(|p| p.id == wanted)).iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("supportpack-popcapplugin"), ["supportpack-common-fpnavigator", "supportpack-common-netscape", "supportpack-popcapplugin"]);
        fs::write(dir.join("Components/supportpack-common-netscape"), "").unwrap();
        assert_eq!(ids("supportpack-popcapplugin"), ["supportpack-popcapplugin"]);
        assert_eq!(ids("supportpack-java").len(), 1);
        fs::write(dir.join("FPSoftware/Java/bin/appletviewer"), "").unwrap();
        assert!(ids("supportpack-java").is_empty());
        // Nothing missing: no list asked for.
        get(&dir, "Java").unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_there_stay() {
        let (dir, all) = (flashpoint("put"), plugins(XML).1);
        let files = dir.join("new");
        fs::create_dir_all(files.join("BrowserPlugins/PopCap")).unwrap();
        fs::write(files.join("BrowserPlugins/PopCap/np.dll"), "new").unwrap();
        fs::write(files.join("start.sh"), "windows").unwrap();
        fs::write(dir.join("FPSoftware/start.sh"), "linux").unwrap();
        put(&dir, &all[3], &files).unwrap();
        assert_eq!(fs::read_to_string(dir.join("FPSoftware/start.sh")).unwrap(), "linux");
        assert_eq!(fs::read_to_string(dir.join("FPSoftware/BrowserPlugins/PopCap/np.dll")).unwrap(), "new");
        assert_eq!(fs::read_to_string(dir.join("Components/supportpack-popcapplugin")).unwrap(), "d9c92bb2 7 supportpack-common-netscape\nFPSoftware\\BrowserPlugins\\PopCap\\np.dll");
        let out = Plugin { path: "../..".into(), ..plugins(XML).1.remove(3) };
        assert!(put(&dir, &out, &files).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn checksum() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
