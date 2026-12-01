//! Moving progress between computers: export to a file and import it again.

use crate::store::{self, Character, Progress, Read, NAME_LIMIT};
use std::collections::HashSet;
use std::fs;
use std::io::Read as _;
use std::path::Path;

/// A progress file is a few kilobytes; anything this large is something else.
const LIMIT: u64 = 8 * 1024 * 1024;
/// The copy of the progress as it was before the last import.
pub const BEFORE_IMPORT: &str = "progress.before-import.json";

/// Writes every character, or only the current one. `own` is the program's own folder.
pub fn export(progress: &Progress, only_current: bool, path: &Path, own: &Path) -> Result<usize, String> {
    // Saving over the program's own files would replace all progress with this export.
    let folder = |p: &Path| p.canonicalize().ok().map(|p| p.to_string_lossy().to_lowercase());
    if let (Some(target), Some(own)) = (path.parent().and_then(folder), folder(own))
        && target == own
    {
        return Err("Choose another folder. That one holds Wiki Tracker's own files.".into());
    }
    let mut out = progress.clone();
    if only_current {
        out.characters = vec![progress.character().clone()];
    }
    store::write(path, &out).map_err(|e| format!("The file could not be saved: {e}"))?;
    Ok(out.characters.len())
}

/// Reads an exported file, or a progress.json from any version this program knows.
pub fn read(path: &Path) -> Result<Progress, String> {
    let file = fs::File::open(path).map_err(|e| format!("The file cannot be opened: {e}"))?;
    let mut text = String::new();
    let not_progress = || "This is not a Wiki Tracker progress file.".to_string();
    file.take(LIMIT + 1).read_to_string(&mut text).map_err(|_| not_progress())?;
    if text.len() as u64 > LIMIT {
        return Err(not_progress());
    }
    // Some editors put a byte order mark in front.
    match store::parse(text.trim_start_matches('\u{feff}')) {
        Read::Good(mut progress) | Read::Old(mut progress) => {
            for character in &mut progress.characters {
                character.name = tidy(&character.name);
            }
            Ok(progress)
        }
        Read::Newer(_) => Err("This file comes from a newer Wiki Tracker. Update the program first.".into()),
        Read::Unreadable => Err(not_progress()),
    }
}

fn tidy(name: &str) -> String {
    let name: String = name.trim().chars().take(NAME_LIMIT).collect();
    if name.trim().is_empty() { "Character".into() } else { name.trim().into() }
}

fn find(progress: &Progress, name: &str) -> Option<usize> {
    let lower = name.to_lowercase();
    progress.characters.iter().position(|c| c.name.to_lowercase() == lower)
}

/// The names in the file that this computer already has.
pub fn same_names(current: &Progress, incoming: &Progress) -> Vec<String> {
    incoming
        .characters
        .iter()
        .filter(|c| find(current, &c.name).is_some())
        .map(|c| c.name.clone())
        .collect()
}

/// "Mage" -> "Mage (2)", shortened so it still fits.
fn free_name(progress: &Progress, name: &str) -> String {
    if find(progress, name).is_none() {
        return name.into();
    }
    let mut number = 2;
    loop {
        let end = format!(" ({number})");
        let base: String = name.chars().take(NAME_LIMIT - end.chars().count()).collect();
        let candidate = format!("{}{end}", base.trim_end());
        if find(progress, &candidate).is_none() {
            return candidate;
        }
        number += 1;
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Merged {
    pub added: usize,
    pub replaced: usize,
}

/// Brings the file's characters in and switches to the first of them. Nothing here is
/// deleted: a character with the same name is replaced only when `replace` is set,
/// otherwise the incoming one is added under a numbered name.
pub fn merge(current: &mut Progress, incoming: Progress, replace: bool) -> Merged {
    let mut done = Merged::default();
    let mut used: HashSet<u32> = current.characters.iter().map(|c| c.id).collect();
    // Only characters that were here before can be replaced, never two from one file.
    let mut replaceable: HashSet<u32> = used.clone();
    let mut first = None;
    for character in incoming.characters {
        let existing = find(current, &character.name).filter(|at| replace && replaceable.remove(&current.characters[*at].id));
        let id = match existing {
            Some(at) => {
                let id = current.characters[at].id;
                current.characters[at] = Character { id, ..character };
                done.replaced += 1;
                id
            }
            None => {
                let mut id = 1;
                while used.contains(&id) {
                    id += 1;
                }
                used.insert(id);
                let name = free_name(current, &character.name);
                current.characters.push(Character { id, name, ..character });
                done.added += 1;
                id
            }
        };
        first.get_or_insert(id);
    }
    if let Some(id) = first {
        current.current = id;
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wikitracker-transfer-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn with(names: &[&str]) -> Progress {
        let mut p = Progress::default();
        p.rename(names[0]).unwrap();
        for name in &names[1..] {
            p.add(name).unwrap();
        }
        p
    }

    fn names(p: &Progress) -> Vec<&str> {
        p.characters.iter().map(|c| c.name.as_str()).collect()
    }

    fn tick(p: &mut Progress, index: usize, item: i64) {
        p.characters[index].owned.insert(item);
    }

    #[test]
    fn exports_all_or_one_and_reads_it_back() {
        let (out, own) = (dir("out"), dir("own"));
        let mut mine = with(&["A", "B"]);
        tick(&mut mine, 1, 9);
        assert_eq!(export(&mine, false, &out.join("all.json"), &own).unwrap(), 2);
        assert_eq!(read(&out.join("all.json")).unwrap(), mine);
        assert_eq!(export(&mine, true, &out.join("one.json"), &own).unwrap(), 1);
        let one = read(&out.join("one.json")).unwrap();
        assert_eq!((names(&one), one.current), (vec!["B"], 2));
        assert!(one.character().owned.contains(&9));
        // Overwriting an earlier export works.
        assert!(export(&mine, true, &out.join("all.json"), &own).is_ok());
    }

    #[test]
    fn never_exports_into_its_own_folder() {
        let own = dir("guard");
        fs::write(own.join("progress.json"), "keep me").unwrap();
        for target in [own.join("progress.json"), own.join("other.json"), own.join(".").join("progress.json")] {
            assert!(export(&with(&["A"]), true, &target, &own).unwrap_err().contains("another folder"));
        }
        assert_eq!(fs::read_to_string(own.join("progress.json")).unwrap(), "keep me");
    }

    #[test]
    fn refuses_what_is_not_progress() {
        let dir = dir("refuse");
        let file = dir.join("x.json");
        for content in ["", "hello", "{}", r#"{"format":2,"current":1,"characters":[]}"#] {
            fs::write(&file, content).unwrap();
            assert!(read(&file).unwrap_err().contains("not a Wiki Tracker"), "{content}");
        }
        fs::write(&file, [0xffu8, 0x00]).unwrap();
        assert!(read(&file).is_err());
        fs::write(&file, vec![b' '; LIMIT as usize + 10]).unwrap();
        assert!(read(&file).is_err());
        fs::write(&file, r#"{"format":3}"#).unwrap();
        assert!(read(&file).unwrap_err().contains("newer"));
        assert!(read(&dir.join("missing.json")).unwrap_err().contains("cannot be opened"));
    }

    #[test]
    fn reads_old_files_and_tidies_names() {
        let dir = dir("old");
        let file = dir.join("x.json");
        fs::write(&file, "\u{feff}{\"format\":1,\"owned\":[4]}").unwrap();
        assert_eq!(names(&read(&file).unwrap()), ["Character 1"]);
        let long = "n".repeat(50);
        let text = format!(r#"{{"format":2,"current":1,"characters":[{{"id":1,"name":"  "}},{{"id":2,"name":"{long}"}}]}}"#);
        fs::write(&file, text).unwrap();
        assert_eq!(names(&read(&file).unwrap()), ["Character", &"n".repeat(30)]);
    }

    #[test]
    fn keeping_both_never_changes_what_is_here() {
        let mut here = with(&["Mage", "Mage (2)"]);
        tick(&mut here, 0, 1);
        let before = here.characters.clone();
        let mut file = with(&["mage", "Bow"]);
        tick(&mut file, 0, 2);
        assert_eq!(same_names(&here, &file), ["mage"]);
        assert_eq!(merge(&mut here, file, false), Merged { added: 2, replaced: 0 });
        assert_eq!(here.characters[..2], before[..]);
        assert_eq!(names(&here), ["Mage", "Mage (2)", "mage (3)", "Bow"]);
        assert_eq!(here.character().name, "mage (3)");
        assert!(here.character().owned.contains(&2));
    }

    #[test]
    fn replacing_keeps_the_others_and_their_ids() {
        let mut here = with(&["Mage", "Tank"]);
        tick(&mut here, 0, 1);
        tick(&mut here, 1, 5);
        let mut file = with(&["MAGE", "Bow"]);
        tick(&mut file, 0, 2);
        assert_eq!(merge(&mut here, file, true), Merged { added: 1, replaced: 1 });
        assert_eq!(names(&here), ["MAGE", "Tank", "Bow"]);
        assert_eq!(here.characters.iter().map(|c| c.id).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(here.characters[0].owned.iter().copied().collect::<Vec<_>>(), [2]);
        assert!(here.characters[1].owned.contains(&5));
        assert_eq!(here.current, 1);
    }

    #[test]
    fn two_characters_with_one_name_in_a_file_both_arrive() {
        let mut here = with(&["Mage"]);
        let mut file = with(&["x", "y"]);
        for c in &mut file.characters {
            c.name = "Mage".into();
        }
        assert_eq!(merge(&mut here, file, true), Merged { added: 1, replaced: 1 });
        assert_eq!(names(&here), ["Mage", "Mage (2)"]);
    }

    #[test]
    fn numbered_names_stay_within_the_limit() {
        let long = "é".repeat(30);
        let mut here = with(&[&long]);
        let file = with(&[&long]);
        merge(&mut here, file, false);
        assert_eq!(here.characters[1].name.chars().count(), 30);
        assert!(here.characters[1].name.ends_with(" (2)"));
    }
}
