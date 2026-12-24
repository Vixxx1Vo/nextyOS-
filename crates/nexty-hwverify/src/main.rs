use std::{fs, path::Path};

fn exists(path: &str) -> bool { Path::new(path).exists() }
fn main() {
    println!("nextyOS hardware verification (x86_64)");
    let drivers = [
        ("Intel i915", "/sys/module/i915"),
        ("Intel xe", "/sys/module/xe"),
        ("AMD amdgpu", "/sys/module/amdgpu"),
        ("NVIDIA nouveau", "/sys/module/nouveau"),
        ("Intel VPU", "/sys/module/intel_vpu"),
        ("AMD XDNA", "/sys/module/amdxdna"),
        ("PS/2 controller", "/sys/bus/platform/drivers/i8042"),
        ("USB HID", "/sys/bus/usb/drivers/usbhid"),
        ("USB EHCI", "/sys/bus/pci/drivers/ehci-pci"),
        ("USB OHCI", "/sys/bus/pci/drivers/ohci-pci"),
        ("USB UHCI", "/sys/bus/pci/drivers/uhci_hcd"),
        ("Watchdog", "/sys/class/watchdog"),
    ];
    for (name, path) in drivers {
        println!("{:20} {}", name, if exists(path) { "present" } else { "not detected" });
    }
    match fs::read_dir("/dev/accel") {
        Ok(entries) => for entry in entries.flatten() { println!("NPU node: {}", entry.path().display()); },
        Err(_) => println!("NPU nodes: none exposed at /dev/accel"),
    }
    if let Ok(cmdline) = fs::read_to_string("/proc/cmdline") { println!("Kernel cmdline: {}", cmdline.trim()); }
}
