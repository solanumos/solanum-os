use std::cell::Cell;
use std::rc::Rc;

use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;

use crate::art::{Art, Inks};
use crate::{board, pictures};

const ART: &str = "art";
const BOARD: &str = "board";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Hello,
    Key,
    Waves,
    Theme(Option<Inks>),
    Board,
}

pub struct Stage {
    pub root: gtk::Stack,
    art: Rc<Art>,
    scene: Cell<Option<Scene>>,
}

impl Stage {
    pub fn new() -> Stage {
        let root = gtk::Stack::new();
        root.add_css_class("stage");
        let art = Art::stage(pictures::logo());
        root.add_named(&art.canvas, Some(ART));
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
            Scene::Hello | Scene::Board => (pictures::logo(), None),
            Scene::Key => (pictures::key(), None),
            Scene::Waves => (pictures::waves(), None),
            Scene::Theme(inks) => (pictures::logo(), inks),
        };
        self.art.show(rows, inks);
        if scene == Scene::Hello {
            self.art.play();
        }
        let shown = if scene == Scene::Board { BOARD } else { ART };
        if self.root.child_by_name(shown).is_none() {
            self.root.add_named(&board::board(), Some(shown));
        }
        self.root.set_visible_child_name(shown);
    }
}
