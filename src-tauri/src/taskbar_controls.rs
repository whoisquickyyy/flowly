#[cfg(target_os = "windows")]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};

    use raw_window_handle::HasWindowHandle;
    use tauri::{AppHandle, Emitter, Manager};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        CreateBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, SelectObject,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, TaskbarList,
        THBF_ENABLED, THB_FLAGS, THB_ICON, THB_TOOLTIP, THUMBBUTTON, THUMBBUTTONMASK,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        ChangeWindowMessageFilterEx, CreateIconIndirect, RegisterWindowMessageW,
        HICON, ICONINFO, MSGFLT_ALLOW, WM_COMMAND,
    };

    const BTN_PREV: u32 = 1001;
    const BTN_TOGGLE: u32 = 1002;
    const BTN_NEXT: u32 = 1003;
    const THBN_CLICKED: u32 = 0x1800;
    const SUBCLASS_ID: usize = 0x464C_5759; // "FLWY"

    struct GlobalCtx {
        app: AppHandle,
        hwnd: isize,
        tb_created_msg: u32,
        icons: Icons,
        is_playing: AtomicBool,
        toolbar_added: AtomicBool,
    }

    struct Icons {
        prev: HICON,
        play: HICON,
        pause: HICON,
        next: HICON,
    }

    unsafe impl Send for Icons {}
    unsafe impl Sync for Icons {}
    unsafe impl Send for GlobalCtx {}
    unsafe impl Sync for GlobalCtx {}

    static CTX: OnceLock<GlobalCtx> = OnceLock::new();
    static UPDATE_LOCK: Mutex<()> = Mutex::new(());

    fn make_icon(draw: impl Fn(&mut [u8; 16 * 16 * 4])) -> HICON {
        let mut pixels = [0u8; 16 * 16 * 4];
        draw(&mut pixels);
        unsafe {
            let hdc = CreateCompatibleDC(None);
            let hbm_color = CreateBitmap(16, 16, 1, 32, Some(pixels.as_ptr() as *const c_void));
            let mask_bits = [0u8; 16 * 4];
            let hbm_mask = CreateBitmap(16, 16, 1, 1, Some(mask_bits.as_ptr() as *const c_void));
            let old = SelectObject(hdc, hbm_color.into());
            let mut ii = ICONINFO {
                fIcon: true.into(),
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: hbm_mask,
                hbmColor: hbm_color,
            };
            let hicon = CreateIconIndirect(&mut ii).unwrap_or_default();
            SelectObject(hdc, old);
            let _ = DeleteObject(hbm_color.into());
            let _ = DeleteObject(hbm_mask.into());
            let _ = DeleteDC(hdc);
            hicon
        }
    }

    #[inline]
    fn set_px(buf: &mut [u8; 16 * 16 * 4], x: i32, y: i32) {
        if !(0..16).contains(&x) || !(0..16).contains(&y) {
            return;
        }
        let idx = ((y * 16 + x) * 4) as usize;
        buf[idx] = 245;
        buf[idx + 1] = 245;
        buf[idx + 2] = 248;
        buf[idx + 3] = 255;
    }

    fn create_icons() -> Icons {
        let prev = make_icon(|buf| {
            for y in 3..13 {
                set_px(buf, 3, y);
                set_px(buf, 4, y);
            }
            for x in 6..=12 {
                let half = (x - 6) * 5 / 6;
                for y in (8 - half)..=(7 + half) {
                    set_px(buf, x, y);
                }
            }
        });

        let play = make_icon(|buf| {
            for x in 4..=12 {
                let half = (12 - x) * 5 / 8;
                for y in (8 - half)..=(7 + half) {
                    set_px(buf, x, y);
                }
            }
        });

        let pause = make_icon(|buf| {
            for y in 3..13 {
                for x in [4, 5, 10, 11] {
                    set_px(buf, x, y);
                }
            }
        });

        let next = make_icon(|buf| {
            for x in 3..=9 {
                let half = (9 - x) * 5 / 6;
                for y in (8 - half)..=(7 + half) {
                    set_px(buf, x, y);
                }
            }
            for y in 3..13 {
                set_px(buf, 11, y);
                set_px(buf, 12, y);
            }
        });

        Icons {
            prev,
            play,
            pause,
            next,
        }
    }

    fn fill_tooltip(dst: &mut [u16; 260], text: &str) {
        dst.fill(0);
        for (i, u) in text.encode_utf16().take(259).enumerate() {
            dst[i] = u;
        }
    }

    fn make_button(id: u32, icon: HICON, tip: &str) -> THUMBBUTTON {
        let mut btn = THUMBBUTTON {
            dwMask: THUMBBUTTONMASK(THB_ICON.0 | THB_TOOLTIP.0 | THB_FLAGS.0),
            iId: id,
            iBitmap: 0,
            hIcon: icon,
            szTip: [0; 260],
            dwFlags: THBF_ENABLED,
        };
        fill_tooltip(&mut btn.szTip, tip);
        btn
    }

    fn apply_toolbar(ctx: &GlobalCtx, add: bool) {
        let _guard = UPDATE_LOCK.lock().unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let Ok(tb): Result<ITaskbarList3, _> =
                CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)
            else {
                return;
            };
            if tb.HrInit().is_err() {
                return;
            }
            let hwnd = HWND(ctx.hwnd as *mut c_void);
            let playing = ctx.is_playing.load(Ordering::Relaxed);
            let toggle_icon = if playing { ctx.icons.pause } else { ctx.icons.play };
            let toggle_tip = if playing { "Пауза" } else { "Воспроизвести" };

            if add || !ctx.toolbar_added.load(Ordering::Relaxed) {
                let buttons = [
                    make_button(BTN_PREV, ctx.icons.prev, "Предыдущий трек"),
                    make_button(BTN_TOGGLE, toggle_icon, toggle_tip),
                    make_button(BTN_NEXT, ctx.icons.next, "Следующий трек"),
                ];
                if tb.ThumbBarAddButtons(hwnd, &buttons).is_ok() {
                    ctx.toolbar_added.store(true, Ordering::Relaxed);
                } else if !add {
                    let _ = tb.ThumbBarUpdateButtons(hwnd, &buttons);
                }
            } else {
                let buttons = [make_button(BTN_TOGGLE, toggle_icon, toggle_tip)];
                let _ = tb.ThumbBarUpdateButtons(hwnd, &buttons);
            }
        }
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _uid_subclass: usize,
        _dw_ref_data: usize,
    ) -> LRESULT {
        if let Some(ctx) = CTX.get() {
            if msg == ctx.tb_created_msg && ctx.tb_created_msg != 0 {
                apply_toolbar(ctx, true);
            } else if msg == WM_COMMAND {
                let hi = ((wparam.0 >> 16) & 0xFFFF) as u32;
                let lo = (wparam.0 & 0xFFFF) as u32;
                if hi == THBN_CLICKED {
                    match lo {
                        BTN_PREV => {
                            let _ = ctx.app.emit("media:prev", ());
                            return LRESULT(0);
                        }
                        BTN_TOGGLE => {
                            let _ = ctx.app.emit("media:toggle", ());
                            return LRESULT(0);
                        }
                        BTN_NEXT => {
                            let _ = ctx.app.emit("media:next", ());
                            return LRESULT(0);
                        }
                        _ => {}
                    }
                }
            }
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    pub fn init(app: &AppHandle) {
        let Some(win) = app.get_webview_window("main") else {
            return;
        };
        let Ok(wh) = win.window_handle() else {
            return;
        };
        let raw_hwnd = match wh.as_raw() {
            raw_window_handle::RawWindowHandle::Win32(h) => h.hwnd.get(),
            _ => return,
        };

        let icons = create_icons();
        let tb_created_msg = unsafe {
            let wide: Vec<u16> = "TaskbarButtonCreated\0".encode_utf16().collect();
            RegisterWindowMessageW(PCWSTR(wide.as_ptr()))
        };

        if CTX
            .set(GlobalCtx {
                app: app.clone(),
                hwnd: raw_hwnd,
                tb_created_msg,
                icons,
                is_playing: AtomicBool::new(false),
                toolbar_added: AtomicBool::new(false),
            })
            .is_err()
        {
            return;
        }

        let app_clone = app.clone();
        let _ = app_clone.run_on_main_thread(move || {
            let hwnd = HWND(raw_hwnd as *mut c_void);
            unsafe {
                let _ = ChangeWindowMessageFilterEx(hwnd, WM_COMMAND, MSGFLT_ALLOW, None);
                if tb_created_msg != 0 {
                    let _ = ChangeWindowMessageFilterEx(hwnd, tb_created_msg, MSGFLT_ALLOW, None);
                }
                let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
            }
            if let Some(ctx) = CTX.get() {
                apply_toolbar(ctx, true);
            }
        });

        // Повторно ставим subclass поверх WebView2/tao после завершения инициализации окна,
        // чтобы WM_COMMAND (THBN_CLICKED) с кнопок превью гарантированно доходил до нас.
        let app_delayed = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(800));
            let _ = app_delayed.run_on_main_thread(move || {
                let hwnd = HWND(raw_hwnd as *mut c_void);
                unsafe {
                    let _ = ChangeWindowMessageFilterEx(hwnd, WM_COMMAND, MSGFLT_ALLOW, None);
                    let _ = RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
                    let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
                }
                if let Some(ctx) = CTX.get() {
                    apply_toolbar(ctx, !ctx.toolbar_added.load(Ordering::Relaxed));
                }
            });
        });
    }

    pub fn set_playing(playing: bool) {
        let Some(ctx) = CTX.get() else {
            return;
        };
        let prev = ctx.is_playing.swap(playing, Ordering::Relaxed);
        if prev != playing {
            let _ = ctx.app.run_on_main_thread(|| {
                if let Some(ctx) = CTX.get() {
                    apply_toolbar(ctx, false);
                }
            });
        }
    }
}

#[cfg(target_os = "windows")]
pub use imp::{init, set_playing};

#[cfg(not(target_os = "windows"))]
pub fn init(_app: &tauri::AppHandle) {}

#[cfg(not(target_os = "windows"))]
pub fn set_playing(_playing: bool) {}
