//! Flash games worth playing, on the Online page: a short hand-picked list, each linked to a
//! page its author or publisher put it on, where it plays in the browser (those pages run
//! Flash themselves, with Ruffle or a remake). Lobby installs one only when its author's
//! licence allows it; every other is somebody's work with no licence to copy it. So a game goes
//! on this list only with a page seen playing it, and gets `install` only with the licence read.

use crate::library::{Entry, Game, Key, Kind, Source};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Pick {
    pub name: &'static str,
    /// Its key in the saved library: never changed once out.
    slug: &'static str,
    pub by: &'static str,
    /// Where it plays.
    pub page: &'static str,
    /// What it is, in a sentence.
    pub about: &'static str,
    pub install: Option<Install>,
}

impl Pick {
    fn key(&self) -> Key {
        Key::Store("flash".into(), self.slug.into())
    }
}

/// The author's own download (a zip), and the licence that lets Lobby fetch it.
pub struct Install {
    zip: &'static str,
    pub licence: &'static str,
}

const fn pick(name: &'static str, slug: &'static str, by: &'static str, page: &'static str, about: &'static str) -> Pick {
    Pick { name, slug, by, page, about, install: None }
}

const fn free(pick: Pick, zip: &'static str, licence: &'static str) -> Pick {
    Pick { install: Some(Install { zip, licence }), ..pick }
}

pub const PICKS: &[Pick] = &[
    pick("Age of War", "age-of-war", "Louissi", "https://armorgames.com/play/616/age-of-war", "Send out soldiers and build turrets, and evolve from cavemen to the future before the other base does."),
    pick("B&W Pic-a-Pix Light Vol. 1", "bw-pic-a-pix-1", "Conceptis", "https://www.kongregate.com/en/games/conceptis/b-w-pic-a-pix-light-vol-1", "Number clues beside a grid, and a hidden picture once you've worked out which squares to paint."),
    pick("Bubble Tanks 2", "bubble-tanks-2", "Hero Interactive", "https://armorgames.com/play/1920/bubble-tanks-2", "Burst enemy tanks, collect their bubbles, and grow into ever bigger tanks with better weapons."),
    pick("Canabalt", "canabalt", "Adam Saltsman", "https://canabalt.com/", "Run over the rooftops of a falling city with one button: the game that made endless runners popular."),
    pick("Civ Wars 2", "civ-wars-2", "Cave of Wonders", "https://armorgames.com/play/15822/civ-wars-2", "Take over the map tower by tower, this time as an evil wizard after a princess."),
    pick("Civilizations Wars", "civilizations-wars", "Cave of Wonders", "https://armorgames.com/play/5151/civilizations-wars", "Quick battles over towers: send your people from one to the next until the map is yours."),
    pick("Civilizations Wars: Ice Legend", "civilizations-wars-ice-legend", "Cave of Wonders", "https://armorgames.com/play/12915/civilizations-wars-ice-legend", "More of Civilizations Wars, in the snow and with a fourth people to play."),
    pick("Coinbox Hero", "coinbox-hero", "jmtb02", "https://armorgames.com/play/12247/coinbox-hero", "Jump at a coin box for money, and spend it on better ways of getting money out of the coin box."),
    pick("Color Pic-a-Pix Light Vol. 1", "color-pic-a-pix-1", "Conceptis", "https://www.kongregate.com/en/games/conceptis/color-pic-a-pix-light-vol-1", "Picture puzzles solved from number clues, in colour."),
    pick("Color Pic-a-Pix Light Vol. 2", "color-pic-a-pix-2", "Conceptis", "https://www.kongregate.com/en/games/conceptis/color-pic-a-pix-light-vol-2", "A second set of colour picture puzzles."),
    pick("Color Tangle", "color-tangle", "SimianLogic", "https://www.kongregate.com/en/games/simianlogic/color-tangle", "Untangle a knot of coloured wires by moving what they're tied to."),
    pick("Cover Color Game", "cover-color-game", "FreeWorldGroup", "http://www.freeworldgroup.com/g/i/cover-color-game.htm", "A calm puzzle about fitting coloured shapes where they belong."),
    pick("Defend Your Nuts", "defend-your-nuts", "Elliot Pace", "https://armorgames.com/play/12144/defend-your-nuts", "A squirrel with a bow keeps monsters away from its acorns, buying better weapons as it goes."),
    pick("Epic Battle Fantasy", "epic-battle-fantasy-1", "Matt Roszak", "https://kupogames.com/web-games/epic-battle-fantasy-1/", "Turn-based battles, one wave after another, full of jokes about other RPGs."),
    pick("Epic Battle Fantasy 2", "epic-battle-fantasy-2", "Matt Roszak", "https://kupogames.com/web-games/epic-battle-fantasy-2/", "The second round of turn-based battles, with more to fight and more to fight it with."),
    free(pick("Every Day the Same Dream", "every-day-the-same-dream", "Molleindustria", "https://www.molleindustria.org/flash/index.html?file=/swf/edtsd.swf", "A short, strange game about getting up and going to work, until you stop doing what's expected."), "https://www.molleindustria.org/swf/edtsd.zip", "Creative Commons BY-NC-SA 3.0, except its music"),
    pick("Flight", "flight", "Armor Games", "https://armorgames.com/play/7598/flight", "Throw a paper plane, upgrade it with what it collects, and throw it further."),
    pick("Fortress Magnus", "fortress-magnus", "Alexander Pechenkin", "https://armorgames.com/play/12344/fortress-magnus", "Steer a flying castle, shoot down waves of machines and spend their coins on bigger guns."),
    pick("GROW Cube", "grow-cube", "EYEZMAZE", "https://www.eyezmaze.com/game/grow_cube/index.html", "Ten things to put on a cube: the order you pick decides what they grow into."),
    pick("GROW Island", "grow-island", "EYEZMAZE", "https://www.eyezmaze.com/game/grow_Island.html", "Build up an island one panel at a time, and find the order that makes everything grow."),
    pick("GROW RPG", "grow-rpg", "EYEZMAZE", "https://www.eyezmaze.com/game/grow-rpg.html", "GROW as a tiny role-playing game: get the order right and the hero can win."),
    pick("GROW ver.1", "grow-1", "EYEZMAZE", "https://www.eyezmaze.com/flash/growV1.html", "The first GROW: put things on a ball and watch them change each other."),
    pick("Hapland", "hapland-1", "Robin Allen", "https://foon.uk/farcade/hapland/", "One small scene where everything does something: click the right things at the right moment to light the torches."),
    pick("Hapland 2", "hapland-2", "Robin Allen", "https://foon.uk/farcade/hapland2/", "Another little machine of a puzzle, and a harder one."),
    pick("Hapland 3", "hapland-3", "Robin Allen", "https://foon.uk/farcade/hapland3/", "The third and most devious Hapland."),
    pick("IndestructoTank", "indestructotank", "Antony Lavelle", "https://armorgames.com/play/24/indestructotank", "Your tank can't be hurt, so let explosions throw it into the air, and land on the enemy."),
    pick("Legend of the Void", "legend-of-the-void-1", "Obelisk Games", "https://armorgames.com/play/12694/legend-of-the-void", "A full role-playing game: explore, fight in turns, and collect weapons, armour and artifacts."),
    pick("Ninja Painter", "ninja-painter-1", "Silen Games", "https://armorgames.com/play/11591/ninja-painter", "Slide a ninja along the walls to paint them all: 30 colourful puzzles."),
    pick("Ninja Painter 2", "ninja-painter-2", "Silen Games", "https://armorgames.com/play/13690/ninja-painter-2", "More walls to paint, and more in the way."),
    free(pick("Oiligarchy", "oiligarchy", "Molleindustria", "https://www.molleindustria.org/flash/index.html?file=/swf/oiligarchy.swf", "Run an oil company: drill, bribe politicians, and see how long the world lasts."), "https://www.molleindustria.org/swf/oiligarchy.zip", "Creative Commons BY-NC-SA 3.0"),
    pick("Paladog", "paladog", "FazeCat", "https://armorgames.com/play/13262/paladog", "A dog knight leads an army of animals against the undead, cheering on whoever stands near."),
    pick("QWOP", "qwop", "Bennett Foddy", "https://foddy.net/legacy/Athletics.html", "Run 100 metres by moving each thigh and calf yourself. It's much harder than it sounds."),
    pick("Sonny", "sonny", "Krin", "https://armorgames.com/play/505/sonny", "You wake up as a zombie who can still think: a turn-based RPG with voices and a story."),
    pick("Sugar, Sugar", "sugar-sugar", "Bart Bonte", "https://armorgames.com/play/10638/sugar-sugar", "Draw lines for falling sugar to slide down, and fill every cup."),
    pick("Swords & Souls", "swords-and-souls", "SoulGame", "https://armorgames.com/play/17817/swords-and-souls", "Train your fighter with quick little games, then see how far that gets them in the arena."),
    free(pick("The McDonald's Videogame", "mcdonalds-videogame", "Molleindustria", "https://www.molleindustria.org/flash/index.html?file=/swf/mcdonalds.swf", "A biting parody: run a burger company from pasture to advertising, and try staying honest."), "https://www.molleindustria.org/swf/mcdonalds.zip", "Creative Commons BY-NC-SA 3.0"),
    pick("Winterbells", "winterbells", "Ferry Halim", "https://orisinal.com/g3/bells.htm", "A rabbit hops from bell to bell up into the sky. Simple and lovely."),
];

/// The pick a game is, installed or not.
pub fn of_game(game: &Game) -> Option<&'static Pick> {
    game.entries.iter().flat_map(|e| e.keys.iter()).find_map(|k| PICKS.iter().find(|p| p.key() == *k))
}

/// The pick, while it isn't installed: played on its page.
pub fn offered(game: &Game) -> Option<&'static Pick> {
    of_game(game).filter(|_| game.kind == Kind::Owned)
}

fn is_swf(program: &Path) -> bool {
    program.extension().is_some_and(|x| x.eq_ignore_ascii_case("swf"))
}

/// A Flash game: one of the picks, or a .swf on this computer.
pub fn is_flash(game: &Game) -> bool {
    of_game(game).is_some() || game.program().is_some_and(is_swf)
}

/// Adds the picks to what a scan found. One that's already here as a .swf of the same name is
/// that game, not a second card.
pub fn add(entries: &mut Vec<Entry>) {
    for e in entries.iter_mut().filter(|e| e.kind == Kind::Game && e.program.as_deref().is_some_and(is_swf)) {
        let name = crate::library::plain(&e.name);
        if let Some(p) = PICKS.iter().find(|p| crate::library::plain(p.name) == name) {
            e.keys.push(p.key());
        }
    }
    let here = |p: &Pick| entries.iter().any(|e| e.keys.contains(&p.key()));
    let offers: Vec<Entry> = PICKS.iter().filter(|p| !here(p)).map(offer).collect();
    entries.extend(offers);
}

fn offer(p: &Pick) -> Entry {
    let mut e = Entry::new(Source::AppMenu, p.name);
    e.kind = Kind::Owned;
    e.keys.push(p.key());
    e
}

/// The author's zip, downloaded for Install to unpack; deleted again after (`install::place`).
pub fn download(p: &Pick) -> Result<PathBuf, String> {
    let Some(i) = &p.install else { return Err(format!("{} can only be played on its author's page: {}", p.name, p.page)) };
    let dir = crate::store::data_home().join("lobby/flash");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let file = dir.join(format!("{}.zip", p.slug));
    let out = Command::new("curl").args(["-fsSL", "--retry", "2", "--max-time", "300", "-o"]).arg(&file).arg(i.zip).stdin(Stdio::null()).output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&file);
        return Err(format!("{} couldn't be downloaded from {}'s site: {}", p.name, p.by, String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sound() {
        for (i, p) in PICKS.iter().enumerate() {
            assert!(p.page.starts_with("http"), "{}", p.name);
            assert!(!crate::library::not_a_game(p.name), "{} would be dropped from the library", p.name);
            assert!(PICKS[..i].iter().all(|q| q.slug != p.slug && crate::library::plain(q.name) != crate::library::plain(p.name)), "{} twice", p.name);
        }
    }

    #[test]
    fn a_pick_already_here_is_one_card() {
        let mut here = Entry::new(Source::AppMenu, "Age of War");
        here.program = Some("/g/Flash/age_of_war.swf".into());
        // Another game of a pick's name, not a Flash one.
        let mut other = Entry::new(Source::Folder, "Flight");
        other.program = Some("/g/Flight/Flight.exe".into());
        let mut entries = vec![here, other];
        add(&mut entries);
        let games = crate::library::merge(entries, &[]);
        assert_eq!(games.len(), PICKS.len() + 1);
        let war: Vec<&Game> = games.iter().filter(|g| g.name == "Age of War").collect();
        assert_eq!((war.len(), war[0].kind), (1, Kind::Game));
        assert!(of_game(war[0]).is_some() && offered(war[0]).is_none());
        let flight: Vec<&Game> = games.iter().filter(|g| g.name == "Flight").collect();
        assert_eq!(flight.len(), 2);
        assert_eq!(flight.iter().filter(|g| is_flash(g)).count(), 1);
    }
}
