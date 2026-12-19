mod charts;
mod detail;
mod settings;
mod tables;
#[cfg(test)]
mod tests;
mod worker;

use chrono::{Datelike, Local, NaiveDate};
use codex_sessions_view::{ledger::*, prices::Prices, scan::Report, summary::*};
use cpui::{
    App, BaseColor, Bitmap, Color, Date, FileDialog, FileDialogOutcome, IconName as Icon, Key,
    Shortcut, Style, Theme, Ui,
};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use std::{collections::BTreeSet, path::PathBuf};
use worker::Job;

const BG: Color = Color::hex(0xf4f6fb);
const WHITE: Color = Color::hex(0xffffff);
const INK: Color = Color::hex(0x172440);
const MUTED: Color = Color::hex(0x64748e);
const LINE: Color = Color::hex(0xe0e6f1);
const BLUE: Color = Color::hex(0x4759ec);
const MINT: Color = Color::hex(0x0caf99);
const PURPLE: Color = Color::hex(0x946aef);
const AMBER: Color = Color::hex(0xab5608);
const PARTS: [&str; 3] = ["非缓存输入", "缓存输入", "模型输出"];
const COLORS: [Color; 3] = [PURPLE, Color::hex(0x556aff), MINT];

pub fn theme() -> Theme {
    let mut t = Theme::light()
        .with_base_color(BaseColor::Slate)
        .with_accent(BLUE)
        .with_font_size(14.)
        .with_radius(8.);
    t.foreground = INK;
    t.muted_foreground = MUTED;
    t.border = LINE;
    t.muted = BG;
    t.surface = WHITE;
    t.control_height = 36.;
    t.row_height = 38.;
    t
}

/// A stack of three ledger sheets, shared by the native window and the navigation rail.
pub fn logo() -> Bitmap {
    Bitmap::from_rgba(64, 64, crate::brand::rgba(64)).expect("64 x 64 RGBA")
}

fn card() -> Style {
    Style::column().bg(WHITE).border(1, LINE).rounded(13)
}
fn num(value: u64) -> String {
    let digits = value.to_string();
    let mut result = String::with_capacity(digits.len() + 6);
    for (i, c) in digits.chars().enumerate() {
        if i != 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(c);
    }
    result
}
fn compact(n: u64) -> String {
    for (scale, unit) in [(1_000_000_000, "B"), (1_000_000, "M"), (1000, "K")] {
        if n >= scale {
            return format!("{:.1}{unit}", n as f64 / scale as f64);
        }
    }
    n.to_string()
}
fn money(symbol: &str, n: Decimal) -> String {
    let rounded = n.round_dp(4);
    if n != Decimal::ZERO && rounded == Decimal::ZERO {
        format!("<{symbol}0.0001")
    } else {
        format!("{symbol}{rounded:.4}")
    }
}
fn cost_label(symbol: &str, t: &Totals) -> String {
    if t.unpriced > 0 && t.unpriced == t.usage.total() {
        "未定价".into()
    } else if t.unpriced > 0 {
        format!("{} *", money(symbol, t.cost()))
    } else {
        money(symbol, t.cost())
    }
}

fn output_tip(u: Usage) -> String {
    format!(
        "输出 {} Tokens\n其中思考 {}（{:.1}%）\n可见输出 {} · 思考已含在输出内",
        num(u.output),
        num(u.reasoning),
        100. * u.reasoning_rate(),
        num(u.output.saturating_sub(u.reasoning))
    )
}
fn cache_tip(c: &Ceiling) -> String {
    if c.input == 0 {
        return "没有可比较的输入".into();
    }
    let pct = |v| fraction(v, c.input) * 100.;
    format!(
        "{} 次可比较请求 · 实际 {:.1}%\n上次输入可复用 {:.1}% · 缺口 {}\n含上次输出 {:.1}% · 缺口 {}\n额外失效 {} Tokens · {} 次",
        c.compared,
        pct(c.cached),
        pct(c.prompt),
        num(c.gap),
        pct(c.with_output),
        num(c.output_gap),
        num(c.eviction),
        c.drops
    )
}

#[derive(Copy, Clone, Default, PartialEq, Eq, Hash, Debug)]
enum Page {
    #[default]
    Home,
    Sessions,
    Models,
    Days,
    Prices,
    Help,
    Source,
}
const NAV: [(Page, &str, Icon); 7] = [
    (Page::Home, "费用总览", Icon::Modules),
    (Page::Sessions, "会话明细", Icon::MessageSquare),
    (Page::Models, "模型统计", Icon::Layers),
    (Page::Days, "每日统计", Icon::Calendar),
    (Page::Prices, "模型价格设置", Icon::Settings),
    (Page::Help, "计费说明", Icon::Help),
    (Page::Source, "本地数据源", Icon::FolderOpen),
];
impl Page {
    fn label(self) -> &'static str {
        NAV[self as usize].1
    }
    fn analytics(self) -> bool {
        matches!(
            self,
            Self::Home | Self::Sessions | Self::Models | Self::Days
        )
    }
}

#[derive(Default)]
struct Filters {
    query: String,
    model: String,
    agent: Option<bool>,
    period: u8,
    range: Option<(Date, Date)>,
}

impl Filters {
    fn current(&self) -> Filter {
        let today = Local::now().date_naive();
        let date = |d: Date| NaiveDate::from_ymd_opt(d.year(), d.month().into(), d.day().into());
        let (from, to) = match self.period {
            1 => (Some(today), Some(today)),
            2 => (Some(today - chrono::Duration::days(6)), Some(today)),
            3 => (Some(today - chrono::Duration::days(29)), Some(today)),
            4 => self.range.map_or((None, None), |(a, b)| (date(a), date(b))),
            _ => (None, None),
        };
        Filter {
            from,
            to,
            model: self.model.clone(),
            query: self.query.clone(),
            agent: self.agent,
        }
    }
    fn day(&mut self, d: NaiveDate) {
        self.period = 4;
        self.range = Date::new(d.year(), d.month() as u8, d.day() as u8).map(|d| (d, d));
    }
}

pub struct Ledger {
    path: PathBuf,
    path_edit: String,
    config: PathBuf,
    prices: Prices,
    config_error: Option<String>,
    editor: settings::Editor,
    report: Report,
    updated: String,
    job: Option<Job>,
    auto_scan: bool,
    error: Option<String>,
    page: Page,
    filters: Filters,
    applied: Filter,
    options: Vec<(String, String)>,
    summary: Summary,
    tables: tables::Tables,
    detail: Option<detail::Detail>,
    metric: usize,
    focus_search: bool,
    logo: Bitmap,
}

impl Ledger {
    pub fn new(path: PathBuf, config: PathBuf) -> Self {
        let (prices, config_error) = match Prices::load(&config) {
            Ok(p) => (p, None),
            Err(e) => (Prices::default(), Some(e)),
        };
        Self {
            path_edit: path.to_string_lossy().into_owned(),
            path,
            config,
            editor: settings::Editor::new(&prices),
            prices,
            config_error,
            report: Report::default(),
            updated: String::new(),
            job: None,
            auto_scan: true,
            error: None,
            page: Page::Home,
            filters: Filters::default(),
            applied: Filter::default(),
            options: vec![(String::new(), "全部模型".into())],
            summary: Summary::default(),
            tables: tables::Tables::default(),
            detail: None,
            metric: 0,
            focus_search: false,
            logo: logo(),
        }
    }

    fn visit(&mut self, page: Page) {
        self.page = page;
        self.detail = None;
    }

    fn apply(&mut self) {
        self.applied = self.filters.current();
        self.summary = Summary::new(&self.report.sessions, &self.prices, &self.applied);
        self.tables = tables::Tables::new(&self.summary);
        self.detail = None;
    }

    fn loaded(&mut self, report: Report) {
        self.options.truncate(1);
        let models: BTreeSet<_> = report
            .sessions
            .iter()
            .flat_map(|s| s.records.iter().map(|r| &r.model))
            .collect();
        if !models.contains(&self.filters.model) {
            self.filters.model.clear();
        }
        self.options
            .extend(models.into_iter().map(|m| (m.clone(), m.clone())));
        self.updated = Local::now().format("%H:%M:%S").to_string();
        self.report = report;
        self.error = None;
        self.apply();
    }

    fn scan(&mut self, ui: &Ui<'_>, path: PathBuf) {
        self.error = None;
        self.job = Some(Job::start(path, ui.waker()));
    }

    fn poll(&mut self, ui: &mut Ui<'_>) {
        if std::mem::take(&mut self.auto_scan) {
            self.scan(ui, self.path.clone());
        }
        if let Some(job) = self.job.as_mut()
            && let Some(result) = job.poll()
        {
            let path = job.path.clone();
            self.job = None;
            match result {
                Ok(report) => {
                    let changed = self.path != path;
                    self.path = path;
                    self.path_edit = self.path.to_string_lossy().into_owned();
                    if changed {
                        self.filters = Filters::default();
                    }
                    self.loaded(report);
                    if self.page == Page::Source {
                        self.visit(Page::Home);
                    }
                }
                Err(e) => {
                    self.error = Some(format!("无法扫描 {} · {e}", path.display()));
                    ui.toast("扫描失败").description(e).danger();
                }
            }
        }
        for key in ["folder", "file", "export"] {
            match ui.file_dialog_outcome(key) {
                Some(FileDialogOutcome::Chosen(paths)) if !paths.is_empty() => {
                    let mut path = paths[0].clone();
                    if key == "export" {
                        if path.extension().is_none() {
                            path.set_extension("csv");
                        }
                        match self.summary.export(
                            &self.report.sessions,
                            &self.prices.currency,
                            &path,
                        ) {
                            Ok(()) => {
                                ui.toast(format!("已导出 {} 个会话", self.summary.rows.len()))
                                    .description(path.display())
                                    .success();
                            }
                            Err(e) => {
                                ui.toast("导出失败").description(e).danger();
                            }
                        }
                    } else {
                        self.path_edit = path.to_string_lossy().into_owned();
                        self.scan(ui, path);
                    }
                }
                Some(FileDialogOutcome::Unavailable) => {
                    ui.toast("系统文件选择器不可用").danger();
                }
                _ => {}
            }
        }
        if let Some(path) = ui.dropped_files().first().cloned() {
            self.path_edit = path.to_string_lossy().into_owned();
            self.scan(ui, path);
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui<'_>) {
        if ui.shortcut_pressed(Shortcut::command('f')) {
            if !self.page.analytics() {
                self.visit(Page::Sessions);
            }
            self.detail = None;
            self.focus_search = true;
        }
        if ui.shortcut_pressed(Shortcut::command(',')) {
            self.visit(Page::Prices);
        }
        if ui.shortcut_pressed(Shortcut::command('o').shift()) {
            choose(ui, true);
        } else if ui.shortcut_pressed(Shortcut::command('o')) {
            choose(ui, false);
        }
        if ui.key_pressed(Key::F5) {
            self.scan(ui, self.path.clone());
        }
        if let Some(detail) = self.detail.as_mut()
            && ui.take_key(Key::Escape)
            && !detail.back()
        {
            self.detail = None;
        }
    }

    fn sidebar(&mut self, ui: &mut Ui<'_>, narrow: bool) {
        ui.column()
            .w(if narrow { 68 } else { 190 })
            .h_fill()
            .bg(WHITE)
            .p(12)
            .gap(6)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .h(74)
                    .items_center()
                    .justify_center()
                    .gap(9)
                    .children(|ui| {
                        ui.image(&self.logo).size(36, 36);
                        if !narrow {
                            ui.column().w(108).gap(1).children(|ui| {
                                ui.text("Codex").font_bold().text_size(21);
                                ui.text("Session Ledger").text_size(12).muted();
                            });
                        }
                    });
                if !narrow {
                    ui.sidebar_label("数据分析");
                }
                let mut page = self.page;
                for (i, (value, name, icon)) in NAV.into_iter().enumerate() {
                    if i == 4 {
                        ui.spacer();
                    }
                    if i == 6 {
                        ui.separator();
                    }
                    if narrow {
                        let b = ui.button(name).icon(icon).icon_only().tooltip(name);
                        let b = if page == value {
                            b.primary()
                        } else {
                            b.ghost()
                        };
                        if b.clicked() {
                            page = value;
                            self.detail = None;
                        }
                    } else {
                        let mut nav = ui.theme();
                        nav.foreground = if page == value {
                            BLUE
                        } else {
                            Color::hex(0x4f627e)
                        };
                        nav.muted = Color::hex(0xe8edff);
                        nav.radius_sm = 8.;
                        nav.row_height = 42.;
                        nav.font_size = 15.;
                        if ui.with_theme(nav, |ui| {
                            ui.sidebar_item(&mut page, value, name).icon(icon).clicked()
                        }) {
                            self.detail = None;
                        }
                    }
                }
                if self.page != page {
                    self.visit(page);
                }
            });
        ui.column().w(1).h_fill().bg(LINE);
    }

    fn header(&mut self, ui: &mut Ui<'_>) {
        ui.row().w_fill().items_center().gap(10).children(|ui| {
            ui.text(self.page.label()).font_bold().text_size(25);
            ui.spacer();
            if self.page.analytics() {
                if ui
                    .button("导出 CSV")
                    .outline()
                    .icon(Icon::Download)
                    .disabled(
                        self.job.is_some()
                            || self.summary.rows.is_empty()
                            || self.summary.total.checked_cost().is_none(),
                    )
                    .clicked()
                {
                    let name = Local::now()
                        .format("codex-usage-%Y%m%d-%H%M.csv")
                        .to_string();
                    ui.show_file_dialog(
                        "export",
                        FileDialog::save_file()
                            .title("导出当前筛选结果")
                            .file_name(name)
                            .filter("CSV", &["csv"]),
                    );
                }
                if self.job.is_some() {
                    if ui.button("取消扫描").outline().clicked() {
                        self.job = None;
                    }
                } else if ui
                    .button("重新扫描")
                    .primary()
                    .icon(Icon::Refresh)
                    .tooltip("F5")
                    .clicked()
                {
                    self.scan(ui, self.path.clone());
                }
            }
        });
    }

    fn filters(&mut self, ui: &mut Ui<'_>) {
        let hint = if ui.window_size().0 < 940. {
            "搜索会话"
        } else {
            "搜索提问、智能体、ID、路径或模型"
        };
        ui.row().w_fill().items_center().gap(9).children(|ui| {
            let search = ui
                .text_input(&mut self.filters.query)
                .w_fill()
                .icon(Icon::Search)
                .placeholder(hint)
                .clearable()
                .aria_label("搜索会话")
                .response();
            if std::mem::take(&mut self.focus_search) {
                ui.focus(&search);
            }
            ui.select(
                &mut self.filters.period,
                &[
                    (0, "全部时间"),
                    (1, "今天"),
                    (2, "最近 7 天"),
                    (3, "最近 30 天"),
                    (4, "自定义范围"),
                ],
            )
            .w(132)
            .aria_label("时间范围");
            ui.select(&mut self.filters.model, &self.options)
                .w(164)
                .aria_label("模型");
            ui.select(
                &mut self.filters.agent,
                &[
                    (None, "全部会话"),
                    (Some(false), "主会话"),
                    (Some(true), "子智能体"),
                ],
            )
            .w(120)
            .aria_label("会话类型");
            if ui
                .button("重置筛选")
                .icon(Icon::RotateCcw)
                .icon_only()
                .outline()
                .tooltip("重置筛选")
                .clicked()
            {
                self.filters = Filters::default();
            }
        });
        if self.filters.period == 4 {
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.text("日期范围").muted();
                ui.date_range_picker(&mut self.filters.range)
                    .w(275)
                    .placeholder("选择起止日期");
                ui.text("按本地时间逐次筛选 API 调用").text_sm().muted();
            });
        }
        if self.applied != self.filters.current() {
            self.apply();
        }
    }

    fn status(&mut self, ui: &mut Ui<'_>) {
        ui.row()
            .w_fill()
            .h(28)
            .items_center()
            .gap(9)
            .children(|ui| {
                if let Some(job) = &self.job {
                    ui.spinner();
                    ui.text(format!("正在扫描  {} / {}", job.done, job.count))
                        .muted()
                        .text_sm();
                    ui.progress(job.done as f64 / job.count.max(1) as f64)
                        .w(160);
                } else {
                    let color = if self.error.is_some() || !self.report.errors.is_empty() {
                        AMBER
                    } else {
                        MINT
                    };
                    ui.column().w(7).h(7).rounded(4).bg(color);
                    let text = self
                        .error
                        .clone()
                        .unwrap_or_else(|| self.report.description());
                    ui.text(&text)
                        .truncate()
                        .w_fill()
                        .text_color(MUTED)
                        .text_size(12)
                        .tooltip(&text);
                    if ui.button("扫描详情").ghost().small().clicked() {
                        self.visit(Page::Source);
                    }
                    if !self.updated.is_empty() {
                        ui.text(format!("更新于 {}", self.updated))
                            .text_size(12)
                            .muted();
                    }
                }
            });
    }

    fn empty(&mut self, ui: &mut Ui<'_>) {
        ui.container(card().fill().center().gap(14).p(30))
            .children(|ui| {
                if self.job.is_some() {
                    ui.spinner();
                    ui.heading("正在读取本地会话");
                    return;
                }
                let filtered = !self.report.sessions.is_empty();
                ui.icon(Icon::FileSearch).size(34).text_color(BLUE);
                ui.heading(if filtered {
                    "没有符合筛选条件的会话"
                } else if self.error.is_some() {
                    "无法读取数据源"
                } else if self.report.files() > 0 {
                    "没有可统计的 Codex 会话"
                } else {
                    "未找到 JSONL 文件"
                });
                ui.text(if filtered {
                    "可调整关键词、日期、模型或会话类型。".into()
                } else {
                    self.error
                        .clone()
                        .unwrap_or_else(|| self.path.to_string_lossy().into_owned())
                })
                .muted()
                .selectable();
                if filtered {
                    if ui.button("重置全部筛选").primary().clicked() {
                        self.filters = Filters::default();
                        self.apply();
                    }
                } else if ui
                    .button("选择本地数据源")
                    .primary()
                    .icon(Icon::FolderOpen)
                    .clicked()
                {
                    self.visit(Page::Source);
                }
            });
    }

    fn page(&mut self, ui: &mut Ui<'_>) {
        if self.detail.is_some() {
            self.details(ui);
            return;
        }
        self.header(ui);
        if self.page.analytics() {
            self.filters(ui);
            if self.summary.total.checked_cost().is_none() {
                ui.container(card().fill().center().gap(14)).children(|ui| {
                    ui.heading("估算金额超出精度范围");
                    ui.text("请检查模型价格和日志中的用量，或缩小筛选范围。")
                        .muted();
                    if ui.button("检查价格").primary().clicked() {
                        self.visit(Page::Prices);
                    }
                });
                return;
            }
            if self.summary.total.unpriced > 0 || self.config_error.is_some() {
                ui.row()
                    .w_fill()
                    .items_center()
                    .gap(8)
                    .px(12)
                    .py(4)
                    .bg(Color::hex(0xfff4df))
                    .rounded(8)
                    .children(|ui| {
                        ui.icon(Icon::Info).text_color(AMBER);
                        let warning = self.config_error.clone().unwrap_or_else(|| {
                            format!(
                                "{} Tokens 未定价，估算费用仅包含已定价部分。",
                                num(self.summary.total.unpriced)
                            )
                        });
                        ui.text(warning)
                            .w_fill()
                            .truncate()
                            .text_color(AMBER)
                            .text_sm();
                        if ui.button("检查价格").small().ghost().clicked() {
                            self.visit(Page::Prices);
                        }
                    });
            }
            if self.summary.rows.is_empty() && self.page.analytics() {
                self.empty(ui);
                return;
            }
        }
        match self.page {
            Page::Home => self.overview(ui),
            Page::Sessions => self.sessions(ui),
            Page::Models | Page::Days => self.groups(ui),
            Page::Source => self.source(ui),
            Page::Help => settings::help(ui),
            Page::Prices => self.settings(ui),
        }
    }
}

impl App for Ledger {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.poll(ui);
        self.shortcuts(ui);
        let narrow = ui.window_size().0 < 1110.;
        ui.row().fill().bg(BG).items_start().children(|ui| {
            self.sidebar(ui, narrow);
            ui.column()
                .fill()
                .px(if narrow { 14 } else { 24 })
                .pt(19)
                .pb(8)
                .gap(13)
                .children(|ui| {
                    ui.key(self.page, |ui| self.page(ui));
                    if self.page.analytics() && self.detail.is_none() {
                        self.status(ui);
                    }
                });
        });
    }
}

fn choose(ui: &mut Ui<'_>, file: bool) {
    if file {
        ui.show_file_dialog(
            "file",
            FileDialog::open_file()
                .title("选择 JSONL 文件")
                .filter("Codex 会话", &["jsonl"]),
        );
    } else {
        ui.show_file_dialog("folder", FileDialog::open_folder().title("选择会话目录"));
    }
}
