use solanum_common::status::Status;
use solanum_common::words::t;

use crate::answers::Field;
use crate::desk::{Desk, Page};
use crate::progress::{End, Progress};
use crate::recovery;
use crate::rows::{Act, Button, Entry, Kind, Row, heading, words};
use crate::texts::ended;

const ERASES_AT: usize = 1;
pub const DRIVER_AT: usize = 9;

impl Progress {
    fn percent_of(&self, at: usize) -> Option<Row> {
        let percent = self.percent.filter(|_| self.running() == Some(at))?;
        Some(Row::Bar(percent))
    }

    fn steps(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for (at, mark) in self.marks.iter().enumerate() {
            let title = format!("{:>2} {}", at + 1, mark.title);
            rows.push(Row::Mark(mark.status, title));
            rows.extend(self.percent_of(at));
        }
        rows
    }

    fn told(&self) -> Vec<Row> {
        let mut notes = self.notes.clone();
        notes.sort_by_key(|(status, _)| *status != Status::Fail);
        notes
            .into_iter()
            .map(|(status, text)| Row::Mark(status, text))
            .collect()
    }

    fn left(&self) -> Vec<Row> {
        let said = self.words.iter().cloned().map(ended);
        let mut rows: Vec<Row> = said.map(Row::Words).collect();
        let began = self
            .marks
            .get(ERASES_AT)
            .is_some_and(|mark| mark.status != Status::NotRun);
        if self.end == Some(End::Unheard) && began {
            rows.push(words(
                "It had begun to erase the disk, so what was on it may be gone. You can install on it again.",
            ));
        }
        rows
    }
}

impl Desk {
    pub fn rows(&self) -> Vec<Row> {
        match self.page {
            Page::Installing => self.installing(),
            Page::Done => self.done(),
            Page::Stopped => self.stopped(),
            _ => self.asked(),
        }
    }

    fn installing(&self) -> Vec<Row> {
        let mut rows = self.progress.steps();
        let stop = match self.progress.stopping {
            true => Row::Mark(
                Status::Running,
                t("Stopping: what's running has to end first", &[]),
            ),
            false => Button::row(Act::Stop, "Stop", "It asks before it stops"),
        };
        rows.extend([show_log(), stop]);
        rows
    }

    fn handed(&self, key: &str) -> Vec<Row> {
        let mut rows = vec![Row::Gap, heading("Your recovery key")];
        rows.extend(recovery::lines(key).into_iter().map(Row::Key));
        rows.push(words(
            "Take a photo of this page with your phone, or write the key down: this is the only time it's shown. It opens the disk when the disk password is forgotten.",
        ));
        rows.push(Button::row(
            Act::ShowCode,
            "Show it as a QR code",
            "A phone that scans it keeps the key",
        ));
        rows.push(Button::row(
            Act::SaveKey,
            "Save it to a USB stick",
            "A text file with the key, on another stick. Leave the installer's in",
        ));
        rows.push(Entry::row(
            Field::Back,
            Kind::Text,
            "Its last eight letters",
            &self.back,
            "Type them from your photo or paper, to be sure they're right",
        ));
        let mark = match (self.typed_back(), self.back.is_empty()) {
            (true, _) => Some((Status::Pass, "They match")),
            (false, false) => Some((Status::Fail, "They don't match yet")),
            (false, true) => None,
        };
        rows.extend(mark.map(|(status, text)| Row::Mark(status, t(text, &[]))));
        rows
    }

    fn built(&self) -> bool {
        let mark = self.progress.marks.get(DRIVER_AT);
        self.builds() && mark.is_some_and(|mark| mark.status == Status::Pass)
    }

    fn done(&self) -> Vec<Row> {
        let progress = &self.progress;
        let mut said = progress.words.iter().cloned();
        let mut rows: Vec<Row> = said
            .next()
            .map(|text| Row::Mark(Status::Pass, text))
            .into_iter()
            .collect();
        rows.extend(said.map(Row::Words));
        if self.built() {
            rows.push(words(
                "If the screen stays black, hold the power button until the computer is off, then switch it on again. It starts with the slower, open-source driver.",
            ));
        }
        rows.extend(progress.told());
        if let Some(key) = progress.key() {
            rows.extend(self.handed(key));
        }
        rows.push(Row::Gap);
        rows.push(restart());
        rows
    }

    fn stopped(&self) -> Vec<Row> {
        let progress = &self.progress;
        let (status, title) = match (progress.failed(), progress.end) {
            (Some(mark), _) => (
                Status::Fail,
                t("It stopped at this step: %s", &[&mark.title]),
            ),
            (None, Some(End::Stopped)) => (Status::Warn, t("You stopped the install", &[])),
            _ => (Status::Fail, t("The install didn't start", &[])),
        };
        let mut rows = vec![Row::Mark(status, title)];
        rows.extend(progress.told());
        rows.push(Row::Gap);
        rows.extend(progress.left());
        rows.push(Row::Gap);
        rows.push(show_log());
        if progress.packed {
            rows.push(Button::row(
                Act::SaveLog,
                "Save the log to a USB stick",
                "A zip with no password in it, on another stick. Leave the installer's in",
            ));
        }
        rows.push(Button::row(
            Act::Again,
            "Go back to the review",
            "Your answers are still there",
        ));
        rows.push(match progress.stick_gone() {
            true => plug_in(),
            false => restart(),
        });
        rows
    }
}

fn show_log() -> Row {
    Button::row(Act::ShowLog, "Show the log", "What the programs said")
}

pub fn plug_in() -> Row {
    Button::row(Act::Restart, "Restart", "Plug the stick in again first")
}

fn restart() -> Row {
    let help = "Take the USB stick out once the screen goes dark";
    Button::row(Act::Restart, "Restart", help)
}
