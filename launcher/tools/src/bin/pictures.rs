// SPDX-License-Identifier: MPL-2.0
//! Takes pictures of the launcher without disturbing anybody: it runs on a desktop of its own, which is never shown, with
//! invented data.

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    #[cfg(windows)]
    return taking::run();
    #[cfg(not(windows))]
    Err("This program uses the desktops of Windows, so it only runs there.".into())
}

#[cfg(windows)]
mod taking {
    use std::error::Error;
    use std::fs::File;
    use std::io::{BufRead as _, BufReader};
    use std::os::windows::io::{FromRawHandle as _, RawHandle};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::Duration;

    use clap::Parser;
    use windows::Win32::Foundation::{
        CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, HWND, LPARAM, RECT, SetHandleInformation,
    };
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, SelectObject,
    };
    use windows::Win32::Security::SECURITY_ATTRIBUTES;
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow};
    use windows::Win32::System::Pipes::CreatePipe;
    use windows::Win32::System::StationsAndDesktops::{
        CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, EnumDesktopWindows, HDESK, SetThreadDesktop,
    };
    use windows::Win32::System::Threading::{
        BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, CreateProcessW, PROCESS_INFORMATION,
        STARTF_USESTDHANDLES, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
    };
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowThreadProcessId, IsWindowVisible, PW_RENDERFULLCONTENT,
    };
    use windows::core::{BOOL, PCWSTR, PWSTR};

    /// Takes pictures of the launcher on a desktop nobody sees.
    #[derive(Parser)]
    struct Cli {
        /// The launcher to look at.
        #[arg(long)]
        program: PathBuf,
        /// The folder for the pictures. The invented world is kept in it as well.
        #[arg(long)]
        out: PathBuf,
        /// The sizes of the window.
        #[arg(long, value_delimiter = ',', default_value = "1280x720,1024x576")]
        sizes: Vec<String>,
        /// The themes.
        #[arg(long, value_delimiter = ',', default_value = "dark,light")]
        themes: Vec<String>,
        /// The languages.
        #[arg(long, value_delimiter = ',', default_value = "pl")]
        langs: Vec<String>,
        /// How much larger everything is shown, as 1.5.
        #[arg(long, value_delimiter = ',', default_value = "1")]
        scales: Vec<String>,
        /// Only pictures with this in their names.
        #[arg(long)]
        only: Vec<String>,
        /// One picture with these arguments of the launcher, under this name, in place of the usual ones.
        #[arg(long)]
        name: Option<String>,
        /// The arguments for it.
        #[arg(last = true)]
        arguments: Vec<String>,
    }

    /// Name, stand of the invented world, place, and what is pressed, after an archive of the world is dropped if it begins so.
    #[rustfmt::skip]
    const SHOTS: &[(&str, &str, &str, &str)] = &[
        ("home", "ready", "home", ""),
        ("home-new", "new", "home", ""),
        ("home-none", "no-game", "home", ""),
        ("home-loading", "loading", "home", ""),
        ("home-crash", "crash", "home", ""),
        ("drive", "ready", "drive", ""),
        ("drive-chosen", "ready", "drive", "ctrl-2 tab*4 down*3 enter wait wait"),
        ("drive-loading", "loading", "drive", ""),
        ("drive-error", "error", "drive", ""),
        ("together", "ready", "together", ""),
        ("train", "ready", "train", ""),
        ("addons", "ready", "addons", ""),
        ("addons-none", "new", "addons", ""),
        ("addons-error", "error", "addons", ""),
        ("learn", "ready", "learn", ""),
        ("log", "ready", "log", ""),
        ("log-empty", "new", "log", ""),
        ("settings", "ready", "settings", ""),
        ("help", "crash", "help", ""),
        ("help-good", "new", "help", ""),
        ("first", "first", "home", ""),
        ("broken", "broken", "home", ""),
        ("train-built", "ready", "train", "ctrl-4 tab*10 down*2 enter wait down*14 enter wait enter wait enter wait"),
        ("addon-plan", "ready", "addons", "drop:zimowy_szlak_1.3.zip wait"),
        ("addon-scripts", "new", "addons", "drop:semafory_we_mgle.zip wait"),
        ("addon-chosen", "ready", "addons", "ctrl-5 tab*2 enter wait"),
        ("host", "ready", "together", "ctrl-3 tab*2 enter wait"),
        ("settings-graphics", "ready", "settings", "ctrl-8 tab*3 enter wait"),
        ("settings-keys", "ready", "settings", "ctrl-8 tab*7 enter wait"),
        ("settings-general", "ready", "settings", "ctrl-8 tab*2 enter wait"),
        ("settings-sound", "ready", "settings", "ctrl-8 tab*4 enter wait"),
        ("settings-realism", "ready", "settings", "ctrl-8 tab*6 enter wait"),
        ("settings-devices", "ready", "settings", "ctrl-8 tab*8 enter wait"),
        ("devices-button", "ready", "settings", "ctrl-8 tab*8 enter wait tab*9 down*3 wait"),
        ("devices-others", "ready", "settings", "ctrl-8 tab*8 enter wait tab*3 enter wait"),
        ("settings-window", "ready", "settings", "ctrl-8 tab*9 enter wait"),
        ("program-below", "ready", "settings", "ctrl-8 tab*9 enter wait tab*14 wait"),
        ("program-remove", "ready", "settings", "ctrl-8 tab*9 enter wait tab*9 enter wait"),
        ("saves-all", "ready", "home", "ctrl-1 tab*12 enter wait"),
        ("log-drive", "ready", "log", "ctrl-7 tab*6 down*3 enter wait"),
        ("log-known", "ready", "log", "ctrl-7 tab*4 enter wait"),
        ("log-recordings", "ready", "log", "ctrl-7 tab*5 enter wait"),
        ("log-recording", "ready", "log", "ctrl-7 tab*5 enter wait tab down enter wait*2"),
        ("report", "ready", "help", "ctrl-9 tab*11 enter wait"),
        ("ended", "crash", "home", "ctrl-1 tab enter wait*5"),
        ("first-game", "first", "home", "tab*3 enter wait"),
        ("first-you", "first", "home", "tab*3 enter wait enter wait"),
        ("first-graphics", "first", "home", "tab*3 enter wait enter wait tab enter tab*4 enter wait"),
        ("first-departure", "first", "home", "tab*3 enter wait enter wait tab enter tab*4 enter wait enter wait"),
        ("running", "ready", "home", "ctrl-1 tab enter wait*3"),
    ];

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    const DESKTOP: &str = "ruszyna-pictures";

    struct Desktop(HDESK);

    impl Desktop {
        fn open() -> Result<Self, Box<dyn Error>> {
            const GENERIC_ALL: u32 = 0x1000_0000;
            let name = wide(DESKTOP);
            // SAFETY: the name ends with a zero and outlives the calls; this thread has no windows, so it may change its
            // desktop.
            unsafe {
                let desktop = CreateDesktopW(
                    PCWSTR(name.as_ptr()),
                    None,
                    None,
                    DESKTOP_CONTROL_FLAGS(0),
                    GENERIC_ALL,
                    None,
                )?;
                SetThreadDesktop(desktop)?;
                Ok(Self(desktop))
            }
        }
    }

    impl Drop for Desktop {
        fn drop(&mut self) {
            // SAFETY: the handle is ours. That it is still in use by this thread is no harm: the desktop goes with it.
            let _in_use = unsafe { CloseDesktop(self.0) };
        }
    }

    /// The launcher, as long as it is looked at.
    struct Launcher {
        process: PROCESS_INFORMATION,
        lines: mpsc::Receiver<String>,
    }

    impl Launcher {
        fn start(program: &Path, arguments: &[String]) -> Result<Self, Box<dyn Error>> {
            let quoted = |text: &str| format!("\"{}\"", text.replace('"', "\\\""));
            let mut line = quoted(&program.display().to_string());
            for argument in arguments {
                line.push(' ');
                line.push_str(&quoted(argument));
            }
            let mut line = wide(&line);
            let mut desktop = wide(DESKTOP);
            let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
            let inherited = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                bInheritHandle: true.into(),
                ..SECURITY_ATTRIBUTES::default()
            };
            let mut process = PROCESS_INFORMATION::default();
            // SAFETY: all structures are ours, have their sizes in them, and outlive the calls; the texts end with zeros. The
            // reading end isn't inherited and becomes a file, which closes it; the other end is closed here once the launcher
            // has its own.
            let read = unsafe {
                CreatePipe(&mut read, &mut write, Some(&inherited), 0)?;
                SetHandleInformation(read, HANDLE_FLAG_INHERIT.0, Default::default())?;
                let start = STARTUPINFOW {
                    cb: size_of::<STARTUPINFOW>() as u32,
                    lpDesktop: PWSTR(desktop.as_mut_ptr()),
                    dwFlags: STARTF_USESTDHANDLES,
                    hStdOutput: write,
                    hStdError: write,
                    ..STARTUPINFOW::default()
                };
                let made = CreateProcessW(
                    None,
                    Some(PWSTR(line.as_mut_ptr())),
                    None,
                    None,
                    true,
                    CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS,
                    None,
                    None,
                    &start,
                    &mut process,
                );
                let file = File::from_raw_handle(read.0 as RawHandle);
                CloseHandle(write)?;
                made?;
                file
            };
            let (sender, lines) = mpsc::channel();
            std::thread::spawn(move || {
                for line in BufReader::new(read).lines().map_while(Result::ok) {
                    if sender.send(line).is_err() {
                        return;
                    }
                }
            });
            Ok(Self { process, lines })
        }

        /// Waits until the launcher says that it is ready, and shows what else it says.
        fn wait(&self) -> Result<(), Box<dyn Error>> {
            loop {
                match self.lines.recv_timeout(Duration::from_secs(90)) {
                    Ok(line) if line.trim() == "ready" => return Ok(()),
                    Ok(line) => println!("    {line}"),
                    Err(_) => return Err("the launcher didn't get ready".into()),
                }
            }
        }

        fn window(&self, desktop: &Desktop) -> Result<HWND, Box<dyn Error>> {
            struct Search {
                process: u32,
                found: Option<HWND>,
                size: i32,
            }
            unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
                let mut process = 0;
                // SAFETY: the number is the address of the search below, which waits for the end of the enumeration.
                let search = unsafe { &mut *(search.0 as *mut Search) };
                let mut area = RECT::default();
                // SAFETY: the window comes from the system, and the places for its process and its size are ours.
                let shown = unsafe {
                    GetWindowThreadProcessId(window, Some(&mut process));
                    IsWindowVisible(window).as_bool() && GetClientRect(window, &mut area).is_ok()
                };
                // the launcher has small helpers beside its window
                let size = area.right * area.bottom;
                if process == search.process && shown && size > search.size {
                    (search.found, search.size) = (Some(window), size);
                }
                true.into()
            }
            let mut search = Search {
                process: self.process.dwProcessId,
                found: None,
                size: 0,
            };
            // SAFETY: the function is called before this one returns, so the search is still there.
            let _failed =
                unsafe { EnumDesktopWindows(Some(desktop.0), Some(look), LPARAM(&raw mut search as isize)) };
            search.found.ok_or_else(|| "the launcher has no window".into())
        }
    }

    impl Drop for Launcher {
        fn drop(&mut self) {
            // SAFETY: the process was started here, and its handles are ours.
            unsafe {
                let _gone = TerminateProcess(self.process.hProcess, 0);
                WaitForSingleObject(self.process.hProcess, 5000);
                let _closed = CloseHandle(self.process.hProcess);
                let _closed = CloseHandle(self.process.hThread);
            }
        }
    }

    fn take(window: HWND, to: &Path) -> Result<(u32, u32), Box<dyn Error>> {
        let mut area = RECT::default();
        // SAFETY: the bitmap has as many points as its header says and lives until it is copied; everything made here is
        // deleted here, and the window belongs to a process which still runs.
        let (width, height, mut points) = unsafe {
            GetClientRect(window, &mut area)?;
            let (width, height) = (area.right - area.left, area.bottom - area.top);
            if width <= 0 || height <= 0 {
                return Err("the window has no size".into());
            }
            let about = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..BITMAPINFOHEADER::default()
                },
                ..BITMAPINFO::default()
            };
            let canvas = CreateCompatibleDC(None);
            let mut place = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(canvas), &about, DIB_RGB_COLORS, &mut place, None, 0)?;
            let before = SelectObject(canvas, bitmap.into());
            let printed = PrintWindow(
                window,
                canvas,
                PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT | PW_CLIENTONLY.0),
            );
            let points =
                std::slice::from_raw_parts(place.cast::<u8>(), (width * height * 4) as usize).to_vec();
            SelectObject(canvas, before);
            let _gone = DeleteObject(bitmap.into());
            let _gone = DeleteDC(canvas);
            printed.ok()?;
            (width as u32, height as u32, points)
        };
        for point in points.as_chunks_mut::<4>().0 {
            point.swap(0, 2);
            point[3] = 255;
        }
        image::save_buffer(to, &points, width, height, image::ExtendedColorType::Rgba8)?;
        Ok((width, height))
    }

    pub fn run() -> Result<(), Box<dyn Error>> {
        let cli = Cli::parse();
        std::fs::create_dir_all(&cli.out)?;
        // SAFETY: nothing of this process has a window yet.
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };
        let desktop = Desktop::open()?;
        let mut failed = 0;
        let mut shoot = |name: &str, mut arguments: Vec<String>| {
            arguments.extend(["--times", "--leave-after", "120"].map(str::to_owned));
            let to = cli.out.join(format!("{name}.png"));
            let taken = Launcher::start(&cli.program, &arguments).and_then(|launcher| {
                launcher.wait()?;
                take(launcher.window(&desktop)?, &to)
            });
            match taken {
                Ok((width, height)) => println!("{name}: {width}x{height}"),
                Err(error) => {
                    failed += 1;
                    println!("{name}: {error}");
                }
            }
        };
        if let Some(name) = &cli.name {
            shoot(name, cli.arguments.clone());
        } else {
            let world = cli.out.join("world").display().to_string();
            for (name, stand, place, press) in SHOTS {
                if !cli.only.is_empty() && !cli.only.iter().any(|only| name.contains(only.as_str())) {
                    continue;
                }
                for lang in &cli.langs {
                    for theme in &cli.themes {
                        for (size, scale) in cli
                            .sizes
                            .iter()
                            .flat_map(|size| cli.scales.iter().map(move |scale| (size, scale)))
                        {
                            let mut arguments: Vec<String> = [
                                "--invented",
                                stand,
                                "--home",
                                &world,
                                "--screen",
                                place,
                                "--lang",
                                lang,
                                "--theme",
                                theme,
                                "--size",
                                size,
                                "--scale",
                                scale,
                            ]
                            .map(str::to_owned)
                            .to_vec();
                            let (drop, press) = match press.strip_prefix("drop:") {
                                Some(rest) => {
                                    let (file, press) = rest.split_once(' ').unwrap_or((rest, ""));
                                    (Some(cli.out.join("world/archives").join(file)), press)
                                }
                                None => (None, *press),
                            };
                            if let Some(file) = drop {
                                arguments.extend(["--drop".to_owned(), file.display().to_string()]);
                            }
                            if !press.is_empty() {
                                arguments.extend(["--press".to_owned(), press.to_owned()]);
                            }
                            arguments.extend(cli.arguments.iter().cloned());
                            let larger = if scale == "1" {
                                String::new()
                            } else {
                                format!("-x{scale}")
                            };
                            shoot(&format!("{name}-{lang}-{theme}-{size}{larger}"), arguments);
                        }
                    }
                }
            }
        }
        if failed > 0 {
            Err(format!("{failed} pictures are missing").into())
        } else {
            Ok(())
        }
    }
}
