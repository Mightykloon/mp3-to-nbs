//! The window itself, with nothing but what Windows brings along.

use mp3_to_nbs::convert::{Detail, Done, Options, convert};
use mp3_to_nbs::screen::{Action, COLUMNS, Finished, Ink, Page, ROWS, Scene, draw, music};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_SPACE};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The timer's pace in milliseconds. The pictures move at every second one.
const PACE: u32 = 33;
/// How far the bar may move at once. A song takes a second or two, too short to see the bunny run.
const STRIDE: f32 = 0.014;
const STYLE: WINDOW_STYLE = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

/// A file being converted on a thread of its own.
struct Work {
    path: PathBuf,
    /// How much is done, as the bits of a number from 0 to 1.
    progress: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<Option<Done>, String>>>,
    shown: f32,
}

struct App {
    options: Options,
    queue: VecDeque<PathBuf>,
    work: Option<Work>,
    finished: Vec<Finished>,
    /// The last .nbs file made.
    last: Option<PathBuf>,
    beat: u64,
    page: Page,
    font: HFONT,
    /// The size of a character in pixels.
    cell: (i32, i32),
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Does something with the program's state, unless that is in use (a message that came in the middle of another).
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn run(files: Vec<PathBuf>) {
    // SAFETY: plain calls into Windows with pointers to locals that outlive them.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let class = wide("mp3-to-nbs");
        let kind = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(message),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: GetStockObject(BLACK_BRUSH) as HBRUSH,
            lpszMenuName: null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&kind);
        let window = CreateWindowExW(0, class.as_ptr(), wide("mp3 to nbs").as_ptr(), STYLE, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, null_mut(), null_mut(), instance, null());
        if window.is_null() {
            return;
        }
        let options = Options::default();
        let page = draw(&Scene::Waiting, &options, 0);
        let mut app = App { options, queue: VecDeque::new(), work: None, finished: Vec::new(), last: None, beat: 0, page, font: null_mut(), cell: (9, 18) };
        app.add(files);
        APP.with(|a| *a.borrow_mut() = Some(app));
        let dark = 1i32;
        DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), 4);
        fit(window, GetDpiForWindow(window));
        // to the middle of the screen
        let (mut place, mut area) = (std::mem::zeroed::<RECT>(), std::mem::zeroed::<RECT>());
        GetWindowRect(window, &mut place);
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0);
        let middle = |from: i32, to: i32, size: i32| (from + (to - from - size) / 2).max(from);
        SetWindowPos(window, null_mut(), middle(area.left, area.right, place.right - place.left), middle(area.top, area.bottom, place.bottom - place.top), 0, 0, SWP_NOSIZE | SWP_NOZORDER);
        DragAcceptFiles(window, 1);
        SetTimer(window, 1, PACE, None);
        ShowWindow(window, SW_SHOW);

        let mut msg = std::mem::zeroed::<MSG>();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Makes the font for a screen's resolution, and the window as large as the page.
unsafe fn fit(window: HWND, dpi: u32) {
    unsafe {
        let font = CreateFontW(-(15 * dpi as i32 / 96), 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, (FIXED_PITCH | FF_MODERN) as u32, wide("Consolas").as_ptr());
        let dc = GetDC(window);
        let before = SelectObject(dc, font);
        let mut size = std::mem::zeroed::<TEXTMETRICW>();
        GetTextMetricsW(dc, &mut size);
        SelectObject(dc, before);
        ReleaseDC(window, dc);
        let cell = (size.tmAveCharWidth, size.tmHeight);
        let old = with(|a| {
            a.cell = cell;
            std::mem::replace(&mut a.font, font)
        });
        if let Some(old) = old.filter(|f| !f.is_null()) {
            DeleteObject(old);
        }
        let mut place = RECT { left: 0, top: 0, right: cell.0 * COLUMNS as i32, bottom: cell.1 * ROWS as i32 };
        AdjustWindowRectExForDpi(&mut place, STYLE, 0, 0, dpi);
        SetWindowPos(window, null_mut(), 0, 0, place.right - place.left, place.bottom - place.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        InvalidateRect(window, null(), 0);
    }
}

unsafe extern "system" fn message(window: HWND, kind: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with a window of ours and, for each message, the parameters that belong to it.
    unsafe {
        match kind {
            WM_TIMER => {
                if with(App::step) == Some(true) {
                    InvalidateRect(window, null(), 0);
                }
            }
            WM_PAINT => {
                let mut paint = std::mem::zeroed::<PAINTSTRUCT>();
                let dc = BeginPaint(window, &mut paint);
                with(|a| a.paint(dc));
                EndPaint(window, &paint);
            }
            WM_ERASEBKGND => return 1,
            WM_DROPFILES => {
                let drop = w as HDROP;
                let files = (0..DragQueryFileW(drop, u32::MAX, null_mut(), 0))
                    .map(|i| {
                        let mut name = vec![0u16; DragQueryFileW(drop, i, null_mut(), 0) as usize + 1];
                        let n = DragQueryFileW(drop, i, name.as_mut_ptr(), name.len() as u32) as usize;
                        PathBuf::from(std::ffi::OsString::from_wide(&name[..n]))
                    })
                    .collect();
                DragFinish(drop);
                with(|a| a.add(files));
            }
            WM_LBUTTONUP => {
                let at = ((l & 0xFFFF) as i16 as i32, (l >> 16 & 0xFFFF) as i16 as i32);
                if let Some(action) = with(|a| a.under(at)).flatten() {
                    act(window, action);
                }
            }
            WM_KEYDOWN => {
                let action = with(|a| match (w as u16, a.work.is_some(), a.finished.is_empty()) {
                    (VK_ESCAPE, true, _) => Some(Action::Cancel),
                    (VK_RETURN | VK_SPACE, false, true) => Some(Action::Select),
                    (VK_RETURN | VK_SPACE | VK_ESCAPE, false, false) => Some(Action::Again),
                    _ => None,
                });
                if let Some(action) = action.flatten() {
                    act(window, action);
                }
            }
            WM_SETCURSOR if l as u32 & 0xFFFF == HTCLIENT => {
                let mut at = POINT { x: 0, y: 0 };
                GetCursorPos(&mut at);
                ScreenToClient(window, &mut at);
                let hand = with(|a| a.under((at.x, at.y))).flatten().is_some();
                SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
                return 1;
            }
            WM_DPICHANGED => {
                let place = &*(l as *const RECT);
                SetWindowPos(window, null_mut(), place.left, place.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                fit(window, (w & 0xFFFF) as u32);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, kind, w, l),
        }
        0
    }
}

/// What a button does. The dialog and the shell run messages of their own, so the state isn't held meanwhile.
fn act(window: HWND, action: Action) {
    match action {
        Action::Select => {
            let files = select(window);
            with(|a| a.add(files));
        }
        Action::Show => {
            if let Some(Some(file)) = with(|a| a.last.clone()) {
                show(&file);
            }
        }
        _ => {
            with(|a| match action {
                Action::Drums => a.options.drums ^= true,
                Action::Midi => a.options.midi ^= true,
                Action::Less => a.options.detail = Detail::Less,
                Action::Normal => a.options.detail = Detail::Normal,
                Action::More => a.options.detail = Detail::More,
                Action::Cancel => {
                    a.queue.clear();
                    if let Some(work) = a.work.take() {
                        work.stop.store(true, Ordering::Relaxed);
                    }
                }
                Action::Again => a.finished.clear(),
                Action::Select | Action::Show => (),
            });
        }
    }
}

/// Windows' own dialog to choose files.
fn select(window: HWND) -> Vec<PathBuf> {
    let filter = wide("Music (*.mp3, *.wav)\0*.mp3;*.wav\0All files\0*.*\0");
    let mut names = vec![0u16; 32 * 1024];
    // SAFETY: the structure is filled as documented; both buffers live until the dialog is closed.
    let chosen = unsafe {
        let mut ask = std::mem::zeroed::<OPENFILENAMEW>();
        ask.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        ask.hwndOwner = window;
        ask.lpstrFilter = filter.as_ptr();
        ask.lpstrFile = names.as_mut_ptr();
        ask.nMaxFile = names.len() as u32;
        ask.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_ALLOWMULTISELECT | OFN_NOCHANGEDIR;
        GetOpenFileNameW(&mut ask) != 0
    };
    if !chosen {
        return Vec::new();
    }
    // one file is a path; several are their folder and then the names
    let mut parts = names.split(|&c| c == 0).take_while(|p| !p.is_empty()).map(|p| PathBuf::from(std::ffi::OsString::from_wide(p)));
    let Some(first) = parts.next() else { return Vec::new() };
    let rest: Vec<PathBuf> = parts.map(|name| first.join(name)).collect();
    if rest.is_empty() { vec![first] } else { rest }
}

/// Opens the folder of a file with the file marked.
fn show(file: &Path) {
    use std::os::windows::ffi::OsStrExt;
    let mut what = wide("/select,\"");
    what.pop();
    what.extend(file.as_os_str().encode_wide());
    what.extend([b'"' as u16, 0]);
    // SAFETY: all strings end with a zero and outlive the call.
    unsafe {
        ShellExecuteW(null_mut(), null(), wide("explorer.exe").as_ptr(), what.as_ptr(), null(), SW_SHOWNORMAL);
    }
}

impl App {
    /// Puts files in line. New ones after everything is done start afresh.
    fn add(&mut self, files: Vec<PathBuf>) {
        let files = music(files);
        if files.is_empty() {
            return;
        }
        if self.work.is_none() {
            self.finished.clear();
        }
        self.queue.extend(files);
    }

    fn under(&self, at: (i32, i32)) -> Option<Action> {
        let place = |v: i32, size: i32| usize::try_from(v.div_euclid(size.max(1))).ok();
        self.page.clicked(place(at.0, self.cell.0)?, place(at.1, self.cell.1)?)
    }

    /// Moves everything on by one beat of the timer; true if there is something new to see.
    fn step(&mut self) -> bool {
        self.beat += 1;
        if let Some(work) = &mut self.work {
            let real = f32::from_bits(work.progress.load(Ordering::Relaxed));
            let over = work.thread.as_ref().is_none_or(|t| t.is_finished());
            // an error doesn't wait for the bar
            work.shown = (work.shown + STRIDE).min(if over { 1. } else { real.min(0.99) }).max(work.shown);
            if over && (work.shown >= 1. || real < 1.) {
                let name = work.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let result = work.thread.take().map(|t| t.join()).unwrap_or(Ok(Ok(None)));
                self.work = None;
                match result {
                    Ok(Ok(Some(done))) => {
                        self.last = done.files.first().cloned();
                        self.finished.push(Finished { name, result: Ok(done) });
                    }
                    Ok(Ok(None)) => (),
                    Ok(Err(why)) => self.finished.push(Finished { name, result: Err(why) }),
                    Err(_) => self.finished.push(Finished { name, result: Err("it broke the converter, sorry".into()) }),
                }
            }
        }
        if self.work.is_none() && let Some(path) = self.queue.pop_front() {
            let (progress, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
            let (from, options, p, s) = (path.clone(), self.options, progress.clone(), stop.clone());
            let thread = std::thread::spawn(move || {
                convert(&from, &options, &|done| {
                    p.fetch_max(done.to_bits(), Ordering::Relaxed);
                    !s.load(Ordering::Relaxed)
                })
            });
            self.work = Some(Work { path, progress, stop, thread: Some(thread), shown: 0. });
        }
        if !self.beat.is_multiple_of(2) {
            return false;
        }
        let name;
        let scene = match &self.work {
            Some(w) => {
                name = w.path.file_name().unwrap_or_default().to_string_lossy();
                let at = self.finished.len() + 1;
                Scene::Working { name: &name, shown: w.shown, at, of: at + self.queue.len() }
            }
            None if self.finished.is_empty() => Scene::Waiting,
            None => Scene::Finished(&self.finished),
        };
        let page = draw(&scene, &self.options, self.beat / 2);
        let new = page != self.page;
        self.page = page;
        new
    }

    /// Draws the page off screen first, so that nothing flickers.
    unsafe fn paint(&self, to: HDC) {
        let (w, h) = (self.cell.0 * COLUMNS as i32, self.cell.1 * ROWS as i32);
        // SAFETY: everything made here is also put away here.
        unsafe {
            let dc = CreateCompatibleDC(to);
            let picture = CreateCompatibleBitmap(to, w, h);
            let (old_picture, old_font) = (SelectObject(dc, picture), SelectObject(dc, self.font));
            PatBlt(dc, 0, 0, w, h, BLACKNESS);
            SetBkMode(dc, TRANSPARENT as i32);
            for (row, line) in self.page.cells.chunks_exact(COLUMNS).enumerate() {
                let mut from = 0;
                while from < COLUMNS {
                    let ink = line[from].1;
                    let to = (from..COLUMNS).find(|&i| line[i].1 != ink).unwrap_or(COLUMNS);
                    let text: Vec<u16> = line[from..to].iter().map(|c| c.0 as u16).collect();
                    SetTextColor(dc, color(ink));
                    TextOutW(dc, from as i32 * self.cell.0, row as i32 * self.cell.1, text.as_ptr(), text.len() as i32);
                    from = to;
                }
            }
            BitBlt(to, 0, 0, w, h, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old_picture);
            SelectObject(dc, old_font);
            DeleteObject(picture);
            DeleteDC(dc);
        }
    }
}

fn color(ink: Ink) -> COLORREF {
    let (r, g, b) = match ink {
        Ink::Dim => (125, 125, 125),
        Ink::Plain => (200, 200, 200),
        Ink::Bright => (255, 255, 255),
        Ink::Green => (120, 235, 140),
        Ink::Pink => (255, 150, 190),
        Ink::Red => (255, 110, 110),
    };
    r | g << 8 | b << 16
}
