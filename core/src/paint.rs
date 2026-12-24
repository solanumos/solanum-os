use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Value, json};
use solanum_common::events::Kind;
use solanum_common::theme::{Colour, Theme};
use solanum_common::words::t;

use crate::burst;
use crate::disk::ran;
use crate::grub::{self, Before, Fresh, Grub};
use crate::kernels;
use crate::letters::Face;
use crate::luks::{Command, Input};
use crate::places::Places;
use crate::question;
use crate::runs::{Runs, Talks};
use crate::{bootimage, images};

pub const PAIR: &str = "(?:background|foreground|accent|muted)=#[0-9A-Fa-f]{6}";
const NAMES: [&str; 4] = ["background", "foreground", "accent", "muted"];
const READABLE: f64 = 4.5;
const LOGO: usize = 4;
const SELECTED: usize = 8;
const BAR: usize = 4;
const SPLASH: &str = "solanum.script";
const STRIPS: [(&str, usize); 2] = [("burst-4.png", 4), ("burst-8.png", 8)];
const SHEETS: [(&str, usize); 2] = [("words-1.png", 1), ("words-2.png", 2)];
const MENU: &str = "theme.txt";
const THEMED: &str = "/themes/solanum/theme.txt";
const LETTERS: &str = "0x20-0x7E,0xA0-0x52F,0x2000-0x206F,0x2190-0x21FF,0x2500-0x259F";
const CODE: &str = "JetBrains Mono";
const BODY: &str = "IBM Plex Sans";
const PLAIN: &str = "0x20-0x7E,0x2026-0x2026";
const FONTS: [(&str, &str, &str); 3] = [
    ("jetbrains-16.pf2", CODE, "16"),
    ("plex-18.pf2", BODY, "18"),
    ("plex-20.pf2", BODY, "20"),
];
const OURS: &str = "solanum";
const PIECES: [&str; 15] = [
    "plymouthd",
    "plymouthd.conf",
    "solanum.plymouth",
    "script.so",
    "label-freetype.so",
    "text.so",
    "details.so",
    "drm.so",
    "frame-buffer.so",
    "Plymouth-monospace.ttf",
    SPLASH,
    STRIPS[0].0,
    STRIPS[1].0,
    SHEETS[0].0,
    SHEETS[1].0,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colours {
    pub background: Colour,
    pub foreground: Colour,
    pub accent: Colour,
    pub muted: Colour,
}

pub struct Paint<'a> {
    pub places: &'a Places,
    pub runs: &'a mut dyn Runs,
    pub talks: &'a mut dyn Talks,
}

impl Default for Colours {
    fn default() -> Colours {
        Colours::of(&Theme::default())
    }
}

impl Colours {
    fn new([background, foreground, accent, muted]: [Colour; 4]) -> Colours {
        let seen = |colour: Colour| colour.readable(background, READABLE);
        Colours {
            background,
            foreground: seen(foreground),
            accent: seen(accent),
            muted: seen(muted),
        }
    }

    pub fn of(theme: &Theme) -> Colours {
        Colours::new(NAMES.map(|name| theme.colour(name)))
    }

    pub fn read(pairs: &[String]) -> Result<Colours, String> {
        let named = |name: &str| {
            let mut found = pairs.iter().filter_map(|pair| pair.split_once('='));
            found
                .find(|(each, _)| *each == name)
                .map(|(_, value)| value)
        };
        let mut colours = [Colour::BLACK; 4];
        for (colour, name) in colours.iter_mut().zip(NAMES) {
            let value = named(name).unwrap_or_default();
            *colour = Colour::parse(value)
                .ok_or_else(|| t("%s needs a colour like #RRGGBB", &[&name]))?;
        }
        match pairs.len() == NAMES.len() {
            true => Ok(Colours::new(colours)),
            false => Err(t("Each of the four colours is given once", &[])),
        }
    }

    pub fn pairs(&self) -> Vec<String> {
        let colours = [self.background, self.foreground, self.accent, self.muted];
        let pair = |(name, colour): (&str, Colour)| format!("{name}={colour}");
        NAMES.into_iter().zip(colours).map(pair).collect()
    }

    fn theme(&self) -> Result<Theme, String> {
        let line = |pair: String| pair.replacen('=', " = \"", 1) + "\"\n";
        let text: String = self.pairs().into_iter().map(line).collect();
        Theme::parse(&text).map_err(|error| error.to_string())
    }
}

pub fn missing(places: &Places) -> Option<String> {
    (!places.splash_theme().is_file()).then(|| {
        let words =
            "The boot menu and the splash aren't Solanum's here: they come with the package %s";
        t(words, &[&"solanum-system"])
    })
}

pub fn chosen(places: &Places) -> Option<Colours> {
    let text = kernels::text(&places.boot_colours())?;
    let pairs: Vec<String> = text.lines().map(str::to_string).collect();
    Colours::read(&pairs).ok()
}

fn filled(places: &Places, colours: &Colours, name: &str) -> Result<Vec<u8>, String> {
    let place = places.boot_templates().join(name);
    let failed = |why: &dyn std::fmt::Display| t("Can't read %s: %s", &[&place.display(), why]);
    let text = fs::read_to_string(&place).map_err(|error| failed(&error))?;
    let filled = colours.theme()?.fill(&text);
    filled.map(String::into_bytes).map_err(|why| failed(&why))
}

fn face(places: &Places, runs: &mut dyn Runs) -> Option<Face> {
    let size = question::FACE.to_string();
    let options = ["--no-hinting", "-n", BODY, "-r", PLAIN, "-s", &size];
    let fresh = places.grub_theme().join("words.new");
    let data = font(runs, &options, &places.body_font(), &fresh).ok()?;
    Face::read(&data)
}

fn splash(places: &Places, runs: &mut dyn Runs, colours: &Colours) -> Result<Vec<Fresh>, String> {
    let folder = places.splash();
    let script = filled(places, colours, SPLASH)?;
    let mut files = vec![(folder.join(SPLASH), Some(script))];
    for (name, scale) in STRIPS {
        let strip = burst::strip(scale, colours.accent)?;
        files.push((folder.join(name), Some(strip)));
    }
    let face = face(places, runs);
    for (name, scale) in SHEETS {
        let sheet = question::sheet(scale, colours, face.as_ref())?;
        files.push((folder.join(name), Some(sheet)));
    }
    Ok(files)
}

fn menu(places: &Places, colours: &Colours) -> Result<Vec<Fresh>, String> {
    let files = [
        (MENU, filled(places, colours, MENU)?),
        ("burst.png", burst::still(LOGO, colours.accent)?),
        ("select_c.png", burst::square(SELECTED, colours.accent)?),
        ("thumb_c.png", burst::square(BAR, colours.muted)?),
        ("track_c.png", burst::clear(BAR)?),
    ];
    let folder = places.grub_theme();
    let file = |(name, data): (&str, Vec<u8>)| (folder.join(name), Some(data));
    Ok(files.map(file).to_vec())
}

fn differs((file, data): &Fresh) -> bool {
    fs::read(file).ok() != *data
}

fn font(
    runs: &mut dyn Runs,
    options: &[&str],
    from: &Path,
    fresh: &Path,
) -> Result<Vec<u8>, String> {
    let folder = fresh.parent().unwrap_or(fresh);
    let failed = |error: io::Error| t("Can't write %s: %s", &[&folder.display(), &error]);
    fs::create_dir_all(folder).map_err(failed)?;
    let path = |path: &Path| path.to_string_lossy().into_owned();
    let mut args: Vec<String> = options.iter().map(|option| option.to_string()).collect();
    args.extend(["-o".to_string(), path(fresh), path(from)]);
    let command = Command {
        program: "grub-mkfont",
        args,
        input: Input::Nothing,
    };
    let made = ran(runs, &command, &[]).and_then(|_| fs::read(fresh).map_err(failed));
    let _ = fs::remove_file(fresh);
    made
}

fn fonts(places: &Places, runs: &mut dyn Runs, again: bool) -> Result<Vec<Fresh>, String> {
    let mut made = Vec::new();
    for (file, name, size) in FONTS {
        let place = places.grub_theme().join(file);
        if !again && place.is_file() {
            continue;
        }
        let from = match name {
            CODE => places.code_font(),
            _ => places.menu_font(),
        };
        let options = ["-n", name, "-r", LETTERS, "-s", size];
        let data = font(runs, &options, &from, &place.with_extension("new"))?;
        made.push((place, Some(data)));
    }
    Ok(made)
}

fn put(files: &[Fresh]) -> Result<(), String> {
    for (file, data) in files.iter().filter(|fresh| differs(fresh)) {
        let folder = file.parent().unwrap_or(file);
        let data = data.as_deref().unwrap_or_default();
        fs::create_dir_all(folder)
            .and_then(|()| solanum_common::fs::install(file, data, 0o644))
            .map_err(|error| t("Can't write %s: %s", &[&file.display(), &error]))?;
    }
    Ok(())
}

pub fn afresh(places: &Places, runs: &mut dyn Runs) -> Result<(), String> {
    let colours = chosen(places).unwrap_or_default();
    put(&splash(places, runs, &colours)?)?;
    put(&fonts(places, runs, true)?)?;
    put(&menu(places, &colours)?)
}

fn named(text: &str) -> String {
    let theme = |line: &str| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "Theme").then(|| value.trim().to_string())
    };
    text.lines().find_map(theme).unwrap_or_default()
}

fn plymouth(places: &Places) -> String {
    named(&kernels::text(&places.plymouth_settings()).unwrap_or_default())
}

pub fn pieces(places: &Places) -> &'static [&'static str] {
    asked(&kernels::text(&places.plymouth_settings()).unwrap_or_default())
}

pub fn asked(settings: &str) -> &'static [&'static str] {
    match named(settings) == OURS {
        true => &PIECES,
        false => &[],
    }
}

fn older(places: &Places, release: &str) -> bool {
    let changed = |file: &Path| file.metadata().and_then(|info| info.modified()).ok();
    let image = changed(&bootimage::path(&places.boot(), release));
    let script = changed(&places.splash().join(SPLASH));
    image
        .zip(script)
        .is_none_or(|(image, script)| image < script)
}

impl Paint<'_> {
    fn grub(&mut self) -> Grub<'_> {
        Grub {
            places: self.places,
            runs: self.runs,
        }
    }

    fn image(&mut self, release: &str) -> Result<(), String> {
        let words = t("Building the boot image for %s", &[&release]);
        self.talks.say(Kind::Busy, &words);
        let needs = images::needs(self.places, release)?;
        if let Some(note) = images::build(self.places, self.runs, &needs)? {
            self.talks.say(Kind::Warn, &note);
        }
        Ok(())
    }

    fn painted(&mut self, fresh: &[Fresh], ours: bool) -> Result<(Before, bool), String> {
        let mut all = fonts(self.places, self.runs, false)?;
        all.extend_from_slice(fresh);
        let mut themed = false;
        let before = self.grub().written(&all, |menu| {
            themed = menu.contains(THEMED);
            let neither =
                "Neither GRUB's menu nor the splash has Solanum's theme, so nothing changes";
            match themed || ours {
                true => Ok(()),
                false => Err(t(neither, &[])),
            }
        })?;
        Ok((before, themed))
    }

    pub fn change(&mut self, colours: Option<Colours>, release: &str) -> Result<(), String> {
        let gone = missing(self.places).or_else(|| grub::missing(self.places));
        if let Some(why) = gone {
            return Err(why);
        }
        self.runs.without_apt()?;
        let paint = colours.unwrap_or_default();
        let mut splash = splash(self.places, self.runs, &paint)?;
        splash.retain(differs);
        let old = !splash.is_empty() || older(self.places, release);
        let text = colours.map(|colours| colours.pairs().join("\n") + "\n");
        let mut fresh = menu(self.places, &paint)?;
        fresh.push((self.places.boot_colours(), text.map(String::into_bytes)));
        fresh.retain(differs);
        fresh.extend(splash);
        if fresh.is_empty() && !old && self.grub().menu().contains(THEMED) {
            let words = t("The start has these colours already", &[]);
            self.talks.say(Kind::Skip, &words);
            return Ok(());
        }
        let ours = plymouth(self.places) == OURS;
        let words = t("Painting the boot menu and the splash", &[]);
        self.talks.say(Kind::Busy, &words);
        let (before, themed) = self.painted(&fresh, ours)?;
        if ours && old {
            if let Err(why) = self.image(release) {
                return Err(match self.grub().put_back(&before) {
                    Ok(()) => why,
                    Err(left) => format!("{why}. {left}"),
                });
            }
        }
        self.said(colours.is_some(), themed, ours);
        Ok(())
    }

    fn said(&mut self, yours: bool, themed: bool, ours: bool) {
        let colours = match yours {
            true => t("your theme's colours", &[]),
            false => t("Solanum's own colours", &[]),
        };
        let done = match (themed, ours) {
            (true, true) => "The boot menu and the splash have %s from the next start",
            (true, false) => "The boot menu has %s from the next start",
            (false, _) => "The splash has %s from the next start",
        };
        self.talks.say(Kind::Ok, &t(done, &[&colours]));
        if !themed {
            let words = "GRUB's menu keeps its look: /etc/default/grub or a file in /etc/default/grub.d names another theme, or plain text";
            self.talks.say(Kind::Note, &t(words, &[]));
        }
        if !ours {
            let words =
                "The splash keeps its look: /etc/plymouth/plymouthd.conf names another theme";
            self.talks.say(Kind::Note, &t(words, &[]));
        }
    }
}

pub fn line(places: &Places, theme: &Theme) -> Option<String> {
    if missing(places).is_some() {
        return None;
    }
    let words = match chosen(places).map(|colours| colours == Colours::of(theme)) {
        None => "The boot menu and the splash have Solanum's own colours",
        Some(true) => "The boot menu and the splash have your theme's colours",
        Some(false) => {
            "The boot menu and the splash have the colours of a theme you had before: solanum-boot theme on takes those of the one you have now"
        }
    };
    Some(t(words, &[]))
}

pub fn json(places: &Places, theme: &Theme) -> Value {
    let chosen = chosen(places);
    let same = chosen.is_some_and(|colours| colours == Colours::of(theme));
    json!({
        "on": chosen.is_some(),
        "same": same,
        "why": missing(places).unwrap_or_default(),
    })
}
