use std::cell::Cell;
use std::rc::Rc;

use solanum_common::look::gtk::prelude::*;

use crate::art::Art;
use crate::canvas::Canvas;
use crate::pictures;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Hello,
    Key,
    Waves,
}

pub struct Stage {
    pub root: Canvas,
    art: Rc<Art>,
    scene: Cell<Option<Scene>>,
}

impl Stage {
    pub fn new() -> Stage {
        let art = Art::new(pictures::logo());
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
        let rows = match scene {
            Scene::Hello => pictures::logo(),
            Scene::Key => pictures::key(),
            Scene::Waves => pictures::waves(),
        };
        self.art.show(rows);
        if scene == Scene::Hello {
            self.art.play();
        }
    }
}
