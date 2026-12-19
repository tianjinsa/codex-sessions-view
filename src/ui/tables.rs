use super::*;
use cpui::{Align, Rect, Sizing, Sort, TableColumn, TableResponse, TableRow};
use std::cmp::Ordering;

#[derive(Default)]
pub(super) struct Grid {
    layout: usize,
    pub order: Vec<usize>,
    pub selected: Option<usize>,
    pub sort: Option<Sort>,
}

impl Grid {
    pub fn columns(&mut self, count: usize) {
        if self.layout != count {
            self.sort = None;
            self.layout = count;
        }
    }
    pub fn new(n: usize) -> Self {
        Self {
            order: (0..n).collect(),
            ..Default::default()
        }
    }
    pub fn update(
        &mut self,
        response: TableResponse,
        compare: impl Fn(usize, usize, usize) -> Ordering,
    ) -> Option<usize> {
        if response.sort_changed() {
            self.selected = None;
            if let Some(sort) = self.sort {
                self.order
                    .sort_by(|&a, &b| sort.order(compare(sort.column, a, b)));
            } else {
                self.order.sort_unstable();
            }
            return None;
        }
        response
            .activated()
            .and_then(|i| self.order.get(i).copied())
    }
    pub fn current(&self) -> Option<usize> {
        self.selected.and_then(|i| self.order.get(i).copied())
    }
}

struct Group {
    name: String,
    day: Option<NaiveDate>,
    sessions: usize,
    totals: Totals,
}

#[derive(Default)]
struct Groups {
    items: Vec<Group>,
    grid: Grid,
    peak: f64,
}

impl Groups {
    fn new(items: Vec<Group>) -> Self {
        let peak = items
            .iter()
            .map(|g| g.totals.cost().to_f64().unwrap_or_default())
            .fold(0., f64::max);
        Self {
            grid: Grid::new(items.len()),
            items,
            peak,
        }
    }
}

#[derive(Default)]
pub(super) struct Tables {
    recent: Option<usize>,
    sessions: Grid,
    models: Groups,
    days: Groups,
}

impl Tables {
    pub fn new(summary: &Summary) -> Self {
        let days = summary
            .days
            .iter()
            .rev()
            .map(|(&day, &totals)| Group {
                name: day.to_string(),
                day: Some(day),
                sessions: summary.day_sessions[&day],
                totals,
            })
            .collect();
        let mut models = summary
            .models
            .iter()
            .map(|(name, &totals)| Group {
                name: name.clone(),
                day: None,
                sessions: 0,
                totals,
            })
            .collect::<Vec<_>>();
        models.sort_by_key(|g| std::cmp::Reverse(g.totals.cost()));
        Self {
            recent: None,
            sessions: Grid::new(summary.rows.len()),
            days: Groups::new(days),
            models: Groups::new(models),
        }
    }
}

pub(super) fn title_cell(ui: &mut Ui<'_>, text: &str, subtitle: &str, agent: bool) {
    ui.row().w_fill().gap(9).items_center().children(|ui| {
        let color = if agent { PURPLE } else { BLUE };
        ui.column()
            .w(29)
            .h(29)
            .bg(color.alpha(0.09))
            .rounded(8)
            .center()
            .children(|ui| {
                ui.icon(if agent {
                    Icon::Cpu
                } else {
                    Icon::MessageSquare
                })
                .size(16)
                .text_color(color);
            });
        ui.column().w_fill().gap(2).children(|ui| {
            ui.text(text)
                .w_fill()
                .truncate()
                .text_size(13)
                .font_medium()
                .tooltip(text);
            ui.text(subtitle)
                .w_fill()
                .truncate()
                .text_size(12)
                .muted()
                .tooltip(subtitle);
        });
    });
}

fn meter(ui: &mut Ui<'_>, value: f64, text: &str, color: Color, tip: &str) {
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.canvas(Sizing::FILL, 5).pointer_events_none().paint(|p| {
            let w = p.size().0;
            p.rounded(Rect::new(0., 0., w, 5.), 2.5, LINE);
            if value > 0. {
                p.rounded(Rect::new(0., 0., w * value.min(1.) as f32, 5.), 2.5, color);
            }
        });
        ui.text(text)
            .font_medium()
            .text_size(13)
            .tabular_nums(true)
            .tooltip(tip);
    });
}

pub(super) fn column(title: &str, width: u32) -> TableColumn<'_> {
    TableColumn::new(title)
        .align(Align::End)
        .w(width)
        .sortable()
}

pub(super) fn cost_cell(row: &mut TableRow<'_, '_>, t: &Totals, symbol: &str) {
    let color = if t.unpriced == 0 { INK } else { AMBER };
    row.text(cost_label(symbol, t))
        .font_semibold()
        .text_color(color)
        .tabular_nums(true)
        .tooltip(format!(
            "已定价 {symbol}{} · {} Tokens 未定价",
            t.cost().normalize(),
            num(t.unpriced)
        ));
}

fn session_row(
    row: &mut TableRow<'_, '_>,
    r: &Row,
    s: &Session,
    symbol: &str,
    full: bool,
    narrow: bool,
    stacked: bool,
) {
    let u = r.totals.usage;
    row.cell(|ui| title_cell(ui, &r.title, s.workspace(), s.agent.is_some()));
    row.cell(|ui| {
        ui.column().gap(1).children(|ui| {
            ui.text(display_time(r.start))
                .text_size(12)
                .tabular_nums(true);
            if full {
                ui.text(display_time(r.end))
                    .muted()
                    .text_size(12)
                    .tabular_nums(true);
            }
        });
    });
    let model = if r.models.is_empty() {
        "—"
    } else {
        &r.models
    };
    if stacked {
        row.cell(|ui| {
            ui.column().w_fill().gap(2).children(|ui| {
                ui.text(model)
                    .w_fill()
                    .truncate()
                    .tooltip(model)
                    .text_size(12);
                ui.text(format!("{} 轮 · {} 次", r.turns.len(), r.totals.calls))
                    .w_fill()
                    .truncate()
                    .muted()
                    .text_size(12);
            });
        });
    } else {
        row.text(model).tooltip(model).text_size(13).truncate();
    }
    if full && !stacked {
        row.text(r.turns.len()).text_size(13);
        row.text(num(r.totals.calls as u64)).text_size(13);
    }
    row.text(num(u.total()))
        .text_size(13)
        .tabular_nums(true)
        .tooltip(format!(
            "非缓存输入 {} · 缓存输入 {}\n{}",
            num(u.uncached()),
            num(u.cached),
            output_tip(u)
        ));
    if narrow {
        row.text(u.hit_label())
            .text_size(13)
            .tooltip(cache_tip(&r.ceiling));
    } else {
        row.cell(|ui| {
            meter(
                ui,
                u.hit_rate(),
                &u.hit_label(),
                MINT,
                &cache_tip(&r.ceiling),
            )
        });
    }
    cost_cell(row, &r.totals, symbol);
}

fn session_columns(full: bool, narrow: bool, stacked: bool) -> Vec<TableColumn<'static>> {
    let mut cols = vec![
        TableColumn::new("会话 / 工作目录").w_fill(),
        TableColumn::new(if full {
            "开始 / 结束"
        } else {
            "开始时间"
        })
        .w(if narrow { 110 } else { 135 }),
        TableColumn::new("模型").w(if narrow { 106 } else { 133 }),
    ];
    if full && !stacked {
        cols.extend([
            TableColumn::new("轮次").w(54).align(Align::End),
            TableColumn::new("调用").w(58).align(Align::End),
        ]);
    }
    for (title, width) in [
        ("Tokens", if narrow { 84 } else { 104 }),
        ("命中率", if narrow { 76 } else { 123 }),
        ("估算费用", if narrow { 97 } else { 112 }),
    ] {
        cols.push(TableColumn::new(title).align(Align::End).w(width));
    }
    if full {
        cols = cols.into_iter().map(TableColumn::sortable).collect();
    }
    cols
}

pub(super) fn recent(ui: &mut Ui<'_>, app: &mut Ledger) -> Option<usize> {
    let narrow = ui.window_size().0 < 1190.;
    let columns = session_columns(false, narrow, false);
    let rows = &app.summary.rows;
    let count = rows.len().min(4);
    let table = ui
        .table(&columns, count)
        .row_height(46)
        .h(48 + 46 * count as u32)
        .selected(&mut app.tables.recent)
        .show(|row, i| {
            let r = &rows[i];
            session_row(
                row,
                r,
                &app.report.sessions[r.session],
                &app.prices.currency_symbol,
                false,
                narrow,
                false,
            );
        });
    table.activated()
}

impl Ledger {
    pub(super) fn sessions(&mut self, ui: &mut Ui<'_>) {
        let narrow = ui.window_size().0 < 1190.;
        let stacked = ui.window_size().0 < 975.;
        let cols = session_columns(true, narrow, stacked);
        let rows = &self.summary.rows;
        let grid = &mut self.tables.sessions;
        grid.columns(cols.len());
        let mut open = None;
        ui.container(card().fill().pt(11).gap(9)).children(|ui| {
            ui.row()
                .w_fill()
                .px(14)
                .items_center()
                .gap(12)
                .children(|ui| {
                    ui.text(format!("{} 个会话", rows.len())).font_semibold();
                    ui.text(format!(
                        "{} 轮任务  ·  {} 次调用  ·  {}",
                        rows.iter().map(|r| r.turns.len()).sum::<usize>(),
                        self.summary.total.calls,
                        cost_label(&self.prices.currency_symbol, &self.summary.total)
                    ))
                    .muted()
                    .text_size(13);
                    ui.spacer();
                    if ui
                        .button("打开会话")
                        .small()
                        .outline()
                        .disabled(grid.selected.is_none())
                        .tooltip("双击会话或按 Enter")
                        .clicked()
                    {
                        open = grid.current();
                    }
                });
            let table = ui
                .table(&cols, rows.len())
                .h_fill()
                .row_height(56)
                .sort(&mut grid.sort)
                .selected(&mut grid.selected)
                .show(|row, i| {
                    let r = &rows[grid.order[i]];
                    session_row(
                        row,
                        r,
                        &self.report.sessions[r.session],
                        &self.prices.currency_symbol,
                        true,
                        narrow,
                        stacked,
                    );
                });
            open = open.or_else(|| {
                grid.update(table, |col, a, b| {
                    let (a, b) = (&rows[a], &rows[b]);
                    match if stacked && col >= 3 { col + 2 } else { col } {
                        0 => a.title.cmp(&b.title),
                        1 => a.start.cmp(&b.start),
                        2 => a.models.cmp(&b.models),
                        3 => a.turns.len().cmp(&b.turns.len()),
                        4 => a.totals.calls.cmp(&b.totals.calls),
                        5 => a.totals.usage.total().cmp(&b.totals.usage.total()),
                        6 => a
                            .totals
                            .usage
                            .hit_rate()
                            .total_cmp(&b.totals.usage.hit_rate()),
                        _ => a.totals.cost().cmp(&b.totals.cost()),
                    }
                })
            });
        });
        if let Some(i) = open {
            self.open_session(i);
        }
    }

    pub(super) fn groups(&mut self, ui: &mut Ui<'_>) {
        let daily = self.page == Page::Days;
        let stacked = ui.window_size().0 < 930.;
        let narrow = ui.window_size().0 < 1180.;
        let group = if daily {
            &mut self.tables.days
        } else {
            &mut self.tables.models
        };
        let grid = &mut group.grid;
        let sym = &self.prices.currency_symbol;
        let mut cols = vec![
            TableColumn::new(if daily { "日期" } else { "模型" })
                .w_fill()
                .sortable(),
            column("非缓存输入", if narrow { 90 } else { 122 }),
            column("缓存输入", if narrow { 87 } else { 121 }),
            column("输出", if narrow { 80 } else { 100 }),
            column("命中率", if narrow { 74 } else { 129 }),
            column("调用", if narrow { 53 } else { 79 }),
            column("估算费用", if narrow { 97 } else { 160 }),
        ];
        if daily && !stacked {
            cols.push(column("会话", 60));
        }
        grid.columns(cols.len());
        let mut open = None;
        ui.container(card().fill().pt(12).gap(10)).children(|ui| {
            ui.row()
                .w_fill()
                .px(15)
                .gap(12)
                .items_center()
                .children(|ui| {
                    ui.text(format!(
                        "{} {}  ·  {}",
                        group.items.len(),
                        if daily { "个活跃日" } else { "个模型" },
                        cost_label(sym, &self.summary.total)
                    ))
                    .font_semibold();
                    ui.text("双击行查看相关会话").muted().text_size(12);
                    ui.spacer();
                    if ui
                        .button("查看会话")
                        .small()
                        .outline()
                        .disabled(grid.selected.is_none())
                        .clicked()
                    {
                        open = grid.current();
                    }
                });
            if group.items.is_empty() {
                ui.column().fill().center().children(|ui| {
                    ui.text("当前会话没有用量记录").muted();
                });
                return;
            }
            let table = ui
                .table(&cols, group.items.len())
                .h_fill()
                .row_height(49)
                .selected(&mut grid.selected)
                .sort(&mut grid.sort)
                .show(|row, i| {
                    let g = &group.items[grid.order[i]];
                    let t = g.totals;
                    let u = t.usage;
                    if stacked && daily {
                        row.cell(|ui| {
                            ui.column().gap(2).children(|ui| {
                                ui.text(&g.name).font_medium().text_size(13);
                                ui.text(format!("{} 个会话", g.sessions))
                                    .muted()
                                    .text_size(12);
                            });
                        });
                    } else {
                        row.text(&g.name).font_medium().truncate().tooltip(&g.name);
                    }
                    row.text(num(u.uncached())).text_size(13);
                    row.text(num(u.cached)).text_size(13);
                    row.text(num(u.output)).text_size(13).tooltip(output_tip(u));
                    if narrow {
                        row.text(u.hit_label()).text_size(13);
                    } else {
                        row.cell(|ui| {
                            meter(
                                ui,
                                u.hit_rate(),
                                &u.hit_label(),
                                MINT,
                                "缓存输入 / 全部输入",
                            )
                        });
                    }
                    row.text(num(t.calls as u64)).text_size(13);
                    if narrow || t.unpriced > 0 {
                        cost_cell(row, &t, sym);
                    } else {
                        let ratio = if group.peak > 0. {
                            t.cost().to_f64().unwrap_or_default() / group.peak
                        } else {
                            0.
                        };
                        row.cell(|ui| {
                            meter(
                                ui,
                                ratio,
                                &cost_label(sym, &t),
                                BLUE,
                                &format!("{sym}{}", t.cost().normalize()),
                            )
                        });
                    }
                    if daily && !stacked {
                        row.text(g.sessions);
                    }
                });
            open = open.or_else(|| {
                grid.update(table, |col, a, b| {
                    let (a, b) = (&group.items[a], &group.items[b]);
                    let (x, y) = (a.totals, b.totals);
                    match col {
                        0 => a.name.cmp(&b.name),
                        1 => x.usage.uncached().cmp(&y.usage.uncached()),
                        2 => x.usage.cached.cmp(&y.usage.cached),
                        3 => x.usage.output.cmp(&y.usage.output),
                        4 => x.usage.hit_rate().total_cmp(&y.usage.hit_rate()),
                        5 => x.calls.cmp(&y.calls),
                        6 => x.cost().cmp(&y.cost()),
                        _ => a.sessions.cmp(&b.sessions),
                    }
                })
            });
        });
        if let Some(i) = open {
            let g = &group.items[i];
            if let Some(day) = g.day {
                self.filters.day(day);
            } else {
                self.filters.model = g.name.clone();
            }
            self.visit(Page::Sessions);
            self.apply();
        }
    }
}
