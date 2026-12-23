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
fn choose(prefix: &Path, installed: bool, path: bool) -> Result<isize> {
    let style =
        WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_CENTER | DS_SETFONT | DS_MODALFRAME) as u32;
    let mut words = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        if installed { 4 } else { 3 },
        0,
        0,
        300,
        112,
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
    control(0xffff, 0x82, SS_NOPREFIX, [12, 10, 276, 64], &title);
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
    words.push(0);
    let template: Vec<u32> = words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|w| w[0] as u32 | ((w[1] as u32) << 16))
        .collect();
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
    let code = setup::run(exe, &cmd)?;
    let (text, icon) = match (code, action) {
        (0, "uninstall") => ("The managed SDK was removed.", MB_ICONINFORMATION),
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
