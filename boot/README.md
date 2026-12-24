# Boot flow

The current GRUB menu boots Linux. The rescue entry is a placeholder until an
independent rescue artifact and boot protocol exist.

Reliable fallback requires GRUB boot counting/recordfail, a retained known-good
kernel and initramfs, platform watchdog configuration where supported, and a
separately built/tested rescue target. PID 1 cannot catch a kernel panic after
the kernel has stopped executing.
