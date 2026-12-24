use std::{thread, time::Duration};

fn main() {
    // Terminal bell fallback only. Direct PC-speaker access requires a
    // privileged backend/service and is not exposed to arbitrary processes.
    for _frequency_hz in [880, 660, 784, 523, 659, 784, 1047] {
        print!("\x07");
        thread::sleep(Duration::from_millis(120));
    }
}
