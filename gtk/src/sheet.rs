use os_core::answers::Field;
use os_core::desk::{Desk, Page};
use os_core::rows::{Act, Button, Row};
use solanum_common::words::t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Id {
    Gap(usize),
    Heading(usize),
    Words(usize),
    Key(usize),
    Mark(usize),
    Bar,
    Field(Field),
    Act(Act, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    Back,
    Act(Button),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Foot {
    pub left: Vec<Press>,
    pub right: Vec<Press>,
    pub main: bool,
}

#[derive(Clone, Debug)]
pub struct Sheet {
    pub title: String,
    pub place: String,
    pub body: Vec<(Id, Row)>,
    pub foot: Foot,
}

fn stays(act: &Act) -> bool {
    matches!(
        act,
        Act::Pick(_) | Act::Open(_) | Act::ShowCode | Act::ShowLog | Act::SaveKey | Act::SaveLog
    )
}

fn spaced(rows: Vec<Row>) -> Vec<Row> {
    let mut kept: Vec<Row> = Vec::new();
    for row in rows {
        let doubled = matches!(kept.last(), None | Some(Row::Gap));
        if row != Row::Gap || !doubled {
            kept.push(row);
        }
    }
    while kept.last() == Some(&Row::Gap) {
        kept.pop();
    }
    kept
}

fn named(rows: Vec<Row>) -> Vec<(Id, Row)> {
    let mut counts = [0; 5];
    let mut next = |kind: usize| {
        counts[kind] += 1;
        counts[kind] - 1
    };
    let id = |row: Row| {
        let id = match &row {
            Row::Gap => Id::Gap(next(0)),
            Row::Heading(_) => Id::Heading(next(1)),
            Row::Words(_) => Id::Words(next(2)),
            Row::Key(_) => Id::Key(next(3)),
            Row::Mark(..) => Id::Mark(next(4)),
            Row::Bar(_) => Id::Bar,
            Row::Entry(entry) => Id::Field(entry.field),
            Row::Button(button) => Id::Act(button.act.clone(), button.label.clone()),
        };
        (id, row)
    };
    rows.into_iter().map(id).collect()
}

fn weight(page: Page, act: &Act) -> usize {
    match act {
        Act::Install | Act::Again => 4,
        Act::Firmware => 3,
        Act::Restart if page == Page::Welcome => 3,
        Act::Next => 2,
        Act::Restart => 1,
        _ => 0,
    }
}

impl Foot {
    fn of(page: Page, mut buttons: Vec<Button>) -> Foot {
        let mut left = Vec::new();
        if page.place().is_some_and(|(at, _)| at > 1) {
            left.push(Press::Back);
        }
        let leaving = match page {
            Page::Welcome | Page::Stopped => {
                buttons.iter().rposition(|one| one.act == Act::Restart)
            }
            _ => None,
        };
        left.extend(leaving.map(|at| Press::Act(buttons.remove(at))));
        buttons.sort_by_key(|button| weight(page, &button.act));
        let main = buttons
            .last()
            .is_some_and(|last| weight(page, &last.act) > 0);
        Foot {
            left,
            right: buttons.into_iter().map(Press::Act).collect(),
            main,
        }
    }

    pub fn off(&self) -> Option<&str> {
        self.right.iter().find_map(|press| match press {
            Press::Act(button) => button.off.as_deref(),
            Press::Back => None,
        })
    }
}

impl Press {
    pub fn label(&self) -> String {
        match self {
            Press::Back => t("Go back", &[]),
            Press::Act(button) => button.label.clone(),
        }
    }

    pub fn help(&self) -> String {
        match self {
            Press::Back => String::new(),
            Press::Act(button) => button.off.clone().unwrap_or_else(|| button.help.clone()),
        }
    }

    pub fn on(&self) -> bool {
        match self {
            Press::Back => true,
            Press::Act(button) => button.off.is_none(),
        }
    }
}

impl Sheet {
    pub fn of(desk: &Desk) -> Sheet {
        let place = match desk.page.place() {
            Some((at, all)) if !desk.reviewing => t("%d of %d", &[&at, &all]),
            Some(_) => t("opened from the review", &[]),
            None => String::new(),
        };
        let (mut body, mut buttons) = (Vec::new(), Vec::new());
        for row in desk.rows() {
            match row {
                Row::Button(button) if !stays(&button.act) => buttons.push(button),
                row => body.push(row),
            }
        }
        Sheet {
            title: desk.page.title(),
            place,
            body: named(spaced(body)),
            foot: Foot::of(desk.page, buttons),
        }
    }

    pub fn opening(&self) -> String {
        let mut said = vec![self.title.clone()];
        said.extend((!self.place.is_empty()).then(|| self.place.clone()));
        let before = self.body.iter().take_while(|(_, row)| !row.takes_keys());
        said.extend(before.filter_map(|(_, row)| match row {
            Row::Words(text) | Row::Mark(_, text) | Row::Heading(text) => Some(text.clone()),
            _ => None,
        }));
        said.join(". ")
    }
}
