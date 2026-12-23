use os_core::progress::{Mark, Progress};
use solanum_common::status::Status;
use solanum_common::words::t;

const GROUPS: [(&str, usize); 5] = [
    ("Prepare the disk", 4),
    ("Copy the system", 3),
    ("Make your account", 2),
    ("Make it start", 3),
    ("Take the first restore point", 3),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub status: Status,
}

fn status(steps: &[Mark], begun: usize) -> Status {
    let is = |wanted: Status| steps.iter().any(|step| step.status == wanted);
    let over = begun >= steps.len() && !is(Status::Running);
    match begun {
        _ if is(Status::Fail) => Status::Fail,
        0 => Status::NotRun,
        _ if !over => Status::Running,
        _ if is(Status::Warn) => Status::Warn,
        _ => Status::Pass,
    }
}

pub fn all(progress: &Progress) -> Vec<Group> {
    let begun = progress.begun.max(1);
    let mut from = 0;
    let group = |(title, steps): &(&str, usize)| {
        let own = progress.marks.iter().skip(from).take(*steps);
        let own: Vec<Mark> = own.cloned().collect();
        let group = Group {
            title: t(title, &[]),
            status: status(&own, begun.saturating_sub(from)),
        };
        from += steps;
        group
    };
    GROUPS.iter().map(group).collect()
}

pub fn at(progress: &Progress) -> usize {
    let mut end = 0;
    let ends = GROUPS.iter().map(|(_, steps)| {
        end += steps;
        end
    });
    ends.take_while(|end| *end < progress.begun).count()
}
