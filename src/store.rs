//! The player's progress, kept apart from the program and the data pack so that
//! replacing either one never touches it. One entry per game character.

use crate::model::ALL_CLASSES;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const FILE: &str = "progress.json";
/// The copy kept of a file from before there were characters.
const OLD_COPY: &str = "progress.format1.json";
const FORMAT: u32 = 2;
pub const NAME_LIMIT: usize = 30;
const FIRST_NAME: &str = "Character 1";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Character {
    pub id: u32,
    pub name: String,
    /// Item IDs this character has.
    pub owned: BTreeSet<i64>,
    /// This character's own priority; None means the default order.
    pub order: Option<Vec<i64>>,
    /// A single effect to sort by; empty means the guide's effects.
    pub effect: String,
    pub class: String,
    pub hide_done: bool,
}

impl Default for Character {
    fn default() -> Self {
        Character {
            id: 1,
            name: FIRST_NAME.into(),
            owned: BTreeSet::new(),
            order: None,
            effect: String::new(),
            class: ALL_CLASSES.into(),
            hide_done: false,
        }
    }
}

/// There is always at least one character, and `current` is one of them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Progress {
    pub format: u32,
    pub current: u32,
    pub characters: Vec<Character>,
}

impl Default for Progress {
    fn default() -> Self {
        Progress { format: FORMAT, current: 1, characters: vec![Character::default()] }
    }
}

impl Progress {
    pub fn index(&self) -> usize {
        self.characters.iter().position(|c| c.id == self.current).unwrap_or(0)
    }

    pub fn character(&self) -> &Character {
        &self.characters[self.index()]
    }

    pub fn character_mut(&mut self) -> &mut Character {
        let at = self.index();
        &mut self.characters[at]
    }

    /// A usable name for the character `id` (None for a new one), or why not.
    fn name(&self, text: &str, id: Option<u32>) -> Result<String, String> {
        let name = text.trim();
        if name.is_empty() {
            return Err("Type the character's name.".into());
        }
        if name.chars().count() > NAME_LIMIT {
            return Err(format!("Use {NAME_LIMIT} characters or fewer."));
        }
        let lower = name.to_lowercase();
        if self.characters.iter().any(|c| Some(c.id) != id && c.name.to_lowercase() == lower) {
            return Err("You already have a character with that name.".into());
        }
        Ok(name.to_string())
    }

    /// Adds a character with nothing ticked and switches to it.
    pub fn add(&mut self, name: &str) -> Result<(), String> {
        let name = self.name(name, None)?;
        let highest = self.characters.iter().map(|c| c.id).max().unwrap_or(0);
        let id = highest.checked_add(1).ok_or("No more characters can be added.")?;
        self.characters.push(Character { id, name, ..Character::default() });
        self.current = id;
        Ok(())
    }

    pub fn rename(&mut self, name: &str) -> Result<(), String> {
        let name = self.name(name, Some(self.character().id))?;
        self.character_mut().name = name;
        Ok(())
    }

    /// Removes the current character and switches to its neighbour.
    pub fn delete(&mut self) -> Result<(), String> {
        if self.characters.len() < 2 {
            return Err("Keep at least one character.".into());
        }
        let at = self.index();
        self.characters.remove(at);
        self.current = self.characters[at.min(self.characters.len() - 1)].id;
        Ok(())
    }

    pub fn switch(&mut self, index: usize) -> bool {
        let Some(id) = self.characters.get(index).map(|c| c.id) else { return false };
        let changed = id != self.current;
        self.current = id;
        changed
    }
}

/// %APPDATA%\wikitracker, or WIKITRACKER_DATA_DIR for testing.
pub fn folder() -> PathBuf {
    if let Some(dir) = std::env::var_os("WIKITRACKER_DATA_DIR") {
        return dir.into();
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    base.unwrap_or_else(|| PathBuf::from(".")).join("wikitracker")
}

pub(crate) enum Read {
    Good(Progress),
    /// Written before there were characters.
    Old(Progress),
    Newer(u64),
    Unreadable,
}

pub(crate) fn parse(text: &str) -> Read {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else { return Read::Unreadable };
    match value.get("format").and_then(|f| f.as_u64()) {
        Some(1) => match serde_json::from_value::<Character>(value) {
            // The old file had the fields of one character and no name or ID.
            Ok(only) => {
                Read::Old(Progress { characters: vec![Character { id: 1, name: FIRST_NAME.into(), ..only }], ..Progress::default() })
            }
            Err(_) => Read::Unreadable,
        },
        Some(2) => {
            let Ok(mut progress) = serde_json::from_value::<Progress>(value) else { return Read::Unreadable };
            let mut ids = HashSet::new();
            if progress.characters.is_empty() || !progress.characters.iter().all(|c| ids.insert(c.id)) {
                return Read::Unreadable;
            }
            if !ids.contains(&progress.current) {
                progress.current = progress.characters[0].id;
            }
            Read::Good(progress)
        }
        Some(newer) if newer > u64::from(FORMAT) => Read::Newer(newer),
        _ => Read::Unreadable,
    }
}

/// The progress and, when there is something the player should know, a message.
/// A file that cannot be used is never overwritten.
pub fn load(dir: &Path) -> Result<(Progress, Option<String>), String> {
    let path = dir.join(FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Progress::default(), None)),
        // Starting empty here would overwrite the real progress on the next tick.
        Err(e) if e.kind() != io::ErrorKind::InvalidData => {
            return Err(format!("Cannot read your progress in {}: {e}", path.display()));
        }
        Err(_) => String::new(),
    };
    match parse(&text) {
        Read::Good(progress) => Ok((progress, None)),
        Read::Old(progress) => {
            let copy = dir.join(OLD_COPY);
            if !copy.exists() {
                fs::copy(&path, &copy).map_err(|e| format!("Cannot keep a copy of {}: {e}", path.display()))?;
            }
            Ok((progress, None))
        }
        Read::Newer(format) => Err(format!(
            "Your progress was saved by a newer Wiki Tracker (layout {format}). Use that version of the program."
        )),
        Read::Unreadable => {
            let aside = free_name(dir);
            fs::rename(&path, &aside).map_err(|e| format!("Cannot set aside {}: {e}", path.display()))?;
            let note = format!("Your progress file could not be read. It was kept as {}.", aside.display());
            Ok((Progress::default(), Some(note)))
        }
    }
}

fn free_name(dir: &Path) -> PathBuf {
    let mut number = 1;
    loop {
        let path = dir.join(format!("progress.unreadable-{number}.json"));
        if !path.exists() {
            return path;
        }
        number += 1;
    }
}

pub fn save(dir: &Path, progress: &Progress) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    write(&dir.join(FILE), progress)
}

pub fn write(path: &Path, progress: &Progress) -> io::Result<()> {
    replace(path, &serde_json::to_vec_pretty(progress)?)
}

/// Written to a second file first, so a power cut cannot leave half a file.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".new");
    let temp = PathBuf::from(temp);
    let mut file = fs::File::create(&temp)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let done = written.and_then(|()| fs::rename(&temp, path));
    if done.is_err() {
        let _ = fs::remove_file(&temp);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wikitracker-store-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn names(progress: &Progress) -> Vec<&str> {
        progress.characters.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn saves_and_loads() {
        let dir = dir("round");
        assert_eq!(load(&dir).unwrap(), (Progress::default(), None));
        let mut mine = Progress::default();
        mine.add("Mage Two").unwrap();
        mine.character_mut().owned.insert(7);
        mine.character_mut().order = Some(vec![3, 1]);
        save(&dir, &mine).unwrap();
        save(&dir, &mine).unwrap();
        assert_eq!(load(&dir).unwrap().0, mine);
        assert!(!dir.join("progress.json.new").exists());
    }

    #[test]
    fn characters_keep_separate_progress() {
        let mut p = Progress::default();
        p.character_mut().owned.insert(1);
        p.add("  Second  ").unwrap();
        assert_eq!((p.current, p.character().name.as_str()), (2, "Second"));
        assert!(p.character().owned.is_empty());
        assert!(p.switch(0) && !p.switch(0) && !p.switch(9));
        assert!(p.character().owned.contains(&1));
    }

    #[test]
    fn names_are_checked() {
        let mut p = Progress::default();
        assert!(p.add("   ").unwrap_err().contains("name"));
        assert!(p.add(&"x".repeat(31)).unwrap_err().contains("30"));
        assert!(p.add(&"é".repeat(30)).is_ok());
        assert!(p.add("character 1").unwrap_err().contains("already"));
        // Renaming to the same name in other letters is allowed.
        p.switch(0);
        p.rename("CHARACTER 1").unwrap();
        assert!(p.rename(&"É".repeat(30)).unwrap_err().contains("already"));
        assert_eq!(p.characters.len(), 2);
    }

    #[test]
    fn deleting_keeps_one_and_picks_a_neighbour() {
        let mut p = Progress::default();
        assert!(p.delete().is_err());
        p.add("B").unwrap();
        p.add("C").unwrap();
        p.switch(1);
        p.delete().unwrap();
        assert_eq!((names(&p), p.character().name.as_str()), (vec!["Character 1", "C"], "C"));
        p.delete().unwrap();
        assert_eq!(p.character().name, "Character 1");
        // A new character never takes an ID that is still in use.
        p.add("D").unwrap();
        assert_eq!(p.current, 2);
    }

    #[test]
    fn old_progress_becomes_the_first_character() {
        let dir = dir("old");
        fs::create_dir_all(&dir).unwrap();
        let old = r#"{"format":1,"owned":[461,5],"order":[77,4],"effect":"Exp","class":"Mage","hide_done":true}"#;
        fs::write(dir.join(FILE), old).unwrap();
        let (progress, note) = load(&dir).unwrap();
        assert_eq!(note, None);
        let c = progress.character();
        assert_eq!((c.id, c.name.as_str()), (1, "Character 1"));
        assert_eq!((c.owned.iter().copied().collect::<Vec<_>>(), c.order.clone()), (vec![5, 461], Some(vec![77, 4])));
        assert_eq!((c.effect.as_str(), c.class.as_str(), c.hide_done), ("Exp", "Mage", true));
        assert_eq!(fs::read_to_string(dir.join(OLD_COPY)).unwrap(), old);
        // Loading again before anything is saved must not replace the first copy.
        fs::write(dir.join(FILE), r#"{"format":1,"owned":[]}"#).unwrap();
        load(&dir).unwrap();
        assert_eq!(fs::read_to_string(dir.join(OLD_COPY)).unwrap(), old);
    }

    #[test]
    fn a_newer_file_is_left_alone() {
        let dir = dir("newer");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE), r#"{"format":9}"#).unwrap();
        assert!(load(&dir).unwrap_err().contains("newer"));
        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), r#"{"format":9}"#);
    }

    #[test]
    fn an_unknown_current_character_falls_back_to_the_first() {
        let dir = dir("current");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE), r#"{"format":2,"current":8,"characters":[{"id":3,"name":"A"}]}"#).unwrap();
        assert_eq!(load(&dir).unwrap().0.current, 3);
    }

    #[test]
    fn keeps_a_file_it_cannot_read() {
        let dir = dir("broken");
        fs::create_dir_all(&dir).unwrap();
        let broken = [
            b"{ half".to_vec(),
            vec![0xff, 0xfe, 0x00],
            b"{}".to_vec(),
            br#"{"format":2,"current":1,"characters":[]}"#.to_vec(),
            br#"{"format":2,"current":1,"characters":[{"id":1},{"id":1}]}"#.to_vec(),
        ];
        for (round, content) in broken.iter().enumerate() {
            fs::write(dir.join(FILE), content).unwrap();
            let (progress, note) = load(&dir).unwrap();
            assert_eq!(progress, Progress::default());
            assert!(note.unwrap().contains("kept as"));
            let kept = dir.join(format!("progress.unreadable-{}.json", round + 1));
            assert_eq!(&fs::read(kept).unwrap(), content);
        }
    }
}
