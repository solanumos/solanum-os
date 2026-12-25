use std::io;
use std::path::Path;
use std::time::Duration;

use solanum_common::bus::Bus;
use solanum_common::bus::network::{Device, Kind, NetworkManager};
use solanum_common::log;

use crate::tools::aside;

const MANAGER: &str = "/usr/sbin/NetworkManager";
const BLUETOOTH: u32 = 5;
const MODEM: u32 = 8;
const CHANGES: [&str; 3] = ["StateChanged", "DeviceAdded", "DeviceRemoved"];
const SOON: Duration = Duration::from_secs(5);
const LATER: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Net {
    Unknown,
    Without,
    Apart,
    Joined(String),
}

fn leads_out(device: &Device) -> bool {
    let kind = matches!(
        device.kind,
        Kind::Wired | Kind::Wifi | Kind::Other(BLUETOOTH | MODEM)
    );
    kind && device.connected
}

fn read(manager: &NetworkManager) -> io::Result<Net> {
    let devices = manager.devices()?;
    let wifi = devices.iter().any(|device| device.kind == Kind::Wifi);
    let out = devices.into_iter().find(leads_out);
    Ok(match out {
        Some(device) => Net::Joined(device.connection),
        None if wifi => Net::Apart,
        None => Net::Without,
    })
}

fn watched(tell: &impl Fn(Net)) -> io::Result<()> {
    let manager = NetworkManager::new(&Bus::system()?);
    let mut watch = manager.watch()?;
    loop {
        let net = read(&manager);
        let patience = if net.is_ok() { LATER } else { SOON };
        tell(net.unwrap_or(Net::Unknown));
        while let Some(signal) = watch.wait(patience)? {
            if CHANGES.contains(&signal.member.as_str()) {
                break;
            }
        }
    }
}

pub fn follow(tell: impl Fn(Net) + Send + 'static) {
    if !Path::new(MANAGER).is_file() {
        return;
    }
    aside(move || {
        if let Err(error) = watched(&tell) {
            log::warn(format_args!("the network can't be followed: {error}"));
            tell(Net::Unknown);
        }
    });
}
