use chrono::{NaiveDate, Utc};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicI64, Ordering},
};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::fmt::MakeWriter;

fn root(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

#[cfg(windows)]
fn default_directory() -> Option<PathBuf> {
    Some(root("LOCALAPPDATA")?.join("prompt-ferry/logs"))
}

#[cfg(target_os = "macos")]
fn default_directory() -> Option<PathBuf> {
    Some(root("HOME")?.join("Library/Logs/prompt-ferry"))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn default_directory() -> Option<PathBuf> {
    let state = root("XDG_STATE_HOME").or_else(|| Some(root("HOME")?.join(".local/state")))?;
    Some(state.join("prompt-ferry/logs"))
}

pub(super) fn file_writer(directory: Option<&Path>) -> Option<DailyLogs> {
    #[cfg(target_os = "linux")]
    if directory.is_none()
        && ([
            "JOURNAL_STREAM",
            "INVOCATION_ID",
            "container",
            "KUBERNETES_SERVICE_HOST",
        ]
        .iter()
        .any(|name| env::var_os(name).is_some_and(|v| !v.is_empty()))
            || Path::new("/.dockerenv").exists()
            || Path::new("/run/.containerenv").exists())
    {
        return None;
    }
    let Some(directory) = directory.map(Path::to_owned).or_else(default_directory) else {
        eprintln!("Warning: no node log directory available; using stdout only");
        return None;
    };
    match DailyLogs::open(directory) {
        Ok(writer) => Some(writer),
        Err(error) => {
            eprintln!("Warning: cannot open node log; using stdout only: {error}");
            None
        }
    }
}

pub(super) struct DailyLogs {
    directory: PathBuf,
    appender: RollingFileAppender,
    day: AtomicI64,
}

impl DailyLogs {
    fn open(directory: PathBuf) -> anyhow::Result<Self> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(&directory)?;
        let appender = RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix("prompt-ferry")
            .filename_suffix("log")
            .build(&directory)?;
        let writer = Self {
            directory,
            appender,
            day: AtomicI64::new(-1),
        };
        writer.prune_if_needed();
        Ok(writer)
    }

    fn prune_if_needed(&self) {
        let now = Utc::now();
        let day = now.timestamp().div_euclid(86400);
        if self.day.fetch_max(day, Ordering::Relaxed) < day
            && let Err(error) = self.prune(now.date_naive())
        {
            eprintln!("Warning: could not prune node logs: {error}");
        }
    }

    fn prune(&self, today: NaiveDate) -> io::Result<()> {
        let mut logs = Vec::new();
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let name = entry.file_name();
            if let Some(date) = name
                .to_str()
                .and_then(|s| s.strip_prefix("prompt-ferry."))
                .and_then(|s| s.strip_suffix(".log"))
                && date.len() == 10
                && let Ok(parsed) = date.parse::<NaiveDate>()
                && parsed.to_string() == date
                && parsed != today
                && entry.file_type()?.is_file()
            {
                logs.push((parsed, entry.path()));
            }
        }
        logs.sort_unstable();
        for (_, path) in logs.into_iter().rev().skip(6) {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for DailyLogs {
    type Writer = <RollingFileAppender as MakeWriter<'a>>::Writer;

    fn make_writer(&'a self) -> Self::Writer {
        let writer = self.appender.make_writer();
        self.prune_if_needed();
        writer
    }
}
