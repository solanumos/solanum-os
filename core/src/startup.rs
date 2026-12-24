use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};
use solanum_common::events::Kind;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::grub::{self, Grub};
use crate::images;
use crate::kernels;
use crate::keymap;
use crate::modules;
use crate::options::{self, NO_SPLASH, SPLASH};
use crate::places::Places;
use crate::runs::{Runs, Talks};

pub const OWN: &str = "solanum-boot.cfg";
pub const LONGEST: u32 = 30;
const HIDDEN: &str = "hidden";
const SHOWN: &str = "menu";
const HIDDEN_FOR: u32 = 3;
const SHOWN_FOR: u32 = 5;
const MOST: usize = 1000;
const STYLE: &str = "GRUB_TIMEOUT_STYLE=";
const SECONDS: &str = "GRUB_TIMEOUT=";
const WORDS: &str = "GRUB_CMDLINE_LINUX_DEFAULT=\"$GRUB_CMDLINE_LINUX_DEFAULT ";
const NAME: &str = "grub-mkconfig";
const READS: &str = r#"
unset GRUB_TIMEOUT GRUB_TIMEOUT_STYLE GRUB_HIDDEN_TIMEOUT GRUB_CMDLINE_LINUX GRUB_CMDLINE_LINUX_DEFAULT
GRUB_DISABLE_OS_PROBER=true
{
  if [ -e "$1" ]; then
    . "$1"
  fi
  if cd "$2" 2>/dev/null; then
    for file in *.cfg; do
      if [ -e "$file" ]; then
        . "./$file"
      fi
    done
  fi
} >/dev/null
printf '%s\0' "$GRUB_TIMEOUT_STYLE" "$GRUB_TIMEOUT" "$GRUB_HIDDEN_TIMEOUT" "$GRUB_CMDLINE_LINUX $GRUB_CMDLINE_LINUX_DEFAULT"
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Menu {
    pub shown: bool,
    pub seconds: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    pub menu: Option<Menu>,
    pub splash: Option<bool>,
    pub options: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Now {
    pub shown: bool,
    pub seconds: i64,
    pub words: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub now: Now,
    pub choices: Choices,
    pub fault: Option<String>,
    pub waits: bool,
    pub plymouth: bool,
}

pub struct Boot<'a> {
    pub places: &'a Places,
    pub runs: &'a mut dyn Runs,
    pub talks: &'a mut dyn Talks,
}

fn style(shown: bool) -> &'static str {
    match shown {
        true => SHOWN,
        false => HIDDEN,
    }
}

fn usual(shown: bool) -> u32 {
    match shown {
        true => SHOWN_FOR,
        false => HIDDEN_FOR,
    }
}

impl Choices {
    fn words(&self) -> Vec<&str> {
        let splash = self.splash.map(|on| if on { SPLASH } else { NO_SPLASH });
        let options = self.options.iter().map(String::as_str);
        splash.into_iter().chain(options).collect()
    }

    pub fn text(&self) -> Option<String> {
        let mut text = String::new();
        if let Some(menu) = &self.menu {
            let style = style(menu.shown);
            text += &format!("{STYLE}{style}\n{SECONDS}{}\n", menu.seconds);
        }
        let words = self.words();
        if !words.is_empty() {
            text += &format!("{WORDS}{}\"\n", words.join(" "));
        }
        Some(text).filter(|text| !text.is_empty())
    }

    fn settled(mut self) -> Result<Choices, String> {
        self.options.sort_by_key(|word| !options::serial(word));
        if self.options.join(" ").len() > MOST {
            return Err(t("That's more than the kernel's line has room for", &[]));
        }
        if !options::seen(&self.options) {
            let words = "A serial console needs console=tty0 beside it, or the disk password would be asked for there and not on the screen";
            return Err(t(words, &[]));
        }
        Ok(self)
    }

    pub fn with(&self, words: &[String], needed: &BTreeSet<String>) -> Result<Choices, String> {
        let mut choices = self.clone();
        for word in words {
            if let Some(why) = options::fault(word, needed) {
                return Err(why);
            }
            if !choices.options.contains(word) {
                choices.options.push(word.clone());
            }
        }
        choices.settled()
    }

    pub fn without(&self, words: &[String]) -> Result<Choices, String> {
        if let Some(other) = words.iter().find(|word| !self.options.contains(word)) {
            let words = "%s isn't one you added. solanum-boot options list shows yours, and which come from GRUB's other settings";
            return Err(t(words, &[other]));
        }
        let mut choices = self.clone();
        choices.options.retain(|word| !words.contains(word));
        choices.settled()
    }

    fn line(&mut self, line: &str) -> Option<()> {
        if let Some(style) = line.strip_prefix(STYLE) {
            let (shown, seconds) = (style == SHOWN, 0);
            self.menu = Some(Menu { shown, seconds });
        } else if let Some(seconds) = line.strip_prefix(SECONDS) {
            self.menu.as_mut()?.seconds = seconds.parse().ok()?;
        } else {
            let words = line.strip_prefix(WORDS)?.strip_suffix('"')?;
            for word in words.split(' ') {
                match word {
                    SPLASH => self.splash = Some(true),
                    NO_SPLASH => self.splash = Some(false),
                    _ if options::shaped(word) => self.options.push(word.to_string()),
                    _ => return None,
                }
            }
        }
        Some(())
    }

    pub fn read(places: &Places) -> Result<Choices, String> {
        let file = places.more_grub_settings().join(OWN);
        let text = kernels::text(&file).unwrap_or_default();
        let mut choices = Choices::default();
        let known = text.lines().all(|line| choices.line(line).is_some());
        if known && choices.text().unwrap_or_default() == text {
            return Ok(choices);
        }
        Err(grub::by_another(&file, "solanum-boot"))
    }
}

impl Now {
    fn with(&self, old: &Choices, new: &Choices) -> Vec<String> {
        let mut words = self.words.clone();
        for word in old.words() {
            if let Some(at) = words.iter().position(|each| each == word) {
                words.remove(at);
            }
        }
        words.extend(new.words().into_iter().map(str::to_string));
        words
    }

    fn sourced(places: &Places) -> Result<String, String> {
        let (settings, more) = (places.grub_settings(), places.more_grub_settings());
        let path = |path: &Path| path.to_string_lossy().into_owned();
        let args = ["-c", READS, NAME, &path(&settings), &path(&more)];
        let failed = |why: &str| t("GRUB's settings can't be read: %s", &[&why]);
        let output = Limit::secs(20)
            .english()
            .capture("sh", &args)
            .map_err(|error| failed(&error.to_string()))?;
        match output.ok() {
            true => Ok(output.text()),
            false => Err(failed(&crate::disk::said(&output))),
        }
    }

    pub fn read(places: &Places) -> Result<Now, String> {
        let text = Now::sourced(places)?;
        let mut values = text.split('\0');
        let mut next = || values.next().unwrap_or_default().trim().to_string();
        let (style, seconds, older, words) = (next(), next(), next(), next());
        let seconds = seconds.parse().unwrap_or(i64::from(SHOWN_FOR));
        let (shown, seconds) = match (style.as_str(), older.as_str()) {
            ("", "" | "0") => (true, seconds),
            ("", older) => (false, older.parse().unwrap_or(seconds)),
            (style, _) => (style == SHOWN, seconds),
        };
        Ok(Now {
            shown,
            seconds,
            words: words.split_whitespace().map(str::to_string).collect(),
        })
    }
}

pub fn could_splash(places: &Places) -> bool {
    let with_it = || {
        let choices = Choices::read(places)?;
        let mut on = choices.clone();
        on.splash = Some(true);
        Ok::<_, String>(Now::read(places)?.with(&choices, &on))
    };
    places.plymouth().exists() && with_it().is_ok_and(|words| options::splash_types(&words))
}

fn newer(places: &Places) -> bool {
    let changed = |path: &Path| path.metadata().and_then(|info| info.modified()).ok();
    let Some(menu) = changed(&places.grub_menu()) else {
        return false;
    };
    let mut files = vec![places.grub_settings(), places.more_grub_settings()];
    let more = std::fs::read_dir(places.more_grub_settings());
    files.extend(more.into_iter().flatten().flatten().map(|file| file.path()));
    let times = files.iter().filter_map(|file| changed(file));
    times.max().is_some_and(|last| last > menu)
}

fn waits(seconds: i64) -> String {
    match seconds {
        ..0 => t("GRUB's menu shows until you choose", &[]),
        0 => t("GRUB's menu never shows: its wait is 0 seconds", &[]),
        _ => t(
            "GRUB's menu shows for %d seconds at each start",
            &[&seconds],
        ),
    }
}

fn said(shown: bool, seconds: i64) -> String {
    let press = "GRUB's menu is hidden: press Esc right after the computer's logo, within %d seconds, to see it";
    match shown || seconds <= 0 {
        true => waits(seconds),
        false => t(press, &[&seconds]),
    }
}

impl State {
    pub fn read(places: &Places) -> Result<State, String> {
        if let Some(why) = grub::missing(places) {
            return Err(why);
        }
        let read = Choices::read(places);
        Ok(State {
            now: Now::read(places)?,
            fault: read.as_ref().err().cloned(),
            choices: read.unwrap_or_default(),
            waits: newer(places),
            plymouth: places.plymouth().exists(),
        })
    }

    pub fn yours(self) -> Result<Choices, String> {
        self.fault.map_or(Ok(self.choices), Err)
    }

    pub fn splash(&self) -> bool {
        self.plymouth && options::splash(&self.now.words)
    }

    pub fn others(&self) -> Vec<String> {
        let ours = |word: &&String| !self.choices.options.contains(word);
        let known = |word: &str| [SPLASH, NO_SPLASH].contains(&word);
        let words = self.now.words.iter().filter(ours);
        words.filter(|word| !known(word)).cloned().collect()
    }

    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![said(self.now.shown, self.now.seconds)];
        lines.push(match (self.splash(), self.plymouth) {
            (true, _) => t("The splash is on", &[]),
            (false, true) => t("The splash is off: the start shows its messages", &[]),
            (false, false) => t("The splash is off: it needs the package plymouth", &[]),
        });
        lines.push(match (&self.fault, self.choices.options.is_empty()) {
            (Some(why), _) => why.clone(),
            (None, true) => t("You added no kernel options", &[]),
            (None, false) => {
                let yours = self.choices.options.join(" ");
                t("Your kernel options: %s", &[&yours])
            }
        });
        let others = self.others();
        if !others.is_empty() {
            let words = "Also there, from GRUB's other settings: %s";
            lines.push(t(words, &[&others.join(" ")]));
        }
        if self.waits {
            let words =
                "GRUB's settings are newer than its menu: they work once update-grub has run";
            lines.push(t(words, &[]));
        }
        lines
    }

    pub fn json(&self) -> Value {
        let word = |word: &String| json!({"word": word});
        let options: Vec<Value> = self.choices.options.iter().map(word).collect();
        let fault = self.fault.clone().unwrap_or_default();
        let why = match self.plymouth {
            true => fault.clone(),
            false => t("The splash needs the package %s", &[&"plymouth"]),
        };
        json!({
            "menu": {
                "shown": self.now.shown,
                "seconds": self.now.seconds,
                "yours": self.choices.menu.is_some(),
            },
            "splash": {"on": self.splash(), "why": why, "yours": self.choices.splash.is_some()},
            "options": options,
            "why": fault,
            "others": self.others(),
            "waits": self.waits,
        })
    }
}

fn listed(line: &[String], ours: &[String]) -> bool {
    let serial = ours.iter().any(|word| options::serial(word));
    ours.iter().all(|word| line.contains(word)) && (!serial || options::seen(line))
}

fn holds(menu: &str, right: impl Fn(&[String]) -> bool) -> Result<(), String> {
    let lines = grub::options(menu);
    match !lines.is_empty() && lines.iter().all(|line| right(line)) {
        true => Ok(()),
        false => Err(t(
            "GRUB's menu doesn't say so: a file in /etc/default/grub.d after %s says otherwise",
            &[&OWN],
        )),
    }
}

impl Boot<'_> {
    fn begun(&mut self) -> Result<Choices, String> {
        self.runs.without_apt()?;
        match grub::missing(self.places) {
            Some(why) => Err(why),
            None => Choices::read(self.places),
        }
    }

    fn image(&mut self, release: &str) -> Result<(), String> {
        let words = t("Building the boot image for %s", &[&release]);
        self.say(Kind::Busy, &words);
        let needs = images::needs(self.places, release)?;
        if let Some(note) = images::build(self.places, self.runs, &needs)? {
            self.say(Kind::Warn, &note);
        }
        Ok(())
    }

    fn typable(&mut self, choices: &Choices) -> Result<Option<String>, String> {
        let now = Now::read(self.places)?;
        let then = now.with(&Choices::read(self.places)?, choices);
        let splash = options::splash_types(&then);
        if splash == options::splash_types(&now.words) {
            return Ok(None);
        }
        let Some(release) = images::lacking(self.places, self.runs, splash)? else {
            return Ok(None);
        };
        if splash && !keymap::on_console(self.places, self.runs)? {
            return Ok(Some(release));
        }
        let built = self.image(&release);
        built.map_err(|why| images::stays(splash, &why))?;
        Ok(None)
    }

    fn grub(&mut self) -> Grub<'_> {
        Grub {
            places: self.places,
            runs: self.runs,
        }
    }

    fn written(
        &mut self,
        choices: &Choices,
        right: impl Fn(&str) -> Result<(), String>,
    ) -> Result<String, String> {
        let after = self.typable(choices)?;
        let file = self.places.more_grub_settings().join(OWN);
        let fresh = (file, choices.text().map(String::into_bytes));
        let before = self.grub().written(&[fresh], right)?;
        let menu = self.grub().menu();
        if let Some(Err(why)) = after.map(|release| self.image(&release)) {
            let why = images::stays(true, &why);
            return Err(match self.grub().put_back(&before) {
                Ok(()) => why,
                Err(left) => format!("{why}. {left}"),
            });
        }
        Ok(menu)
    }

    fn say(&mut self, kind: Kind, text: &str) {
        self.talks.say(kind, text);
    }

    pub fn menu(&mut self, shown: Option<bool>, seconds: Option<u32>) -> Result<(), String> {
        let mut choices = self.begun()?;
        let now = Now::read(self.places)?;
        let shown = shown.unwrap_or(now.shown);
        let kept = u32::try_from(now.seconds).ok();
        let kept = kept.filter(|kept| *kept != usual(now.shown) && (1..=LONGEST).contains(kept));
        let seconds = seconds.or(kept).unwrap_or(usual(shown));
        if !(1..=LONGEST).contains(&seconds) {
            return Err(t("The seconds go from 1 to %d", &[&LONGEST]));
        }
        choices.menu = Some(Menu { shown, seconds });
        let wanted = (style(shown).to_string(), i64::from(seconds));
        let other =
            "GRUB's menu still does otherwise: a file in /etc/default/grub.d after %s sets it";
        let menu = self.written(&choices, |menu| {
            match grub::timeout(menu).as_ref() == Some(&wanted) {
                true => Ok(()),
                false => Err(t(other, &[&OWN])),
            }
        })?;
        self.say(Kind::Ok, &said(shown, i64::from(seconds)));
        let others = grub::others(&menu);
        if !shown && !others.is_empty() {
            let words = "The menu is also where you choose %s";
            self.say(Kind::Note, &t(words, &[&others.join(", ")]));
        }
        Ok(())
    }

    pub fn splash(&mut self, on: bool) -> Result<(), String> {
        let mut choices = self.begun()?;
        if on && !self.places.plymouth().exists() {
            return Err(t("The splash needs the package %s", &[&"plymouth"]));
        }
        choices.splash = Some(on);
        self.written(&choices, |menu| {
            holds(menu, |line| match on {
                true => options::splash(line),
                false => line.iter().any(|word| word == NO_SPLASH),
            })
        })?;
        let done = match on {
            true => "The splash shows from the next start",
            false => "The start shows its messages in place of the splash, from the next start",
        };
        self.say(Kind::Ok, &t(done, &[]));
        Ok(())
    }

    pub fn add(&mut self, words: &[String]) -> Result<(), String> {
        let before = self.begun()?;
        let choices = before.with(words, &modules::needed(self.places))?;
        for (at, word) in words.iter().enumerate() {
            if before.options.contains(word) || words[..at].contains(word) {
                self.say(Kind::Skip, &t("%s is there already", &[word]));
            }
        }
        if choices == before {
            return Ok(());
        }
        let ours = &choices.options;
        self.written(&choices, |menu| holds(menu, |line| listed(line, ours)))?;
        let done = "From the next start, the kernel starts with %s";
        self.say(Kind::Ok, &t(done, &[&ours.join(" ")]));
        let way = "If the computer doesn't start with them: press Esc right after its logo, press e, take them off the line that begins with linux, and press Ctrl+X";
        self.say(Kind::Note, &t(way, &[]));
        if words.iter().any(|word| options::serial(word)) {
            let other = "Beside a serial console, the start shows its messages in place of the splash. plymouth.ignore-serial-consoles keeps the splash";
            self.say(Kind::Note, &t(other, &[]));
        }
        Ok(())
    }

    pub fn remove(&mut self, words: &[String]) -> Result<(), String> {
        let choices = self.begun()?.without(words)?;
        let ours = &choices.options;
        let menu = self.written(&choices, |menu| holds(menu, |line| listed(line, ours)))?;
        let lines = grub::options(&menu);
        for word in words {
            match lines.iter().any(|line| line.contains(word)) {
                true => {
                    let stays =
                        "%s is no longer yours, but another of GRUB's settings still adds it";
                    self.say(Kind::Warn, &t(stays, &[word]));
                }
                false => {
                    let done = "From the next start, the kernel starts without %s";
                    self.say(Kind::Ok, &t(done, &[word]));
                }
            }
        }
        Ok(())
    }
}
