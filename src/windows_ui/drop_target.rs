//! Explorer's drag data stays in this STA. Only an owned PathBuf goes to the worker.
use super::{begin_conversion, dismiss, on_ring, reveal, set_hot, SESSION};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Component, PathBuf, Prefix},
};
use windows::{
    core::{implement, Ref, Result},
    Win32::{
        Foundation::{E_POINTER, HWND, POINTL},
        System::{
            Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL},
            Ole::{
                IDropTarget, IDropTarget_Impl, ReleaseStgMedium, CF_HDROP, DROPEFFECT,
                DROPEFFECT_COPY, DROPEFFECT_NONE,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{DragQueryFileW, HDROP},
    },
};

#[implement(IDropTarget)]
pub struct Target(pub HWND);

struct Medium(STGMEDIUM);
impl Drop for Medium {
    fn drop(&mut self) {
        // GetData transferred this STGMEDIUM to us, not a WM_DROPFILES handle.
        // ReleaseStgMedium respects the provider's pUnkForRelease. Never DragFinish it.
        unsafe { ReleaseStgMedium(&mut self.0) }
    }
}

fn png(data: Ref<'_, IDataObject>) -> Option<PathBuf> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    };
    // SAFETY: access only the negotiated union variant, while Medium owns it.
    // Request UTF-16 and allocate the terminator DragQueryFileW excludes from n.
    unsafe {
        let medium = Medium(data.as_ref()?.GetData(&format).ok()?);
        if medium.0.tymed != format.tymed {
            return None;
        }
        let hdrop = HDROP(medium.0.u.hGlobal.0);
        if hdrop.is_invalid() || DragQueryFileW(hdrop, u32::MAX, None) != 1 {
            return None;
        }
        let n = DragQueryFileW(hdrop, 0, None);
        if !(1..=32767).contains(&n) {
            return None;
        }
        let mut buf = vec![0u16; n as usize + 1];
        if DragQueryFileW(hdrop, 0, Some(&mut buf)) != n {
            return None;
        }
        let path = PathBuf::from(OsString::from_wide(&buf[..n as usize]));
        // No shell URLs, virtual files, UNC or device namespaces in this prototype.
        let Component::Prefix(prefix) = path.components().next()? else {
            return None;
        };
        (matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
            && path.is_absolute()
            && path.extension()?.eq_ignore_ascii_case("png"))
        .then_some(path)
    }
}

// OLE supplies the source's allowed effects on entry. Clear them before processing:
// an error, unsupported payload or cancelled drop must never request a MOVE.
fn negotiate(effect: *mut DROPEFFECT, accept: impl FnOnce() -> bool) -> Result<()> {
    if effect.is_null() {
        return Err(E_POINTER.into());
    }
    // SAFETY: OLE supplies a valid in/out slot for the duration of the callback.
    // Don't hold a mutable reference while querying an external COM object.
    unsafe {
        let allowed = (*effect).contains(DROPEFFECT_COPY);
        *effect = DROPEFFECT_NONE;
        if allowed && accept() {
            *effect = DROPEFFECT_COPY;
        }
    }
    Ok(())
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let win = self.0;
        let mut supported = false;
        let result = negotiate(effect, || {
            supported = SESSION.get().is_some() && png(data).is_some() && reveal(win);
            supported && set_hot(win, on_ring(pt))
        });
        if !supported {
            dismiss(win);
        }
        result
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        negotiate(effect, || set_hot(self.0, on_ring(pt)))
    }

    fn DragLeave(&self) -> Result<()> {
        // Moving outside the ring should still allow re-entry while dragging.
        set_hot(self.0, false);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let win = self.0;
        let hit = on_ring(pt);
        dismiss(win);
        negotiate(effect, || {
            hit && png(data).is_some_and(|path| begin_conversion(win, path))
        })
    }
}
