//! A start that dies while the GPU driver loads (#40, #59: an access violation inside a Vulkan or
//! OpenGL driver DLL) can't be caught: the process is gone before any Rust error handling runs.
//! So each start leaves a marker in the settings folder until its graphics are up; a start that
//! finds the marker of one that never got there uses safe graphics ([`configure_safe`]: on
//! Windows DirectX 12 alone on its software adapter), and the window opens.
//!
//! `--safe-graphics` or `TURAPPT_SAFE_GRAPHICS=1` asks for safe graphics outright.

use std::path::{Path, PathBuf};

use eframe::egui_wgpu::{WgpuSetupCreateNew, wgpu};

/// The marker's file name in the settings folder.
const MARKER: &str = "graphics-starting";

/// One start's marker: [`Guard::started`] removes it once the graphics are up.
pub struct Guard {
    marker: Option<PathBuf>,
}

impl Guard {
    /// Whether to start on safe graphics, and the guard of this start. `dir` is the settings
    /// folder (none: no marker, nothing remembered); `asked` is the flag or variable.
    pub fn begin(dir: Option<&Path>, asked: bool) -> (bool, Guard) {
        let Some(dir) = dir else { return (asked, Guard { marker: None }) };
        let marker = dir.join(MARKER);
        let crashed = marker.exists();
        if crashed {
            log::warn!("graphics: the last start ended while loading the GPU driver; starting on safe graphics");
        }
        if let Err(e) = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&marker, b"")) {
            log::warn!("graphics: no start-up marker ({e})");
            return (asked || crashed, Guard { marker: None });
        }
        (asked || crashed, Guard { marker: Some(marker) })
    }

    /// The graphics are up: the next start draws on the GPU as usual.
    pub fn started(&self) {
        if let Some(marker) = &self.marker {
            let _ = std::fs::remove_file(marker);
        }
    }
}

/// The backends safe graphics starts on. Windows: DirectX 12 alone, so no Vulkan or OpenGL vendor
/// driver is loaded (the crashes happened inside those), and DirectX 12 always has WARP, its
/// software adapter. Elsewhere: the platform's `usual` backends.
fn safe_backends(windows: bool, usual: wgpu::Backends) -> wgpu::Backends {
    if windows { wgpu::Backends::DX12 } else { usual }
}

/// The adapter safe graphics draws on: a software one when there is one, else the first.
fn safe_adapter_index(types: &[wgpu::DeviceType]) -> Option<usize> {
    types.iter().position(|t| *t == wgpu::DeviceType::Cpu).or(if types.is_empty() { None } else { Some(0) })
}

/// The usual GPU choices ([`craft::gpu::configure`]), then [`safe_backends`] and a software
/// adapter ([`safe_adapter_index`]): slower drawing, but the window opens.
pub fn configure_safe(setup: &mut WgpuSetupCreateNew) {
    craft::gpu::configure(setup);
    setup.instance_descriptor.backends = safe_backends(cfg!(windows), setup.instance_descriptor.backends);
    setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, _surface| {
        let types: Vec<_> = adapters.iter().map(|a| a.get_info().device_type).collect();
        let chosen = safe_adapter_index(&types).and_then(|i| adapters.get(i)).cloned().ok_or_else(|| "no graphics adapter".to_string())?;
        log::info!("graphics: safe graphics on {:?} ({:?})", chosen.get_info().name, chosen.get_info().device_type);
        Ok(chosen)
    }));
}

/// Safe graphics asked for by `--safe-graphics` among `args` or by `TURAPPT_SAFE_GRAPHICS`.
pub fn asked(args: &[String], env: Option<&str>) -> bool {
    args.iter().any(|a| a == "--safe-graphics") || env.is_some_and(|v| !v.is_empty() && v != "0")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// #40, #59: a start that crashed while loading the driver is followed by one on safe
    /// graphics, and a start that got its window up leaves the next one on the GPU.
    #[test]
    fn a_start_after_a_graphics_crash_uses_safe_graphics() {
        let dir = std::env::temp_dir().join(format!("turappt-graphics-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (safe, first) = Guard::begin(Some(&dir), false);
        assert!(!safe, "a first start draws on the GPU");
        // The process dies here: `started` never runs.
        drop(first);
        let (safe, second) = Guard::begin(Some(&dir), false);
        assert!(safe, "the start after a crash uses safe graphics");
        second.started();
        let (safe, third) = Guard::begin(Some(&dir), false);
        assert!(!safe, "once a start got its graphics up, the next draws on the GPU again");
        third.started();
        assert!(Guard::begin(Some(&dir), true).0, "asked for outright");
        assert!(Guard::begin(None, true).0 && !Guard::begin(None, false).0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Safe graphics keeps Windows off the Vulkan and OpenGL drivers and draws on a software adapter.
    #[test]
    fn safe_graphics_avoids_the_gpu_drivers() {
        use wgpu::{Backends, DeviceType};
        assert_eq!(safe_backends(true, Backends::DX12 | Backends::GL | Backends::VULKAN), Backends::DX12);
        assert_eq!(safe_backends(false, Backends::METAL), Backends::METAL);
        assert_eq!(safe_adapter_index(&[DeviceType::IntegratedGpu, DeviceType::Cpu]), Some(1));
        assert_eq!(safe_adapter_index(&[DeviceType::DiscreteGpu]), Some(0));
        assert_eq!(safe_adapter_index(&[]), None);
    }

    #[test]
    fn the_flag_and_the_variable_ask_for_safe_graphics() {
        assert!(asked(&["deck.pptx".into(), "--safe-graphics".into()], None));
        assert!(asked(&[], Some("1")));
        assert!(!asked(&[], Some("0")) && !asked(&[], Some("")) && !asked(&["deck.pptx".into()], None));
    }
}
