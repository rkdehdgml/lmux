//! 제목 줄로 창 옮기기.
//!
//! tao는 옮기기를 시작할 때 창에 "끄는 중" 표시를 켜고, 옮기기가 끝났다는 `WM_EXITSIZEMOVE`에서 끈다.
//! 제목 줄을 아주 짧게 톡 치면(터치패드 탭) Windows가 옮기기를 시작하지 않아 이 메시지도 오지 않고,
//! 표시가 켜진 채 남아 그 뒤로는 창을 옮길 수 없다. 그래서 시작하기 전에 표시를 먼저 푼다.

use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_EXITSIZEMOVE};

/// 동기 명령이라 창을 만든 스레드에서 돈다. 새로 누른 것이므로 이때 진행 중인 옮기기는 없다.
#[tauri::command]
pub fn window_drag(window: tauri::Window) -> Result<(), String> {
    let hwnd = window.hwnd().map_err(|e| e.to_string())?;
    // SAFETY: hwnd는 살아 있는 이 앱의 창이고, 이 메시지는 포인터를 넘기지 않는다.
    unsafe { SendMessageW(hwnd.0, WM_EXITSIZEMOVE, 0, 0) };
    window.start_dragging().map_err(|e| e.to_string())
}
