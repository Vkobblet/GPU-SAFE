// Driver API ABI only. The driver owns a private context on the calling thread.
use crate::benchmark::{Workload, reference};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
type Device = c_int;
type DevicePtr = u64;
type CuResult = c_int;
const BLOCKS: u32 = 256;
const THREADS: u32 = 128;
const RESULTS: u32 = BLOCKS * THREADS;
const NOT_READY: CuResult = 600;

macro_rules! driver_api {
    ($($field:ident = $name:literal : fn($($arg:ty),*) -> $ret:ty;)*) => {
        struct Api {
            $($field: unsafe extern "system" fn($($arg),*) -> $ret,)*
            _library: Library,
        }

        impl Api {
            fn open() -> Result<Self, String> {
                let library = load_driver()?;
                Ok(Self {
                    // Signatures match the NVIDIA CUDA Driver API. The library
                    // remains loaded for the lifetime of every copied symbol.
                    $($field: unsafe {
                        *library.get(concat!($name, "\0").as_bytes())
                            .map_err(|error| format!("{}: {error}", $name))?
                    },)*
                    _library: library,
                })
            }
        }
    };
}

driver_api! {
    init = "cuInit": fn(c_uint) -> CuResult;
    device = "cuDeviceGetByPCIBusId": fn(*mut Device, *const c_char) -> CuResult;
    uuid = "cuDeviceGetUuid_v2": fn(*mut [u8; 16], Device) -> CuResult;
    create = "cuCtxCreate_v2": fn(*mut Handle, c_uint, Device) -> CuResult;
    destroy = "cuCtxDestroy_v2": fn(Handle) -> CuResult;
    module_load = "cuModuleLoadData": fn(*mut Handle, *const c_void) -> CuResult;
    function = "cuModuleGetFunction": fn(*mut Handle, Handle, *const c_char) -> CuResult;
    allocate = "cuMemAlloc_v2": fn(*mut DevicePtr, usize) -> CuResult;
    launch = "cuLaunchKernel": fn(Handle, u32, u32, u32, u32, u32, u32, u32, Handle, *mut *mut c_void, *mut *mut c_void) -> CuResult;
    query = "cuStreamQuery": fn(Handle) -> CuResult;
    copy_to_host = "cuMemcpyDtoH_v2": fn(*mut c_void, DevicePtr, usize) -> CuResult;
    error_name = "cuGetErrorName": fn(CuResult, *mut *const c_char) -> CuResult;
}

fn load_driver() -> Result<Library, String> {
    #[cfg(windows)]
    let result = unsafe {
        // CUDA's installed driver DLL is a Windows system library.
        libloading::os::windows::Library::load_with_flags(
            "nvcuda.dll",
            libloading::os::windows::LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .map(Into::into)
    };
    #[cfg(target_os = "linux")]
    let result = unsafe { Library::new("libcuda.so.1") };
    result.map_err(|error| format!("CUDA: {error}"))
}

impl Api {
    fn check(&self, status: CuResult, operation: &str) -> Result<(), String> {
        if status == 0 {
            return Ok(());
        }
        let mut name = null();
        // CUDA provides a driver-owned NUL-terminated constant on success.
        let result = unsafe { (self.error_name)(status, &mut name) };
        let name = if result == 0 && !name.is_null() {
            unsafe { CStr::from_ptr(name) }
                .to_string_lossy()
                .into_owned()
        } else {
            status.to_string()
        };
        Err(format!("{operation}: {name}"))
    }
}

pub struct Cuda {
    api: Api,
    context: Handle,
    kernel: Handle,
    output: DevicePtr,
}

impl Cuda {
    pub fn new(pci: &str, nvml_uuid: &str) -> Result<Self, String> {
        let api = Api::open()?;
        let pci = CString::new(pci).map_err(|error| error.to_string())?;
        let mut device = 0;
        let mut uuid = [0; 16];
        // No driver calls leave this worker thread. Every output uses valid
        // writable storage, and borrowed strings outlive their respective calls.
        unsafe {
            api.check((api.init)(0), "cuInit")?;
            api.check(
                (api.device)(&mut device, pci.as_ptr()),
                "cuDeviceGetByPCIBusId",
            )?;
            api.check((api.uuid)(&mut uuid, device), "cuDeviceGetUuid_v2")?;
        }
        if !matches_uuid(nvml_uuid, uuid) {
            return Err("NVML/CUDA GPU UUID mismatch".to_owned());
        }

        let mut cuda = Self {
            api,
            context: null_mut(),
            kernel: null_mut(),
            output: 0,
        };
        let mut module = null_mut();
        let ptx = concat!(include_str!("mix.ptx"), "\0");
        // Creating a private context makes it current. Its destructor also
        // releases the module and its allocations after partial initialization.
        unsafe {
            let api = &cuda.api;
            api.check((api.create)(&mut cuda.context, 0, device), "cuCtxCreate_v2")?;
            api.check(
                (api.module_load)(&mut module, ptx.as_ptr().cast()),
                "cuModuleLoadData",
            )?;
            api.check(
                (api.function)(&mut cuda.kernel, module, c"mix_batch".as_ptr()),
                "cuModuleGetFunction",
            )?;
            api.check(
                (api.allocate)(&mut cuda.output, RESULTS as usize * 4),
                "cuMemAlloc_v2",
            )?;
        }
        Ok(cuda)
    }
}

fn matches_uuid(expected: &str, bytes: [u8; 16]) -> bool {
    use std::fmt::Write as _;
    let mut actual = String::from("GPU-");
    for (index, byte) in bytes.into_iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            actual.push('-');
        }
        let _ = write!(actual, "{byte:02x}");
    }
    actual.eq_ignore_ascii_case(expected)
}

impl Workload for Cuda {
    fn launch(&mut self, mut seed: u32) -> Result<(), String> {
        let mut params = [
            &raw mut self.output as *mut c_void,
            &raw mut seed as *mut c_void,
        ];
        // The driver copies the two kernel parameters before returning. The
        // grid dimensions guarantee one write per allocated u32.
        let status = unsafe {
            (self.api.launch)(
                self.kernel,
                BLOCKS,
                1,
                1,
                THREADS,
                1,
                1,
                0,
                null_mut(),
                params.as_mut_ptr(),
                null_mut(),
            )
        };
        self.api.check(status, "cuLaunchKernel")
    }

    fn collect(&mut self, seed: u32) -> Result<Option<u32>, String> {
        let status = unsafe { (self.api.query)(null_mut()) };
        if status == NOT_READY {
            return Ok(None);
        }
        self.api.check(status, "cuStreamQuery")?;
        // Both offsets are within the output buffer. The stream is complete.
        for index in [0, RESULTS - 1] {
            let mut observed = 0u32;
            let status = unsafe {
                (self.api.copy_to_host)(
                    (&raw mut observed).cast(),
                    self.output + u64::from(index) * 4,
                    4,
                )
            };
            self.api.check(status, "cuMemcpyDtoH_v2")?;
            if observed != reference(seed, index) {
                return Err("CUDA result differs from the CPU reference".to_owned());
            }
        }
        Ok(Some(RESULTS))
    }
}

impl Drop for Cuda {
    fn drop(&mut self) {
        if !self.context.is_null() {
            // Context and allocations are private and destroyed before unload.
            unsafe { (self.api.destroy)(self.context) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pci_match_alone_is_insufficient() {
        let bytes = [0x12; 16];
        assert!(matches_uuid(
            "GPU-12121212-1212-1212-1212-121212121212",
            bytes
        ));
        assert!(!matches_uuid(
            "GPU-12121212-1212-1212-1212-121212121211",
            bytes
        ));
    }
}
