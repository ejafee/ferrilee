//! One STA window for both the tray and OLE, no keyboard hook or input suppression.
//! Windows raw mouse input only arms a probe; a real Shell drop is required.
mod drop_target;
#[cfg(test)]
mod integration;
mod surface;
mod tray;

use crate::gesture::{Point, Press, Ring};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    core::{w, Error, Result, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, POINTL, WPARAM},
        Graphics::Gdi::{InvalidateRect, UpdateWindow},
        System::{
            LibraryLoader::GetModuleHandleW,
            Ole::{IDropTarget, OleInitialize, OleUninitialize, RegisterDragDrop, RevokeDragDrop},
        },
        UI::{
            HiDpi::{
                GetDpiForWindow, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Input::{KeyboardAndMouse::*, *},
            WindowsAndMessaging::*,
        },
    },
};

const CLASS: PCWSTR = w!("Ferrilee.Tray.PngWebp");
const WATCH_DRAG: usize = 1;
const WATCH_JOB: usize = 2;

#[derive(Clone, Copy)]
struct Session {
    ring: Ring,
    started: Instant,
    released: Option<Instant>,
    revealed: bool,
    hot: bool,
}

type Worker = JoinHandle<std::result::Result<PathBuf, ferrilee::ConversionError>>;

// Cells are owned by the UI thread. No borrow survives a potentially re-entrant
// Win32/COM operation. The worker only owns a path and returns a conversion result.
thread_local! {
    static PRESS: Cell<Option<Press>> = const { Cell::new(None) };
    static SESSION: Cell<Option<Session>> = const { Cell::new(None) };
    static JOB: RefCell<Option<Worker>> = const { RefCell::new(None) };
    static PAUSED: Cell<bool> = const { Cell::new(false) };
    static TASKBAR: Cell<u32> = const { Cell::new(0) };
}

fn busy() -> bool {
    JOB.with_borrow(Option::is_some)
}

fn begin_conversion(win: HWND, input: PathBuf) -> bool {
    if busy() || PAUSED.get() {
        return false;
    }
    // Never block Explorer's OLE thread on decoding or writing.
    if unsafe { SetTimer(Some(win), WATCH_JOB, 100, None) } == 0 {
        tray::notify(
            win,
            Some(("Conversion not started", "Timer unavailable.", true)),
        );
        return false;
    }
    match thread::Builder::new()
        .name("png-webp".into())
        .spawn(move || ferrilee::convert_png_to_webp(&input))
    {
        Ok(worker) => {
            JOB.set(Some(worker));
            tray::notify(win, None);
            true
        }
        Err(err) => {
            unsafe {
                let _ = KillTimer(Some(win), WATCH_JOB);
            }
            tray::notify(
                win,
                Some(("Conversion not started", &err.to_string(), true)),
            );
            false
        }
    }
}

fn finish_conversion(win: HWND) {
    if !JOB.with_borrow(|job| job.as_ref().is_some_and(Worker::is_finished)) {
        return;
    }
    unsafe {
        let _ = KillTimer(Some(win), WATCH_JOB);
    }
    let Some(worker) = JOB.take() else { return };
    match worker.join() {
        Ok(Ok(path)) => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            tray::notify(win, Some(("WebP saved beside the PNG", &name, false)));
        }
        Ok(Err(err)) => tray::notify(win, Some(("Conversion failed", &err.to_string(), true))),
        Err(_) => tray::notify(
            win,
            Some((
                "Conversion failed",
                "The encoder stopped unexpectedly.",
                true,
            )),
        ),
    }
}

fn dismiss(win: HWND) {
    PRESS.set(None);
    if SESSION.take().is_some() {
        unsafe {
            let _ = KillTimer(Some(win), WATCH_DRAG);
            let _ = ShowWindow(win, SW_HIDE);
        }
    }
}

fn reveal(win: HWND) -> bool {
    let Some(mut s) = SESSION.get() else {
        return false;
    };
    if !s.revealed {
        s.revealed = true;
        SESSION.set(Some(s));
        // Paint while still almost invisible, then reveal the finished ring.
        unsafe {
            let _ = InvalidateRect(Some(win), None, false);
            let _ = UpdateWindow(win);
            return SetLayeredWindowAttributes(win, COLORREF(0), 255, LWA_ALPHA).is_ok();
        }
    }
    true
}

fn on_ring(pt: &POINTL) -> bool {
    SESSION
        .get()
        .is_some_and(|s| s.revealed && s.ring.accepts(Point(pt.x, pt.y)))
}

fn set_hot(win: HWND, hot: bool) -> bool {
    if let Some(mut s) = SESSION.get() {
        if s.hot != hot {
            s.hot = hot;
            SESSION.set(Some(s));
            unsafe {
                let _ = InvalidateRect(Some(win), None, false);
            }
        }
        hot
    } else {
        false
    }
}

fn down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}

fn ctrl_only() -> bool {
    down(VK_CONTROL) && !down(VK_SHIFT) && !down(VK_MENU) && !down(VK_LWIN) && !down(VK_RWIN)
}

fn watch_drag(win: HWND) {
    let Some(mut s) = SESSION.get() else { return };
    if down(VK_ESCAPE) || (!s.revealed && s.started.elapsed() > Duration::from_secs(10)) {
        dismiss(win);
        return;
    }
    // Raw mouse up may precede IDropTarget::Drop. Give OLE time to deliver it,
    // then hide even if Explorer cancelled, crashed or never started a file drag.
    if !down(VK_LBUTTON) && s.released.is_none() {
        s.released = Some(Instant::now());
        SESSION.set(Some(s));
    }
    if s.released
        .is_some_and(|t| t.elapsed() >= Duration::from_millis(250))
    {
        dismiss(win);
    }
}

fn explorer_press(pt: POINT) -> Option<Press> {
    // Allow standard Explorer and Desktop windows, not unrelated applications.
    unsafe {
        let source = GetAncestor(WindowFromPoint(pt), GA_ROOT);
        let mut name = [0; 80];
        let count = GetClassNameW(source, &mut name);
        let class = String::from_utf16_lossy(&name[..count as usize]);
        if !matches!(
            class.as_str(),
            "CabinetWClass" | "ExploreWClass" | "Progman" | "WorkerW"
        ) {
            return None;
        }
        let dpi = GetDpiForWindow(source).max(96);
        Some(Press {
            start: Point(pt.x, pt.y),
            ctrl_at_press: ctrl_only(),
            threshold: Point(
                GetSystemMetricsForDpi(SM_CXDRAG, dpi).max(1),
                GetSystemMetricsForDpi(SM_CYDRAG, dpi).max(1),
            ),
            dpi,
        })
    }
}

fn raw_mouse(win: HWND, payload: LPARAM) {
    if PAUSED.get() || busy() {
        return;
    }
    let mut input = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: WM_INPUT supplies a temporary raw input handle. Use the mouse
    // union member only after checking the return size and device type.
    let buttons = unsafe {
        let read = GetRawInputData(
            HRAWINPUT(payload.0 as _),
            RID_INPUT,
            Some((&mut input as *mut RAWINPUT).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        );
        if read == u32::MAX
            || read < (size_of::<RAWINPUTHEADER>() + size_of::<RAWMOUSE>()) as u32
            || input.header.dwType != RIM_TYPEMOUSE.0
        {
            return;
        }
        input.data.mouse.Anonymous.Anonymous.usButtonFlags as u32
    };
    if buttons & RI_MOUSE_LEFT_BUTTON_UP != 0 {
        PRESS.set(None);
        if let Some(mut s) = SESSION.get() {
            s.released = Some(Instant::now());
            SESSION.set(Some(s));
        }
        return;
    }
    let first = buttons & RI_MOUSE_LEFT_BUTTON_DOWN != 0;
    if !first && PRESS.get().is_none() {
        return;
    }
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return;
    }
    if first {
        dismiss(win);
        PRESS.set(explorer_press(pt));
        return;
    }
    let Some(press) = PRESS.get() else { return };
    if !down(VK_LBUTTON) || down(VK_ESCAPE) {
        PRESS.set(None);
        return;
    }
    let pos = Point(pt.x, pt.y);
    if !press.triggered(pos, ctrl_only()) {
        return;
    }
    PRESS.set(None);
    let ring = surface::geometry(pos, press.dpi);
    if unsafe { SetTimer(Some(win), WATCH_DRAG, 32, None) } == 0 {
        return;
    }
    SESSION.set(Some(Session {
        ring,
        started: Instant::now(),
        released: None,
        revealed: false,
        hot: false,
    }));
    if surface::probe(win, ring).is_err() {
        dismiss(win);
    }
}

unsafe extern "system" fn window_proc(win: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_INPUT => {
            raw_mouse(win, l);
            // DefWindowProc owns foreground WM_INPUT cleanup.
            return DefWindowProcW(win, msg, w, l);
        }
        WM_TIMER if w.0 == WATCH_DRAG => watch_drag(win),
        WM_TIMER if w.0 == WATCH_JOB => finish_conversion(win),
        WM_PAINT => surface::paint(win, SESSION.get().map(|s| (s.ring, s.hot))),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_CLOSE => {
            if !busy() {
                PostQuitMessage(0);
            }
        }
        tray::NOTIFY if matches!(l.0 as u32, WM_RBUTTONUP | WM_LBUTTONUP) => {
            let _ = tray::menu(win);
        }
        _ if msg != 0 && msg == TASKBAR.get() => {
            // Explorer has restarted and discarded our notification icon.
            let _ = tray::add(win);
        }
        _ => return DefWindowProcW(win, msg, w, l),
    }
    LRESULT(0)
}

fn messages() -> Result<()> {
    let mut msg = MSG::default();
    // OLE also owns hidden windows: do not restrict GetMessage to our HWND.
    unsafe {
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => return Err(Error::from_thread()),
                0 => return Ok(()),
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

fn run_sta() -> Result<()> {
    // SAFETY: the HWND, raw input and COM target are registered, run and torn
    // down on this thread, all before OleUninitialize.
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: CLASS,
            lpfnWndProc: Some(window_proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_thread());
        }
        let win = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED,
            CLASS,
            w!("Ferrilee"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )?;
        let target: IDropTarget = drop_target::Target(win).into();
        RegisterDragDrop(win, &target)?;
        let result = (|| -> Result<()> {
            let mouse = RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: 2,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: win,
            };
            RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32)?;
            TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            tray::add(win)?;
            messages()
        })();
        dismiss(win);
        tray::remove(win);
        let _ = RevokeDragDrop(win);
        let _ = DestroyWindow(win);
        result
    }
}

pub fn run() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if FindWindowW(CLASS, w!("Ferrilee")).is_ok() {
            MessageBoxW(
                None,
                w!("Ferrilee is already in the notification area."),
                w!("Ferrilee"),
                MB_ICONINFORMATION,
            );
            return Ok(());
        }
        OleInitialize(None)?;
        let result = run_sta();
        OleUninitialize();
        result
    }
}

pub fn show_error(message: &str) {
    let text: Vec<u16> = message.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Ferrilee"), MB_ICONERROR);
    }
}
