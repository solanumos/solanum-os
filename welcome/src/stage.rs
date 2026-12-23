use std::cell::Cell;
use std::rc::Rc;

use solanum_common::look::gtk::prelude::*;

use crate::art::{Art, Inks};
use crate::canvas::Canvas;
use crate::pictures;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Hello,
    Key,
    Waves,
    Theme(Option<Inks>),
}

pub struct Stage {
    pub root: Canvas,
    art: Rc<Art>,
    scene: Cell<Option<Scene>>,
}

impl Stage {
    pub fn new() -> Stage {
        let art = Art::stage(pictures::logo());
        let root = art.canvas.clone();
        root.add_css_class("stage");
        Stage {
            root,
            art,
            scene: Cell::new(None),
        }
    }

    pub fn show(&self, scene: Scene) {
        if self.scene.replace(Some(scene)) == Some(scene) {
            return;
        }
        let (rows, inks) = match scene {
            Scene::Hello => (pictures::logo(), None),
            Scene::Key => (pictures::key(), None),
            Scene::Waves => (pictures::waves(), None),
            Scene::Theme(inks) => (pictures::logo(), inks),
        };
        self.art.show(rows, inks);
        if scene == Scene::Hello {
            self.art.play();
        }
    }
}
