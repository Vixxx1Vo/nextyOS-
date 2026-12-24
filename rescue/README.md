# Rescue target — design scaffold

Status: **not implemented**. The GRUB rescue menu entry is a placeholder.
No independent microkernel, framebuffer driver, PS/2 driver, or automatic
panic fallback is shipped yet.

Implementation plan:
1. Specify UEFI/Multiboot2 boot protocol and framebuffer handoff.
2. Establish a freestanding x86_64 Rust target and linker script.
3. Add serial diagnostics and framebuffer text output.
4. Implement a minimal PS/2 keyboard input path where hardware supports it.
5. Add a bounded command shell and read-only diagnostics.
6. Verify in QEMU UEFI and on physical systems.
7. Integrate GRUB boot counting and watchdog recovery policy.

A rescue initramfs on the same Linux kernel is useful but is not an independent
microkernel and cannot recover from a kernel panic.
