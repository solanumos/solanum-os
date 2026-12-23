use os_core::progress::{Mark, Progress};
use solanum_common::status::Status;
use solanum_common::words::t;

const GROUPS: [(&str, &[u32]); 5] = [
    ("Prepare the disk", &[1, 1, 1, 1]),
    ("Copy the system", &[14, 1, 1]),
    ("Make your account", &[1, 1]),
    ("Make it start", &[1, 1, 1]),
    ("Take the first restore point", &[1, 1, 1]),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub status: Status,
    pub wrong: Vec<String>,
}

fn wrong(step: &Mark, group: &str) -> Option<String> {
    let words = match step.why.as_str() {
        "" => step.title.clone(),
        why if step.title == group => why.to_string(),
        why => format!("{}: {why}", step.title),
    };
    matches!(step.status, Status::Warn | Status::Fail).then_some(words)
}

fn status(steps: &[Mark], begun: usize) -> Status {
    let is = |wanted: Status| steps.iter().any(|step| step.status == wanted);
    let over = begun >= steps.len() && !is(Status::Running);
    match begun {
        _ if is(Status::Fail) => Status::Fail,
        0 => Status::NotRun,
        _ if over => Status::Pass,
        _ => Status::Running,
    }
}

pub fn all(progress: &Progress) -> Vec<Group> {
    let begun = progress.begun.max(1);
    let mut from = 0;
    let group = |(title, shares): &(&str, &[u32])| {
        let own = progress.marks.iter().skip(from).take(shares.len());
        let own: Vec<Mark> = own.cloned().collect();
        let title = t(title, &[]);
        let wrong = own.iter().filter_map(|step| wrong(step, &title));
        let group = Group {
            wrong: wrong.collect(),
            status: status(&own, begun.saturating_sub(from)),
            title,
        };
        from += shares.len();
        group
    };
    GROUPS.iter().map(group).collect()
}

pub fn at(progress: &Progress) -> usize {
    let mut end = 0;
    let ends = GROUPS.iter().map(|(_, shares)| {
        end += shares.len();
        end
    });
    ends.take_while(|end| *end < progress.begun).count()
}

pub fn done(progress: &Progress) -> f64 {
    let shares: Vec<u32> = GROUPS
        .iter()
        .flat_map(|(_, shares)| *shares)
        .copied()
        .collect();
    let running = progress.running();
    let over: u32 = shares.iter().take(running.unwrap_or(progress.begun)).sum();
    let share = running.and_then(|at| shares.get(at)).copied().unwrap_or(0);
    let percent = progress.percent.unwrap_or(0).min(100) as f64;
    let whole: u32 = shares.iter().sum();
    (f64::from(over) + f64::from(share) * percent / 100.0) / f64::from(whole)
}
