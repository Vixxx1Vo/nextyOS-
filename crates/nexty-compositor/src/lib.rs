//! Native/glibc compositor foundation.
//!
//! The Smithay DRM/GBM/libinput feature set is deliberately isolated from the
//! static musl workspace. This crate currently provides resource preflight,
//! output-mode policy, and an event-driven redraw scheduler. The DRM connector
//! scanner, session setup, Wayland display loop, and renderer integration are
//! the next implementation stage; this crate does not yet start a compositor.

use std::{collections::BTreeSet, fs, path::Path};

/// A mode reported by a DRM connector (refresh rate is in millihertz).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct OutputMode {
    pub width: u32,
    pub height: u32,
    pub refresh_millihz: u32,
}

/// Return unique, sane refresh rates advertised by the connector.
pub fn supported_refresh_rates(modes: impl IntoIterator<Item = OutputMode>) -> Vec<u32> {
    let rates: BTreeSet<u32> = modes
        .into_iter()
        .filter(|m| m.width > 0 && m.height > 0 && m.refresh_millihz > 0)
        .map(|m| m.refresh_millihz)
        .collect();
    rates.into_iter().collect()
}

/// Dirty-bit scheduler: input/configure/damage events request a frame.
/// The event loop should call take_frame_request after dispatching events;
/// it returns false while idle, so no timer-driven redraw loop is needed.
#[derive(Debug, Default)]
pub struct ZeroIdleRedraw {
    dirty: bool,
}

impl ZeroIdleRedraw {
    pub fn request_frame(&mut self) {
        self.dirty = true;
    }

    pub fn take_frame_request(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn is_idle(&self) -> bool {
        !self.dirty
    }
}

/// Read MemAvailable from procfs. The threshold is configurable in MiB.
pub fn available_memory_mib(proc_meminfo: impl AsRef<Path>) -> Result<u64, String> {
    let contents = fs::read_to_string(proc_meminfo.as_ref())
        .map_err(|e| format!("cannot read {}: {e}", proc_meminfo.as_ref().display()))?;
    let kib = contents
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))
        .and_then(|value| value.split_whitespace().next())
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| "MemAvailable is absent from /proc/meminfo".to_owned())?;
    Ok(kib / 1024)
}

/// Returns an optional localized warning when available RAM is below the GUI
/// threshold. Default is 512 MiB; callers must refuse session startup on Some.
pub fn gui_memory_warning(
    available_mib: u64,
    required_mib: u64,
    locales: impl AsRef<Path>,
    language: &str,
) -> Option<String> {
    if available_mib >= required_mib {
        return None;
    }
    let catalog = nexty_i18n::Catalog::load(language, locales).ok()?;
    Some(catalog.format(
        "gui_memory_low",
        &[
            ("available_mib", &available_mib.to_string()),
            ("required_mib", &required_mib.to_string()),
        ],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_idle_redraw_sleeps_until_an_event_marks_damage() {
        let mut scheduler = ZeroIdleRedraw::default();
        assert!(scheduler.is_idle());
        assert!(!scheduler.take_frame_request());
        scheduler.request_frame();
        assert!(scheduler.take_frame_request());
        assert!(!scheduler.take_frame_request());
    }

    #[test]
    fn refresh_rates_are_unique_and_reject_invalid_modes() {
        let modes = [
            OutputMode { width: 1920, height: 1080, refresh_millihz: 60000 },
            OutputMode { width: 1920, height: 1080, refresh_millihz: 120000 },
            OutputMode { width: 1280, height: 720, refresh_millihz: 60000 },
            OutputMode { width: 0, height: 1080, refresh_millihz: 144000 },
        ];
        assert_eq!(supported_refresh_rates(modes), vec![60000, 120000]);
    }

    #[test]
    fn gui_warning_is_localized_and_thresholded() {
        let locales = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales");
        assert!(gui_memory_warning(128, 512, &locales, "ru").unwrap().contains("Недостаточно"));
        assert!(gui_memory_warning(1024, 512, &locales, "ru").is_none());
    }
}
