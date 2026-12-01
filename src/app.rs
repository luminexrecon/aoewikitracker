//! Connects the window to the data and the saved progress.

use crate::model::{self, Move};
use crate::pack::{self, Pack};
use crate::store::{self, Character, Progress};
use crate::transfer;
use crate::{AppWindow, ItemRow, SetRow};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

// The same numbers as in ui/app.slint.
const DIALOG_ADD: i32 = 1;
const DIALOG_RENAME: i32 = 2;
const DIALOG_DELETE: i32 = 3;
const DIALOG_EXPORT: i32 = 4;
const DIALOG_IMPORT: i32 = 5;
const DIALOG_PACK: i32 = 6;
const DEFAULT_EFFECT_LABEL: &str = "Guide: Magic Damage & EXP";
pub const CLASS_CHOICES: [(&str, &str); 4] =
    [("All Classes", "For everyone"), ("Melee", "Melee"), ("Range", "Range"), ("Mage", "Mage")];

/// Which file the player is asked for.
pub enum Pick {
    /// With the suggested file name.
    SaveProgress(String),
    OpenProgress,
    OpenPack,
}

/// What to do with the chosen file; None when the player cancelled.
pub type Chosen = Box<dyn FnOnce(Option<PathBuf>)>;
/// Shows the system's file window. It must call `Chosen` once.
pub type Picker = Rc<dyn Fn(Pick, Chosen)>;

/// A file that was read and checked, waiting for the player to agree.
enum Pending {
    Progress(Progress),
    Pack(Vec<u8>, Box<Pack>),
}

pub struct App {
    pack: Pack,
    pack_path: PathBuf,
    pending: Option<Pending>,
    /// A file window is open.
    picking: bool,
    progress: Progress,
    folder: PathBuf,
    /// Every set ID in priority order. Ticking items does not reshuffle it.
    order: Vec<i64>,
    /// The IDs on screen, top to bottom.
    visible: Vec<i64>,
    selected: i64,
    search: String,
    images: HashMap<String, Image>,
    rows: Rc<VecModel<SetRow>>,
}

impl App {
    pub fn new(pack: Pack, pack_path: PathBuf, progress: Progress, folder: PathBuf) -> Self {
        let mut app = App {
            pack,
            pack_path,
            pending: None,
            picking: false,
            progress,
            folder,
            order: Vec::new(),
            visible: Vec::new(),
            selected: -1,
            search: String::new(),
            images: HashMap::new(),
            rows: Rc::new(VecModel::default()),
        };
        app.tidy_choices();
        app.sort();
        app
    }

    /// A saved effect or class that the pack no longer knows falls back to the default.
    fn tidy_choices(&mut self) {
        for character in &mut self.progress.characters {
            if !self.pack.data.effects.contains(&character.effect) {
                character.effect.clear();
            }
            if !CLASS_CHOICES.iter().any(|c| c.0 == character.class) {
                character.class = model::ALL_CLASSES.into();
            }
        }
    }

    /// The lists that come from the data pack.
    fn show_pack(&self, ui: &AppWindow) {
        let effects: Vec<SharedString> = std::iter::once(DEFAULT_EFFECT_LABEL.into())
            .chain(self.pack.data.effects.iter().map(|e| e.as_str().into()))
            .collect();
        ui.set_effect_choices(ModelRc::new(VecModel::from(effects)));
        ui.set_pack_version(self.pack.version.as_str().into());
    }

    /// The character on screen.
    fn me(&self) -> &Character {
        self.progress.character()
    }

    fn effects(&self) -> Vec<String> {
        if self.me().effect.is_empty() {
            self.pack.data.default_effects.clone()
        } else {
            vec![self.me().effect.clone()]
        }
    }

    fn sort(&mut self) {
        let me = self.me();
        let default = model::default_order(&self.pack.data, &me.owned, &self.effects(), &me.class);
        self.order = model::merge_order(me.order.as_deref(), &default);
    }

    fn filter(&mut self) {
        let words: Vec<String> = self.search.to_lowercase().split_whitespace().map(String::from).collect();
        let sets: HashMap<i64, &model::Set> = self.pack.data.sets.iter().map(|s| (s.id, s)).collect();
        let me = self.progress.character();
        self.visible = self
            .order
            .iter()
            .copied()
            .filter(|id| {
                let set = sets[id];
                if me.hide_done && model::completed(set, &me.owned) {
                    return false;
                }
                if !me.effect.is_empty() && !model::gives(set, &me.effect, &me.class) {
                    return false;
                }
                if words.is_empty() {
                    return true;
                }
                // Set name, item names and where they come from.
                let mut text = set.name.clone();
                for item in &set.items {
                    for part in [&item.part, &item.method, &item.cost, &item.gc_cost] {
                        text.push(' ');
                        text.push_str(part);
                    }
                }
                let text = text.to_lowercase();
                words.iter().all(|w| text.contains(w.as_str()))
            })
            .collect();
        if !self.visible.contains(&self.selected) {
            self.selected = self.visible.first().copied().unwrap_or(-1);
        }
    }

    fn row(&self, set: &model::Set, rank: usize) -> SetRow {
        let me = self.me();
        let (have, total) = model::progress(set, &me.owned);
        let bonus: Vec<String> = self
            .effects()
            .iter()
            .filter_map(|effect| {
                let value = model::score(set, std::slice::from_ref(effect), &me.class);
                (value != 0.0).then(|| format!("{effect} +{}", model::number(value)))
            })
            .collect();
        SetRow {
            id: set.id as i32,
            rank: rank as i32,
            name: set.name.as_str().into(),
            tag: set.tag.as_deref().unwrap_or("").into(),
            have: have as i32,
            total: total as i32,
            ratio: if total == 0 { 0.0 } else { have as f32 / total as f32 },
            bonus: bonus.join("   ").into(),
            guide: self.pack.data.guide.contains(&set.id),
            done: model::completed(set, &me.owned),
        }
    }

    fn set(&self, id: i64) -> Option<&model::Set> {
        self.pack.data.sets.iter().find(|s| s.id == id)
    }

    /// The place a set has in the whole priority list, from 1.
    fn rank(&self, id: i64) -> usize {
        self.order.iter().position(|v| *v == id).map_or(0, |i| i + 1)
    }

    fn show_list(&mut self, ui: &AppWindow) {
        self.filter();
        let ranks: HashMap<i64, usize> = self.order.iter().enumerate().map(|(i, id)| (*id, i + 1)).collect();
        let rows: Vec<SetRow> = self
            .visible
            .iter()
            .filter_map(|id| self.set(*id).map(|s| self.row(s, ranks[id])))
            .collect();
        self.rows.set_vec(rows);
        ui.set_own_order(self.me().order.is_some());
        self.show_detail(ui);
        self.show_totals(ui);
    }

    /// Redraws one row where it stands.
    fn show_row(&self, id: i64) {
        let Some(at) = self.visible.iter().position(|v| *v == id) else { return };
        if let Some(set) = self.set(id) {
            self.rows.set_row_data(at, self.row(set, self.rank(id)));
        }
    }

    fn image(&mut self, name: &str) -> Option<Image> {
        if let Some(image) = self.images.get(name) {
            return Some(image.clone());
        }
        let picture = image::load_from_memory(self.pack.icons.get(name)?).ok()?.into_rgba8();
        let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(picture.as_raw(), picture.width(), picture.height());
        let image = Image::from_rgba8(buffer);
        self.images.insert(name.to_string(), image.clone());
        Some(image)
    }

    fn show_detail(&mut self, ui: &AppWindow) {
        let Some(set) = self.set(self.selected).cloned() else {
            ui.set_selected(-1);
            ui.set_items(ModelRc::default());
            return;
        };
        ui.set_current(self.row(&set, self.rank(set.id)));
        ui.set_selected(set.id as i32);
        let effects: Vec<SharedString> = set
            .effects
            .iter()
            .map(|b| {
                let value = b.value.map_or(String::new(), |v| format!(" +{}", model::number(v)));
                format!("[{}] {}{value}", b.class, b.effect).into()
            })
            .collect();
        ui.set_effects(ModelRc::new(VecModel::from(effects)));
        let at = self.visible.iter().position(|v| *v == set.id);
        ui.set_can_up(at.is_some_and(|i| i > 0));
        ui.set_can_down(at.is_some_and(|i| i + 1 < self.visible.len()));

        let sources = model::sources(&set.items);
        let items: Vec<ItemRow> = set
            .items
            .iter()
            .zip(sources)
            .map(|(item, from)| {
                let join = |parts: &[String]| parts.join("\n");
                let mut source = Vec::new();
                for text in [&from.method, &from.im_box] {
                    if model::known(text) {
                        source.push(text.clone());
                    }
                }
                let mut cost = Vec::new();
                if model::known(&from.cost) {
                    cost.push(from.cost.clone());
                }
                if model::known(&from.gc_cost) {
                    cost.push(format!("GC: {}", from.gc_cost));
                }
                let icon = self.image(&item.icon);
                ItemRow {
                    id: item.id as i32,
                    part: if item.part.is_empty() { "(no name recorded)".into() } else { item.part.as_str().into() },
                    source: if source.is_empty() { "Source not recorded".into() } else { join(&source).into() },
                    cost: join(&cost).into(),
                    note: item.note.as_str().into(),
                    owned: self.progress.character().owned.contains(&item.id),
                    has_icon: icon.is_some(),
                    icon: icon.unwrap_or_default(),
                }
            })
            .collect();
        ui.set_items(ModelRc::new(VecModel::from(items)));
    }

    fn show_totals(&self, ui: &AppWindow) {
        let data = &self.pack.data;
        let me = self.me();
        let done = data.sets.iter().filter(|s| model::completed(s, &me.owned)).count();
        let all: usize = data.sets.iter().map(|s| s.items.len()).sum();
        let have: usize = data.sets.iter().map(|s| model::progress(s, &me.owned).0).sum();
        let bonus: Vec<String> = model::totals(data, &me.owned, &self.effects(), &me.class)
            .into_iter()
            .map(|(effect, value)| format!("{effect} +{}", model::number(value)))
            .collect();
        ui.set_summary(
            format!(
                "{}:  {done} of {} sets completed  ·  {have} of {all} items  ·  Bonus so far: {}",
                me.name,
                data.sets.len(),
                bonus.join(",  ")
            )
            .into(),
        );
        ui.set_shown(format!("{} shown", self.visible.len()).into());
    }

    /// Puts the current character's name and choices in the controls, then redraws.
    fn show_character(&mut self, ui: &AppWindow) {
        let names: Vec<SharedString> = self.progress.characters.iter().map(|c| c.name.as_str().into()).collect();
        let me = self.me();
        let effect = self.pack.data.effects.iter().position(|e| *e == me.effect).map_or(0, |i| i + 1);
        let class = CLASS_CHOICES.iter().position(|c| c.0 == me.class).unwrap_or(0);
        ui.set_character_name(me.name.as_str().into());
        ui.set_can_delete(self.progress.characters.len() > 1);
        ui.set_hide_done(me.hide_done);
        ui.set_effect_index(effect as i32);
        ui.set_class_index(class as i32);
        // The list first: the choice box checks the index against it.
        ui.set_characters(ModelRc::new(VecModel::from(names)));
        ui.set_character_index(self.progress.index() as i32);
        self.selected = -1;
        self.sort();
        self.show_list(ui);
        ui.invoke_reveal(0);
    }

    /// Also clears the last message at the bottom of the window.
    fn save(&self, ui: &AppWindow) -> bool {
        let saved = store::save(&self.folder, &self.progress);
        ui.set_notice("".into());
        match &saved {
            Ok(()) => ui.set_problem("".into()),
            Err(e) => ui.set_problem(format!("Your progress could not be saved: {e}").into()),
        }
        saved.is_ok()
    }

    fn export(&self, ui: &AppWindow, only_current: bool, path: &Path) {
        match transfer::export(&self.progress, only_current, path, &self.folder) {
            Ok(count) => {
                let what = if count == 1 { "1 character".to_string() } else { format!("{count} characters") };
                // The full path would be cut off at the bottom of the window.
                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                tell(ui, &format!("Exported {what} to {name}"));
            }
            Err(e) => complain(ui, &e),
        }
    }

    /// Reads the chosen progress file and asks before changing anything.
    fn offer_progress(&mut self, ui: &AppWindow, path: &Path) {
        let incoming = match transfer::read(path) {
            Ok(incoming) => incoming,
            Err(e) => return complain(ui, &format!("Nothing was imported. {e}")),
        };
        let same = transfer::same_names(&self.progress, &incoming);
        let names: Vec<&str> = incoming.characters.iter().map(|c| c.name.as_str()).collect();
        let mut text = format!("The file has {}: {}.", count(names.len(), "character"), listed(&names));
        let (primary, secondary) = if same.is_empty() {
            text.push_str(" They are added beside your own.");
            ("Import", "")
        } else {
            let same: Vec<&str> = same.iter().map(String::as_str).collect();
            text.push_str(&format!(
                "\n\nAlready here: {}. \"Keep both\" adds the file's version under a numbered name; \
                 \"Replace\" overwrites yours with the file's.",
                listed(&same)
            ));
            ("Keep both", "Replace")
        };
        self.pending = Some(Pending::Progress(incoming));
        ask(ui, DIALOG_IMPORT, "Import progress", &text, primary, secondary);
    }

    fn import(&mut self, ui: &AppWindow, incoming: Progress, replace: bool) {
        // The way back if the wrong file or button was chosen.
        let copy = std::fs::create_dir_all(&self.folder)
            .and_then(|()| store::write(&self.folder.join(transfer::BEFORE_IMPORT), &self.progress));
        if let Err(e) = copy {
            return complain(ui, &format!("Nothing was imported: your current progress could not be copied first ({e})."));
        }
        let merged = transfer::merge(&mut self.progress, incoming, replace);
        self.tidy_choices();
        let saved = self.save(ui);
        self.show_character(ui);
        if saved {
            tell(ui, &format!("Imported: {} added, {} replaced.", merged.added, merged.replaced));
        }
    }

    /// Checks the chosen data pack and asks before replacing the current one.
    fn offer_pack(&mut self, ui: &AppWindow, path: &Path) {
        let read = pack::bytes(path).and_then(|bytes| Ok((pack::from_bytes(&bytes)?, bytes)));
        let (new, bytes) = match read {
            Ok(read) => read,
            Err(e) => return complain(ui, &format!("The data pack was not imported. {e}")),
        };
        let items: HashSet<i64> = new.data.sets.iter().flat_map(|s| s.items.iter().map(|i| i.id)).collect();
        let mut text = format!(
            "Replace data {} with {}?\n{} and {}.",
            self.pack.version,
            new.version,
            count(new.data.sets.len(), "set"),
            count(items.len(), "item")
        );
        // Versions are dates, so text order is time order.
        if new.version < self.pack.version {
            text.push_str("\n\nThis pack is OLDER than the one you have.");
        }
        let gone: HashSet<&i64> =
            self.progress.characters.iter().flat_map(|c| c.owned.iter()).filter(|id| !items.contains(id)).collect();
        if !gone.is_empty() {
            text.push_str(&format!(
                "\n\n{} you ticked {} not in this pack. The ticks stay saved.",
                count(gone.len(), "item"),
                if gone.len() == 1 { "is" } else { "are" }
            ));
        }
        self.pending = Some(Pending::Pack(bytes, Box::new(new)));
        ask(ui, DIALOG_PACK, "Import data pack", &text, "Replace data", "");
    }

    fn replace_pack(&mut self, ui: &AppWindow, bytes: &[u8], new: Pack) {
        if let Err(e) = pack::install(bytes, &self.pack_path) {
            return complain(ui, &e);
        }
        self.pack = new;
        self.images.clear();
        self.tidy_choices();
        self.show_pack(ui);
        let saved = self.save(ui);
        self.show_character(ui);
        if saved {
            tell(ui, &format!("Data {} is now in use.", self.pack.version));
        }
    }

    fn toggle(&mut self, ui: &AppWindow, ids: &[i64], owned: bool) {
        let mine = &mut self.progress.character_mut().owned;
        for id in ids {
            if owned {
                mine.insert(*id);
            } else {
                mine.remove(id);
            }
        }
        self.save(ui);
        self.show_row(self.selected);
        self.show_detail(ui);
        self.show_totals(ui);
    }
}

fn tell(ui: &AppWindow, message: &str) {
    ui.set_problem("".into());
    ui.set_notice(message.into());
}

fn complain(ui: &AppWindow, message: &str) {
    ui.set_notice("".into());
    ui.set_problem(message.into());
}

fn ask(ui: &AppWindow, dialog: i32, title: &str, text: &str, primary: &str, secondary: &str) {
    ui.set_choice_title(title.into());
    ui.set_choice_text(text.into());
    ui.set_choice_primary(primary.into());
    ui.set_choice_secondary(secondary.into());
    ui.set_dialog(dialog);
}

fn count(number: usize, thing: &str) -> String {
    format!("{number} {thing}{}", if number == 1 { "" } else { "s" })
}

/// Up to six names, so a long file still fits in the dialog.
fn listed(names: &[&str]) -> String {
    let shown = names.iter().take(6).copied().collect::<Vec<_>>().join(", ");
    match names.len().saturating_sub(6) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// A file name Windows accepts, made from a character's name.
fn file_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " -_()[]".contains(c) { c } else { '_' }).collect();
    format!("wikitracker-{}.json", safe.trim())
}

/// Opens the file window and hands the chosen file to `then`. The data is not borrowed
/// while that window is open.
fn choose(
    ui: &AppWindow,
    app: &Rc<RefCell<App>>,
    picker: &Picker,
    pick: Pick,
    then: impl FnOnce(&AppWindow, &mut App, &Path) + 'static,
) {
    {
        let mut app = app.borrow_mut();
        if app.picking {
            return;
        }
        app.picking = true;
    }
    let weak = ui.as_weak();
    let app = app.clone();
    picker(
        pick,
        Box::new(move |chosen| {
            let mut app = app.borrow_mut();
            app.picking = false;
            if let (Some(ui), Some(path)) = (weak.upgrade(), chosen) {
                then(&ui, &mut app, &path);
            }
        }),
    );
}

/// Loads the pack and the progress. A pack that cannot be used can be replaced from the
/// error screen.
pub fn start(ui: &AppWindow, pack_path: PathBuf, folder: PathBuf, picker: Picker) {
    let pack = pack::load(&pack_path);
    let pack = match pack {
        Ok(pack) => pack,
        Err(message) => {
            ui.set_failure(message.into());
            ui.set_can_repair(true);
            let weak = ui.as_weak();
            let busy = Rc::new(std::cell::Cell::new(false));
            ui.on_repair_pack(move || {
                if busy.replace(true) {
                    return;
                }
                let (weak, pack_path, folder, then_picker, busy) =
                    (weak.clone(), pack_path.clone(), folder.clone(), picker.clone(), busy.clone());
                picker(
                    Pick::OpenPack,
                    Box::new(move |chosen| {
                        busy.set(false);
                        let (Some(ui), Some(source)) = (weak.upgrade(), chosen) else { return };
                        let installed = pack::bytes(&source)
                            .and_then(|bytes| pack::from_bytes(&bytes).and_then(|_| pack::install(&bytes, &pack_path)));
                        match installed {
                            Ok(()) => start(&ui, pack_path, folder, then_picker),
                            Err(e) => ui.set_failure(e.into()),
                        }
                    }),
                );
            });
            return;
        }
    };
    ui.set_can_repair(false);
    match store::load(&folder) {
        Ok((progress, note)) => {
            ui.set_failure("".into());
            connect(ui, App::new(pack, pack_path, progress, folder), picker);
            if let Some(note) = note {
                ui.set_problem(note.into());
            }
        }
        Err(message) => ui.set_failure(message.into()),
    }
}

/// Fills the window and answers its buttons.
pub fn connect(ui: &AppWindow, app: App, picker: Picker) -> Rc<RefCell<App>> {
    let classes: Vec<SharedString> = CLASS_CHOICES.iter().map(|c| c.1.into()).collect();
    ui.set_class_choices(ModelRc::new(VecModel::from(classes)));
    app.show_pack(ui);
    ui.set_sets(ModelRc::from(app.rows.clone()));

    let app = Rc::new(RefCell::new(app));
    app.borrow_mut().show_character(ui);

    // Each handler gets the window and the data; the window is held weakly to avoid a loop.
    macro_rules! handle {
        ($method:ident, |$ui:ident, $app:ident $(, $arg:ident)*| $body:block) => {{
            let weak = ui.as_weak();
            let shared = app.clone();
            ui.$method(move |$($arg),*| {
                let Some($ui) = weak.upgrade() else { return };
                #[allow(unused_mut)] // not every handler changes the data
                let mut $app = shared.borrow_mut();
                $body
            });
        }};
    }

    handle!(on_select, |ui, app, id| {
        app.selected = id as i64;
        app.show_detail(&ui);
    });
    handle!(on_search_changed, |ui, app, text| {
        app.search = text.to_string();
        app.show_list(&ui);
    });
    handle!(on_filters_changed, |ui, app| {
        let effect = ui.get_effect_index() as usize;
        let effect = match effect.checked_sub(1) {
            Some(i) => app.pack.data.effects.get(i).cloned().unwrap_or_default(),
            None => String::new(),
        };
        let class = CLASS_CHOICES.get(ui.get_class_index() as usize).unwrap_or(&CLASS_CHOICES[0]);
        let me = app.progress.character_mut();
        me.effect = effect;
        me.class = class.0.into();
        me.hide_done = ui.get_hide_done();
        app.save(&ui);
        app.sort();
        app.show_list(&ui);
    });
    handle!(on_toggle_item, |ui, app, id, owned| {
        app.toggle(&ui, &[id as i64], owned);
    });
    handle!(on_toggle_set, |ui, app, owned| {
        let ids: Vec<i64> = app.set(app.selected).map_or(Vec::new(), |s| s.items.iter().map(|i| i.id).collect());
        app.toggle(&ui, &ids, owned);
    });
    handle!(on_move_set, |ui, app, how| {
        let how = match how {
            0 => Move::Top,
            1 => Move::Up,
            _ => Move::Down,
        };
        let id = app.selected;
        let mut order = app.order.clone();
        if model::move_set(&mut order, &app.visible, id, how) {
            app.order = order.clone();
            app.progress.character_mut().order = Some(order);
            app.save(&ui);
            app.show_list(&ui);
            if let Some(at) = app.visible.iter().position(|v| *v == id) {
                ui.invoke_reveal(at as i32);
            }
        }
    });
    handle!(on_sort_again, |ui, app| {
        app.sort();
        app.show_list(&ui);
    });
    handle!(on_reset_order, |ui, app| {
        app.progress.character_mut().order = None;
        app.save(&ui);
        app.sort();
        app.show_list(&ui);
        ui.invoke_reveal(0);
    });
    handle!(on_select_character, |ui, app, index| {
        if app.progress.switch(index as usize) {
            app.save(&ui);
            app.show_character(&ui);
        }
    });
    // The dialog stays open with the reason when a change is refused.
    handle!(on_confirm_dialog, |ui, app, name| {
        let result = match ui.get_dialog() {
            DIALOG_ADD => app.progress.add(&name),
            DIALOG_RENAME => app.progress.rename(&name),
            DIALOG_DELETE => app.progress.delete(),
            _ => return,
        };
        match result {
            Ok(()) => {
                ui.set_dialog(0);
                ui.set_dialog_error("".into());
                app.save(&ui);
                app.show_character(&ui);
            }
            Err(reason) => ui.set_dialog_error(reason.into()),
        }
    });

    handle!(on_export_progress, |ui, app| {
        let all = app.progress.characters.len();
        let one = format!("Only {}", app.me().name);
        if all > 1 {
            ask(&ui, DIALOG_EXPORT, "Export progress", "Save which characters to a file?", &format!("All {all} characters"), &one);
        } else {
            ask(&ui, DIALOG_EXPORT, "Export progress", "Save your character to a file.", "Choose file", "");
        }
    });
    {
        let (weak, shared, picker) = (ui.as_weak(), app.clone(), picker.clone());
        ui.on_import_progress(move || {
            let Some(ui) = weak.upgrade() else { return };
            choose(&ui, &shared, &picker, Pick::OpenProgress, |ui, app, path| app.offer_progress(ui, path));
        });
    }
    {
        let (weak, shared, picker) = (ui.as_weak(), app.clone(), picker.clone());
        ui.on_import_pack(move || {
            let Some(ui) = weak.upgrade() else { return };
            choose(&ui, &shared, &picker, Pick::OpenPack, |ui, app, path| app.offer_pack(ui, path));
        });
    }
    // The main (1) or second (2) button of a question about a file.
    {
        let (weak, shared, picker) = (ui.as_weak(), app.clone(), picker.clone());
        ui.on_confirm_choice(move |button| {
            let Some(ui) = weak.upgrade() else { return };
            let dialog = ui.get_dialog();
            ui.set_dialog(0);
            if dialog == DIALOG_EXPORT {
                let (only, name) = {
                    let app = shared.borrow();
                    let only = button == 2;
                    let name = if only { file_name(&app.me().name) } else { "wikitracker-progress.json".into() };
                    (only, name)
                };
                choose(&ui, &shared, &picker, Pick::SaveProgress(name), move |ui, app, path| app.export(ui, only, path));
                return;
            }
            let mut app = shared.borrow_mut();
            match (dialog, app.pending.take()) {
                (DIALOG_IMPORT, Some(Pending::Progress(incoming))) => app.import(&ui, incoming, button == 2),
                (DIALOG_PACK, Some(Pending::Pack(bytes, pack))) => app.replace_pack(&ui, &bytes, *pack),
                _ => {}
            }
        });
    }

    app
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Bonus, Data, Item, Set};

    fn pack() -> Pack {
        let set = |id: i64, name: &str, value: f64| Set {
            id,
            name: name.into(),
            tag: None,
            effects: vec![Bonus { class: "All Classes".into(), effect: "Exp".into(), value: Some(value) }],
            items: vec![
                Item { id: id * 10, part: format!("{name} hat"), method: "NPC".into(), ..Item::default() },
                Item { id: id * 10 + 1, part: format!("{name} coat"), ..Item::default() },
            ],
        };
        let data = Data {
            effects: vec!["Exp".into(), "Gold".into()],
            default_effects: vec!["Exp".into()],
            guide: vec![],
            sets: vec![set(1, "Alpha", 3.0), set(2, "Beta", 2.0), set(3, "Gamma", 1.0)],
        };
        Pack { version: "test".into(), data, icons: HashMap::new() }
    }

    /// Stands in for the file window: the test queues what the player would choose.
    #[derive(Clone, Default)]
    struct Files {
        next: Rc<RefCell<Vec<Option<PathBuf>>>>,
        asked: Rc<RefCell<Vec<String>>>,
    }

    impl Files {
        fn picker(&self) -> Picker {
            let files = self.clone();
            Rc::new(move |pick, chosen| {
                files.asked.borrow_mut().push(match pick {
                    Pick::SaveProgress(name) => format!("save {name}"),
                    Pick::OpenProgress => "open progress".into(),
                    Pick::OpenPack => "open pack".into(),
                });
                let next = files.next.borrow_mut().pop().expect("no file queued");
                chosen(next);
            })
        }

        fn choose(&self, path: Option<&Path>) {
            self.next.borrow_mut().insert(0, path.map(Path::to_path_buf));
        }
    }

    fn write_pack(path: &Path, version: &str, first_item: i64) {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let data = format!(
            r#"{{"effects":["Exp","Gold"],"default_effects":["Exp"],"guide":[],"sets":[
                {{"id":1,"name":"Newer","effects":[],"items":[{{"id":{first_item}}}]}}]}}"#
        );
        for (name, text) in [("pack.json", format!(r#"{{"format":1,"version":"{version}"}}"#)), ("data.json", data)] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn ids(ui: &AppWindow) -> Vec<i32> {
        ui.get_sets().iter().map(|r| r.id).collect()
    }

    #[test]
    fn window_follows_clicks_and_progress_is_saved() {
        i_slint_backend_testing::init_no_event_loop();
        let folder = std::env::temp_dir().join(format!("wikitracker-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let ui = AppWindow::new().unwrap();
        let files = Files::default();
        connect(&ui, App::new(pack(), PathBuf::from("unused.pack"), Progress::default(), folder.clone()), files.picker());
        assert_eq!(ids(&ui), [1, 2, 3]);
        assert_eq!(ui.get_selected(), 1);
        assert!(!ui.get_can_up() && ui.get_can_down() && !ui.get_own_order());
        assert_eq!(ui.get_items().row_data(1).unwrap().source, "NPC");

        // Ticking keeps the row where it is.
        ui.invoke_select(3);
        ui.invoke_toggle_item(30, true);
        assert_eq!(ids(&ui), [1, 2, 3]);
        assert_eq!(ui.get_sets().row_data(2).unwrap().have, 1);
        assert!(ui.get_items().row_data(0).unwrap().owned);
        assert_eq!(store::load(&folder).unwrap().0.character().owned.len(), 1);
        // "Sort again" brings the half-done set to the top.
        ui.invoke_sort_again();
        assert_eq!(ids(&ui), [3, 1, 2]);

        // The player's own order.
        ui.invoke_select(2);
        ui.invoke_move_set(0);
        assert_eq!(ids(&ui), [2, 3, 1]);
        assert!(ui.get_own_order());
        ui.invoke_move_set(2);
        assert_eq!(ids(&ui), [3, 2, 1]);
        ui.invoke_sort_again();
        assert_eq!(ids(&ui), [3, 2, 1]);
        assert_eq!(store::load(&folder).unwrap().0.character().order, Some(vec![3, 2, 1]));

        // Finishing and hiding.
        ui.invoke_select(3);
        ui.invoke_toggle_set(true);
        assert!(ui.get_current().done);
        assert!(ui.get_summary().starts_with("Character 1:  1 of 3 sets completed"));
        assert!(ui.get_summary().ends_with("Exp +1"));
        ui.set_hide_done(true);
        ui.invoke_filters_changed();
        assert_eq!(ids(&ui), [2, 1]);
        assert_eq!(ui.get_selected(), 2);

        // Search by item name, then an effect nothing gives.
        ui.invoke_search_changed("alpha coat".into());
        assert_eq!(ids(&ui), [1]);
        ui.invoke_search_changed("".into());
        ui.set_effect_index(2);
        ui.invoke_filters_changed();
        assert!(ids(&ui).is_empty());
        assert_eq!(ui.get_selected(), -1);
        ui.set_effect_index(0);
        ui.set_hide_done(false);
        ui.invoke_filters_changed();

        // What was saved comes back in a new window.
        let again = AppWindow::new().unwrap();
        let app = App::new(pack(), PathBuf::from("unused.pack"), store::load(&folder).unwrap().0, folder.clone());
        connect(&again, app, files.picker());
        assert_eq!(ids(&again), [3, 2, 1]);
        again.invoke_reset_order();
        assert_eq!(ids(&again), [1, 2, 3]);
        assert!(!again.get_own_order());
        assert_eq!(store::load(&folder).unwrap().0.character().order, None);

        characters(&again, &folder);
        moving_files();
    }

    fn moving_files() {
        let root = std::env::temp_dir().join(format!("wikitracker-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (folder, out, app_dir) = (root.join("own"), root.join("out"), root.join("app"));
        for dir in [&out, &app_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let pack_path = app_dir.join("data.pack");
        write_pack(&pack_path, "2026-02-01.0000", 10);
        let files = Files::default();
        let ui = AppWindow::new().unwrap();
        start(&ui, pack_path.clone(), folder.clone(), files.picker());
        assert_eq!(ui.get_failure(), "");
        let names = || -> Vec<String> { ui.get_characters().iter().map(|n| n.to_string()).collect() };
        ui.invoke_toggle_item(10, true);

        // Export with one character asks for the file straight away.
        ui.invoke_export_progress();
        assert_eq!((ui.get_dialog(), ui.get_choice_secondary().as_str()), (DIALOG_EXPORT, ""));
        files.choose(None);
        ui.invoke_confirm_choice(1);
        assert_eq!((ui.get_dialog(), ui.get_notice().as_str()), (0, ""));
        let mine = out.join("mine.json");
        files.choose(Some(&mine));
        ui.invoke_export_progress();
        ui.invoke_confirm_choice(1);
        assert!(ui.get_notice().starts_with("Exported 1 character to"), "{}", ui.get_notice());
        // Saving into the program's own folder is refused.
        files.choose(Some(&folder.join("progress.json")));
        ui.invoke_export_progress();
        ui.invoke_confirm_choice(1);
        assert!(ui.get_problem().contains("another folder"));

        // With two characters the player picks which.
        ui.set_dialog(DIALOG_ADD);
        ui.invoke_confirm_dialog("Bow / Two?".into());
        ui.invoke_export_progress();
        assert_eq!(ui.get_choice_primary(), "All 2 characters");
        assert_eq!(ui.get_choice_secondary(), "Only Bow / Two?");
        let one = out.join("one.json");
        files.choose(Some(&one));
        ui.invoke_confirm_choice(2);
        assert_eq!(files.asked.borrow().last().unwrap(), "save wikitracker-Bow _ Two_.json");
        assert_eq!(transfer::read(&one).unwrap().characters.len(), 1);

        // Import: nothing changes until the player agrees.
        files.choose(Some(&mine));
        ui.invoke_import_progress();
        assert_eq!((ui.get_dialog(), ui.get_choice_primary().as_str(), ui.get_choice_secondary().as_str()), (DIALOG_IMPORT, "Keep both", "Replace"));
        assert!(ui.get_choice_text().contains("Already here: Character 1."));
        ui.set_dialog(0); // Cancel
        assert_eq!(names(), ["Character 1", "Bow / Two?"]);
        ui.invoke_confirm_choice(1); // a stray answer after Cancel
        assert_eq!(names(), ["Character 1", "Bow / Two?"]);

        files.choose(Some(&mine));
        ui.invoke_import_progress();
        ui.invoke_confirm_choice(1);
        assert_eq!(names(), ["Character 1", "Bow / Two?", "Character 1 (2)"]);
        assert_eq!(ui.get_character_name(), "Character 1 (2)");
        assert!(ui.get_items().row_data(0).unwrap().owned);
        assert!(ui.get_notice().contains("1 added, 0 replaced"));
        let before = transfer::read(&folder.join(transfer::BEFORE_IMPORT)).unwrap();
        assert_eq!(before.characters.len(), 2);

        ui.invoke_select_character(0);
        ui.invoke_toggle_item(10, false);
        files.choose(Some(&mine));
        ui.invoke_import_progress();
        ui.invoke_confirm_choice(2);
        assert_eq!(names().len(), 3);
        assert!(ui.get_items().row_data(0).unwrap().owned);
        assert!(ui.get_notice().contains("0 added, 1 replaced"));
        assert_eq!(store::load(&folder).unwrap().0.characters.len(), 3);

        files.choose(Some(&pack_path));
        ui.invoke_import_progress();
        assert!(ui.get_problem().starts_with("Nothing was imported."));
        assert_eq!(ui.get_dialog(), 0);

        // A new data pack: asked first, the old one kept, ticks untouched.
        files.choose(Some(&mine));
        ui.invoke_import_pack();
        assert!(ui.get_problem().starts_with("The data pack was not imported."));
        let older = out.join("older.pack");
        write_pack(&older, "2026-01-01.0000", 99);
        files.choose(Some(&older));
        ui.invoke_import_pack();
        let text = ui.get_choice_text();
        assert!(text.contains("OLDER") && text.contains("1 item you ticked is not in this pack"), "{text}");
        ui.set_dialog(0);
        assert_eq!(ui.get_pack_version(), "2026-02-01.0000");
        let newer = out.join("newer.pack");
        write_pack(&newer, "2026-03-01.0000", 10);
        files.choose(Some(&newer));
        ui.invoke_import_pack();
        assert!(!ui.get_choice_text().contains("OLDER") && !ui.get_choice_text().contains("ticked"));
        ui.invoke_confirm_choice(1);
        assert_eq!(ui.get_pack_version(), "2026-03-01.0000");
        assert_eq!(pack::load(&pack_path).unwrap().version, "2026-03-01.0000");
        assert_eq!(pack::load(&app_dir.join("data.pack.previous")).unwrap().version, "2026-02-01.0000");
        assert!(ui.get_items().row_data(0).unwrap().owned);
        assert!(ui.get_notice().contains("now in use"));

        // A damaged pack can be repaired from the error screen.
        std::fs::write(&pack_path, "broken").unwrap();
        let broken = AppWindow::new().unwrap();
        start(&broken, pack_path.clone(), folder.clone(), files.picker());
        assert!(broken.get_failure().contains("damaged") && broken.get_can_repair());
        files.choose(Some(&mine));
        broken.invoke_repair_pack();
        assert!(broken.get_failure().contains("damaged"));
        assert_eq!(std::fs::read_to_string(&pack_path).unwrap(), "broken");
        files.choose(Some(&newer));
        broken.invoke_repair_pack();
        assert_eq!(broken.get_failure(), "");
        assert_eq!(broken.get_characters().row_count(), 3);
    }

    /// Runs inside the test above: the testing backend allows one per process.
    fn characters(ui: &AppWindow, folder: &std::path::Path) {
        let confirm = |dialog: i32, name: &str| {
            ui.set_dialog(dialog);
            ui.invoke_confirm_dialog(name.into());
        };
        let names = || -> Vec<String> { ui.get_characters().iter().map(|n| n.to_string()).collect() };
        assert_eq!(names(), ["Character 1"]);
        assert!(!ui.get_can_delete());
        // The first character has set 3 finished (ticked above).
        assert!(ui.get_summary().starts_with("Character 1:  1 of 3"));

        confirm(DIALOG_ADD, "character 1");
        assert_eq!(ui.get_dialog(), DIALOG_ADD);
        assert!(ui.get_dialog_error().contains("already"));
        confirm(DIALOG_ADD, "Archer");
        assert_eq!((ui.get_dialog(), ui.get_dialog_error().as_str()), (0, ""));
        assert_eq!(names(), ["Character 1", "Archer"]);
        assert_eq!((ui.get_character_index(), ui.get_character_name().as_str()), (1, "Archer"));
        assert!(ui.get_can_delete());
        assert!(ui.get_summary().starts_with("Archer:  0 of 3"));
        assert_eq!(ids(ui), [1, 2, 3]);

        // Own ticks, order and choices.
        ui.invoke_select(2);
        ui.invoke_toggle_set(true);
        ui.invoke_move_set(0);
        ui.set_class_index(3);
        ui.set_hide_done(true);
        ui.invoke_filters_changed();
        assert_eq!(ids(ui), [1, 3]);

        ui.invoke_select_character(0);
        assert!(ui.get_summary().starts_with("Character 1:  1 of 3"));
        assert_eq!((ui.get_class_index(), ui.get_hide_done(), ui.get_own_order()), (0, false, false));
        assert_eq!(ids(ui), [1, 2, 3]);
        ui.invoke_select_character(1);
        assert_eq!((ui.get_class_index(), ui.get_hide_done(), ui.get_own_order()), (3, true, true));
        assert_eq!(ids(ui), [1, 3]);

        confirm(DIALOG_RENAME, "Gunner");
        assert_eq!(names(), ["Character 1", "Gunner"]);
        let saved = store::load(folder).unwrap().0;
        assert_eq!((saved.characters.len(), saved.character().name.as_str(), saved.character().owned.len()), (2, "Gunner", 2));

        confirm(DIALOG_DELETE, "");
        assert_eq!(names(), ["Character 1"]);
        assert!(!ui.get_can_delete() && ui.get_summary().starts_with("Character 1:  1 of 3"));
        confirm(DIALOG_DELETE, "");
        assert!(ui.get_dialog_error().contains("at least one"));
        assert_eq!(store::load(folder).unwrap().0.characters.len(), 1);
    }
}
