# Implementation status (2026-12-24)

This document distinguishes source code from verified behavior. CI checks are not a substitute for QEMU UEFI or physical-device validation.

| Subsystem | Current evidence | Status |
|---|---|---|
| Linux kernel | Build recipe and x86_64 config exist | Build not yet evidenced |
| Rescue kernel | Design document only; no bootable artifact | Not implemented |
| GRUB watchdog fallback | Menu only; no grubenv state machine | Not implemented |
| Package layer | Isolated-root command wrapper added; backend transactions untested | Experimental |
| Wayland compositor | No compositor source | Not implemented |
| Hardware probe | Sysfs/device-node reporting utility | Implemented, hardware-dependent |
| i18n | Runtime key/value TOML subset loader with test | Implemented, TOML subset only |
| PC speaker | Existing terminal bell is not hardware speaker output | Not implemented |
| QEMU UEFI | CI ISO job exists; no successful QEMU boot evidence | Not verified |

Do not advertise this repository as a finished OS or as meeting a percentage-complete threshold until the missing deliverables are implemented and tested.
