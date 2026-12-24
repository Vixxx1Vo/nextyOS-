# nextyOS

**nextyOS** is an x86_64 Linux distribution with a Rust-first userspace, upstream Linux 7.3.11 LTS, and an independent freestanding Rust rescue kernel.

> Status: active development. UEFI boot, writable GPT/ESP, GRUB boot counting, watchdog recovery, and QEMU smoke tests are implemented in the build pipeline. Full hardware validation, the Smithay compositor, and release-grade transactional package management remain in progress. Passing a CI job is required before any boot/recovery feature is described as validated.

## Goals
- x86_64 UEFI-first boot via GRUB2.
- Linux 7.3.11 LTS and a separately bootable Rescue Kernel.
- Rust PID 1 and system tools; static musl userspace for the base system.
- Separate native/glibc build for the Smithay-based Wayland compositor.
- Isolated Alpine apk, Fedora dnf/RPM, and Arch pacman package layers.
- English boot diagnostics; runtime locales en/zh/ru/de.
- DRM/KMS, Wayland, ALSA/PipeWire, networking, and supported accelerators.
- Snapshot-before-update, transactional package installation, and bounded rollback.

## RAM budgets

### Minimum terminal/rescue profile: 32 MiB RAM

The minimum-profile acceptance target is **32 MiB of guest RAM** for the Linux terminal system and the independent Rescue Kernel. This profile includes Linux, initramfs, `nexty-init`, static musl utilities, BusyBox, `kot`, and `nextyfetch`.

This is a strict acceptance target, not a claim that every hardware driver or optional service fits in 32 MiB. GPU, NPU, Wi-Fi, Bluetooth, and audio drivers are modular and must be loaded only when the device is present and the low-memory policy permits it. Firmware must not be eagerly copied into the minimal initramfs. The low-memory QEMU test is the gate: it must boot Linux at `-m 32M`, execute the terminal smoke tests, then boot the Rescue Kernel at the same memory limit. Any OOM, missing marker, timeout before readiness, or failed command fails the test.

The kernel configuration favors small footprint where safe (size optimization, reduced debugging/observability features, modular optional hardware drivers). The actual usable memory is lower than the QEMU machine setting because the kernel and firmware reserve memory.

### GUI and local AI profile

The Smithay/Wayland/DRM compositor, graphical applications, and local NPU workloads require additional RAM. Before starting a graphical session, nextyOS must inspect `/proc/meminfo` and compare available memory with a configurable GUI threshold. If below the threshold, the session is not started and a localized `nexty-i18n` warning is shown. NPU device nodes such as `/dev/accel/*` are discovered independently; their presence does not imply sufficient system RAM or accelerator memory.

## Architecture
```text
UEFI -> GRUB2 -> Linux 7.3.11 + initramfs -> nexty-init (PID 1)
                  \-> independent Rust Rescue Kernel (GRUB fallback)
base userspace: musl + BusyBox + nextyfetch + kot + nextybeep + nextypkg
graphics: native/glibc nexty-compositor (Smithay) -> DRM/KMS + GBM + libinput
```

A kernel panic cannot be handled by PID 1 after the kernel stops. Recovery uses platform watchdog support and GRUB boot counting on the writable EFI System Partition. Rescue is a separate kernel image and is not the Linux kernel.

## Build

Build on a Linux x86_64 host with a C toolchain, make, bc, bison, flex, openssl/libelf headers, perl, Python 3, Rust stable, cpio, gzip, xz, GRUB utilities, dosfstools, mtools, parted, xorriso, QEMU, and OVMF.

```sh
make help
make kernel-fetch
make kernel-config
make kernel-build
make userspace
make iso disk-image
make test-qemu
make test-watchdog-qemu
make test-lowmem-qemu
```

The base Rust workspace targets `x86_64-unknown-linux-musl`. The compositor is a separate native/glibc crate so its system graphics dependencies do not contaminate the static base build. Verify upstream kernel signatures/checksums before production use.

## Kernel source layout

The `kernel/` directory contains configuration and helper scripts, not vendored Linux source. `make kernel-fetch` downloads the pinned archive into `downloads/`, and `make kernel-unpack` extracts it under `sources/`.

## Localization

Runtime catalogs: `locales/en.toml`, `zh.toml`, `ru.toml`, `de.toml`. Bootloader/kernel/initramfs diagnostics stay English. Commands, flags, paths, device nodes, package names, environment variables, raw kernel errors, and stack traces are never translated. User-facing resource warnings are localized.

## Licensing

Original nextyOS code: Apache-2.0. Linux kernel and GRUB retain their respective licenses. Every package, firmware file, and Rust crate keeps its upstream license. See `LICENSE`, `NOTICE`, and `docs/LICENSING.md`. A release must include a version-pinned SBOM and applicable upstream license texts.
