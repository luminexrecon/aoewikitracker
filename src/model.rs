//! The collection data and every rule about progress and priority. No UI and no files here,
//! so a phone version can use it unchanged.

use serde::Deserialize;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashSet};

pub const ALL_CLASSES: &str = "All Classes";

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Data {
    /// Every effect name, in the wiki's order.
    pub effects: Vec<String>,
    /// The effects the guide is about; used when no single effect is chosen.
    pub default_effects: Vec<String>,
    /// Set IDs picked by the New Player Guide.
    pub guide: Vec<i64>,
    pub sets: Vec<Set>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Set {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub tag: Option<String>,
    pub effects: Vec<Bonus>,
    pub items: Vec<Item>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Bonus {
    pub class: String,
    pub effect: String,
    pub value: Option<f64>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Item {
    pub id: i64,
    pub part: String,
    pub note: String,
    pub method: String,
    pub im_box: String,
    pub cost: String,
    pub gc_cost: String,
    pub icon: String,
}

/// Where one item comes from, after the spreadsheet's merged cells are filled in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Source {
    pub method: String,
    pub im_box: String,
    pub cost: String,
    pub gc_cost: String,
}

/// "?" is how the list writes something nobody has recorded yet.
pub fn known(text: &str) -> bool {
    !text.is_empty() && text != "?"
}

/// A blank cell continues the value above it, column by column.
pub fn sources(items: &[Item]) -> Vec<Source> {
    let mut last = Source::default();
    items
        .iter()
        .map(|item| {
            for (kept, new) in [
                (&mut last.method, &item.method),
                (&mut last.im_box, &item.im_box),
                (&mut last.cost, &item.cost),
                (&mut last.gc_cost, &item.gc_cost),
            ] {
                if !new.trim().is_empty() {
                    *kept = new.trim().to_string();
                }
            }
            last.clone()
        })
        .collect()
}

pub fn has_source(set: &Set) -> bool {
    sources(&set.items)
        .iter()
        .any(|s| known(&s.method) || known(&s.im_box) || known(&s.cost) || known(&s.gc_cost))
}

/// (owned, total)
pub fn progress(set: &Set, owned: &BTreeSet<i64>) -> (usize, usize) {
    let have = set.items.iter().filter(|i| owned.contains(&i.id)).count();
    (have, set.items.len())
}

pub fn completed(set: &Set, owned: &BTreeSet<i64>) -> bool {
    let (have, total) = progress(set, owned);
    total > 0 && have == total
}

/// A bonus counts for a class when it is for everyone or for that class.
/// With "All Classes" chosen only the bonuses for everyone count.
pub fn applies(bonus: &Bonus, class: &str) -> bool {
    bonus.class == ALL_CLASSES || bonus.class == class
}

/// What the set gives of these effects, for this class.
pub fn score(set: &Set, effects: &[String], class: &str) -> f64 {
    set.effects
        .iter()
        .filter(|b| applies(b, class) && effects.contains(&b.effect))
        .filter_map(|b| b.value)
        .sum()
}

pub fn gives(set: &Set, effect: &str, class: &str) -> bool {
    set.effects.iter().any(|b| b.effect == effect && applies(b, class))
}

/// The default priority: guide sets, then other sets with a known source, then unknown
/// source; finished sets last. Inside a group: closest to done, then the bigger bonus.
pub fn default_order(data: &Data, owned: &BTreeSet<i64>, effects: &[String], class: &str) -> Vec<i64> {
    let guide: HashSet<i64> = data.guide.iter().copied().collect();
    let mut ranked: Vec<(u8, f64, f64, &str, i64)> = data
        .sets
        .iter()
        .map(|set| {
            let (have, total) = progress(set, owned);
            let group = if completed(set, owned) {
                3
            } else if guide.contains(&set.id) {
                0
            } else if has_source(set) {
                1
            } else {
                2
            };
            let ratio = if total == 0 { 0.0 } else { have as f64 / total as f64 };
            (group, ratio, score(set, effects, class), set.name.as_str(), set.id)
        })
        .collect();
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal))
            .then(b.2.partial_cmp(&a.2).unwrap_or(Ordering::Equal))
            .then(a.3.cmp(b.3))
            .then(a.4.cmp(&b.4))
    });
    ranked.into_iter().map(|r| r.4).collect()
}

/// The player's own order wins. Sets a newer data pack added go after it, in default
/// order; sets the pack no longer has are left out.
pub fn merge_order(custom: Option<&[i64]>, default: &[i64]) -> Vec<i64> {
    let Some(custom) = custom else {
        return default.to_vec();
    };
    let existing: HashSet<i64> = default.iter().copied().collect();
    let mut seen = HashSet::new();
    let mut order: Vec<i64> = custom
        .iter()
        .copied()
        .filter(|id| existing.contains(id) && seen.insert(*id))
        .collect();
    order.extend(default.iter().copied().filter(|id| !seen.contains(id)));
    order
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    Top,
    Up,
    Down,
}

/// Moves a set relative to what is on screen. Returns false when it cannot move.
pub fn move_set(order: &mut Vec<i64>, visible: &[i64], id: i64, how: Move) -> bool {
    let Some(at) = visible.iter().position(|v| *v == id) else {
        return false;
    };
    let target = match how {
        Move::Top if at > 0 => visible[0],
        Move::Up if at > 0 => visible[at - 1],
        Move::Down if at + 1 < visible.len() => visible[at + 1],
        _ => return false,
    };
    let Some(from) = order.iter().position(|v| *v == id) else {
        return false;
    };
    order.remove(from);
    let Some(mut to) = order.iter().position(|v| *v == target) else {
        order.insert(from, id);
        return false;
    };
    if how == Move::Down {
        to += 1;
    }
    order.insert(to, id);
    true
}

/// What the finished sets give, one total per effect.
pub fn totals(data: &Data, owned: &BTreeSet<i64>, effects: &[String], class: &str) -> Vec<(String, f64)> {
    effects
        .iter()
        .map(|effect| {
            let one = std::slice::from_ref(effect);
            let sum = data
                .sets
                .iter()
                .filter(|s| completed(s, owned))
                .map(|s| score(s, one, class))
                .sum();
            (effect.clone(), sum)
        })
        .collect()
}

/// 12.0 -> "12", 2.5 -> "2.5"
pub fn number(value: f64) -> String {
    // Adding zero turns "-0", the sum of nothing, into "0".
    let text = format!("{:.2}", value + 0.0);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, method: &str, cost: &str) -> Item {
        Item { id, method: method.into(), cost: cost.into(), ..Item::default() }
    }

    fn set(id: i64, name: &str, bonus: f64, items: Vec<Item>) -> Set {
        let effects = vec![Bonus { class: ALL_CLASSES.into(), effect: "Exp".into(), value: Some(bonus) }];
        Set { id, name: name.into(), tag: None, effects, items }
    }

    fn data() -> Data {
        Data {
            effects: vec!["Exp".into()],
            default_effects: vec!["Exp".into()],
            guide: vec![3],
            sets: vec![
                set(1, "Small", 1.0, vec![item(10, "NPC", "x1"), item(11, "", "")]),
                set(2, "Big", 5.0, vec![item(20, "Box", "")]),
                set(3, "Guide", 0.5, vec![item(30, "?", "")]),
                set(4, "Unknown", 9.0, vec![item(40, "?", "?"), item(41, "", "")]),
                set(5, "Half", 1.0, vec![item(50, "NPC", ""), item(51, "", "")]),
            ],
        }
    }

    fn exp() -> Vec<String> {
        vec!["Exp".into()]
    }

    #[test]
    fn blank_cells_continue_the_value_above() {
        let list = [item(1, "NPC", "x5"), item(2, "", ""), item(3, "Box", ""), item(4, "", "x9")];
        let filled = sources(&list);
        assert_eq!((filled[1].method.as_str(), filled[1].cost.as_str()), ("NPC", "x5"));
        assert_eq!((filled[2].method.as_str(), filled[2].cost.as_str()), ("Box", "x5"));
        assert_eq!((filled[3].method.as_str(), filled[3].cost.as_str()), ("Box", "x9"));
    }

    #[test]
    fn question_marks_are_not_a_source() {
        assert!(!has_source(&data().sets[3]));
        assert!(has_source(&data().sets[0]));
    }

    #[test]
    fn default_order_groups_then_progress_then_bonus() {
        let data = data();
        let nothing = BTreeSet::new();
        // Guide first, then known sources by bonus (names break the tie), unknown last.
        assert_eq!(default_order(&data, &nothing, &exp(), ALL_CLASSES), [3, 2, 5, 1, 4]);
        // Half of "Half" is owned: it passes the bigger bonus. "Big" is finished: last.
        let owned = BTreeSet::from([50, 20]);
        assert_eq!(default_order(&data, &owned, &exp(), ALL_CLASSES), [3, 5, 1, 4, 2]);
    }

    #[test]
    fn class_bonuses_count_only_for_that_class() {
        let mut one = set(1, "S", 2.0, vec![item(1, "", "")]);
        one.effects.push(Bonus { class: "Mage".into(), effect: "Exp".into(), value: Some(3.0) });
        assert_eq!(score(&one, &exp(), ALL_CLASSES), 2.0);
        assert_eq!(score(&one, &exp(), "Mage"), 5.0);
        assert_eq!(score(&one, &exp(), "Melee"), 2.0);
    }

    #[test]
    fn own_order_survives_a_new_data_pack() {
        // 9 was removed from the pack, 4 and 5 are new, 2 is listed twice.
        assert_eq!(merge_order(Some(&[3, 9, 2, 2, 1]), &[1, 2, 4, 3, 5]), [3, 2, 1, 4, 5]);
        assert_eq!(merge_order(None, &[1, 2]), [1, 2]);
    }

    #[test]
    fn moving_follows_what_is_on_screen() {
        // 2 is hidden by a filter; moving 3 up must pass 1, the row shown above it.
        let mut order = vec![1, 2, 3, 4];
        let visible = [1, 3, 4];
        assert!(move_set(&mut order, &visible, 3, Move::Up));
        assert_eq!(order, [3, 1, 2, 4]);
        assert!(move_set(&mut order, &[3, 1, 4], 3, Move::Down));
        assert_eq!(order, [1, 3, 2, 4]);
        assert!(move_set(&mut order, &[1, 3, 4], 4, Move::Top));
        assert_eq!(order, [4, 1, 3, 2]);
        assert!(!move_set(&mut order, &[4, 1], 4, Move::Up));
        assert!(!move_set(&mut order, &[4, 1], 1, Move::Down));
        assert!(!move_set(&mut order, &[4, 1], 7, Move::Top));
        assert_eq!(order, [4, 1, 3, 2]);
    }

    #[test]
    fn totals_count_finished_sets_only() {
        let owned = BTreeSet::from([10, 11, 20, 50]);
        assert_eq!(totals(&data(), &owned, &exp(), ALL_CLASSES), [("Exp".to_string(), 6.0)]);
    }

    #[test]
    fn numbers_drop_trailing_zeroes() {
        assert_eq!(number(12.0), "12");
        assert_eq!(number(2.5), "2.5");
        assert_eq!(number(0.0), "0");
        let nothing: [f64; 0] = [];
        assert_eq!(number(nothing.iter().sum()), "0");
        assert_eq!(number(0.1 + 0.2), "0.3");
    }
}
