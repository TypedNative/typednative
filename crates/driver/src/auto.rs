//! A worker can repeat exactly one compiler invocation, inherited on spawn.
//! No paths or command lines are accepted through the mailbox. The client
//! retains stdin and executes the result of 'run' in its own environment.
use std::{
    cell::RefCell,
    env,
    fs::{self, File},
    io::{self, IsTerminal, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

thread_local! {
    static RUN:RefCell<Option<String>>=const{RefCell::new(None)};
}
pub(crate) fn defer(exe: &str, root: Option<&str>) -> bool {
    RUN.with(|r| {
        let mut r = r.borrow_mut();
        let Some(slot) = r.as_mut() else { return false };
        *slot = format!("{exe}\0{}", root.unwrap_or(""));
        true
    })
}
fn base() -> Option<PathBuf> {
    let home = env::home_dir()?;
    if !home.is_absolute() {
        return None;
    }
    let dir = home.join(".tn-workers");
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut b = builder;
        b.mode(0o700);
        b
    };
    if let Err(e) = builder.create(&dir) {
        if e.kind() != io::ErrorKind::AlreadyExists {
            return None;
        }
    }
    let meta = dir.symlink_metadata().ok()?;
    if !meta.is_dir() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 || meta.uid() != home.metadata().ok()?.uid() {
            return None;
        }
    }
    Some(dir)
}
fn lock(path: PathBuf) -> io::Result<File> {
    File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
}

// An unsupported locking filesystem must fall back to a local build,
// not wait forever for a worker which cannot acquire a lock either.
fn acquired(file: &File) -> Option<bool> {
    match file.try_lock() {
        Ok(()) => Some(true),
        Err(fs::TryLockError::WouldBlock) => Some(false),
        Err(fs::TryLockError::Error(_)) => None,
    }
}

pub(super) fn worker(id: &str, args: &[String]) -> io::Result<()> {
    if id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()) || args.is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = base().ok_or(io::ErrorKind::PermissionDenied)?.join(id);
    let owner = lock(dir.join("owner"))?;
    owner.lock()?;
    super::WORKER.with(|s| *s.borrow_mut() = Some(super::Worker::default()));
    let mut last = Instant::now();
    let mut requests = 0;
    let mut command = args.to_vec();
    let limit = env::var("TN_DAEMON_MAX_REQUESTS")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(64)
        .clamp(1, 64);
    while last.elapsed() < Duration::from_secs(90) && requests < limit {
        if let Ok(mode) = fs::read(dir.join("request")) {
            fs::rename(dir.join("request"), dir.join("running"))?;
            command[0] = if mode == b"run" { "run" } else { "build" }.into();
            RUN.with(|r| *r.borrow_mut() = Some(String::new()));
            if env::var_os("TN_INCR_LOG").is_some() {
                eprintln!("worker {} request {requests}", std::process::id());
            }
            let code = crate::run(&command);
            let program = RUN.with(|r| r.borrow_mut().take().unwrap_or_default());
            io::stdout().flush()?;
            io::stderr().flush()?;
            fs::write(dir.join("writing"), format!("{code}\0{program}"))?;
            fs::rename(dir.join("writing"), dir.join("done"))?;
            fs::remove_file(dir.join("running"))?;
            requests += 1;
            last = Instant::now();
        } else {
            sleep(Duration::from_millis(12));
        }
    }
    Ok(())
}
fn replay(path: &Path, start: u64, mut output: impl Write) -> io::Result<()> {
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(start))?;
    io::copy(&mut f, &mut output)?;
    Ok(())
}

pub(crate) fn submit(args: &[String], opts: &crate::cli::Options) -> Option<u8> {
    if !matches!(args.first()?.as_str(), "build" | "run")
        || opts.json
        || opts.shared
        || super::WORKER.with(|s| s.borrow().is_some())
    {
        return None;
    }
    match env::var("TN_DAEMON").as_deref() {
        Ok("1") => {}
        Err(_) if io::stderr().is_terminal() => {}
        _ => return None,
    }
    let exe = env::current_exe().ok()?;
    let cwd = env::current_dir().ok()?;
    let mut vars: Vec<_> = env::vars_os().collect();
    vars.sort();
    let modified = exe.metadata().ok()?.modified().ok()?;
    let mut hash = span::hash::Sha256::new();
    hash.update(format!("{exe:?} {modified:?} {cwd:?} {:?} {vars:?}", &args[1..]).as_bytes());
    let id = span::hash::hex(&hash.finish());
    let dir = base()?.join(&id);
    fs::create_dir_all(&dir).ok()?;
    let client = lock(dir.join("client")).ok()?;
    client.lock().ok()?;
    let owner = lock(dir.join("owner")).ok()?;
    let out = dir.join("stdout");
    let err = dir.join("stderr");
    let request = dir.join("request");
    let done = dir.join("done");
    let started = Instant::now();
    if acquired(&owner)? {
        owner.unlock().ok()?;
        if dir.join("running").exists() {
            fs::remove_file(dir.join("running")).ok()?;
        }
        if request.exists() {
            fs::remove_file(&request).ok()?;
        }
        let mut child = Command::new(exe);
        child
            .args(["daemon", "--worker", &id])
            .args(args)
            .stdin(Stdio::null())
            .stdout(File::create(&out).ok()?)
            .stderr(File::create(&err).ok()?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // The redirected std handles of this short-lived client may themselves
            // be inheritable. Keeping even one pipe writer prevents the caller
            // from observing EOF until the idle worker exits.
            use std::os::windows::io::{AsRawHandle, RawHandle};
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn SetHandleInformation(handle: RawHandle, mask: u32, flags: u32) -> i32;
            }
            for h in [
                io::stdin().as_raw_handle(),
                io::stdout().as_raw_handle(),
                io::stderr().as_raw_handle(),
            ] {
                // SAFETY: borrowed process handles, no ownership transfer.
                // Only clear HANDLE_FLAG_INHERIT. Closed handles are ignored.
                unsafe {
                    SetHandleInformation(h, 1, 0);
                }
            }
            child.creation_flags(0x08000000);
        }
        let mut process = child.spawn().ok()?;
        while acquired(&owner)? {
            owner.unlock().ok()?;
            if process.try_wait().ok()?.is_some() || started.elapsed() > Duration::from_secs(5) {
                return None;
            }
            sleep(Duration::from_millis(10));
        }
    }
    // A killed client can leave a live compile behind. Drain it before
    // assigning the mailbox and the output offsets to another client.
    while request.exists() || dir.join("running").exists() {
        if acquired(&owner)? {
            return None;
        }
        sleep(Duration::from_millis(10));
    }
    let a = out.metadata().ok()?.len();
    let b = err.metadata().ok()?.len();
    if done.exists() {
        fs::remove_file(&done).ok()?;
    }
    fs::write(dir.join("sending"), &args[0]).ok()?;
    fs::rename(dir.join("sending"), &request).ok()?;
    while !done.exists() {
        if acquired(&owner)? && !done.exists() {
            return None;
        }
        sleep(Duration::from_millis(8));
    }
    let result = fs::read_to_string(&done).ok()?;
    let _ = fs::remove_file(&done);
    let (code, program) = result.split_once('\0')?;
    let code = code.parse::<u8>().ok()?;
    let _ = replay(&out, a, io::stdout());
    let _ = replay(&err, b, io::stderr());
    // A user program can itself invoke tn. Never hold the mailbox across it.
    drop(client);
    if code == 0 && args[0] == "run" && !program.is_empty() {
        let (path, root) = program.split_once('\0')?;
        let mut env = crate::pipeline::run_environment(opts).to_vec();
        if !root.is_empty() {
            env.push(("TN_PACKAGE_ROOT", root));
        }
        match link::run_executable(Path::new(path), &env) {
            Ok(text) => print!("{text}"),
            Err(message) => {
                eprintln!("error[E0703]: {message}");
                return Some(1);
            }
        }
    }
    Some(code)
}
