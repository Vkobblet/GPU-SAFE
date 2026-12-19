use crate::benchmark::Sample;
use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use nvml_wrapper::enums::device::SampleValue;
use nvml_wrapper::structs::device::FieldId;
use nvml_wrapper::sys_exports::field_id::NVML_FI_DEV_MEMORY_TEMP;
use nvml_wrapper::{Device, Nvml, error::NvmlError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct Adapter {
    pub name: String,
    pub uuid: String,
    pub pci: String,
}

pub fn open() -> Result<Nvml, String> {
    #[cfg(windows)]
    let result = {
        use std::{ffi::OsString, path::PathBuf};
        unsafe extern "system" {
            fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
        }
        use std::os::windows::ffi::OsStringExt as _;
        let mut buffer = [0; 1024];
        // Windows supplies the system directory independently of environment variables.
        let count =
            unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        if count == 0 || count >= buffer.len() {
            return Err("GetSystemDirectoryW: unavailable".to_owned());
        }
        let path = PathBuf::from(OsString::from_wide(&buffer[..count])).join("nvml.dll");
        Nvml::builder().lib_path(path.as_os_str()).init()
    };
    #[cfg(target_os = "linux")]
    let result = Nvml::init();
    result.map_err(|error| format!("NVML: {error}"))
}

pub fn adapters(nvml: &Nvml) -> Result<Vec<Adapter>, NvmlError> {
    (0..nvml.device_count()?)
        .map(|index| {
            let device = nvml.device_by_index(index)?;
            Ok(Adapter {
                name: device.name()?,
                uuid: device.uuid()?,
                pci: device.pci_info()?.bus_id,
            })
        })
        .collect()
}

fn optional<T>(value: Result<T, NvmlError>) -> Result<Option<T>, NvmlError> {
    match value {
        Ok(value) => Ok(Some(value)),
        Err(NvmlError::NotSupported | NvmlError::FunctionNotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

fn memory_temperature(device: &Device<'_>) -> Result<Option<u32>, String> {
    let request = FieldId(NVML_FI_DEV_MEMORY_TEMP);
    let Some(fields) = optional(device.field_values_for(&[request])).map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let field = fields
        .into_iter()
        .next()
        .ok_or("NVML did not return the VRAM field")?
        .map_err(|error| error.to_string())?;
    let Some(value) = optional(field.value).map_err(|error| error.to_string())? else {
        return Ok(None);
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?;
    let age = now.as_micros() as i128 - i128::from(field.timestamp);
    if !(-500_000..=2_000_000).contains(&age) {
        return Err("NVML VRAM timestamp is stale or invalid".to_owned());
    }
    let value = match value {
        SampleValue::U32(value) => Some(value),
        SampleValue::U64(value) => u32::try_from(value).ok(),
        SampleValue::I64(value) => u32::try_from(value).ok(),
        SampleValue::F64(_) => None,
    };
    value
        .map(Some)
        .ok_or_else(|| "NVML VRAM field has an invalid value".to_owned())
}

pub fn sample(device: &Device<'_>) -> Result<Sample, String> {
    let started = Instant::now();
    let nvml_error = |error: NvmlError| format!("NVML: {error}");
    let gpu_c = device
        .temperature(TemperatureSensor::Gpu)
        .map_err(nvml_error)?;
    let memory_c = memory_temperature(device)?;
    let power_mw = device.power_usage().map_err(nvml_error)?;
    let fan_percent = optional(device.fan_speed(0)).map_err(nvml_error)?;
    let utilization = device.utilization_rates().map_err(nvml_error)?.gpu;
    let energy_mj = optional(device.total_energy_consumption()).map_err(nvml_error)?;
    Ok(Sample {
        started,
        gpu_c,
        memory_c,
        power_mw,
        utilization,
        fan_percent,
        energy_mj,
    })
}
