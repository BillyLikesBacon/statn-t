//! Global Alt+N toggle for the headless engine that backs the Game Bar widget.

use std::sync::Arc;
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_NOREPEAT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetMessageW, RegisterClassW, HWND_MESSAGE, MSG, WM_HOTKEY,
    WNDCLASSW,
};

const HOTKEY_ID: i32 = 0x5354; // 'ST'
pub fn start_alt_n_toggle(on_toggle: Arc<dyn Fn() + Send + Sync + 'static>) -> Result<JoinHandle<()>, String> {
    let class_name: Vec<u16> = "StatsNtHeadlessHotkey\0".encode_utf16().collect();
    let handle = std::thread::Builder::new()
        .name("statsnt-alt-n-hotkey".to_string())
        .spawn(move || {
            let class = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(DefWindowProcW),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: std::ptr::null_mut(),
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            unsafe { RegisterClassW(&class) };

            let hwnd: HWND = unsafe {
                CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            if hwnd.is_null() {
                eprintln!("Alt+N hotkey window could not be created.");
                return;
            }
            if unsafe { RegisterHotKey(hwnd, HOTKEY_ID, MOD_ALT | MOD_NOREPEAT, b'N' as u32) } == 0 {
                eprintln!("Alt+N global shortcut unavailable in headless mode.");
                return;
            }

            let mut message = MSG {
                hwnd: std::ptr::null_mut(),
                message: 0,
                wParam: 0,
                lParam: 0,
                time: 0,
                pt: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
            };
            loop {
                let result = unsafe { GetMessageW(&mut message, hwnd, 0, 0) };
                if result <= 0 {
                    break;
                }
                if message.message == WM_HOTKEY && message.wParam as i32 == HOTKEY_ID {
                    on_toggle();
                }
            }
        })
        .map_err(|error| format!("Could not start Alt+N hotkey listener: {error}"))?;
    Ok(handle)
}
