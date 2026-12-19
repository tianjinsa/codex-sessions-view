use crate::{ledger::Session, parse::parse};
use std::{
    env, io,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

pub fn expand(path: &Path) -> PathBuf {
    if let Ok(relative) = path.strip_prefix("~")
        && let Some(home) = env::home_dir()
    {
        return home.join(relative);
    }
    path.to_owned()
}

pub fn default_root() -> PathBuf {
    env::var_os("CODEX_HOME")
        .filter(|s| !s.is_empty())
        .map(|s| expand(Path::new(&s)))
        .unwrap_or_else(|| env::home_dir().unwrap_or_default().join(".codex"))
        .join("sessions")
}

#[derive(Debug, Default)]
pub struct Report {
    pub sessions: Vec<Session>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
    pub empty: usize,
    pub agents: usize,
    pub ignored_reviews: usize,
}

impl Report {
    pub fn files(&self) -> usize {
        self.sessions.len() + self.skipped.len()
    }
    pub fn description(&self) -> String {
        format!(
            "{} 个 JSONL  ·  {} 个会话  ·  {} 个子智能体  ·  {} 个无用量  ·  跳过 {}  ·  异常 {}",
            self.files(),
            self.sessions.len(),
            self.agents,
            self.empty,
            self.skipped.len(),
            self.errors.len()
        )
    }
}

pub fn scan(
    root: &Path,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(usize, usize),
) -> io::Result<Report> {
    let mut root = std::path::absolute(expand(root))?;
    let metadata = root.metadata()?;
    if metadata.is_file()
        && !root
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("jsonl"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "请指定 JSONL 文件或会话目录",
        ));
    }
    if metadata.is_dir()
        && (root
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(".codex"))
            || std::path::absolute(default_root())?.parent() == Some(&root))
        && root.join("sessions").is_dir()
    {
        root.push("sessions");
    }
    let mut report = Report::default();
    let mut paths = Vec::new();
    let check = || {
        if cancelled() {
            Err(io::Error::new(io::ErrorKind::Interrupted, "扫描已取消"))
        } else {
            Ok(())
        }
    };
    for entry in WalkDir::new(root) {
        check()?;
        match entry {
            Ok(e)
                if e.file_type().is_file()
                    && e.path()
                        .extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("jsonl")) =>
            {
                paths.push(e.into_path())
            }
            Err(e) => report.errors.push(e.to_string()),
            _ => {}
        }
    }
    paths.sort_by_cached_key(|p| (p.to_string_lossy().to_lowercase(), p.clone()));
    let count = paths.len();
    for (i, path) in paths.iter().enumerate() {
        check()?;
        progress(i, count);
        match parse(path, &cancelled) {
            Ok(session) => {
                report.errors.extend(
                    session
                        .errors
                        .iter()
                        .map(|msg| format!("{} · {msg}", path.display())),
                );
                report.ignored_reviews += session.ignored_reviews;
                if session.review_only {
                    report
                        .skipped
                        .push(format!("{} · 已忽略命令安全审查", path.display()));
                } else if session.recognized {
                    report.empty += usize::from(session.records.is_empty());
                    report.agents += usize::from(session.agent.is_some());
                    report.sessions.push(session);
                } else {
                    report
                        .skipped
                        .push(format!("{} · 缺少可识别的 Codex 事件", path.display()));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
            Err(e) => {
                report
                    .skipped
                    .push(format!("{} · 无法读取", path.display()));
                report.errors.push(format!("{} · {e}", path.display()));
            }
        }
    }
    check()?;
    progress(count, count);
    Ok(report)
}
