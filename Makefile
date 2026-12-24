SHELL := /bin/sh
.DEFAULT_GOAL := help
KERNEL_VERSION ?= 7.3.11
KERNEL_ARCHIVE := linux-$(KERNEL_VERSION).tar.xz
KERNEL_URL := https://cdn.kernel.org/pub/linux/kernel/v7.x/$(KERNEL_ARCHIVE)
DOWNLOADS := downloads
SOURCES := sources
BUILD := build
KERNEL_SRC := $(SOURCES)/linux-$(KERNEL_VERSION)
JOBS ?= $(shell getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)

.PHONY: help check-host kernel-fetch kernel-unpack kernel-config kernel-build userspace rootfs rescue iso clean distclean
help:
	@printf '%s\n' 'check-host kernel-fetch kernel-unpack kernel-config kernel-build userspace rootfs rescue iso clean distclean'
check-host:
	@set -eu; for t in curl tar make gcc bc bison flex openssl perl python3 rustc cargo cpio gzip xz grub-mkrescue xorriso; do command -v $$t >/dev/null || { echo "Missing tool: $$t" >&2; exit 1; }; done
	@rustc --version
kernel-fetch:
	@mkdir -p $(DOWNLOADS)
	@test -s $(DOWNLOADS)/$(KERNEL_ARCHIVE) || curl -fL --retry 3 $(KERNEL_URL) -o $(DOWNLOADS)/$(KERNEL_ARCHIVE)
	@echo "Verify upstream signatures/checksums before release use."
kernel-unpack: kernel-fetch
	@mkdir -p $(SOURCES)
	@test -d $(KERNEL_SRC) || tar -C $(SOURCES) -xf $(DOWNLOADS)/$(KERNEL_ARCHIVE)
kernel-config: kernel-unpack
	@cp kernel/config.x86_64 $(KERNEL_SRC)/.config
	@$(MAKE) -C $(KERNEL_SRC) ARCH=x86_64 olddefconfig
kernel-build: kernel-config
	@$(MAKE) -C $(KERNEL_SRC) ARCH=x86_64 -j$(JOBS) bzImage modules
userspace:
	@cargo build --workspace --release
rootfs: userspace
	@mkdir -p $(BUILD)/rootfs/{bin,sbin,etc/nextyos,proc,sys,dev,run,tmp}
	@install -m 0755 target/release/nexty-init $(BUILD)/rootfs/sbin/init
	@install -m 0755 target/release/nextyfetch $(BUILD)/rootfs/bin/nextyfetch
	@install -m 0755 target/release/kot $(BUILD)/rootfs/bin/kot
	@install -m 0755 target/release/nexty-beep $(BUILD)/rootfs/bin/nexty-beep
	@install -m 0755 target/release/nexty-config $(BUILD)/rootfs/bin/nexty-config
	@cp -r locales $(BUILD)/rootfs/etc/nextyos/
	@cp assets/cat.art $(BUILD)/rootfs/etc/nextyos/cat.art
	@cd $(BUILD)/rootfs && find . -print0 | cpio --null -o --format=newc | gzip -9 > ../initramfs.cpio.gz
rescue:
	@echo "Rescue microkernel is not implemented; see rescue/README.md."
iso: kernel-build rootfs
	@mkdir -p $(BUILD)/iso-root/boot/grub
	@cp $(KERNEL_SRC)/arch/x86/boot/bzImage $(BUILD)/iso-root/boot/vmlinuz-nextyos
	@cp $(BUILD)/initramfs.cpio.gz $(BUILD)/iso-root/boot/initramfs-nextyos.cpio.gz
	@cp boot/grub.cfg $(BUILD)/iso-root/boot/grub/grub.cfg
	@grub-mkrescue -o $(BUILD)/nextyOS-$(KERNEL_VERSION)-x86_64.iso $(BUILD)/iso-root
clean:
	@rm -rf $(BUILD) target
distclean: clean
	@rm -rf $(DOWNLOADS) $(SOURCES)
