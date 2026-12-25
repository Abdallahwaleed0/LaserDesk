//! Finds out why LaserDesk stopped. The program runs as a child of a small watcher (the same file).
//! When the child ends badly, the watcher writes what it knows to `last-crash.txt` and says so.
//! The child keeps a short list of its last steps in `trace.txt`, written before each step.
use laserdesk_core::laser::settings::config_dir;
use std::collections::VecDeque;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::SystemTime;

const INNER: &str = "LASERDESK_INNER";
static STEPS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

pub fn crash_file() -> PathBuf {
    config_dir().join("last-crash.txt")
}

fn trace_file() -> PathBuf {
    config_dir().join("trace.txt")
}

/// Note a step. The list is on disk before the step runs, so it survives a crash or a freeze.
pub fn mark(step: &str) {
    let Ok(mut steps) = STEPS.lock() else { return };
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() % 100_000_000).unwrap_or(0);
    steps.push_back(format!("{since:>8} {}", step.chars().take(90).collect::<String>()));
    while steps.len() > 80 {
        steps.pop_front();
    }
    let text = steps.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
    let _ = std::fs::write(trace_file(), text);
}

/// Run LaserDesk as a watched child. Returns `false` when this process is the child (or watching is
/// not possible) and has to run the program itself.
pub fn watched() -> bool {
    if std::env::var_os(INNER).is_some() {
        return false;
    }
    let Ok(me) = std::env::current_exe() else { return false };
    let start = SystemTime::now();
    let mut child = Command::new(me);
    child.args(std::env::args_os().skip(1)).env(INNER, "1").env("RUST_BACKTRACE", "1");
    // The OpenGL part of the graphics library keeps a hidden window on a thread that never answers
    // Windows. Changing the keyboard language (Win+Space, Alt+Shift) then waits for it for ever and
    // LaserDesk freezes. Direct3D 12 and Vulkan have no such window, so only those are used.
    if cfg!(windows) && std::env::var_os("WGPU_BACKEND").is_none() {
        child.env("WGPU_BACKEND", "dx12,vulkan");
    }
    let child = child.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn();
    let Ok(mut child) = child else { return false };
    let said = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut kept: Vec<u8> = Vec::new();
            let mut part = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut part) {
                if n == 0 {
                    break;
                }
                kept.extend_from_slice(&part[..n]);
                if kept.len() > 40_000 {
                    kept.drain(..kept.len() - 20_000);
                }
            }
            String::from_utf8_lossy(&kept).into_owned()
        })
    });
    let end = child.wait();
    let said = said.and_then(|t| t.join().ok()).unwrap_or_default();
    let bad = match &end {
        Ok(status) if status.success() => return true,
        Ok(status) => match status.code() {
            Some(code) => format!("exit code {code} (0x{:08X}){}", code as u32, meaning(code as u32)),
            None => format!("{status}"),
        },
        Err(e) => format!("could not wait for the program: {e}"),
    };
    let file = crash_file();
    // an internal error has already written its own report in this run: keep it
    let fresh = std::fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|t| t >= start);
    let own = if fresh { std::fs::read_to_string(&file).unwrap_or_default() } else { String::new() };
    let steps = std::fs::read_to_string(trace_file()).unwrap_or_default();
    let text = format!(
        "LaserDesk {} stopped unexpectedly\n{bad}\nsystem: {} {}\n\n--- what the program said ---\n{said}\n--- last steps (an unfinished step is the last line) ---\n{steps}\n\n--- internal error ---\n{own}\n",
        env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH,
    );
    let _ = std::fs::create_dir_all(config_dir());
    let _ = std::fs::write(&file, text);
    tell(&file);
    true
}

fn meaning(code: u32) -> &'static str {
    match code {
        0xC000_0005 => ": access violation, often the graphics driver",
        0xC000_00FD => ": stack overflow",
        0xC000_0409 => ": the program aborted itself",
        0xC000_001D => ": this processor does not know an instruction",
        0xC000_0017 | 0xC000_012D => ": out of memory",
        101 => ": internal error (panic)",
        _ => "",
    }
}

#[cfg(windows)]
fn tell(file: &std::path::Path) {
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("LaserDesk")
        .set_description(format!("LaserDesk stopped unexpectedly.\n\nThe details are in this file. Please send it, so the cause can be repaired:\n{}\n\nThe folder opens now.", file.display()))
        .show();
    let _ = Command::new("explorer").arg(format!("/select,{}", file.display())).spawn();
}

#[cfg(not(windows))]
fn tell(file: &std::path::Path) {
    eprintln!("LaserDesk stopped unexpectedly. Details: {}", file.display());
}
