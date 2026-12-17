//! Legacy tray callback format: lParam is the mouse event, wParam is the icon ID.
use super::{busy, dismiss, PAUSED};
use windows::{
    core::{w, Error, Result},
    Win32::{
        Foundation::{E_FAIL, HWND, LPARAM, POINT, WPARAM},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

pub const NOTIFY: u32 = WM_APP + 1;

// Keep shell strings NUL-terminated even if a long filename is truncated.
fn wide<const N: usize>(text: &str) -> [u16; N] {
    let mut target = [0; N];
    for (unit, out) in text.encode_utf16().zip(&mut target[..N - 1]) {
        *out = unit;
    }
    if (0xD800..=0xDBFF).contains(&target[N - 2]) {
        target[N - 2] = 0;
    }
    target
}

fn icon_info(win: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: win,
        uID: 1,
        ..Default::default()
    }
}

fn tip() -> [u16; 128] {
    wide(if busy() {
        "Ferrilee • Converting PNG…"
    } else if PAUSED.get() {
        "Ferrilee • Paused"
    } else {
        "Ferrilee • Ctrl + drag one PNG in Explorer"
    })
}

pub fn add(win: HWND) -> Result<()> {
    // Original 32-bit BGRA ring with a 1-bit transparency mask; no bundled assets.
    let mut mask = [0xff; 32 * 4];
    let mut pixels = [0u8; 32 * 32 * 4];
    for i in 0..1024usize {
        let x = (i % 32) as i32 * 2 - 31;
        let y = (i / 32) as i32 * 2 - 31;
        let distance = x * x + y * y;
        if distance <= 31 * 31 {
            mask[i / 8] &= !(0x80 >> (i % 8));
            let color = if (13 * 13..=26 * 26).contains(&distance) {
                [199, 242, 95, 255]
            } else {
                [55, 32, 23, 255]
            };
            pixels[i * 4..i * 4 + 4].copy_from_slice(&color);
        }
    }
    // SAFETY: mask is a 1-bpp, DWORD-aligned 32x32 bitmap; pixels is 32-bpp.
    // Shell copies the icon when the notification is added.
    unsafe {
        let icon = CreateIcon(None, 32, 32, 1, 32, mask.as_ptr(), pixels.as_ptr())?;
        let data = NOTIFYICONDATAW {
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: NOTIFY,
            hIcon: icon,
            szTip: tip(),
            ..icon_info(win)
        };
        let added = Shell_NotifyIconW(NIM_ADD, &data);
        let _ = DestroyIcon(icon);
        if !added.as_bool() {
            return Err(Error::new(E_FAIL, "Windows couldn't add the tray icon."));
        }
    }
    Ok(())
}

pub fn notify(win: HWND, message: Option<(&str, &str, bool)>) {
    let mut data = NOTIFYICONDATAW {
        uFlags: NIF_TIP,
        szTip: tip(),
        ..icon_info(win)
    };
    if let Some((title, text, error)) = message {
        data.uFlags = NIF_TIP | NIF_INFO;
        data.szInfoTitle = wide(title);
        data.szInfo = wide(text);
        data.dwInfoFlags = if error { NIIF_ERROR } else { NIIF_INFO };
    }
    // SAFETY: cbSize, hWnd and uID match add().
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

pub fn remove(win: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon_info(win));
    }
}

pub fn menu(win: HWND) -> Result<()> {
    const TOGGLE: usize = 1;
    const EXIT: usize = 2;
    dismiss(win);
    // SAFETY: all menu strings are static UTF-16 and the popup lives through
    // TrackPopupMenu only. Returning the command avoids routing WM_COMMAND.
    let choice = unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor)?;
        let menu = CreatePopupMenu()?;
        let result = (|| -> Result<usize> {
            let help = if busy() {
                w!("Converting PNG…")
            } else {
                w!("Ctrl + drag one PNG → WebP")
            };
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, help)?;
            let toggle = if PAUSED.get() {
                w!("Resume Ctrl + drag")
            } else {
                w!("Pause Ctrl + drag")
            };
            AppendMenuW(menu, MF_STRING, TOGGLE, toggle)?;
            let exit_flags = if busy() { MF_GRAYED } else { MF_STRING };
            AppendMenuW(menu, exit_flags, EXIT, w!("Exit Ferrilee"))?;
            let _ = SetForegroundWindow(win);
            let selection = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                None,
                win,
                None,
            );
            let _ = PostMessageW(Some(win), WM_NULL, WPARAM(0), LPARAM(0));
            Ok(selection.0 as usize)
        })();
        let _ = DestroyMenu(menu);
        result?
    };
    match choice {
        TOGGLE => {
            PAUSED.set(!PAUSED.get());
            notify(win, None);
        }
        EXIT if !busy() => unsafe {
            PostQuitMessage(0);
        },
        _ => {}
    }
    Ok(())
}
