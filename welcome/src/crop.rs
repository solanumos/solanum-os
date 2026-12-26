use solanum_common::look::gtk;
use solanum_common::look::gtk::glib;

const EDGE: i32 = 24;
const ROOM: i32 = 16;

mod imp {
    use solanum_common::look::gtk;
    use solanum_common::look::gtk::glib;
    use solanum_common::look::gtk::prelude::*;
    use solanum_common::look::gtk::subclass::prelude::*;

    use super::{EDGE, ROOM};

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
            let each = |widget: &gtk::Widget| {
                std::iter::successors(widget.first_child(), |child| child.next_sibling())
            };
            each(&child).for_each(|row| row.queue_allocate());
            child.size_allocate(&gtk::Allocation::new(left, top, wide, high), -1);
            let room = EDGE as f32..=(width - EDGE) as f32;
            let whole = |cap: &gtk::Widget| {
                cap.compute_bounds(widget).is_some_and(|cap| {
                    let sides = [cap.x(), cap.x() + cap.width()];
                    cap.y() >= 0.0 && sides.iter().all(|side| room.contains(side))
                })
            };
            let mirrored = widget.direction() == gtk::TextDirection::Rtl;
            let ends = |place: &gtk::graphene::Rect| match mirrored {
                true => -place.x(),
                false => place.x() + place.width(),
            };
            let starts = |place: &gtk::graphene::Rect| ends(place) - place.width();
            let mut rows = Vec::new();
            for row in each(&child) {
                let caps = each(&row).filter_map(|cap| Some((cap.compute_bounds(&row)?, cap)));
                let caps: Vec<_> = caps.collect();
                let last = caps.iter().rposition(|(_, cap)| whole(cap));
                caps.iter()
                    .for_each(|(_, cap)| cap.set_child_visible(whole(cap)));
                rows.extend(last.map(|last| (caps, last)));
            }
            let furthest = rows.iter().map(|(caps, last)| ends(&caps[*last].0));
            let furthest = furthest.fold(f32::MIN, f32::max);
            for (caps, last) in &rows {
                let cut = caps.get(last + 1).filter(|(place, cap)| {
                    let name = cap.downcast_ref::<gtk::Label>();
                    let name = name.map_or(0, |name| name.layout().pixel_size().0 + ROOM);
                    furthest - starts(place) >= place.height().max(name as f32)
                });
                let (place, cap) = cut.unwrap_or(&caps[*last]);
                let start = starts(place);
                let left = if mirrored { -furthest } else { start };
                let (wide, high) = ((furthest - start) as i32, place.height() as i32);
                cap.set_child_visible(true);
                let place = gtk::Allocation::new(left as i32, place.y() as i32, wide, high);
                cap.size_allocate(&place, -1);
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
