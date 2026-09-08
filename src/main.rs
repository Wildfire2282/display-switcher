#![windows_subsystem = "windows"]

mod autostart;
mod dialog;
mod display;
mod hotkey;
mod tray;
use tray_icon::menu::MenuEvent;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PostQuitMessage, TranslateMessage, WM_DEVICECHANGE,
    WM_DISPLAYCHANGE, WM_HOTKEY,
};
use windows::core::w;

fn main() {
    // 启用 PerMonitorV2 高分屏感知：保证在 4K/2K/1080p 多 DPI 缩放混合环境下点对点清晰渲染。
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    // 单实例保护：若已有实例在运行则静默退出，避免重复托盘图标与热键冲突误报。
    let mutex_handle =
        unsafe { CreateMutexW(None, true, w!("Local\\display-switcher-single-instance")) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if let Ok(handle) = mutex_handle {
            let _ = unsafe { CloseHandle(handle) };
        }
        return;
    }

    if let Err(err) = hotkey::register_all() {
        dialog::show_error(&err.to_string());
    }

    // 托盘失败即退：无托盘的后台进程用户无法操作。
    let monitors = display::enumerate_monitors().unwrap_or_default();
    let tray = match tray::Tray::new(&monitors, autostart::is_enabled().unwrap_or(false)) {
        Ok(t) => t,
        Err(err) => {
            hotkey::unregister_all();
            dialog::show_error(&format!("托盘初始化失败：{err}"));
            return;
        }
    };

    let mut msg = MSG::default();
    // SAFETY: GetMessageW 是线程消息队列的标准阻塞读取；msg 为栈上 MSG，
    // 循环内仅读其 message/wParam，无指针逃逸与跨线程共享。
    unsafe {
        // 单消息泵：WM_HOTKEY 分发 + 托盘菜单 channel 非阻塞 poll。
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY {
                let id = msg.wParam.0 as i32;
                if let Some(action) = hotkey::action_for_hotkey(id) {
                    let res = match action {
                        hotkey::HotkeyAction::MonitorIndex(idx) => {
                            display::switch_to_monitor_index(idx)
                        }
                        hotkey::HotkeyAction::Extend => display::switch_to_extend(),
                    };
                    if let Err(err) = res {
                        dialog::show_error(&format!("{}失败：{err}", hotkey::describe_hotkey(id)));
                    } else if let Ok(monitors) = display::enumerate_monitors() {
                        tray.update_menu(&monitors, autostart::is_enabled().unwrap_or(false));
                    }
                }
            } else if msg.message == WM_DISPLAYCHANGE || msg.message == WM_DEVICECHANGE {
                if let Ok(monitors) = display::enumerate_monitors() {
                    tray.update_menu(&monitors, autostart::is_enabled().unwrap_or(false));
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                let id = event.id().0.as_str();
                if let Some(action) = tray::action_for_menu_id(id) {
                    match action {
                        tray::TrayAction::Single(target_id) => {
                            if let Err(err) = display::switch_to_single(target_id) {
                                dialog::show_error(&format!("单屏切换失败：{err}"));
                            } else if let Ok(monitors) = display::enumerate_monitors() {
                                tray.update_menu(
                                    &monitors,
                                    autostart::is_enabled().unwrap_or(false),
                                );
                            }
                        }
                        tray::TrayAction::Extend => {
                            if let Err(err) = display::switch_to_extend() {
                                dialog::show_error(&format!("扩展双屏/多屏失败：{err}"));
                            } else if let Ok(monitors) = display::enumerate_monitors() {
                                tray.update_menu(
                                    &monitors,
                                    autostart::is_enabled().unwrap_or(false),
                                );
                            }
                        }
                        tray::TrayAction::AutostartToggle => match autostart::toggle() {
                            Ok(enabled) => {
                                if let Ok(monitors) = display::enumerate_monitors() {
                                    tray.update_menu(&monitors, enabled);
                                }
                            }
                            Err(err) => dialog::show_error(&err.to_string()),
                        },
                        tray::TrayAction::Quit => {
                            PostQuitMessage(0);
                        }
                    }
                }
            }
        }
    }
    // 显式销毁托盘图标，确保托盘通知区立即移除图标，无悬浮残留
    drop(tray);
    if let Ok(handle) = mutex_handle {
        let _ = unsafe { CloseHandle(handle) };
    }
    hotkey::unregister_all();
}
