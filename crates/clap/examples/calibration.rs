#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use clap_sys::{
    entry::*,
    events::*,
    ext::{audio_ports::*, params::*},
    factory::plugin_factory::*,
    host::*,
    plugin::*,
    process::*,
    version::*,
};
use std::{
    ffi::{CStr, c_char, c_void},
    ptr::{null, null_mut},
};

static INFO: clap_plugin_descriptor = clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: c"dev.cadence.test.calibration".as_ptr(),
    name: c"Calibration".as_ptr(),
    vendor: c"Cadence test fixture".as_ptr(),
    url: null(),
    manual_url: null(),
    support_url: null(),
    version: c"1".as_ptr(),
    description: null(),
    features: null(),
};

unsafe extern "C" fn count(_: *const clap_plugin_factory) -> u32 {
    1
}
unsafe extern "C" fn descriptor(
    _: *const clap_plugin_factory,
    _: u32,
) -> *const clap_plugin_descriptor {
    &INFO
}

struct Fixture {
    gain: f32,
    failure: i32,
}

unsafe extern "C" fn create(
    _: *const clap_plugin_factory,
    _: *const clap_host,
    _: *const c_char,
) -> *const clap_plugin {
    Box::into_raw(Box::new(clap_plugin {
        desc: &INFO,
        plugin_data: Box::into_raw(Box::new(Fixture {
            gain: 1.,
            failure: 0,
        }))
        .cast(),
        init: Some(ok),
        destroy: Some(destroy),
        activate: Some(activate),
        deactivate: Some(ignore),
        start_processing: Some(ok),
        stop_processing: Some(ignore),
        reset: Some(ignore),
        process: Some(process),
        get_extension: Some(extension),
        on_main_thread: Some(ignore),
    }))
}

unsafe extern "C" fn destroy(plugin: *const clap_plugin) {
    unsafe {
        let p = Box::from_raw(plugin.cast_mut());
        drop(Box::from_raw(p.plugin_data.cast::<Fixture>()));
    }
}

unsafe extern "C" fn ok(_: *const clap_plugin) -> bool {
    true
}
unsafe extern "C" fn ignore(_: *const clap_plugin) {}
unsafe extern "C" fn activate(_: *const clap_plugin, _: f64, _: u32, _: u32) -> bool {
    true
}
unsafe extern "C" fn ports(_: *const clap_plugin, _: bool) -> u32 {
    1
}
unsafe extern "C" fn port(
    _: *const clap_plugin,
    _: u32,
    _: bool,
    out: *mut clap_audio_port_info,
) -> bool {
    unsafe {
        *out = clap_audio_port_info {
            id: 0,
            name: [0; 256],
            flags: CLAP_AUDIO_PORT_IS_MAIN,
            channel_count: 2,
            port_type: CLAP_PORT_STEREO.as_ptr(),
            in_place_pair: u32::MAX,
        };
    }
    true
}

unsafe extern "C" fn num(_: *const clap_plugin) -> u32 {
    2
}
unsafe extern "C" fn param(_: *const clap_plugin, i: u32, out: *mut clap_param_info) -> bool {
    let mut info = clap_param_info {
        id: i + 7,
        flags: if i == 0 {
            CLAP_PARAM_IS_AUTOMATABLE
        } else {
            CLAP_PARAM_IS_STEPPED
        },
        name: [0; 256],
        module: [0; 1024],
        cookie: null_mut(),
        min_value: 0.,
        max_value: if i == 0 { 2. } else { 3. },
        default_value: if i == 0 { 1. } else { 0. },
    };
    let name = if i == 0 { "Gain" } else { "Test failure" };
    for (c, b) in info.name.iter_mut().zip(name.bytes()) {
        *c = b as c_char;
    }
    unsafe {
        *out = info;
    }
    true
}

unsafe extern "C" fn extension(_: *const clap_plugin, id: *const c_char) -> *const c_void {
    static AUDIO: clap_plugin_audio_ports = clap_plugin_audio_ports {
        count: Some(ports),
        get: Some(port),
    };
    static PARAMS: clap_plugin_params = clap_plugin_params {
        count: Some(num),
        get_info: Some(param),
        get_value: None,
        value_to_text: None,
        text_to_value: None,
        flush: None,
    };
    let name = unsafe { CStr::from_ptr(id) };
    if name == CLAP_EXT_AUDIO_PORTS {
        std::ptr::from_ref(&AUDIO).cast()
    } else if name == CLAP_EXT_PARAMS {
        std::ptr::from_ref(&PARAMS).cast()
    } else {
        null()
    }
}

unsafe extern "C" fn process(
    plugin: *const clap_plugin,
    process: *const clap_process,
) -> clap_process_status {
    unsafe {
        let f = &mut *(*plugin).plugin_data.cast::<Fixture>();
        let p = &*process;
        let events = &*p.in_events;
        for i in 0..events.size.unwrap()(events) {
            let event = events.get.unwrap()(events, i);
            if (*event).type_ == CLAP_EVENT_PARAM_VALUE {
                let v = &*event.cast::<clap_event_param_value>();
                match v.param_id {
                    7 => f.gain = v.value as f32,
                    8 => f.failure = v.value as i32,
                    _ => {}
                }
            }
        }
        match f.failure {
            1 => libc::_exit(19),
            2 => std::thread::sleep(std::time::Duration::from_secs(30)),
            3 => f.gain = f32::NAN,
            _ => {}
        }
        for channel in 0..2 {
            let input = *(*p.audio_inputs).data32.add(channel);
            let output = *(*p.audio_outputs).data32.add(channel);
            for i in 0..p.frames_count as usize {
                *output.add(i) = *input.add(i) * f.gain;
            }
        }
        CLAP_PROCESS_CONTINUE
    }
}

unsafe extern "C" fn init(_: *const c_char) -> bool {
    match option_env!("CADENCE_FIXTURE_PROBE") {
        Some("exit") => unsafe { libc::_exit(20) },
        Some("hang") => std::thread::sleep(std::time::Duration::from_secs(30)),
        _ => {}
    }
    if let Some(test_path) = option_env!("CADENCE_FIXTURE_PRIVATE")
        && std::fs::File::open(test_path).is_ok()
    {
        return false;
    }
    std::env::var_os("CADENCE_HOME").is_none()
        && unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) } == -1
}

unsafe extern "C" fn deinit() {}
unsafe extern "C" fn factory(id: *const c_char) -> *const c_void {
    static FACTORY: clap_plugin_factory = clap_plugin_factory {
        get_plugin_count: Some(count),
        get_plugin_descriptor: Some(descriptor),
        create_plugin: Some(create),
    };
    if unsafe { CStr::from_ptr(id) } == CLAP_PLUGIN_FACTORY_ID {
        std::ptr::from_ref(&FACTORY).cast()
    } else {
        null()
    }
}

#[unsafe(no_mangle)]
pub static clap_entry: clap_plugin_entry = clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(init),
    deinit: Some(deinit),
    get_factory: Some(factory),
};
