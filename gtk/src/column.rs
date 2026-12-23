use solanum_common::look::gtk;
use solanum_common::look::gtk::glib;
use solanum_common::look::gtk::prelude::*;

const DOTS: f64 = 96.0 * 1024.0;
const WIDE: i32 = 720;
const EDGE: i32 = 16;

mod imp {
    use solanum_common::look::gtk;
    use solanum_common::look::gtk::prelude::*;
    use solanum_common::look::gtk::subclass::prelude::*;
    use solanum_common::look::gtk::{gdk, glib};

    use super::whole;

    #[derive(Default)]
    pub struct Column;

    #[glib::object_subclass]
    impl ObjectSubclass for Column {
        const NAME: &'static str = "SolanumInstallerColumn";
        type Type = super::Column;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for Column {}

    fn inner(child: &gtk::Widget, width: i32) -> i32 {
        let least = child.measure(gtk::Orientation::Horizontal, -1).0;
        width.min(whole()).max(least)
    }

    impl LayoutManagerImpl for Column {
        fn request_mode(&self, _: &gtk::Widget) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(
            &self,
            widget: &gtk::Widget,
            way: gtk::Orientation,
            size: i32,
        ) -> (i32, i32, i32, i32) {
            let Some(child) = widget.first_child() else {
                return (0, 0, -1, -1);
            };
            let size = match way {
                gtk::Orientation::Vertical if size >= 0 => inner(&child, size),
                _ => size,
            };
            let (least, usual, ..) = child.measure(way, size);
            (least, usual, -1, -1)
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, height: i32, _: i32) {
            if let Some(child) = widget.first_child() {
                let own = inner(&child, width);
                let place = gdk::Rectangle::new((width - own) / 2, 0, own, height);
                child.size_allocate(&place, -1);
            }
        }
    }
}

glib::wrapper! {
    pub struct Column(ObjectSubclass<imp::Column>) @extends gtk::LayoutManager;
}

pub fn grown(size: i32) -> i32 {
    let dots = gtk::Settings::default().map_or(0, |settings| settings.gtk_xft_dpi());
    match dots > 0 {
        true => (f64::from(size) * f64::from(dots) / DOTS).round() as i32,
        false => size,
    }
}

pub fn whole() -> i32 {
    grown(WIDE) + 2 * EDGE
}

pub fn column(child: &impl IsA<gtk::Widget>) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_layout_manager(Some(glib::Object::new::<Column>()));
    root.append(child);
    root
}
