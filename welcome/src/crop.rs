use solanum_common::look::gtk;
use solanum_common::look::gtk::glib;

const EDGE: i32 = 24;

mod imp {
    use solanum_common::look::gtk;
    use solanum_common::look::gtk::glib;
    use solanum_common::look::gtk::prelude::*;
    use solanum_common::look::gtk::subclass::prelude::*;

    use super::EDGE;

    #[derive(Default)]
    pub struct Crop;

    #[glib::object_subclass]
    impl ObjectSubclass for Crop {
        const NAME: &'static str = "SolanumWelcomeCrop";
        type Type = super::Crop;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for Crop {}

    impl LayoutManagerImpl for Crop {
        fn measure(&self, _: &gtk::Widget, _: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            (0, 0, -1, -1)
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, height: i32, _: i32) {
            let Some(child) = widget.first_child() else {
                return;
            };
            let size = |way| child.measure(way, -1).1;
            let wide = size(gtk::Orientation::Horizontal);
            let high = size(gtk::Orientation::Vertical);
            let left = match widget.direction() {
                _ if wide + 2 * EDGE <= width => (width - wide) / 2,
                gtk::TextDirection::Rtl => width - EDGE - wide,
                _ => EDGE,
            };
            let top = ((height - high) / 2).min(height - EDGE - high);
            child.size_allocate(&gtk::Allocation::new(left, top, wide, high), -1);
            let room = EDGE as f32..=(width - EDGE) as f32;
            let whole = |cap: &gtk::Widget| {
                cap.compute_bounds(widget).is_some_and(|cap| {
                    let sides = [cap.x(), cap.x() + cap.width()];
                    cap.y() >= 0.0 && sides.iter().all(|side| room.contains(side))
                })
            };
            let each = |widget: &gtk::Widget| {
                std::iter::successors(widget.first_child(), |child| child.next_sibling())
            };
            let mut ends = Vec::new();
            for row in each(&child) {
                each(&row).for_each(|cap| cap.set_child_visible(whole(&cap)));
                let end = each(&row).filter(|cap| cap.is_child_visible()).last();
                ends.extend(end.and_then(|cap| Some((cap.compute_bounds(&row)?, cap))));
            }
            let mirrored = widget.direction() == gtk::TextDirection::Rtl;
            let edge = |(cap, _): &(gtk::graphene::Rect, gtk::Widget)| match mirrored {
                true => -cap.x(),
                false => cap.x() + cap.width(),
            };
            let furthest = ends.iter().map(edge).fold(f32::MIN, f32::max);
            for end in &ends {
                let (cap, more) = (&end.0, furthest - edge(end));
                let left = if mirrored { cap.x() - more } else { cap.x() };
                let (wide, high) = ((cap.width() + more) as i32, cap.height() as i32);
                let place = gtk::Allocation::new(left as i32, cap.y() as i32, wide, high);
                end.1.size_allocate(&place, -1);
            }
        }
    }
}

glib::wrapper! {
    pub struct Crop(ObjectSubclass<imp::Crop>) @extends gtk::LayoutManager;
}

impl Default for Crop {
    fn default() -> Crop {
        glib::Object::new()
    }
}
