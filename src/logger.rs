use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use anyhow::Result;

#[cfg(unix)]
use std::sync::Once;

#[cfg(unix)]
use nix::libc;

#[cfg(unix)]
fn ensure_syslog_opened() {
    static OPENED: Once = Once::new();
    OPENED.call_once(|| unsafe {
        let ident = std::ffi::CString::new("procguard").unwrap_or_else(|_| std::ffi::CString::new("procguard").unwrap());
        // LOG_PID: ajoute le pid dans les messages, LOG_NDELAY: n'attends pas le premier syslog
        libc::openlog(ident.as_ptr(), libc::LOG_PID | libc::LOG_NDELAY, libc::LOG_USER);
    });
}

#[cfg(unix)]
fn syslog_send(priority: i32, message: &str) {
    let msg = message.trim_end();
    if msg.is_empty() {
        return;
    }
    if let Ok(cmsg) = std::ffi::CString::new(msg) {
        unsafe {
            libc::syslog(priority, cmsg.as_ptr());
        }
    }
}

pub struct LogCollector {
    log_dir: PathBuf,
    max_log_size: u64,
    max_log_files: usize,
}

impl LogCollector {
    pub fn new(log_dir: impl AsRef<Path>, max_log_size: u64, max_log_files: usize) -> Self {
        Self {
            log_dir: log_dir.as_ref().to_path_buf(),
            max_log_size,
            max_log_files: max_log_files.max(1),
        }
    }

    pub fn log_stdout(&self, name: &str, data: &[u8]) -> Result<()> {
        self.write_log(name, "stdout", data)
    }

    pub fn log_stderr(&self, name: &str, data: &[u8]) -> Result<()> {
        self.write_log(name, "stderr", data)
    }

    fn write_log(&self, name: &str, stream: &str, data: &[u8]) -> Result<()> {
        std::fs::create_dir_all(&self.log_dir)?;
        let path = self.log_dir.join(format!("{}.{}.log", name, stream));
        self.rotate_if_needed(&path)?;

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?;

        file.write_all(data)?;
        if !data.ends_with(b"\n") {
            file.write_all(b"\n")?;
        }
        file.flush()?;

        // Forward vers syslog (Unix) pour faciliter le debug.
        // stdout -> LOG_INFO, stderr -> LOG_ERR.
        #[cfg(unix)]
        {
            ensure_syslog_opened();
            let pri = if stream == "stderr" { libc::LOG_ERR } else { libc::LOG_INFO };
            let payload = String::from_utf8_lossy(data);
            syslog_send(pri, &format!("{} {}: {}", name, stream, payload));
        }

        Ok(())
    }

    fn rotate_if_needed(&self, path: &Path) -> Result<()> {
        let Ok(metadata) = std::fs::metadata(path) else {
            return Ok(());
        };

        if metadata.len() < self.max_log_size {
            return Ok(());
        }

        for idx in (1..self.max_log_files).rev() {
            let src = path.with_extension(format!("log.{}", idx));
            let dst = path.with_extension(format!("log.{}", idx + 1));
            if src.exists() {
                let _ = std::fs::rename(&src, &dst);
            }
        }

        let first_rotated = path.with_extension("log.1");
        let _ = std::fs::rename(path, first_rotated);
        Ok(())
    }
}
