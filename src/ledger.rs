use chrono::{DateTime, Local};
use std::{ops::AddAssign, path::PathBuf};

pub type Time = DateTime<Local>;

pub fn display_time(t: Option<Time>) -> String {
    t.map_or_else(|| "—".into(), |d| d.format("%Y-%m-%d %H:%M").to_string())
}

pub fn short(text: &str, limit: usize) -> String {
    // Tool replies can be many megabytes. A table preview needs only a prefix.
    let mut chars = text
        .split_whitespace()
        .enumerate()
        .flat_map(|(index, word)| (index > 0).then_some(' ').into_iter().chain(word.chars()));
    let mut out: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

#[derive(Default, Debug, Copy, Clone, Eq, PartialEq, Hash)]
pub struct Usage {
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    pub reasoning: u64,
}

impl AddAssign for Usage {
    fn add_assign(&mut self, rhs: Self) {
        self.input = self.input.saturating_add(rhs.input);
        self.cached = self.cached.saturating_add(rhs.cached);
        self.output = self.output.saturating_add(rhs.output);
        self.reasoning = self.reasoning.saturating_add(rhs.reasoning);
    }
}

impl Usage {
    pub fn uncached(self) -> u64 {
        self.input.saturating_sub(self.cached)
    }
    pub fn total(self) -> u64 {
        self.input.saturating_add(self.output)
    }
    pub fn hit_rate(self) -> f64 {
        fraction(self.cached, self.input)
    }
    pub fn hit_label(self) -> String {
        if self.input == 0 {
            "—".into()
        } else {
            format!("{:.1}%", self.hit_rate() * 100.)
        }
    }
    pub fn reasoning_rate(self) -> f64 {
        fraction(self.reasoning, self.output)
    }
}

pub fn fraction(n: u64, d: u64) -> f64 {
    if d == 0 { 0. } else { n as f64 / d as f64 }
}

#[derive(Debug)]
pub struct Record {
    pub time: Time,
    pub line: usize,
    pub model: String,
    pub turn: String,
    pub response: String,
    pub usage: Usage,
    pub compacted: bool,
}

#[derive(Debug, Default)]
pub struct Agent {
    pub parent: String,
    pub name: String,
    pub path: String,
    pub role: String,
    pub depth: Option<u64>,
}

#[derive(Debug)]
pub struct Message {
    pub author: String,
    pub text: String,
    pub starts: bool,
    pub line: usize,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub enum Outcome {
    #[default]
    Unfinished,
    Completed,
    Aborted,
}

impl Outcome {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Unfinished => "未正常收尾",
            Self::Completed => "已完成",
            Self::Aborted => "已中断",
        }
    }
}

#[derive(Default, Debug)]
pub struct Turn {
    pub id: String,
    pub parent: String,
    pub prompts: Vec<String>,
    pub messages: Vec<Message>,
    pub reply: String,
    pub outcome: Outcome,
    pub start: Option<Time>,
    pub end: Option<Time>,
    pub duration_ms: Option<u64>,
    pub absorbed: usize,
    /// Indexes into the parent session's chronologically ordered records.
    pub calls: Vec<usize>,
}

impl Turn {
    pub fn title(&self) -> String {
        let text = self
            .prompts
            .first()
            .or_else(|| self.messages.iter().find(|m| m.starts).map(|m| &m.text))
            .unwrap_or(&self.reply);
        if text.is_empty() {
            format!("轮次 {}", short(&self.id, 8))
        } else {
            short(text, 120)
        }
    }

    pub fn elapsed_ms(&self) -> Option<u64> {
        self.duration_ms
            .or_else(|| Some((self.end? - self.start?).num_milliseconds().max(0) as u64))
    }

    pub fn duration(&self) -> String {
        self.elapsed_ms()
            .map(|ms| (ms as f64 / 1000.).round_ties_even() as u64)
            .map_or_else(
                || "—".into(),
                |s| format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
            )
    }
}

#[derive(Default, Debug)]
pub struct Session {
    pub id: String,
    pub path: PathBuf,
    pub cwd: String,
    pub source: String,
    pub created: Option<Time>,
    pub agent: Option<Agent>,
    pub records: Vec<Record>,
    pub turns: Vec<Turn>,
    pub recognized: bool,
    pub review_only: bool,
    pub ignored_reviews: usize,
    pub errors: Vec<String>,
}

impl Session {
    pub fn workspace(&self) -> &str {
        self.cwd
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                self.path
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .unwrap_or("—")
            })
    }
    pub fn title(&self) -> String {
        if let Some(agent) = &self.agent {
            let name = [&agent.name, &agent.path]
                .into_iter()
                .find(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| short(&self.id, 8));
            return format!("子智能体 · {name}");
        }
        self.turns
            .first()
            .and_then(|t| t.prompts.first())
            .map_or_else(|| self.workspace().into(), |s| short(s, 120))
    }
    pub fn matches(&self, query: &str) -> bool {
        let contains = |s: &str| s.to_lowercase().contains(query);
        query.is_empty()
            || contains(&self.id)
            || contains(&self.cwd)
            || contains(&self.path.to_string_lossy())
            || self.records.iter().any(|r| contains(&r.model))
            || self.agent.as_ref().is_some_and(|a| {
                [&a.name, &a.path, &a.parent, &a.role]
                    .into_iter()
                    .any(|s| contains(s))
            })
            || self.turns.iter().any(|t| {
                t.prompts.iter().any(|s| contains(s))
                    || t.messages.iter().any(|m| contains(&m.text))
            })
    }
}
