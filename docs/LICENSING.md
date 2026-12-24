# Third-party licensing policy

Original nextyOS source code is Apache-2.0. Third-party components retain their
upstream licenses. A distro image is a collection of separately licensed works.

Before each release:
1. Resolve exact source revisions and package versions.
2. Generate an SPDX or CycloneDX SBOM.
3. Preserve upstream copyright and license files.
4. Include GPL source or a compliant written source offer where required.
5. Audit firmware redistribution terms individually.
6. Verify Rust crate licenses from the resolved lockfile.
7. Do not treat NOTICE as a substitute for license texts or source obligations.

Linux kernel: GPL-2.0-only WITH Linux-syscall-note, subject to per-file notices.
GRUB: GPL-3.0-or-later, subject to component-specific exceptions/notices.
Alpine, Fedora, Arch, Rust crates, firmware, Mesa, Wayland, PipeWire, and other
bundled projects have package-specific licenses.
