//! Adapted from F:\AI-Projekter\discreaper\src\sys_win.rs:
//! Free disk space guard (GetDiskFreeSpaceExW) and non-blocking completion chime.

use std::path::Path;

/// Returns free disk space in bytes available to the caller for the volume containing `path`.
#[cfg(windows)]
pub fn free_disk_bytes(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let mut check = if path.as_os_str().is_empty() {
        std::env::current_dir().ok()?
    } else {
        path.to_path_buf()
    };
    if check.is_relative() {
        if let Ok(cwd) = std::env::current_dir() {
            check = cwd.join(check);
        }
    }
    while !check.exists() {
        if !check.pop() {
            check = std::env::current_dir().ok()?;
            break;
        }
    }
    if check.is_file() {
        check.pop();
    }

    let wide: Vec<u16> = check
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free_avail: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_avail,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free_avail)
}

#[cfg(not(windows))]
pub fn free_disk_bytes(_path: &Path) -> Option<u64> {
    None
}

/// Plays a short non-blocking retro speaker chime when a long operation completes.
#[cfg(windows)]
pub fn play_completion_chime(success: bool) {
    unsafe extern "system" {
        fn Beep(dw_freq: u32, dw_duration: u32) -> i32;
    }
    std::thread::spawn(move || unsafe {
        if success {
            let _ = Beep(880, 80);
            let _ = Beep(1175, 130);
        } else {
            let _ = Beep(440, 170);
        }
    });
}

#[cfg(not(windows))]
pub fn play_completion_chime(_success: bool) {}
