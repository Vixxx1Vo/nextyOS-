use std::{fs, path::Path};

fn exists(path: &str) -> bool { Path::new(path).exists() }

fn count_entries(path: &str) -> usize {
    fs::read_dir(path).map(|entries| entries.flatten().count()).unwrap_or(0)
}

fn report(name: &str, present: bool) {
    println!("{name:24} {}", if present { "present" } else { "not detected" });
}

fn main() {
    println!("nextyOS hardware verification (x86_64)");
    let release = fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_else(|_| "unknown".into()).trim().to_owned();
    println!("Kernel release           {release}");
    let modules = format!("/lib/modules/{release}");
    report("Kernel module tree", Path::new(&modules).join("modules.dep").exists());
    report("Firmware directory", exists("/lib/firmware"));
    println!("{:24} {}", "Firmware entries", count_entries("/lib/firmware"));

    let drivers = [
        ("Intel i915", "/sys/module/i915"),
        ("Intel xe", "/sys/module/xe"),
        ("AMD amdgpu", "/sys/module/amdgpu"),
        ("NVIDIA nouveau", "/sys/module/nouveau"),
        ("Intel VPU", "/sys/module/intel_vpu"),
        ("AMD XDNA", "/sys/module/amdxdna"),
        ("PS/2 controller", "/sys/bus/platform/drivers/i8042"),
        ("AT keyboard", "/sys/bus/serio/drivers/atkbd"),
        ("USB HID", "/sys/bus/usb/drivers/usbhid"),
        ("USB EHCI", "/sys/bus/pci/drivers/ehci-pci"),
        ("USB OHCI", "/sys/bus/pci/drivers/ohci-pci"),
        ("USB UHCI", "/sys/bus/pci/drivers/uhci_hcd"),
        ("Watchdog", "/sys/class/watchdog"),
        ("ALSA sound", "/sys/class/sound"),
        ("DRM subsystem", "/sys/class/drm"),
        ("DRM accelerator", "/sys/class/accel"),
    ];
    for (name, path) in drivers { report(name, exists(path)); }

    let drm_cards = count_entries("/sys/class/drm");
    println!("{:24} {}", "DRM entries", drm_cards);
    let accel_nodes = match fs::read_dir("/dev/accel") {
        Ok(entries) => {
            let mut count = 0;
            for entry in entries.flatten() {
                println!("NPU device node         {}", entry.path().display());
                count += 1;
            }
            count
        }
        Err(_) => 0,
    };
    println!("{:24} {}", "NPU device nodes", accel_nodes);

    let net = count_entries("/sys/class/net");
    println!("{:24} {}", "Network interfaces", net);
    if let Ok(cmdline) = fs::read_to_string("/proc/cmdline") {
        println!("Kernel cmdline           {}", cmdline.trim());
    }
    if let Ok(modules_loaded) = fs::read_to_string("/proc/modules") {
        let count = modules_loaded.lines().count();
        println!("{:24} {}", "Loaded kernel modules", count);
    }
}
