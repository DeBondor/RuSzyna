// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14shaders.cpp (driver string)
//! The graphics card's crash guard for `rsz-render`, backed by [`rsz_launcher_core::run::DriverGuard`] in a mutex.
//!
//! The driver string names the graphics interface, PCI ids, card, driver version and game build, so an update of either the
//! driver or the game tries every effect again by itself. Before each step the log names what is being prepared; every line
//! goes to the system at once ([`rsz_launcher_core::run::LogFile`] holds nothing back), so a silent exit leaves the place behind.

use std::sync::{Arc, Mutex, PoisonError};

use rsz_launcher_core::run::{DriverGuard, Outcome};
use rsz_launcher_core::system::Hardware;
use rsz_render::Gpu;
use rsz_vfs::UserDir;

#[derive(Debug)]
struct Inner {
    logs: Option<UserDir>,
    build: String,
    driver: Option<String>,
    guard: Option<DriverGuard>,
}

/// Bridges [`rsz_render::DriverGuard`] to [`rsz_launcher_core::run::DriverGuard`] behind a mutex.
#[derive(Debug)]
pub struct CardGuard {
    inner: Mutex<Inner>,
}

impl CardGuard {
    /// Creates a guard backed by `logs`, ready to be passed in [`rsz_render::GpuOptions::guard`] and bound once the card is known.
    pub fn new(logs: Option<UserDir>, build: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner {
                logs,
                build: build.into(),
                driver: None,
                guard: None,
            }),
        })
    }

    /// Opens the on-disk guard for the chosen graphics card and driver.
    pub fn bind(&self, gpu: &Gpu) {
        let info = gpu.adapter.get_info();
        let os_driver = os_driver_for(&info);
        self.bind_with(&DriverInfo::of(&info), os_driver.as_deref());
    }

    /// Opens the on-disk guard with an explicit adapter description and OS driver version.
    pub fn bind_with(&self, info: &DriverInfo<'_>, os_driver: Option<&str>) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let driver = driver_id(info, os_driver, &inner.build);
        inner.driver = Some(driver.clone());
        let Some(logs) = inner.logs.clone() else {
            return;
        };
        match DriverGuard::open(logs, &driver) {
            Ok(guard) => {
                let crashed: Vec<&str> = guard.crashed().collect();
                if !crashed.is_empty() {
                    tracing::warn!(
                        driver = %driver,
                        effects = %crashed.join(", "),
                        "effects left out after earlier driver crashes"
                    );
                }
                inner.guard = Some(guard);
            }
            Err(failure) => {
                tracing::warn!("the driver crash guard can't be opened: {failure}");
            }
        }
    }

    /// Forgets every recorded crash of the driver so that all effects are tried again.
    pub fn forget(&self) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(logs) = inner.logs.clone() else {
            return true;
        };
        if let Err(failure) = DriverGuard::forget(&logs) {
            tracing::warn!("the driver crash records can't be cleared: {failure}");
            return false;
        }
        if let Some(driver) = inner.driver.clone() {
            match DriverGuard::open(logs, &driver) {
                Ok(guard) => inner.guard = Some(guard),
                Err(failure) => {
                    tracing::warn!("the driver crash guard can't be reopened: {failure}");
                    inner.guard = None;
                    return false;
                }
            }
        } else {
            inner.guard = None;
        }
        true
    }
}

impl rsz_render::DriverGuard for CardGuard {
    fn run(&self, key: &str, make: &mut dyn FnMut()) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(guard) = &mut inner.guard else {
            tracing::info!(effect = key, "preparing graphics effect");
            make();
            return true;
        };
        if guard.is_crashed(key) {
            return false;
        }
        tracing::info!(effect = key, "preparing graphics effect");
        let mut ran = false;
        match guard.run(key, || {
            ran = true;
            make();
        }) {
            Ok(Outcome::Made(())) => true,
            Ok(Outcome::Skipped) => false,
            Err(failure) => {
                tracing::warn!("the driver crash guard failed for {key}: {failure}");
                if !ran {
                    make();
                }
                true
            }
        }
    }
}

/// The parts of [`wgpu::AdapterInfo`] which tell one driver or card from another.
#[derive(Clone, Copy, Debug)]
pub struct DriverInfo<'a> {
    /// Graphics interface (Vulkan, DX12, Metal).
    pub backend: wgpu::Backend,
    /// PCI vendor id.
    pub vendor: u32,
    /// PCI device id.
    pub device: u32,
    /// Card name.
    pub name: &'a str,
    /// Driver name from the graphics API.
    pub driver: &'a str,
    /// Driver version string from the graphics API.
    pub driver_info: &'a str,
}

impl<'a> DriverInfo<'a> {
    /// Takes the fields from a `wgpu` adapter description.
    pub fn of(info: &'a wgpu::AdapterInfo) -> Self {
        Self {
            backend: info.backend,
            vendor: info.vendor,
            device: info.device,
            name: &info.name,
            driver: &info.driver,
            driver_info: &info.driver_info,
        }
    }
}

/// Identifies a graphics card, its backend, its driver version and the game build.
pub fn driver_id(info: &DriverInfo<'_>, os_driver: Option<&str>, build: &str) -> String {
    let mut parts = vec![format!(
        "{} {:04x}:{:04x} {}",
        info.backend, info.vendor, info.device, info.name
    )];
    let api = [info.driver.trim(), info.driver_info.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if !api.is_empty() {
        parts.push(api);
    }
    if let Some(driver) = os_driver.map(str::trim).filter(|driver| !driver.is_empty()) {
        parts.push(format!("driver {driver}"));
    }
    if !build.trim().is_empty() {
        parts.push(format!("build {}", build.trim()));
    }
    parts.join(" | ")
}

/// Looks up the OS driver version for this adapter by its PCI vendor and device ids.
fn os_driver_for(info: &wgpu::AdapterInfo) -> Option<String> {
    if info.vendor == 0 && info.device == 0 {
        return None;
    }
    Hardware::cards_of_this_computer()
        .into_iter()
        .find(|card| card.vendor == info.vendor && card.device == info.device)
        .and_then(|card| card.driver)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_render::DriverGuard as _;

    fn adapter(driver_info: &str) -> DriverInfo<'_> {
        DriverInfo {
            backend: wgpu::Backend::Vulkan,
            vendor: 0x1002,
            device: 0x7550,
            name: "Test Card",
            driver: "Test Driver",
            driver_info,
        }
    }

    #[test]
    fn driver_id_changes_with_driver_or_game_update() {
        let base = driver_id(&adapter("26.10.2"), Some("32.0.31044.16"), "0.1.0");
        let newer_driver = driver_id(&adapter("26.11.1"), Some("32.0.31044.16"), "0.1.0");
        let newer_os = driver_id(&adapter("26.10.2"), Some("32.0.32000.0"), "0.1.0");
        let newer_game = driver_id(&adapter("26.10.2"), Some("32.0.31044.16"), "0.2.0");
        assert_ne!(base, newer_driver);
        assert_ne!(base, newer_os);
        assert_ne!(base, newer_game);
        assert!(base.contains("driver 32.0.31044.16"));
        assert!(base.contains("build 0.1.0"));
    }

    #[test]
    fn crashed_effect_is_skipped_until_forgotten_or_updated() {
        let folder = tempfile::tempdir().unwrap();
        let logs = UserDir::open(&folder.path().join("logs"), &[]).unwrap();
        let info = adapter("26.10.2");
        let driver = driver_id(&info, Some("32.0.31044.16"), "0.1.0");

        // two crashed runs leave the attempt behind twice
        for _ in 0..2 {
            let _ = DriverGuard::open(logs.clone(), &driver).unwrap();
            logs.write(
                "driver_attempt.txt",
                format!("{driver}\twindscreen 0123456789abcdef\n").as_bytes(),
            )
            .unwrap();
        }
        let guard = CardGuard::new(Some(logs.clone()), "0.1.0");
        guard.bind_with(&info, Some("32.0.31044.16"));
        let mut called = 0;
        assert!(!guard.run("windscreen 0123456789abcdef", &mut || called += 1));
        assert_eq!(called, 0);
        // another effect still runs
        assert!(guard.run("particles 0123456789abcdef", &mut || called += 1));
        assert_eq!(called, 1);

        // one press forgets and runs it again
        assert!(guard.forget());
        assert!(guard.run("windscreen 0123456789abcdef", &mut || called += 1));
        assert_eq!(called, 2);

        // a driver update or a game update tries it again by itself
        logs.write(
            "driver_crashes.txt",
            format!("{driver}\twindscreen 0123456789abcdef\n").as_bytes(),
        )
        .unwrap();
        let updated_driver = CardGuard::new(Some(logs.clone()), "0.1.0");
        updated_driver.bind_with(&adapter("26.11.1"), Some("32.0.32000.0"));
        assert!(updated_driver.run("windscreen 0123456789abcdef", &mut || called += 1));
        assert_eq!(called, 3);

        let updated_game = CardGuard::new(Some(logs), "0.2.0");
        updated_game.bind_with(&info, Some("32.0.31044.16"));
        assert!(updated_game.run("windscreen 0123456789abcdef", &mut || called += 1));
        assert_eq!(called, 4);
    }
}
