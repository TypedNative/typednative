//! Per-user setup. The installed tn launcher never enters this module.
use super::*;
use std::{io::IsTerminal, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::HWND, System::Console::GetConsoleProcessList, UI::WindowsAndMessaging::*,
};

pub fn double_click() -> bool {
    // Explorer gives the console application a new console. Shell invocations
    // and redirected help must stay noninteractive.
    let mut pid = 0;
    std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && unsafe { GetConsoleProcessList(&mut pid, 1) } == 1
        && pid == std::process::id()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn message(text: &str, style: u32) -> i32 {
    // Both strings live until the modal call returns.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide("TypedNative SDK").as_ptr(),
            style,
        )
    }
}

const SS_NOPREFIX: u32 = 0x80;
const REMOVE: u16 = 100;
unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: usize, _: isize) -> isize {
    if msg == WM_COMMAND {
        let id = w as u16;
        if matches!(id, 1 | 2 | REMOVE) {
            EndDialog(hwnd, id as isize);
            return 1;
        }
    }
    0
}

// Standard DLGTEMPLATE followed by DWORD-aligned DLGITEMTEMPLATE entries.
// Build it in memory so the SDK build needs no Windows resource compiler.
fn template(title: &str, installed: bool, busy: bool) -> Vec<u32> {
    let style = WS_POPUP
        | WS_CAPTION
        | (if busy { WS_VISIBLE } else { WS_SYSMENU })
        | (DS_CENTER | DS_SETFONT | DS_MODALFRAME) as u32;
    let mut words = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        if busy {
            1
        } else if installed {
            4
        } else {
            3
        },
        0,
        0,
        300,
        if busy { 62 } else { 112 },
        0,
        0,
    ];
    words.extend(wide("TypedNative SDK Setup"));
    words.push(9);
    words.extend(wide("Segoe UI"));
    let mut control = |id: u16, class: u16, flags: u32, rect: [u16; 4], label: &str| {
        let style = WS_CHILD | WS_VISIBLE | flags;
        if words.len() % 2 != 0 {
            words.push(0);
        }
        words.extend([style as u16, (style >> 16) as u16, 0, 0]);
        words.extend(rect);
        words.extend([id, 0xffff, class]);
        words.extend(wide(label));
        words.push(0);
    };
    control(
        101,
        0x82,
        SS_NOPREFIX,
        [12, 10, 276, if busy { 42 } else { 64 }],
        title,
    );
    if !busy {
        control(
            IDOK as u16,
            0x80,
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            [12, 82, 88, 20],
            if installed { "&Update" } else { "&Install" },
        );
        if installed {
            control(REMOVE, 0x80, WS_TABSTOP, [106, 82, 88, 20], "&Uninstall");
        }
        control(
            IDCANCEL as u16,
            0x80,
            WS_TABSTOP,
            [200, 82, 88, 20],
            "Cancel",
        );
    }
    words.push(0);
    words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|w| w[0] as u32 | ((w[1] as u32) << 16))
        .collect()
}

fn choose(prefix: &Path, installed: bool, path: bool) -> Result<isize> {
    let title = format!(
        "TypedNative {} for Windows x64\n{}\n\n{}",
        env!("CARGO_PKG_VERSION"),
        if installed {
            "Keep the current PATH settings."
        } else if path {
            "Add tn to your user PATH."
        } else {
            "Leave PATH unchanged."
        },
        prefix.display()
    );
    let template = template(&title, installed, false);
    // The template remains alive and DWORD-aligned for the whole dialog.
    let answer = unsafe {
        DialogBoxIndirectParamW(
            null_mut(),
            template.as_ptr().cast(),
            null_mut(),
            Some(dialog),
            0,
        )
    };
    ensure!(
        answer != -1,
        "Cannot open setup: {}",
        std::io::Error::last_os_error()
    );
    Ok(answer)
}

// The window belongs to this thread. Only stage labels cross from the
// worker. Do not allow a close during an activation or rollback.
unsafe extern "system" fn busy_dialog(_: HWND, msg: u32, _: usize, _: isize) -> isize {
    isize::from(matches!(msg, WM_CLOSE | WM_COMMAND))
}

fn perform<T: Send>(
    title: &str,
    work: impl FnOnce(&dyn Fn(&'static str)) -> Result<T> + Send,
) -> Result<T> {
    let template = template(title, false, true);
    // The aligned template remains live through creation and the window is
    // destroyed on this same thread after the worker releases the lock.
    let hwnd = unsafe {
        CreateDialogIndirectParamW(
            null_mut(),
            template.as_ptr().cast(),
            null_mut(),
            Some(busy_dialog),
            0,
        )
    };
    ensure!(
        !hwnd.is_null(),
        "Cannot open progress window: {}",
        std::io::Error::last_os_error()
    );
    let result = std::thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = scope.spawn(move || {
            work(&|stage| {
                let _ = tx.send(stage);
            })
        });
        loop {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            match rx.recv_timeout(std::time::Duration::from_millis(40)) {
                Ok(stage) => unsafe {
                    SetDlgItemTextW(hwnd, 101, wide(stage).as_ptr());
                },
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        worker
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("Setup worker stopped")))
    });
    unsafe {
        DestroyWindow(hwnd);
    }
    result
}

fn offer_extension(prefix: &Path, offline: Option<&Path>) -> bool {
    let Some(cli) = vscode::locate() else {
        return false;
    };
    let retry = match offline {
        Some(dir) => format!("tn sdk vscode --offline \"{}\"", dir.display()),
        None => "tn sdk vscode".to_owned(),
    };
    let prompt = format!(
        "SDK ready. Install the signed TypedNative extension in VS Code for this user?\n\nYou can do this later with {retry}"
    );
    if message(&prompt, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES {
        return false;
    }
    let result = perform("Preparing VS Code...", |stage| {
        vscode::install(prefix, offline, &cli, stage)
    });
    match result {
        Ok(()) => message(
            "SDK and extension ready. Restart VS Code and run TypedNative: New Project...",
            MB_ICONINFORMATION,
        ),
        Err(err) => message(
            &format!("The SDK is ready. Could not confirm the extension installation.\n\n{err:#}\n\nRetry with {retry}"),
            MB_ICONWARNING,
        ),
    };
    true
}

fn setup_dialog(exe: &Path, args: &[String]) -> Result<i32> {
    let mut prefix = setup::default_prefix()?;
    let mut offline = None;
    let mut path = true;
    let mut args = args.iter();
    while let Some(key) = args.next() {
        match key.as_str() {
            "--prefix" => prefix = std::path::absolute(args.next().context("missing prefix")?)?,
            "--offline" => offline = Some(args.next().context("missing release directory")?),
            "--no-path" => path = false,
            _ => bail!("unexpected setup option {key}"),
        }
    }
    let installed = prefix.try_exists()?;
    let action = match choose(&prefix, installed, path)? {
        1 if installed => "update",
        1 => "install",
        n if installed && n == REMOVE as isize => {
            if message(
                &format!("Remove all managed SDK versions from {}?", prefix.display()),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            ) != IDYES
            {
                return Ok(0);
            }
            "uninstall"
        }
        _ => return Ok(0),
    };
    let mut cmd = vec![
        action.to_owned(),
        "--prefix".into(),
        prefix.to_str().context("invalid prefix")?.into(),
    ];
    if action != "uninstall" {
        cmd.extend(["--version".into(), env!("CARGO_PKG_VERSION").into()]);
        if let Some(dir) = offline {
            cmd.extend(["--offline".into(), dir.clone()]);
        }
        if !path && !installed {
            cmd.push("--no-path".into());
        }
        println!("Verifying and installing the signed SDK. Keep this window open.");
    }
    let title = if cmd[0] == "uninstall" {
        "Removing the managed SDK..."
    } else {
        "Preparing the SDK installation..."
    };
    let code = loop {
        match perform(title, |stage| setup::run_with_progress(exe, &cmd, stage)) {
            Ok(code) => break code,
            Err(err) => {
                let hint = if err.to_string() == "cannot acquire installer lock" {
                    "Finish any other setup and check the installation folder."
                } else if action == "uninstall" {
                    "Close programs using the SDK and check the installation folder."
                } else if offline.is_some() {
                    "Check the offline folder and its signed release files."
                } else {
                    "Check your connection and the release on GitHub."
                };
                if message(
                    &format!("Setup failed.\n\n{err:#}\n\n{hint}"),
                    MB_RETRYCANCEL | MB_ICONERROR,
                ) != IDRETRY
                {
                    eprintln!("Setup failed: {err:#}");
                    return Ok(2);
                }
            }
        }
    };
    if code == 0 && action != "uninstall" && offer_extension(&prefix, offline.map(Path::new)) {
        return Ok(0);
    }
    let (text, icon) = match (code, action) {
        (0, "uninstall") => ("The managed SDK was removed.", MB_ICONINFORMATION),
        (0, _) if !path => (
            "SDK ready. PATH was left unchanged. Run tn from the sdk\\bin folder.",
            MB_ICONINFORMATION,
        ),
        (0, _) => (
            "SDK ready. Restart your terminal and run tn init hello.",
            MB_ICONINFORMATION,
        ),
        _ => (
            "The SDK check failed. See the console and run tn doctor --verbose.",
            MB_ICONERROR,
        ),
    };
    message(text, icon);
    Ok(code)
}

pub fn run(exe: &Path, args: &[String]) -> Result<i32> {
    setup_dialog(exe, args).inspect_err(|err| {
        message(&format!("Setup failed.\n\n{err:#}"), MB_ICONERROR);
    })
}
