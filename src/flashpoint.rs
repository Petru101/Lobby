//! Flashpoint (flashpointarchive.org), which the Flash games on the Online page play in: its
//! Linux version, installed by Lobby the first time one is played. Lobby starts one game with
//! Flashpoint's own parts (its Flash player or whatever else a game needs, and the small server that stands in for the sites
//! the games were on), not its launcher, which would open its whole window each time and stay
//! open after the game. A game's file comes from Flashpoint's server the first time it's played.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::flashpoint_java;
use crate::flashpoint_plugins;
use crate::flashpoint_programs::{self, Program};

/// Flashpoint Infinity 14.0.3 for Linux, linked from flashpointarchive.org/downloads, which
/// gives the checksum.
const URL: &str = "https://download.unstable.life/upload/fp14.0.3_lin_20251201.7z";
const SHA256: &str = "f393a98c5c35e229a744c102b0cb53270b1b4f1b3ebd40d604f98323444a4b1f";
const BYTES: u64 = 539_001_750;
/// How big it is, for the question before installing it.
pub const SIZE: &str = "514 MB to download, 2.6 GB once installed";
/// Where Flashpoint's launcher gets games: whole ones, and the older ones' separate files.
const GAMES: &str = "https://download.flashpointarchive.org/gib-roms/Games/";
const FILES: &str = "https://infinity.flashpointarchive.org/Flashpoint/Legacy/htdocs/";

/// Its pictures of every game: a logo and a screenshot.
const PICTURES: &str = "https://infinity.flashpointarchive.org/images/";
/// At the end of a logo's address: the card made of it and the screenshot (`covers::flash_card`).
const CARD: &str = "#card";

fn picture(kind: &str, id: &str) -> String {
    format!("{PICTURES}{kind}/{}/{}/{id}.png", &id[..2], &id[2..4])
}

pub fn screenshot(id: &str) -> String {
    picture("Screenshots", id)
}

/// The cover Lobby makes for a game.
pub fn cover(id: &str) -> String {
    picture("Logos", id) + CARD
}

/// The logo and the screenshot such a cover is made of.
pub fn cover_parts(url: &str) -> Option<(String, String)> {
    let logo = url.strip_prefix(PICTURES)?.strip_suffix(CARD)?;
    Some((format!("{PICTURES}{logo}"), format!("{PICTURES}{}", logo.replacen("Logos/", "Screenshots/", 1))))
}

pub fn dir() -> PathBuf {
    crate::store::dir().join("flashpoint")
}

/// Its Flash player and the Wine it brings to run it, as its launcher does. Its Linux player
/// (FPSoftware/Flash/flash32) draws what changes on the screen in the wrong place and colours.
fn player() -> PathBuf {
    dir().join("FPSoftware/Flash/flashplayer_32_sa.exe")
}

fn wine() -> PathBuf {
    dir().join("FPSoftware/Wine")
}

pub fn installed() -> bool {
    player().is_file() && wine().join("bin/wine").is_file()
}

/// Downloads, checks and unpacks it. `progress` gets how far the download is (0 to 1).
pub fn install(progress: &dyn Fn(f64)) -> Result<(), String> {
    // One at a time: a second game played meanwhile waits for it.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock();
    if installed() {
        return Ok(());
    }
    // Before the long download, not after it.
    if let Some(p) = crate::programs::missing().into_iter().find(|p| p.name == "7-Zip") {
        return Err(format!("It needs {}, which unpacks it. Install that first, then try again: {}", p.name, crate::programs::install_command(&[p])));
    }
    let home = crate::store::dir();
    let (file, unpacked) = (home.join("flashpoint-download.7z"), home.join("flashpoint-unpacking"));
    fs::create_dir_all(&home).map_err(|e| format!("{}: {e}", home.display()))?;
    let done = (|| {
        download(URL, &file, BYTES, progress)?;
        let sum = Command::new("sha256sum").arg(&file).stdin(Stdio::null()).output().map_err(|e| format!("sha256sum: {e}"))?;
        if !String::from_utf8_lossy(&sum.stdout).starts_with(SHA256) {
            return Err("What was downloaded isn't the Flashpoint Lobby expects (its checksum differs).".to_string());
        }
        let _ = fs::remove_dir_all(&unpacked);
        fs::create_dir_all(&unpacked).map_err(|e| format!("{}: {e}", unpacked.display()))?;
        crate::install::unpack(&file, &unpacked)?;
        // Its files are at the archive's top, or in one folder there.
        let top = if unpacked.join("FPSoftware").is_dir() {
            unpacked.clone()
        } else {
            fs::read_dir(&unpacked).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.join("FPSoftware").is_dir()).ok_or("Flashpoint's download doesn't hold what Lobby expects.")?
        };
        fs::rename(&top, dir()).map_err(|e| format!("{}: {e}", dir().display()))?;
        if let Err(e) = menu_entry(&crate::start_menu::applications(), &dir(), &crate::sandbox::installed_lobby()) {
            crate::log::line(&format!("Flashpoint's app-menu entry: {e}"));
        }
        Ok(())
    })();
    let _ = fs::remove_file(&file);
    let _ = fs::remove_dir_all(&unpacked);
    done
}

/// Its app-menu entry's name, the one its own script (setup-desktop-entry.sh) gives it.
pub const ENTRY: &str = "flashpoint-archive";

/// Flashpoint itself in the app menu, for everything in it beyond Lobby's games. Written once,
/// when it's installed: one taken out stays out, and one there already (another Flashpoint's)
/// is left alone.
fn menu_entry(applications: &Path, flashpoint: &Path, lobby: &str) -> std::io::Result<()> {
    let file = applications.join(format!("{ENTRY}.desktop"));
    if fs::symlink_metadata(&file).is_ok() {
        return Ok(());
    }
    fs::create_dir_all(applications)?;
    fs::write(file, entry_text(flashpoint, lobby))
}

/// It starts through Lobby (`open`), which Ubuntu lets make the sandbox its launcher needs.
/// TryExec keeps it out of the menu once Flashpoint's folder is gone.
fn entry_text(flashpoint: &Path, lobby: &str) -> String {
    let at = flashpoint.display();
    format!("[Desktop Entry]\nType=Application\nName=Flashpoint Archive\nComment=An archive of games and animations from the web\nExec=\"{lobby}\" flashpoint\nTryExec={at}/start-flashpoint.sh\nPath={at}\nIcon={at}/Launcher/icon.svg\nCategories=Game;\nKeywords=flash;games;animations;\nStartupWMClass=flashpoint-launcher\n")
}

/// What Java games need, before one is looked for: without it they count as not startable.
fn java() {
    if let Err(e) = flashpoint_java::serve(&dir()) {
        crate::log::line(&format!("Flashpoint's Java: {e}"));
    }
}

/// Opens Flashpoint itself, its whole archive (its app-menu entry does this).
pub fn open() -> Result<(), String> {
    if !installed() {
        return Err("Flashpoint isn't installed: play a Flash game from Lobby's Online page, and Lobby installs it.".into());
    }
    if crate::apparmor::blocked_here() {
        return Err("Ubuntu only lets programs it knows make the kind of sandbox Flashpoint runs in. Allow Lobby first: press Play on a game in Lobby's window, or run `lobby allow-sandbox`.".into());
    }
    if let Err(e) = flashpoint_plugins::serve(&dir(), &crate::sandbox::installed_lobby()) {
        crate::log::line(&format!("Flashpoint's plugins: {e}"));
    }
    java();
    // Its script leaves the launcher running and ends.
    let script = dir().join("start-flashpoint.sh");
    match Command::new(&script).stdin(Stdio::null()).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{}: {s}", script.display())),
        Err(e) => Err(format!("{}: {e}", script.display())),
    }
}

fn download(url: &str, to: &Path, bytes: u64, progress: &dyn Fn(f64)) -> Result<(), String> {
    let mut curl = Command::new("curl").args(["-fsSL", "--retry", "2", "--connect-timeout", "20", "--speed-limit", "1000", "--speed-time", "60", "-o"]).arg(to).arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("curl: {e}"))?;
    let status = loop {
        if let Some(s) = curl.try_wait().map_err(|e| format!("curl: {e}"))? {
            break s;
        }
        if bytes > 0 {
            progress((fs::metadata(to).map_or(0, |m| m.len()) as f64 / bytes as f64).min(1.0));
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if status.success() {
        return Ok(());
    }
    let _ = fs::remove_file(to);
    let mut why = String::new();
    if let Some(mut e) = curl.stderr.take() {
        let _ = e.read_to_string(&mut why);
    }
    Err(format!("Flashpoint's server didn't send it ({}).", why.trim()))
}

/// A game as Flashpoint's catalogue has it.
struct Listed {
    /// Its file in Data/Games, size and checksum; none for an older one, whose files are
    /// separate (`Legacy/htdocs`, by address).
    zip: Option<(String, u64, String)>,
    /// What its program is told to open, and the address in that.
    command: String,
    address: String,
    title: String,
    by: String,
    /// What it was made with ("Flash; HTML5").
    kinds: String,
    /// What starts it, for a game (not an animation) Flashpoint can start on Linux.
    program: Option<Program>,
}

fn catalogue() -> Result<rusqlite::Connection, String> {
    rusqlite::Connection::open_with_flags(dir().join("Data/flashpoint.sqlite"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| format!("Flashpoint's catalogue: {e}"))
}

fn listed(db: &rusqlite::Connection, id: &str) -> Result<Listed, String> {
    // A game's file is named after when it was added, in milliseconds.
    let sql = "SELECT g.launchCommand, d.launchCommand, d.size, d.sha256, strftime('%s', d.dateAdded), substr(d.dateAdded, 20),
               g.title, g.developer, CASE g.library WHEN 'arcade' THEN coalesce(nullif(d.applicationPath, ''), g.applicationPath) END, g.platformsStr
               FROM game g LEFT JOIN game_data d ON d.id = g.activeDataId WHERE g.id = ?1";
    db.query_row(sql, [id], |r| {
        let (own, packed, size, sha, seconds, rest): (String, Option<String>, Option<u64>, Option<String>, Option<String>, Option<String>) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
        let zip = match (seconds, sha) {
            (Some(s), Some(sha)) => Some((format!("{id}-{s}{}.zip", milliseconds(&rest.unwrap_or_default())), size.unwrap_or(0), sha)),
            _ => None,
        };
        let command = packed.filter(|a| !a.is_empty()).unwrap_or(own).trim().to_string();
        let program = r.get::<_, Option<String>>(8)?.and_then(|p| flashpoint_programs::program(&dir(), &p));
        let address = match program {
            // All of it is the address, which may have spaces.
            None | Some(Program::Player) => command.trim_matches('"').to_string(),
            Some(_) => flashpoint_programs::words(&command).into_iter().find(|w| w.starts_with("http")).unwrap_or_default(),
        };
        let program = program.filter(|_| address.starts_with("http"));
        Ok(Listed { zip, command, address, title: r.get(6)?, by: r.get::<_, Option<String>>(7)?.unwrap_or_default(), kinds: r.get::<_, Option<String>>(9)?.unwrap_or_default(), program })
    })
    .map_err(|e| format!("Flashpoint's catalogue doesn't have it ({e})."))
}

/// The milliseconds (three digits) at the end of a time: ".063Z" is 063, "Z" 000.
fn milliseconds(rest: &str) -> String {
    let digits: String = rest.strip_prefix('.').unwrap_or_default().chars().take_while(char::is_ascii_digit).take(3).collect();
    format!("{digits:0<3}")
}

/// An address's file under Legacy/htdocs: its site's name and path, as they are on disk. The
/// page it starts from, for a game of many files.
fn legacy_path(address: &str) -> Option<String> {
    let rest = address.trim().trim_matches('"').split_once("://").map_or(address, |(_, r)| r);
    let mut path = rest.split(['?', '#']).next()?.replace("%20", " ");
    if path.ends_with('/') {
        path.push_str("index.html");
    }
    (path.contains('/') && !path.split('/').any(|p| p.is_empty() || p.starts_with('.'))).then_some(path)
}

fn file_of(game: &Listed) -> Option<PathBuf> {
    match &game.zip {
        Some((name, ..)) => Some(dir().join("Data/Games").join(name)),
        None => legacy_path(&game.address).map(|p| dir().join("Legacy/htdocs").join(p)),
    }
}

fn whole(file: &Path) -> bool {
    fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Each of these games' file, for the ones downloaded already. An older one's stays empty until
/// Flashpoint is closed, when it was played there: `fetch` gets it whole before it starts.
pub fn files<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<(&'a str, PathBuf)> {
    if !installed() {
        return Vec::new();
    }
    java();
    let Ok(db) = catalogue() else { return Vec::new() };
    ids.filter_map(|id| Some((id, file_of(&listed(&db, id).ok()?).filter(|f| f.is_file())?))).collect()
}

/// A game someone got in Flashpoint itself: its id and name.
pub struct Kept {
    pub id: String,
    pub name: String,
}

/// The games in Flashpoint that Lobby can start, whoever downloaded them: playing one in
/// Flashpoint keeps its file (Data/Games), or for an older one notes when it was played.
pub fn kept() -> Vec<Kept> {
    if !installed() {
        return Vec::new();
    }
    let Ok(db) = catalogue() else { return Vec::new() };
    let mut ids: Vec<String> = fs::read_dir(dir().join("Data/Games")).into_iter().flatten().flatten().filter_map(|e| id_in(&e.file_name().to_string_lossy())).collect();
    ids.extend(played(&db).unwrap_or_default());
    ids.sort();
    ids.dedup();
    ids.into_iter()
        .filter_map(|id| {
            let game = listed(&db, &id).ok().filter(|g| g.program.is_some() && !g.title.trim().is_empty())?;
            file_of(&game).filter(|f| f.is_file())?;
            Some(Kept { id, name: game.title.trim().to_string() })
        })
        .collect()
}

/// The id at the start of a game file's name (<id>-<when>.zip).
fn id_in(file: &str) -> Option<String> {
    let (id, rest) = (file.get(..36)?, file.get(36..)?);
    (is_id(id) && rest.starts_with('-') && rest.ends_with(".zip")).then(|| id.to_string())
}

/// Whether a word is a game's id in Flashpoint.
pub fn is_id(word: &str) -> bool {
    word.len() == 36 && word.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
}

fn played(db: &rusqlite::Connection) -> rusqlite::Result<Vec<String>> {
    db.prepare("SELECT id FROM game WHERE library = 'arcade' AND lastPlayed > ''")?.query_map([], |r| r.get(0))?.collect()
}

/// The games played in Flashpoint's own window: when last, and for how many seconds in all.
pub fn times() -> HashMap<String, (u64, u64)> {
    if !installed() {
        return HashMap::new();
    }
    catalogue().and_then(|db| times_in(&db).map_err(|e| e.to_string())).unwrap_or_default()
}

fn times_in(db: &rusqlite::Connection) -> rusqlite::Result<HashMap<String, (u64, u64)>> {
    let rows: Vec<(String, String, Option<u64>)> = db.prepare("SELECT id, lastPlayed, playtime FROM game WHERE lastPlayed > ''")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    Ok(rows.into_iter().filter_map(|(id, last, seconds)| Some((id, (crate::library::unix_time(&last)?, seconds.unwrap_or(0))))).collect())
}

/// Who made a game, as Flashpoint has it.
pub fn by(id: &str) -> Option<String> {
    listed(&catalogue().ok()?, id).ok().map(|g| g.by.trim().to_string()).filter(|b| !b.is_empty())
}

/// What changes when a game is played or deleted in Flashpoint: the games' folder, and its
/// catalogue's.
pub fn watched() -> Vec<PathBuf> {
    if installed() { vec![dir().join("Data/Games"), dir().join("Data")] } else { Vec::new() }
}

/// Downloads a game's file into Flashpoint, unless it's there.
pub fn fetch(id: &str, progress: &dyn Fn(f64)) -> Result<(), String> {
    let game = listed(&catalogue()?, id)?;
    let file = file_of(&game).ok_or_else(|| format!("Lobby can't tell which file it is ({}).", game.address))?;
    if whole(&file) {
        return Ok(());
    }
    let folder = file.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let part = file.with_extension(format!("part-{}", std::process::id()));
    let (url, bytes) = match &game.zip {
        Some((name, bytes, _)) => (format!("{GAMES}{name}"), *bytes),
        None => (format!("{FILES}{}", legacy_path(&game.address).unwrap_or_default().replace('%', "%25").replace(' ', "%20")), 0),
    };
    download(&url, &part, bytes, progress)?;
    let data = fs::read(&part).unwrap_or_default();
    let sound = match &game.zip {
        Some((_, _, sha)) => crate::sha256_hex(&data).eq_ignore_ascii_case(sha),
        None => !data.is_empty(),
    };
    if !sound {
        let _ = fs::remove_file(&part);
        return Err("What Flashpoint's server sent isn't the whole game (its checksum differs): try again.".into());
    }
    fs::rename(&part, &file).map_err(|e| format!("{}: {e}", file.display()))
}

/// The command starting a game (`run`, in a process of its own that ends with it).
pub fn command(id: &str) -> Vec<String> {
    vec![crate::me().display().to_string(), "flashpoint".into(), id.into()]
}

/// Whether a command is that one.
pub fn is_command(command: &[String]) -> bool {
    command.first().is_some_and(|w| crate::sandbox::is_lobby(w)) && command.get(1).is_some_and(|w| w == "flashpoint")
}

/// A program of Flashpoint's, with the libraries it brings.
fn part(program: &Path, folder: &str) -> Command {
    let (root, libraries) = (dir(), dir().join("Libraries"));
    let lib = libraries.join("lib/x86_64-linux-gnu");
    let mut c = Command::new(program);
    c.current_dir(root.join(folder))
        .env("LD_LIBRARY_PATH", &lib)
        .env("PATH", libraries.join("bin"))
        .env("GDK_PIXBUF_MODULE_FILE", lib.join("gdk-pixbuf-2.0/2.10.0/loaders.cache"))
        .env("GSETTINGS_SCHEMA_DIR", libraries.join("share/glib-2.0/schemas"))
        .env("GTK_MODULES", "")
        .env("LIBGL_DRIVERS_PATH", lib.join("dri"))
        .env("FP_PATH", &root)
        .stdin(Stdio::null());
    c
}

/// A program of Flashpoint's Wine, in a Windows setup.
fn windows_part(program: &str, setup: &Path) -> Command {
    with_wine(&wine().join("bin").join(program), setup)
}

/// A program that runs Flashpoint's Wine, or is it, in a Windows setup.
fn with_wine(program: &Path, setup: &Path) -> Command {
    let mut c = part(program, "FPSoftware/Flash");
    c.env("WINEPREFIX", setup).env("WINEDEBUG", "fixme-all").env("WINEDLLOVERRIDES", "winemenubuilder.exe=d");
    c.env("PATH", format!("{}:{}", wine().join("bin").display(), dir().join("Libraries/bin").display()));
    c
}

fn setup_dir(id: &str) -> PathBuf {
    dir().join("lobby-setups").join(id)
}

/// A game's own Windows setup: Flashpoint's settings copied, its drive C (where the saves are)
/// shared. Two games in one setup share one Wine session, which hangs across two sandboxes.
fn setup(id: &str) -> Result<PathBuf, String> {
    let (shared, own) = (wine(), setup_dir(id));
    let err = |e: std::io::Error| format!("its Windows setup: {e}");
    let lock = fs::File::create(dir().join("lobby-setups.lock")).map_err(err)?;
    lock.lock().map_err(err)?;
    // The last one comes last: all there, or made again.
    const SETTINGS: [&str; 4] = [".update-timestamp", "user.reg", "userdef.reg", "system.reg"];
    if !SETTINGS.iter().all(|f| shared.join(f).is_file()) {
        for (program, arg) in [("wine", "wineboot"), ("wineserver", "-w")] {
            windows_part(program, &shared).arg(arg).status().map_err(err)?;
        }
    }
    if own.join("system.reg").is_file() {
        // Wine's half-written settings, when the game was stopped while it saved them.
        for f in fs::read_dir(&own).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "tmp")) {
            let _ = fs::remove_file(f);
        }
        return Ok(own);
    }
    let _ = fs::remove_dir_all(&own);
    fs::create_dir_all(own.join("dosdevices")).map_err(err)?;
    std::os::unix::fs::symlink(shared.join("drive_c"), own.join("drive_c")).map_err(err)?;
    std::os::unix::fs::symlink("../drive_c", own.join("dosdevices/c:")).map_err(err)?;
    std::os::unix::fs::symlink("/", own.join("dosdevices/z:")).map_err(err)?;
    for f in SETTINGS {
        fs::copy(shared.join(f), own.join(f)).map_err(|e| format!("its Windows setup, {f}: {e}"))?;
    }
    Ok(own)
}

/// Deletes a game: its file, and its own Windows settings. Its saves stay.
pub fn delete(id: &str, file: &Path) -> std::io::Result<()> {
    let _ = fs::remove_dir_all(setup_dir(id));
    fs::remove_file(file)?;
    // Flashpoint downloads it again only when its catalogue says it isn't there.
    if let Err(e) = rusqlite::Connection::open(dir().join("Data/flashpoint.sqlite")).and_then(|db| not_there(&db, id)) {
        crate::log::line(&format!("Flashpoint's catalogue, {id} deleted: {e}"));
    }
    Ok(())
}

fn not_there(db: &rusqlite::Connection, id: &str) -> rusqlite::Result<usize> {
    db.busy_timeout(Duration::from_secs(3))?;
    db.execute("UPDATE game_data SET presentOnDisk = 0, path = NULL WHERE gameId = ?1 AND presentOnDisk = 1", [id])
}

/// Stopped when dropped, however the game ends.
struct Helper(Child);

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn helper(mut c: Command) -> Result<Helper, String> {
    use std::os::unix::process::CommandExt;
    // Gone with Lobby too, when that's stopped from outside.
    unsafe {
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    c.spawn().map(Helper).map_err(|e| format!("{}: {e}", c.get_program().to_string_lossy()))
}

/// Starts a game and waits for it: Flashpoint's server on ports of its own (Flashpoint itself
/// may be open, or another game), the game's file handed to it, then the game's program.
pub fn run(id: &str) -> Result<ExitStatus, String> {
    fetch(id, &|_| {})?;
    java();
    let game = listed(&catalogue()?, id)?;
    // Without its plugin a game may still show something.
    if let Err(e) = flashpoint_plugins::get(&dir(), &game.kinds) {
        crate::log::line(&format!("{}: {e}", game.title));
        eprintln!("lobby: {e}");
    }
    let free: Vec<TcpListener> = (0..3).map(|_| TcpListener::bind((Ipv4Addr::LOCALHOST, 0))).collect::<Result<_, _>>().map_err(|e| format!("a free port: {e}"))?;
    let ports: Vec<u16> = free.iter().filter_map(|l| l.local_addr().ok()).map(|a| a.port()).collect();
    drop(free);
    let &[proxy, zips, older] = &ports[..] else { return Err("no free port".into()) };

    let mut c = part(&dir().join("Libraries/bin/php"), "Legacy");
    // Its own addresses for files it lacks are redirects to https, which needs certificates.
    if let Some(certificates) = ["/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt", "/etc/ssl/ca-bundle.pem", "/etc/ssl/cert.pem"].iter().find(|f| Path::new(f).is_file()) {
        c.arg("-d").arg(format!("openssl.cafile={certificates}"));
    }
    c.arg("-S").arg(format!("127.0.0.1:{older}")).arg("router.php");
    let _php = helper(c)?;
    let mut c = part(&dir().join("Server/FlashpointGameServer"), "Server");
    c.args(["-proxyPort", &proxy.to_string(), "-serverHttpPort", &zips.to_string(), "-externalLegacyPort", &older.to_string()]);
    let _server = helper(c)?;
    for port in [proxy, zips, older] {
        answers(port)?;
    }
    if let Some((name, ..)) = &game.zip {
        mount(zips, name)?;
    }
    let setup = setup(id)?;
    let view = setup.join("Flashpoint");
    let program = game.program.unwrap_or(Program::Player);
    if program != Program::Player {
        flashpoint_programs::view(&dir(), &view, proxy, older).map_err(|e| format!("its view of Flashpoint: {e}"))?;
    }
    let mut c = match &program {
        Program::Player => {
            let mut c = windows_part("wine", &setup);
            c.arg(player()).arg(&game.address);
            c
        }
        Program::Launcher => {
            let mut c = part(&dir().join("Launcher/flashpoint-launcher"), "Launcher");
            c.args(["--ozone-platform-hint=auto", "browser_mode=true"]).arg(format!("browser_url={}", game.address)).current_dir(view.join("Launcher"));
            c
        }
        Program::Windows(exe) => {
            let exe = view.join(exe);
            let mut c = windows_part("wine", &setup);
            c.current_dir(exe.parent().unwrap_or(&view)).arg(&exe).args(flashpoint_programs::words(&game.command));
            c
        }
        Program::Script(script) => {
            let mut c = with_wine(&view.join(script), &setup);
            // Flashpoint's browser crashes in its Wine the first time it draws with Direct3D
            // 11, and after that does without by itself.
            c.current_dir(&view).env("WINEDLLOVERRIDES", "winemenubuilder.exe,d3d11=d");
            c.env("FP_PATH", &view).args(flashpoint_programs::words(&game.command));
            c
        }
    };
    let through = format!("http://127.0.0.1:{proxy}/");
    c.env("http_proxy", &through).env("HTTP_PROXY", &through);
    // The part Flashpoint adds to its Flash players (FlashpointProxy) asks for this one.
    c.env("FP_PROXY_PORT", proxy.to_string());
    helper(c)?.0.wait().map_err(|e| format!("its program: {e}"))
}

fn answers(port: u16) -> Result<(), String> {
    let start = Instant::now();
    while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err() {
        if start.elapsed() > Duration::from_secs(10) {
            return Err("Flashpoint's server didn't start.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Has the server serve what's in a game's file, as Flashpoint's launcher does.
fn mount(port: u16, name: &str) -> Result<(), String> {
    let body = serde_json::json!({ "filePath": name }).to_string();
    let ask = || -> std::io::Result<String> {
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        s.set_read_timeout(Some(Duration::from_secs(20)))?;
        write!(s, "POST /fpProxy/api/mountzip HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len())?;
        let mut answer = String::new();
        s.read_to_string(&mut answer)?;
        Ok(answer)
    };
    match ask() {
        Ok(a) if a.split_whitespace().nth(1) == Some("200") => Ok(()),
        Ok(a) => Err(format!("Flashpoint's server couldn't open the game: {}", a.lines().last().unwrap_or_default())),
        Err(e) => Err(format!("Flashpoint's server: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_an_older_games_file() {
        assert_eq!(legacy_path("http://localflash/agony-the-portal/agony the portal.swf").as_deref(), Some("localflash/agony-the-portal/agony the portal.swf"));
        assert_eq!(legacy_path("http://uploads.ungrounded.net/493000/493714_RPGx6.swf?f1241").as_deref(), Some("uploads.ungrounded.net/493000/493714_RPGx6.swf"));
        assert_eq!(legacy_path("http://a/../../etc/passwd"), None);
        assert_eq!(legacy_path("http://a.com/games/b/?c").as_deref(), Some("a.com/games/b/index.html"));
        assert_eq!(legacy_path(""), None);
    }

    #[test]
    fn leaves_another_flashpoints_entry_alone() {
        let apps = std::env::temp_dir().join(format!("lobby-fp-entry-{}", std::process::id()));
        let file = apps.join("flashpoint-archive.desktop");
        menu_entry(&apps, Path::new("/a b/flashpoint"), "/c d/lobby").unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(crate::launch::desktop_exec(&text).unwrap().0, ["/c d/lobby", "flashpoint"]);
        menu_entry(&apps, Path::new("/other"), "/lobby").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        fs::remove_dir_all(&apps).unwrap();
    }

    #[test]
    fn reads_the_id_in_a_files_name() {
        let id = "fe4ad6ce-74ab-4756-8ca3-0d0a755d2c16";
        assert_eq!(id_in(&format!("{id}-1698785891168.zip")).as_deref(), Some(id));
        assert_eq!(id_in(&format!("{id}-1698785891168.part-12")), None);
        assert_eq!(id_in("readme.zip"), None);
    }

    #[test]
    fn names_a_games_file_by_the_millisecond() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            r#"CREATE TABLE game (id, launchCommand, activeDataId, title, developer, library, applicationPath, platformsStr, lastPlayed);
             CREATE TABLE game_data (id, gameId, launchCommand, size, sha256, dateAdded, parameters, applicationPath, presentOnDisk, path);
             INSERT INTO game VALUES ('a', '', 1, 'A', 'Ann', 'arcade', '', 'Flash', NULL), ('b', 'http://x.com/b.swf', NULL, 'B', NULL, 'arcade', 'FPSoftware\Flash\flashplayer_32_sa.exe', 'Flash', '2027-01-01'),
             ('c', '', 2, 'C', '', 'theatre', '', NULL, '2027-01-01');
             INSERT INTO game_data VALUES (1, 'a', '"http://x.com/a.swf" ', 5, 'AB', '2022-01-16T03:44:37.063Z', NULL, 'FPSoftware/Flash/flashplayer_32_sa.exe', 1, 'a.zip'),
             (2, 'c', 'http://x.com/c.html', 5, 'AB', '2022-01-16 03:44:37', '', 'FPSoftware\fpnavigator-portable\FPNavigator.exe', 0, NULL);"#,
        )
        .unwrap();
        let a = listed(&db, "a").unwrap();
        assert_eq!((a.zip.unwrap().0.as_str(), a.address.as_str()), ("a-1642304677063.zip", "http://x.com/a.swf"));
        let b = listed(&db, "b").unwrap();
        assert!(b.zip.is_none() && b.address == "http://x.com/b.swf");
        // The ones Lobby can start: not an animation.
        assert_eq!(["a", "b", "c"].map(|id| listed(&db, id).unwrap().program), [Some(Program::Player), Some(Program::Player), None]);
        assert_eq!(played(&db).unwrap(), ["b"]);
        assert_eq!((not_there(&db, "a").unwrap(), not_there(&db, "a").unwrap()), (1, 0));
        assert_eq!(listed(&db, "c").unwrap().zip.unwrap().0, "c-1642304677000.zip");
        assert!(listed(&db, "d").is_err());
    }
}
