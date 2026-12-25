use std::cell::{Cell, RefCell};
use std::rc::Rc;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, gio, glib};
use solanum_common::look::{Hints, Slide, Span, Stops};
use solanum_common::words::t;

use crate::colours::Colours;
use crate::hello::Hello;
use crate::keys::Keys;
use crate::recovery::Recovery;
use crate::sheet::{Hint, Page};
use crate::spread::{BESIDE, LOW, Spread, grown};
use crate::stage::Stage;
use crate::wifi::Wifi;
use crate::{chords, network, seen};

const WIDE: i32 = 880;
const HIGH: i32 = 560;
const AIR: i32 = 40;
const FRAMES: u32 = 2;

pub struct Window {
    window: gtk::ApplicationWindow,
    stage: Stage,
    room: gtk::Stack,
    slide: Slide,
    steps: gtk::Box,
    back: gtk::Button,
    next: gtk::Button,
    foot: gtk::Box,
    hints: Hints,
    pages: Vec<Rc<dyn Page>>,
    been: RefCell<Vec<bool>>,
    at: Cell<usize>,
    settled: Cell<bool>,
    pub wifi: Option<Rc<Wifi>>,
    pub colours: Option<Rc<Colours>>,
    pub keys: Option<Rc<Keys>>,
}

fn pages(
    wifi: &Option<Rc<Wifi>>,
    colours: &Option<Rc<Colours>>,
    keys: &Option<Rc<Keys>>,
) -> Vec<Rc<dyn Page>> {
    let hello: Rc<dyn Page> = Hello::new(colours.is_some(), keys.is_some());
    let recovery: Rc<dyn Page> = Recovery::new();
    let mut pages = vec![hello, recovery];
    pages.extend(wifi.iter().map(|page| page.clone() as Rc<dyn Page>));
    pages.extend(colours.iter().map(|page| page.clone() as Rc<dyn Page>));
    pages.extend(keys.iter().map(|page| page.clone() as Rc<dyn Page>));
    pages
}

fn size(window: &gtk::ApplicationWindow) -> [i32; 2] {
    let screens = WidgetExt::display(window).monitors();
    let screens = screens.iter::<gdk::Monitor>().flatten();
    let sizes = screens.map(|screen| screen.geometry());
    let own = [WIDE, HIGH].map(|size| grown(window, size));
    sizes.fold(own, |[wide, high], screen| {
        [
            wide.min(screen.width() - AIR),
            high.min(screen.height() - AIR),
        ]
    })
}

impl Window {
    pub fn open(app: &gtk::Application) -> Rc<Window> {
        let window = gtk::ApplicationWindow::new(app);
        window.set_title(Some(&t("Welcome", &[])));
        let [wide, high] = size(&window);
        window.set_default_size(wide, high);
        let (wifi, colours, keys) = (Wifi::new(), Colours::new(), Keys::new());
        let pages = pages(&wifi, &colours, &keys);
        let room = gtk::Stack::new();
        room.set_vhomogeneous(false);
        let window = Rc::new(Window {
            window,
            stage: Stage::new(),
            slide: Slide::new(&room),
            room,
            steps: gtk::Box::builder()
                .accessible_role(gtk::AccessibleRole::Img)
                .spacing(8)
                .build(),
            back: gtk::Button::with_label(&t("Go back", &[])),
            next: gtk::Button::new(),
            foot: gtk::Box::new(gtk::Orientation::Horizontal, 8),
            hints: Hints::new(),
            been: RefCell::new(vec![false; pages.len()]),
            pages,
            at: Cell::new(0),
            settled: Cell::new(true),
            wifi,
            colours,
            keys,
        });
        window.lay_out();
        window.listen();
        window.turn(0);
        window.present();
        window
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn at_the_end(&self, then: impl Fn() + 'static) {
        self.window.connect_close_request(move |_| {
            then();
            glib::Propagation::Proceed
        });
    }

    fn lay_out(&self) {
        let roots: Vec<gtk::Widget> = self
            .pages
            .iter()
            .map(|page| page.sheet().root.clone().upcast())
            .collect();
        roots.iter().for_each(|root| {
            self.room.add_child(root);
        });
        self.steps.set_hexpand(true);
        self.steps.set_valign(gtk::Align::Center);
        self.foot.add_css_class("foot");
        self.foot.append(&self.steps);
        self.foot.append(&self.back);
        self.foot.append(&self.next);
        let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
        words.append(self.slide.widget());
        words.append(&self.foot);
        let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        body.set_vexpand(true);
        let foot = self.foot.clone();
        body.set_layout_manager(Some(Spread::new(move |width| {
            let high = |part: &gtk::Widget| part.measure(gtk::Orientation::Vertical, width).1;
            roots.iter().map(high).max().unwrap_or(0) + high(foot.upcast_ref())
        })));
        body.append(&self.stage.root);
        body.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        body.append(&words);
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        whole.append(&body);
        whole.append(self.hints.widget());
        self.window.set_child(Some(&whole));
    }

    fn listen(self: &Rc<Self>) {
        let heard = |act: fn(&Rc<Window>)| {
            let window = Rc::downgrade(self);
            move || window.upgrade().iter().for_each(act)
        };
        let told = heard(|window| window.tell());
        self.window.connect_map(move |_| {
            seen::now();
            told();
        });
        let look = heard(|window| window.look_again());
        self.window.connect_is_active_notify(move |own| {
            if own.is_active() {
                look();
            }
        });
        let moved = heard(|window| window.moved());
        self.window.connect_focus_widget_notify(move |_| moved());
        let next = heard(Window::go_on);
        self.next.connect_clicked(move |_| next());
        let back = heard(Window::go_back);
        self.back.connect_clicked(move |_| back());
        let window = Rc::downgrade(self);
        self.slide.stop_at(move |_| Stops {
            held: window.upgrade().and_then(|window| window.held()),
            ..Stops::default()
        });
        self.listen_to_keys();
        self.listen_to_the_size();
        self.follow();
    }

    fn listen_to_keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let window = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, held| {
            let back = held.contains(gdk::ModifierType::SHIFT_MASK);
            let window = window.upgrade();
            glib::Propagation::from(window.is_some_and(|window| window.pressed(key, back)))
        });
        self.window.add_controller(keys);
    }

    fn listen_to_the_size(self: &Rc<Self>) {
        let window = Rc::downgrade(self);
        self.window.connect_realize(move |own| {
            let window = window.clone();
            own.surface().iter().for_each(|surface| {
                let window = window.clone();
                surface.connect_layout(move |_, wide, high| {
                    let window = window.clone();
                    glib::idle_add_local_once(move || {
                        let window = window.upgrade();
                        window.iter().for_each(|window| window.fit(wide, high));
                    });
                });
            });
        });
    }

    fn pressed(&self, key: gdk::Key, back: bool) -> bool {
        match key {
            gdk::Key::Escape => self.window.close(),
            gdk::Key::Tab if !back => self.tab(1),
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab => self.tab(-1),
            _ => return false,
        }
        true
    }

    fn tab(&self, way: isize) {
        let mut stops = self.page().stops();
        let own = [&self.back, &self.next].into_iter();
        let own = own.filter(|button| button.get_visible());
        stops.extend(own.map(|button| button.clone().upcast()));
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
        let at = focus.and_then(|focus| stops.iter().position(|stop| same(stop, &focus)));
        let many = stops.len() as isize;
        let next = at.map_or(0, |at| (at as isize + way).rem_euclid(many));
        stops[next as usize].grab_focus();
    }

    fn fit(&self, wide: i32, high: i32) {
        let small = [("tight", wide, BESIDE), ("low", high, LOW)];
        for (class, size, least) in small {
            if size < grown(&self.window, least) {
                self.window.add_css_class(class);
            } else {
                self.window.remove_css_class(class);
            }
        }
    }

    fn follow(&self) {
        if self.wifi.is_some() {
            network::follow(|net| {
                later(move |window| {
                    window.wifi.iter().for_each(|wifi| wifi.heard(net.clone()));
                    window.refresh();
                });
            });
        }
        if self.keys.is_some() {
            chords::follow(|command| {
                later(move |window| {
                    window.keys.iter().for_each(|keys| keys.heard(&command));
                });
            });
        }
    }

    fn page(&self) -> &Rc<dyn Page> {
        &self.pages[self.at.get()]
    }

    fn there(&self, at: usize) -> bool {
        self.been.borrow()[at] || self.pages[at].wanted()
    }

    fn before(&self) -> Option<usize> {
        (0..self.at.get()).rev().find(|at| self.there(*at))
    }

    fn beyond(&self) -> Option<usize> {
        (self.at.get() + 1..self.pages.len()).find(|at| self.there(*at))
    }

    fn turn(self: &Rc<Self>, at: usize) {
        self.been.borrow_mut()[at] = true;
        self.at.set(at);
        let page = self.page();
        self.settled.set(page.settled());
        self.room.set_visible_child(&page.sheet().root);
        self.slide.to(0.0);
        let first = page.first().unwrap_or_else(|| self.next.clone().upcast());
        first.grab_focus();
        self.refresh();
        self.see_soon();
        if self.window.is_mapped() {
            self.tell();
        }
    }

    fn see_soon(self: &Rc<Self>) {
        let (window, frames) = (Rc::downgrade(self), Cell::new(0));
        self.room.add_tick_callback(move |_, _| {
            frames.set(frames.get() + 1);
            if frames.get() < FRAMES {
                return glib::ControlFlow::Continue;
            }
            window.upgrade().iter().for_each(|window| window.moved());
            glib::ControlFlow::Break
        });
    }

    fn tell(&self) {
        let words = self.page().sheet().told();
        self.window
            .announce(&words, gtk::AccessibleAnnouncementPriority::Medium);
    }

    pub fn go_on(self: &Rc<Self>) {
        match self.beyond() {
            Some(at) => self.turn(at),
            None => self.window.close(),
        }
    }

    fn go_back(self: &Rc<Self>) {
        if let Some(at) = self.before() {
            self.turn(at);
        }
    }

    pub fn look_again(&self) {
        self.pages.iter().for_each(|page| page.look_again());
        self.refresh();
    }

    fn held(&self) -> Option<Span> {
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
        let within = focus.filter(|focus| focus.is_ancestor(&self.room));
        within.and_then(|focus| self.slide.span(&focus))
    }

    fn moved(&self) {
        if let Some(own) = self.held() {
            self.slide.see(own, own);
        }
        self.refresh();
    }

    pub fn refresh(&self) {
        let page = self.page();
        self.stage.show(page.scene());
        let settled = page.settled();
        let word = match (self.before(), self.beyond()) {
            _ if !settled => "Later",
            (_, None) => "Done",
            (None, _) => "Start",
            _ => "Next",
        };
        self.next.set_label(&t(word, &[]));
        if settled {
            self.next.add_css_class("main");
        } else {
            self.next.remove_css_class("main");
        }
        self.back.set_visible(self.before().is_some());
        self.count();
        if !self.settled.replace(settled) && settled {
            self.next.grab_focus();
        }
        self.retell();
    }

    fn count(&self) {
        let there: Vec<usize> = (0..self.pages.len()).filter(|at| self.there(*at)).collect();
        while let Some(step) = self.steps.first_child() {
            self.steps.remove(&step);
        }
        for at in &there {
            let step = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            step.add_css_class("step");
            if *at <= self.at.get() {
                step.add_css_class("on");
            }
            self.steps.append(&step);
        }
        let now = there.iter().filter(|at| **at <= self.at.get()).count();
        let said = t("Page %d of %d", &[&now, &there.len()]);
        self.steps
            .update_property(&[gtk::accessible::Property::Label(&said)]);
    }

    fn retell(&self) {
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
        let own = focus.map_or_else(Vec::new, |focus| self.hint(&focus));
        self.hints
            .tell(&pairs(&own), &pairs(&[("Esc", t("close", &[]))]));
    }

    fn hint(&self, focus: &gtk::Widget) -> Vec<Hint> {
        let own = self.page().hints(focus);
        match focus.downcast_ref::<gtk::Button>() {
            Some(button) if own.is_empty() => {
                let word = button.label().unwrap_or_default();
                let mut hints = vec![("Enter", word.to_lowercase())];
                if *button == self.next {
                    hints.extend(self.page().list().map(|word| ("Tab", word)));
                }
                hints
            }
            _ => own,
        }
    }
}

fn same(stop: &gtk::Widget, focus: &gtk::Widget) -> bool {
    let listed = stop.is::<gtk::FlowBoxChild>() || stop.is::<gtk::ListBoxRow>();
    stop == focus || (listed && stop.parent() == focus.parent())
}

fn pairs(told: &[Hint]) -> Vec<(&str, &str)> {
    let pairs = told.iter().map(|(keys, word)| (*keys, word.as_str()));
    pairs.collect()
}

fn later(act: impl FnOnce(&Rc<Window>) + Send + 'static) {
    glib::idle_add_once(move || {
        if let Some(window) = crate::open() {
            act(&window);
        }
    });
}

pub fn apart<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(&Rc<Window>, T) + 'static,
) {
    let held = gio::Application::default().map(|app| app.hold());
    glib::spawn_future_local(async move {
        let done = gio::spawn_blocking(work).await;
        if let (Ok(done), Some(window)) = (done, crate::open()) {
            then(&window, done);
        }
        drop(held);
    });
}
