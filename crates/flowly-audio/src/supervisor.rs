use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait};

use crate::EngineError;

#[derive(Debug, Clone)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
    pub default_sample_rate: u32,
}

/// Device Supervisor for output selection, `device-lost` detection, and
/// sample-rate change recovery without restarting the application.
pub struct DeviceSupervisor {
    selected_device_name: Option<String>,
    device_lost: Arc<AtomicBool>,
    active_sample_rate: u32,
    reconnect_count: AtomicU64,
}

impl DeviceSupervisor {
    pub fn new() -> Self {
        Self {
            selected_device_name: None,
            device_lost: Arc::new(AtomicBool::new(false)),
            active_sample_rate: 48_000,
            reconnect_count: AtomicU64::new(0),
        }
    }

    pub fn device_lost_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.device_lost)
    }

    pub fn mark_device_recovered(&mut self, sample_rate: u32) {
        self.device_lost.store(false, Ordering::Release);
        self.active_sample_rate = sample_rate.max(1);
    }

    pub fn record_reconnect(&self) -> u64 {
        self.reconnect_count.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn reconnect_count(&self) -> u64 {
        self.reconnect_count.load(Ordering::Acquire)
    }

    pub fn selected_device_name(&self) -> Option<&str> {
        self.selected_device_name.as_deref()
    }

    pub fn set_selected_device(&mut self, name: Option<String>) {
        self.selected_device_name = name;
    }

    pub fn active_sample_rate(&self) -> u32 {
        self.active_sample_rate
    }

    pub fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }

    pub fn resolve_device(&self) -> Result<(cpal::Device, u32), EngineError> {
        let host = cpal::default_host();
        let device = if let Some(target_name) = self.selected_device_name.as_deref() {
            host.output_devices()
                .map_err(|e| EngineError::Device(e.to_string()))?
                .find(|d| {
                    d.description()
                        .map(|desc| desc.name() == target_name)
                        .unwrap_or(false)
                })
                .ok_or_else(|| {
                    EngineError::Device(format!("Output device not found: {target_name}"))
                })?
        } else {
            host.default_output_device()
                .ok_or_else(|| EngineError::Device("No default audio output device".to_string()))?
        };

        let cfg = device
            .default_output_config()
            .map_err(|e| EngineError::Device(e.to_string()))?;
        Ok((device, cfg.sample_rate().max(1)))
    }

    pub fn sample_rate_changed(&self) -> bool {
        if let Ok((_, rate)) = self.resolve_device() {
            rate != self.active_sample_rate
        } else {
            false
        }
    }
}

impl Default for DeviceSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

pub fn list_output_devices() -> Result<Vec<AudioDeviceInfo>, EngineError> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.description().ok())
        .map(|d| d.name().to_string());
    let devices = host
        .output_devices()
        .map_err(|e| EngineError::Device(e.to_string()))?;

    let mut result = Vec::new();
    for dev in devices {
        if let Ok(desc) = dev.description() {
            let name = desc.name().to_string();
            let is_default = default_name.as_deref() == Some(name.as_str());
            let default_sample_rate = dev
                .default_output_config()
                .map(|c| c.sample_rate().max(1))
                .unwrap_or(48_000);
            result.push(AudioDeviceInfo {
                name,
                is_default,
                default_sample_rate,
            });
        }
    }
    Ok(result)
}
