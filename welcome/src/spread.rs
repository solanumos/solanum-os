use solanum_common::look::gtk;
use solanum_common::look::gtk::glib;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::subclass::prelude::*;

const DOTS: f64 = 96.0 * 1024.0;
pub const BESIDE: i32 = 720;
pub const LOW: i32 = 480;
const WORDS: i32 = 640;
const LEAST: i32 = 80;
const LINE: i32 = 1;

type Need = Box<dyn Fn(i32) -> i32>;
type Part = [i32; 4];

mod imp {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    pub struct Spread {
        pub(super) need: RefCell<Option<Need>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Spread {
        const NAME: &'static str = "SolanumWelcomeSpread";
        type Type = super::Spread;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for Spread {}

    impl LayoutManagerImpl for Spread {
        fn measure(
            &self,
            widget: &gtk::Widget,
            way: gtk::Orientation,
            _: i32,
        ) -> (i32, i32, i32, i32) {
            let words = widget.last_child();
            let least = words.map_or(0, |words| words.measure(way, -1).0);
            (least, least, -1, -1)
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, height: i32, _: i32) {
            let children =
                std::iter::successors(widget.first_child(), |child| child.next_sibling());
            let parts = self.obj().parts(widget, width, height);
            let mirrored = widget.direction() == gtk::TextDirection::Rtl;
            for (child, [x, y, wide, high]) in children.zip(parts) {
                let shown = wide > 0 && high > 0;
                child.set_child_visible(shown);
                if shown {
                    let x = if mirrored { width - x - wide } else { x };
                    child.size_allocate(&gtk::Allocation::new(x, y, wide, high), -1);
                }
            }
        }
    }
}

glib::wrapper! {
    pub struct Spread(ObjectSubclass<imp::Spread>) @extends gtk::LayoutManager;
}

pub fn grown(widget: &impl IsA<gtk::Widget>, size: i32) -> i32 {
    match widget.settings().gtk_xft_dpi() {
        dots if dots > 0 => (f64::from(size) * f64::from(dots) / DOTS).round() as i32,
        _ => size,
    }
}

impl Spread {
    pub fn new(need: impl Fn(i32) -> i32 + 'static) -> Spread {
        let spread: Spread = glib::Object::new();
        spread.imp().need.replace(Some(Box::new(need)));
        spread
    }

    fn need(&self, width: i32) -> i32 {
        let need = self.imp().need.borrow();
        need.as_ref().map_or(0, |need| need(width))
    }

    fn parts(&self, widget: &gtk::Widget, width: i32, height: i32) -> [Part; 3] {
        if width < grown(widget, BESIDE) && height >= grown(widget, LOW) {
            let stage = part((height - self.need(width)).min(height / 2));
            let line = stage.min(LINE);
            return [
                [0, 0, width, stage - line],
                [0, stage - line, width, line],
                [0, stage, width, height - stage],
            ];
        }
        let words = widget.last_child();
        let least = words.map_or(0, |words| words.measure(gtk::Orientation::Horizontal, -1).0);
        let words = (width * 3 / 5).min(grown(widget, WORDS)).max(least);
        let stage = part(width - words);
        let line = stage.min(LINE);
        [
            [0, 0, stage - line, height],
            [stage - line, 0, line, height],
            [stage, 0, width - stage, height],
        ]
    }
}

fn part(stage: i32) -> i32 {
    if stage < LEAST { 0 } else { stage }
}
