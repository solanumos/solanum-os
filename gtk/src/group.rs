use os_core::ends::DRIVER_AT;
use os_core::progress::{Mark, Progress};
use solanum_common::status::Status;
use solanum_common::words::t;

const DRIVER: &str =
    "NVIDIA's driver is being built. This is the longest part: ten minutes or more";
const BUILDS: u32 = 14;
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
    pub now: String,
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

pub fn all(progress: &Progress, builds: bool) -> Vec<Group> {
    let begun = progress.begun.max(1);
    let driver = progress.running().filter(|at| builds && *at == DRIVER_AT);
    let mut from = 0;
    let group = |(title, shares): &(&str, &[u32])| {
        let own = progress.marks.iter().skip(from).take(shares.len());
        let own: Vec<Mark> = own.cloned().collect();
        let title = t(title, &[]);
        let wrong = own.iter().filter_map(|step| wrong(step, &title));
        let now = driver.filter(|at| (from..from + shares.len()).contains(at));
        let group = Group {
            wrong: wrong.collect(),
            status: status(&own, begun.saturating_sub(from)),
            now: now.map_or_else(String::new, |_| t(DRIVER, &[])),
            title,
        };
        from += shares.len();
        group
    };
    GROUPS.iter().map(group).collect()
}

pub fn failed(progress: &Progress) -> Option<String> {
    let mut groups = all(progress, false).into_iter();
    let failed = groups.find(|group| group.status == Status::Fail)?;
    Some(failed.title)
}

pub fn at(progress: &Progress) -> usize {
    let mut end = 0;
    let ends = GROUPS.iter().map(|(_, shares)| {
        end += shares.len();
        end
    });
    ends.take_while(|end| *end < progress.begun).count()
}

fn unfinished(step: &Mark, stopping: bool) -> bool {
    match step.status {
        Status::Running | Status::Fail => true,
        Status::NotRun => stopping,
        Status::Pass | Status::Warn => false,
    }
}

pub fn done(progress: &Progress, builds: bool) -> f64 {
    let share = |(at, share): (usize, &u32)| match builds && at == DRIVER_AT {
        true => BUILDS,
        false => *share,
    };
    let steps = || GROUPS.iter().flat_map(|(_, shares)| *shares);
    let shares = || steps().enumerate().map(share);
    let last = progress.begun.saturating_sub(1);
    let step = progress.marks.get(last);
    let (over, percent) = match step.is_some_and(|step| unfinished(step, progress.stopping)) {
        true => (last, progress.percent.unwrap_or(0).min(100)),
        false => (progress.begun, 0),
    };
    let over: u32 = shares().take(over).sum();
    let part = f64::from(shares().nth(last).unwrap_or(0)) * percent as f64 / 100.0;
    (f64::from(over) + part) / f64::from(shares().sum::<u32>())
}
