use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use os_core::desk::Page as Stage;
use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::Property;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{gdk, glib};
use solanum_common::look::{self, Frame, Heading};
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::access::{Access, Wants};
use crate::ask::Open;
use crate::board::Board;
use crate::column::column;
use crate::face::Face;
use crate::foot::Foot;
use crate::group;
use crate::keys::Keys;
use crate::line::{Did, Heard, Line, field_in};
use crate::pane::{self, Pane};
use crate::sheet::{Id, Item, Leaf, Sheet};
use crate::work::Told;

const TICK: Duration = Duration::from_millis(40);
const ROOMY: (i32, i32) = (1600, 900);
const TALL: i32 = 700;
const QUARTERS: f64 = 4.0;
const REAL: &str = "Every start asks for this password before a keyboard can be drawn on the screen, so a real one has to be connected then";

type Place = (Stage, Leaf);
type Shape = (Place, Vec<(Id, Option<String>)>, Vec<String>);

pub struct View {
    pub app: gtk::Application,
    pub window: gtk::Window,
    pub face: RefCell<Face>,
    pub access: Access,
    pub frame: Frame,
    pub lines: RefCell<Vec<Line>>,
    pub foot: Foot,
    pub board: Board,
    pub keys: Keys,
    pub open: RefCell<Option<Open>>,
    pub quiet: Cell<bool>,
    pub begun: Cell<bool>,
    page: look::Page,
    body: gtk::Box,
    pane: Pane,
    shape: RefCell<Option<Shape>>,
    group: Cell<usize>,
    wrong: Cell<usize>,
    pub along: Cell<bool>,
    quarter: Cell<f64>,
    noted: RefCell<Option<(Status, String)>>,
    due: Cell<bool>,
    size: Cell<(i32, i32)>,
}

fn shape(place: Place, sheet: &Sheet) -> Shape {
    let named = |item: &Item| match item {
        Item::Heading(text, _) | Item::Words(text) | Item::Mark(_, text) => Some(text.clone()),
        Item::Key(text) => Some(text.clone()),
        Item::Disk(button, _) | Item::Button(button) => Some(button.label.clone()),
        Item::Erased(erased, ..) => Some(erased.words.clone()),
        Item::Entry(entry, _) => Some(entry.label.clone()),
        _ => None,
    };
    let body = sheet.body.iter();
    (
        place,
        body.map(|(id, item)| (id.clone(), named(item))).collect(),
        sheet.foot.all().map(|press| press.label()).collect(),
    )
}

fn within(widget: &impl IsA<gtk::Widget>, class: &str) -> Option<gtk::Widget> {
    let children = std::iter::successors(widget.first_child(), |each| each.next_sibling());
    for child in children {
        let found = match child.has_css_class(class) {
            true => Some(child),
            false => within(&child, class),
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

fn bare(frame: &Frame) {
    let search = field_in(frame.widget().upcast_ref()).and_downcast::<gtk::SearchEntry>();
    if let Some(search) = search {
        search.set_key_capture_widget(gtk::Widget::NONE);
    }
    for class in ["sidebar", "top", "hints"] {
        if let Some(part) = within(frame.widget(), class) {
            part.set_visible(false);
        }
    }
}

fn screen() -> (i32, i32) {
    let monitors = gdk::Display::default().map(|display| display.monitors());
    let first = monitors
        .and_then(|all| all.item(0))
        .and_downcast::<gdk::Monitor>();
    let place = first.map(|monitor| monitor.geometry());
    place.map_or((0, 0), |place| (place.width(), place.height()))
}

fn classed(widget: &impl IsA<gtk::Widget>, class: &str, wanted: bool) {
    match wanted {
        true => widget.add_css_class(class),
        false => widget.remove_css_class(class),
    }
}

impl View {
    pub fn new(app: &gtk::Application, face: Face, access: Access) -> Rc<View> {
        let window: gtk::Window = gtk::ApplicationWindow::new(app).upcast();
        let frame = Frame::new();
        let page = frame.page("installer", "", "");
        bare(&frame);
        Rc::new_cyclic(|view| View {
            app: app.clone(),
            window,
            face: RefCell::new(face),
            access,
            frame,
            lines: RefCell::default(),
            foot: Foot::new(),
            board: Board::new(view.clone()),
            keys: Keys::new(view.clone()),
            open: RefCell::default(),
            quiet: Cell::new(false),
            begun: Cell::new(false),
            page,
            body: gtk::Box::new(gtk::Orientation::Horizontal, 0),
            pane: Pane::new(),
            shape: RefCell::default(),
            group: Cell::new(0),
            wrong: Cell::new(0),
            along: Cell::new(false),
            quarter: Cell::new(0.0),
            noted: RefCell::default(),
            due: Cell::new(false),
            size: Cell::new((0, 0)),
        })
    }

    fn lay(&self) {
        let side = gtk::Box::new(gtk::Orientation::Vertical, 0);
        side.set_hexpand(true);
        self.frame.widget().set_vexpand(true);
        side.append(self.frame.widget());
        side.append(&column(&self.foot.root));
        self.body.set_vexpand(true);
        self.body.append(&self.pane.root);
        self.body.append(&side);
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        whole.append(&self.body);
        whole.append(&self.board.root);
        whole.append(&self.keys.root);
        self.window.set_child(Some(&whole));
        self.stand(screen());
    }

    pub fn sized(&self, window: &gtk::Window) {
        let size = self.size.get();
        window.add_css_class("installer");
        classed(window, "roomy", size.0 >= ROOMY.0 && size.1 >= ROOMY.1);
        classed(window, "large", self.access.wants.get().large);
    }

    fn stand(&self, size: (i32, i32)) {
        self.size.set(size);
        self.sized(&self.window);
        self.access.fit(size.0 >= ROOMY.0 && size.1 >= ROOMY.1);
        let beside = pane::beside(size.0);
        self.body.set_orientation(match beside {
            true => gtk::Orientation::Horizontal,
            false => gtk::Orientation::Vertical,
        });
        classed(&self.body, "stacked", !beside);
        self.pane.stand(size.0);
    }

    fn follow_the_screen(self: &Rc<View>) {
        let weak = Rc::downgrade(self);
        self.window.connect_realize(move |window| {
            let Some(surface) = window.surface() else {
                return;
            };
            let weak = weak.clone();
            surface.connect_layout(move |surface, _, _| {
                let (weak, surface) = (weak.clone(), surface.downgrade());
                glib::idle_add_local_once(move || {
                    let Some((view, surface)) = weak.upgrade().zip(surface.upgrade()) else {
                        return;
                    };
                    let size = (surface.width(), surface.height());
                    if view.size.get() != size {
                        view.stand(size);
                        view.soon(Duration::ZERO);
                    }
                });
            });
        });
    }

    pub fn start(self: &Rc<View>) {
        self.lay();
        self.follow_the_screen();
        self.listen();
        let weak = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(view) = weak.upgrade() {
                view.touch(Face::back);
            }
            glib::Propagation::Stop
        });
        self.board.show(self.access.wants.get().keys);
        self.window.present();
        self.refresh();
        if self.access.wants.get().reader {
            self.hears();
        }
    }

    pub fn ends(&self) -> u8 {
        self.access.end();
        self.face.borrow().ends.unwrap_or(0)
    }

    pub fn touch(self: &Rc<View>, change: impl FnOnce(&mut Face)) {
        if self.quiet.get() {
            return;
        }
        change(&mut self.face.borrow_mut());
        self.soon(Duration::ZERO);
    }

    fn did(self: &Rc<View>, did: Did) {
        let covered = self.face.borrow().over.is_some();
        self.touch(|face| match did {
            Did::Write(field, text) => face.set(field, &text),
            Did::Act(act) if !covered => face.act(&act),
            Did::Open(field) if !covered => face.open(field, ""),
            _ => {}
        });
    }

    fn soon(self: &Rc<View>, after: Duration) {
        if self.due.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(after, move || {
            if let Some(view) = weak.upgrade() {
                view.due.set(false);
                view.refresh();
            }
        });
    }

    pub fn told(self: &Rc<View>, told: Told) {
        self.face.borrow_mut().told(told);
        self.soon(TICK);
    }

    fn refresh(self: &Rc<View>) {
        if self.face.borrow().ends.is_some() {
            self.app.quit();
            return;
        }
        let (sheet, place) = {
            let face = self.face.borrow();
            (face.sheet(), (face.desk.page, face.leaf))
        };
        let now = shape(place, &sheet);
        let was = self.shape.replace(Some(now.clone()));
        let turned = was.as_ref().is_none_or(|was| was.0 != now.0);
        let held = self.held();
        self.quiet.set(true);
        let built = was.as_ref() != Some(&now);
        if built {
            self.build(&sheet);
        }
        self.update(&sheet);
        self.quiet.set(false);
        self.overlay();
        self.announce(&sheet, turned);
        self.steer(turned, held.filter(|_| built && !turned));
        self.hint();
    }

    fn build(self: &Rc<View>, sheet: &Sheet) {
        let weak = Rc::downgrade(self);
        let heard: Heard = Rc::new(move |did| {
            if let Some(view) = weak.upgrade() {
                view.did(did);
            }
        });
        self.page.clear();
        let (mut lines, mut ways) = (Vec::new(), (false, false));
        for (id, item) in &sheet.body {
            if let Item::Heading(text, None) = item {
                self.page.heading(text);
                ways = (false, false);
                continue;
            }
            let own = (
                matches!(item, Item::Disk(..) | Item::Refused(..)),
                matches!(item, Item::Mark(..)),
            );
            if own != ways {
                self.page.lines(own.0);
                self.page.marks(own.1);
                ways = own;
            }
            let line = Line::new(id.clone(), item, &heard);
            match item {
                Item::Heading(..) => self.page.heading(Heading::from(&line.row)),
                _ => self.page.add(&line.row),
            }
            lines.push(line);
        }
        if let Some(list) = lines.first().and_then(|line| line.row.parent()) {
            list.update_property(&[Property::Label(&sheet.title)]);
        }
        self.lines.replace(lines);
        self.foot.build(self, &sheet.foot);
    }

    fn update(&self, sheet: &Sheet) {
        let face = self.face.borrow();
        let desk = &face.desk;
        let title = format!("{} · {}", t("SolanumOS installer", &[]), sheet.title);
        self.window.set_title(Some(&title));
        let Wants { keys: drawn, .. } = self.access.wants.get();
        let hero = !desk.page.asks() || desk.page == Stage::Welcome;
        let tall = self.size.get().1 >= TALL && !drawn;
        self.pane.show(sheet, hero && tall);
        let narrow = !pane::beside(self.size.get().0);
        self.pane.brief(drawn && narrow && !sheet.grave);
        for line in self.lines.borrow().iter() {
            let item = sheet.body.iter().find(|(id, _)| *id == line.id);
            if let Some((_, item)) = item {
                line.update(item, desk);
            }
        }
        self.foot.update(&sheet.foot);
        let warned = drawn && desk.page == Stage::Lock;
        let warned = warned.then(|| (Status::Warn, t(REAL, &[])));
        let said = desk.note.as_ref().or(sheet.says.as_ref());
        self.foot.say(said.or(warned.as_ref()));
    }

    fn announce(&self, sheet: &Sheet, turned: bool) {
        let face = self.face.borrow();
        let mut said = Vec::new();
        if turned {
            said.push(sheet.opening());
        }
        let note = face.desk.note.clone().or_else(|| sheet.says.clone());
        let before = self.noted.replace(note.clone());
        if note != before {
            said.extend(note.map(|(_, text)| text));
        }
        let next = self.goes_on(group::at(&face.desk.progress), turned);
        said.extend(self.went_wrong(sheet, next));
        let how = match said.is_empty() {
            true => gtk::AccessibleAnnouncementPriority::Medium,
            false => gtk::AccessibleAnnouncementPriority::High,
        };
        let next = next.filter(|next| !self.reads(*next, Some(*next)));
        let group = next.and_then(|next| sheet.groups().nth(next));
        said.extend(group.map(|group| group.title.clone()));
        let quarter = (sheet.done.unwrap_or(0.0) * QUARTERS).floor();
        if self.quarter.replace(quarter) != quarter && quarter > 0.0 {
            said.push(format!("{:.0}%", quarter * 100.0 / QUARTERS));
        }
        if !said.is_empty() {
            self.window.announce(&said.join(". "), how);
        }
    }

    fn goes_on(&self, now: usize, turned: bool) -> Option<usize> {
        let before = self.group.replace(now);
        let next = (!turned && before != now).then_some(now);
        if next.is_some() {
            self.along.set(self.on_group(before));
        }
        next
    }

    fn reads(&self, group: usize, next: Option<usize>) -> bool {
        match next.filter(|_| self.along.get()) {
            Some(next) => group == next,
            None => self.on_group(group),
        }
    }

    fn went_wrong(&self, sheet: &Sheet, next: Option<usize>) -> Vec<String> {
        let groups = sheet.groups().enumerate();
        let wrong = groups.flat_map(|(at, group)| group.wrong.iter().map(move |words| (at, words)));
        let wrong: Vec<(usize, &String)> = wrong.collect();
        let new = wrong.iter().skip(self.wrong.replace(wrong.len()));
        let new = new.filter(|(at, _)| !self.reads(*at, next));
        new.map(|(_, words)| words.to_string()).collect()
    }

    pub fn enlarge(&self) {
        self.access.enlarge();
        if let Some(open) = self.open.borrow().as_ref() {
            self.sized(&open.window);
        }
        self.stand(self.size.get());
    }
}
