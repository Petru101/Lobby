//! Drives a game is on that keep it from working: a Windows-format drive (NTFS, exFAT, FAT)
//! holding a Wine prefix or a Steam library's Proton prefixes (Wine needs links, a "c:" link
//! name and Unix permissions, which those drives don't hold), and a Windows drive mounted
//! read-only (Windows hibernated or shut down with Fast Startup). Games themselves run fine
//! from Windows drives, so that alone isn't warned about. And drives plugged in but not opened
//! (`Closed`): GNOME opens a second internal drive only when it's clicked in Files, so after a
//! restart the games on it are gone from the library until it is.

use crate::library::{Game, Key, Kind, Source};
use std::path::{Path, PathBuf};

/// One line of /proc/self/mountinfo.
#[derive(Debug, Clone)]
pub struct Mount {
    pub point: PathBuf,
    pub fs: String,
    pub device: String,
    pub read_only: bool,
}

impl Mount {
    pub fn windows_format(&self) -> bool {
        ["fuseblk", "ntfs", "ntfs3", "exfat", "vfat", "msdos"].contains(&self.fs.as_str())
    }

    /// "the Storage drive" for a drive under /run/media or /media, "the drive your Downloads
    /// folder is on" for one mounted in the home folder, else where it's mounted.
    fn name(&self) -> String {
        let removable = ["/run/media", "/media", "/mnt"].iter().any(|r| self.point.starts_with(r));
        let home = std::env::var_os("HOME").and_then(|h| std::fs::canonicalize(h).ok());
        let in_home = home.as_ref().is_some_and(|h| self.point.starts_with(h) && self.point != *h);
        // The system's own drive: the home folder is on it (Fedora Atomic mounts it at /var).
        let system = self.point == Path::new("/") || home.is_some_and(|h| h.starts_with(&self.point));
        match self.point.file_name() {
            _ if system => "your system drive".into(),
            Some(n) if removable => format!("the {} drive", n.to_string_lossy()),
            Some(n) if in_home => format!("the drive your {} folder is on", n.to_string_lossy()),
            _ => format!("the drive at {}", self.point.display()),
        }
    }

    /// NTFS, exFAT or FAT. ntfs-3g and exfat-fuse both show as "fuseblk": the drive's own
    /// format then comes from lsblk.
    fn format(&self) -> String {
        let named = |fs: &str| match fs {
            "ntfs" | "ntfs3" => "NTFS".to_string(),
            "exfat" => "exFAT".into(),
            "vfat" | "msdos" => "FAT32".into(),
            other => other.to_string(),
        };
        if self.fs != "fuseblk" {
            return named(&self.fs);
        }
        let out = std::process::Command::new("lsblk").args(["-dno", "FSTYPE"]).arg(&self.device).stdin(std::process::Stdio::null()).output();
        match out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()) {
            Ok(fs) if !fs.is_empty() => named(&fs),
            _ => "NTFS or exFAT".into(),
        }
    }
}

/// mountinfo writes spaces and a few other characters as \ and three octal digits.
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let octal = bytes.get(i + 1..i + 4).and_then(|d| u8::from_str_radix(std::str::from_utf8(d).ok()?, 8).ok());
        match (bytes[i], octal) {
            (b'\\', Some(b)) => {
                out.push(b);
                i += 4;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse(mountinfo: &str) -> Vec<Mount> {
    mountinfo
        .lines()
        .filter_map(|line| {
            let (mine, theirs) = line.split_once(" - ")?;
            let mine: Vec<&str> = mine.split(' ').collect();
            let mut theirs = theirs.split(' ');
            let (fs, device) = (theirs.next()?, theirs.next()?);
            Some(Mount { point: PathBuf::from(unescape(mine.get(4)?)), fs: fs.into(), device: unescape(device), read_only: mine.get(5)?.split(',').any(|o| o == "ro") })
        })
        .collect()
}

/// The drives mounted now. LOBBY_MOUNTINFO=<file> reads that file instead (for checking the
/// read-only bar with a made-up drive list).
pub fn mounts() -> Vec<Mount> {
    let file = std::env::var_os("LOBBY_MOUNTINFO").map_or_else(|| PathBuf::from("/proc/self/mountinfo"), PathBuf::from);
    std::fs::read_to_string(file).map(|t| parse(&t)).unwrap_or_default()
}

/// The mount a path is on: the one mounted at the path or the nearest folder above it, the
/// last mounted when several are (links resolved, so /home is /var/home).
/// The drive a folder is on, as a person would call it ("the Archive drive").
pub fn drive_name(path: &Path) -> String {
    mount_of(path, &mounts()).map_or_else(|| "a drive".into(), Mount::name)
}

pub fn mount_of<'a>(path: &Path, mounts: &'a [Mount]) -> Option<&'a Mount> {
    let real = path.ancestors().find_map(|p| std::fs::canonicalize(p).ok())?;
    mounts.iter().filter(|m| real.starts_with(&m.point)).max_by_key(|m| m.point.components().count())
}

/// Why the drives a game is on may keep it from working, one paragraph each.
pub fn warnings(game: &Game, mounts: &[Mount]) -> Vec<String> {
    if game.kind != Kind::Game {
        return Vec::new();
    }
    let mut said: Vec<String> = Vec::new();
    let mut warn = |text: String| {
        if !said.contains(&text) {
            said.push(text);
        }
    };
    for e in &game.entries {
        if let Some(m) = e.prefix.as_deref().and_then(|p| mount_of(p, mounts)).filter(|m| m.windows_format()) {
            warn(format!("Its Windows setup (Wine prefix) is on {}, which is formatted for Windows ({}). Wine needs things that format can't hold (links, file permissions), so the game may not start or may lose its settings. Install it again on a drive formatted for Linux (btrfs or ext4).", m.name(), m.format()));
        }
        // A Steam game keeps its Proton prefix in its library's steamapps/compatdata.
        let app = e.keys.iter().find_map(|k| if let Key::SteamApp(id) = k { Some(*id) } else { None });
        if let (Source::Steam, Some(app), Some(folder)) = (e.source, app, e.folder.as_deref()) {
            let steamapps = folder.parent().and_then(Path::parent);
            let proton = steamapps.is_some_and(|s| s.join("compatdata").join(app.to_string()).is_dir()) || has_exe(folder);
            if let Some(m) = mount_of(folder, mounts).filter(|m| proton && m.windows_format()) {
                warn(format!("It's in a Steam library on {}, which is formatted for Windows ({}). Steam keeps a Windows game's setup (its Proton prefix) in the same library, and that format can't hold one, so the game may not start. Move it to a library on a drive formatted for Linux: in Steam, right-click it → Properties → Installed Files → Move install folder.", m.name(), m.format()));
            }
        }
    }
    for m in read_only(game, mounts) {
        warn(format!("{} can only be read right now, so the game can't save or update. That happens when Windows didn't fully shut down (Fast Startup or hibernation). Start Windows, turn off Fast Startup (Control Panel → Power Options → Choose what the power buttons do), shut it down, then restart this computer.", capitalized(&m.name())));
    }
    said
}

/// The read-only Windows drives a game is on. A copy there doesn't count when the game also has
/// one on a drive that can be written: Particle Fleet, played from the Games drive, was said
/// to be unable to save because an old Windows install's copy was on the Windows drive.
fn read_only<'a>(game: &Game, mounts: &'a [Mount]) -> Vec<&'a Mount> {
    let stuck = |p: &Path| mount_of(p, mounts).is_some_and(|m| m.read_only && m.windows_format());
    let place = |e: &crate::library::Entry| e.folder.clone().or_else(|| e.program.clone());
    let elsewhere = game.entries.iter().filter(|e| e.kind != Kind::Owned).filter_map(place).any(|p| !stuck(&p));
    let mut on: Vec<&Mount> = Vec::new();
    for e in &game.entries {
        if elsewhere && place(e).is_some_and(|p| stuck(&p)) {
            continue;
        }
        let paths = [e.folder.as_deref(), e.program.as_deref(), e.prefix.as_deref()].into_iter().flatten();
        for m in paths.filter_map(|p| mount_of(p, mounts)).filter(|m| m.read_only && m.windows_format()) {
            if !on.iter().any(|o| o.point == m.point) {
                on.push(m);
            }
        }
    }
    on
}

/// Windows-format drives mounted read-only that hold installed games, with how many each holds:
/// every game on one can't save, and it says so nowhere but a game's page otherwise.
pub fn read_only_with_games(games: &[Game], mounts: &[Mount]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for g in games.iter().filter(|g| g.kind == Kind::Game && !g.gone && !g.hidden) {
        for name in read_only(g, mounts).into_iter().map(Mount::name) {
            match out.iter_mut().find(|(n, _)| *n == name) {
                Some((_, c)) => *c += 1,
                None => out.push((name, 1)),
            }
        }
    }
    out
}

/// "19 games are on the Windows drive, which can only be read right now", for the bar.
pub fn read_only_text(drives: &[(String, usize)]) -> String {
    let count: usize = drives.iter().map(|(_, n)| n).sum();
    let names: Vec<&str> = drives.iter().map(|(d, _)| d.as_str()).collect();
    let which = match names.split_last() {
        Some((last, [])) => format!("{last}, which"),
        Some((last, rest)) => format!("{} and {last}, which", rest.join(", ")),
        None => return String::new(),
    };
    let games = if count == 1 { "1 game is".to_string() } else { format!("{count} games are") };
    format!("{games} on {which} can only be read right now: saving won't work")
}

/// Why a Windows drive can only be read, and how to fix it.
pub const READ_ONLY_WHY: &str = "Windows didn't fully shut down (Fast Startup or hibernation), so Linux opens its drive read-only to keep Windows' files safe. Games there start, but can't save or update.\n\nTo fix it: start Windows, turn off Fast Startup (Control Panel → Power Options → Choose what the power buttons do → uncheck \"Turn on fast startup\"), shut Windows down, then restart this computer.";

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A Windows program in the folder or one folder down.
fn has_exe(folder: &Path) -> bool {
    let is_exe = |p: &Path| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"));
    std::fs::read_dir(folder).into_iter().flatten().flatten().any(|e| {
        let p = e.path();
        is_exe(&p) || p.is_dir() && std::fs::read_dir(&p).into_iter().flatten().flatten().any(|e| is_exe(&e.path()))
    })
}

/// A drive plugged in but not opened (mounted). The desktop opens a drive into a folder named
/// after its label (or its UUID when it has none) under /run/media/<user> (Ubuntu before 26.04:
/// /media/<user>), so a saved game's folder there tells which drive it was on.
#[derive(Debug, Clone, PartialEq)]
pub struct Closed {
    pub device: String,
    /// Its label, else its UUID: the folder it opens into.
    pub name: String,
}

#[derive(serde::Deserialize)]
struct Lsblk {
    blockdevices: Vec<Block>,
}

#[derive(serde::Deserialize)]
struct Block {
    path: String,
    fstype: Option<String>,
    mountpoint: Option<String>,
    label: Option<String>,
    uuid: Option<String>,
}

/// The drives with a filesystem that aren't opened.
fn closed_drives() -> Vec<Closed> {
    let out = std::process::Command::new("lsblk").args(["-Jlpo", "PATH,FSTYPE,MOUNTPOINT,LABEL,UUID"]).stdin(std::process::Stdio::null()).output();
    let Some(list) = out.ok().and_then(|o| serde_json::from_slice::<Lsblk>(&o.stdout).ok()) else { return Vec::new() };
    const NOT_FILES: &[&str] = &["swap", "crypto_LUKS", "LVM2_member", "linux_raid_member", "zfs_member", "iso9660", "squashfs", "erofs"];
    list.blockdevices
        .into_iter()
        .filter(|b| b.mountpoint.is_none() && b.fstype.as_deref().is_some_and(|f| !NOT_FILES.contains(&f)))
        .filter_map(|b| Some(Closed { name: b.label.filter(|l| !l.is_empty()).or(b.uuid)?, device: b.path }))
        .collect()
}

/// The names (label, else UUID) of the drives plugged in but not opened.
pub fn closed_names() -> Vec<String> {
    closed_drives().into_iter().map(|d| d.name).collect()
}

/// Whether a path is on one of these closed drives (the folder the desktop opens it into).
pub fn on_closed(path: &Path, closed: &[String]) -> bool {
    let parts: Vec<_> = path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let name = match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["/", "run", "media", _, name, ..] | ["/", "media", _, name, ..] => Some(name.to_string()),
        _ => None,
    };
    name.is_some_and(|n| closed.contains(&n))
}

/// The closed drives the paths are on, each with how many of the paths are.
fn holding<'a>(paths: &[&Path], user: &str, drives: &'a [Closed]) -> Vec<(&'a Closed, usize)> {
    let mut out: Vec<(&Closed, usize)> = Vec::new();
    for path in paths {
        let name = ["/run/media", "/media"].iter().find_map(|m| path.strip_prefix(Path::new(m).join(user)).ok()?.components().next());
        let Some(d) = name.and_then(|n| drives.iter().find(|d| n.as_os_str() == d.name.as_str())) else { continue };
        match out.iter_mut().find(|(o, _)| *o == d) {
            Some((_, n)) => *n += 1,
            None => out.push((d, 1)),
        }
    }
    out
}

/// The closed drives holding saved games (gone from the library until they're opened), with how
/// many each holds, and those holding a Steam library Steam lists (none of its games saved yet:
/// Lobby's first start, 0).
pub fn closed_with_games(games: &[Game]) -> Vec<(Closed, usize)> {
    let drives = closed_drives();
    if drives.is_empty() {
        return Vec::new();
    }
    let Some(home) = crate::sources::Home::find() else { return Vec::new() };
    let folders: Vec<&Path> = games.iter().filter(|g| g.gone && !g.hidden).filter_map(|g| g.folder().or(g.program())).collect();
    let mut out: Vec<(Closed, usize)> = holding(&folders, &home.user, &drives).into_iter().map(|(d, n)| (d.clone(), n)).collect();
    let libraries = crate::sources::steam::known_libraries(&home);
    let libraries: Vec<&Path> = libraries.iter().map(PathBuf::as_path).collect();
    for (d, _) in holding(&libraries, &home.user, &drives) {
        if !out.iter().any(|(o, _)| o == d) {
            out.push((d.clone(), 0));
        }
    }
    out
}

/// "2 games are on the Games drive, which isn't open", for `closed_with_games`' drives.
pub fn closed_text(closed: &[(Closed, usize)]) -> String {
    let names: Vec<&str> = closed.iter().map(|(d, _)| d.name.as_str()).collect();
    let drives = match names.split_last() {
        Some((last, [])) => format!("the {last} drive, which isn't"),
        Some((last, rest)) => format!("the {} and {last} drives, which aren't", rest.join(", ")),
        None => return String::new(),
    };
    match closed.iter().map(|(_, n)| n).sum::<usize>() {
        0 => format!("Games may be on {drives} open"),
        1 => format!("1 game is on {drives} open"),
        n => format!("{n} games are on {drives} open"),
    }
}

/// Opens the drive as Files does (udisks: the desktop asks for the password when it needs one),
/// into /run/media/<user>/<name>.
pub fn open(drive: &Closed) -> Result<(), String> {
    let out = std::process::Command::new("udisksctl").args(["mount", "-b", &drive.device]).stdin(std::process::Stdio::null()).output().map_err(|e| format!("udisksctl: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(format!("The {} drive didn't open: {}", drive.name, err.lines().last().unwrap_or("").trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTINFO: &str = "49 1 0:40 / / ro,relatime shared:1 - overlay composefs ro,seclabel
67 60 0:57 / /run/media/Petru/Games rw,noatime shared:199 - btrfs /dev/nvme0n1p1 rw,seclabel
264 60 8:2 / /run/media/Petru/My\\040Storage ro,noatime shared:223 - fuseblk /dev/sda2 ro,user_id=0
276 121 8:2 /Downloads /var/home/Petru/Downloads rw,noatime shared:223 - fuseblk /dev/sda2 rw,user_id=0";

    #[test]
    fn reads_mountinfo() {
        let m = parse(MOUNTINFO);
        assert_eq!(m.len(), 4);
        assert!(m[0].read_only && !m[0].windows_format());
        assert_eq!(m[2].point, PathBuf::from("/run/media/Petru/My Storage"));
        assert!(m[2].read_only && m[2].windows_format());
        assert_eq!(m[2].name(), "the My Storage drive");
                assert!(!m[3].read_only);
    }

    #[test]
    fn finds_the_closed_drive_a_folder_was_on() {
        let drives = [Closed { device: "/dev/vdb1".into(), name: "Games".into() }, Closed { device: "/dev/sda1".into(), name: "My USB".into() }];
        let paths = [Path::new("/run/media/p/Games/Games/A/a.exe"), Path::new("/media/p/Games/SteamLibrary"), Path::new("/run/media/p/My USB/B"), Path::new("/run/media/p/Storage/C"), Path::new("/home/p/Games/D"), Path::new("/run/media/q/Games/E")];
        let found = holding(&paths, "p", &drives);
        assert_eq!(found, vec![(&drives[0], 2), (&drives[1], 1)]);
        let closed: Vec<(Closed, usize)> = found.into_iter().map(|(d, n)| (d.clone(), n)).collect();
        assert_eq!(closed_text(&closed), "3 games are on the Games and My USB drives, which aren't open");
        assert_eq!(closed_text(&closed[..1]), "2 games are on the Games drive, which isn't open");
        assert_eq!(closed_text(&[(closed[0].0.clone(), 0)]), "Games may be on the Games drive, which isn't open");
    }

    #[test]
    fn counts_games_on_a_read_only_windows_drive() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-read-only");
        let (win, linux) = (dir.join("win"), dir.join("linux"));
        for d in [win.join("A"), win.join("B"), linux.join("C")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let line = |n: u32, p: &Path, opts: &str, fs: &str| format!("{n} 1 0:{n} / {} {opts},noatime shared:1 - {fs} /dev/x{n} {opts}", p.display());
        let mounts = parse(&[line(1, Path::new("/"), "rw", "btrfs"), line(2, &win, "ro", "fuseblk"), line(3, &linux, "ro", "btrfs")].join("\n"));
        let game = |name: &str, folder: PathBuf| {
            let mut e = crate::library::Entry::new(Source::Folder, name);
            e.folder = Some(folder);
            Game { id: name.into(), name: name.into(), kind: Kind::Game, entries: vec![e], missing: false, gone: false, added: 0, played: None, chosen_cover: None, launch_options: None, protection: Default::default(), hidden: false, favourite: false, frame_rate: false, proton: None, kept_cover: None, kept_icon: None, controller: None }
        };
        let mut games = vec![game("a", win.join("A")), game("b", win.join("B")), game("c", linux.join("C"))];
        let found = read_only_with_games(&games, &mounts);
        assert_eq!(found, vec![(mounts[1].name(), 2)]);
        assert_eq!(read_only_text(&found), "2 games are on the drive your win folder is on, which can only be read right now: saving won't work");
        games[1].hidden = true;
        assert!(read_only_text(&read_only_with_games(&games, &mounts)).starts_with("1 game is on "));
        assert_eq!(warnings(&games[0], &mounts).len(), 1);
        // Played from a drive that can be written, its copy on the stuck drive doesn't count.
        std::fs::create_dir_all(dir.join("rw/A")).unwrap();
        let mut copy = crate::library::Entry::new(Source::Steam, "a");
        copy.folder = Some(dir.join("rw/A"));
        games[0].entries.insert(0, copy);
        assert!(read_only_with_games(&games, &mounts).is_empty());
        assert!(warnings(&games[0], &mounts).is_empty());
        // Writable again: no bar.
        let rw = parse(&line(2, &win, "rw", "fuseblk"));
        assert!(read_only_with_games(&games, &rw).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unescapes() {
        assert_eq!(unescape("a\\040b\\134c"), "a b\\c");
        assert_eq!(unescape("plain\\"), "plain\\");
    }
}
