use serde::Deserialize;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::disks::Device;

const SECONDS: u64 = 10;
const NO_TABLE: &str = "does not contain a recognized partition table";
const GUARD: &str = "ee";
const USUAL_SECTOR: u64 = 512;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Slot {
    pub node: String,
    pub start: u64,
    pub size: u64,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Table {
    pub label: String,
    #[serde(default)]
    pub id: String,
    pub device: String,
    #[serde(rename = "firstlba")]
    pub first: Option<u64>,
    #[serde(rename = "lastlba")]
    pub last: Option<u64>,
    #[serde(rename = "sectorsize", default = "usual_sector")]
    pub sector: u64,
    #[serde(rename = "partitions", default)]
    pub slots: Vec<Slot>,
}

#[derive(Deserialize)]
struct Dump {
    partitiontable: Table,
}

fn usual_sector() -> u64 {
    USUAL_SECTOR
}

fn plain(id: &str) -> String {
    let id = id.to_ascii_lowercase();
    id.strip_prefix("0x").unwrap_or(&id).to_string()
}

impl Table {
    pub fn parse(dump: &str) -> Result<Table, String> {
        let found: Result<Dump, _> = serde_json::from_str(dump);
        found
            .map(|dump| dump.partitiontable)
            .map_err(|error| t("The partition table can't be read: %s", &[&error]))
    }

    pub fn read(disk: &str) -> Result<Option<Table>, String> {
        let output = Limit::secs(SECONDS)
            .english()
            .capture("sfdisk", &["--json", disk])
            .map_err(|error| t("Can't start %s: %s", &[&"sfdisk", &error]))?;
        if output.ok() {
            return Table::parse(&output.text()).map(Some);
        }
        if output.timed_out {
            return Err(t(
                "it took too long to answer. Look at the disks again, or pick another one",
                &[],
            ));
        }
        let errors = output.errors();
        if output.code == Some(1) && errors.contains(NO_TABLE) {
            return Ok(None);
        }
        Err(t("%s failed: %s", &[&"sfdisk", &errors.trim()]))
    }

    pub fn hollow(&self, disk: &Device) -> bool {
        let guard = matches!(self.slots.as_slice(), [slot] if slot.kind == GUARD);
        guard && disk.partitions().is_empty()
    }

    pub fn is_of(&self, disk: &Device) -> bool {
        let known = !self.id.is_empty() && !disk.table_id.is_empty();
        let same = !known || plain(&self.id) == plain(&disk.table_id);
        let mut slots: Vec<&str> = self.slots.iter().map(|slot| slot.node.as_str()).collect();
        let parts = disk.partitions().into_iter();
        let mut parts: Vec<&str> = parts.map(|part| part.path.as_str()).collect();
        slots.sort_unstable();
        parts.sort_unstable();
        self.device == disk.path && same && slots == parts
    }
}
