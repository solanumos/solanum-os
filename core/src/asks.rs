use solanum_common::status::Status;
use solanum_common::words::t;

use crate::answers::Field;
use crate::choices::label;
use crate::desk::{Desk, Page};
use crate::disks::{SMALLEST, size};
use crate::ends::plug_in;
use crate::report::{Report, Shown};
use crate::rows::{Act, Button, Entry, Kind, Row, fact, heading, words};
use crate::texts::other_letters;

const FIRMWARE: &str = "secure-boot";
const LEGACY: &str = "legacy";
const GONE: &str = "gone";
const SMALL: &str = "small";
const HIDDEN: &str = "■ ■ ■ ■ ■ ■ ■ ■";

fn stars(text: &str) -> &str {
    if text.is_empty() { "" } else { HIDDEN }
}

fn looking(text: &str) -> [Row; 2] {
    [Row::Gap, Row::Mark(Status::Running, t(text, &[]))]
}

fn secure_boot() -> [Row; 8] {
    let why = "Secure Boot only starts systems that Microsoft has signed, and SolanumOS isn't one of them. Turn it off first";
    let step = |label: &str, text: &str| fact(label, &t(text, &[]));
    [
        Row::Loud(t(why, &[])),
        Row::Gap,
        step(
            "First",
            "Take a photo of this page. It's gone once the computer restarts",
        ),
        step(
            "Then",
            "Restart into the computer's own settings with the button below",
        ),
        step(
            "There",
            "Find Secure Boot, often under Security or Boot, turn it off and save",
        ),
        step(
            "Last",
            "As the computer starts again, keep pressing F12, F9 or Esc until a list opens, and pick this stick",
        ),
        Row::Gap,
        words(
            "Windows may ask for its BitLocker recovery key once Secure Boot is off. Look for yours before you restart: aka.ms/myrecoverykey shows it on your phone.",
        ),
    ]
}

fn look_again() -> Row {
    let help = "Read this computer's disks once more";
    Button::row(Act::Look, "Look again", help)
}

impl Desk {
    pub fn asked(&self) -> Vec<Row> {
        match self.page {
            Page::Welcome => self.welcome(),
            Page::Disk => self.disk(),
            Page::Lock => self.lock(),
            Page::You => self.you(),
            Page::Time => self.time(),
            Page::Review => self.review(),
            Page::Installing | Page::Done | Page::Stopped => Vec::new(),
        }
    }

    fn text(&self, field: Field, label: &str, help: &str) -> Row {
        Entry::row(field, Kind::Text, label, self.typed_in(field), help)
    }

    fn hidden(&self, field: Field, label: &str, help: &str) -> Row {
        let value = stars(self.typed_in(field));
        Entry::row(field, Kind::Secret, label, value, help)
    }

    fn pick_one(&self, field: Field, name: &str, help: &str) -> Row {
        let value = match self.typed_in(field) {
            "" => t("Choose one", &[]),
            chosen => label(self.choices(field), chosen),
        };
        Entry::row(field, Kind::Pick, name, &value, help)
    }

    fn blocked(&self) -> Vec<Row> {
        let Some(report) = &self.report else {
            let mark = Row::Mark(Status::Fail, self.unread.clone());
            return match self.unread.is_empty() {
                true => Vec::new(),
                false => vec![mark, look_again(), Row::Gap],
            };
        };
        let mut rows = Vec::new();
        for block in &report.blocks {
            match block.why.as_str() {
                FIRMWARE => rows.extend(secure_boot()),
                _ => rows.push(Row::Mark(Status::Fail, block.words.clone())),
            }
        }
        let first = report.blocks.first().map(|block| block.why.as_str());
        rows.extend(first.map(|why| match why {
            FIRMWARE => Button::row(
                Act::Firmware,
                "Restart into its settings",
                "The computer restarts and opens its settings",
            ),
            LEGACY => Button::row(Act::Restart, "Restart", "Then pick the stick's UEFI entry"),
            GONE => plug_in(),
            _ => look_again(),
        }));
        if !rows.is_empty() {
            rows.push(Row::Gap);
        }
        rows
    }

    fn onward(&self) -> Row {
        let (label, help) = match self.returns() {
            true => (
                "Back to the review",
                "The review has every answer once more",
            ),
            false => ("Next", "Go on to the next page"),
        };
        Button::row(Act::Next, label, help)
    }

    fn leaving() -> Row {
        let help = "It leaves this computer as it is, and asks before it restarts";
        Button::row(Act::Leave, "Leave", help)
    }

    fn stuck(&self) -> Option<&'static str> {
        let blocks = &self.report.as_ref()?.blocks;
        let first = blocks.first()?;
        Some(match first.why.as_str() {
            FIRMWARE => {
                "It can't go on while Secure Boot is on. Nothing on this computer has changed."
            }
            LEGACY => "It can't go on like this. Nothing on this computer has changed.",
            _ => "It can't go on like this.",
        })
    }

    fn welcome(&self) -> Vec<Row> {
        let stuck = self.stuck();
        let mut rows = vec![words(
            "This puts SolanumOS, a desktop on Debian 13, on a disk of this computer.",
        )];
        match stuck {
            Some(stuck) => rows.push(words(stuck)),
            None => rows.extend([
                words(
                    "Everything on that disk is erased: its system, programs, photos and documents. Copy what you want to keep to another drive first.",
                ),
                words(
                    "Nothing is erased until you type the disk's name on the last page. It needs no internet. Leave the stick in until the end.",
                ),
            ]),
        }
        rows.push(Row::Gap);
        rows.extend(self.blocked());
        if stuck.is_some() {
            rows.push(Desk::leaving());
            return rows;
        }
        rows.push(self.pick_one(
            Field::Keyboard,
            "Keyboard",
            "Also used for the disk password at every start",
        ));
        rows.push(self.pick_one(
            Field::Locale,
            "Language",
            "For the installed system. The installer speaks English",
        ));
        rows.push(Row::Gap);
        rows.push(self.onward());
        rows.push(Desk::leaving());
        if self.report.is_none() && self.unread.is_empty() {
            rows.extend(looking("Looking at this computer's disks"));
        }
        rows
    }

    fn disk_row(&self, disk: &Shown) -> Row {
        let encrypted = match disk.encrypted {
            true => t(", encrypted", &[]),
            false => String::new(),
        };
        let help = "Pick this disk";
        Row::Button(Button {
            label: format!("{} · {}{encrypted}", disk.words, disk.holds),
            chosen: Some(self.picked() == Some(disk)),
            ..Button::new(Act::Pick(disk.path.clone()), "", help)
        })
    }

    fn picked_words(&self) -> Vec<Row> {
        if self.wishes().disk.is_empty() {
            return Vec::new();
        }
        if self.looking {
            let looking = t("Looking at the disk you picked", &[]);
            return vec![Row::Mark(Status::Running, looking)];
        }
        let Some(report) = &self.report else {
            return Vec::new();
        };
        let refusals = report.refusals.iter();
        let refused: Vec<Row> = refusals
            .map(|refusal| Row::Mark(Status::Fail, refusal.words.clone()))
            .collect();
        match (refused.is_empty(), &report.erases) {
            (true, Some(erases)) => vec![Row::Mark(Status::Warn, erases.words.clone())],
            _ => refused,
        }
    }

    fn unseen(&self) -> Option<Row> {
        let read = self.report.is_some() && !self.looking;
        let own = self.disks().iter().any(|disk| !disk.external);
        let words = "This computer's own disk isn't here. If it has one, look for RAID or RST in the firmware's settings, set it to AHCI, and start the stick again. Windows on this computer may not start after that until you set it back";
        let missing = read && !own && self.wishes().disk.is_empty();
        missing.then(|| Row::Mark(Status::Warn, t(words, &[])))
    }

    fn disk(&self) -> Vec<Row> {
        let mut rows = vec![
            words(
                "SolanumOS takes the whole disk: what's on it is erased, and the new system is encrypted. Nothing is erased before the last page.",
            ),
            Row::Gap,
        ];
        let (fit, refused): (Vec<&Shown>, Vec<&Shown>) = self
            .disks()
            .iter()
            .partition(|disk| disk.refusals.is_empty());
        rows.extend(fit.iter().map(|disk| self.disk_row(disk)));
        if fit.is_empty() && !self.looking {
            let alone = |disk: &&Shown| disk.refusals.iter().all(|why| why.why == SMALL);
            let none = match refused.iter().any(alone) {
                true => {
                    "No disk here can take it. It needs %s or more, and nothing else may be using it"
                }
                false if refused.is_empty() => "No disk here can take it",
                false => "No disk here can take it. Each one below says why",
            };
            rows.push(Row::Mark(Status::Fail, t(none, &[&size(SMALLEST)])));
        }
        rows.extend(self.unseen());
        rows.extend(self.picked_words());
        rows.push(Row::Gap);
        if !refused.is_empty() {
            rows.push(heading("Can't be picked"));
            for disk in refused {
                rows.push(Row::Words(format!("{}: {}", disk.words, disk.why())));
            }
            rows.push(Row::Gap);
        }
        rows.push(self.onward());
        rows.push(look_again());
        rows
    }

    fn typing(&self) -> Row {
        let keyboard = &self.wishes().keyboard;
        let words = match other_letters(keyboard) {
            true => {
                "The keyboard types English letters here and at every start. Alt and Shift together switch it to %s."
            }
            false => "The keyboard is %s, here and at every start.",
        };
        Row::Words(t(words, &[&label(&self.lists.layouts, keyboard)]))
    }

    fn lock(&self) -> Vec<Row> {
        vec![
            words(
                "Every start asks for the disk password first. Without it nothing on the disk can be read, so keep it somewhere safe.",
            ),
            Row::Gap,
            self.hidden(
                Field::Password,
                "Disk password",
                "At least 12 characters, with a capital letter and a sign such as #. No accents or other alphabets",
            ),
            self.hidden(Field::Twice, "Again", "The same once more"),
            self.typing(),
            Row::Gap,
            Entry::switch(
                Field::Key,
                "Recovery key",
                self.wishes().key,
                "A second way to open the disk when its password is forgotten, shown once when the install ends",
            ),
            Row::Gap,
            self.onward(),
        ]
    }

    fn you(&self) -> Vec<Row> {
        let mut rows = vec![
            self.text(Field::Name, "Your name", "Shown on the login screen"),
            self.text(
                Field::User,
                "User name",
                "Small letters, digits, hyphens and underscores",
            ),
            Entry::switch(
                Field::Same,
                "Log in with the disk password",
                self.same,
                "One password to remember. Two are safer",
            ),
        ];
        if !self.same {
            rows.push(self.hidden(
                Field::Secret,
                "Password",
                "At least 12 characters, with a capital letter and a sign such as #",
            ));
            rows.push(self.hidden(Field::Again, "Again", "The same once more"));
        }
        rows.push(self.text(
            Field::Host,
            "Computer's name",
            "For the network: small letters, digits and hyphens",
        ));
        rows.extend([Row::Gap, self.onward()]);
        rows
    }

    fn time(&self) -> Vec<Row> {
        vec![
            words("The clock follows it. You can change it later, in Settings."),
            Row::Gap,
            self.pick_one(
                Field::Zone,
                "Time zone",
                "Type a city or a country to find it",
            ),
            Row::Gap,
            self.onward(),
        ]
    }

    fn given(&self) -> Vec<Row> {
        let wishes = self.wishes();
        let user = &wishes.user;
        let you = match (wishes.name.trim(), self.same) {
            ("", false) => t("Logs in as %s", &[user]),
            ("", true) => t("Logs in as %s, with the disk password", &[user]),
            (name, false) => t("%s, logs in as %s", &[&name, user]),
            (name, true) => t("%s, logs in as %s, with the disk password", &[&name, user]),
        };
        let key = match wishes.key {
            true => t("Shown once when the install ends", &[]),
            false => t("None", &[]),
        };
        let lists = &self.lists;
        let disk = self
            .picked()
            .map_or(String::new(), |disk| disk.words.clone());
        let keyboard = label(&lists.layouts, &wishes.keyboard);
        let rows = [
            ("Disk", disk, Page::Disk),
            ("Recovery key", key, Page::Lock),
            ("You", you, Page::You),
            ("Computer's name", wishes.host.clone(), Page::You),
            ("Time zone", label(&lists.zones, &wishes.zone), Page::Time),
            ("Keyboard", keyboard, Page::Welcome),
            (
                "Language",
                label(&lists.languages, &wishes.locale),
                Page::Welcome,
            ),
        ];
        let row = |(name, value, page): (&str, String, Page)| {
            Row::Button(Button::new(Act::Open(page), name, "Change it").value(&value))
        };
        rows.into_iter().map(row).collect()
    }

    fn graphics(&self, report: &Report) -> Vec<Row> {
        let graphics = &report.graphics;
        let cards = match graphics.cards.is_empty() {
            true => t("None found", &[]),
            false => graphics.cards.join(", "),
        };
        let mut rows = vec![fact("Graphics", &cards), fact("Driver", &graphics.words)];
        if graphics.free_offered {
            rows.push(Entry::switch(
                Field::Free,
                "Open-source driver",
                self.wishes().free_driver,
                "Slower, above all in games, but it comes ready-made. You can change it later in Settings",
            ));
        }
        rows
    }

    fn review(&self) -> Vec<Row> {
        let mut rows = self.given();
        let name = self.disk_name();
        if let Some(report) = &self.report {
            rows.extend(self.graphics(report));
            rows.push(Row::Gap);
            for refusal in &report.refusals {
                rows.push(Row::Mark(Status::Fail, refusal.words.clone()));
            }
            if let Some(erases) = &report.erases {
                rows.push(Row::Mark(Status::Warn, erases.words.clone()));
                let parts = erases.partitions.iter();
                rows.extend(parts.map(|part| Row::Words(format!("  {}", part.words))));
            }
        }
        let looks = self
            .looking
            .then(|| looking("Looking at the disk once more"));
        let looks = looks.into_iter().flatten();
        if name.is_empty() {
            rows.extend(looks);
            return rows;
        }
        let ask = t("Type %s to go on", &[&name]);
        let shown = match name.contains('0') {
            true => "The disk's name, as it's shown here. The 0 is a zero",
            false => "The disk's name, as it's shown here",
        };
        let off = self.wrong(Page::Review).map(|wrong| wrong.words);
        let long = match self.builds() {
            true => {
                "It starts at once, and takes ten minutes or more, since NVIDIA's driver is built too"
            }
            false => "It starts at once, and takes a few minutes",
        };
        let install = Button {
            label: t("Erase %s and install", &[&name]),
            ..Button::new(Act::Install, "", long)
        };
        rows.extend([
            Row::Gap,
            Entry::row(Field::Typed, Kind::Text, &ask, &self.typed, shown),
            Row::Button(install.off(off)),
        ]);
        rows.extend(looks);
        rows
    }
}
