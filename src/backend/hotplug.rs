use std::sync::mpsc::Sender;

/// Spawns a background Win32 message-only window that listens for WM_DEVICECHANGE
/// disk arrival/removal notifications and calls `on_change`.
#[cfg(windows)]
pub fn spawn_device_watcher(tx: Sender<()>, on_change: impl Fn() + Send + 'static) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::Ioctl::GUID_DEVINTERFACE_DISK;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVTYP_DEVICEINTERFACE,
        DEVICE_NOTIFY_WINDOW_HANDLE, DEV_BROADCAST_DEVICEINTERFACE_W, DefWindowProcW,
        DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, RegisterClassW,
        RegisterDeviceNotificationW, TranslateMessage, WM_DEVICECHANGE, WNDCLASSW,
    };

    static WATCHER_TX: OnceLock<std::sync::Mutex<(Sender<()>, Box<dyn Fn() + Send>)>> =
        OnceLock::new();
    let _ = WATCHER_TX.set(std::sync::Mutex::new((tx, Box::new(on_change))));

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_DEVICECHANGE
            && (wparam as u32 == DBT_DEVICEARRIVAL || wparam as u32 == DBT_DEVICEREMOVECOMPLETE)
        {
            if let Some(cell) = WATCHER_TX.get() {
                if let Ok(guard) = cell.lock() {
                    let _ = guard.0.send(());
                    (guard.1)();
                }
            }
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    std::thread::spawn(move || unsafe {
        let class_name: Vec<u16> = OsStr::new("FangDiskpartHotplugWnd")
            .encode_wide()
            .chain(Some(0))
            .collect();
        let hinst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let filter = DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: std::mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE,
            dbcc_reserved: 0,
            dbcc_classguid: GUID_DEVINTERFACE_DISK,
            dbcc_name: [0],
        };
        let _notify = RegisterDeviceNotificationW(
            hwnd,
            (&filter as *const DEV_BROADCAST_DEVICEINTERFACE_W).cast(),
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, hwnd, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

#[cfg(not(windows))]
pub fn spawn_device_watcher(_tx: Sender<()>, _on_change: impl Fn() + Send + 'static) {}
