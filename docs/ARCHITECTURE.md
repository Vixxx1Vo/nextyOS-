# Architecture decisions

## Kernel
Use upstream Linux 7.3.y LTS for x86_64. Pin a stable patch release, verify
upstream signatures, and keep the config fragment version-aware. Config symbols
vary by release; unknown options must be reported and reviewed.

## Init
Rust PID 1 must eventually supervise services, mount filesystems, handle
shutdown/reboot, maintain logs, and integrate watchdogs. Current code is only a
development bootstrap, not a production init system.

## Graphics
DRM/KMS provides kernel modesetting. A userspace Wayland compositor owns frame
scheduling and damage tracking. Input events do not dictate physical monitor
refresh; VSync/VRR and panel scanout remain hardware-timed. Event-driven idle
means no unnecessary application redraws when nothing changes.

## Recovery
A watchdog can reset a wedged machine but cannot itself boot another kernel.
Bootloader boot counting and a retained known-good image select recovery on
the next boot. The independent rescue kernel is a separate deliverable.

## NPU
Supported accelerator devices may appear under /dev/accel when the selected
driver and hardware support it. Permissions, firmware, runtime ABI, and model
framework integration are separate requirements.
