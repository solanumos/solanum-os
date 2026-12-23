use solanum_common::look::gtk;
use solanum_common::look::gtk::glib;
use solanum_common::look::gtk::subclass::prelude::*;

type Draw = Box<dyn Fn(&gtk::Snapshot)>;

mod imp {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[derive(Default)]
    pub struct Canvas {
        pub(super) draw: RefCell<Option<Draw>>,
        pub(super) side: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Canvas {
        const NAME: &'static str = "SolanumWelcomeCanvas";
        type Type = super::Canvas;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }

    impl ObjectImpl for Canvas {}

    impl WidgetImpl for Canvas {
        fn measure(&self, _: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let side = self.side.get();
            (side, side, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.draw.borrow().iter().for_each(|draw| draw(snapshot));
        }
    }
}

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Canvas {
    pub fn new(side: i32) -> Canvas {
        let canvas: Canvas = glib::Object::new();
        canvas.imp().side.set(side);
        canvas
    }

    pub fn draws(&self, draw: impl Fn(&gtk::Snapshot) + 'static) {
        self.imp().draw.replace(Some(Box::new(draw)));
    }
}
