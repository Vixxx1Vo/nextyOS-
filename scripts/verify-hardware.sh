#!/bin/sh
set -eu
printf '%s\n' 'nextyOS hardware probe'
uname -m
for module in i915 xe amdgpu nouveau intel_vpu amdxdna i8042 usbhid ehci_hcd ohci_hcd uhci_hcd; do
  if [ -d "/sys/module/$module" ]; then printf 'loaded: %s\n' "$module"; fi
done
if [ -d /dev/accel ]; then ls -l /dev/accel; else echo 'NPU nodes: unavailable'; fi
if [ -d /sys/class/watchdog ]; then ls -l /sys/class/watchdog; else echo 'watchdog: unavailable'; fi
