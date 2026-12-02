//! Small OS-specific helpers.

/// CPU limiter: lower (or restore) the priority of the Lumox process so other
/// apps and games get the CPU first. Only implemented on Windows for now.
pub fn set_low_priority(low: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
        };
        let class = if low {
            BELOW_NORMAL_PRIORITY_CLASS
        } else {
            NORMAL_PRIORITY_CLASS
        };
        // SAFETY: GetCurrentProcess returns a pseudo-handle that is always valid
        // for the calling process; SetPriorityClass only changes its scheduling class.
        let ok = unsafe { SetPriorityClass(GetCurrentProcess(), class) };
        if ok == 0 {
            tracing::warn!("Could not change process priority");
        } else {
            tracing::info!(
                "Process priority set to {}",
                if low { "below normal" } else { "normal" }
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = low;
        tracing::info!("CPU limiter is only available on Windows for now");
    }
}

/// How much memory Lumox is using (its working set), in bytes.
pub fn memory_bytes() -> u64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: the counters struct is plain data sized by `cb`; the pseudo-handle is always valid.
        unsafe {
            let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) != 0 {
                return counters.WorkingSetSize as u64;
            }
        }
        0
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Memory Lumox has committed (private bytes): what runs out first when a
/// page allocates without end.
pub fn commit_bytes() -> u64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: as in memory_bytes.
        unsafe {
            let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) != 0 {
                return counters.PagefileUsage as u64;
            }
        }
        0
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Total CPU time Lumox has used so far (kernel + user), in seconds.
pub fn cpu_seconds() -> f64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut a, mut b, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: four valid out-pointers to FILETIMEs and the always-valid pseudo-handle.
        let ok =
            unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut kernel, &mut user) };
        if ok == 0 {
            return 0.0;
        }
        let to_secs = |t: FILETIME| {
            (((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64) as f64 / 10_000_000.0
        };
        to_secs(kernel) + to_secs(user)
    }
    #[cfg(not(windows))]
    {
        0.0
    }
}

/// CPU limiter: cap Lumox at `percent` of the whole machine (None = no cap),
/// using a Windows job object with a hard CPU-rate limit.
pub fn set_cpu_cap(percent: Option<u32>) {
    #[cfg(windows)]
    {
        use std::sync::OnceLock;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectCpuRateControlInformation,
            SetInformationJobObject, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION,
            JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
            JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // One job for the life of the process (handles are pointers, so keep them as usize).
        static JOB: OnceLock<usize> = OnceLock::new();
        let job = *JOB.get_or_init(|| {
            // SAFETY: creating an unnamed job with default security, then adding this process.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return 0;
                }
                // Windows Lumox opens (private, guest, other profiles) are their
                // own processes: let them leave this job, so they don't share
                // (and fight over) this window's CPU limit.
                let mut limits: windows_sys::Win32::System::JobObjects::JOBOBJECT_EXTENDED_LIMIT_INFORMATION =
                    std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags =
                    windows_sys::Win32::System::JobObjects::JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
                SetInformationJobObject(
                    job,
                    windows_sys::Win32::System::JobObjects::JobObjectExtendedLimitInformation,
                    &limits as *const _ as *const _,
                    std::mem::size_of_val(&limits) as u32,
                );
                if AssignProcessToJobObject(job, GetCurrentProcess()) == 0 {
                    tracing::warn!("CPU limiter: couldn't put Lumox in a job object");
                }
                job as usize
            }
        });
        if job == 0 {
            return;
        }
        let info = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
            ControlFlags: match percent {
                Some(_) => {
                    JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP
                }
                None => 0,
            },
            Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 {
                // In 1/100ths of a percent.
                // Windows rejects a rate when the limit is off.
                CpuRate: percent.map_or(0, |p| p.clamp(5, 100) * 100),
            },
        };
        // SAFETY: `info` is a valid JOBOBJECT_CPU_RATE_CONTROL_INFORMATION of the size passed.
        let ok = unsafe {
            SetInformationJobObject(
                job as _,
                JobObjectCpuRateControlInformation,
                &info as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            tracing::warn!("CPU limiter: couldn't set the CPU rate");
        } else {
            tracing::info!("CPU cap: {:?}", percent);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = percent;
    }
}

/// How full Windows' memory is, in percent (0 when unknown).
pub fn memory_load_percent() -> u32 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: a zeroed MEMORYSTATUSEX with dwLength set is what the call expects.
        unsafe {
            let mut status: MEMORYSTATUSEX = std::mem::zeroed();
            status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut status) != 0 {
                return status.dwMemoryLoad;
            }
        }
    }
    0
}

static ON_BATTERY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Check the power source (call now and then); `on_battery()` reads the result.
pub fn refresh_power() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        // SAFETY: GetSystemPowerStatus fills the struct we pass.
        unsafe {
            let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
            if GetSystemPowerStatus(&mut status) != 0 {
                // ACLineStatus: 0 unplugged, 1 plugged in, 255 unknown (desktops).
                ON_BATTERY.store(
                    status.ACLineStatus == 0,
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
        }
    }
}

/// Running on battery (a laptop that's unplugged).
pub fn on_battery() -> bool {
    ON_BATTERY.load(std::sync::atomic::Ordering::Relaxed)
}

/// How Windows Hello answered.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hello {
    Verified,
    Failed,
    /// No Hello (face, fingerprint or Windows PIN) set up on this PC.
    Unavailable,
}

/// Ask Windows Hello to confirm the user (blocks: call on a worker thread).
pub fn windows_hello(message: &str) -> Hello {
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Security::Credentials::UI::{
            UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
        };
        let available = UserConsentVerifier::CheckAvailabilityAsync().and_then(|op| op.join());
        if !matches!(available, Ok(a) if a == UserConsentVerifierAvailability::Available) {
            return Hello::Unavailable;
        }
        match UserConsentVerifier::RequestVerificationAsync(&HSTRING::from(message))
            .and_then(|op| op.join())
        {
            Ok(r) if r == UserConsentVerificationResult::Verified => Hello::Verified,
            _ => Hello::Failed,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = message;
        Hello::Unavailable
    }
}
