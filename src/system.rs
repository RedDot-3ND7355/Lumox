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
