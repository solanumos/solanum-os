use std::fs;

const RULES: &str = "/usr/share/X11/xkb/rules/base.lst";
const LAYOUTS: &str = "! layout";
const NOT_WHOLE: &str = "custom";
pub const MOST: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub id: String,
    pub label: String,
}

fn listed(header: &str) -> Vec<Layout> {
    let text = fs::read_to_string(RULES).unwrap_or_default();
    let mut listing = false;
    let mut found = Vec::new();
    for line in text.lines() {
        if line.starts_with('!') {
            listing = line.trim() == header;
            continue;
        }
        let layout = line.trim().split_once(' ').filter(|_| listing);
        if let Some((id, label)) = layout.filter(|(id, _)| *id != NOT_WHOLE) {
            found.push(Layout {
                id: id.to_string(),
                label: label.trim().to_string(),
            });
        }
    }
    found
}

pub fn layouts() -> Vec<Layout> {
    let mut found = listed(LAYOUTS);
    found.sort_by(|first, second| first.label.cmp(&second.label));
    found
}

pub fn unknown(id: &str) -> Option<String> {
    let known = listed(LAYOUTS);
    let there = |layout: &str| known.iter().any(|found| found.id == layout);
    id.split(',')
        .find(|layout| !there(layout))
        .map(str::to_string)
}

pub fn twice(id: &str) -> Option<String> {
    let wanted: Vec<&str> = id.split(',').collect();
    let mut each = wanted.iter().enumerate();
    each.find(|(at, layout)| wanted[..*at].contains(layout))
        .map(|(_, layout)| layout.to_string())
}
