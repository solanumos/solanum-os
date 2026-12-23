use solanum_common::log;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, glib};
use solanum_common::sway::{Fallible, Node, Sway};

use crate::tools::aside;

fn titles() -> Vec<String> {
    let mut shown: Vec<gtk::Window> = gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Window>().ok())
        .filter(|window| window.is_visible())
        .collect();
    shown.sort_by_key(gtk::Window::is_modal);
    shown
        .iter()
        .filter_map(gtk::Window::title)
        .map(glib::GString::into)
        .collect()
}

fn find(node: &Node, title: &str, pid: i32) -> Option<i64> {
    if node.pid == Some(pid) && node.name.as_deref() == Some(title) {
        return Some(node.id);
    }
    node.nodes
        .iter()
        .chain(&node.floating_nodes)
        .find_map(|child| find(child, title, pid))
}

fn focus(titles: &[String]) -> Fallible<()> {
    let mut sway = Sway::connect()?;
    let tree = sway.tree()?;
    let pid = std::process::id() as i32;
    for id in titles.iter().filter_map(|title| find(&tree, title, pid)) {
        sway.run(&format!("[con_id={id}] focus"))?;
    }
    Ok(())
}

pub fn come() {
    if std::env::var_os("SWAYSOCK").is_none() {
        return;
    }
    let titles = titles();
    aside(move || {
        if let Err(error) = focus(&titles) {
            log::warn(format_args!("the welcome stays where it is: {error}"));
        }
    });
}
