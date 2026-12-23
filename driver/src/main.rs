use std::env;
use std::process::ExitCode;

use os_core::graphics::Graphics;
use os_core::places::Places;
use os_core::tool::{self, Asked};
use serde_json::Value;
use solanum_common::words::{self, t};

fn usage() -> ExitCode {
    eprintln!(
        "{}",
        t(
            "usage: solanum-driver [status [--json] | nvidia [--events] | nouveau [--events]]",
            &[]
        )
    );
    ExitCode::from(2)
}

fn show(json: bool) -> ExitCode {
    let shown = Graphics::read(&Places::default()).json();
    if json {
        println!("{shown}");
        return ExitCode::SUCCESS;
    }
    let word = |item: &Value, name: &str| item[name].as_str().unwrap_or_default().to_string();
    let drivers = shown["drivers"].as_array().into_iter().flatten();
    let cards = shown["cards"].as_array().into_iter().flatten();
    for card in cards.filter_map(Value::as_str) {
        println!("{card}");
    }
    let mut none = true;
    for driver in drivers {
        none = false;
        let marks = Some(word(driver, "marks")).filter(|marks| !marks.is_empty());
        let marks = marks.map_or_else(String::new, |marks| format!(" ({marks})"));
        println!("  {}{marks}", word(driver, "label"));
        println!("    {}", word(driver, "detail"));
    }
    if none {
        let words = "None of them is NVIDIA's, so there's nothing to choose: their drivers come with the system.";
        println!("{}", t(words, &[]));
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    words::start("solanum-os");
    let asked = match Asked::read("solanum-driver", env::args().skip(1)) {
        Ok(asked) => asked,
        Err(why) => {
            eprintln!("{why}");
            return usage();
        }
    };
    let done = match asked.words().as_slice() {
        [] | ["status"] if !asked.events => return show(asked.json),
        [driver @ ("nvidia" | "nouveau")] if !asked.json => {
            tool::run("driver", &[driver], asked.events, tool::silent)
        }
        _ => return usage(),
    };
    done.unwrap_or_else(|why| tool::fail(&why, asked.events))
}
