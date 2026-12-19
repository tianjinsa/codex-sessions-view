use super::*;
use cpui::{Align, TableColumn};
use tables::{Grid, column, cost_cell};

struct Task {
    index: usize,
    title: String,
    detail: Breakdown,
}

pub(super) struct Detail {
    row: usize,
    detail: Breakdown,
    tasks: Vec<Task>,
    grid: Grid,
    pub(super) tab: u8,
    pub(super) task: Option<usize>,
}

impl Detail {
    pub fn back(&mut self) -> bool {
        self.tab = 0;
        self.task.take().is_some()
    }
}

impl Ledger {
    pub(super) fn open_session(&mut self, index: usize) {
        let row = &self.summary.rows[index];
        let session = &self.report.sessions[row.session];
        let calculate =
            |indices: &[usize]| Breakdown::new(session, indices, &self.applied, &self.prices);
        let tasks = row
            .turns
            .iter()
            .map(|&index| {
                let t = &session.turns[index];
                Task {
                    index,
                    title: t.title(),
                    detail: calculate(&t.calls),
                }
            })
            .collect::<Vec<_>>();
        self.detail = Some(Detail {
            row: index,
            detail: calculate(&row.calls),
            grid: Grid::new(tasks.len()),
            tasks,
            tab: 0,
            task: None,
        });
    }

    pub(super) fn details(&mut self, ui: &mut Ui<'_>) {
        let Some(view) = self.detail.as_mut() else {
            return;
        };
        let row = &self.summary.rows[view.row];
        let s = &self.report.sessions[row.session];
        let task = view.task.map(|i| &view.tasks[i]);
        let data = task.map_or(&view.detail, |t| &t.detail);
        let total = data.total;
        let u = total.usage;
        let mut back = false;
        let mut parent = None;
        let mut open = None;
        ui.row().w_fill().gap(12).items_center().children(|ui| {
            back = ui
                .button(if task.is_some() {
                    "返回会话"
                } else {
                    "返回列表"
                })
                .outline()
                .icon(Icon::ArrowLeft)
                .tooltip("Esc")
                .clicked();
            let title = task.map_or(&row.title, |t| &t.title);
            ui.text(title)
                .font_bold()
                .text_size(20)
                .w_fill()
                .truncate()
                .tooltip(title);
            if task.is_none()
                && let Some(a) = &s.agent
                && !a.parent.is_empty()
                && let Some(index) = self
                    .summary
                    .rows
                    .iter()
                    .position(|r| self.report.sessions[r.session].id == a.parent)
                && ui.button("打开父会话").outline().clicked()
            {
                parent = Some(index);
            }
        });
        ui.container(card().w_fill().p(16).gap(13)).children(|ui| {
            ui.row().w_fill().items_center().gap(18).children(|ui| {
                ui.text(cost_label(&self.prices.currency_symbol, &total))
                    .text_color(BLUE)
                    .text_size(23)
                    .font_bold()
                    .tooltip(format!(
                        "{} {} · 未定价 {} Tokens",
                        self.prices.currency,
                        total.cost().normalize(),
                        num(total.unpriced)
                    ));
                for (label, value, tip) in [
                    (
                        "调用",
                        num(total.calls as u64),
                        format!("共 {} 次 API 调用", total.calls),
                    ),
                    (
                        "非缓存输入",
                        num(u.uncached()),
                        "全部输入减去缓存输入".into(),
                    ),
                    ("缓存输入", num(u.cached), cache_tip(&data.ceiling)),
                    ("输出", num(u.output), output_tip(u)),
                    ("缓存命中率", u.hit_label(), cache_tip(&data.ceiling)),
                ] {
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.text(label).text_size(12).muted();
                        ui.text(value)
                            .w_fill()
                            .truncate()
                            .font_semibold()
                            .tooltip(tip);
                    });
                }
            });
            if let Some(t) = task {
                let turn = &s.turns[t.index];
                ui.text(format!(
                    "第 {} 轮  ·  {}  ·  {} 至 {}  ·  耗时 {}  ·  合并 {} 个内部轮次",
                    t.index + 1,
                    turn.outcome.label(),
                    display_time(turn.start),
                    display_time(turn.end),
                    turn.duration(),
                    turn.absorbed
                ))
                .muted()
                .text_size(13)
                .w_fill();
            } else {
                ui.text(format!(
                    "{}  ·  {} 至 {}  ·  {} 轮任务  ·  {}",
                    s.workspace(),
                    display_time(row.start),
                    display_time(row.end),
                    row.turns.len(),
                    row.models
                ))
                .muted()
                .text_size(13)
                .w_fill()
                .truncate()
                .tooltip(&row.models);
            }
            if total.unpriced > 0 {
                ui.text(format!(
                    "{} Tokens 未定价，金额仅含已定价部分。",
                    num(total.unpriced)
                ))
                .text_color(AMBER)
                .text_sm();
            }
        });
        ui.tabs(
            &mut view.tab,
            &[
                (
                    0,
                    if task.is_some() {
                        "任务内容"
                    } else {
                        "任务轮次"
                    },
                ),
                (1, "费用构成"),
                (2, "按模型拆分"),
                (3, "会话信息"),
            ],
        )
        .aria_label("明细视图");
        ui.key((view.row, view.task, view.tab), |ui| match view.tab {
            0 => {
                if let Some(t) = task {
                    messages(ui, &s.turns[t.index]);
                } else {
                    open = tasks(
                        ui,
                        s,
                        &view.tasks,
                        &mut view.grid,
                        &self.prices.currency_symbol,
                    );
                }
            }
            1 => cost_details(ui, data, &self.prices),
            2 => models(ui, data, &self.prices.currency_symbol),
            _ => metadata(ui, s, task.map(|t| &s.turns[t.index])),
        });
        if let Some(i) = open {
            view.task = Some(i);
            view.tab = 0;
        }
        if back && !view.back() {
            self.detail = None;
        }
        if let Some(i) = parent {
            self.open_session(i);
        }
    }
}

fn tasks(
    ui: &mut Ui<'_>,
    s: &Session,
    tasks: &[Task],
    grid: &mut Grid,
    symbol: &str,
) -> Option<usize> {
    let narrow = ui.window_size().0 < 1310.;
    let stacked = ui.window_size().0 < 1075.;
    let mut open = None;
    let mut cols = vec![
        TableColumn::new("任务 / 状态").w_fill().sortable(),
        TableColumn::new("开始 / 完成")
            .w(if narrow { 110 } else { 135 })
            .sortable(),
        column("耗时", 82),
        column("非缓存输入", if narrow { 92 } else { 104 }),
        column("缓存输入", if narrow { 86 } else { 102 }),
        column("输出", if narrow { 74 } else { 86 }),
        column("命中率", 78),
        column("估算费用", 105),
    ];
    if !narrow {
        cols.push(TableColumn::new("模型").w(122).sortable());
    }
    if stacked {
        cols.splice(3..5, [column("输入 / 命中", 98)]);
        cols.remove(5);
    }
    grid.columns(cols.len());
    ui.container(card().fill().pt(10).gap(9)).children(|ui| {
        if tasks.is_empty() {
            ui.column().fill().center().children(|ui| {
                ui.text("没有识别到任务轮次").muted();
            });
            return;
        }
        ui.row()
            .w_fill()
            .px(15)
            .gap(10)
            .items_center()
            .children(|ui| {
                ui.text("双击任务可查看提问、补充消息和完整回复")
                    .muted()
                    .text_size(13);
                ui.spacer();
                if ui
                    .button("打开任务")
                    .small()
                    .outline()
                    .disabled(grid.selected.is_none())
                    .clicked()
                {
                    open = grid.current();
                }
            });
        let response = ui
            .table(&cols, tasks.len())
            .row_height(58)
            .h_fill()
            .selected(&mut grid.selected)
            .sort(&mut grid.sort)
            .show(|row, i| {
                let task = &tasks[grid.order[i]];
                let t = &s.turns[task.index];
                let total = task.detail.total;
                let u = total.usage;
                let models = task
                    .detail
                    .models
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("; ");
                row.cell(|ui| {
                    ui.column().w_fill().gap(3).children(|ui| {
                        let tip = t
                            .prompts
                            .iter()
                            .chain(t.messages.iter().map(|m| &m.text))
                            .chain(std::iter::once(&t.reply))
                            .filter(|s| !s.is_empty())
                            .take(5)
                            .map(|s| short(s, 180))
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.text(&task.title)
                            .truncate()
                            .w_fill()
                            .font_medium()
                            .text_size(13)
                            .tooltip(tip);
                        let more = t.prompts.len().saturating_sub(1);
                        let suffix = if more > 0 {
                            format!(" · +{more} 条补充")
                        } else {
                            String::new()
                        };
                        ui.text(format!(
                            "#{} · {}{suffix}",
                            task.index + 1,
                            t.outcome.label()
                        ))
                        .w_fill()
                        .truncate()
                        .text_size(12)
                        .text_color(if t.outcome == Outcome::Completed {
                            MINT
                        } else {
                            AMBER
                        })
                        .tooltip(format!("{models}\n合并 {} 个内部轮次", t.absorbed));
                    });
                });
                row.cell(|ui| {
                    ui.column().gap(2).children(|ui| {
                        ui.text(display_time(t.start)).text_size(12);
                        ui.text(display_time(t.end)).muted().text_size(12);
                    });
                });
                row.text(t.duration()).text_size(13);
                if stacked {
                    row.cell(|ui| {
                        ui.column().w_fill().gap(2).children(|ui| {
                            ui.text(num(u.input))
                                .text_align(Align::End)
                                .w_fill()
                                .text_size(13)
                                .tooltip(format!(
                                    "非缓存输入 {} · 缓存输入 {}",
                                    num(u.uncached()),
                                    num(u.cached)
                                ));
                            ui.text(u.hit_label())
                                .text_align(Align::End)
                                .w_fill()
                                .text_size(12)
                                .text_color(MINT)
                                .tooltip(cache_tip(&task.detail.ceiling));
                        });
                    });
                } else {
                    row.text(num(u.uncached())).text_size(13);
                    row.text(num(u.cached)).text_size(13);
                }
                row.text(num(u.output)).text_size(13).tooltip(output_tip(u));
                if !stacked {
                    row.text(u.hit_label())
                        .text_size(13)
                        .tooltip(cache_tip(&task.detail.ceiling));
                }
                cost_cell(row, &total, symbol);
                if !narrow {
                    row.text(&models).text_size(13).truncate().tooltip(&models);
                }
            });
        open = open.or_else(|| {
            grid.update(response, |col, a, b| {
                let (a, b) = (&tasks[a], &tasks[b]);
                let (x, y) = (&s.turns[a.index], &s.turns[b.index]);
                let (p, q) = (a.detail.total, b.detail.total);
                let col = match (stacked, col) {
                    (true, 3) => return p.usage.input.cmp(&q.usage.input),
                    (true, 4) => 5,
                    (true, 5) => 7,
                    _ => col,
                };
                match col {
                    0 => a.title.cmp(&b.title),
                    1 => x.start.cmp(&y.start),
                    2 => x.elapsed_ms().cmp(&y.elapsed_ms()),
                    3 => p.usage.uncached().cmp(&q.usage.uncached()),
                    4 => p.usage.cached.cmp(&q.usage.cached),
                    5 => p.usage.output.cmp(&q.usage.output),
                    6 => p.usage.hit_rate().total_cmp(&q.usage.hit_rate()),
                    7 => p.cost().cmp(&q.cost()),
                    _ => a.detail.models.keys().cmp(b.detail.models.keys()),
                }
            })
        });
    });
    open
}

fn copy(ui: &mut Ui<'_>, text: &str) {
    if ui
        .button("复制")
        .small()
        .ghost()
        .icon(Icon::Copy)
        .tooltip("复制完整文本")
        .clicked()
    {
        ui.copy_text(text);
        ui.toast("已复制").success();
    }
}

fn messages(ui: &mut Ui<'_>, t: &Turn) {
    ui.scroll().fill().gap(13).children(|ui| {
        let mut block = |label: &str, text: &str, color| {
            ui.container(card().w_fill().p(18).gap(9)).children(|ui| {
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text(label).font_semibold().text_color(color);
                    ui.spacer();
                    copy(ui, text);
                });
                ui.text(text).w_fill().line_height(23).selectable();
            });
        };
        for (i, prompt) in t.prompts.iter().enumerate() {
            block(
                if i == 0 {
                    "用户提问"
                } else {
                    "补充消息"
                },
                prompt,
                BLUE,
            );
        }
        for msg in &t.messages {
            block(
                &format!(
                    "{} · {}",
                    if msg.starts {
                        "委派任务"
                    } else {
                        "智能体消息"
                    },
                    msg.author
                ),
                &msg.text,
                PURPLE,
            );
        }
        if t.reply.is_empty() {
            ui.text("日志中暂无最终回复").muted();
        } else {
            block("最终回复", &t.reply, MINT);
        }
    });
}

fn metadata(ui: &mut Ui<'_>, s: &Session, t: Option<&Turn>) {
    ui.scroll().fill().children(|ui| {
        ui.container(card().w_fill().p(20).gap(13)).children(|ui| {
            let mut field = |key: &str, value: &str| {
                if value.is_empty() {
                    return;
                }
                ui.row().w_fill().items_center().gap(15).children(|ui| {
                    ui.text(key).w(102).muted();
                    ui.text(value).w_fill().selectable();
                    copy(ui, value);
                });
            };
            field("会话 ID", &s.id);
            field("工作目录", &s.cwd);
            field("日志文件", &s.path.to_string_lossy());
            field("来源", &s.source);
            field("创建时间", &display_time(s.created));
            field(
                "会话类型",
                if s.agent.is_some() {
                    "子智能体"
                } else {
                    "主会话"
                },
            );
            if let Some(a) = &s.agent {
                field("父会话 ID", &a.parent);
                field("智能体名称", &a.name);
                field("智能体路径", &a.path);
                field("智能体角色", &a.role);
                if let Some(depth) = a.depth {
                    field("层级", &depth.to_string());
                }
            }
            if let Some(t) = t {
                field("任务 ID", &t.id);
                field("父轮次 ID", &t.parent);
            }
            for error in &s.errors {
                field("解析异常", error);
            }
        });
    });
}

fn cost_details(ui: &mut Ui<'_>, data: &Breakdown, prices: &Prices) {
    let sym = &prices.currency_symbol;
    let total = data.total;
    let costs = total.parts.map(|v| v.to_f64().unwrap_or_default());
    let sum = costs.iter().sum::<f64>();
    ui.scroll().fill().gap(14).children(|ui| {
        ui.container(card().flex_row().w_fill().p(22).gap(26).items_center())
            .children(|ui| {
                charts::ring(ui, 166., costs, &cost_label(sym, &total), "估算费用");
                ui.column().w_fill().gap(14).children(|ui| {
                    for i in [0, 1, 2] {
                        ui.row().w_fill().items_center().gap(9).children(|ui| {
                            charts::dot(ui, i);
                            ui.text(PARTS[i]).w(100);
                            ui.spacer();
                            ui.text(format!("{sym}{}", total.parts[i].normalize()))
                                .font_semibold()
                                .selectable();
                            let pct = if sum > 0. { costs[i] * 100. / sum } else { 0. };
                            ui.text(format!("{pct:.1}%"))
                                .w(70)
                                .text_align(Align::End)
                                .muted();
                        });
                    }
                });
            });
        for (name, t) in &data.models {
            ui.container(card().w_fill().p(17).gap(12)).children(|ui| {
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text(name).font_bold();
                    ui.spacer();
                    ui.text(format!("{} / 百万 Tokens", prices.currency))
                        .text_sm()
                        .muted();
                });
                let rates = prices
                    .find(name)
                    .map(|p| [p.input, p.cached_input, p.output]);
                let u = t.usage;
                for (i, n) in [u.uncached(), u.cached, u.output].into_iter().enumerate() {
                    ui.row().w_fill().items_center().gap(11).children(|ui| {
                        ui.text(PARTS[i]).w(112);
                        ui.text(format!("{} Tokens", num(n))).w_fill().muted();
                        if let Some(rates) = rates {
                            ui.text(format!("× {sym}{} / 1M", rates[i]))
                                .w_fill()
                                .muted();
                            ui.text(format!("{sym}{}", t.parts[i].normalize()))
                                .font_semibold()
                                .selectable();
                        } else {
                            ui.text("未定价").text_color(AMBER);
                        }
                    });
                }
            });
        }
    });
}

fn models(ui: &mut Ui<'_>, data: &Breakdown, symbol: &str) {
    let mut cols = vec![TableColumn::new("模型").w_fill()];
    for (title, width) in [
        ("非缓存输入", 101),
        ("缓存输入", 101),
        ("输出", 89),
        ("命中率", 80),
        ("调用", 67),
        ("估算费用", 113),
    ] {
        cols.push(TableColumn::new(title).align(Align::End).w(width));
    }
    let items: Vec<_> = data.models.iter().collect();
    ui.container(card().fill()).children(|ui| {
        ui.table(&cols, items.len())
            .row_height(48)
            .h_fill()
            .show(|row, i| {
                let (name, t) = items[i];
                let u = t.usage;
                row.text(name).truncate().tooltip(name);
                row.text(num(u.uncached()));
                row.text(num(u.cached));
                row.text(num(u.output)).tooltip(output_tip(u));
                row.text(u.hit_label());
                row.text(t.calls);
                cost_cell(row, t, symbol);
            });
    });
}
