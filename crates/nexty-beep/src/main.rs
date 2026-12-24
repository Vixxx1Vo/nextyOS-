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
        event.type_ = 0x12;
        event.code = 0x02;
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

#[cfg(target_arch = "x86_64")]
fn pit_tone(notes: &[(u32, u64)]) -> Result<(), String> {
    use std::arch::asm;
    use std::os::raw::c_int;
    unsafe extern "C" { fn ioperm(from: usize, num: usize, turn_on: c_int) -> c_int; }
    if unsafe { ioperm(0x42, 2, 1) } != 0 || unsafe { ioperm(0x61, 1, 1) } != 0 {
        return Err(format!("ioperm failed: {}", std::io::Error::last_os_error()));
    }
    unsafe fn out(port: u16, value: u8) {
        unsafe { asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags)); }
    }
    unsafe fn input(port: u16) -> u8 {
        let value: u8;
        unsafe { asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags)); }
        value
    }
    for &(frequency, duration) in notes {
        unsafe {
            if frequency == 0 {
                out(0x61, input(0x61) & !0x03);
            } else {
                let divisor = (1_193_180u32 / frequency).clamp(1, u16::MAX as u32) as u16;
                out(0x43, 0xB6);
                out(0x42, divisor as u8);
                out(0x42, (divisor >> 8) as u8);
                let gate = input(0x61);
                if gate & 0x03 != 0x03 { out(0x61, gate | 0x03); }
            }
        }
        thread::sleep(Duration::from_millis(duration));
    }
    unsafe { out(0x61, input(0x61) & !0x03); }
    if unsafe { ioperm(0x42, 2, 0) } != 0 { return Err(format!("failed to revoke PIT I/O permission: {}", std::io::Error::last_os_error())); }
    if unsafe { ioperm(0x61, 1, 0) } != 0 { return Err(format!("failed to revoke speaker I/O permission: {}", std::io::Error::last_os_error())); }
    Ok(())
}

#[cfg(not(target_arch = "x86_64"))]
fn pit_tone(_: &[(u32, u64)]) -> Result<(), String> {
    Err("PIT backend is supported only on x86_64".into())
}

fn main() {
    let notes: Vec<(u32, u64)> = match std::env::args().nth(1).as_deref() {
        Some("--meow") => vec![(660, 90), (880, 120), (1047, 180), (0, 40), (784, 160)],
        Some("--demo") | None => vec![(880, 120), (660, 120), (784, 120), (523, 120), (659, 120), (784, 120), (1047, 220)],
        Some(other) => { eprintln!("Usage: nexty-beep [--demo|--meow] (got {other})"); std::process::exit(2); }
    };
    if let Err(event_error) = event_tone(&notes) {
        if let Err(ioctl_error) = ioctl_tone(&notes) {
            if let Err(pit_error) = pit_tone(&notes) {
                eprintln!("No usable PC speaker backend. EV_SND: {event_error}; KIOCSOUND: {ioctl_error}; PIT: {pit_error}");
                std::process::exit(1);
            }
        }
    }
}
