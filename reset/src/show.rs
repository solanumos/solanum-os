use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use solanum_common::paths;
use solanum_common::words::t;

use crate::aside;
use crate::lists::Tool;
use crate::time;

const DEPTH: usize = 32;

fn files(path: &Path, depth: usize) -> u64 {
    let Ok(info) = path.symlink_metadata() else {
        return 0;
    };
    if !info.is_dir() || depth == 0 {
        return 1;
    }
    let entries = fs::read_dir(path).into_iter().flatten().flatten();
    entries.map(|entry| files(&entry.path(), depth - 1)).sum()
}

fn counted(paths: &[String], home: &Path) -> u64 {
    paths
        .iter()
        .map(|path| files(&home.join(path), DEPTH))
        .sum()
}

pub fn many(count: u64) -> String {
    match count {
        1 => t("1 file", &[]),
        _ => t("%d files", &[&count]),
    }
}

pub fn count(paths: &[String], home: &Path) -> String {
    many(counted(paths, home))
}

fn one(tool: &Tool) -> Value {
    let yours = tool.yours();
    let shown: Vec<String> = yours.iter().map(|path| format!("~/{path}")).collect();
    let count = counted(&yours, &paths::home());
    let detail = match shown.as_slice() {
        [] => t("Nothing of yours, so it's at its defaults", &[]),
        _ => format!("{}: {}", many(count), shown.join(", ")),
    };
    json!({
        "name": tool.name,
        "label": tool.label(),
        "detail": detail,
        "files": count,
        "paths": shown,
    })
}

fn undo() -> Value {
    aside::last().map_or(Value::Null, |kept| {
        let record = &kept.record;
        json!({
            "at": record.at,
            "when": time::when(record.at),
            "tools": record.tools,
            "folder": kept.folder.display().to_string(),
        })
    })
}

pub fn json(tools: &[Tool]) {
    let listed: Vec<Value> = tools.iter().map(one).collect();
    println!("{}", json!({"tools": listed, "undo": undo()}));
}

pub fn plain(tools: &[Tool]) {
    let wide = tools.iter().map(|tool| tool.name.len()).max().unwrap_or(0);
    for tool in tools {
        let yours = tool.yours();
        let count = match yours.as_slice() {
            [] => t("nothing of yours", &[]),
            _ => count(&yours, &paths::home()),
        };
        println!("{:wide$}  {count}", tool.name);
        for path in yours {
            println!("{:wide$}    ~/{path}", "");
        }
    }
    if let Some(kept) = aside::last() {
        let names = kept.record.tools.join(", ");
        let when = time::when(kept.record.at);
        println!(
            "{}",
            t(
                "solanum-reset undo puts back what was reset on %s: %s",
                &[&when, &names]
            )
        );
    }
}
