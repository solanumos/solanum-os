use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

const LEAST: i32 = 1200;
const DENSE: f64 = 2.0 * 96.0;
const LARGE: i32 = 2000;
const INCH: f64 = 25.4;
const TWICE: i32 = 2;

#[derive(Clone, Debug, Default)]
struct Head {
    proxy: Option<ZwlrOutputHeadV1>,
    enabled: bool,
    scale: f64,
    size: (i32, i32),
    mode: Option<ZwlrOutputModeV1>,
}

#[derive(Default)]
struct State {
    manager: Option<ZwlrOutputManagerV1>,
    serial: Option<u32>,
    heads: Vec<Head>,
    modes: Vec<(ZwlrOutputModeV1, (i32, i32))>,
    applied: Option<bool>,
}

pub fn scale(pixels: (i32, i32), size: (i32, i32)) -> i32 {
    let dots = |pixels: i32, size: i32| f64::from(pixels) / (f64::from(size) / INCH);
    let known = size.0 > 0 && size.1 > 0;
    let dense = known && dots(pixels.0, size.0) > DENSE && dots(pixels.1, size.1) > DENSE;
    match pixels.1 {
        LARGE.. => TWICE,
        LEAST.. if dense => TWICE,
        _ => 1,
    }
}

impl State {
    fn head(&mut self, proxy: &ZwlrOutputHeadV1) -> Option<&mut Head> {
        let mut heads = self.heads.iter_mut();
        heads.find(|head| head.proxy.as_ref() == Some(proxy))
    }

    fn pixels(&self, head: &Head) -> Option<(i32, i32)> {
        let mode = head.mode.as_ref()?;
        let mut modes = self.modes.iter();
        modes.find(|(each, _)| each == mode).map(|(_, size)| *size)
    }

    fn small(&self) -> Vec<(ZwlrOutputHeadV1, i32)> {
        let there = self.heads.iter().filter(|head| head.enabled);
        let small = |head: &Head| {
            let wanted = scale(self.pixels(head)?, head.size);
            let proxy = head.proxy.clone()?;
            (wanted > 1 && head.scale < f64::from(wanted)).then_some((proxy, wanted))
        };
        there.filter_map(small).collect()
    }
}

pub fn fit() -> Result<(), String> {
    let failed = |error: &dyn std::fmt::Display| error.to_string();
    let connection = Connection::connect_to_env().map_err(|error| failed(&error))?;
    let mut queue = connection.new_event_queue();
    let handle = queue.handle();
    connection.display().get_registry(&handle, ());
    let mut state = State::default();
    for _ in 0..2 {
        queue
            .roundtrip(&mut state)
            .map_err(|error| failed(&error))?;
    }
    let small = state.small();
    let Some((manager, serial)) = state.manager.clone().zip(state.serial) else {
        return Ok(());
    };
    if small.is_empty() {
        return Ok(());
    }
    let wanted = manager.create_configuration(serial, &handle, ());
    for head in state.heads.iter().filter(|head| head.enabled) {
        let Some(proxy) = &head.proxy else { continue };
        let own = wanted.enable_head(proxy, &handle, ());
        let new = small.iter().find(|(each, _)| each == proxy);
        if let Some((_, scale)) = new {
            own.set_scale(f64::from(*scale));
        }
    }
    wanted.apply();
    while state.applied.is_none() {
        queue
            .blocking_dispatch(&mut state)
            .map_err(|error| failed(&error))?;
    }
    match state.applied {
        Some(true) => Ok(()),
        _ => Err(String::from("the compositor refused the scale")),
    }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut State,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<State>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            if interface == ZwlrOutputManagerV1::interface().name {
                state.manager = Some(registry.bind(name, 1, handle, ()));
            }
        }
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for State {
    fn event(
        state: &mut State,
        _: &ZwlrOutputManagerV1,
        event: zwlr_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        match event {
            zwlr_output_manager_v1::Event::Head { head } => state.heads.push(Head {
                proxy: Some(head),
                ..Head::default()
            }),
            zwlr_output_manager_v1::Event::Done { serial } => state.serial = Some(serial),
            _ => {}
        }
    }

    event_created_child!(State, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for State {
    fn event(
        state: &mut State,
        proxy: &ZwlrOutputHeadV1,
        event: zwlr_output_head_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let zwlr_output_head_v1::Event::Mode { mode } = event {
            state.modes.push((mode, (0, 0)));
            return;
        }
        let Some(head) = state.head(proxy) else {
            return;
        };
        match event {
            zwlr_output_head_v1::Event::Enabled { enabled } => head.enabled = enabled != 0,
            zwlr_output_head_v1::Event::PhysicalSize { width, height } => {
                head.size = (width, height);
            }
            zwlr_output_head_v1::Event::Scale { scale } => head.scale = scale,
            zwlr_output_head_v1::Event::CurrentMode { mode } => head.mode = Some(mode),
            _ => {}
        }
    }

    event_created_child!(State, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for State {
    fn event(
        state: &mut State,
        proxy: &ZwlrOutputModeV1,
        event: zwlr_output_mode_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let own = state.modes.iter_mut().find(|(mode, _)| mode == proxy);
        if let (zwlr_output_mode_v1::Event::Size { width, height }, Some((_, size))) = (event, own)
        {
            *size = (width, height);
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, ()> for State {
    fn event(
        state: &mut State,
        _: &ZwlrOutputConfigurationV1,
        event: zwlr_output_configuration_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        state.applied = Some(matches!(
            event,
            zwlr_output_configuration_v1::Event::Succeeded
        ));
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ()> for State {
    fn event(
        _: &mut State,
        _: &ZwlrOutputConfigurationHeadV1,
        _: zwlr_output_configuration_head_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}
