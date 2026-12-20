use std::fs;

const RULES: &str = "/usr/share/X11/xkb/rules/base.lst";
const LAYOUTS: &str = "! layout";
const MOST: usize = 4;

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
        if let Some((id, label)) = line.trim().split_once(' ').filter(|_| listing) {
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

pub fn known(id: &str) -> bool {
    let known = listed(LAYOUTS);
    let wanted: Vec<&str> = id.split(',').collect();
    let each = |(at, layout): (usize, &&str)| {
        known.iter().any(|found| found.id == **layout) && !wanted[..at].contains(layout)
    };
    wanted.len() <= MOST && wanted.iter().enumerate().all(each)
}
