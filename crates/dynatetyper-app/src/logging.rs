use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};
use tracing_appender::{
    non_blocking::WorkerGuard,
    rolling::{RollingFileAppender, Rotation},
};

fn folder() -> io::Result<PathBuf> {
    Ok(dirs::data_local_dir()
        .ok_or_else(|| io::Error::other("LOCALAPPDATA tidak tersedia"))?
        .join("dynatetyper")
        .join("logs"))
}

fn prune(dir: &Path) -> io::Result<()> {
    let mut logs = Vec::new();
    for item in fs::read_dir(dir)? {
        let item = item?;
        if !item.file_type()?.is_file() {
            continue;
        }
        let path = item.path();
        let name = item.file_name();
        let name = name.to_string_lossy();
        let rolling = name.strip_prefix("dynatetyper.log.").is_some_and(|date| {
            date.len() == 10
                && date.bytes().enumerate().all(|(i, b)| {
                    if matches!(i, 4 | 7) {
                        b == b'-'
                    } else {
                        b.is_ascii_digit()
                    }
                })
        });
        if !name.ends_with(".log") && !rolling {
            continue;
        }
        let meta = item.metadata()?;
        logs.push((meta.modified()?, path, meta.len()));
    }
    logs.sort_unstable_by(|a, b| b.cmp(a));
    let (mut kept, mut size) = (0, 0u64);
    for (_, path, len) in logs {
        if kept >= 3 || size.saturating_add(len) > 5_000_000 {
            fs::remove_file(path)?;
        } else {
            kept += 1;
            size += len;
        }
    }
    Ok(())
}
pub fn init() -> io::Result<WorkerGuard> {
    let dir = folder()?;
    fs::create_dir_all(&dir)?;
    prune(&dir)?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("dynatetyper")
        .filename_suffix("log")
        .build(&dir)
        .map_err(io::Error::other)?;
    prune(&dir)?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    // Only record app diagnostics. Dependencies may include user data in events.
    use tracing_subscriber::{filter::Targets, prelude::*};
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .with_writer(writer)
            .with_ansi(false)
            .with_target(false)
            .with_filter(Targets::new().with_target("dynatetyper::", tracing::Level::INFO)),
    );
    tracing::subscriber::set_global_default(subscriber).map_err(io::Error::other)?;
    Ok(guard)
}
pub fn open_log_folder() -> io::Result<()> {
    let dir = folder()?;
    fs::create_dir_all(&dir)?;
    Command::new("explorer.exe").arg(dir).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prune_only_logs_in_root() -> io::Result<()> {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        fs::create_dir(dir.join("keep.log"))?;
        fs::write(dir.join("keep.log/nested.log"), "safe")?;
        fs::write(dir.join("config.toml"), "safe")?;
        fs::write(dir.join("dynatetyper.log.backup"), "safe")?;
        for i in 0..5 {
            fs::write(dir.join(format!("{i}.log")), "ok")?;
        }
        prune(dir)?;
        assert_eq!(fs::read_dir(dir)?.count(), 6);
        assert!(dir.join("dynatetyper.log.backup").exists());
        fs::File::create(dir.join("large.log"))?.set_len(5_000_001)?;
        prune(dir)?;
        assert!(!dir.join("large.log").exists());
        assert!(dir.join("keep.log/nested.log").exists() && dir.join("config.toml").exists());
        Ok(())
    }
}
