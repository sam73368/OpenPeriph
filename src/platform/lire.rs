//! Copier le texte à l'écran : une image figée de l'écran, un cadre à la souris, puis le lecteur de texte de
//! Windows. L'image reste dans la mémoire du PC, le temps de la lecture.

use super::win::err;
use std::cell::RefCell;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;

type Res<T> = std::result::Result<T, String>;

/// Image en mémoire, avec son contexte de dessin.
struct Bitmap {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
}

impl Bitmap {
    unsafe fn new(like: HDC, w: i32, h: i32) -> Self {
        unsafe {
            let dc = CreateCompatibleDC(Some(like));
            let bmp = CreateCompatibleBitmap(like, w, h);
            let old = SelectObject(dc, bmp.into());
            Self { dc, bmp, old }
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

struct Pick {
    size: (i32, i32),
    clear: Bitmap,
    dark: Bitmap,
    back: Bitmap,
    from: Option<(i32, i32)>,
    to: (i32, i32),
    /// Fini : le cadre choisi, ou rien si l'utilisateur a annulé.
    done: Option<Option<RECT>>,
}

impl Pick {
    fn frame(&self) -> Option<RECT> {
        let (a, b) = (self.from?, self.to);
        Some(RECT { left: a.0.min(b.0).max(0), top: a.1.min(b.1).max(0), right: a.0.max(b.0).min(self.size.0), bottom: a.1.max(b.1).min(self.size.1) })
    }
}

thread_local!(static PICK: RefCell<Option<Pick>> = const { RefCell::new(None) });

unsafe extern "system" fn on_pick(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    let used = PICK.with(|p| {
        let mut p = p.borrow_mut();
        let Some(p) = p.as_mut() else { return false };
        match m {
            WM_ERASEBKGND => {}
            WM_PAINT => unsafe {
                let (w, h2) = p.size;
                let _ = BitBlt(p.back.dc, 0, 0, w, h2, Some(p.dark.dc), 0, 0, SRCCOPY);
                if let Some(r) = p.frame() {
                    let _ = BitBlt(p.back.dc, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(p.clear.dc), r.left, r.top, SRCCOPY);
                    let b = CreateSolidBrush(COLORREF(0x00FF_5C7E));
                    for k in 0..2 {
                        FrameRect(p.back.dc, &RECT { left: r.left - k, top: r.top - k, right: r.right + k, bottom: r.bottom + k }, b);
                    }
                    let _ = DeleteObject(b.into());
                }
                let mut s = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut s);
                let _ = BitBlt(dc, 0, 0, w, h2, Some(p.back.dc), 0, 0, SRCCOPY);
                let _ = EndPaint(h, &s);
            },
            WM_LBUTTONDOWN => {
                (p.from, p.to) = (Some(at), at);
                unsafe { SetCapture(h) };
            }
            WM_MOUSEMOVE if p.from.is_some() => {
                p.to = at;
                let _ = unsafe { InvalidateRect(Some(h), None, false) };
            }
            WM_LBUTTONUP if p.from.is_some() => {
                p.to = at;
                // Un simple clic n'est pas un cadre.
                let r = p.frame().filter(|r| r.right - r.left > 5 && r.bottom - r.top > 5);
                if r.is_some() {
                    p.done = Some(r);
                }
                p.from = None;
                let _ = unsafe { InvalidateRect(Some(h), None, false) };
            }
            WM_RBUTTONDOWN | WM_CLOSE => p.done = Some(None),
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => p.done = Some(None),
            // Une autre fenêtre passe devant : on ne garde pas l'écran en otage.
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => p.done = p.done.or(Some(None)),
            _ => return false,
        }
        true
    });
    if m == WM_LBUTTONUP {
        // Hors de l'emprunt : Windows peut rappeler cette fonction tout de suite.
        let _ = unsafe { ReleaseCapture() };
    }
    if used {
        return LRESULT((m == WM_ERASEBKGND) as isize);
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() }
}

/// Montre l'écran figé et attend un cadre. Retourne les pixels choisis (bleu, vert, rouge, alpha).
fn pick() -> Res<Option<(Vec<u8>, i32, i32)>> {
    unsafe {
        let (x, y, w, h) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let screen = GetDC(None);
        let (clear, dark, back) = (Bitmap::new(screen, w, h), Bitmap::new(screen, w, h), Bitmap::new(screen, w, h));
        let shot = BitBlt(clear.dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT);
        ReleaseDC(None, screen);
        shot.map_err(err)?;
        // Écran assombri : la moitié de chaque couleur.
        let _ = PatBlt(dark.dc, 0, 0, w, h, BLACKNESS);
        let _ = AlphaBlend(dark.dc, 0, 0, w, h, clear.dc, 0, 0, w, h, BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 130, AlphaFormat: 0 });
        let class = WNDCLASSW { lpfnWndProc: Some(on_pick), hInstance: GetModuleHandleW(None).map_err(err)?.into(), hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(), lpszClassName: w!("OpenPeriphLecture"), ..Default::default() };
        RegisterClassW(&class);
        PICK.set(Some(Pick { size: (w, h), clear, dark, back, from: None, to: (0, 0), done: None }));
        let win = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("OpenPeriphLecture"), w!("OpenPeriph"), WS_POPUP, x, y, w, h, None, None, Some(class.hInstance), None);
        let win = match win {
            Ok(w) => w,
            Err(e) => {
                PICK.set(None);
                return Err(err(e));
            }
        };
        let _ = ShowWindow(win, SW_SHOW);
        let _ = SetForegroundWindow(win);
        let _ = SetFocus(Some(win));
        let start = std::time::Instant::now();
        let frame = loop {
            MsgWaitForMultipleObjects(None, false, 200, QS_ALLINPUT);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            if let Some(r) = PICK.with(|p| p.borrow().as_ref().and_then(|p| p.done)) {
                break r;
            }
            if start.elapsed().as_secs() > 60 {
                break None;
            }
        };
        // L'image part avec la fenêtre, quoi qu'il arrive.
        let p = PICK.take();
        let _ = DestroyWindow(win);
        let (Some(p), Some(r)) = (p, frame) else { return Ok(None) };
        let (rw, rh) = (r.right - r.left, r.bottom - r.top);
        let part = Bitmap::new(p.clear.dc, rw, rh);
        BitBlt(part.dc, 0, 0, rw, rh, Some(p.clear.dc), r.left, r.top, SRCCOPY).map_err(err)?;
        let mut px = vec![0u8; (rw * rh * 4) as usize];
        // GetDIBits demande une image qui n'est choisie dans aucun contexte.
        SelectObject(part.dc, part.old);
        let n = GetDIBits(part.dc, part.bmp, 0, rh as u32, Some(px.as_mut_ptr().cast()), &mut info(rw, rh), DIB_RGB_COLORS);
        if n != rh {
            return Err("l'image de l'écran n'a pas pu être lue".into());
        }
        Ok(Some((px, rw, rh)))
    }
}

/// Lit le texte d'une image avec le moteur de Windows, dans les langues installées.
pub fn ocr(px: &[u8], w: i32, h: i32) -> Res<String> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    let e = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| "Windows n'a pas de lecteur de texte dans ta langue. Ajoute-le dans Paramètres, Heure et langue, Langue.".to_string())?;
    let max = OcrEngine::MaxImageDimension().unwrap_or(2600);
    let (px, w, h) = crate::lire::enlarge(px, w as usize, h as usize, max as usize);
    let d = DataWriter::new().map_err(err)?;
    d.WriteBytes(&px).map_err(err)?;
    let b = d.DetachBuffer().map_err(err)?;
    let b = SoftwareBitmap::CreateCopyFromBuffer(&b, BitmapPixelFormat::Bgra8, w as i32, h as i32).map_err(err)?;
    let r = e.RecognizeAsync(&b).and_then(|a| a.join()).map_err(err)?;
    let mut t = vec![];
    for l in r.Lines().map_err(err)? {
        t.push(l.Text().map_err(err)?.to_string());
    }
    Ok(t.join("\r\n"))
}

pub fn set_clipboard(t: &str) -> Res<()> {
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    let w: Vec<u16> = t.encode_utf16().chain([0]).collect();
    unsafe {
        // Un autre programme peut tenir le presse-papiers un court instant.
        let mut tries = 0;
        while let Err(e) = OpenClipboard(None) {
            tries += 1;
            if tries > 20 {
                return Err(err(e));
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let r = (|| -> Result<()> {
            EmptyClipboard()?;
            let g = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2)?;
            std::ptr::copy_nonoverlapping(w.as_ptr(), GlobalLock(g) as *mut u16, w.len());
            let _ = GlobalUnlock(g);
            // Windows devient propriétaire de la mémoire.
            SetClipboardData(13, Some(HANDLE(g.0))).map(|_| ())
        })();
        let _ = CloseClipboard();
        r.map_err(err)
    }
}

/// Fige l'écran, attend un cadre, lit le texte et le copie. `None` : annulé.
pub fn read_screen() -> Res<Option<String>> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let r = (|| -> Res<Option<String>> {
        let Some((px, w, h)) = pick()? else { return Ok(None) };
        let t = ocr(&px, w, h)?;
        if !t.is_empty() {
            set_clipboard(&t)?;
        }
        Ok(Some(t))
    })();
    if let Ok(Some(t)) = &r {
        notice(&if t.is_empty() { "Aucun texte lu dans ce cadre".into() } else { format!("Copié : {}", crate::lire::short(t)) });
    } else if let Err(e) = &r {
        notice(e);
    }
    if com {
        unsafe { CoUninitialize() };
    }
    r
}

unsafe extern "system" fn on_notice(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_PAINT {
            let mut s = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut s);
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let b = CreateSolidBrush(COLORREF(0x001D_1715));
            FillRect(dc, &r, b);
            let _ = DeleteObject(b.into());
            let f = CreateFontW(-(r.bottom * 2 / 5), 0, 0, 0, 500, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
            let old = SelectObject(dc, f.into());
            SetTextColor(dc, COLORREF(0x00F6_EEEC));
            SetBkMode(dc, TRANSPARENT);
            let mut t = [0u16; 256];
            let n = GetWindowTextW(h, &mut t) as usize;
            r.left += r.bottom / 3;
            r.right -= r.bottom / 3;
            DrawTextW(dc, &mut t[..n], &mut r, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
            SelectObject(dc, old);
            let _ = DeleteObject(f.into());
            let _ = EndPaint(h, &s);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}

/// Petit message en bas de l'écran, sans voler le clavier.
fn notice(t: &str) {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(on_notice), lpszClassName: w!("OpenPeriphMessage"), ..Default::default() };
        RegisterClassW(&class);
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let (w, h) = ((sw / 3).max(420), (sh / 24).max(42));
        let Ok(win) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, w!("OpenPeriphMessage"), &HSTRING::from(t), WS_POPUP, (sw - w) / 2, sh - h * 3, w, h, None, None, None, None) else { return };
        let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
        let end = std::time::Instant::now() + std::time::Duration::from_millis(1800);
        while std::time::Instant::now() < end {
            MsgWaitForMultipleObjects(None, false, 60, QS_ALLINPUT);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        let _ = DestroyWindow(win);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Écrit un texte dans une image, puis le relit. Essaie aussi le presse-papiers.
    #[test]
    #[ignore]
    fn vrai_texte() {
        let (w, h) = (520, 90);
        let px = unsafe {
            let screen = GetDC(None);
            let b = Bitmap::new(screen, w, h);
            ReleaseDC(None, screen);
            let _ = PatBlt(b.dc, 0, 0, w, h, WHITENESS);
            let f = CreateFontW(-22, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
            let old = SelectObject(b.dc, f.into());
            let mut t: Vec<u16> = "Hello keyboard 2027\nSecond line of text".encode_utf16().collect();
            DrawTextW(b.dc, &mut t, &mut RECT { left: 10, top: 8, right: w, bottom: h }, DT_LEFT);
            SelectObject(b.dc, old);
            let _ = DeleteObject(f.into());
            SelectObject(b.dc, b.old);
            let mut px = vec![0u8; (w * h * 4) as usize];
            GetDIBits(b.dc, b.bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info(w, h), DIB_RGB_COLORS);
            px
        };
        let r = ocr(&px, w, h);
        println!("texte lu : {r:?}");
        println!("presse-papiers : {:?}", set_clipboard("essai é"));
        if let Ok(t) = r {
            assert!(t.contains("keyboard 2027") && t.contains("Second line"), "{t}");
        }
    }
}
