use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::c_void,
    os::windows::io::{FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Registry::*, Threading::CreateMutexW},
    UI::{Shell::*, WindowsAndMessaging::*},
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn class() -> Vec<u16> {
    wide("mikandock.TrayWindow.v1")
}
const CALLBACK: u32 = WM_APP + 1;
const SHOW: u32 = WM_APP + 2;

pub struct Instance {
    _handle: OwnedHandle,
}
impl Instance {
    pub fn acquire() -> Result<Option<Self>, String> {
        unsafe {
            let handle = CreateMutexW(null(), 0, wide("Local\\mikandock.Gui.v1").as_ptr());
            if handle.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let owned = OwnedHandle::from_raw_handle(handle);
            if exists {
                for _ in 0..20 {
                    let tray = FindWindowW(class().as_ptr(), null());
                    if !tray.is_null() {
                        PostMessageW(tray, SHOW, 0, 0);
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                drop(owned);
                Ok(None)
            } else {
                Ok(Some(Self { _handle: owned }))
            }
        }
    }
}

fn hwnd(window: &Window) -> Result<HWND, String> {
    match HasWindowHandle::window_handle(window)
        .map_err(|e| e.to_string())?
        .as_raw()
    {
        RawWindowHandle::Win32(h) => Ok(h.hwnd.get() as HWND),
        _ => Err("Windows のウィンドウを取得できません".into()),
    }
}

pub fn show(window: &Window, visible: bool) -> Result<(), String> {
    let hwnd = hwnd(window)?;
    unsafe {
        if IsWindow(hwnd) == 0 {
            return Err("ウィンドウがありません".into());
        }
        ShowWindow(hwnd, if visible { SW_RESTORE } else { SW_HIDE });
        if visible {
            SetForegroundWindow(hwnd);
        }
    }
    Ok(())
}

unsafe fn icon(size: i32) -> HICON {
    unsafe {
        LoadImageW(
            GetModuleHandleW(null()),
            std::ptr::without_provenance(1), // MAKEINTRESOURCE(1)
            IMAGE_ICON,
            size,
            size,
            LR_SHARED,
        ) as HICON
    }
}

pub fn window_icon(window: &Window) -> Result<(), String> {
    let hwnd = hwnd(window)?;
    unsafe {
        let small = icon(16);
        let large = icon(32);
        if small.is_null() || large.is_null() {
            return Err("アイコンを読み込めません".into());
        }
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, large as isize);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
pub enum Event {
    Show,
    Toggle,
    Exit,
}
struct TrayContext {
    events: Sender<Event>,
    taskbar: u32,
}

unsafe fn notify(hwnd: HWND, message: u32) -> bool {
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = 1;
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = CALLBACK;
    data.hIcon = unsafe { icon(16) };
    for (dst, src) in data.szTip.iter_mut().zip("mikandock".encode_utf16()) {
        *dst = src;
    }
    unsafe { Shell_NotifyIconW(message, &data) != 0 }
}

unsafe fn menu(hwnd: HWND) -> Option<Event> {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        AppendMenuW(menu, MF_STRING, 1, wide("mikandock を表示").as_ptr());
        AppendMenuW(menu, MF_STRING, 2, wide("接続 / 切断").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, 3, wide("終了").as_ptr());
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match command {
            1 => Some(Event::Show),
            2 => Some(Event::Toggle),
            3 => Some(Event::Exit),
            _ => None,
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let create = &*(lp as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        let ctx = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayContext;
        if !ctx.is_null() {
            let ctx = &*ctx;
            if msg == ctx.taskbar && ctx.taskbar != 0 {
                notify(hwnd, NIM_ADD);
                return 0;
            }
            if msg == SHOW {
                let _ = ctx.events.send(Event::Show);
                return 0;
            }
            if msg == CALLBACK {
                match lp as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                        let _ = ctx.events.send(Event::Show);
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        if let Some(event) = menu(hwnd) {
                            let _ = ctx.events.send(event);
                        }
                    }
                    _ => {}
                }
                return 0;
            }
        }
        match msg {
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                notify(hwnd, NIM_DELETE);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub struct Tray {
    hwnd: isize,
    receiver: Receiver<Event>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Tray {
    pub fn start() -> Result<Self, String> {
        let (events, receiver) = mpsc::channel();
        let (ready, result) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || unsafe {
            let instance = GetModuleHandleW(null());
            let class_name = class();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: class_name.as_ptr(),
                ..std::mem::zeroed()
            };
            if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                let _ = ready.send(Err("トレイクラスを登録できません".to_string()));
                return;
            }
            let ctx = Box::new(TrayContext {
                events,
                taskbar: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            });
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                (&*ctx as *const TrayContext).cast::<c_void>(),
            );
            if hwnd.is_null() {
                let _ = ready.send(Err("トレイウィンドウを作成できません".to_string()));
                return;
            }
            if !notify(hwnd, NIM_ADD) {
                DestroyWindow(hwnd);
                let _ = ready.send(Err("トレイアイコンを登録できません".to_string()));
                return;
            }
            if ready.send(Ok(hwnd as isize)).is_err() {
                DestroyWindow(hwnd);
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            drop(ctx);
        });
        match result.recv() {
            Ok(Ok(hwnd)) => Ok(Self {
                hwnd,
                receiver,
                worker: Some(worker),
            }),
            Ok(Err(e)) => {
                let _ = worker.join();
                Err(e)
            }
            Err(e) => {
                let _ = worker.join();
                Err(e.to_string())
            }
        }
    }
    pub fn events(&self) -> Vec<Event> {
        self.receiver.try_iter().collect()
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
fn run_key() -> Result<Key, String> {
    let mut key = null_mut();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run").as_ptr(),
            0,
            null(),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            null(),
            &mut key,
            null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("自動起動の設定を開けません ({status})"));
    }
    Ok(Key(key))
}
pub fn startup_enabled() -> Result<bool, String> {
    let mut raw = null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run").as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut raw,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    if status != ERROR_SUCCESS {
        return Err(format!("自動起動の設定を開けません ({status})"));
    }
    let key = Key(raw);
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            wide("mikandock").as_ptr(),
            null(),
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    match status {
        ERROR_SUCCESS => Ok(true),
        ERROR_FILE_NOT_FOUND => Ok(false),
        _ => Err(format!("自動起動の設定を確認できません ({status})")),
    }
}
pub fn set_startup(enabled: bool) -> Result<(), String> {
    let key = run_key()?;
    let name = wide("mikandock");
    let status = if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let path = exe.to_str().ok_or("実行ファイルのパスを取得できません")?;
        let value = wide(&format!("\"{path}\" --background"));
        unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        }
    } else {
        unsafe { RegDeleteValueW(key.0, name.as_ptr()) }
    };
    if status == ERROR_SUCCESS || (!enabled && status == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(format!("自動起動を変更できません ({status})"))
    }
}
