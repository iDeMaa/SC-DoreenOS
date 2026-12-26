//! The DoreenOS page: drawn by the browser engine that is part of Windows (WebView2), without a
//! window on the screen. The browser lives in its own thread; everything goes through messages.
//!
//! It is the page every device gets, from DoreenOS on this PC, with the panel's own token. The
//! browser goes nowhere else.

use crate::server::Found;

#[cfg(not(windows))]
pub use elsewhere::{Item, Page};
#[cfg(windows)]
pub use on_windows::{Item, Page};

/// A touch in the page's own pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PageTouch {
    Down(f32, f32),
    Move(f32, f32),
    Up,
    Cancel,
}

/// How a touch gets into the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Handed to the browser as if from a touch screen.
    Browser,
    /// Made inside the page by `page.js`.
    Script,
}

/// What to do.
#[derive(Debug)]
pub enum Ask {
    /// Open DoreenOS's page with the panel's token.
    Open(Found, String),
    /// A page nobody sees isn't drawn.
    Visible(bool),
    Touch(PageTouch, Way),
    /// Which processes the browser has.
    Processes,
}

/// What happened.
pub enum News {
    /// The page's live picture.
    Picture(Item),
    /// The page is open, or it failed.
    Opened(Result<(), String>),
    /// What the page noticed of a touch.
    Noticed(String),
    Processes(Vec<u32>),
    Say(String),
    /// The browser doesn't work.
    Broken(String),
}

#[cfg(windows)]
mod on_windows {
    use super::{Ask, Found, News, PageTouch, Way};
    use crate::panel::{PAGE, PAGE_PIXELS, SCALE};
    use crate::server::certificate_from;
    use anyhow::Context;
    use std::cell::{Cell, RefCell};
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::mpsc::{self, Receiver, Sender};
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{
        AddScriptToExecuteOnDocumentCreatedCompletedHandler, CoTaskMemPWSTR,
        CoreWebView2EnvironmentOptions, CreateCoreWebView2CompositionControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler, ExecuteScriptCompletedHandler,
        FocusChangedEventHandler, GetCookiesCompletedHandler, NavigationCompletedEventHandler,
        ProcessFailedEventHandler, ServerCertificateErrorDetectedEventHandler,
        WebMessageReceivedEventHandler, take_pwstr,
    };
    use windows::System::DispatcherQueueController;
    use windows::UI::Composition::{Compositor, ContainerVisual, Visual};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::System::Performance::QueryPerformanceCounter;
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::System::WinRT::{
        CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
        DispatcherQueueOptions, RO_INIT_SINGLETHREADED, RoInitialize,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW,
        PostThreadMessageW, TranslateMessage, WM_APP, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::{BOOL, Interface, PCWSTR, w};
    use windows_numerics::Vector2;

    pub type Item = windows::Graphics::Capture::GraphicsCaptureItem;

    /// Without a window on the screen the browser must not think that nobody is looking.
    const ARGUMENTS: &str = "--disable-features=CalculateNativeWinOcclusion \
        --disable-backgrounding-occluded-windows --disable-renderer-backgrounding";
    const SCRIPT: &str = include_str!("page.js");

    /// The browser, as the rest of the program sees it.
    pub struct Page {
        asks: Sender<Ask>,
        news: Receiver<News>,
        /// Windows' number for the browser's thread.
        thread: u32,
    }

    impl Page {
        /// Starts the browser. It keeps its files in `folder`.
        pub fn start(folder: &Path) -> anyhow::Result<Page> {
            let folder = std::path::absolute(folder)?;
            let (asks, inbox) = mpsc::channel();
            let (tell, news) = mpsc::channel();
            let (ready, thread) = mpsc::channel();
            std::thread::spawn(move || {
                // SAFETY: plain Windows calls. Looking for a message makes the thread's queue, so
                // that wake-ups arrive from here on.
                let number = unsafe {
                    let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
                    GetCurrentThreadId()
                };
                let _ = ready.send(number);
                if let Err(error) = run(&folder, &inbox, &tell) {
                    let _ = tell.send(News::Broken(format!("{error:#}")));
                }
            });
            Ok(Page {
                asks,
                news,
                thread: thread.recv()?,
            })
        }

        pub fn ask(&self, ask: Ask) {
            // Fails only when the browser is gone, which it has told us then.
            if self.asks.send(ask).is_ok() {
                // SAFETY: wakes our own thread; there is nothing in the message.
                let _ = unsafe { PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)) };
            }
        }

        pub fn news(&self) -> impl Iterator<Item = News> {
            self.news.try_iter()
        }
    }

    /// The browser's thread, from start to end.
    fn run(folder: &Path, inbox: &Receiver<Ask>, tell: &Sender<News>) -> anyhow::Result<()> {
        // SAFETY: this thread is ours, and does nothing else with Windows.
        let _queue: DispatcherQueueController = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?
        };
        let mut browser = Browser::new(folder, tell).context("could not start the browser")?;
        browser.set_size()?;
        let mut message = MSG::default();
        loop {
            // The panel closes its end when it is gone.
            loop {
                match inbox.try_recv() {
                    Ok(ask) => {
                        if let Err(error) = browser.take(ask) {
                            let _ = tell.send(News::Say(format!("browser: {error:#}")));
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                }
            }
            // SAFETY: the usual loop: `message` is filled in before it is handed on.
            unsafe {
                if GetMessageW(&mut message, None, 0, 0).0 <= 0 {
                    return Ok(());
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    struct Browser {
        tell: Sender<News>,
        environment: ICoreWebView2Environment,
        controller: ICoreWebView2Controller,
        pointer: ICoreWebView2CompositionController,
        view: ICoreWebView2,
        /// Holds the page's picture; it is on no screen.
        root: ContainerVisual,
        page: ContainerVisual,
        /// The one certificate that counts as DoreenOS.
        certificate: Rc<RefCell<Vec<u8>>>,
        /// Where the finger is, in real pixels, and how many touches there were.
        finger: POINT,
        touches: u32,
        _compositor: Compositor,
    }

    impl Browser {
        fn new(folder: &Path, tell: &Sender<News>) -> anyhow::Result<Browser> {
            let compositor = Compositor::new()?;
            let root = compositor.CreateContainerVisual()?;
            let page = compositor.CreateContainerVisual()?;
            root.Children()?.InsertAtTop(&page)?;

            let environment = environment(folder)?;
            // SAFETY: a window of Windows' own plain kind. It is never shown and can't become
            // the active one; the browser only wants something to belong to.
            let window = unsafe {
                CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    w!("STATIC"),
                    w!("DoreenOS VR"),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    None,
                    None,
                )?
            };
            let pointer = controller(&environment, window)?;
            let controller: ICoreWebView2Controller = pointer.cast()?;
            // SAFETY: the browser's objects are used on the thread that made them, here and below.
            let view = unsafe {
                pointer.SetRootVisualTarget(&page)?;
                controller.CoreWebView2()?
            };
            let browser = Browser {
                tell: tell.clone(),
                environment,
                controller,
                pointer,
                view,
                root,
                page,
                certificate: Rc::default(),
                finger: POINT::default(),
                touches: 0,
                _compositor: compositor,
            };
            browser.set_up()?;
            browser.listen()?;
            Ok(browser)
        }

        fn set_up(&self) -> anyhow::Result<()> {
            let script = CoTaskMemPWSTR::from(SCRIPT);
            // SAFETY: plain values; the script's text lives through the call.
            unsafe {
                let controller: ICoreWebView2Controller3 = self.controller.cast()?;
                controller.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS)?;
                controller.SetShouldDetectMonitorScaleChanges(false)?;
                let settings: ICoreWebView2Settings6 = self.view.Settings()?.cast()?;
                settings.SetAreDevToolsEnabled(false)?;
                settings.SetAreDefaultContextMenusEnabled(false)?;
                settings.SetIsStatusBarEnabled(false)?;
                settings.SetIsZoomControlEnabled(false)?;
                settings.SetIsPinchZoomEnabled(false)?;
                settings.SetIsSwipeNavigationEnabled(false)?;
                settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
                self.view.AddScriptToExecuteOnDocumentCreated(
                    *script.as_ref().as_pcwstr(),
                    &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                        |result, _| result,
                    )),
                )?;
            }
            Ok(())
        }

        /// Passes on what the browser has to say.
        fn listen(&self) -> anyhow::Result<()> {
            let mut token = 0;
            let tell = self.tell.clone();
            let noticed = WebMessageReceivedEventHandler::create(Box::new(move |_, message| {
                let Some(message) = message else {
                    return Ok(());
                };
                let text = text(|to| unsafe { message.TryGetWebMessageAsString(to) })?;
                let _ = tell.send(News::Noticed(text));
                Ok(())
            }));
            let tell = self.tell.clone();
            let opened = NavigationCompletedEventHandler::create(Box::new(move |_, end| {
                let Some(end) = end else { return Ok(()) };
                let (mut good, mut status) = (BOOL::default(), Default::default());
                // SAFETY: both are written during the calls.
                unsafe {
                    end.IsSuccess(&mut good)?;
                    end.WebErrorStatus(&mut status)?;
                }
                let end = if good.as_bool() {
                    Ok(())
                } else {
                    Err(format!("the page didn't open: browser error {}", status.0))
                };
                let _ = tell.send(News::Opened(end));
                Ok(())
            }));
            let tell = self.tell.clone();
            let failed = ProcessFailedEventHandler::create(Box::new(move |_, what| {
                let mut kind = Default::default();
                if let Some(what) = what {
                    // SAFETY: written during the call.
                    unsafe { what.ProcessFailedKind(&mut kind)? };
                }
                let gone = [
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
                ];
                let news = if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                    News::Broken("the browser ended: start the panel again".to_owned())
                } else if gone.contains(&kind) {
                    News::Opened(Err("the page crashed".to_owned()))
                } else {
                    News::Say(format!("browser: part {} ended and restarts", kind.0))
                };
                let _ = tell.send(news);
                Ok(())
            }));
            let tell = self.tell.clone();
            let focused = FocusChangedEventHandler::create(Box::new(move |_, _| {
                let _ = tell.send(News::Say("browser: it has the keyboard now".to_owned()));
                Ok(())
            }));
            let (pinned, tell) = (self.certificate.clone(), self.tell.clone());
            let refused = Cell::new(false);
            let certificate =
                ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, error| {
                    let Some(error) = error else { return Ok(()) };
                    // Windows doesn't know DoreenOS's certificate. We do: the watch in server.rs
                    // checked this very one. Any other stays refused.
                    let shown = unsafe { error.ServerCertificate()? };
                    let shown = text(|to| unsafe { shown.ToPemEncoding(to) })?;
                    let shown = certificate_from(&shown);
                    let good = shown.is_some_and(|shown| shown == *pinned.borrow());
                    // SAFETY: a plain value.
                    unsafe {
                        error.SetAction(if good {
                            COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW
                        } else {
                            COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL
                        })?;
                    }
                    if !good && !refused.replace(true) {
                        let what = "browser: refused a certificate that isn't DoreenOS's";
                        let _ = tell.send(News::Say(what.to_owned()));
                    }
                    Ok(())
                }));
            // SAFETY: the browser keeps the handlers; `token` would only be needed to take them
            // away again.
            unsafe {
                self.view.add_WebMessageReceived(&noticed, &mut token)?;
                self.view.add_NavigationCompleted(&opened, &mut token)?;
                self.view.add_ProcessFailed(&failed, &mut token)?;
                self.controller.add_GotFocus(&focused, &mut token)?;
                self.view
                    .cast::<ICoreWebView2_14>()
                    .context("Windows' WebView2 is too old: update it")?
                    .add_ServerCertificateErrorDetected(&certificate, &mut token)?;
            }
            Ok(())
        }

        fn take(&mut self, ask: Ask) -> anyhow::Result<()> {
            match ask {
                Ask::Open(found, token) => self.open(&found, &token),
                // SAFETY: a plain value.
                Ask::Visible(visible) => unsafe {
                    self.controller.SetIsVisible(visible)?;
                    Ok(())
                },
                Ask::Touch(touch, way) => self.touch(touch, way),
                Ask::Processes => {
                    let _ = self.tell.send(News::Processes(self.processes()?));
                    Ok(())
                }
            }
        }

        /// Opens the page as the paired device the panel is.
        fn open(&self, found: &Found, token: &str) -> anyhow::Result<()> {
            found
                .certificate
                .clone_into(&mut self.certificate.borrow_mut());
            let address = format!("https://{}/", found.addr);
            let host = CoTaskMemPWSTR::from(found.addr.ip().to_string().as_str());
            let (value, url) = (
                CoTaskMemPWSTR::from(token),
                CoTaskMemPWSTR::from(address.as_str()),
            );
            let (view, tell) = (self.view.clone(), self.tell.clone());
            // SAFETY: every text lives through its call.
            unsafe {
                let cookies = self.view.cast::<ICoreWebView2_2>()?.CookieManager()?;
                // Without an end date: the browser forgets it when it closes, and never writes it
                // to its files.
                let cookie = cookies.CreateCookie(
                    w!("dos_device"),
                    *value.as_ref().as_pcwstr(),
                    *host.as_ref().as_pcwstr(),
                    w!("/"),
                )?;
                cookie.SetIsHttpOnly(true)?;
                cookie.SetIsSecure(true)?;
                cookie.SetSameSite(COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT)?;
                cookies.AddOrUpdateCookie(&cookie)?;
                // Asking for it makes sure it is there before the page opens.
                cookies.GetCookies(
                    *url.as_ref().as_pcwstr(),
                    &GetCookiesCompletedHandler::create(Box::new(move |_, all| {
                        let mut count = 0;
                        if let Some(all) = all {
                            all.Count(&mut count)?;
                        }
                        if count == 0 {
                            let what = "browser: it didn't take the panel's token";
                            let _ = tell.send(News::Say(what.to_owned()));
                        }
                        let url = CoTaskMemPWSTR::from(address.as_str());
                        view.Navigate(*url.as_ref().as_pcwstr())
                    })),
                )?;
            }
            Ok(())
        }

        /// Gives the page its size, and tells where its picture is.
        fn set_size(&self) -> anyhow::Result<()> {
            let (width, height) = PAGE_PIXELS;
            let size = Vector2 {
                X: width as f32,
                Y: height as f32,
            };
            self.root.SetSize(size)?;
            self.page.SetSize(size)?;
            // SAFETY: plain values.
            unsafe {
                self.controller
                    .cast::<ICoreWebView2Controller3>()?
                    .SetRasterizationScale(f64::from(SCALE))?;
                self.controller.SetBounds(RECT {
                    left: 0,
                    top: 0,
                    right: width as i32,
                    bottom: height as i32,
                })?;
            }
            let item = Item::CreateFromVisual(&self.root.cast::<Visual>()?)
                .context("this Windows can't hand over the page's picture")?;
            let _ = self.tell.send(News::Picture(item));
            Ok(())
        }

        fn touch(&mut self, touch: PageTouch, way: Way) -> anyhow::Result<()> {
            let before = self.finger;
            if let PageTouch::Down(x, y) | PageTouch::Move(x, y) = touch {
                let (scale, (width, height)) = (SCALE, PAGE);
                self.finger = POINT {
                    x: (x.clamp(0.0, width - 1.0) * scale) as i32,
                    y: (y.clamp(0.0, height - 1.0) * scale) as i32,
                };
            }
            if way == Way::Script {
                let POINT { x, y } = self.finger;
                let scale = SCALE;
                let (x, y) = (x as f32 / scale, y as f32 / scale);
                return self.script(&match touch {
                    PageTouch::Down(..) => format!("doreenosVr.down({x},{y})"),
                    PageTouch::Move(..) => format!("doreenosVr.move({x},{y})"),
                    PageTouch::Up => format!("doreenosVr.up({x},{y})"),
                    PageTouch::Cancel => "doreenosVr.cancel()".to_owned(),
                });
            }
            match touch {
                PageTouch::Down(..) => {
                    self.touches += 1;
                    let new = POINTER_NEW | POINTER_IN_RANGE;
                    self.send(COREWEBVIEW2_POINTER_EVENT_KIND_ENTER, new)?;
                    let down = POINTER_DOWN | POINTER_IN_RANGE | POINTER_IN_CONTACT;
                    self.send(COREWEBVIEW2_POINTER_EVENT_KIND_DOWN, down)
                }
                PageTouch::Move(..) if self.finger == before => Ok(()),
                PageTouch::Move(..) => {
                    let update = POINTER_UPDATE | POINTER_IN_RANGE | POINTER_IN_CONTACT;
                    self.send(COREWEBVIEW2_POINTER_EVENT_KIND_UPDATE, update)
                }
                PageTouch::Up => {
                    self.send(COREWEBVIEW2_POINTER_EVENT_KIND_UP, POINTER_UP)?;
                    self.send(COREWEBVIEW2_POINTER_EVENT_KIND_LEAVE, 0)
                }
                PageTouch::Cancel => {
                    // The page lets go first, and the finger then slips a little too far for a
                    // tap before it ends.
                    let (pointer, mut far) = (self.pointer.clone(), self.finger);
                    let middle = PAGE_PIXELS.1 as i32 / 2;
                    let slip = (30.0 * SCALE) as i32;
                    far.y += if far.y > middle { -slip } else { slip };
                    let update = POINTER_UPDATE | POINTER_IN_RANGE | POINTER_IN_CONTACT;
                    let steps = [
                        (COREWEBVIEW2_POINTER_EVENT_KIND_UPDATE, update),
                        (
                            COREWEBVIEW2_POINTER_EVENT_KIND_UP,
                            POINTER_UP | POINTER_CANCELED,
                        ),
                        (COREWEBVIEW2_POINTER_EVENT_KIND_LEAVE, 0),
                    ]
                    .into_iter()
                    .map(|(kind, flags)| Ok((kind, self.pointer_info(far, flags)?)))
                    .collect::<windows::core::Result<Vec<_>>>()?;
                    self.script_then("doreenosVr.letGo()", move || {
                        for (kind, info) in &steps {
                            // SAFETY: on the browser's thread, as every handler.
                            unsafe { pointer.SendPointerInput(*kind, info)? };
                        }
                        Ok(())
                    })
                }
            }
        }

        fn send(&self, kind: COREWEBVIEW2_POINTER_EVENT_KIND, flags: u32) -> anyhow::Result<()> {
            let info = self.pointer_info(self.finger, flags)?;
            // SAFETY: `info` is complete.
            unsafe { self.pointer.SendPointerInput(kind, &info)? };
            Ok(())
        }

        /// A finger on a touch screen as large as the page, in Windows' form.
        fn pointer_info(
            &self,
            at: POINT,
            flags: u32,
        ) -> windows::core::Result<ICoreWebView2PointerInfo> {
            /// Hundredths of a millimetre in a pixel, at 96 to the inch.
            const FINE: f32 = 2540.0 / 96.0;
            let fine = |pixels: i32| (pixels as f32 * FINE) as i32;
            let (width, height) = PAGE_PIXELS;
            let screen = RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            };
            let contact = RECT {
                left: at.x - 10,
                top: at.y - 10,
                right: at.x + 10,
                bottom: at.y + 10,
            };
            let fine_at = POINT {
                x: fine(at.x),
                y: fine(at.y),
            };
            let mut clock = 0;
            // SAFETY: plain values into a fresh description; the clock is written by its call.
            unsafe {
                let _ = QueryPerformanceCounter(&mut clock);
                let environment: ICoreWebView2Environment3 = self.environment.cast()?;
                let info = environment.CreateCoreWebView2PointerInfo()?;
                info.SetPointerKind(POINTER_IS_TOUCH)?;
                info.SetPointerId(100 + self.touches)?;
                info.SetFrameId(self.touches)?;
                info.SetPointerFlags(flags | POINTER_PRIMARY)?;
                info.SetPointerDeviceRect(RECT {
                    left: 0,
                    top: 0,
                    right: fine(screen.right),
                    bottom: fine(screen.bottom),
                })?;
                info.SetDisplayRect(screen)?;
                info.SetPixelLocation(at)?;
                info.SetPixelLocationRaw(at)?;
                info.SetHimetricLocation(fine_at)?;
                info.SetHimetricLocationRaw(fine_at)?;
                info.SetTime(GetTickCount())?;
                info.SetPerformanceCount(clock as u64)?;
                info.SetHistoryCount(1)?;
                info.SetTouchMask(TOUCH_HAS_CONTACT)?;
                info.SetTouchContact(contact)?;
                info.SetTouchContactRaw(contact)?;
                Ok(info)
            }
        }

        fn script(&self, script: &str) -> anyhow::Result<()> {
            self.script_then(script, || Ok(()))
        }

        /// Runs a script in the page, and then `next`.
        fn script_then(
            &self,
            script: &str,
            next: impl FnOnce() -> windows::core::Result<()> + 'static,
        ) -> anyhow::Result<()> {
            let script = CoTaskMemPWSTR::from(script);
            let done = ExecuteScriptCompletedHandler::create(Box::new(move |_, _| next()));
            // SAFETY: the script's text lives through the call.
            unsafe {
                self.view
                    .ExecuteScript(*script.as_ref().as_pcwstr(), &done)?;
            }
            Ok(())
        }

        fn processes(&self) -> anyhow::Result<Vec<u32>> {
            // SAFETY: every value is written during its call.
            unsafe {
                let environment: ICoreWebView2Environment8 = self.environment.cast()?;
                let all = environment.GetProcessInfos()?;
                let mut count = 0;
                all.Count(&mut count)?;
                (0..count)
                    .map(|i| {
                        let mut number = 0;
                        all.GetValueAtIndex(i)?.ProcessId(&mut number)?;
                        Ok(number as u32)
                    })
                    .collect()
            }
        }
    }

    impl Drop for Browser {
        fn drop(&mut self) {
            // SAFETY: nothing uses the browser after this.
            let _ = unsafe { self.controller.Close() };
        }
    }

    /// Windows' own numbers for a finger (winuser.h).
    const POINTER_IS_TOUCH: u32 = 2;
    const POINTER_NEW: u32 = 0x1;
    const POINTER_IN_RANGE: u32 = 0x2;
    const POINTER_IN_CONTACT: u32 = 0x4;
    const POINTER_PRIMARY: u32 = 0x2000;
    const POINTER_CANCELED: u32 = 0x8000;
    const POINTER_DOWN: u32 = 0x1_0000;
    const POINTER_UPDATE: u32 = 0x2_0000;
    const POINTER_UP: u32 = 0x4_0000;
    const TOUCH_HAS_CONTACT: u32 = 1;

    /// Reads a text that the browser hands out.
    fn text(
        read: impl FnOnce(*mut windows::core::PWSTR) -> windows::core::Result<()>,
    ) -> windows::core::Result<String> {
        let mut text = windows::core::PWSTR::null();
        read(&mut text)?;
        Ok(take_pwstr(text))
    }

    fn environment(folder: &Path) -> anyhow::Result<ICoreWebView2Environment> {
        let folder = PathBuf::from(folder);
        let made = Rc::new(RefCell::new(None));
        let keep = made.clone();
        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |done| {
                let options = CoreWebView2EnvironmentOptions::default();
                let folder = CoTaskMemPWSTR::from(folder.to_string_lossy().as_ref());
                // SAFETY: the options and texts live through the call.
                unsafe {
                    options.set_additional_browser_arguments(ARGUMENTS.to_owned());
                    let options: ICoreWebView2EnvironmentOptions = options.into();
                    CreateCoreWebView2EnvironmentWithOptions(
                        PCWSTR::null(),
                        *folder.as_ref().as_pcwstr(),
                        &options,
                        &done,
                    )?;
                }
                Ok(())
            }),
            Box::new(move |result, environment| {
                result?;
                *keep.borrow_mut() = environment;
                Ok(())
            }),
        )
        .map_err(|error| anyhow::anyhow!("WebView2: {error}"))?;
        made.take().context("WebView2 gave no browser")
    }

    fn controller(
        environment: &ICoreWebView2Environment,
        window: HWND,
    ) -> anyhow::Result<ICoreWebView2CompositionController> {
        let environment: ICoreWebView2Environment3 = environment
            .cast()
            .context("Windows' WebView2 is too old: update it")?;
        let made = Rc::new(RefCell::new(None));
        let keep = made.clone();
        CreateCoreWebView2CompositionControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |done| {
                // SAFETY: the window is ours and stays until the program ends.
                unsafe { environment.CreateCoreWebView2CompositionController(window, &done)? };
                Ok(())
            }),
            Box::new(move |result, controller| {
                result?;
                *keep.borrow_mut() = controller;
                Ok(())
            }),
        )
        .map_err(|error| anyhow::anyhow!("WebView2: {error}"))?;
        made.take().context("WebView2 gave no page")
    }
}

/// Only so the rest can be checked on other systems: the browser engine is part of Windows.
#[cfg(not(windows))]
mod elsewhere {
    use super::{Ask, News};
    use std::path::Path;

    pub struct Item;
    pub struct Page;

    impl Page {
        pub fn start(_folder: &Path) -> anyhow::Result<Page> {
            anyhow::bail!("the VR panel only works on Windows")
        }

        pub fn ask(&self, _ask: Ask) {}

        pub fn news(&self) -> impl Iterator<Item = News> {
            std::iter::empty()
        }
    }
}
