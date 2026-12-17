//! A native, nonactivating ring. Nothing drawn here reads or creates a file.
use crate::gesture::{Point, Ring};
use windows::{
    core::{w, Error, Result},
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    },
};

pub fn geometry(cursor: Point, dpi: u32) -> Ring {
    let pt = POINT {
        x: cursor.0,
        y: cursor.1,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: info is initialized and sized for the MONITORINFO API.
    let work = unsafe {
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).as_bool().then(|| {
            let area = info.rcWork;
            (Point(area.left, area.top), Point(area.right, area.bottom))
        })
    };
    Ring::at(cursor, dpi, work)
}

pub fn probe(win: HWND, ring: Ring) -> Result<()> {
    let side = ring.radius * 2;
    // SAFETY: win is the UI thread's own popup. Windows owns the region on success.
    unsafe {
        // Alpha 0 or WS_EX_TRANSPARENT would let the OLE drag pass right through.
        SetLayeredWindowAttributes(win, COLORREF(0), 1, LWA_ALPHA)?;
        let region = CreateEllipticRgn(0, 0, side, side);
        if region.is_invalid() {
            return Err(Error::from_thread());
        }
        if SetWindowRgn(win, Some(region), false) == 0 {
            let error = Error::from_thread();
            let _ = DeleteObject(region.into());
            return Err(error);
        }
        SetWindowPos(
            win,
            Some(HWND_TOPMOST),
            ring.center.0 - ring.radius,
            ring.center.1 - ring.radius,
            side,
            side,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | ((g as u32) << 8) | ((b as u32) << 16))
}

fn label(dc: HDC, radius: i32, y: i32, px: i32, text: &str, ink: COLORREF) {
    let mut text: Vec<u16> = text.encode_utf16().collect();
    let mut rect = RECT {
        left: 0,
        right: 2 * radius,
        top: y - px,
        bottom: y + px,
    };
    // SAFETY: the font is private to this paint call. Restore before deletion.
    unsafe {
        let font = CreateFontW(
            -px,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old = SelectObject(dc, font.into());
        SetTextColor(dc, ink);
        DrawTextW(
            dc,
            &mut text,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
    }
}

pub fn paint(win: HWND, ring: Option<(Ring, bool)>) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: paired Begin/EndPaint, no borrowed brush or region survives the call.
    unsafe {
        let dc = BeginPaint(win, &mut ps);
        if let Some((ring, hot)) = ring {
            let r = ring.radius;
            let inner = ring.inner();
            let bounds = RECT {
                left: 0,
                top: 0,
                right: 2 * r,
                bottom: 2 * r,
            };
            let dark = rgb(23, 32, 55);
            let mint = rgb(95, 242, 199);
            let (base, text) = if hot { (mint, dark) } else { (dark, mint) };
            let brush = CreateSolidBrush(base);
            FillRect(dc, &bounds, brush);
            let _ = DeleteObject(brush.into());
            let hole = CreateEllipticRgn(r - inner, r - inner, r + inner, r + inner);
            let core = CreateSolidBrush(rgb(245, 248, 255));
            let _ = FillRgn(dc, hole, core);
            let _ = DeleteObject(hole.into());
            let _ = DeleteObject(core.into());
            SetBkMode(dc, TRANSPARENT);
            label(dc, r, r * 3 / 10, r / 4, "WebP", text);
            label(dc, r, r, r * 15 / 100, "Cancel", dark);
            label(
                dc,
                r,
                r * 17 / 10,
                r * 15 / 100,
                if hot { "Release" } else { "Drop here" },
                text,
            );
        }
        let _ = EndPaint(win, &ps);
    }
}
