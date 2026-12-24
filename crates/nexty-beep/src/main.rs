use std::{
    fs::OpenOptions,
    io::Write,
    os::fd::AsRawFd,
    thread,
    time::Duration,
};

#[repr(C)]
struct InputEvent { sec: i64, usec: i64, type_: u16, code: u16, value: i32 }

fn event_tone(notes: &[(u32, u64)]) -> Result<(), String> {
    let path = "/dev/input/by-path/platform-pcspkr-event-spkr";
    let mut device = OpenOptions::new().write(true).open(path)
        .map_err(|e| format!("cannot open {path}: {e}"))?;
    for &(frequency, duration) in notes {
        let mut event: InputEvent = unsafe { std::mem::zeroed() };
        event.type_ = 0x12; // EV_SND
        event.code = 0x02;  // SND_TONE
        event.value = frequency as i32;
        let bytes = unsafe { std::slice::from_raw_parts((&event as *const InputEvent).cast::<u8>(), std::mem::size_of::<InputEvent>()) };
        device.write_all(bytes).map_err(|e| format!("EV_SND write failed: {e}"))?;
        thread::sleep(Duration::from_millis(duration));
    }
    let mut stop: InputEvent = unsafe { std::mem::zeroed() };
    stop.type_ = 0x12;
    stop.code = 0x02;
    let bytes = unsafe { std::slice::from_raw_parts((&stop as *const InputEvent).cast::<u8>(), std::mem::size_of::<InputEvent>()) };
    device.write_all(bytes).map_err(|e| format!("EV_SND stop failed: {e}"))?;
    Ok(())
}

fn ioctl_tone(notes: &[(u32, u64)]) -> Result<(), String> {
    use std::os::raw::{c_int, c_ulong};
    unsafe extern "C" { fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int; }
    let tty = OpenOptions::new().read(true).write(true).open("/dev/console")
        .map_err(|e| format!("cannot open /dev/console: {e}"))?;
    const KIOCSOUND: c_ulong = 0x4B2F;
    for &(frequency, duration) in notes {
        let divisor = if frequency == 0 { 0 } else { 1_193_180u32 / frequency };
        let rc = unsafe { ioctl(tty.as_raw_fd(), KIOCSOUND, divisor as c_ulong) };
        if rc < 0 { return Err(std::io::Error::last_os_error().to_string()); }
        thread::sleep(Duration::from_millis(duration));
    }
    let rc = unsafe { ioctl(tty.as_raw_fd(), KIOCSOUND, 0 as c_ulong) };
    if rc < 0 { return Err(std::io::Error::last_os_error().to_string()); }
    Ok(())
}

fn main() {
    let notes: Vec<(u32, u64)> = match std::env::args().nth(1).as_deref() {
        Some("--meow") => vec![(660, 90), (880, 120), (1047, 180), (0, 40), (784, 160)],
        Some("--demo") | None => vec![(880, 120), (660, 120), (784, 120), (523, 120), (659, 120), (784, 120), (1047, 220)],
        Some(other) => { eprintln!("Usage: nexty-beep [--demo|--meow] (got {other})"); std::process::exit(2); }
    };
    if let Err(event_error) = event_tone(&notes) {
        if let Err(ioctl_error) = ioctl_tone(&notes) {
            eprintln!("No usable PC speaker backend. EV_SND: {event_error}; KIOCSOUND: {ioctl_error}");
            std::process::exit(1);
        }
    }
}
