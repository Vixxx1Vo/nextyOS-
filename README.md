# nextyOS

**nextyOS** is an x86_64 Linux distribution project with a Rust-first system
userspace, an upstream Linux LTS kernel, and a separately bootable rescue
environment.

> Status: early scaffold. This repository is not yet a bootable OS. Kernel
> compositor integration, transactional package operations, recovery policy,
and hardware support still require implementation and validation.

## Goals
- x86_64 UEFI-first boot via GRUB2.
- Upstream Linux 7.3.y LTS, pinned to a reproducible stable patch release.
- Rust PID 1 and system tools; C for low-level interfaces; POSIX shell for boot glue.
- Independent freestanding Rust rescue-kernel target; do not confuse it with a microkernel.
- Isolated Alpine apk, Fedora dnf/RPM, and Arch pacman package layers.
- English boot diagnostics; runtime locales en/zh/ru/de.
- DRM/KMS, Wayland-capable userspace, ALSA/PipeWire, networking, and supported accelerators.
- Snapshot-before-update and bounded rollback.
- `nextypkg` currently provides separate package-manager roots; overlayfs/chroot transactions and automatic rollback are not implemented yet.

## Architecture
```text
UEFI -> GRUB2 -> Linux 7.3.y + initramfs -> nexty-init (PID 1)
                  \-> independent rescue kernel (planned)
userspace: nextyfetch | kot | nexty-beep | nexty-config | snapshot manager (planned)
```

A kernel panic cannot be handled by PID 1 after the kernel stops. Recovery
requires platform watchdog support and/or bootloader boot counting that selects
a retained known-good image on the next boot. The independent rescue kernel is
a separate deliverable, not yet implemented.

## Build
Build on a Linux x86_64 host with a C toolchain, make, bc, bison, flex, openssl
headers, perl, Python 3, Rust stable, cpio, gzip, xz, GRUB utilities, and xorriso.

```sh
make help
make kernel-fetch
make kernel-config
make kernel-build
make modules-install FIRMWARE_DIR=/lib/firmware
cargo build --workspace --release
```

Verify upstream kernel signatures/checksums before production use. A generated
ISO is not considered validated until it boots in UEFI QEMU and on physical
test hardware.

## Kernel source layout

The `kernel/` directory intentionally contains only `config.x86_64` (and may
contain kernel-build helper scripts); upstream Linux 7.3.11 LTS source code is
not vendored in this repository. `make kernel-fetch` downloads the pinned
archive into `downloads/`, and `make kernel-unpack` extracts it under
`sources/`. These generated directories are build artifacts and should not be
committed. CI performs the same download and build from a clean checkout.

## Hardware notes
The kernel config enables common Intel/AMD graphics, DRM/KMS, USB HID and host
controllers, PS/2, networking, Bluetooth, ALSA, PC speaker, watchdog, and the
accelerator framework where symbols exist. Actual HDMI 2.1, Thunderbolt, NVIDIA
GSP, Wi-Fi firmware, and NPU support depend on hardware, driver maturity,
firmware, and upstream version. A generic config cannot promise universal
device support.

## Package layers
Package managers are isolated; they must not share a package database or
filesystem root. Signature verification, dependency conflict policy,
transaction rollback, and package SBOMs are release blockers.

## Localization
Runtime catalogs: `locales/en.toml`, `zh.toml`, `ru.toml`, `de.toml`. The `nexty-i18n` crate loads this key/value TOML subset at runtime for built-in utilities.
Bootloader/kernel/initramfs diagnostics stay English. Commands, flags, paths,
device nodes, package names, environment variables, raw kernel errors, and
stack traces are never translated.

## Licensing
Original nextyOS code: Apache-2.0. Linux kernel and GRUB retain their separate
GPL licenses. Every package, firmware file, and Rust crate keeps its upstream
license. See LICENSE, NOTICE, and docs/LICENSING.md.
