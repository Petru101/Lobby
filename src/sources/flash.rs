//! Flash games worth playing, on the Online page: a short hand-picked list out of the many
//! thousands in Flashpoint (`flashpoint`), which each plays in. Play downloads the game from
//! Flashpoint's server the first time, and Flashpoint before that when it isn't here. Lobby
//! holds no game and no copy of one. A game goes on this list only once seen starting.

use crate::library::{Entry, Game, Key, Kind, Source};
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
pub struct Pick {
    pub name: &'static str,
    /// Its key in the saved library: never changed once out.
    slug: &'static str,
    /// Its id in Flashpoint's catalogue.
    pub id: &'static str,
    pub by: &'static str,
    /// What it is, in a sentence.
    pub about: &'static str,
}

impl Pick {
    fn key(&self) -> Key {
        key(self.slug)
    }
}

/// A Flash game's key: a pick's slug, or any other's id in Flashpoint.
fn key(what: &str) -> Key {
    Key::Store("flash".into(), what.into())
}

const fn pick(name: &'static str, slug: &'static str, id: &'static str, by: &'static str, about: &'static str) -> Pick {
    Pick { name, slug, id, by, about }
}

pub const PICKS: &[Pick] = &[
    pick("Age of War", "age-of-war", "c85ff4e3-1e2d-4b4e-8c4f-958d9db4aff2", "Louissi", "Send out soldiers and build turrets, and evolve from cavemen to the future before the other base does."),
    pick("Age of War 2", "age-of-war-2", "11d24b18-7506-4b69-bb77-a89987a5f3d7", "Louissi", "The bigger sequel: more soldiers, more turrets and seven ages to fight through."),
    pick("Age of Warriors: Roman Conquest", "age-of-warriors-roman", "271b9c08-7084-07fd-8f7b-bac42884bd32", "Legendary Warrior", "Send Romans to the gold mine, then spend what they dig on soldiers to hold the land."),
    pick("Age of Warriors: Viking Campaign", "age-of-warriors-viking", "ddba3f25-5722-1caa-98f6-1aa1de8ef2ac", "Legendary Warrior", "Mine gold, raise an army of Vikings, and take the enemy's side of the field."),
    pick("Agony: The Portal", "agony-the-portal", "8287dea5-da25-a0ef-e950-e377b1aba50a", "OneExtraGames", "A fighting role-playing game: you're the lord of the undead, freed by careless grave robbers."),
    pick("Awesome Tanks", "awesome-tanks", "1efa7186-01cd-4307-8662-74500c655eac", "Alexander Gette", "Drive a small tank through mazes, and spend the coins you find on bigger guns."),
    pick("Awesome Tanks 2", "awesome-tanks-2", "a2449172-de63-8dd4-416f-407192bf9ab5", "EmitterCritter", "More mazes, more weapons, and mines to lay behind you."),
    pick("B&W Link-a-Pix Light Vol. 1", "bw-link-a-pix-1", "339b168b-b5f4-42b2-aaa8-fe7de27f9d5d", "Conceptis", "Join pairs of numbers with paths of the right length, and a picture appears."),
    pick("B&W Pic-a-Pix Light Vol. 1", "bw-pic-a-pix-1", "f7571a95-c27d-4a74-83d3-450ea5f506fd", "Conceptis", "Number clues beside a grid, and a hidden picture once you've worked out which squares to paint."),
    pick("Basic Logic Fill-a-Pix Light Vol. 1", "fill-a-pix-1", "10dbc2be-cefc-4a03-b829-766f59d1c58f", "Conceptis", "Each number says how many squares around it to paint: a bit of Minesweeper that ends in a picture."),
    pick("Battle Panic", "battle-panic", "fc95b35f-02bf-4fdf-bc76-773b95467346", "Ninja Kiwi", "Build a village, gather wood and gold, and hold off waves of monsters with towers and soldiers."),
    pick("Bubble Tanks 2", "bubble-tanks-2", "ee207da5-1ced-4e12-8f96-2ced3073b352", "Hero Interactive", "Burst enemy tanks, collect their bubbles, and grow into ever bigger tanks with better weapons."),
    pick("Burrito Bison", "burrito-bison", "0b3c1c87-cee8-41dd-8681-7d8f2443f13a", "Juicy Beast", "Launch a wrestler in a bison mask across candy land, bouncing off gummy bears as far as he'll go."),
    pick("Burrito Bison Revenge", "burrito-bison-revenge", "d9eb07e0-ea61-4528-8158-c83f7cb948e9", "Juicy Beast", "More gummy bears to bounce off, more doors to smash, and more to upgrade."),
    pick("Canabalt", "canabalt", "ca5c0488-f894-4f2f-b92c-95ec4f836eaa", "Adam Saltsman", "Run over the rooftops of a falling city with one button: the game that made endless runners popular."),
    pick("Caribbean Admiral", "caribbean-admiral", "c7076740-fbd2-422c-b522-9ecc13b4cfdd", "Vogd", "Build up a pirate-hunting fleet, trade between towns, and sink the ghost ship that came out of the fog."),
    pick("Caribbean Admiral 2", "caribbean-admiral-2", "ca368717-30cc-e35a-f8c7-b1189b39df5b", "Vogd", "A bigger sea, with more ships to buy, upgrade and lead into battle."),
    pick("Castle Woodwarf 2", "castle-woodwarf-2", "27f26873-c273-4ef0-bf8e-9d33e0212ee8", "Domo Games", "Put dwarves to work fishing, chopping and fighting, and keep their dragon and city safe."),
    pick("Civ Wars 2", "civ-wars-2", "53f71612-ffd9-9b1d-4b69-1645f063d852", "Cave of Wonders", "Take over the map tower by tower, this time as an evil wizard after a princess."),
    pick("Civilizations Wars", "civilizations-wars", "0a1a6a6c-3035-46a6-bd56-260a0677b29e", "Cave of Wonders", "Quick battles over towers: send your people from one to the next until the map is yours."),
    pick("Civilizations Wars 2: Epic", "civilizations-wars-2", "6ec9ebc7-76d4-410e-b8ae-f8013e54aafc", "Cave of Wonders", "An evil wizard has the princess: more towers, more spells and bosses on the way to her."),
    pick("Civilizations Wars 3", "civilizations-wars-3", "283ef639-9acb-62ef-f52f-046504934476", "Cave of Wonders", "The third war over towers, with new quests and battles."),
    pick("Civilizations Wars 4: Monsters", "civilizations-wars-4", "b674e1df-221c-42c0-83cf-e43ca73fc114", "Cave of Wonders", "Towers again, in a land of giants, robots and maybe zombies."),
    pick("Civilizations Wars: Homecoming", "civilizations-wars-homecoming", "67081e15-0b22-4257-a62a-5ae5a8db8f60", "Cave of Wonders", "Fight across the map to reach the ship that takes your tribe home."),
    pick("Civilizations Wars: Ice Legend", "civilizations-wars-ice-legend", "0668542c-86b0-4fdf-a092-80273591e1fb", "Cave of Wonders", "More of Civilizations Wars, in the snow and with a fourth people to play."),
    pick("Classic Battleships Light Vol. 1", "battleships-1", "67fcdb3f-8908-4185-92f4-3af317ba93b5", "Conceptis", "Find a hidden fleet from the numbers beside the grid: Battleships as a logic puzzle."),
    pick("Classic Hashi Light Vol. 1", "hashi-1", "6bdb0e13-6cb1-40e5-bd39-9ae13a40c0fe", "Conceptis", "Join islands with bridges so that each has as many as its number says."),
    pick("Coinbox Hero", "coinbox-hero", "bd407949-5b32-a59a-b181-d25fc0b6707c", "jmtb02", "Jump at a coin box for money, and spend it on better ways of getting money out of the coin box."),
    pick("Color Link-a-Pix Light Vol. 1", "color-link-a-pix-1", "5b181c75-6c4a-4f78-bd8c-59a65aa17244", "Conceptis", "Join pairs of coloured numbers with paths of the right length, and a picture appears."),
    pick("Color Link-a-Pix Light Vol. 2", "color-link-a-pix-2", "937578be-99ed-8bac-6cd0-2de2865c36af", "Conceptis", "A second set of coloured paths to draw."),
    pick("Color Pic-a-Pix Light Vol. 1", "color-pic-a-pix-1", "875c78f5-cce9-404b-8e9b-c6ba3b0749d9", "Conceptis", "Picture puzzles solved from number clues, in colour."),
    pick("Color Pic-a-Pix Light Vol. 2", "color-pic-a-pix-2", "4c110bd1-0354-439e-a4de-b746e9aa5398", "Conceptis", "A second set of colour picture puzzles."),
    pick("Color Tangle", "color-tangle", "1b8aa926-14fc-4d90-856a-35e79d487435", "SimianLogic", "Untangle a knot of coloured wires by moving what they're tied to."),
    pick("Cover Color Game", "cover-color-game", "28365fa0-9f23-478e-b28e-03fa12508147", "FreeWorldGroup", "A calm puzzle about fitting coloured shapes where they belong."),
    pick("Cyber Chaser", "cyber-chaser", "06357dbb-1e74-ab0d-4bad-427e7cc23835", "Silen Games", "Fly and shoot through an endless run of robots, and buy better gear with what you collect."),
    pick("Cyber Chaser: Counterthrust", "cyber-chaser-counterthrust", "7749a5f1-7e28-4a2e-a687-b2cabc516c89", "Silen Games", "The next run, with more enemies and more to buy."),
    pick("Defend Your Nuts", "defend-your-nuts", "dc19aa33-ec6c-b5a8-4061-1c24d963c664", "Elliot Pace", "A squirrel with a bow keeps monsters away from its acorns, buying better weapons as it goes."),
    pick("Defend Your Nuts 2", "defend-your-nuts-2", "99a55696-d442-0b85-e2d2-144d2d51e439", "Elliot Pace", "The squirrel is back, and so are the monsters after its acorns."),
    pick("Doodle God", "doodle-god", "17f7d182-76de-4c25-ba86-3e0a6ed4a70a", "JoyBits", "Mix fire, water, earth and air, then mix what you get, until you've made a whole world."),
    pick("Dot-a-Pix Light Vol. 1", "dot-a-pix-1", "772e4e8e-68a8-4476-849e-3f23ebd66910", "Conceptis", "Join the dots, for patient people: hundreds of them to a picture."),
    pick("Duck Life 4", "duck-life-4", "e41bbfa1-1de6-41e8-81ff-a1012d00143c", "Wix Games", "Train a team of ducks to run, swim, fly and climb, then race them to the championship."),
    pick("Earn to Die 2012", "earn-to-die-2012", "585c6f74-8a8e-4384-8e8e-61e831d15fa6", "Toffee Games", "Drive a patched-up car through zombies as far as the fuel lasts, upgrade it, and go further."),
    pick("Epic Battle Fantasy", "epic-battle-fantasy-1", "64e3213b-9c15-454f-9f4f-7de04b699caa", "Matt Roszak", "Turn-based battles, one wave after another, full of jokes about other RPGs."),
    pick("Epic Battle Fantasy 2", "epic-battle-fantasy-2", "c49f64ff-1e5e-432a-8029-8aad956f67c2", "Matt Roszak", "The second round of turn-based battles, with more to fight and more to fight it with."),
    pick("Epic Battle Fantasy 3", "epic-battle-fantasy-3", "69f0460c-3866-4763-a110-6d0193e65a36", "Matt Roszak", "The series grows a whole world to explore, with quests, equipment and puzzles between battles."),
    pick("Epic Combo! Redux", "epic-combo-redux", "5ef02090-3dfd-4cc2-a4cf-c62ac1f0220e", "jmtb02", "Hit turtles with a hammer and keep them in the air, with machines to buy that do it for you."),
    pick("Every Day the Same Dream", "every-day-the-same-dream", "de490cab-3f51-4db8-81f6-88233855355b", "Molleindustria", "A short, strange game about getting up and going to work, until you stop doing what's expected."),
    pick("Factory Balls", "factory-balls", "da033318-11cc-420c-8742-e67d326414d4", "Bart Bonte", "Dip, cover and plant balls in the right order to make the one on the box."),
    pick("Five Leaf Clover", "five-leaf-clover", "45b5816f-e7fd-9fc3-76f9-8013e2baed31", "Moczan", "Breed clovers, one generation after another, to get the luckiest one there is."),
    pick("Flight", "flight", "09f92f27-cacd-4d23-b8fa-5784ed89ed78", "Armor Games", "Throw a paper plane, upgrade it with what it collects, and throw it further."),
    pick("flOw", "flow", "47ad0667-9626-4f19-868f-1a3971e9a045", "Jenova Chen", "Drift through the deep as a small creature, eat others, and grow: calm, and lovely to look at."),
    pick("Fortress Magnus", "fortress-magnus", "439a9cf6-5d84-45ca-9658-a07f50993f36", "Alexander Pechenkin", "Steer a flying castle, shoot down waves of machines and spend their coins on bigger guns."),
    pick("GemCraft: Labyrinth", "gemcraft-labyrinth", "265b4d21-302b-3e90-3aaa-0f38f0630e23", "Game in a Bottle", "Tower defence where the towers fire magic gems, which you make and mix yourself."),
    pick("Gifts Pusher", "gifts-pusher", "fdb68561-751c-46ea-bef6-2db4901b1212", "Lampogolovii", "Push Christmas gifts into place with books, bats, boxes and whatever else is lying around."),
    pick("Gifts Pusher 2", "gifts-pusher-2", "598e980f-6015-499c-aca5-7bba4abd72c8", "Lampogolovii", "More gifts to knock into their places."),
    pick("Go Go Goblin 2", "go-go-goblin-2", "8067ad6e-8ed0-3ca0-6dcf-e169886b644d", "IriySoft", "The goblin flies again, with a shop full of things to help."),
    pick("Go Go Goblin!", "go-go-goblin", "019a262a-9118-fca8-9c7b-e90ef1539dce", "IriySoft", "Launch a goblin as far as he'll fly, and buy him better ways of flying."),
    pick("Granny Strikes Back", "granny-strikes-back", "85047ba1-9e1a-8a72-0ce9-cc33c5409553", "Silen Games", "A flying saucer lands by Granny's house in the woods, and she's not having it."),
    pick("GROW Cube", "grow-cube", "bb92c3a6-94c5-473e-b2c1-ca14fdb6232d", "EYEZMAZE", "Ten things to put on a cube: the order you pick decides what they grow into."),
    pick("GROW Island", "grow-island", "f32c329d-5738-49ec-b00c-93ced5e2d353", "EYEZMAZE", "Build up an island one panel at a time, and find the order that makes everything grow."),
    pick("GROW RPG", "grow-rpg", "7465f109-77a4-f52b-5b95-773d6d219d04", "EYEZMAZE", "GROW as a tiny role-playing game: get the order right and the hero can win."),
    pick("Hapland", "hapland-1", "710cba37-2f26-491a-a5d5-bd3f9cc5f671", "Robin Allen", "One small scene where everything does something: click the right things at the right moment to light the torches."),
    pick("Hapland 2", "hapland-2", "2802893e-d1a1-4786-b30a-691d49060630", "Robin Allen", "Another little machine of a puzzle, and a harder one."),
    pick("Hapland 3", "hapland-3", "a55f0e3e-94c0-45dc-b4d7-f9cb19400c82", "Robin Allen", "The third and most devious Hapland."),
    pick("Hashi Light Vol. 2", "hashi-2", "764e6c68-bd39-4d37-a76d-67f515560070", "Conceptis", "A second set of islands and bridges."),
    pick("Hordes and Lords", "hordes-and-lords", "6dfd9665-349d-d8b2-8fa0-16b2a476d042", "yarg__", "Command medieval armies in real time, with hundreds of soldiers on the field at once."),
    pick("IcyGifts", "icygifts", "25bb602f-5181-412d-873f-ecca3251a13b", "Silen Games", "One click starts a chain of explosions: make it big enough to free the gifts from the ice."),
    pick("IcyGifts 2", "icygifts-2", "1ddcd8bf-10db-4791-bf4b-4e9faa416a8a", "Silen Games", "Santa is frozen now too: more bombs, more chains, more upgrades."),
    pick("IndestructoTank", "indestructotank", "824643b0-fb12-42dd-bb82-16e6fa6ff403", "Antony Lavelle", "Your tank can't be hurt, so let explosions throw it into the air, and land on the enemy."),
    pick("Infectonator!", "infectonator", "814601dd-1ac1-45cb-8fc1-a4cc4d3619bb", "TOGE Productions", "Start one infection, and have a minute to turn the whole crowd into zombies."),
    pick("Inferno", "inferno", "a7ec7eab-4a99-4846-96c0-2d1876947a86", "The Podge", "Jump and climb through burning buildings with a fire hose, and put them out."),
    pick("Insectonator", "insectonator", "f25e7cdc-923f-4a5a-a221-7c28e94f76af", "FlyAnvil", "Bugs crawl over the screen, and you have a growing pile of weapons to deal with them."),
    pick("Into Space 2", "into-space-2", "10794ec9-8d8e-d839-3692-405a7401fa48", "Barbarian Games", "Bigger rockets, missions to do on the way up, and Mars to aim for."),
    pick("Into Space 3: Xmas Story", "into-space-3", "3c365c18-13e8-c748-fe13-f586a39b4fe1", "Barbarian Games", "Aliens took Santa's presents, and your rocket goes up to get them back."),
    pick("Into Space!", "into-space", "87bb5983-d02a-43a9-bbbf-fca8f0854d6e", "Barbarian Games", "Launch a rocket, upgrade it, and launch again until it gets out of the sky."),
    pick("Jacksmith", "jacksmith", "a94d865c-cb38-4d31-96f3-dda26502c4a3", "Flipline Studios", "You're a donkey and a blacksmith: pour, hammer and sharpen each weapon, then see it used in battle."),
    pick("Kamikaze Pigs", "kamikaze-pigs", "1e837b51-a94a-43b1-8a2b-80ece01ad9e0", "MostroGames", "Set off one pig, and hope the explosion reaches all the others."),
    pick("Legend of the Void", "legend-of-the-void-1", "8702167b-4176-424c-9f6e-abf80992a00a", "Obelisk Games", "A full role-playing game: explore, fight in turns, and collect weapons, armour and artifacts."),
    pick("Legend of the Void 2", "legend-of-the-void-2", "e45bfa9b-aabf-4afc-bbb4-9c69cd61c9ec", "Obelisk Games", "The journey goes on, longer than the first and with new ways to fight."),
    pick("The Looney Tunes Show: There Goes the Neighborhood", "looney-tunes-neighborhood", "7af852a0-876a-2143-a58b-b2a9cdab3e8f", "Bamtang", "Bugs and Daffy jump across the neighbourhood to save movie night."),
    pick("LOOT The Game", "loot-the-game", "d162a9e5-c016-d357-d29e-7d7c5070e63d", "jmtb02", "Fight through train cars full of loot, and keep whatever better weapons you find."),
    pick("Maze-a-Pix Light Vol. 1", "maze-a-pix-1", "92e64443-0ceb-486e-8ed4-6fb0088842cb", "Conceptis", "Mazes whose way out turns into a picture."),
    pick("The McDonald's Videogame", "mcdonalds-videogame", "46ea2417-7474-4c2e-9e81-486ce46b0387", "Molleindustria", "A biting parody: run a burger company from pasture to advertising, and try staying honest."),
    pick("Monster Saga", "monster-saga", "44a12ba0-d4fa-a508-d6e3-b40494be1892", "indocg", "Catch, train and evolve 24 monsters, and take them on missions to free your island."),
    pick("Monster Slayers", "monster-slayers", "d2e6b7b7-455d-4887-4004-5f726ae3bf6d", "Nerdook", "Lead a band of five on random quests, and clear the land of monsters."),
    pick("Motherload", "motherload", "2d21f724-00d5-49cd-bb48-0cf0a0abfea5", "XGen Studios", "Dig for minerals on Mars, sell them for a better digger, and go deeper than is wise."),
    pick("Murloc RPG", "murloc-rpg", "d1a18865-0766-4765-acb9-4c9b29b714d2", "GamerDisclaimer", "World of Warcraft from the other side: you're the murloc."),
    pick("Mushroom Madness", "mushroom-madness", "ec3dd6f5-166a-5ee2-0f6a-599ebf2d8ef0", "Silen Games", "Keep hungry animals off your mushrooms with a fly swatter, then with much worse."),
    pick("Mushroom Madness 2", "mushroom-madness-2", "dc15773d-e1de-ee97-18eb-c9bcd14a5847", "Silen Games", "More animals, more mushrooms, and more ways to keep them apart."),
    pick("Mushroom Madness 3", "mushroom-madness-3", "421cea51-627e-fbd2-155c-9a6d43acff54", "Silen Games", "About a hundred levels of it, with the Hedgehog King watching."),
    pick("Ninja Painter", "ninja-painter-1", "06042f5e-fd62-482d-a222-46b56e81ac5b", "Silen Games", "Slide a ninja along the walls to paint them all: 30 colourful puzzles."),
    pick("Ninja Painter 2", "ninja-painter-2", "ea7ece99-dc71-4f82-9041-1f34919512ae", "Silen Games", "More walls to paint, and more in the way."),
    pick("Nuclear Plant", "nuclear-plant", "4dbbbee3-502c-eb1c-ae9e-81c47150a198", "PPLLAAYY", "Something has gone wrong at the plant: go in with a gun and find out what."),
    pick("Nuclear Plant 2", "nuclear-plant-2", "5858fe1b-102f-fa4f-e8bd-3b7fca0caab5", "PPLLAAYY", "Back among the mutants, with more guns."),
    pick("Oiligarchy", "oiligarchy", "e578f42b-d222-428b-a30e-b787c3b37a64", "Molleindustria", "Run an oil company: drill, bribe politicians, and see how long the world lasts."),
    pick("Overhaul", "overhaul", "2758fc9f-08b8-b885-fd27-fc1d78cfe0a8", "ryzed", "Modules fall from the sky: match three to make a better one, and build a station that can defend itself."),
    pick("Parasites United", "parasites-united", "04ee865f-5caa-4f61-aac1-7bfbd335a54c", "Bamboo Hut Games", "Breed parasites and send them to battle their way through a body."),
    pick("QWOP", "qwop", "d0dee3fc-6bce-49c8-8408-06c763b1109a", "Bennett Foddy", "Run 100 metres by moving each thigh and calf yourself. It's much harder than it sounds."),
    pick("Robot Legions", "robot-legions", "53850faa-1b87-145e-d4f2-ccea2c24190d", "Sentry Games", "Shoot your way through legions of robots to get your planet back."),
    pick("Sands of the Coliseum", "sands-of-the-coliseum", "7ce2928a-429f-48bc-92d0-c84f3abeec92", "Berzerk Studio", "Hire, arm and train gladiators, and fight your way up the rankings. Bloody."),
    pick("Save the Princess", "save-the-princess", "a2661102-d87d-412d-8868-fec40a53910e", "Silen Games", "Small, colourful puzzles between a knight and his princess."),
    pick("Siegius Arena", "siegius-arena", "c5483c8b-ba2b-4e5a-a477-a3995bc41a9a", "Sky9 Games", "A gladiator's story of betrayal and revenge, told one arena fight at a time."),
    pick("Skyscrapers Light Vol. 1", "skyscrapers-1", "9f522af4-94df-447a-ae4f-818165c86926", "Conceptis", "Place towers of different heights so that as many show from each side as its number says."),
    pick("Solarmax", "solarmax", "e721e2f7-9e7f-428c-b538-3c334ccd671e", "Nico Tuason", "Send clouds of tiny ships from planet to planet: war in space, down to its simplest."),
    pick("Solarmax 2", "solarmax-2", "3d1d3569-15b5-4024-061e-27fe35c47f33", "Nico Tuason", "The war goes on to the whole galaxy, one planet at a time."),
    pick("Sonny", "sonny", "c9d30e07-e1c1-46d9-a097-1732a9683644", "Krin", "You wake up as a zombie who can still think: a turn-based RPG with voices and a story."),
    pick("Sugar, Sugar", "sugar-sugar", "4b9444a4-5545-4fc3-b03a-48b493d77890", "Bart Bonte", "Draw lines for falling sugar to slide down, and fill every cup."),
    pick("Swarm Queen", "swarm-queen", "2efa26b8-6bcb-bbfc-0c27-e306cb251a0a", "Flyborg", "Real-time strategy with you as the queen of an alien swarm."),
    pick("Swords & Souls", "swords-and-souls", "602762ba-a1b6-4810-8093-e5dbf0c33b61", "SoulGame", "Train your fighter with quick little games, then see how far that gets them in the arena."),
    pick("Sym-a-Pix Light Vol. 1", "sym-a-pix-1", "334a1713-2456-4e62-abdf-659ed7fb8e71", "Conceptis", "Draw a symmetrical block around each dot, and a picture appears."),
    pick("Symbiosis", "symbiosis", "e66cc2b2-2db7-468d-a524-abf786055c91", "The Gamest Studio", "Plants defend the Earth from crystal aliens, in a tower defence game of leaves and roots."),
    pick("Symbiosis: Greenland", "symbiosis-greenland", "4dfa5f94-c29e-d6e8-d17e-983bfe8097b3", "jarofed", "One crystal got away to Greenland, and the plants go after it."),
    pick("Takeover", "takeover", "23551fb0-9224-4581-9bc4-b81887b0c767", "IriySoft", "Raise armies, take castles and villages, and take over the map."),
    pick("Tequila Zombies", "tequila-zombies", "7ae2f132-b9f9-445d-a71b-36e60251bb69", "IriySoft", "Shoot zombies and drink tequila for as long as you last."),
    pick("Tequila Zombies 2", "tequila-zombies-2", "72de37bb-b4af-4dfc-b16c-e5231d930e79", "IriySoft", "Miguel has company now, and there are more zombies for both of them."),
    pick("Tequila Zombies 3", "tequila-zombies-3", "23857723-4ca8-4e73-b48d-c844501381a1", "IriySoft", "Zombies, vampires and demons stand between three friends and one very good bottle."),
    pick("Tic-Tac-Logic Light Vol. 1", "tic-tac-logic-1", "8b567e8f-1a37-4ed1-aec1-e56a7b752744", "Conceptis", "Fill a grid with X's and O's, never more than two alike in a row."),
    pick("Ultimate Five Leaf Clover", "ultimate-five-leaf-clover", "23cd13dc-6035-4b2d-67fb-38d0cab2bd15", "Moczan", "The bigger Five Leaf Clover: crossbreed clovers and leave them growing while you're away."),
    pick("Ultimate Santa Battle", "ultimate-santa-battle", "542f6315-bdb1-4599-92ef-52737352f5b6", "Nerdook", "Santa fights off shadow demons with Christmas-themed attacks: the longer the combo, the better."),
    pick("Upgrade Complete", "upgrade-complete", "811dfa60-4af8-495a-a934-f557a9237d1e", "Antony Lavelle", "A joke about upgrades that's also a good shooter: even the menu and the graphics have to be bought."),
    pick("Utopian Mining", "utopian-mining", "12c014d6-5a1c-4931-9698-64235e862010", "Schulles", "Dig, sell what you find, and rebuild the town above the mine."),
    pick("Wallace's Workshop", "wallaces-workshop", "02d32e71-c899-0284-7b25-470effbe4740", "Aardman", "Wallace and Gromit's puzzles: put contraptions together so that they get the job done."),
    pick("Winterbells", "winterbells", "f2ef4cb5-c85a-436f-9784-c96078eb7270", "Ferry Halim", "A rabbit hops from bell to bell up into the sky. Simple and lovely."),
];

/// The pick a game is, installed or not.
pub fn of_game(game: &Game) -> Option<&'static Pick> {
    game.entries.iter().find_map(of_entry)
}

fn of_entry(e: &Entry) -> Option<&'static Pick> {
    e.keys.iter().find_map(|k| PICKS.iter().find(|p| p.key() == *k))
}

/// The pick, when it plays in Flashpoint: not one that's here as a .swf of its own.
pub fn in_flashpoint(game: &Game) -> Option<&'static Pick> {
    of_game(game).filter(|_| !game.entries.iter().any(|e| of_entry(e).is_some() && e.program.is_some()))
}

/// The id in Flashpoint of a game that plays there: a pick, or one someone got in Flashpoint
/// itself (`flashpoint::kept`).
pub fn flashpoint_id(game: &Game) -> Option<&str> {
    if of_game(game).is_some() {
        return in_flashpoint(game).map(|p| p.id);
    }
    game.entries.iter().filter(|e| e.program.is_none()).flat_map(|e| &e.keys).find_map(|k| match k {
        Key::Store(s, id) if s == "flash" && crate::flashpoint::is_id(id) => Some(id.as_str()),
        _ => None,
    })
}

/// Marks a pick just downloaded as a game that's here, as the next scan finds it.
pub fn is_here(game: &mut Game) {
    game.kind = Kind::Game;
    for e in game.entries.iter_mut().filter(|e| of_entry(e).is_some()) {
        e.kind = Kind::Game;
    }
}

fn is_swf(program: &Path) -> bool {
    program.extension().is_some_and(|x| x.eq_ignore_ascii_case("swf"))
}

/// A Flash game: one of the picks or Flashpoint's, or a .swf on this computer.
pub fn is_flash(game: &Game) -> bool {
    of_game(game).is_some() || flashpoint_id(game).is_some() || game.program().is_some_and(is_swf)
}

/// Adds the picks to what a scan found: games once Flashpoint has downloaded them, offers until
/// then. One that's already here as a .swf of the same name is that game, not a second card.
/// Then the games someone got in Flashpoint itself.
pub fn add(entries: &mut Vec<Entry>) {
    add_with(entries, &crate::flashpoint::files(PICKS.iter().map(|p| p.id)));
    add_kept(entries, crate::flashpoint::kept());
    add_times(entries, &crate::flashpoint::times());
}

/// What was played in Flashpoint's own window counts as played here too.
fn add_times(entries: &mut [Entry], times: &std::collections::HashMap<String, (u64, u64)>) {
    for e in entries {
        let time = e.keys.iter().find_map(|k| times.iter().find(|(id, _)| *k == key(id)).map(|(_, t)| *t));
        if let Some((last, seconds)) = time {
            (e.last_played, e.playtime) = (Some(last), Some(seconds));
        }
    }
}

fn add_kept(entries: &mut Vec<Entry>, kept: Vec<crate::flashpoint::Kept>) {
    for k in kept.into_iter().filter(|k| !PICKS.iter().any(|p| p.id == k.id)) {
        let mut e = Entry::new(Source::AppMenu, &k.name);
        e.keys.push(key(&k.id));
        e.cover = Some(crate::flashpoint::cover(&k.id));
        entries.push(e);
    }
}

fn add_with(entries: &mut Vec<Entry>, downloaded: &[(&str, PathBuf)]) {
    for e in entries.iter_mut().filter(|e| e.kind == Kind::Game && e.program.as_deref().is_some_and(is_swf)) {
        let name = crate::library::plain(&e.name);
        if let Some(p) = PICKS.iter().find(|p| crate::library::plain(p.name) == name) {
            e.keys.push(p.key());
            e.cover.get_or_insert_with(|| crate::flashpoint::cover(p.id));
        }
    }
    let own = |p: &Pick| entries.iter().any(|e| e.keys.contains(&p.key()));
    let picks: Vec<Entry> = PICKS.iter().filter(|p| !own(p)).map(|p| entry(p, downloaded.iter().any(|(id, _)| *id == p.id))).collect();
    entries.extend(picks);
}

fn entry(p: &Pick, here: bool) -> Entry {
    let mut e = Entry::new(Source::AppMenu, p.name);
    e.kind = if here { Kind::Game } else { Kind::Owned };
    // Its id too: one someone had from Flashpoint before it was a pick stays that game.
    e.keys.extend([p.key(), key(p.id)]);
    e.cover = Some(crate::flashpoint::cover(p.id));
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sound() {
        for (i, p) in PICKS.iter().enumerate() {
            assert!(p.id.len() == 36 && p.id.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit()), "{}", p.name);
            assert!(!crate::library::not_a_game(p.name), "{} would be dropped from the library", p.name);
            assert!(PICKS[..i].iter().all(|q| q.slug != p.slug && q.id != p.id && crate::library::plain(q.name) != crate::library::plain(p.name)), "{} twice", p.name);
        }
    }

    #[test]
    fn games_from_flashpoint_itself() {
        let kept = |name: &str, id: &str| crate::flashpoint::Kept { id: id.into(), name: name.into() };
        let (bloons, qwop) = ("fe4ad6ce-74ab-4756-8ca3-0d0a755d2c16", PICKS.iter().find(|p| p.name == "QWOP").unwrap().id);
        let mut entries = Vec::new();
        add_with(&mut entries, &[(qwop, "/f/qwop.zip".into())]);
        add_kept(&mut entries, vec![kept("Bloons", bloons), kept("QWOP", qwop)]);
        let games = crate::library::merge(entries, &[]);
        assert_eq!(games.len(), PICKS.len() + 1);
        let g = games.iter().find(|g| g.name == "Bloons").unwrap();
        assert_eq!((g.kind, flashpoint_id(g), is_flash(g), of_game(g)), (Kind::Game, Some(bloons), true, None));
        assert_eq!(flashpoint_id(games.iter().find(|g| g.name == "QWOP").unwrap()), Some(qwop));
        // Played in Flashpoint: an offer too, its file since deleted.
        let mut entries = Vec::new();
        add_with(&mut entries, &[]);
        add_times(&mut entries, &[(qwop.to_string(), (1000, 60))].into());
        let played: Vec<_> = entries.iter().filter(|e| e.last_played.is_some()).map(|e| (e.name.as_str(), e.last_played, e.playtime)).collect();
        assert_eq!(played, [("QWOP", Some(1000), Some(60))]);
    }

    #[test]
    fn a_pick_already_here_is_one_card() {
        let mut here = Entry::new(Source::AppMenu, "Age of War");
        here.program = Some("/g/Flash/age_of_war.swf".into());
        // Another game of a pick's name, not a Flash one.
        let mut other = Entry::new(Source::Folder, "Flight");
        other.program = Some("/g/Flight/Flight.exe".into());
        let flight_id = PICKS.iter().find(|p| p.name == "Flight").unwrap().id;
        let mut entries = vec![here, other];
        add_with(&mut entries, &[(flight_id, "/f/flight.zip".into())]);
        let games = crate::library::merge(entries, &[]);
        assert_eq!(games.len(), PICKS.len() + 1);
        let war: Vec<&Game> = games.iter().filter(|g| g.name == "Age of War").collect();
        assert_eq!((war.len(), war[0].kind), (1, Kind::Game));
        assert!(of_game(war[0]).is_some() && in_flashpoint(war[0]).is_none());
        let flight: Vec<&Game> = games.iter().filter(|g| g.name == "Flight").collect();
        assert_eq!(flight.len(), 2);
        // The downloaded one is a game now; the others stay offers.
        let flash: Vec<&&Game> = flight.iter().filter(|g| in_flashpoint(g).is_some()).collect();
        assert_eq!((flash.len(), flash[0].kind), (1, Kind::Game));
        let mut qwop = games.iter().find(|g| g.name == "QWOP").unwrap().clone();
        assert_eq!(qwop.kind, Kind::Owned);
        is_here(&mut qwop);
        assert_eq!((qwop.kind, qwop.entries[0].kind), (Kind::Game, Kind::Game));
    }
}
