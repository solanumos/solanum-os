use std::cell::{Cell, RefCell};
use std::rc::Rc;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, gio, glib, pango};
use solanum_common::words::t;
use solanum_common::{log, paths};

use crate::art::Art;
use crate::sheet::{Hint, Page, Sheet, caption};
use crate::stage::Scene;
use crate::themes::{self, Look};
use crate::window::apart;
use crate::{pictures, tools};

const TITLE: &str = "Choose your colours";
const LEAD: &str = "The desktop, the terminal and your apps change together.";
const ACROSS: u32 = 2;
const APART: i32 = 12;

struct Tile {
    look: Look,
    root: gtk::FlowBoxChild,
    word: gtk::Label,
    _art: Rc<Art>,
}

pub struct Colours {
    sheet: Rc<Sheet>,
    grid: gtk::FlowBox,
    all: gtk::Button,
    tiles: RefCell<Vec<Tile>>,
    current: RefCell<String>,
    setting: Cell<bool>,
    folder: RefCell<Option<gio::FileMonitor>>,
}

impl Tile {
    fn new(look: Look) -> Tile {
        let art = Art::tile(pictures::logo(), look.inks);
        let (name, word) = (caption(&look.label, "name"), caption("", "word"));
        word.set_visible(false);
        let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
        text.set_valign(gtk::Align::Center);
        text.set_hexpand(true);
        for label in [&name, &word] {
            label.set_wrap(false);
            label.set_ellipsize(pango::EllipsizeMode::End);
            text.append(label);
        }
        let line = gtk::Box::new(gtk::Orientation::Horizontal, APART);
        line.append(&art.canvas);
        line.append(&text);
        let root = gtk::FlowBoxChild::new();
        root.set_child(Some(&line));
        root.update_property(&[gtk::accessible::Property::Label(&look.label)]);
        Tile {
            look,
            root,
            word,
            _art: art,
        }
    }

    fn say(&self, word: &str) {
        self.word.set_text(word);
        self.word.set_visible(!word.is_empty());
        self.root
            .update_property(&[gtk::accessible::Property::Description(word)]);
    }
}

fn is_theme(file: &gio::File) -> bool {
    let name = file.basename();
    name.is_some_and(|name| name.as_os_str() == "theme")
}

fn grid() -> gtk::FlowBox {
    let grid = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(1)
        .max_children_per_line(ACROSS)
        .homogeneous(true)
        .build();
    grid.add_css_class("themes");
    grid.update_property(&[gtk::accessible::Property::Label(&t("Themes", &[]))]);
    grid
}

impl Colours {
    pub fn new() -> Option<Rc<Colours>> {
        let command = tools::first(tools::THEMES)?;
        let looks = themes::first();
        if looks.is_empty() {
            return None;
        }
        let (sheet, grid) = (Sheet::new(&t(TITLE, &[]), &t(LEAD, &[])), grid());
        let more = match themes::count() {
            many if many > looks.len() => t("All %d themes", &[&many]),
            _ => t("Make your own", &[]),
        };
        let all = sheet.offer(&more, command);
        all.add_css_class("quiet");
        sheet.add(&grid);
        sheet.add(&all);
        let colours = Rc::new(Colours {
            sheet,
            grid,
            all,
            tiles: RefCell::default(),
            current: RefCell::default(),
            setting: Cell::new(false),
            folder: RefCell::default(),
        });
        looks.into_iter().for_each(|look| colours.put(look));
        colours.listen();
        colours.follow();
        colours.look_again();
        Some(colours)
    }

    fn put(&self, look: Look) {
        let tile = Tile::new(look);
        self.grid.append(&tile.root);
        self.tiles.borrow_mut().push(tile);
    }

    fn listen(self: &Rc<Self>) {
        let colours = Rc::downgrade(self);
        self.grid.connect_child_activated(move |_, child| {
            if let Some(colours) = colours.upgrade() {
                colours.pressed(child);
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let colours = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let colours = colours.upgrade();
            glib::Propagation::from(colours.is_some_and(|colours| colours.typed(key)))
        });
        self.grid.add_controller(keys);
    }

    fn typed(&self, key: gdk::Key) -> bool {
        let across = self.across();
        let ahead = match self.grid.direction() {
            gtk::TextDirection::Rtl => -1,
            _ => 1,
        };
        match key {
            gdk::Key::Up | gdk::Key::KP_Up => self.step(-across),
            gdk::Key::Down | gdk::Key::KP_Down => self.step(across),
            gdk::Key::Left | gdk::Key::KP_Left => self.step(-ahead),
            gdk::Key::Right | gdk::Key::KP_Right => self.step(ahead),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => {
                let used = self.held(|tile| self.used(tile));
                if used {
                    crate::open().iter().for_each(|window| window.go_on());
                }
                return used;
            }
            _ => return false,
        }
        true
    }

    fn across(&self) -> isize {
        let tiles = self.tiles.borrow();
        let tops = tiles
            .iter()
            .map(|tile| tile.root.compute_bounds(&self.grid));
        let tops: Vec<f32> = tops.flatten().map(|bounds| bounds.y()).collect();
        let first = tops.iter().take_while(|top| **top == tops[0]).count();
        first.max(1) as isize
    }

    fn step(&self, by: isize) {
        let next = {
            let tiles = self.tiles.borrow();
            let at = tiles.iter().position(|tile| tile.root.has_focus());
            let next = at.and_then(|at| at.checked_add_signed(by));
            next.and_then(|next| tiles.get(next))
                .map(|tile| tile.root.clone())
        };
        next.iter().for_each(|tile| {
            tile.grab_focus();
        });
    }

    fn follow(&self) {
        let folder = gio::File::for_path(paths::state());
        let watched =
            folder.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE);
        match watched {
            Ok(monitor) => {
                monitor.connect_changed(|_, file, other, _| {
                    if is_theme(file) || other.is_some_and(is_theme) {
                        crate::open().iter().for_each(|window| window.look_again());
                    }
                });
                self.folder.replace(Some(monitor));
            }
            Err(error) => log::warn(format_args!("the theme can't be followed: {error}")),
        }
    }

    fn on<R: Default>(&self, widget: Option<&gtk::Widget>, act: impl FnOnce(&Tile) -> R) -> R {
        let tiles = self.tiles.borrow();
        let mut tiles = tiles.iter();
        let tile = widget.and_then(|widget| tiles.find(|tile| tile.root == *widget));
        tile.map_or_else(R::default, act)
    }

    fn held<R: Default>(&self, act: impl FnOnce(&Tile) -> R) -> R {
        let focus = self.grid.root().and_then(|root| root.focus());
        self.on(focus.as_ref(), act)
    }

    fn used(&self, tile: &Tile) -> bool {
        tile.look.label == *self.current.borrow()
    }

    fn in_use(&self, current: String) {
        let there = |label: &str| {
            let tiles = self.tiles.borrow();
            tiles.iter().any(|tile| tile.look.label == label)
        };
        let other = themes::labelled(&current).filter(|look| !there(&look.label));
        if let Some(look) = other {
            let last = self.tiles.borrow_mut().pop();
            last.iter().for_each(|last| self.grid.remove(&last.root));
            self.put(look);
        }
        self.current.replace(current);
        for tile in self.tiles.borrow().iter() {
            tile.say(&match self.used(tile) {
                true => t("In use", &[]),
                false => String::new(),
            });
        }
    }

    fn pressed(&self, child: &gtk::FlowBoxChild) {
        let name = self.on(Some(child.upcast_ref()), |tile| {
            if self.used(tile) || self.setting.replace(true) {
                return None;
            }
            tile.say(&t("Setting it", &[]));
            Some(tile.look.name.clone())
        });
        let Some(name) = name else {
            return;
        };
        self.sheet.hush();
        let work = move || (themes::set(&name), themes::current());
        apart(work, |window, (done, current)| {
            if let Some(colours) = &window.colours {
                colours.done(done, current);
            }
            window.refresh();
        });
    }

    fn done(&self, done: Result<(), String>, current: String) {
        self.setting.set(false);
        if let Err(why) = done {
            self.sheet.fail(&why);
        }
        self.in_use(current);
    }
}

impl Page for Colours {
    fn sheet(&self) -> &Sheet {
        &self.sheet
    }

    fn scene(&self) -> Scene {
        Scene::Theme(self.held(|tile| Some(tile.look.inks)))
    }

    fn first(&self) -> Option<gtk::Widget> {
        let tiles = self.tiles.borrow();
        let used = tiles.iter().find(|tile| self.used(tile));
        used.or(tiles.first())
            .map(|tile| tile.root.clone().upcast())
    }

    fn stops(&self) -> Vec<gtk::Widget> {
        let all = self.all.clone().upcast();
        self.first().into_iter().chain([all]).collect()
    }

    fn hints(&self, focus: &gtk::Widget) -> Vec<Hint> {
        if focus == self.all.upcast_ref::<gtk::Widget>() {
            return vec![("Enter", t("open", &[]))];
        }
        let ways = match self.across() {
            1 => "Up Down",
            _ => "Left Right Up Down",
        };
        self.on(Some(focus), |tile| {
            let word = if self.used(tile) { "next" } else { "use" };
            vec![
                (ways, t("move", &[])),
                ("Enter", t(word, &[])),
                ("Tab", t("buttons", &[])),
            ]
        })
    }

    fn list(&self) -> Option<String> {
        Some(t("themes", &[]))
    }

    fn look_again(&self) {
        if self.setting.get() {
            return;
        }
        apart(themes::current, |window, current| {
            let colours = window.colours.as_ref();
            if let Some(colours) = colours.filter(|colours| !colours.setting.get()) {
                colours.in_use(current);
                window.refresh();
            }
        });
    }
}
