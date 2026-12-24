# nexty-compositor

nexty-compositor is a separate native/glibc Rust crate. It depends on
Smithay 0.7.0 with DRM, GBM, libinput, udev, libseat, Wayland server, and
Pixman renderer features. It is intentionally excluded from the static musl
workspace because these features require host graphics/session libraries.

## Current implementation boundary

Implemented:
- Event-driven dirty-bit scheduler for Zero Idle Redraw (no periodic frame
  timer; input/configure/damage events request the next frame).
- Output mode policy that filters invalid modes and returns unique advertised
  refresh rates in millihertz.
- MemAvailable preflight and localized GUI-memory warning via nexty-i18n.

Not yet implemented:
- DRM connector discovery and mapping of physical KMS modes into OutputMode.
- Applying a selected mode through Smithay's DRM output pipeline.
- libseat session acquisition, libinput event dispatch, Wayland client
  lifecycle, rendering, and compositor startup.

The native crate must be built on a glibc Linux host with Smithay's enabled
system dependencies installed (libudev, libinput, libgbm, libseat, Wayland
development files, and a C toolchain). Do not add it to the static musl
workspace build.

The default GUI memory threshold is 512 MiB available RAM. A future config
setting may override it; the low-memory terminal/rescue profile does not start
the compositor.
