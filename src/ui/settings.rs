use super::*;
use codex_sessions_view::{
    prices::{Price, amount, check_name},
    scan::{default_root, expand},
};
use std::path::Path;

#[derive(Default)]
pub(super) struct Editor {
    original: Option<String>,
    name: String,
    rates: [String; 3],
    note: String,
    currency: String,
    symbol: String,
    error: Option<String>,
}

impl Editor {
    pub fn new(prices: &Prices) -> Self {
        let mut editor = Self {
            currency: prices.currency.clone(),
            symbol: prices.currency_symbol.clone(),
            ..Default::default()
        };
        if let Some((name, price)) = prices.models.first_key_value() {
            editor.select(name, Some(price));
        }
        editor
    }
    fn select(&mut self, name: &str, price: Option<&Price>) {
        self.original = price.map(|_| name.into());
        self.name = name.into();
        self.rates = price
            .map(|p| [p.input, p.cached_input, p.output].map(|v| v.to_string()))
            .unwrap_or_default();
        self.note = price.map(|p| p.note.clone()).unwrap_or_default();
        self.error = None;
    }
    fn candidate(&self, prices: &Prices) -> Result<Prices, String> {
        let mut next = prices.clone();
        let name = self.name.trim();
        check_name(name)?;
        if self.original.as_deref() != Some(name) && prices.models.contains_key(name) {
            return Err("模型名已存在，请在左侧选择后编辑".into());
        }
        let get = |i: usize| amount(&self.rates[i]).map_err(|e| format!("{} · {e}", PARTS[i]));
        let p = Price {
            input: get(0)?,
            cached_input: get(1)?,
            output: get(2)?,
            note: self.note.clone(),
        };
        if self.symbol.trim().is_empty() || self.currency.trim().is_empty() {
            return Err("请填写货币和货币符号".into());
        }
        if let Some(old) = &self.original {
            next.models.remove(old);
        }
        next.currency = self.currency.trim().into();
        next.currency_symbol = self.symbol.trim().into();
        next.models.insert(name.into(), p);
        Ok(next)
    }
}

fn input(ui: &mut Ui<'_>, label: &str, value: &mut String, hint: &str) {
    ui.column().w_fill().gap(6).children(|ui| {
        ui.text(label).text_size(13).font_medium();
        ui.text_input(value)
            .w_fill()
            .aria_label(label)
            .placeholder(hint);
    });
}

impl Ledger {
    fn install(&mut self, prices: Prices) {
        self.editor = Editor::new(&prices);
        self.config_error = None;
        self.prices = prices;
        self.apply();
    }

    pub(super) fn settings(&mut self, ui: &mut Ui<'_>) {
        let mut reload = false;
        let mut save = false;
        let locked = self.config_error.is_some() && self.config.exists();
        ui.row().w_fill().items_center().gap(12).children(|ui| {
            ui.icon(Icon::FileJson).text_color(MUTED);
            ui.text(self.config.display())
                .w_fill()
                .truncate()
                .muted()
                .tooltip(self.config.display())
                .selectable();
            reload = ui
                .button("重新读取")
                .outline()
                .icon(Icon::Refresh)
                .clicked();
        });
        if let Some(error) = &self.config_error {
            ui.text(error).text_color(AMBER).w_fill().selectable();
            if locked {
                ui.text("请修正配置后重新读取。为保护原有数据，当前禁止覆盖该文件。")
                    .text_color(AMBER);
            }
        }
        let edit = &mut self.editor;
        ui.row().fill().items_start().gap(16).children(|ui| {
            ui.container(
                card()
                    .w(if ui.window_size().0 < 1100. { 225 } else { 302 })
                    .h_fill()
                    .p(13)
                    .gap(10),
            )
            .children(|ui| {
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text("模型列表").font_bold();
                    ui.spacer();
                    if ui
                        .button("新增")
                        .small()
                        .outline()
                        .icon(Icon::Plus)
                        .clicked()
                    {
                        edit.select("", None);
                    }
                });
                ui.scroll().fill().gap(3).children(|ui| {
                    let mut selected = edit.original.clone();
                    for (name, p) in &self.prices.models {
                        if ui
                            .sidebar_item(&mut selected, Some(name.clone()), name)
                            .icon(Icon::Layers)
                            .clicked()
                        {
                            edit.select(name, Some(p));
                        }
                    }
                    let missing = self
                        .options
                        .iter()
                        .skip(1)
                        .filter(|(m, _)| self.prices.find(m).is_none());
                    for (i, (name, _)) in missing.enumerate() {
                        if i == 0 {
                            ui.sidebar_label("未定价模型");
                        }
                        if ui
                            .button(name)
                            .ghost()
                            .icon(Icon::Plus)
                            .tooltip("为该模型添加价格")
                            .clicked()
                        {
                            edit.select(name, None);
                        }
                    }
                });
            });
            ui.scroll().fill().children(|ui| {
                ui.container(card().w_fill().p(22).gap(17)).children(|ui| {
                    ui.text(if edit.original.is_some() {
                        "编辑模型价格"
                    } else {
                        "添加模型价格"
                    })
                    .text_size(18)
                    .font_bold();
                    ui.text(
                        "按每 100 万 Tokens 计价。模型名优先精确匹配，也可用末尾的 * 匹配前缀。",
                    )
                    .w_fill()
                    .muted()
                    .text_size(13);
                    input(ui, "模型名称", &mut edit.name, "例如 gpt-5-*");
                    ui.row().w_fill().gap(12).items_start().children(|ui| {
                        for (label, rate) in PARTS.iter().zip(&mut edit.rates) {
                            input(ui, label, rate, "0.00");
                        }
                    });
                    input(ui, "备注", &mut edit.note, "可选");
                    ui.separator();
                    ui.row().w_fill().gap(12).items_start().children(|ui| {
                        input(ui, "全局货币", &mut edit.currency, "USD");
                        input(ui, "货币符号", &mut edit.symbol, "$");
                    });
                    ui.text("修改货币只更改显示单位，不会自动换算单价。")
                        .muted()
                        .text_size(12);
                    if let Some(error) = &edit.error {
                        ui.text(error).text_color(AMBER).w_fill();
                    }
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        if edit.original.is_some()
                            && ui
                                .button("删除")
                                .ghost()
                                .icon(Icon::Trash)
                                .disabled(locked)
                                .clicked()
                        {
                            ui.open_dialog("delete");
                        }
                        ui.spacer();
                        if ui.button("还原").outline().clicked() {
                            let name = edit.original.clone().unwrap_or_default();
                            *edit = Editor::new(&self.prices);
                            edit.select(&name, self.prices.models.get(&name));
                        }
                        save = ui
                            .button("保存并重算")
                            .primary()
                            .icon(Icon::Save)
                            .disabled(locked)
                            .clicked();
                    });
                });
            });
        });
        let remove = ui
            .alert_dialog(
                "delete",
                format!(
                    "删除模型「{}」？",
                    edit.original.as_deref().unwrap_or_default()
                ),
            )
            .description("该规则将从价格配置中移除，相关调用会重新计价。")
            .cancel("取消")
            .confirm("删除")
            .danger()
            .confirmed();
        if reload {
            match Prices::load(&self.config) {
                Ok(prices) => {
                    self.install(prices);
                    ui.toast("已重新读取价格").success();
                }
                Err(error) => self.config_error = Some(error),
            }
        } else if (save || remove) && !locked {
            let result = if remove {
                let mut next = self.prices.clone();
                if let Some(name) = &edit.original {
                    next.models.remove(name);
                }
                Ok(next)
            } else {
                edit.candidate(&self.prices)
            };
            match result.and_then(|p| {
                p.save(&self.config)?;
                Ok(p)
            }) {
                Ok(prices) => {
                    let name = edit.name.trim().to_owned();
                    self.install(prices);
                    if !remove {
                        self.editor.select(&name, self.prices.models.get(&name));
                    }
                    ui.toast("价格已保存，已重新计算费用").success();
                }
                Err(e) => self.editor.error = Some(e),
            }
        }
    }

    pub(super) fn source(&mut self, ui: &mut Ui<'_>) {
        ui.container(card().w_fill().p(19).gap(13)).children(|ui| {
            ui.text("会话目录或 JSONL 文件").font_semibold();
            let submitted = ui
                .text_input(&mut self.path_edit)
                .icon(Icon::Folder)
                .w_fill()
                .clearable()
                .aria_label("会话路径")
                .submitted();
            ui.row().w_fill().items_center().gap(9).children(|ui| {
                if ui
                    .button("选择目录")
                    .outline()
                    .icon(Icon::FolderOpen)
                    .tooltip("Ctrl+O")
                    .clicked()
                {
                    choose(ui, false);
                }
                if ui
                    .button("选择文件")
                    .outline()
                    .icon(Icon::FileJson)
                    .tooltip("Ctrl+Shift+O")
                    .clicked()
                {
                    choose(ui, true);
                }
                if ui.button("默认路径").ghost().clicked() {
                    self.path_edit = default_root().to_string_lossy().into_owned();
                }
                ui.spacer();
                if self.job.is_some() {
                    if ui.button("取消扫描").outline().clicked() {
                        self.job = None;
                    }
                } else if (ui
                    .button("开始扫描")
                    .primary()
                    .disabled(self.path_edit.trim().is_empty())
                    .clicked()
                    || submitted)
                    && !self.path_edit.trim().is_empty()
                {
                    self.scan(
                        ui,
                        expand(Path::new(self.path_edit.trim().trim_matches('"'))),
                    );
                }
            });
            if let Some(job) = &self.job {
                ui.text(format!("正在扫描 {} / {}", job.done, job.count))
                    .muted();
            } else if let Some(error) = &self.error {
                ui.text(error).text_color(AMBER).selectable().w_fill();
            } else {
                ui.text("也可将目录或文件拖入窗口。程序只读取本地日志。")
                    .muted()
                    .text_sm();
            }
        });
        ui.container(card().fill().p(19).gap(11)).children(|ui| {
            ui.heading("扫描详情");
            ui.text(self.path.display())
                .muted()
                .text_sm()
                .truncate()
                .w_fill()
                .selectable();
            ui.text(self.report.description()).w_fill();
            ui.text(format!(
                "已忽略 {} 次命令安全审查调用（codex-auto-review）",
                self.report.ignored_reviews
            ))
            .text_sm()
            .muted();
            ui.separator();
            ui.scroll().fill().gap(8).children(|ui| {
                if self.report.errors.is_empty() && self.report.skipped.is_empty() {
                    ui.text("没有跳过的文件或解析异常").text_color(MINT);
                }
                for error in &self.report.errors {
                    ui.text(error).w_fill().text_color(AMBER).selectable();
                }
                for item in &self.report.skipped {
                    ui.text(item).w_fill().muted().selectable();
                }
                for s in self.report.sessions.iter().filter(|s| s.records.is_empty()) {
                    ui.text(format!("{} · 暂无用量记录", s.path.display()))
                        .w_fill()
                        .muted()
                        .selectable();
                }
            });
        });
    }
}

pub(super) fn help(ui: &mut Ui<'_>) {
    const SECTIONS: [(Icon, &str, &[&str]); 4] = [
        (
            Icon::Wallet,
            "用量与估算费用",
            &[
                "估算费用 =（非缓存输入 × 输入单价 + 缓存输入 × 缓存单价 + 输出 × 输出单价）÷ 1,000,000",
                "思考 Tokens 已包含在输出中。缺少单价的用量会单独标记，星号表示只统计已定价部分。金额仅供估算，实际扣款以服务账单为准。",
                "先按响应 ID 去重，再配对新旧格式的同一次调用。仅有累计快照时，按相邻快照的差额统计。自动命令安全审查模型 codex-auto-review 不参与统计。",
            ],
        ),
        (
            Icon::Database,
            "缓存命中率",
            &[
                "缓存命中率 = 缓存输入 ÷ 全部输入。保守上限参考上一次输入，乐观上限还包括上一次输出。两者均以本次输入为限。",
                "第一次请求按实际命中估算。压缩后的首个请求只作为新基线。额外失效统计命中数比上一次减少的部分。",
            ],
        ),
        (
            Icon::MessageSquare,
            "会话与任务",
            &[
                "同一任务中的补充消息、工具续跑和自动压缩会合并。主会话从用户提问开始，子智能体按委派和执行边界划分。中断与未正常收尾的任务也会保留。",
                "日期按本地时间计算，日期和模型筛选逐次作用于 API 调用。双击统计行或点击趋势柱可查看相关会话。双击会话、任务可继续查看费用和完整内容。",
            ],
        ),
        (
            Icon::Terminal,
            "快捷键",
            &[
                "Ctrl+F    搜索会话          F5    重新扫描          Ctrl+,    模型价格设置",
                "Ctrl+O    选择目录          Ctrl+Shift+O    选择文件          Esc    返回上一级",
            ],
        ),
    ];
    ui.scroll().fill().gap(15).children(|ui| {
        for (icon, title, lines) in SECTIONS {
            ui.container(card().w_fill().p(21).gap(12)).children(|ui| {
                ui.row().items_center().gap(10).children(|ui| {
                    ui.icon(icon).text_color(BLUE);
                    ui.text(title).text_size(17).font_bold();
                });
                for line in lines {
                    ui.text(line).w_fill().line_height(23).selectable();
                }
            });
        }
    });
}
