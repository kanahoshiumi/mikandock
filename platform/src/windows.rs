use dock::{Result, protocol::Packet};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::*},
        Foundation::*,
        Storage::{FileSystem::*, Packaging::Appx::*},
        System::{DataExchange::*, IO::*, Memory::*, Registry::*, Threading::*},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::GUID,
};

fn error() -> String {
    io::Error::last_os_error().to_string()
}

const CLIPBOARD_UNICODE_TEXT: u32 = 13;
const MAX_CLIPBOARD_UNITS: usize = 524_288;

struct OpenClipboardGuard;

impl OpenClipboardGuard {
    fn open(owner: HWND) -> Result<Self> {
        if unsafe { OpenClipboard(owner) } == 0 {
            return Err(error());
        }
        Ok(Self)
    }
}

impl Drop for OpenClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

struct ClipboardMemory(HGLOBAL);

impl Drop for ClipboardMemory {
    fn drop(&mut self) {
        unsafe {
            GlobalFree(self.0);
        }
    }
}

struct GlobalLockGuard(HGLOBAL);

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        unsafe {
            GlobalUnlock(self.0);
        }
    }
}

struct ClipboardWindow(HWND);

impl Drop for ClipboardWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

const APPX_PACKAGES_KEY: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages";

struct RegistryKey(HKEY);

impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn package_family(full_name: &str) -> Option<String> {
    let mut parts = full_name.split('_');
    let name = parts.next()?;
    let version = parts.next()?;
    let arch = parts.next()?;
    let _resource = parts.next()?;
    let publisher = parts.next()?;
    if parts.next().is_some()
        || name.is_empty()
        || version.is_empty()
        || arch.is_empty()
        || publisher.is_empty()
    {
        return None;
    }
    Some(format!("{name}_{publisher}"))
}

fn package_full_names() -> Result<Vec<String>> {
    let subkey: Vec<u16> = APPX_PACKAGES_KEY.encode_utf16().chain(Some(0)).collect();
    let mut raw: HKEY = null_mut();
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut raw,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(format!("Appx の登録を開けません (error {rc})"));
    }
    let key = RegistryKey(raw);
    let mut names = Vec::new();
    let mut index = 0u32;
    loop {
        let mut buffer = [0u16; 512];
        let mut len = buffer.len() as u32;
        let rc = unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                buffer.as_mut_ptr(),
                &mut len,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if rc == ERROR_NO_MORE_ITEMS {
            break;
        }
        if rc != ERROR_SUCCESS {
            return Err(format!("Appx の登録を読めません (error {rc})"));
        }
        names.push(String::from_utf16_lossy(&buffer[..len as usize]));
        index += 1;
    }
    Ok(names)
}

fn family_packages(family: &str) -> Result<Vec<String>> {
    let family_w: Vec<u16> = family.encode_utf16().chain(Some(0)).collect();
    let mut count = 0u32;
    let mut buffer_len = 0u32;
    let rc = unsafe {
        GetPackagesByPackageFamily(
            family_w.as_ptr(),
            &mut count,
            null_mut(),
            &mut buffer_len,
            null_mut(),
        )
    };
    if rc == ERROR_SUCCESS && count == 0 {
        return Ok(Vec::new());
    }
    if rc != ERROR_INSUFFICIENT_BUFFER {
        return Err(format!("Appx パッケージを確認できません (error {rc})"));
    }
    let mut pointers = vec![null_mut::<u16>(); count as usize];
    let mut buffer = vec![0u16; buffer_len as usize];
    let rc = unsafe {
        GetPackagesByPackageFamily(
            family_w.as_ptr(),
            &mut count,
            pointers.as_mut_ptr(),
            &mut buffer_len,
            buffer.as_mut_ptr(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(format!("Appx パッケージを取得できません (error {rc})"));
    }
    let base = buffer.as_ptr() as usize;
    let mut names = Vec::new();
    for pointer in pointers.into_iter().take(count as usize) {
        let address = pointer as usize;
        if address < base || !(address - base).is_multiple_of(2) {
            continue;
        }
        let start = (address - base) / 2;
        let Some(slice) = buffer.get(start..) else {
            continue;
        };
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        names.push(String::from_utf16_lossy(&slice[..end]));
    }
    Ok(names)
}

fn package_path(full_name: &str) -> Result<Option<String>> {
    let full_w: Vec<u16> = full_name.encode_utf16().chain(Some(0)).collect();
    let mut len = 0u32;
    let rc = unsafe { GetPackagePathByFullName(full_w.as_ptr(), &mut len, null_mut()) };
    if rc == ERROR_SUCCESS && len == 0 {
        return Ok(None);
    }
    if rc != ERROR_INSUFFICIENT_BUFFER && rc != ERROR_SUCCESS {
        return Err(format!(
            "Appx のインストール先を取得できません (error {rc})"
        ));
    }
    let mut buffer = vec![0u16; len as usize];
    let rc = unsafe { GetPackagePathByFullName(full_w.as_ptr(), &mut len, buffer.as_mut_ptr()) };
    if rc != ERROR_SUCCESS {
        return Err(format!(
            "Appx のインストール先を取得できません (error {rc})"
        ));
    }
    let end = (len as usize).min(buffer.len());
    let path = String::from_utf16_lossy(&buffer[..end])
        .trim_end_matches('\0')
        .to_owned();
    Ok((!path.is_empty()).then_some(path))
}

/// Resolve the install location of an installed Appx package for the current user.
pub fn appx_install_location(name: &str) -> Result<Option<String>> {
    let mut families = Vec::new();
    for full in package_full_names()? {
        let Some(family) = package_family(&full) else {
            continue;
        };
        let package_name = full.split('_').next().unwrap_or_default();
        if !(package_name.eq_ignore_ascii_case(name)
            || family.eq_ignore_ascii_case(name)
            || full.eq_ignore_ascii_case(name))
        {
            continue;
        }
        if families
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(&family))
        {
            continue;
        }
        families.push(family);
    }
    for family in families {
        for full in family_packages(&family)? {
            if let Some(path) = package_path(&full)? {
                return Ok(Some(path));
            }
        }
    }
    Ok(None)
}

/// Read bounded Unicode text from the Windows clipboard.
pub fn clipboard_get() -> Result<String> {
    let _clipboard = OpenClipboardGuard::open(null_mut())?;
    unsafe {
        let handle = GetClipboardData(CLIPBOARD_UNICODE_TEXT);
        if handle.is_null() {
            return Err(error());
        }
        let size = GlobalSize(handle);
        if size < size_of::<u16>() {
            return Err("クリップボードのテキストが不正です".into());
        }
        let ptr = GlobalLock(handle).cast::<u16>();
        if ptr.is_null() {
            return Err(error());
        }
        let _lock = GlobalLockGuard(handle);
        let units =
            std::slice::from_raw_parts(ptr, (size / size_of::<u16>()).min(MAX_CLIPBOARD_UNITS + 1));
        let end = units
            .iter()
            .position(|&unit| unit == 0)
            .ok_or("クリップボードのテキストが長すぎるか不正です")?;
        String::from_utf16(&units[..end]).map_err(|_| "クリップボードの UTF-16 が不正です".into())
    }
}

/// Replace the Windows clipboard with bounded Unicode text.
pub fn clipboard_set(text: &str) -> Result<()> {
    if text.contains('\0') {
        return Err("クリップボードのテキストに NUL は使用できません".into());
    }
    let units: Vec<u16> = text.encode_utf16().take(MAX_CLIPBOARD_UNITS + 1).collect();
    if units.len() > MAX_CLIPBOARD_UNITS {
        return Err("クリップボードのテキストが長すぎます".into());
    }
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, (units.len() + 1) * size_of::<u16>());
        if handle.is_null() {
            return Err(error());
        }
        let memory = ClipboardMemory(handle);
        let ptr = GlobalLock(handle).cast::<u16>();
        if ptr.is_null() {
            return Err(error());
        }
        {
            let _lock = GlobalLockGuard(handle);
            std::ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len());
            ptr.add(units.len()).write(0);
        }
        // A real owner window is required for EmptyClipboard/SetClipboardData.
        let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null(),
        );
        if window.is_null() {
            return Err(error());
        }
        let _window = ClipboardWindow(window);
        let _clipboard = OpenClipboardGuard::open(window)?;
        if EmptyClipboard() == 0 {
            return Err(error());
        }
        if SetClipboardData(CLIPBOARD_UNICODE_TEXT, handle).is_null() {
            return Err(error());
        }
        // Ownership transfers to Windows only after SetClipboardData succeeds.
        std::mem::forget(memory);
    }
    Ok(())
}

fn window_process_path(window: HWND) -> Option<String> {
    unsafe {
        if window.is_null() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let _handle = OwnedHandle::from_raw_handle(handle);
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        String::from_utf16(&buf[..len as usize]).ok()
    }
}
pub fn open_url(url: &str) -> Result<()> {
    use windows_sys::Win32::{
        System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
        },
        UI::Shell::ShellExecuteW,
    };
    dock::custom::validate_url(url)?;
    let url: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    let verb: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    unsafe {
        let initialized = CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        if initialized < 0 {
            return Err(format!(
                "ブラウザーの起動を準備できません ({initialized:#x})"
            ));
        }
        let outcome = ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize;
        CoUninitialize();
        if outcome <= 32 {
            return Err(format!("URL を開けませんでした ({outcome})"));
        }
    }
    Ok(())
}
pub fn foreground() -> Option<String> {
    unsafe { window_process_path(GetForegroundWindow()) }
}

/// Title of the foreground window, if it has a readable title.
pub fn active_window_title() -> Result<Option<String>> {
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return Ok(None);
        }
        let len = GetWindowTextLengthW(window);
        if len <= 0 {
            return Ok(None);
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(window, buf.as_mut_ptr(), buf.len() as i32);
        Ok((copied > 0).then(|| String::from_utf16_lossy(&buf[..copied as usize])))
    }
}

fn window_id(window: HWND, pid: u32) -> String {
    format!("{:x}:{pid}", window as usize)
}

// The window-level AppUserModelID can distinguish applications hosted by one process.
fn window_app_id(window: HWND) -> Option<String> {
    use win::Win32::{
        Foundation::{HWND as WinHwnd, PROPERTYKEY},
        System::Com::{
            CoTaskMemFree,
            StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
        },
        UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
    };
    const KEY: PROPERTYKEY = PROPERTYKEY {
        fmtid: win::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid: 5,
    };
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(WinHwnd(window)).ok()?;
        let mut value = store.GetValue(&KEY).ok()?;
        let id = PropVariantToStringAlloc(&value).ok().and_then(|text| {
            let result = text.to_string().ok().filter(|s| !s.is_empty());
            CoTaskMemFree(Some(text.0.cast()));
            result
        });
        let _ = PropVariantClear(&mut value);
        id
    }
}

// Enumerate visible, titled top-level windows in Z order.
pub(super) fn window_list() -> Result<Vec<(HWND, dock::script::WindowInfo)>> {
    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { windows_sys::Win32::System::Com::CoUninitialize() };
            }
        }
    }
    // An existing apartment of a different type is also usable; balance only successful calls.
    let _com = ComGuard(unsafe {
        windows_sys::Win32::System::Com::CoInitializeEx(
            null(),
            windows_sys::Win32::System::Com::COINIT_APARTMENTTHREADED as u32,
        ) >= 0
    });
    struct List {
        windows: Vec<(HWND, dock::script::WindowInfo)>,
        capped: bool,
    }
    unsafe extern "system" fn visit(window: HWND, param: LPARAM) -> i32 {
        let list = unsafe { &mut *(param as *mut List) };
        unsafe {
            if IsWindowVisible(window) == 0 {
                return 1;
            }
            let len = GetWindowTextLengthW(window).min(32767);
            if len <= 0 {
                return 1;
            }
            let mut title = vec![0u16; len as usize + 1];
            let copied = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
            if copied <= 0 {
                return 1;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if pid == 0 {
                return 1;
            }
            let app = window_process_path(window)
                .and_then(|p| p.rsplit(['\\', '/']).next().map(str::to_owned))
                .unwrap_or_default();
            list.windows.push((
                window,
                dock::script::WindowInfo {
                    id: window_id(window, pid),
                    title: String::from_utf16_lossy(&title[..copied as usize]),
                    app,
                    app_id: window_app_id(window),
                    pid,
                    focused: GetForegroundWindow() == window,
                    minimized: IsIconic(window) != 0,
                },
            ));
            if list.windows.len() >= 512 {
                list.capped = true;
                return 0;
            }
        }
        1
    }
    let mut list = List {
        windows: Vec::new(),
        capped: false,
    };
    let ok = unsafe { EnumWindows(Some(visit), (&mut list as *mut List) as LPARAM) };
    if ok == 0 && !list.capped {
        return Err(error());
    }
    Ok(list.windows)
}

pub fn windows() -> Result<Vec<dock::script::WindowInfo>> {
    Ok(window_list()?.into_iter().map(|(_, info)| info).collect())
}

pub fn focus_window(id: &str) -> Result<()> {
    let (window, info) = window_list()?
        .into_iter()
        .find(|(_, info)| info.id == id)
        .ok_or("ウィンドウが見つかりません。一覧を取り直してください")?;
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if pid != info.pid || IsWindowVisible(window) == 0 {
            return Err("ウィンドウが変更されました。一覧を取り直してください".into());
        }
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        if GetForegroundWindow() != window && SetForegroundWindow(window) == 0 {
            return Err("Windows の制限によりウィンドウを前面にできませんでした".into());
        }
        if GetForegroundWindow() != window {
            return Err("対象ウィンドウの前面表示を確認できませんでした".into());
        }
    }
    Ok(())
}

/// Whether a visible, titled window belongs to the named application.
pub fn has_app_window(name: &str) -> Result<bool> {
    dock::custom::focus(name)?;
    struct Search<'a> {
        name: &'a str,
        found: bool,
    }
    unsafe extern "system" fn visit(window: HWND, param: LPARAM) -> i32 {
        let search = unsafe { &mut *(param as *mut Search<'_>) };
        if unsafe { IsWindowVisible(window) != 0 && GetWindowTextLengthW(window) > 0 }
            && window_process_path(window)
                .is_some_and(|p| dock::custom::focus_matches(search.name, &p))
        {
            search.found = true;
            return 0;
        }
        1
    }
    let mut search = Search { name, found: false };
    let ok = unsafe { EnumWindows(Some(visit), (&mut search as *mut Search<'_>) as LPARAM) };
    if ok == 0 && !search.found {
        return Err(error());
    }
    Ok(search.found)
}

fn send_inputs(inputs: &[INPUT]) -> Result<()> {
    if inputs.is_empty() {
        return Ok(());
    }
    let count = u32::try_from(inputs.len()).map_err(|_| "入力が長すぎます")?;
    if unsafe { SendInput(count, inputs.as_ptr(), size_of::<INPUT>() as i32) } != count {
        return Err("操作を送れません。対象アプリの権限を確認してください".into());
    }
    Ok(())
}

/// Type UTF-16 text into the currently focused control.
pub fn type_text(text: &str) -> Result<()> {
    let mut inputs = Vec::new();
    for unit in text.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: unit,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            });
        }
    }
    send_inputs(&inputs)
}

/// Move to a screen coordinate in pixels.
pub fn move_cursor(x: i32, y: i32) -> Result<()> {
    if unsafe { SetCursorPos(x, y) } == 0 {
        return Err(error());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

fn mouse_input(flags: MOUSE_EVENT_FLAGS, data: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                mouseData: data,
                ..Default::default()
            },
        },
    }
}

pub fn click(button: MouseButton) -> Result<()> {
    let (down, up) = match button {
        MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };
    send_inputs(&[mouse_input(down, 0), mouse_input(up, 0)])
}

/// Scroll by wheel detents. Positive values scroll up.
pub fn scroll(detents: i32) -> Result<()> {
    let delta = detents
        .checked_mul(120)
        .ok_or("スクロール量が大きすぎます")?;
    if delta == 0 {
        return Ok(());
    }
    send_inputs(&[mouse_input(MOUSEEVENTF_WHEEL, delta as u32)])
}
pub fn focus(name: &str) -> Result<()> {
    dock::custom::focus(name)?;
    struct Search<'a> {
        name: &'a str,
        found: HWND,
    }
    unsafe extern "system" fn visit(window: HWND, param: LPARAM) -> i32 {
        let search = unsafe { &mut *(param as *mut Search<'_>) };
        if unsafe { IsWindowVisible(window) != 0 && GetWindowTextLengthW(window) > 0 }
            && window_process_path(window)
                .is_some_and(|p| dock::custom::focus_matches(search.name, &p))
        {
            search.found = window;
            return 0;
        }
        1
    }
    let mut search = Search {
        name,
        found: null_mut(),
    };
    unsafe {
        EnumWindows(Some(visit), (&mut search as *mut Search<'_>) as LPARAM);
        if search.found.is_null() {
            return Err(format!("{name} の表示可能なウィンドウが見つかりません"));
        }
        if IsIconic(search.found) != 0 {
            ShowWindow(search.found, SW_RESTORE);
        }
        if GetForegroundWindow() != search.found && SetForegroundWindow(search.found) == 0 {
            return Err(format!(
                "{name} を前面にできませんでした。Windows により制限されている可能性があります"
            ));
        }
    }
    Ok(())
}
fn paths() -> Result<Vec<Vec<u16>>> {
    let mut guid = GUID::default();
    let mut count = 0;
    // CM returns a double-NUL terminated list. Never open the keyboard collection.
    unsafe {
        HidD_GetHidGuid(&mut guid);
        if CM_Get_Device_Interface_List_SizeW(&mut count, &guid, null(), 0) != 0 {
            return Err("HID の一覧を取得できません".into());
        }
        let mut list = vec![0u16; count as usize];
        if CM_Get_Device_Interface_ListW(&guid, null(), list.as_mut_ptr(), count, 0) != 0 {
            return Err("USB 構成が変わりました。再試行してください".into());
        }
        Ok(list
            .split(|v| *v == 0)
            .filter(|w| {
                String::from_utf16_lossy(w)
                    .to_ascii_lowercase()
                    .starts_with(r"\\?\hid#vid_5548&pid_1001&mi_00#")
            })
            .map(|w| {
                let mut s = w.to_vec();
                s.push(0);
                s
            })
            .collect())
    }
}
pub fn count() -> Result<usize> {
    Ok(paths()?.len())
}
pub struct Device(OwnedHandle, bool);
impl Device {
    pub fn open() -> Result<Self> {
        let paths = paths()?;
        let path = match paths.as_slice() {
            [path] => path,
            [] => return Err("N3 が見つかりません。USB 接続を確認してください".into()),
            _ => return Err("N3 が複数あります。使用する1台だけを接続してください".into()),
        };
        unsafe {
            let h = CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            );
            if h == INVALID_HANDLE_VALUE {
                return Err(error());
            }
            let handle = OwnedHandle::from_raw_handle(h);
            let mut data = 0;
            if !HidD_GetPreparsedData(h, &mut data) {
                return Err(error());
            }
            let mut caps = HIDP_CAPS::default();
            let status = HidP_GetCaps(data, &mut caps);
            HidD_FreePreparsedData(data);
            if status != HIDP_STATUS_SUCCESS
                || (
                    caps.UsagePage,
                    caps.Usage,
                    caps.InputReportByteLength,
                    caps.OutputReportByteLength,
                    caps.FeatureReportByteLength,
                ) != (0xffa0, 1, 513, 1025, 0)
            {
                return Err("未対応の HID 構成です".into());
            }
            let mut v = [0u8; 513];
            if !HidD_GetInputReport(h, v.as_mut_ptr().cast(), 513) {
                return Err(error());
            }
            let end = v[1..].iter().position(|b| *b == 0).unwrap_or(512);
            let version = &v[1..1 + end];
            if v[0] != 0
                || !matches!(
                    version,
                    b"V3.VSDN3_PXL.02.010" | b"V3.VSDN3_PXL.02.015" | b"V3.VSDN3_FTC.02.015"
                )
            {
                return Err("未検証の N3 ファームウェアです。送信を中止しました".into());
            }
            Ok(Self(handle, version == b"V3.VSDN3_PXL.02.010"))
        }
    }
    // One outstanding operation on this handle. Drain cancellation before stack data expires.
    fn transfer(&mut self, buf: &mut [u8], write: bool, timeout_ms: u32) -> Result<usize> {
        let h = self.0.as_raw_handle();
        let mut n = 0;
        let mut op = OVERLAPPED::default();
        unsafe {
            let ok = if write {
                WriteFile(h, buf.as_ptr(), buf.len() as u32, &mut n, &mut op)
            } else {
                ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut n, &mut op)
            };
            if ok == 0 {
                if GetLastError() != ERROR_IO_PENDING {
                    return Err(error());
                }
                let status = WaitForSingleObject(h, if write { 1500 } else { timeout_ms });
                if status != WAIT_OBJECT_0 {
                    CancelIoEx(h, &op);
                }
                if GetOverlappedResult(h, &op, &mut n, 1) == 0 {
                    if !write && status == WAIT_TIMEOUT && GetLastError() == ERROR_OPERATION_ABORTED
                    {
                        return Ok(0);
                    }
                    return Err(error());
                }
            }
        }
        Ok(n as usize)
    }
    pub fn read(&mut self, buf: &mut [u8; 513]) -> Result<usize> {
        self.read_timeout(buf, 45)
    }
    pub fn read_timeout(&mut self, buf: &mut [u8; 513], timeout_ms: u32) -> Result<usize> {
        self.transfer(buf, false, timeout_ms)
    }
    pub fn fast_images(&self) -> bool {
        self.1
    }
    pub fn send(&mut self, p: &Packet) -> Result<()> {
        let mut packet = *p;
        if self.transfer(&mut packet, true, 1500)? != 1025 {
            return Err("USB 書き込みが途中で終了しました".into());
        }
        Ok(())
    }
}
pub fn execute(a: usize) -> Result<()> {
    let key = match a {
        1 => VK_MEDIA_PREV_TRACK,
        2 => VK_MEDIA_PLAY_PAUSE,
        3 => VK_MEDIA_NEXT_TRACK,
        4 => VK_MEDIA_STOP,
        5 => VK_VOLUME_MUTE,
        6 => VK_VOLUME_DOWN,
        7 => VK_VOLUME_UP,
        8 => VK_C,
        9 => VK_V,
        10 => VK_Z,
        11 => VK_S,
        12 => VK_Y,
        _ => return Ok(()),
    };
    if a >= 8 {
        shortcut(&[VK_CONTROL, key])
    } else {
        shortcut(&[key])
    }
}
pub fn shortcut(keys: &[u16]) -> Result<()> {
    let mut inputs = vec![];
    let mut push = |vk, up| {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: (if up { KEYEVENTF_KEYUP } else { 0 })
                        | (if matches!(vk, 0x21..=0x28 | 0x2c..=0x2e | 0x5b..=0x5d | 0x6f | 0xa3 | 0xa5 | 0x90) {
                            KEYEVENTF_EXTENDEDKEY
                        } else {
                            0
                        }),
                    ..Default::default()
                },
            },
        })
    };
    for &key in keys {
        push(key, false)
    }
    for &key in keys.iter().rev() {
        push(key, true)
    }
    if unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    } != inputs.len() as u32
    {
        return Err("操作を送れません。対象アプリの権限を確認してください".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appx_family_parsing() {
        assert_eq!(
            package_family("OpenAI.Codex_26.1218.6710.0_x64__2p2nqsd0c76g0").as_deref(),
            Some("OpenAI.Codex_2p2nqsd0c76g0")
        );
        assert_eq!(package_family("broken"), None);
        assert_eq!(package_family("A_1_x64__"), None);
    }

    #[test]
    fn appx_lookup_returns_existing_path_when_installed() {
        let installed = package_full_names()
            .unwrap()
            .iter()
            .any(|name| name.starts_with("OpenAI.Codex_"));
        if !installed {
            return;
        }
        let path = appx_install_location("OpenAI.Codex")
            .unwrap()
            .expect("installed package should resolve");
        assert!(std::path::Path::new(&path).is_dir(), "{path}");
        assert!(path.contains("OpenAI.Codex_"), "{path}");
    }
}
