SHELL := /bin/sh
.DEFAULT_GOAL := help
KERNEL_VERSION ?= 7.3.11
KERNEL_ARCHIVE := linux-$(KERNEL_VERSION).tar.xz
KERNEL_URL := https://cdn.kernel.org/pub/linux/kernel/v7.x/$(KERNEL_ARCHIVE)
DOWNLOADS := downloads
SOURCES := sources
BUILD := build
KERNEL_SRC := $(SOURCES)/linux-$(KERNEL_VERSION)
RUST_TARGET ?= x86_64-unknown-linux-musl
CARGO_OUT := target/$(RUST_TARGET)/release
ifeq ($(RUST_TARGET),x86_64-unknown-linux-musl)
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER ?= musl-gcc
endif
BUSYBOX_BIN ?= /usr/bin/busybox
FIRMWARE_DIR ?= /lib/firmware
CC ?= cc
JOBS ?= $(shell getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)

.PHONY: help check-host rust-target kernel-fetch kernel-unpack kernel-config kernel-build userspace c-tools rootfs modules-install firmware-install rescue iso test-qemu clean distclean
help:
	@printf '%s\n' 'check-host rust-target kernel-fetch kernel-unpack kernel-config kernel-build userspace c-tools rootfs rescue iso clean distclean'
check-host:
	@set -eu; for t in curl tar make gcc bc bison flex openssl perl python3 rustc cargo rustup cpio gzip xz grub-mkrescue xorriso; do command -v $$t >/dev/null || { echo "Missing tool: $$t" >&2; exit 1; }; done
	@rustc --version
rust-target:
	@rustup target add $(RUST_TARGET)
kernel-fetch:
	@mkdir -p $(DOWNLOADS)
	@test -s $(DOWNLOADS)/$(KERNEL_ARCHIVE) || curl -fL --retry 3 $(KERNEL_URL) -o $(DOWNLOADS)/$(KERNEL_ARCHIVE)
	@echo "Verify the upstream kernel signature and checksum before release use."
kernel-unpack: kernel-fetch
	@mkdir -p $(SOURCES)
	@test -d $(KERNEL_SRC) || tar -C $(SOURCES) -xf $(DOWNLOADS)/$(KERNEL_ARCHIVE)
kernel-config: kernel-unpack
	@cp kernel/config.x86_64 $(KERNEL_SRC)/.config
	@$(MAKE) -C $(KERNEL_SRC) ARCH=x86_64 olddefconfig
kernel-build: kernel-config
	@$(MAKE) -C $(KERNEL_SRC) ARCH=x86_64 -j$(JOBS) bzImage modules
userspace: rust-target
	@cargo build --workspace --release --target $(RUST_TARGET)
c-tools:
	@$(MAKE) -C c CC="$(CC)"
rootfs: userspace c-tools
	@test -x $(BUSYBOX_BIN) || { echo "Static BusyBox required; set BUSYBOX_BIN=/path/to/static/busybox" >&2; exit 1; }
	@if ldd "$(BUSYBOX_BIN)" 2>&1 | grep -q "not a dynamic executable"; then :; else echo "BUSYBOX_BIN must be statically linked" >&2; exit 1; fi
	@mkdir -p $(BUILD)/rootfs/bin $(BUILD)/rootfs/sbin $(BUILD)/rootfs/etc/nextyos $(BUILD)/rootfs/lib/firmware $(BUILD)/rootfs/proc $(BUILD)/rootfs/sys $(BUILD)/rootfs/dev $(BUILD)/rootfs/run $(BUILD)/rootfs/tmp
	@install -m 0755 $(BUSYBOX_BIN) $(BUILD)/rootfs/bin/busybox
	@$(BUILD)/rootfs/bin/busybox --install -s $(BUILD)/rootfs/bin
	@install -m 0755 $(CARGO_OUT)/nexty-init $(BUILD)/rootfs/sbin/init
	@install -m 0755 $(CARGO_OUT)/nextyfetch $(BUILD)/rootfs/bin/nextyfetch
	@install -m 0755 $(CARGO_OUT)/kot $(BUILD)/rootfs/bin/kot
	@install -m 0755 $(CARGO_OUT)/nexty-beep $(BUILD)/rootfs/bin/nexty-beep
	@install -m 0755 $(CARGO_OUT)/nexty-config $(BUILD)/rootfs/bin/nexty-config
	@install -m 0755 $(CARGO_OUT)/nexty-snapshot $(BUILD)/rootfs/bin/nexty-snapshot
	@install -m 0755 $(CARGO_OUT)/nextypkg $(BUILD)/rootfs/bin/nextypkg
	@install -m 0755 $(CARGO_OUT)/nexty-hwverify $(BUILD)/rootfs/bin/nexty-hwverify
	@install -m 0755 $(CARGO_OUT)/nexty-watchdog $(BUILD)/rootfs/bin/nexty-watchdog
	@install -m 0755 c/nexty-hwprobe $(BUILD)/rootfs/bin/nexty-hwprobe
	@cp -r locales $(BUILD)/rootfs/etc/nextyos/
	@cp assets/cat.art $(BUILD)/rootfs/etc/nextyos/cat.art
	@printf '%s\n' 'NAME="nextyOS"' 'PRETTY_NAME="nextyOS development"' > $(BUILD)/rootfs/etc/os-release
	@cd $(BUILD)/rootfs && find . -print0 | cpio --null -o --format=newc | gzip -9 > ../initramfs.cpio.gz
rescue:
	@echo "Independent rescue microkernel remains unimplemented; refusing to create a fake artifact." >&2
	@exit 2

test-qemu: iso
	@command -v qemu-system-x86_64 >/dev/null || { echo "qemu-system-x86_64 is required" >&2; exit 1; }
	@test -n "$(OVMF_CODE)" -a -f "$(OVMF_CODE)" || { echo "Set OVMF_CODE to a readable OVMF_CODE.fd" >&2; exit 1; }
	@timeout 90 qemu-system-x86_64 -machine q35,accel=tcg -m 2048 -smp 2 -drive if=pflash,format=raw,readonly=on,file="$(OVMF_CODE)" -cdrom $(BUILD)/nextyOS-$(KERNEL_VERSION)-x86_64.iso -device usb-ehci,id=ehci -device usb-kbd -device isa-pcspk -display none -serial stdio -no-reboot || test $? -eq 124
iso: kernel-build rootfs
	@mkdir -p $(BUILD)/iso-root/boot/grub
	@cp $(KERNEL_SRC)/arch/x86/boot/bzImage $(BUILD)/iso-root/boot/vmlinuz-nextyos
	@cp $(BUILD)/initramfs.cpio.gz $(BUILD)/iso-root/boot/initramfs-nextyos.cpio.gz
	@cp boot/grub.cfg $(BUILD)/iso-root/boot/grub/grub.cfg
	@grub-mkrescue -o $(BUILD)/nextyOS-$(KERNEL_VERSION)-x86_64.iso $(BUILD)/iso-root
clean:
	@rm -rf $(BUILD) target c/nexty-hwprobe
distclean: clean
	@rm -rf $(DOWNLOADS) $(SOURCES)
