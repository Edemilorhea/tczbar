//! `%LOCALAPPDATA%/tczbar/tczbar.log`，超過 1 MB 時只保留前一份。
//! 任何記錄都不可含視窗標題。

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    sync::Mutex,
};

const LIMIT: u64 = 1024 * 1024;

struct LogFile {
    path: PathBuf,
    /// 只有在輪替失敗後是 `None`。
    file: Option<File>,
    size: u64,
}

impl LogFile {
    fn open(path: PathBuf) -> io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            path,
            file: Some(file),
            size,
        })
    }

    fn rotate(&mut self) {
        // Windows 上要先關閉才能改名。
        self.file = None;
        if let Err(error) = fs::rename(&self.path, self.path.with_extension("log.1")) {
            eprintln!("無法輪替記錄檔：{error}");
        }
        if let Ok(new) = Self::open(self.path.clone()) {
            *self = new;
        }
    }
}

impl Write for LogFile {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if self.size + buffer.len() as u64 > LIMIT {
            self.rotate();
        }
        if let Some(file) = &mut self.file {
            file.write_all(buffer)?;
            self.size += buffer.len() as u64;
        }
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.as_mut().map_or(Ok(()), Write::flush)
    }
}

fn open() -> Option<LogFile> {
    let directory = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("tczbar");
    fs::create_dir_all(&directory).ok()?;
    LogFile::open(directory.join("tczbar.log")).ok()
}

/// 開不了記錄檔時改寫到 stderr，不阻止啟動。
pub fn init() {
    let builder = tracing_subscriber::fmt().with_ansi(false);
    match open() {
        Some(file) => builder.with_writer(Mutex::new(file)).init(),
        None => builder.with_writer(io::stderr).init(),
    }
}
