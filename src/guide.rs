//! What "How Lobby Works" in the main menu says, for someone coming from Windows. It has to stay
//! true: a change to what Lobby does with setups, fixes, saves or protection changes it here too.

/// A page of Lobby's that an answer sends to: a button under it.
#[derive(Clone, Copy, PartialEq)]
pub enum Opens {
    Setups,
    Protons,
    Saves,
    Places,
}

impl Opens {
    /// Named as in the main menu.
    pub fn label(self) -> &'static str {
        match self {
            Opens::Setups => "Windows Setups",
            Opens::Protons => "Proton Versions",
            Opens::Saves => "Saved Games",
            Opens::Places => "Where Lobby Looks",
        }
    }
}

pub struct Answer {
    pub question: &'static str,
    /// {home}: the person's own home folder.
    pub text: &'static str,
    pub opens: Option<Opens>,
}

pub struct Part {
    pub title: &'static str,
    pub answers: &'static [Answer],
}

const fn a(question: &'static str, text: &'static str) -> Answer {
    Answer { question, text, opens: None }
}

const fn with(question: &'static str, text: &'static str, opens: Opens) -> Answer {
    Answer { question, text, opens: Some(opens) }
}

pub const INTRO: &str = "Lobby finds the games on this computer, whichever store, launcher or folder they're in, and shows them in one window. Press Play and it does the rest: it gives a Windows game what it needs to run on Linux, fixes known problems, and copies its saves after you play.";

pub const PARTS: &[Part] = &[
    Part {
        title: "Windows games on Linux",
        answers: &[
            a(
                "How can a Windows game run here?",
                "Through Proton, made by Valve, the company behind Steam. When the game asks Windows for something, Proton answers in its place. There's no copy of Windows to install or buy.\n\nMany games just run, some need a fix, and a few don't run at all. A game's Linux version, if that's the one you have, runs without any of this.",
            ),
            with(
                "What's a Windows setup?",
                "The first time you play a Windows game, a folder is made for it that looks like a small Windows computer: a C: drive with Program Files, a user folder, and a registry. The game's settings, and often its saves, are in there.\n\nMost games get one of their own, so one game's changes can't break another. It takes a few hundred MB. Elsewhere you'll see it called a “Wine prefix”: it's the same thing.\n\nDon't delete one to free up space: the saves in it go too. For Steam's games, Steam makes and keeps them.",
                Opens::Setups,
            ),
            a(
                "What's gamefix?",
                "The part of Lobby that gets stubborn games to start. It looks at a game's files, works out what's missing or set wrong for Linux, and sets that up: a Windows component, a setting, another Proton.\n\nFor a game you downloaded, it does this when you first press Play. It leaves a Steam game alone unless you press Fix on the game's page, and Undo takes that back. It can't fix everything.",
            ),
            with(
                "What's GE-Proton?",
                "A version of Proton made by the community. It plays more of the videos in games and has extra fixes for some of them, so Lobby uses it for most games that aren't from Steam. A game stays on the version it was set up with, because changing it can break a game that works.",
                Opens::Protons,
            ),
            a(
                "Why won't some online games run?",
                "Some use an anti-cheat that only works on Windows, or that the game's maker hasn't turned on for Linux. Neither Lobby nor you can change that. When Lobby knows a game is one of those, it says so on the game's page.",
            ),
        ],
    },
    Part {
        title: "Playing",
        answers: &[
            with(
                "How do I install a game I downloaded?",
                "Leave it in your Downloads folder, and it shows up on the Downloads page. Press Install there. Lobby unpacks a zip by itself. If it's an installer, it opens, and you click through it as you would on Windows.\n\nThe game isn't there? Press + at the top left and pick the program that starts it, or tell Lobby which folder to look in.",
                Opens::Places,
            ),
            a(
                "A game doesn't start. What now?",
                "Open its page. If a start failed, Lobby shows the likely reason there, if it could tell, and the buttons that may help, such as Fix it. Further down, Proton lets you try another version, unless Steam starts the game.\n\nStill nothing? Report a problem, on the same page, sends what went wrong to Lobby's maker. You see everything before it goes.",
            ),
            a(
                "A game froze. Where's the Task Manager?",
                "Press Stop on the game in Lobby: it closes the game, even one that doesn't answer any more. What you hadn't saved in the game is lost.",
            ),
            a(
                "What happens to Steam, Heroic or Lutris?",
                "They keep working. Lobby needs Steam, which still installs and starts its own games. The others you can keep or remove.\n\nLobby starts their games itself. To do that, it may move a game's Windows setup to its own folder and leave a link in the old place. The game still works in the other launcher, with the same saves.",
            ),
        ],
    },
    Part {
        title: "Your files",
        answers: &[
            a(
                "Where's my C: drive?",
                "Linux has no drive letters. Everything is under one folder, written /.\n\nYour own folder is {home}, like C:\\Users\\you on Windows. It's often written ~ for short. Other drives usually show up inside /run/media, /media or /mnt, and in your file manager's side bar.\n\nFiles and folders whose name starts with a dot are hidden. In most file managers, Ctrl+H shows them.",
            ),
            with(
                "Where are my saves?",
                "A Windows game keeps them inside its Windows setup, in the same folders as on Windows. A Linux game keeps them in your own folder. When Lobby knows where they are, the game's page has a button to open them, under Saves.\n\nLobby also copies them after you play, and keeps the copies after the game is uninstalled. It can't find every game's saves: before you uninstall a game you've played, it warns you if it found none.",
                Opens::Saves,
            ),
            a(
                "Can I use the games on my Windows drive?",
                "Often, yes: Lobby lists them, and many start from there. Their Windows setups stay on a Linux drive, because Proton can't use a Windows-format one for that. Lobby also looks for your old saves on that drive, and the game's page offers to bring them over.\n\nIf the drive can only be read, Windows didn't fully shut down. Turn off Fast Startup in Windows, then shut it down.",
            ),
            a(
                "What does uninstalling delete?",
                "The game's files and its entry in the app menu. Lobby asks whether its Windows setup should go too, and tells you what happens to your saves. Steam uninstalls its own games.",
            ),
        ],
    },
    Part {
        title: "Safety",
        answers: &[
            a(
                "Can a game harm my computer?",
                "Lobby starts games behind a wall. A game can't read your passwords, browser profiles or store sign-ins, and can't make itself start with your computer. A download you haven't played yet is kept apart even more: it sees only its own folder, and has no internet. You can change this for each game under Protection on its page.\n\nSteam starts its own games, so those don't have this wall. And Lobby doesn't check files for viruses: only download games from places you trust.",
            ),
            a(
                "Can a Windows virus run on Linux?",
                "Some can, through Proton, like any Windows program. That's what the wall above is for. Programs you open yourself, outside Lobby, aren't behind it.",
            ),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_home_is_filled_in() {
        for answer in PARTS.iter().flat_map(|p| p.answers) {
            assert!(!answer.text.replace("{home}", "").contains(['{', '}']), "{}", answer.question);
        }
    }
}
