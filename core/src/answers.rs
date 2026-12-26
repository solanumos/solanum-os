use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use solanum_common::words::t;

use crate::choices::{self, LANGUAGES};
use crate::keyboards;

const LONGEST_USER: usize = 32;
const LONGEST_HOST: usize = 63;
const STRONG: usize = 12;
const ACCOUNTS: [&str; 2] = ["/etc/passwd", "/etc/group"];
const ZONES: &str = "/usr/share/zoneinfo";
const TAKEN: [&str; 22] = [
    "root",
    "daemon",
    "bin",
    "sys",
    "sync",
    "games",
    "man",
    "lp",
    "mail",
    "news",
    "uucp",
    "proxy",
    "www-data",
    "backup",
    "list",
    "irc",
    "nobody",
    "systemd-network",
    "messagebus",
    "sddm",
    "polkitd",
    "installer",
];

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Wishes {
    pub disk: String,
    pub disk_id: String,
    pub user: String,
    pub name: String,
    pub host: String,
    pub zone: String,
    pub keyboard: String,
    pub locale: String,
    #[serde(rename = "recovery_key")]
    pub key: bool,
    pub free_driver: bool,
}

#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Answers {
    pub password: String,
    pub secret: String,
    #[serde(flatten)]
    pub wishes: Wishes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Disk,
    Password,
    Twice,
    Secret,
    Again,
    User,
    Name,
    Host,
    Zone,
    Keyboard,
    Locale,
    Key,
    Free,
    Same,
    Typed,
    Back,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub field: Field,
    pub words: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Weakness {
    Breaks,
    Short,
    Capital,
    Sign,
}

struct Shapes {
    user: Regex,
    host: Regex,
    zone: Regex,
    locale: Regex,
    capital: Regex,
    sign: Regex,
}

fn shapes() -> Option<&'static Shapes> {
    static SHAPES: OnceLock<Option<Shapes>> = OnceLock::new();
    SHAPES
        .get_or_init(|| {
            Some(Shapes {
                user: Regex::new("^[a-z][a-z0-9_-]{0,31}$").ok()?,
                host: Regex::new("^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$").ok()?,
                zone: Regex::new("^[A-Za-z_]+(/[A-Za-z0-9_+-]+)*$").ok()?,
                locale: Regex::new("^[a-z]{2,3}_[A-Z]{2}\\.UTF-8$").ok()?,
                capital: Regex::new("\\p{Lu}").ok()?,
                sign: Regex::new("[\\p{P}\\p{S}]").ok()?,
            })
        })
        .as_ref()
}

fn fits(shape: impl Fn(&Shapes) -> &Regex, text: &str) -> bool {
    shapes().is_some_and(|shapes| shape(shapes).is_match(text))
}

fn fault(field: Field, words: &str) -> Option<Fault> {
    Some(Fault {
        field,
        words: words.to_string(),
    })
}

fn breaks(text: &str) -> bool {
    text.chars().any(char::is_control)
}

fn weakness(password: &str) -> Option<Weakness> {
    if breaks(password) {
        return Some(Weakness::Breaks);
    }
    if password.chars().count() < STRONG {
        return Some(Weakness::Short);
    }
    if !fits(|shapes| &shapes.capital, password) {
        return Some(Weakness::Capital);
    }
    (!fits(|shapes| &shapes.sign, password)).then_some(Weakness::Sign)
}

fn weak(weakness: Weakness, disk: bool) -> String {
    let words = match (weakness, disk) {
        (Weakness::Breaks, true) => "The disk password can't have a tab or a line break in it",
        (Weakness::Short, true) => "The disk password needs at least %d characters",
        (Weakness::Capital, true) => "The disk password needs a capital letter",
        (Weakness::Sign, true) => "The disk password needs a sign, such as ! or #",
        (Weakness::Breaks, false) => "The password can't have a tab or a line break in it",
        (Weakness::Short, false) => "The password needs at least %d characters",
        (Weakness::Capital, false) => "The password needs a capital letter",
        (Weakness::Sign, false) => "The password needs a sign, such as ! or #",
    };
    t(words, &[&STRONG])
}

fn typable(text: &str) -> bool {
    text.chars().all(|letter| (' '..='~').contains(&letter))
}

fn known(name: &str) -> bool {
    ACCOUNTS.iter().any(|path| {
        let text = fs::read_to_string(path).unwrap_or_default();
        text.lines()
            .any(|line| line.split(':').next() == Some(name))
    })
}

pub fn lock_fault(password: &str, twice: &str) -> Option<Fault> {
    if password.is_empty() {
        return fault(Field::Password, &t("Type a disk password", &[]));
    }
    if let Some(weakness) = weakness(password) {
        return fault(Field::Password, &weak(weakness, true));
    }
    if !typable(password) {
        let only = "Only English letters, digits and signs: the boot prompt may misread others";
        return fault(Field::Password, &t(only, &[]));
    }
    if password != twice {
        let differ = "The two disk passwords differ: type the second again";
        return fault(Field::Twice, &t(differ, &[]));
    }
    None
}

pub fn user_fault(user: &str) -> Option<Fault> {
    if user.is_empty() {
        return fault(Field::User, &t("Type a user name for logging in", &[]));
    }
    if user.chars().count() > LONGEST_USER {
        let long = "The user name can be %d characters at most";
        return fault(Field::User, &t(long, &[&LONGEST_USER]));
    }
    if !fits(|shapes| &shapes.user, user) {
        let shape =
            "A user name starts with a small letter, and holds small letters, digits, - and _";
        return fault(Field::User, &t(shape, &[]));
    }
    if TAKEN.contains(&user) || known(user) {
        let taken =
            "The system has an account or a group called %s already, so pick another user name";
        return fault(Field::User, &t(taken, &[&user]));
    }
    None
}

pub fn name_fault(name: &str) -> Option<Fault> {
    if breaks(name) {
        let breaking = "The full name can't have a tab or a line break in it";
        return fault(Field::Name, &t(breaking, &[]));
    }
    if name.contains([':', ',']) {
        let odd = "The full name can't have : or , in it";
        return fault(Field::Name, &t(odd, &[]));
    }
    None
}

pub fn host_fault(host: &str) -> Option<Fault> {
    if host.chars().count() > LONGEST_HOST {
        let long = "The computer's name can be %d characters at most";
        return fault(Field::Host, &t(long, &[&LONGEST_HOST]));
    }
    if host.starts_with('-') || host.ends_with('-') {
        let ends = "The computer's name can't start or end with -";
        return fault(Field::Host, &t(ends, &[]));
    }
    if !fits(|shapes| &shapes.host, host) {
        let shape = "A computer's name holds only small letters, digits and -";
        return fault(Field::Host, &t(shape, &[]));
    }
    None
}

fn secret_fault(secret: &str) -> Option<Fault> {
    fault(Field::Secret, &weak(weakness(secret)?, false))
}

fn login_fault(answers: &Answers, again: &str) -> Option<Fault> {
    if answers.secret.is_empty() {
        return fault(Field::Secret, &t("Type a password for logging in", &[]));
    }
    if let Some(weak) = secret_fault(&answers.secret) {
        return Some(weak);
    }
    if answers.secret != again {
        let differ = "The two passwords differ: type the second again";
        return fault(Field::Again, &t(differ, &[]));
    }
    None
}

pub fn you_fault(answers: &Answers, again: &str) -> Option<Fault> {
    let wishes = &answers.wishes;
    name_fault(&wishes.name)
        .or_else(|| user_fault(&wishes.user))
        .or_else(|| login_fault(answers, again))
        .or_else(|| host_fault(&wishes.host))
}

pub fn time_fault(zone: &str) -> Option<Fault> {
    if zone.is_empty() {
        return fault(Field::Zone, &t("Choose your time zone first", &[]));
    }
    let there = fits(|shapes| &shapes.zone, zone) && Path::new(ZONES).join(zone).is_file();
    let none = t("There's no time zone %s", &[&zone]);
    (!there).then_some(Fault {
        field: Field::Zone,
        words: none,
    })
}

pub fn keyboard_fault(id: &str) -> Option<Fault> {
    if id.is_empty() {
        return fault(Field::Keyboard, &t("Pick a keyboard layout first", &[]));
    }
    if let Some(layout) = keyboards::unknown(id) {
        let none = "There's no keyboard layout %s";
        return fault(Field::Keyboard, &t(none, &[&layout]));
    }
    if let Some(layout) = keyboards::twice(id) {
        let twice = "The keyboard layout %s is there twice";
        return fault(Field::Keyboard, &t(twice, &[&layout]));
    }
    if id.split(',').count() > keyboards::MOST {
        let many = "A keyboard takes %d layouts at most";
        return fault(Field::Keyboard, &t(many, &[&keyboards::MOST]));
    }
    None
}

pub fn locale_fault(locale: &str) -> Option<Fault> {
    if !fits(|shapes| &shapes.locale, locale) {
        let shape = "The language isn't one like en_US.UTF-8";
        return fault(Field::Locale, &t(shape, &[]));
    }
    let list = fs::read_to_string(LANGUAGES).ok()?;
    if choices::locales(&list).contains(locale) {
        return None;
    }
    fault(Field::Locale, &t("There's no language %s", &[&locale]))
}

impl Default for Wishes {
    fn default() -> Wishes {
        Wishes {
            disk: String::new(),
            disk_id: String::new(),
            user: String::new(),
            name: String::new(),
            host: String::new(),
            zone: String::new(),
            keyboard: String::new(),
            locale: String::new(),
            key: true,
            free_driver: false,
        }
    }
}

impl Wishes {
    fn disk_fault(&self) -> Option<Fault> {
        match self.disk.starts_with("/dev/") {
            true => None,
            false => fault(Field::Disk, &t("Pick a disk first", &[])),
        }
    }

    pub fn faults(&self) -> Vec<Fault> {
        let all = [
            self.disk_fault(),
            user_fault(&self.user),
            name_fault(&self.name),
            host_fault(&self.host),
            time_fault(&self.zone),
            keyboard_fault(&self.keyboard),
            locale_fault(&self.locale),
        ];
        all.into_iter().flatten().collect()
    }
}

impl Answers {
    fn passwords_fault(&self) -> Option<Fault> {
        let missing = match (self.password.is_empty(), self.secret.is_empty()) {
            (true, _) => Some(Field::Password),
            (false, true) => Some(Field::Secret),
            (false, false) => None,
        };
        if let Some(field) = missing {
            return fault(field, &t("A password is missing", &[]));
        }
        lock_fault(&self.password, &self.password).or_else(|| secret_fault(&self.secret))
    }

    pub fn fault(&self) -> Option<Fault> {
        let passwords = self.passwords_fault();
        passwords.or_else(|| self.wishes.faults().into_iter().next())
    }
}

impl Field {
    pub fn word(self) -> &'static str {
        match self {
            Field::Disk => "disk",
            Field::Password => "password",
            Field::Twice => "twice",
            Field::Secret => "secret",
            Field::Again => "again",
            Field::User => "user",
            Field::Name => "name",
            Field::Host => "host",
            Field::Zone => "zone",
            Field::Keyboard => "keyboard",
            Field::Locale => "locale",
            Field::Key => "recovery_key",
            Field::Free => "free_driver",
            Field::Same => "same",
            Field::Typed => "typed",
            Field::Back => "back",
        }
    }
}
