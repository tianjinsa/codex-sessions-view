//! All pages and the CSV read from the same per-request selection.
use crate::{
    ledger::*,
    prices::{Price, Prices},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io::{self, Write},
    ops::AddAssign,
    path::Path,
};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Filter {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub model: String,
    pub query: String,
    pub agent: Option<bool>,
}

impl Filter {
    pub fn includes(&self, r: &Record) -> bool {
        let day = r.time.date_naive();
        let (from, to) = match (self.from, self.to) {
            (Some(a), Some(b)) if a > b => (self.to, self.from),
            range => range,
        };
        (self.model.is_empty() || self.model == r.model)
            && from.is_none_or(|d| day >= d)
            && to.is_none_or(|d| day <= d)
    }

    fn restrict_calls(&self) -> bool {
        !self.model.is_empty() || self.from.is_some() || self.to.is_some()
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Totals {
    pub usage: Usage,
    pub calls: usize,
    /// Non-cached input, cached input, output. Reasoning is included in output.
    pub parts: [Decimal; 3],
    pub unpriced: u64,
    overflow: bool,
}

impl Totals {
    pub fn call(u: Usage, price: Option<&Price>) -> Self {
        let mut t = Self {
            usage: u,
            calls: 1,
            ..Default::default()
        };
        if let Some(p) = price {
            for (i, (value, rate)) in [
                (u.uncached(), p.input),
                (u.cached, p.cached_input),
                (u.output, p.output),
            ]
            .into_iter()
            .enumerate()
            {
                let millions = Decimal::from(value) * Decimal::new(1, 6);
                let Some(part) = millions.checked_mul(rate) else {
                    t.overflow = true;
                    break;
                };
                t.parts[i] = part;
            }
        } else {
            t.unpriced = u.total();
        }
        t
    }

    pub fn checked_cost(&self) -> Option<Decimal> {
        if self.overflow {
            return None;
        }
        self.parts
            .iter()
            .try_fold(Decimal::ZERO, |sum, &v| sum.checked_add(v))
    }

    /// Callers that present a report first check its combined cost for overflow.
    pub fn cost(&self) -> Decimal {
        self.checked_cost().unwrap_or_default()
    }
}

impl AddAssign for Totals {
    fn add_assign(&mut self, other: Self) {
        self.calls += other.calls;
        self.usage += other.usage;
        self.unpriced = self.unpriced.saturating_add(other.unpriced);
        self.overflow |= other.overflow;
        for (a, b) in self.parts.iter_mut().zip(other.parts) {
            if let Some(sum) = a.checked_add(b) {
                *a = sum;
            } else {
                self.overflow = true;
            }
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Ceiling {
    pub input: u64,
    pub cached: u64,
    pub prompt: u64,
    pub with_output: u64,
    pub gap: u64,
    pub output_gap: u64,
    pub eviction: u64,
    pub drops: usize,
    pub compared: usize,
}

impl Ceiling {
    fn observe(&mut self, r: &Record, prev: Option<Usage>) {
        let u = r.usage;
        if r.compacted || u.input == 0 {
            return;
        }
        let (prompt, with_output, drop) = prev.map_or((u.cached, u.cached, 0), |last| {
            (
                last.input.min(u.input),
                last.total().min(u.input),
                last.cached.saturating_sub(u.cached),
            )
        });
        *self += Self {
            input: u.input,
            cached: u.cached,
            prompt,
            with_output,
            gap: prompt.saturating_sub(u.cached),
            output_gap: with_output.saturating_sub(u.cached),
            eviction: drop,
            drops: usize::from(drop > 0),
            compared: 1,
        };
    }
}

impl AddAssign for Ceiling {
    fn add_assign(&mut self, b: Self) {
        self.input = self.input.saturating_add(b.input);
        self.cached = self.cached.saturating_add(b.cached);
        self.prompt = self.prompt.saturating_add(b.prompt);
        self.with_output = self.with_output.saturating_add(b.with_output);
        self.gap = self.gap.saturating_add(b.gap);
        self.output_gap = self.output_gap.saturating_add(b.output_gap);
        self.eviction = self.eviction.saturating_add(b.eviction);
        self.drops += b.drops;
        self.compared += b.compared;
    }
}

#[derive(Debug, Default)]
pub struct Row {
    pub session: usize,
    pub start: Option<Time>,
    pub end: Option<Time>,
    pub models: String,
    pub title: String,
    pub totals: Totals,
    pub ceiling: Ceiling,
    pub turns: Vec<usize>,
    pub calls: Vec<usize>,
}

#[derive(Debug, Default)]
pub struct Summary {
    pub rows: Vec<Row>,
    pub days: BTreeMap<NaiveDate, Totals>,
    pub day_sessions: BTreeMap<NaiveDate, usize>,
    pub models: BTreeMap<String, Totals>,
    pub total: Totals,
    pub ceiling: Ceiling,
}

impl Summary {
    pub fn new(sessions: &[Session], prices: &Prices, filter: &Filter) -> Self {
        let mut summary = Self::default();
        let query = filter.query.trim().to_lowercase();
        let mut seen = HashSet::new();
        for (index, session) in sessions.iter().enumerate() {
            if filter
                .agent
                .is_some_and(|agent| agent != session.agent.is_some())
                || !session.matches(&query)
            {
                continue;
            }
            let mut row = Row {
                session: index,
                ..Default::default()
            };
            let mut previous = None;
            let mut models = BTreeSet::new();
            for (i, r) in session.records.iter().enumerate() {
                if !filter.includes(r) {
                    continue;
                }
                row.calls.push(i);
                row.start.get_or_insert(r.time);
                row.end = Some(r.time);
                let day = r.time.date_naive();
                models.insert(r.model.as_str());
                let call = Totals::call(r.usage, prices.find(&r.model));
                row.totals += call;
                row.ceiling.observe(r, previous);
                previous = Some(r.usage);
                *summary.days.entry(day).or_default() += call;
                *summary.models.entry(r.model.clone()).or_default() += call;
                if seen.insert((day, &session.id)) {
                    *summary.day_sessions.entry(day).or_default() += 1;
                }
            }
            if row.calls.is_empty() {
                if filter.restrict_calls() {
                    continue;
                }
                row.start = session
                    .created
                    .or_else(|| session.turns.first().and_then(|t| t.start));
                row.end = session
                    .turns
                    .last()
                    .and_then(|t| t.end.or(t.start))
                    .or(session.created);
            }
            row.title = session.title();
            row.models = models.into_iter().collect::<Vec<_>>().join("; ");
            row.turns = session
                .turns
                .iter()
                .enumerate()
                .filter_map(|(i, t)| {
                    (!filter.restrict_calls()
                        || t.calls
                            .iter()
                            .any(|&j| filter.includes(&session.records[j])))
                    .then_some(i)
                })
                .collect();
            summary.total += row.totals;
            summary.ceiling += row.ceiling;
            summary.rows.push(row);
        }
        summary.rows.sort_by_key(|row| std::cmp::Reverse(row.end));
        summary
    }

    pub fn csv(&self, sessions: &[Session], currency: &str, mut out: impl Write) -> io::Result<()> {
        if self.total.checked_cost().is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "估算金额超出精度范围，请检查价格和用量",
            ));
        }
        out.write_all(b"\xef\xbb\xbf")?;
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(out);
        writer.write_record([
            "开始时间",
            "结束时间",
            "会话ID",
            "工作目录",
            "模型",
            "任务轮次",
            "输入tokens",
            "缓存输入tokens",
            "缓存命中率",
            "非缓存输入tokens",
            "输出tokens",
            "其中思考tokens",
            "API调用数",
            "已定价费用",
            "货币",
            "未定价tokens",
            "JSONL文件",
            "会话类型",
            "父会话ID",
            "智能体名称",
            "智能体路径",
        ])?;
        for row in &self.rows {
            let session = &sessions[row.session];
            let u = row.totals.usage;
            let a = session.agent.as_ref();
            writer.write_record([
                display_time(row.start),
                display_time(row.end),
                session.id.clone(),
                session.cwd.clone(),
                row.models.clone(),
                row.turns.len().to_string(),
                u.input.to_string(),
                u.cached.to_string(),
                u.hit_label(),
                u.uncached().to_string(),
                u.output.to_string(),
                u.reasoning.to_string(),
                row.totals.calls.to_string(),
                row.totals.cost().normalize().to_string(),
                currency.into(),
                row.totals.unpriced.to_string(),
                session.path.to_string_lossy().into_owned(),
                if a.is_some() {
                    "子智能体"
                } else {
                    "主会话"
                }
                .into(),
                a.map(|x| x.parent.clone()).unwrap_or_default(),
                a.map(|x| x.name.clone()).unwrap_or_default(),
                a.map(|x| x.path.clone()).unwrap_or_default(),
            ])?;
        }
        writer.flush()
    }

    pub fn export(&self, sessions: &[Session], currency: &str, path: &Path) -> io::Result<()> {
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "请选择 .csv 文件",
            ));
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        self.csv(sessions, currency, &mut file)?;
        file.persist(path)?;
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct Breakdown {
    pub total: Totals,
    pub models: BTreeMap<String, Totals>,
    pub ceiling: Ceiling,
}

impl Breakdown {
    pub fn new(session: &Session, indices: &[usize], filter: &Filter, prices: &Prices) -> Self {
        let mut detail = Self::default();
        let mut previous = None;
        for &i in indices {
            let r = &session.records[i];
            if !filter.includes(r) {
                continue;
            }
            let call = Totals::call(r.usage, prices.find(&r.model));
            *detail.models.entry(r.model.clone()).or_default() += call;
            detail.total += call;
            detail.ceiling.observe(r, previous);
            previous = Some(r.usage);
        }
        detail
    }
}
