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
BUSYBOX_BIN ?= /usr/bin/busybox
FIRMWARE_DIR ?= /lib/firmware
FIRMWARE_FILES ?=
MODULES_ROOT := $(BUILD)/modules-root
OVMF_CODE ?= /usr/share/OVMF/OVMF_CODE.fd
QEMU_CPU ?= Skylake-Client
CC ?= cc
JOBS ?= $(shell getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)

ifeq ($(RUST_TARGET),x86_64-unknown-linux-musl)
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER ?= musl-gcc
endif

.PHONY: help check-host rust-target rescue watchdog-test kernel-fetch kernel-unpack kernel-config kernel-build userspace c-tools rootfs modules-install firmware-install iso disk-image test-qemu test-watchdog-qemu test-lowmem-qemu clean distclean

help:
	@printf '%s\n' 'check-host rust-target rescue watchdog-test kernel-fetch kernel-config kernel-build userspace c-tools rootfs modules-install firmware-install iso disk-image test-qemu test-watchdog-qemu test-lowmem-qemu clean distclean'

check-host:
	@set -eu; for t in curl tar make gcc bc bison flex openssl perl python3 rustc cargo rustup cpio gzip xz grub-mkrescue grub-mkstandalone grub-editenv xorriso parted mkfs.vfat mcopy dd qemu-system-x86_64; do command -v $$t >/dev/null || { echo "Missing tool: $$t" >&2; exit 1; }; done
	@rustc --version
	@cargo --version

rust-target:
	@rustup target add $(RUST_TARGET) x86_64-unknown-none

rescue:
	@rustup target add x86_64-unknown-none
	@cd rescue-kernel && cargo build --release --target x86_64-unknown-none
	@mkdir -p $(BUILD)
	@cp target/x86_64-unknown-none/release/rescue-kernel $(BUILD)/rescue-kernel.elf

watchdog-test:
	@cargo test --release -p nexty-watchdog
	@cargo run --release -p nexty-watchdog -- self-test

kernel-fetch:
	@mkdir -p $(DOWNLOADS)
	@test -s $(DOWNLOADS)/$(KERNEL_ARCHIVE) || curl -fL --retry 3 $(KERNEL_URL) -o $(DOWNLOADS)/$(KERNEL_ARCHIVE)
	@echo "Kernel source downloaded. Verify the upstream signature and checksum before release use."

kernel-unpack: kernel-fetch
	@mkdir -p $(SOURCES)
	@test -d $(KERNEL_SRC) || tar -C $(SOURCES) -xf $(DOWNLOADS)/$(KERNEL_ARCHIVE)

kernel-config: kernel-unpack
	@cp kernel/config.x86_64 $(KERNEL_SRC)/.config
	@$(MAKE) -C $(KERNEL_SRC) ARCH=x86_64 olddefconfig

kernel-build: kernel-config
	@$(MAKE) -C $(KERNEL_SRC) ARCH=x86_64 -j$(JOBS) bzImage modules

userspace: rust-target
	@cargo build --workspace --exclude nexty-rescue-kernel --release --target $(RUST_TARGET)

c-tools:
	@$(MAKE) -C c CC="$(CC)"

rootfs: userspace c-tools
	@test -x $(BUSYBOX_BIN) || { echo "Static BusyBox required; set BUSYBOX_BIN=/path/to/static/busybox" >&2; exit 1; }
	@ldd "$(BUSYBOX_BIN)" 2>&1 | grep -q "not a dynamic executable" || { echo "BUSYBOX_BIN must be statically linked" >&2; exit 1; }
	@mkdir -p $(BUILD)/rootfs/bin $(BUILD)/rootfs/sbin $(BUILD)/rootfs/etc/nextyos $(BUILD)/rootfs/lib/firmware $(BUILD)/rootfs/lib/modules $(BUILD)/rootfs/proc $(BUILD)/rootfs/sys $(BUILD)/rootfs/dev $(BUILD)/rootfs/run $(BUILD)/rootfs/tmp $(BUILD)/rootfs/boot/efi
	@install -m 0755 $(BUSYBOX_BIN) $(BUILD)/rootfs/bin/busybox
	@$(BUSYBOX_BIN) --list | while IFS= read -r applet; do ln -sf busybox $(BUILD)/rootfs/bin/$applet; done
	@ln -sf busybox $(BUILD)/rootfs/bin/sh
	@install -m 0755 $(CARGO_OUT)/nexty-init $(BUILD)/rootfs/sbin/init
	@ln -sf sbin/init $(BUILD)/rootfs/init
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

modules-install: kernel-build rootfs
	@rm -rf $(MODULES_ROOT)
	@mkdir -p $(MODULES_ROOT)
	@$(MAKE) -C $(KERNEL_SRC) ARCH=x86_64 INSTALL_MOD_PATH="$(CURDIR)/$(MODULES_ROOT)" INSTALL_MOD_STRIP=1 modules_install
	@rm -f $(MODULES_ROOT)/lib/modules/$(KERNEL_VERSION)/build $(MODULES_ROOT)/lib/modules/$(KERNEL_VERSION)/source
	@echo "Kernel modules staged outside initramfs to preserve the 32 MiB RAM budget."

firmware-install: rootfs
	@mkdir -p $(BUILD)/firmware
	@if [ -n "$(FIRMWARE_FILES)" ]; then \
	  test -d "$(FIRMWARE_DIR)" || { echo "Firmware directory missing: $(FIRMWARE_DIR)" >&2; exit 1; }; \
	  for f in $(FIRMWARE_FILES); do install -D "$(FIRMWARE_DIR)/$f" "$(BUILD)/firmware/$f"; done; \
	fi
	@echo "Only explicitly selected firmware files are staged outside initramfs."

ISO_IMAGE := $(BUILD)/nextyOS-$(KERNEL_VERSION)-x86_64.iso

iso: $(ISO_IMAGE)

$(ISO_IMAGE): kernel-build modules-install firmware-install rescue boot/grub.cfg
	@mkdir -p $(BUILD)/iso-root/boot/grub
	@cp $(KERNEL_SRC)/arch/x86/boot/bzImage $(BUILD)/iso-root/boot/vmlinuz-nextyos
	@cp $(BUILD)/initramfs.cpio.gz $(BUILD)/iso-root/boot/initramfs-nextyos.cpio.gz
	@cp $(BUILD)/rescue-kernel.elf $(BUILD)/iso-root/boot/rescue.bin
	@mkdir -p $(BUILD)/iso-root/lib $(BUILD)/iso-root/firmware
	@cp -a $(MODULES_ROOT)/lib/modules $(BUILD)/iso-root/lib/
	@if [ -d $(BUILD)/firmware ]; then cp -a $(BUILD)/firmware/. $(BUILD)/iso-root/firmware/; fi
	@cp boot/grub.cfg $(BUILD)/iso-root/boot/grub/grub.cfg
	@grub-editenv $(BUILD)/iso-root/boot/grub/grubenv create
	@grub-mkrescue -o $@ $(BUILD)/iso-root
	@echo "ISO created: $@"

DISK_IMAGE := $(BUILD)/nextyOS-disk.img
ESP_IMAGE := $(BUILD)/nextyOS-esp.fat
GRUB_EFI := $(BUILD)/BOOTX64.EFI

$(GRUB_EFI): boot/grub.cfg
	@mkdir -p $(BUILD)
	@printf '%s\\n' 'search --no-floppy --file --set=root /EFI/BOOT/grub.cfg' 'set prefix=($root)/EFI/BOOT' 'configfile $prefix/grub.cfg' > $(BUILD)/grub-embed.cfg
	@grub-mkstandalone -O x86_64-efi -o $@ --modules="part_gpt fat normal search search_fs_file configfile linux multiboot2 serial loadenv" "boot/grub.cfg=$(BUILD)/grub-embed.cfg"

disk-image: $(DISK_IMAGE)

$(DISK_IMAGE): kernel-build modules-install firmware-install rescue boot/grub.cfg $(GRUB_EFI)
	@mkdir -p $(BUILD)/esp-tree/EFI/BOOT $(BUILD)/esp-tree/boot
	@printf '%s\n' 'search --no-floppy --file --set=root /EFI/BOOT/grub.cfg' 'set prefix=($$root)/EFI/BOOT' 'configfile $$prefix/grub.cfg' > $(BUILD)/grub-embed.cfg
	@cp boot/grub.cfg $(BUILD)/esp-tree/EFI/BOOT/grub.cfg
	@grub-editenv $(BUILD)/esp-tree/EFI/BOOT/grubenv create
	@cp $(KERNEL_SRC)/arch/x86/boot/bzImage $(BUILD)/esp-tree/boot/vmlinuz-nextyos
	@cp $(BUILD)/initramfs.cpio.gz $(BUILD)/esp-tree/boot/initramfs-nextyos.cpio.gz
	@cp $(BUILD)/rescue-kernel.elf $(BUILD)/esp-tree/boot/rescue.bin
	@mkdir -p $(BUILD)/esp-tree/modules $(BUILD)/esp-tree/firmware
	@cp -a $(MODULES_ROOT)/lib/modules $(BUILD)/esp-tree/modules/
	@if [ -d $(BUILD)/firmware ]; then cp -a $(BUILD)/firmware/. $(BUILD)/esp-tree/firmware/; fi
	@cp $(GRUB_EFI) $(BUILD)/esp-tree/EFI/BOOT/BOOTX64.EFI
	@truncate -s 255M $(ESP_IMAGE)
	@mkfs.vfat -F 32 -n NEXTYESP $(ESP_IMAGE)
	@mcopy -i $(ESP_IMAGE) -s $(BUILD)/esp-tree/EFI ::/
	@mcopy -i $(ESP_IMAGE) -s $(BUILD)/esp-tree/boot ::/
	@mcopy -i $(ESP_IMAGE) -s $(BUILD)/esp-tree/modules ::/
	@if [ -d $(BUILD)/esp-tree/firmware ]; then mcopy -i $(ESP_IMAGE) -s $(BUILD)/esp-tree/firmware ::/; fi
	@truncate -s 512M $@
	@parted -s $@ mklabel gpt mkpart ESP fat32 1MiB 256MiB set 1 esp on
	@dd if=$(ESP_IMAGE) of=$@ bs=1M seek=1 conv=notrunc status=none
	@echo "Writable GPT/ESP disk image created: $@"

test-qemu: $(DISK_IMAGE) $(ISO_IMAGE)
	@test -r "$(OVMF_CODE)" || { echo "OVMF firmware not found: $(OVMF_CODE)" >&2; exit 1; }
	@rm -f $(BUILD)/qemu-linux.log $(BUILD)/qemu-rescue.log
	@set +e; timeout 40 qemu-system-x86_64 -cpu $(QEMU_CPU) -machine pc,accel=tcg,pcspk-audiodev=snd0 -audiodev none,id=snd0 -m 2048 -smp 2 -drive if=pflash,format=raw,readonly=on,file="$(OVMF_CODE)" -drive if=ide,format=raw,file=$(DISK_IMAGE) -device i6300esb -watchdog-action reset -display none -monitor none -serial file:$(BUILD)/qemu-linux.log; rc=$$?; set -e; test $$rc -eq 124 -o $$rc -eq 0
	@grep -Fq "[TEST] kot: PASS" $(BUILD)/qemu-linux.log || { echo "QEMU assertion failed: kot smoke test" >&2; tail -n 80 $(BUILD)/qemu-linux.log >&2; exit 1; }
	@grep -Fq "[TEST] nextyfetch: PASS" $(BUILD)/qemu-linux.log || { echo "QEMU assertion failed: nextyfetch smoke test" >&2; tail -n 80 $(BUILD)/qemu-linux.log >&2; exit 1; }
	@grep -Fq "[TEST] nextybeep: PASS" $(BUILD)/qemu-linux.log || { echo "QEMU assertion failed: nextybeep smoke test" >&2; tail -n 80 $(BUILD)/qemu-linux.log >&2; exit 1; }
	@grep -q "Boot log cleanup: PASS" $(BUILD)/qemu-linux.log || { echo "QEMU assertion failed: boot log cleanup" >&2; tail -n 80 $(BUILD)/qemu-linux.log >&2; exit 1; }
	@grep -q "Boot success recorded in writable ESP grubenv (boot_pending=0)" $(BUILD)/qemu-linux.log || { echo "QEMU assertion failed: writable ESP boot-success marker" >&2; tail -n 80 $(BUILD)/qemu-linux.log >&2; exit 1; }
	@dd if=$(DISK_IMAGE) of=$(BUILD)/postboot-esp.fat bs=1M skip=1 count=255 status=none
	@mcopy -i $(BUILD)/postboot-esp.fat ::/EFI/BOOT/grubenv $(BUILD)/postboot-grubenv
	@grub-editenv $(BUILD)/postboot-grubenv list | grep -q '^boot_pending=0$$' || { echo "QEMU assertion failed: boot_pending=0 in ESP grubenv" >&2; tail -n 80 $(BUILD)/qemu-linux.log >&2; exit 1; }
	@grub-editenv $(BUILD)/postboot-grubenv list | grep -q '^boot_success=1$$' || { echo "QEMU assertion failed: boot_success=1 in ESP grubenv" >&2; tail -n 80 $(BUILD)/qemu-linux.log >&2; exit 1; }
	@dd if=$(DISK_IMAGE) of=$(BUILD)/rescue-esp.fat bs=1M skip=1 count=255 status=none
	@grub-editenv $(BUILD)/rescue-grubenv create
	@grub-editenv $(BUILD)/rescue-grubenv set boot_pending=1
	@mcopy -o -i $(BUILD)/rescue-esp.fat $(BUILD)/rescue-grubenv ::/EFI/BOOT/grubenv
	@cp $(DISK_IMAGE) $(BUILD)/nextyOS-rescue-test.img
	@dd if=$(BUILD)/rescue-esp.fat of=$(BUILD)/nextyOS-rescue-test.img bs=1M seek=1 conv=notrunc status=none
	@set +e; timeout 25 qemu-system-x86_64 -cpu $(QEMU_CPU) -machine pc,accel=tcg -m 1024 -smp 1 -drive if=pflash,format=raw,readonly=on,file="$(OVMF_CODE)" -drive if=ide,format=raw,file=$(BUILD)/nextyOS-rescue-test.img -display none -monitor none -serial file:$(BUILD)/qemu-rescue.log -no-reboot; rc=$$?; set -e; test $$rc -eq 124 -o $$rc -eq 0
	@grep -q "boot_pending=1 read from writable ESP" $(BUILD)/qemu-rescue.log || { echo "QEMU rescue assertion failed: writable ESP marker" >&2; tail -n 80 $(BUILD)/qemu-linux.log $(BUILD)/qemu-rescue.log >&2; exit 1; }
	@grep -q "NEXTYOS RESCUE KERNEL" $(BUILD)/qemu-rescue.log || { echo "QEMU rescue assertion failed: rescue kernel marker" >&2; tail -n 80 $(BUILD)/qemu-linux.log $(BUILD)/qemu-rescue.log >&2; exit 1; }

test-watchdog-qemu: $(DISK_IMAGE)
	@test -r "$(OVMF_CODE)" || { echo "OVMF firmware not found: $(OVMF_CODE)" >&2; exit 1; }
	@rm -f $(BUILD)/qemu-watchdog.log
	@dd if=$(DISK_IMAGE) of=$(BUILD)/watchdog-esp.fat bs=1M skip=1 count=255 status=none
	@mcopy -i $(BUILD)/watchdog-esp.fat ::/EFI/BOOT/grub.cfg $(BUILD)/watchdog-grub.cfg
	@sed -i 's/panic=10/panic=10 nextyos.test_watchdog=1/' $(BUILD)/watchdog-grub.cfg
	@mcopy -o -i $(BUILD)/watchdog-esp.fat $(BUILD)/watchdog-grub.cfg ::/EFI/BOOT/grub.cfg
	@cp $(DISK_IMAGE) $(BUILD)/nextyOS-watchdog-test.img
	@dd if=$(BUILD)/watchdog-esp.fat of=$(BUILD)/nextyOS-watchdog-test.img bs=1M seek=1 conv=notrunc status=none
	@set +e; timeout 75 qemu-system-x86_64 -cpu $(QEMU_CPU) -machine pc,accel=tcg,pcspk-audiodev=snd0 -audiodev none,id=snd0 -m 2048 -smp 2 -drive if=pflash,format=raw,readonly=on,file="$(OVMF_CODE)" -drive if=ide,format=raw,file=$(BUILD)/nextyOS-watchdog-test.img -device i6300esb -watchdog-action reset -display none -monitor none -serial file:$(BUILD)/qemu-watchdog.log; rc=$$?; set -e; test $$rc -eq 124 -o $$rc -eq 0
	@grep -q "PID 1 heartbeat intentionally frozen" $(BUILD)/qemu-watchdog.log
	@grep -q "boot_pending=1 read from writable ESP" $(BUILD)/qemu-watchdog.log
	@grep -q "NEXTYOS RESCUE KERNEL" $(BUILD)/qemu-watchdog.log
	@grep -q "PID 1 heartbeat expired" $(BUILD)/qemu-watchdog.log

test-lowmem-qemu: $(DISK_IMAGE)
	@test -r "$(OVMF_CODE)" || { echo "OVMF firmware not found: $(OVMF_CODE)" >&2; exit 1; }
	@rm -f $(BUILD)/qemu-lowmem-linux.log $(BUILD)/qemu-lowmem-rescue.log
	@dd if=$(DISK_IMAGE) of=$(BUILD)/lowmem-esp.fat bs=1M skip=1 count=255 status=none
	@mcopy -i $(BUILD)/lowmem-esp.fat ::/EFI/BOOT/grub.cfg $(BUILD)/lowmem-grub.cfg
	@sed -i 's/panic=10/panic=10 nextyos.test_lowmem=1/' $(BUILD)/lowmem-grub.cfg
	@mcopy -o -i $(BUILD)/lowmem-esp.fat $(BUILD)/lowmem-grub.cfg ::/EFI/BOOT/grub.cfg
	@cp $(DISK_IMAGE) $(BUILD)/nextyOS-lowmem-linux.img
	@dd if=$(BUILD)/lowmem-esp.fat of=$(BUILD)/nextyOS-lowmem-linux.img bs=1M seek=1 conv=notrunc status=none
	@set +e; NEXTYOS_STRICT_SMOKE=1 timeout 60 qemu-system-x86_64 -cpu $(QEMU_CPU) -machine pc,accel=tcg -m 32M -smp 1 -drive if=pflash,format=raw,readonly=on,file="$(OVMF_CODE)" -drive if=ide,format=raw,file=$(BUILD)/nextyOS-lowmem-linux.img -display none -monitor none -serial file:$(BUILD)/qemu-lowmem-linux.log; rc=$$?; set -e; test $$rc -eq 124 -o $$rc -eq 0
	@grep -Fq "[LOWMEM] Linux terminal userspace PASS" $(BUILD)/qemu-lowmem-linux.log
	@grep -Fq "[TEST] kot: PASS" $(BUILD)/qemu-lowmem-linux.log
	@grep -Fq "[TEST] nextyfetch: PASS" $(BUILD)/qemu-lowmem-linux.log
	@grep -Fq "[INIT] Interactive terminal ready" $(BUILD)/qemu-lowmem-linux.log
	@grep -Fq "[LOWMEM] MemTotal:" $(BUILD)/qemu-lowmem-linux.log
	@! grep -Eiq 'Out of memory|oom-kill|Killed process' $(BUILD)/qemu-lowmem-linux.log
	@dd if=$(DISK_IMAGE) of=$(BUILD)/lowmem-rescue-esp.fat bs=1M skip=1 count=255 status=none
	@grub-editenv $(BUILD)/lowmem-rescue-grubenv create
	@grub-editenv $(BUILD)/lowmem-rescue-grubenv set boot_pending=1
	@mcopy -o -i $(BUILD)/lowmem-rescue-esp.fat $(BUILD)/lowmem-rescue-grubenv ::/EFI/BOOT/grubenv
	@cp $(DISK_IMAGE) $(BUILD)/nextyOS-lowmem-rescue.img
	@dd if=$(BUILD)/lowmem-rescue-esp.fat of=$(BUILD)/nextyOS-lowmem-rescue.img bs=1M seek=1 conv=notrunc status=none
	@set +e; timeout 25 qemu-system-x86_64 -cpu $(QEMU_CPU) -machine pc,accel=tcg -m 32M -smp 1 -drive if=pflash,format=raw,readonly=on,file="$(OVMF_CODE)" -drive if=ide,format=raw,file=$(BUILD)/nextyOS-lowmem-rescue.img -display none -monitor none -serial file:$(BUILD)/qemu-lowmem-rescue.log -no-reboot; rc=$$?; set -e; test $$rc -eq 124 -o $$rc -eq 0
	@grep -q "boot_pending=1 read from writable ESP" $(BUILD)/qemu-lowmem-rescue.log
	@grep -q "NEXTYOS RESCUE KERNEL" $(BUILD)/qemu-lowmem-rescue.log
	@! grep -Eiq 'Out of memory|oom-kill|Killed process' $(BUILD)/qemu-lowmem-rescue.log
	@echo "32 MiB Linux + Rescue acceptance checks passed."

clean:
	@rm -rf $(BUILD) target c/nexty-hwprobe

distclean: clean
	@rm -rf $(DOWNLOADS) $(SOURCES)
