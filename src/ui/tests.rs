use super::*;
use chrono::{Duration, TimeZone};
use cpui_test::{Harness, Role, Setup};
use std::fs;

const DEMO_PRICES: &str = "tests/fixtures/demo-prices.json";

fn demo() -> Ledger {
    let mut app = Ledger::new("sessions".into(), DEMO_PRICES.into());
    app.auto_scan = false;
    let mut report = Report::default();
    let date = Local
        .with_ymd_and_hms(2026, 12, 18, 16, 32, 0)
        .single()
        .unwrap();
    let prompts = [
        ("优化会话列表的筛选与排序功能", "ledger-desktop"),
        ("修复导出 CSV 时的编码问题", "report-tools"),
        ("为仪表盘补充回归测试", "client"),
        ("给数据看板添加日期范围选择器", "analytics-web"),
        ("更新模型定价和项目文档", "codex-tools"),
        ("核对缓存命中率的统计口径", "ledger-desktop"),
    ];
    for i in 0..48 {
        let (prompt, workspace) = prompts[i % prompts.len()];
        let agent = i % 9 == 2;
        let mut s = Session {
            id: format!("session-{i}"),
            cwd: format!("D:/work/{workspace}"),
            path: format!("sessions/demo-{i}.jsonl").into(),
            recognized: true,
            ..Default::default()
        };
        if agent {
            s.agent = Some(Agent {
                parent: "session-0".into(),
                name: "Atlas".into(),
                path: "/root/tests".into(),
                ..Default::default()
            });
            report.agents += 1;
        }
        let start = date - Duration::days((i / 3) as i64) - Duration::minutes((i % 3 * 112) as i64);
        s.created = Some(start);
        for j in 0..3 {
            let time = start + Duration::minutes(5 * j);
            let mut turn = Turn {
                id: format!("turn-{j}"),
                start: Some(time),
                end: Some(time + Duration::minutes(3)),
                prompts: vec![if j == 0 {
                    prompt.into()
                } else {
                    format!("第 {} 个任务\n请检查实现细节。", j + 1)
                }],
                reply: "已完成修改。\n\n测试结果\n    所有样例均已通过。".into(),
                outcome: Outcome::Completed,
                ..Default::default()
            };
            for k in 0..(9 + i * 27 % 40) {
                let input = 25_000 + (i * 51712 + k * 741) % 48690;
                let usage = Usage {
                    input: input as u64,
                    cached: (input * (69 + (i * 7 + k) % 27) / 100) as u64,
                    output: 900 + (i * 891 % 1207) as u64,
                    reasoning: 230,
                };
                turn.calls.push(s.records.len());
                s.records.push(Record {
                    time: time + Duration::seconds(k as i64 * 3),
                    model: [
                        "gpt-6.2-sol",
                        "gpt-6.1-sol",
                        "gpt-6-luna",
                        "gpt-6.2-astra",
                        "gpt-6.1-terra",
                    ][i % 5]
                        .into(),
                    line: s.records.len() + 1,
                    turn: turn.id.clone(),
                    response: format!("r-{j}-{k}"),
                    usage,
                    compacted: false,
                });
            }
            s.turns.push(turn);
        }
        report.sessions.push(s);
    }
    app.loaded(report);
    app.updated = "16:48:12".into();
    app
}

fn harness() -> Harness<Ledger> {
    Harness::with(
        Setup::new()
            .size(1340, 840)
            .fonts(cpui::FontSet::default())
            .theme(theme()),
        demo(),
    )
}

fn snapshot(h: &mut Harness<Ledger>, name: &str) {
    h.leave();
    h.frame();
    let im = h.snapshot();
    fs::create_dir_all("target").unwrap();
    let file = fs::File::create(format!("target/{name}.png")).unwrap();
    let mut encoder = png::Encoder::new(file, im.width, im.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut out = encoder.write_header().unwrap();
    let data: Vec<_> = im
        .pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    out.write_image_data(&data).unwrap();
}

#[test]
#[ignore = "Generates local screenshots from synthetic data"]
fn previews() {
    let mut h = harness();
    snapshot(&mut h, "overview");
    for (page, label) in [
        (Page::Sessions, "sessions"),
        (Page::Models, "models"),
        (Page::Days, "days"),
        (Page::Prices, "prices"),
        (Page::Source, "source"),
        (Page::Help, "help"),
    ] {
        h.app.visit(page);
        snapshot(&mut h, label);
    }
    h.app.visit(Page::Sessions);
    h.app.open_session(0);
    snapshot(&mut h, "detail");
    h.app.detail.as_mut().unwrap().tab = 1;
    snapshot(&mut h, "cost");
    h.app.detail.as_mut().unwrap().tab = 0;
    h.app.detail.as_mut().unwrap().task = Some(0);
    snapshot(&mut h, "task");
    h.resize(820, 550);
    h.app.detail.as_mut().unwrap().task = None;
    snapshot(&mut h, "detail-small");
    for (page, label) in [
        (Page::Home, "home-small"),
        (Page::Sessions, "sessions-small"),
        (Page::Days, "days-small"),
        (Page::Prices, "prices-small"),
    ] {
        h.app.visit(page);
        snapshot(&mut h, label);
    }
}

#[test]
fn navigation_and_filter() {
    let mut h = harness();
    h.click(Role::Link, "会话明细");
    assert_eq!(h.app.page, Page::Sessions);
    h.shortcut(Shortcut::command('f'));
    h.type_text("session-35");
    assert_eq!(h.app.summary.rows.len(), 1);
    h.click(Role::Button, "重置筛选");
    assert_eq!(h.app.summary.rows.len(), 48);
}

fn open_first(h: &mut Harness<Ledger>) {
    let at = h
        .all(Role::Row)
        .first()
        .expect("table has a visible row")
        .center();
    h.click_at(at);
    h.click_at(at);
    h.frame();
}

#[test]
fn double_click_recent_task_content_and_back() {
    let mut h = harness();
    open_first(&mut h);
    assert!(h.app.detail.is_some());
    h.click(Role::Tab, "费用构成");
    assert_eq!(h.app.detail.as_ref().unwrap().tab, 1);
    h.click(Role::Tab, "按模型拆分");
    assert!(h.all(Role::Row).len() == 1);
    h.click(Role::Tab, "会话信息");
    assert!(h.find(Role::Label, "session-0").is_some());
    h.click(Role::Tab, "任务轮次");
    open_first(&mut h);
    assert_eq!(h.app.detail.as_ref().unwrap().task, Some(0));
    assert!(
        h.find(
            Role::Label,
            "已完成修改。\n\n测试结果\n    所有样例均已通过。"
        )
        .is_some()
    );
    h.key(Key::Escape);
    assert!(h.app.detail.as_ref().unwrap().task.is_none());
    h.click(Role::Button, "返回列表");
    assert!(h.app.detail.is_none());
}

#[test]
fn sorted_model_and_day_drilldown_preserve_other_filters() {
    let mut h = harness();
    h.app.filters.agent = Some(false);
    h.frame();
    h.click(Role::Link, "模型统计");
    h.click(Role::ColumnHeader, "模型");
    let first = h.app.summary.models.keys().next().unwrap().clone();
    open_first(&mut h);
    assert_eq!(h.app.page, Page::Sessions);
    assert_eq!(h.app.filters.model, first);
    assert_eq!(h.app.applied.agent, Some(false));
    let day = *h.app.summary.days.keys().next().unwrap();
    h.click(Role::Link, "每日统计");
    h.click(Role::ColumnHeader, "日期");
    open_first(&mut h);
    assert_eq!(
        (h.app.applied.from, h.app.applied.to),
        (Some(day), Some(day))
    );
    assert_eq!(h.app.summary.days.len(), 1);
    assert_eq!(h.app.applied.model, first);
}

#[test]
fn trend_metrics_and_date_selection() {
    let mut h = harness();
    h.click(Role::RadioButton, "Tokens");
    assert_eq!(h.app.metric, 1);
    h.click(Role::RadioButton, "调用");
    assert_eq!(h.app.metric, 2);
    let latest = *h.app.summary.days.keys().next_back().unwrap();
    let rect = h.get(Role::Image, "每日趋势，点击柱形查看当日会话").rect();
    h.click_at((rect.x + rect.w * (13.5 / 14.), rect.y + rect.h - 30.));
    assert_eq!(h.app.page, Page::Sessions);
    assert_eq!(h.app.applied.from, Some(latest));
    assert_eq!(h.app.summary.rows.len(), 3);
}

#[test]
fn unknown_query_resets_totals_and_restores_rows() {
    let mut h = harness();
    h.shortcut(Shortcut::command('f'));
    h.type_text("not-in-these-logs");
    assert_eq!(h.app.summary.total, Totals::default());
    assert!(h.app.summary.days.is_empty());
    h.click(Role::Button, "重置全部筛选");
    assert_eq!(h.app.summary.rows.len(), 48);
}

#[test]
fn price_edits_round_trip_and_recompute() {
    let mut h = harness();
    let tmp = tempfile::tempdir().unwrap();
    h.app.config = tmp.path().join("价格.json");
    let before = h.app.summary.total.cost();
    let note = h.app.prices.models["gpt-6.2-sol"].note.clone();
    h.shortcut(Shortcut::command(','));
    h.click(Role::Link, "gpt-6.2-sol");
    h.click(Role::TextInput, "非缓存输入");
    h.key(Key::SelectAll);
    h.type_text("50");
    h.click(Role::Button, "保存并重算");
    let saved = Prices::load(&h.app.config).unwrap();
    assert_eq!(saved.models["gpt-6.2-sol"].input, Decimal::from(50));
    assert_eq!(saved.models["gpt-6.2-sol"].note, note);
    assert!(h.app.summary.total.cost() > before);
    assert_eq!(h.app.prices, saved);
}

#[test]
fn review_only_data_source_shows_skip_reason_without_a_model_or_bill() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("审查.jsonl");
    fs::write(&file, r#"{"timestamp":1,"type":"token_usage_record","payload":{"model":"codex-auto-review","usage":{"input_tokens":1500}}}"#).unwrap();
    let mut app = demo();
    app.loaded(codex_sessions_view::scan::scan(&file, || false, |_, _| {}).unwrap());
    let mut h = Harness::with(Setup::new().size(1340, 840).theme(theme()), app);
    assert_eq!(h.app.options.len(), 1);
    assert!(h.app.summary.rows.is_empty());
    assert_eq!(h.app.summary.total, Totals::default());
    h.click(Role::Button, "扫描详情");
    assert!(
        h.find(
            Role::Label,
            "已忽略 1 次命令安全审查调用（codex-auto-review）"
        )
        .is_some()
    );
}

#[test]
fn broken_price_file_can_be_corrected_and_reloaded() {
    let mut h = harness();
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("价格.json");
    fs::write(&path, "{").unwrap();
    h.app.config = path.clone();
    let before = h.app.summary.total;
    h.shortcut(Shortcut::command(','));
    h.click(Role::Button, "重新读取");
    assert!(h.app.config_error.is_some());
    assert_eq!(h.app.summary.total, before);
    assert_eq!(fs::read_to_string(&path).unwrap(), "{");
    fs::write(&path, r#"{"models":{}}"#).unwrap();
    h.click(Role::Button, "重新读取");
    assert!(h.app.config_error.is_none());
    assert_eq!(h.app.summary.total.unpriced, before.usage.total());
    assert_eq!(h.app.summary.total.cost(), Decimal::ZERO);
}

#[test]
fn minimum_size_keeps_cost_and_date_headers_inside_the_window() {
    let mut h = harness();
    h.resize(820, 550);
    for page in [Page::Sessions, Page::Models, Page::Days] {
        h.app.visit(page);
        h.frame();
        let header = h.get(Role::ColumnHeader, "估算费用").rect();
        assert!(header.x + header.w <= 820. && header.w > 60.);
        if page == Page::Days {
            assert!(h.get(Role::ColumnHeader, "日期").rect().w > 80.);
        }
    }
    h.app.open_session(0);
    h.frame();
    let cost = h.get(Role::ColumnHeader, "估算费用").rect();
    assert!(cost.x + cost.w <= 820.);
    assert!(h.get(Role::ColumnHeader, "任务 / 状态").rect().w > 100.);
}

#[test]
fn worker_loads_and_can_be_replaced_without_stale_results() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("session.jsonl");
    fs::write(&file,r#"{"timestamp":1,"type":"token_usage_record","payload":{"model":"gpt-6.1-sol","usage":{"input_tokens":20}}}"#).unwrap();
    let app = Ledger::new(file, DEMO_PRICES.into());
    let mut h = Harness::with(Setup::new().size(1150, 760).theme(theme()), app);
    h.key(Key::F5);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while h.app.job.is_some() && std::time::Instant::now() < deadline {
        std::thread::yield_now();
        h.frame();
    }
    assert!(h.app.job.is_none());
    assert_eq!(h.app.summary.total.calls, 1);
    assert_eq!(h.app.summary.total.usage.input, 20);
    h.click(Role::Button, "扫描详情");
    assert_eq!(h.app.page, Page::Source);
}
