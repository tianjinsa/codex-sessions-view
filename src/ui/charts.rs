use super::*;
use cpui::{
    ColorStop, CursorIcon, Font, Gradient, GradientShape, Painter, Path, Rect, Sizing, StrokeStyle,
};
use std::f32::consts::{FRAC_PI_2, TAU};

fn centered(p: &mut Painter<'_>, x: f32, y: f32, font: Font, s: &str, color: Color) {
    let width = p.measure(font, s);
    p.text(font, ((x - width * 0.5).round(), y), s, color);
}

pub(super) fn ring(ui: &mut Ui<'_>, size: f32, values: [f64; 3], label: &str, caption: &str) {
    let sum = values.iter().sum::<f64>();
    ui.canvas(size, size)
        .aria_label(format!("{caption} {label}"))
        .paint(|p| {
            let center = (size / 2., size / 2.);
            let width = size * 0.126;
            let radius = (size - width) / 2. - 2.;
            if sum <= 0. {
                p.circle(center, radius, width, LINE);
            } else {
                let mut angle = -FRAC_PI_2;
                for i in [1, 0, 2] {
                    let sweep = TAU * (values[i] / sum) as f32;
                    if sweep <= 0. {
                        continue;
                    }
                    let gap = if sweep >= TAU {
                        0.
                    } else {
                        (1.45 / radius).min(sweep * 0.15)
                    };
                    let mut path = Path::new();
                    path.arc(center, radius, angle + gap, angle + sweep - gap);
                    p.stroke_path(&path, StrokeStyle::new(width), COLORS[i]);
                    angle += sweep;
                }
            }
            let mut fs = (size * 0.145).min(23.);
            while fs > 9. && p.measure(Font::ui(fs).bold(), label) > size * 0.65 {
                fs -= 1.;
            }
            centered(
                p,
                center.0,
                center.1 - fs * 0.95,
                Font::ui(fs).bold(),
                label,
                INK,
            );
            centered(p, center.0, center.1 + 4., Font::ui(11.5), caption, MUTED);
        });
}

pub(super) fn dot(ui: &mut Ui<'_>, i: usize) {
    ui.column().w(9).h(9).rounded(5).bg(COLORS[i]);
}

fn composition(ui: &mut Ui<'_>, usage: Usage, narrow: bool) {
    let sizes = [usage.uncached(), usage.cached, usage.output];
    let side = if narrow { 116. } else { 150. };
    ui.container(
        card()
            .w(if narrow { 284 } else { 351 })
            .h_fill()
            .px(16)
            .py(14)
            .gap(8),
    )
    .children(|ui| {
        ui.text("Token 构成").font_bold().text_size(17);
        ui.row()
            .fill()
            .items_center()
            .gap(if narrow { 10 } else { 20 })
            .children(|ui| {
                ring(
                    ui,
                    side,
                    sizes.map(|n| n as f64),
                    &compact(usage.total()),
                    "总量",
                );
                ui.column().w_fill().gap(10).children(|ui| {
                    for i in [1, 0, 2] {
                        ui.column().w_fill().gap(2).children(|ui| {
                            ui.row().items_center().gap(7).children(|ui| {
                                dot(ui, i);
                                ui.text(PARTS[i]).text_size(12).muted();
                            });
                            ui.text(num(sizes[i]))
                                .font_semibold()
                                .tabular_nums(true)
                                .text_size(14);
                        });
                    }
                });
            });
        ui.separator();
        ui.row().w_fill().items_center().children(|ui| {
            ui.text("输出中思考占比").text_size(12).muted();
            ui.spacer();
            ui.text(format!(
                "{}（{:.1}%）",
                num(usage.reasoning),
                usage.reasoning_rate() * 100.
            ))
            .text_size(12)
            .text_color(MUTED)
            .tooltip(output_tip(usage));
        });
    });
}

fn metric_value(t: &Totals, metric: usize) -> f64 {
    match metric {
        1 => t.usage.total() as f64,
        2 => t.calls as f64,
        _ => t.cost().to_f64().unwrap_or_default(),
    }
}

fn trend(
    ui: &mut Ui<'_>,
    summary: &Summary,
    metric: &mut usize,
    symbol: &str,
) -> Option<NaiveDate> {
    let mut points: Vec<_> = summary.days.iter().rev().take(14).collect();
    points.reverse();
    let mut clicked = None;
    ui.container(card().fill().p(16).gap(12)).children(|ui| {
        ui.row().w_fill().items_center().gap(10).children(|ui| {
            ui.text("每日趋势").font_bold().text_size(17);
            if ui.window_size().0 >= 1000. {
                ui.text("近 14 个活跃日").text_size(12).muted();
            }
            ui.spacer();
            ui.segmented(metric)
                .small()
                .aria_label("趋势指标")
                .children(|group| {
                    group.item(0, "费用");
                    group.item(1, "Tokens");
                    group.item(2, "调用");
                });
        });
        if points.is_empty() {
            ui.column().fill().center().children(|ui| {
                ui.text("所选范围内暂无用量").muted();
            });
            return;
        }
        let max = points
            .iter()
            .map(|(_, t)| metric_value(t, *metric))
            .fold(0.0_f64, f64::max);
        let pointer = ui.pointer();
        let mut hover = None;
        let response = ui
            .canvas(Sizing::FILL, Sizing::FILL)
            .track_pointer()
            .aria_label("每日趋势，点击柱形查看当日会话")
            .paint(|p| {
                let (w, h) = p.size();
                let base = h - 25.;
                let step = w / points.len() as f32;
                let width = (step * 0.53).min(53.);
                for y in 0..=4 {
                    let level = base - (base - 24.) * y as f32 / 4.;
                    if y == 0 {
                        p.line((0., level), (w, level), 1., LINE);
                    } else {
                        for x in (0..w as usize).step_by(8) {
                            p.line((x as f32, level), (x as f32 + 4., level), 1., LINE);
                        }
                    }
                }
                let hit = p.response();
                if let Some((x, _)) = pointer
                    && hit.hovered()
                {
                    hover = Some((((x - hit.rect().x) / step) as usize).min(points.len() - 1));
                }
                for (i, (day, t)) in points.iter().enumerate() {
                    let n = metric_value(t, *metric);
                    let x = (i as f32 + 0.5) * step;
                    let height = if max > 0. && n > 0. {
                        ((n / max) as f32 * (base - 25.)).max(3.)
                    } else {
                        1.
                    };
                    let top = base - height;
                    let highlight = hover.map_or(n == max && n > 0., |hit| hit == i);
                    let (a, b) = if highlight {
                        (BLUE, Color::hex(0x7385ff))
                    } else {
                        (Color::hex(0x7a8afe), Color::hex(0xb6c7ff))
                    };
                    p.fill_gradient(
                        Rect::new(x - width / 2., top, width, height),
                        5_f32.min(height / 2.),
                        GradientShape::Linear(180.),
                        &[ColorStop::new(a, 0.), ColorStop::new(b, 1.)],
                    );
                    let label = if *metric == 0 {
                        if n == 0. {
                            "0".to_owned()
                        } else if n < 0.001 {
                            "<.001".to_owned()
                        } else if n >= 1000. {
                            format!("{symbol}{}", compact(n as u64))
                        } else if step >= 50. {
                            format!("{symbol}{n:.3}")
                        } else {
                            format!("{n:.2}")
                        }
                    } else {
                        compact(n as u64)
                    };
                    let font = Font::ui(if step > 48. { 11.5 } else { 10.5 }).bold();
                    if p.measure(font, &label) < step - 1. || highlight {
                        centered(
                            p,
                            x,
                            top - 20.,
                            font,
                            &label,
                            if highlight { BLUE } else { INK },
                        );
                    }
                    if step >= 33. || i % 2 == 0 {
                        centered(
                            p,
                            x,
                            base + 7.,
                            Font::ui(11.),
                            &day.format("%m-%d").to_string(),
                            MUTED,
                        );
                    }
                }
            });
        if let Some(i) = hover {
            let (day, t) = points[i];
            ui.set_cursor(CursorIcon::Pointer);
            ui.tooltip(
                &response,
                format!(
                    "{day}\n估算费用 {symbol}{}\n{} Tokens · {} 次调用\n点击查看当日会话",
                    t.cost().normalize(),
                    num(t.usage.total()),
                    t.calls
                ),
            );
            if response.clicked() {
                clicked = Some(*day);
            }
        }
    });
    clicked
}

fn metrics(ui: &mut Ui<'_>, summary: &Summary, prices: &Prices, narrow: bool) {
    let total = summary.total;
    let u = total.usage;
    let n = summary.rows.len();
    let values = [
        (
            Icon::Wallet,
            "估算总支出",
            cost_label(&prices.currency_symbol, &total),
            format!("{}  ·  {n} 个会话", prices.currency),
            WHITE,
        ),
        (
            Icon::History,
            "API 调用",
            num(total.calls as u64),
            format!(
                "平均每个会话 {:.1} 次",
                total.calls as f64 / n.max(1) as f64
            ),
            BLUE,
        ),
        (
            Icon::Layers,
            "Token 总量",
            num(u.total()),
            format!("输入 {}  ·  输出 {}", compact(u.input), compact(u.output)),
            PURPLE,
        ),
        (
            Icon::Database,
            "缓存命中率",
            u.hit_label(),
            format!("已命中 {} Tokens", compact(u.cached)),
            MINT,
        ),
    ];
    ui.row()
        .w_fill()
        .h(116)
        .gap(if narrow { 9 } else { 14 })
        .children(|ui| {
            for (i, (icon, name, value, subtitle, color)) in values.into_iter().enumerate() {
                let panel = if i == 0 {
                    Style::column().rounded(13).bg_gradient(Gradient::linear(
                        115.,
                        Color::hex(0x3f53db),
                        Color::hex(0x665df4),
                    ))
                } else {
                    card()
                };
                let (_, r) = ui
                    .container(
                        panel
                            .fill()
                            .px(if narrow { 12 } else { 17 })
                            .py(13)
                            .justify_between(),
                    )
                    .children_with_response(|ui| {
                        if i == 0 {
                            ui.column()
                                .absolute()
                                .inset(0)
                                .overflow_hidden()
                                .rounded(13)
                                .children(|ui| {
                                    ui.canvas(Sizing::FILL, Sizing::FILL)
                                        .pointer_events_none()
                                        .paint(|p| {
                                            let (w, h) = p.size();
                                            for line in 0..11 {
                                                let offset = line as f32 * 4.2;
                                                let mut curve = Path::new();
                                                curve.move_to(0.36 * w + offset, h + 5.).cubic_to(
                                                    0.63 * w + offset * 0.5,
                                                    0.47 * h + offset,
                                                    0.87 * w,
                                                    1.04 * h + offset,
                                                    w + 4.,
                                                    0.20 * h + offset,
                                                );
                                                p.stroke_path(
                                                    &curve,
                                                    StrokeStyle::new(0.9),
                                                    WHITE.alpha(0.18),
                                                );
                                            }
                                        });
                                });
                        }
                        ui.row().items_center().gap(8).children(|ui| {
                            let bg = if i == 0 {
                                WHITE.alpha(0.17)
                            } else {
                                color.alpha(0.1)
                            };
                            ui.column()
                                .w(25)
                                .h(25)
                                .center()
                                .rounded(7)
                                .bg(bg)
                                .children(|ui| {
                                    ui.icon(icon).text_color(color).size(16);
                                });
                            ui.text(name).text_size(13).text_color(if i == 0 {
                                WHITE
                            } else {
                                MUTED
                            });
                        });
                        let size = if narrow && value.chars().count() > 10 {
                            19
                        } else if narrow {
                            22
                        } else if value.chars().count() > 12 {
                            21
                        } else {
                            27
                        };
                        ui.text(&value)
                            .font_bold()
                            .text_size(size)
                            .text_color(if i == 0 { WHITE } else { INK })
                            .w_fill()
                            .truncate();
                        ui.text(subtitle)
                            .text_size(12)
                            .text_color(if i == 0 { Color::hex(0xe0e6ff) } else { MUTED })
                            .w_fill()
                            .truncate();
                    });
                if r.hovered() {
                    let tip = match i {
                        0 => format!(
                            "已定价 {}{} · {} Tokens 未定价",
                            prices.currency_symbol,
                            total.cost().normalize(),
                            num(total.unpriced)
                        ),
                        2 => output_tip(u),
                        3 => cache_tip(&summary.ceiling),
                        _ => format!("共 {value} 次 API 调用"),
                    };
                    ui.tooltip(&r, tip);
                }
            }
        });
}

impl Ledger {
    pub(super) fn overview(&mut self, ui: &mut Ui<'_>) {
        let narrow = ui.window_size().0 < 1180.;
        let mut day = None;
        let mut open = None;
        let mut all = false;
        ui.scroll().fill().gap(14).children(|ui| {
            metrics(ui, &self.summary, &self.prices, narrow);
            ui.row().w_fill().h(246).gap(14).children(|ui| {
                day = trend(
                    ui,
                    &self.summary,
                    &mut self.metric,
                    &self.prices.currency_symbol,
                );
                composition(ui, self.summary.total.usage, narrow);
            });
            ui.container(card().w_fill().pt(8).pb(3).gap(4))
                .children(|ui| {
                    ui.row().w_fill().px(16).items_center().children(|ui| {
                        ui.text("最近会话").font_bold().text_size(17);
                        ui.spacer();
                        all = ui
                            .button("查看全部")
                            .link()
                            .icon_end(Icon::ArrowRight)
                            .clicked();
                    });
                    open = tables::recent(ui, self);
                });
        });
        if all {
            self.visit(Page::Sessions);
        }
        if let Some(day) = day {
            self.filters.day(day);
            self.visit(Page::Sessions);
            self.apply();
        }
        if let Some(index) = open {
            self.open_session(index);
        }
    }
}
