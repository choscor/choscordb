#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    deprecated,
    reason = "task_info is a Mach FFI call and libc deprecates its mach bindings for the mach2 crate"
)]
pub(crate) fn footprint_bytes() -> Option<u64> {
    use std::mem::size_of;

    #[repr(C)]
    #[derive(Default)]
    struct TaskVmInfoRev1 {
        virtual_size: u64,
        region_count: i32,
        page_size: i32,
        resident_size: u64,
        resident_size_peak: u64,
        other_sizes: [u64; 14],
        phys_footprint: u64,
    }
    const TASK_VM_INFO: libc::task_flavor_t = 22;
    const _: () = assert!(size_of::<TaskVmInfoRev1>() == 38 * size_of::<u32>());
    let mut info = TaskVmInfoRev1::default();
    let mut count =
        (size_of::<TaskVmInfoRev1>() / size_of::<u32>()) as libc::mach_msg_type_number_t;
    // SAFETY: `info` has the C task_vm_info rev-1 prefix layout, and `count`
    // limits the kernel write to the full allocated buffer. We read the field
    // by value only after success and a count that includes it.
    let status = unsafe {
        libc::task_info(
            libc::mach_task_self(),
            TASK_VM_INFO,
            (&raw mut info).cast::<libc::integer_t>(),
            &raw mut count,
        )
    };
    (status == 0 && count as usize * size_of::<u32>() >= size_of::<TaskVmInfoRev1>())
        .then_some(info.phys_footprint)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn footprint_bytes() -> Option<u64> {
    None
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[allow(unsafe_code, reason = "malloc_trim is a glibc FFI call")]
pub fn return_unused_memory() {
    // SAFETY: malloc_trim takes its own locks, gives back only free pages and is safe on any thread.
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn return_unused_memory() {}
