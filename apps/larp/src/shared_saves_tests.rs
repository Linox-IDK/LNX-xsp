//! All in folders of their own under the temporary one: no test knows where a player's saves are.
use super::*;

struct Player {
    at: PathBuf,
    sides: Sides,
}

impl Player {
    fn new(name: &str) -> Player {
        let at = std::env::temp_dir().join(format!("lnx-shared-saves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        let sides = Sides::new(&at.join("data"), &at.join("data-native"));
        Player { at, sides }
    }

    /// The side saved the game: `text` is its progress. As the engines do: another version of the slot, in a folder of its own.
    fn plays(&self, side: Side, text: &str) {
        let slot = self.sides.at(side).join("saves/player/slot~1");
        let _ = std::fs::remove_dir_all(&slot);
        std::fs::create_dir_all(slot.join(format!("v{}", text.len()))).unwrap();
        std::fs::write(slot.join(format!("v{}", text.len())).join("0"), text).unwrap();
        std::fs::write(slot.join(format!("v{}", text.len())).join("manifest"), "slot").unwrap();
        let storage = self.sides.at(side).join("storage/settings");
        std::fs::create_dir_all(&storage).unwrap();
        std::fs::write(storage.join("settings.xml"), side.name()).unwrap();
    }

    fn has(&self, side: Side) -> Option<String> {
        progress(self.sides.at(side))
    }

    fn both(&self) -> [Option<String>; 2] {
        [Side::Legacy, Side::Native].map(|side| self.has(side))
    }

    fn backups(&self) -> Vec<(String, Option<String>)> {
        let all = self.at.join(BACKUPS);
        let mut names: Vec<String> = std::fs::read_dir(&all).into_iter().flatten().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        names.sort();
        names.into_iter().map(|name| (name.split_once('-').unwrap().0.to_owned(), progress(&all.join(name)))).collect()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.at);
    }
}

fn progress(title: &Path) -> Option<String> {
    let saves = title.join("saves");
    let file = files_in(&saves, false).ok()?.into_iter().find(|file| file.ends_with("0"))?;
    Some(std::fs::read_to_string(saves.join(file)).unwrap())
}

fn some(text: [&str; 2]) -> [Option<String>; 2] {
    text.map(|t| Some(t.to_owned()))
}

#[test]
fn the_first_time_and_whenever_both_were_played_the_player_is_asked() {
    let p = Player::new("asked");
    p.plays(Side::Legacy, "legacy 1");
    p.plays(Side::Native, "native one");
    let Outcome::Ask([l, n]) = p.sides.share(None).unwrap() else { panic!("not asked") };
    assert!(l > 1_700_000_000 && n >= l, "{l} {n}");
    assert_eq!(p.both(), some(["legacy 1", "native one"]), "nothing changes before the answer");
    assert!(p.backups().is_empty() && !p.at.join(STATE).exists());

    assert_eq!(p.sides.share(Some(Side::Native)).unwrap(), Outcome::Taken(Side::Native));
    assert_eq!(p.both(), some(["native one", "native one"]));
    assert_eq!(p.backups(), [("legacy".to_owned(), Some("legacy 1".to_owned())), ("native".to_owned(), Some("native one".to_owned()))]);
    assert_eq!(p.sides.share(None).unwrap(), Outcome::Same);

    p.plays(Side::Legacy, "legacy two");
    p.plays(Side::Native, "native three");
    assert!(matches!(p.sides.share(None).unwrap(), Outcome::Ask(_)));
    assert_eq!(p.sides.share(Some(Side::Legacy)).unwrap(), Outcome::Taken(Side::Legacy));
    assert_eq!(p.both(), some(["legacy two", "legacy two"]));
    assert!(p.backups().contains(&("native".to_owned(), Some("native three".to_owned()))), "what was not chosen is kept");
}

#[test]
fn progress_follows_whichever_side_was_played() {
    let p = Player::new("follows");
    p.plays(Side::Legacy, "a");
    p.plays(Side::Native, "a");
    assert_eq!(p.sides.share(None).unwrap(), Outcome::Same, "alike already: no question");
    for (side, text) in [(Side::Native, "ab"), (Side::Native, "abc"), (Side::Legacy, "abcd"), (Side::Native, "abcde")] {
        p.plays(side, text);
        assert_eq!(p.sides.share(None).unwrap(), Outcome::Taken(side));
        assert_eq!(p.both(), some([text, text]));
        assert_eq!(std::fs::read_to_string(p.sides.at(side.other()).join("storage/settings/settings.xml")).unwrap(), side.name());
        assert!(!p.sides.at(side.other()).join(WORK).exists());
    }
    // (An older copy put back is a change like any other.)
    p.plays(Side::Legacy, "ab");
    assert_eq!(p.sides.share(Some(Side::Native)).unwrap(), Outcome::Taken(Side::Legacy), "an answer to an old question changes nothing");
    assert_eq!(p.both(), some(["ab", "ab"]));
}

#[test]
fn what_an_engine_put_aside_is_no_progress_and_stays_with_it() {
    let p = Player::new("aside");
    p.plays(Side::Legacy, "a");
    p.plays(Side::Native, "a");
    p.sides.share(None).unwrap();
    let old = p.sides.at(Side::Native).join("saves/player/slot~1/v0.old-c76c80968af77ba2");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("0"), "before").unwrap();
    assert_eq!(p.sides.share(None).unwrap(), Outcome::Same);
    p.plays(Side::Native, "ab");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("0"), "a").unwrap();
    assert_eq!(p.sides.share(None).unwrap(), Outcome::Taken(Side::Native));
    assert!(!p.sides.at(Side::Legacy).join("saves/player/slot~1/v0.old-c76c80968af77ba2").exists() && old.exists());
    let kept = p.at.join(BACKUPS);
    let kept = std::fs::read_dir(kept).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("native")).unwrap().path();
    assert!(kept.join("saves/player/slot~1/v0.old-c76c80968af77ba2/0").is_file(), "a backup has everything");
}

/// Ended before each of its changes in turn, and going back ended as well: the saves are always the old ones or the new, whole.
#[test]
fn a_change_ended_anywhere_leaves_whole_saves() {
    for bare in [false, true] {
        let mut ended = 0;
        for most in 0.. {
            let p = Player::new(&format!("ended-{bare}-{most}"));
            p.plays(Side::Native, "new progress");
            if !bare {
                p.plays(Side::Legacy, "old");
            }
            let to = p.sides.at(Side::Legacy);
            std::fs::create_dir_all(to).unwrap();
            let mut left = most;
            let done = swap(p.sides.at(Side::Native), to, &mut || {
                left -= 1;
                if left < 0 { Err(Error::other("ended")) } else { Ok(()) }
            });
            let was_done = to.join(WORK).join("done").exists() || done.is_ok();
            put_right(to).unwrap();
            put_right(to).unwrap();
            let is = p.has(Side::Legacy);
            let settings = std::fs::read_to_string(to.join("storage/settings/settings.xml")).ok();
            if was_done {
                assert_eq!((is.as_deref(), settings.as_deref()), (Some("new progress"), Some("native")), "{most}");
            } else {
                assert_eq!((is.as_deref(), settings.as_deref()), if bare { (None, None) } else { (Some("old"), Some("legacy")) }, "{most}");
                ended += 1;
            }
            assert!(!to.join(WORK).exists());
            assert_eq!(p.has(Side::Native).as_deref(), Some("new progress"));
            if done.is_ok() {
                break;
            }
        }
        assert!(ended >= 5, "{ended}");
    }
}

#[test]
fn going_back_can_be_ended_too() {
    // Both parts are changed and it was not done; of going back only the first half of the first part was.
    let p = Player::new("back");
    p.plays(Side::Legacy, "new");
    let title = p.sides.at(Side::Legacy);
    let old = title.join(WORK).join("old");
    std::fs::create_dir_all(old.join("saves/player")).unwrap();
    std::fs::write(old.join("saves/player/0"), "old").unwrap();
    std::fs::create_dir_all(old.join("storage")).unwrap();
    std::fs::rename(title.join("saves"), title.join("elsewhere")).unwrap();
    put_right(title).unwrap();
    assert_eq!(p.has(Side::Legacy).as_deref(), Some("old"));
    assert!(title.join("storage").is_dir() && !title.join("storage/settings").exists());
}

#[test]
fn saves_that_cannot_be_put_back_keep_the_game_from_starting() {
    let p = Player::new("held");
    p.plays(Side::Native, "native");
    let title = p.sides.at(Side::Legacy);
    std::fs::create_dir_all(title.join(WORK).join("old/saves")).unwrap();
    let file = title.join(WORK).join("old/saves/0");
    std::fs::write(&file, "old").unwrap();
    let held = alone(&file, false).unwrap();
    let Err(Failed::Aside(why)) = start(&p.sides, false, false) else { panic!("it would begin without them") };
    assert!(why.contains(WORK), "{why}");
    drop(held);
    assert!(start(&p.sides, false, false).unwrap().is_none());
    assert_eq!(p.has(Side::Legacy).as_deref(), Some("old"));
}

#[test]
fn whoever_plays_with_one_engine_alone_notices_nothing() {
    let p = Player::new("one");
    p.plays(Side::Legacy, "a");
    assert_eq!(start(&p.sides, false, true).unwrap(), None);
    assert_eq!(p.sides.share(None).unwrap(), Outcome::None);
    assert_eq!(std::fs::read_dir(&p.at).unwrap().count(), 1, "only the data folder");
    // The first start with LNX-native: its copy is made after this, so the two are alike then.
    assert_eq!(start(&p.sides, true, true).unwrap(), None);
    p.plays(Side::Native, "ab");
    assert_eq!(p.sides.share(None).unwrap(), Outcome::Taken(Side::Native));
    // A folder without saves in it gets none by itself, so nothing is said about it.
    let q = Player::new("empty");
    q.plays(Side::Legacy, "a");
    std::fs::create_dir_all(q.sides.at(Side::Native).join("saves")).unwrap();
    assert_eq!(start(&q.sides, true, true).unwrap(), None);
    q.plays(Side::Native, "anew");
    assert!(matches!(q.sides.share(None).unwrap(), Outcome::Ask(_)));
}

#[test]
fn off_is_as_it_was() {
    let p = Player::new("off");
    p.plays(Side::Legacy, "a");
    p.plays(Side::Native, "a");
    p.sides.share(None).unwrap();
    p.plays(Side::Native, "ab");
    assert_eq!(start(&p.sides, true, false).unwrap(), None);
    assert_eq!(p.both(), some(["a", "ab"]));
    assert!(p.backups().is_empty());
}

#[test]
fn nothing_changes_while_a_game_runs() {
    let p = Player::new("runs");
    p.plays(Side::Legacy, "a");
    p.plays(Side::Native, "ab");
    let held = alone(&p.sides.at(Side::Native).join("playing"), true).unwrap();
    assert!(matches!(p.sides.share(Some(Side::Legacy)), Err(Failed::AsBefore(_))));
    drop(held);
    let held = alone(&p.at.join(IN_USE), true).unwrap();
    assert!(matches!(start(&p.sides, false, true), Err(Failed::AsBefore(_))));
    assert_eq!(command(&p.at.join("data"), &p.at.join("data-native"), Some(Side::Legacy)), 1);
    drop(held);
    assert_eq!(p.both(), some(["a", "ab"]));
    assert_eq!(command(&p.at.join("data"), &p.at.join("data-native"), Some(Side::Legacy)), 0);
    assert_eq!(p.both(), some(["a", "a"]));
}

#[test]
fn without_a_backup_nothing_changes() {
    let p = Player::new("backup");
    p.plays(Side::Legacy, "a");
    p.plays(Side::Native, "ab");
    std::fs::write(p.at.join(BACKUPS), "a file where the folder would be").unwrap();
    assert!(matches!(p.sides.share(Some(Side::Legacy)), Err(Failed::AsBefore(_))));
    assert_eq!(p.both(), some(["a", "ab"]));
}

#[test]
fn old_backups_go_but_never_those_of_a_choice() {
    let p = Player::new("old");
    let all = p.at.join(BACKUPS);
    for n in 0..30 {
        std::fs::create_dir_all(all.join(format!("legacy{BEFORE}20261231-1200{n:02}"))).unwrap();
    }
    std::fs::write(all.join(format!("legacy{BEFORE}20261231-120003")).join(CHOSEN), "").unwrap();
    std::fs::create_dir_all(all.join("20261231-120000")).unwrap();
    p.sides.forget_old(&all);
    assert_eq!(std::fs::read_dir(&all).unwrap().count(), KEPT + 2);
    assert!(all.join(format!("legacy{BEFORE}20261231-120003")).exists() && all.join("20261231-120000").exists());
    assert!(!all.join(format!("legacy{BEFORE}20261231-120009")).exists() && all.join(format!("legacy{BEFORE}20261231-120029")).exists());
    assert_eq!((stamp_of(&format!("x{BEFORE}20261231-120000")), stamp_of("before-restore-20261231-120000")), (None, None));
}
