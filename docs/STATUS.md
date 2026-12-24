# Implementation status (2026-12-24)

This document distinguishes source code from verified behavior. CI checks are not a substitute for QEMU UEFI or physical-device validation.

| Subsystem | Current evidence | Status |
|---|---|---|
| Linux kernel | Build recipe and x86_64 config exist | Build not yet evidenced |
| Rescue kernel | Design document only; no bootable artifact | Not implemented |
| GRUB watchdog fallback | Hardware watchdog daemon supervises PID 1 heartbeat; GRUB grubenv state machine still absent | Partial |
| Package layer | `nextypkg` calls apk/dnf/pacman against separate roots and snapshots config/layer roots first; backend repositories and rollback untested | Experimental |
| Wayland compositor | No compositor source | Not implemented |
| Hardware probe | Rust sysfs/device-node reporting plus shell probe; module/firmware installation in ISO recipe | Implemented, hardware-dependent |
| i18n | Runtime TOML key/value catalog loader; nextyfetch/config/init use catalog; focused formatting test | Implemented, TOML subset only |
| PC speaker | EV_SND and KIOCSOUND backends added; no physical speaker/QEMU event verification yet | Implemented, unverified |
| QEMU UEFI | CI job now boots ISO under OVMF and checks serial readiness; latest pipeline result pending | Not verified |

Do not advertise this repository as a finished OS or as meeting a percentage-complete threshold until the missing deliverables are implemented and tested.
