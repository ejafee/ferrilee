//! Native Windows smoke test. It exercises the actual COM vtable and a Shell
//! IDataObject without taking over the mouse or showing a window. Real hardware
//! is still needed to verify Explorer routing, raw input, tray and paint behavior.
use super::*;
use std::{fs, os::windows::ffi::OsStrExt, path::Path};
use windows::Win32::{
    System::{
        Com::IDataObject,
        Ole::{DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE},
        SystemServices::MODIFIERKEYS_FLAGS,
    },
    UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName},
};

fn shell_file(path: &Path) -> IDataObject {
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).unwrap();
        item.BindToHandler(None, &BHID_DataObject).unwrap()
    }
}

fn arm() {
    SESSION.set(Some(Session {
        ring: Ring::at(Point(100, 100), 96, None),
        started: Instant::now(),
        released: None,
        revealed: false,
        hot: false,
    }));
}

struct TestWindow(HWND);
impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe {
            dismiss(self.0);
            let _ = RevokeDragDrop(self.0);
            let _ = DestroyWindow(self.0);
            OleUninitialize();
        }
    }
}

#[test]
fn shell_copy_only_and_center_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("rød 🪴.PNG");
    let txt = dir.path().join("unsupported.txt");
    let mut bytes = Vec::new();
    {
        let encoder = png::Encoder::new(&mut bytes, 1, 1);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[87]).unwrap();
        writer.finish().unwrap();
    }
    fs::write(&png, &bytes).unwrap();
    fs::write(&txt, "not an image").unwrap();

    // SAFETY: one thread owns the STA, its hidden HWND and all COM objects.
    // No clipboard access, synthesized input, Explorer process or files outside
    // this test directory are needed.
    unsafe {
        OleInitialize(None).unwrap();
        let window = TestWindow(
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Ferrilee test"),
                WS_POPUP,
                0,
                0,
                208,
                208,
                None,
                None,
                None,
                None,
            )
            .unwrap(),
        );
        let target: IDropTarget = drop_target::Target(window.0).into();
        RegisterDragDrop(window.0, &target).unwrap();
        let data = shell_file(&png);
        let other = shell_file(&txt);
        let keys = MODIFIERKEYS_FLAGS::default();
        let center = POINTL { x: 100, y: 100 };
        let ring = POINTL { x: 170, y: 100 };
        let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE;

        for (object, mut effect) in [(&other, allowed), (&data, DROPEFFECT_MOVE)] {
            arm();
            target.DragEnter(object, keys, ring, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
            target.DragLeave().unwrap();
            assert!(!busy());
        }

        arm();
        let mut effect = allowed;
        target.DragEnter(&data, keys, center, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_NONE);
        effect = allowed;
        target.Drop(&data, keys, center, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_NONE);
        assert!(!busy());
        assert!(!png.with_extension("webp").exists());

        arm();
        effect = allowed;
        target.DragEnter(&data, keys, center, &mut effect).unwrap();
        effect = allowed;
        target.DragOver(keys, ring, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_COPY);
        effect = allowed;
        target.Drop(&data, keys, ring, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_COPY);
        let result = JOB
            .take()
            .expect("worker must start")
            .join()
            .unwrap()
            .unwrap();
        let _ = KillTimer(Some(window.0), WATCH_JOB);
        assert_eq!(result, png.with_extension("webp"));
        assert_eq!(&fs::read(result).unwrap()[8..12], b"WEBP");
        assert_eq!(fs::read(&png).unwrap(), bytes);
    }
}
