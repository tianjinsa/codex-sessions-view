use chrono::{Duration, Local, TimeZone};
use codex_sessions_view::{
    ledger::*,
    parse::{AUTO_REVIEW, parse},
    prices::{Price, Prices, amount},
    scan::scan,
    summary::*,
};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::{fs, io::ErrorKind, path::Path};

fn event(ty: &str, payload: Value) -> Value {
    json!({"timestamp":"2026-11-18T16:12:01Z","type":ty,"payload":payload})
}

fn call(model: &str, turn: &str, id: &str, input: u64) -> Value {
    event(
        "token_usage_record",
        json!({"model":model,"turn_id":turn,"response_id":id,"usage":{"input_tokens":input}}),
    )
}

fn count(turn: &str, total: u64) -> Value {
    event(
        "event_msg",
        json!({"type":"token_count","turn_id":turn,"info":{"total_token_usage":{"input_tokens":total}}}),
    )
}

fn context(turn: &str, model: &str) -> Value {
    event("turn_context", json!({"turn_id":turn,"model":model}))
}

fn question(turn: &str, text: &str) -> Value {
    event(
        "event_msg",
        json!({"type":"user_message","turn_id":turn,"message":text}),
    )
}

fn write(path: &Path, events: &[Value]) {
    fs::write(
        path,
        events
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
}

fn session(events: &[Value]) -> Session {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("测试.jsonl");
    write(&path, events);
    parse(&path, || false).unwrap()
}

fn prices() -> Prices {
    let mut prices = Prices::default();
    prices.models.insert(
        "m".into(),
        Price {
            input: 2.into(),
            cached_input: Decimal::new(1, 1),
            output: 10.into(),
            note: "备注".into(),
        },
    );
    prices
}

fn summary(s: &Session) -> Summary {
    Summary::new(std::slice::from_ref(s), &prices(), &Filter::default())
}

#[test]
fn command_reviews_and_their_legacy_echoes_disappear_from_every_view() {
    let s = session(&[
        context("main", "m"),
        question("main", "请 review 这段代码"),
        call("m", "main", "a", 100),
        count("main", 100),
        context("review", AUTO_REVIEW),
        question("review", "检查安全性"),
        call(AUTO_REVIEW, "review", "b", 300),
        count("review", 400),
        count("review", 400),
        context("main", "m"),
        count("main", 500),
    ]);
    assert_eq!(s.ignored_reviews, 1);
    assert_eq!(s.turns.len(), 1);
    assert_eq!(s.turns[0].calls, vec![0, 1]);
    let data = summary(&s);
    assert_eq!(data.total.calls, 2);
    assert_eq!(data.total.usage.input, 200);
    assert_eq!(data.total.unpriced, 0);
    assert_eq!(data.total.cost(), amount("0.0004").unwrap());
    assert_eq!(data.models.len(), 1);
    assert_eq!(data.rows[0].models, "m");
    assert_eq!(data.days.values().next().unwrap().usage.input, 200);
    assert!(!s.matches("检查安全性"));
    let mut csv = vec![];
    data.csv(&[s], "USD", &mut csv).unwrap();
    assert!(!std::str::from_utf8(&csv).unwrap().contains(AUTO_REVIEW));
}

#[test]
fn reviews_in_a_shared_turn_are_ignored_even_with_an_ordinary_context() {
    let s = session(&[
        context("t", "m"),
        question("t", "审查命令"),
        call("m", "t", "a", 10),
        call(AUTO_REVIEW, "t", "guard", 80),
        count("t", 80),
        call(AUTO_REVIEW, "t", "guard", 80),
        count("t", 160),
        call("m", "t", "b", 30),
    ]);
    assert_eq!(s.ignored_reviews, 1);
    assert_eq!(summary(&s).total.usage.input, 40);
    assert_eq!(s.turns[0].calls, vec![0, 1]);
}

#[test]
fn standalone_reviews_including_legacy_and_context_only_files_are_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    write(
        &tmp.path().join("new.jsonl"),
        &[call(AUTO_REVIEW, "r", "a", 150)],
    );
    write(
        &tmp.path().join("old.jsonl"),
        &[context("r", AUTO_REVIEW), count("r", 100)],
    );
    write(
        &tmp.path().join("empty.jsonl"),
        &[context("r", AUTO_REVIEW)],
    );
    write(
        &tmp.path().join("user.jsonl"),
        &[
            context("user", "my-code-review"),
            question("user", "codex-auto-review"),
            count("user", 50),
        ],
    );
    let r = scan(tmp.path(), || false, |_, _| {}).unwrap();
    assert_eq!(
        (
            r.files(),
            r.sessions.len(),
            r.ignored_reviews,
            r.skipped.len()
        ),
        (4, 1, 2, 3)
    );
    assert_eq!(r.sessions[0].records[0].model, "my-code-review");
}

#[test]
fn context_after_the_request_resolves_its_model_before_exclusion() {
    let s = session(&[
        call("", "r", "a", 120),
        context("r", AUTO_REVIEW),
        call("", "b", "b", 30),
        context("b", "m"),
    ]);
    assert_eq!(s.records.len(), 1);
    assert_eq!(s.records[0].model, "m");
    assert_eq!(s.records[0].usage.input, 30);
}

#[test]
fn ordinary_model_named_review_is_billed_normally() {
    let s = session(&[
        call("review", "r", "a", 60),
        call("codex-auto-reviewer", "r", "b", 70),
    ]);
    assert_eq!(summary(&s).total.unpriced, 130);
}

#[test]
fn review_without_legacy_echo_uses_thread_snapshot_as_baseline() {
    for extra in [100, 300] {
        let mut review = call(AUTO_REVIEW, "a", "guard", 300);
        review["payload"]["thread_token_usage"] = json!({"input_tokens":400});
        let s = session(&[
            context("a", "m"),
            question("a", "用户提问"),
            count("a", 100),
            review,
            count("a", 400 + extra),
        ]);
        assert_eq!(summary(&s).total.usage.input, 100 + extra);
        assert_eq!(s.ignored_reviews, 1);
    }
}

#[test]
fn delayed_thread_snapshot_of_a_review_is_not_an_ordinary_request() {
    let mut review = call(AUTO_REVIEW, "guard-turn", "guard", 300);
    review["payload"]["thread_token_usage"] = json!({"input_tokens":400});
    let mut snapshot = count("main", 400);
    snapshot["timestamp"] = json!("2026-11-18T16:16:00Z");
    let s = session(&[
        context("main", "m"),
        count("main", 100),
        review,
        snapshot,
        count("main", 700),
    ]);
    assert_eq!(s.ignored_reviews, 1);
    assert_eq!(summary(&s).total.usage.input, 400);
    assert_eq!(summary(&s).total.calls, 2);
}

#[test]
fn running_user_task_survives_if_only_review_has_reported_usage() {
    let s = session(&[
        context("a", "m"),
        question("a", "用户提问"),
        call(AUTO_REVIEW, "a", "guard", 300),
    ]);
    assert!(!s.review_only);
    assert_eq!(s.turns.len(), 1);
    assert_eq!(s.turns[0].title(), "用户提问");
    assert_eq!(summary(&s).total, Totals::default());
}

#[test]
fn no_cross_turn_or_stale_echo_matching() {
    let mut late = count("a", 60);
    late["timestamp"] = json!("2026-11-18T16:16:00Z");
    let s = session(&[call("m", "a", "r", 30), count("b", 30), late]);
    assert_eq!(summary(&s).total.calls, 3);
}

#[test]
fn exact_sample_and_cost_parts_including_reasoning() {
    let s = session(&[event(
        "token_usage_record",
        json!({"model":"m","usage":{
            "input_tokens":22767,"cached_input_tokens":14720,"output_tokens":707,"reasoning_output_tokens":663
        }}),
    )]);
    let total = summary(&s).total;
    assert_eq!(total.cost(), amount("0.024636").unwrap());
    assert_eq!(
        total.parts,
        ["0.016094", "0.001472", "0.00707"].map(|v| amount(v).unwrap())
    );
    assert_eq!(total.usage.total(), 23474);
    assert_eq!(total.usage.hit_label(), "64.7%");
    assert_eq!(total.usage.reasoning, 663);
    assert_eq!(total.usage.uncached(), 8047);
}

#[test]
fn extreme_price_cannot_crash_the_view_or_overwrite_an_export() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("original.csv");
    fs::write(&output, "keep").unwrap();
    let mut p = prices();
    p.models.get_mut("m").unwrap().input = Decimal::MAX;
    let s = session(&[call("m", "t", "r", 2_000_000)]);
    let data = Summary::new(std::slice::from_ref(&s), &p, &Filter::default());
    assert!(data.total.checked_cost().is_none());
    assert!(data.export(&[s], "USD", &output).is_err());
    assert_eq!(fs::read_to_string(output).unwrap(), "keep");
}

#[test]
fn unicode_previews_and_reported_duration_preserve_display_rules() {
    assert_eq!(short("  先\n\n  扫描，再检查  ", 5), "先 扫描，…");
    assert_eq!(short("🙂\t好", 3), "🙂 好");
    let mut t = Turn::default();
    assert_eq!(t.duration(), "—");
    t.duration_ms = Some(3_661_800);
    assert_eq!(t.duration(), "01:01:02");
}

#[test]
fn legacy_aliases_and_invalid_token_types() {
    let s = session(&[event(
        "token_usage_record",
        json!({"usage":{"input_tokens":true,"prompt_tokens":45,"cached_input_tokens":-1,
        "cache_read_input_tokens":30,"output_tokens":"3","completion_tokens":10,"reasoning_output_tokens":false}}),
    )]);
    assert_eq!(
        s.records[0].usage,
        Usage {
            input: 45,
            cached: 30,
            output: 10,
            reasoning: 0
        }
    );
    assert_eq!(s.records[0].model, "未知模型");
    assert_eq!(summary(&s).total.unpriced, 55);
    assert_eq!(Usage::default().hit_label(), "—");
}

#[test]
fn exact_and_longest_prefix_match_and_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("价格.json");
    fs::write(&file,concat!("\u{feff}",r#"{"currency":"CNY","currency_symbol":"¥","models":{
      "gpt-*":{"input":1},"gpt-a-*":{"input":"2.5"},"gpt-a-test":{"input":"0.123456789","note":"自定义"}
    }}"#)).unwrap();
    let p = Prices::load(&file).unwrap();
    assert_eq!(
        p.find("gpt-a-test").unwrap().input,
        amount("0.123456789").unwrap()
    );
    assert_eq!(p.find("gpt-a-b").unwrap().input, amount("2.5").unwrap());
    assert_eq!(p.find("gpt-a-").unwrap().input, Decimal::ONE);
    assert!(p.find("gpt-").is_none());
    p.save(&file).unwrap();
    assert_eq!(p, Prices::load(&file).unwrap());
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
}

#[test]
fn invalid_configuration_does_not_overwrite_a_good_file() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("prices.json");
    prices().save(&file).unwrap();
    for name in ["", "   ", "*", "gpt?", "gpt**", "*abc", "m[x]*"] {
        let mut bad = prices();
        bad.models.insert(name.into(), Price::default());
        assert!(bad.save(&file).is_err(), "{name}");
    }
    assert_eq!(Prices::load(&file).unwrap(), prices());
    for raw in ["NaN", "-1", "Infinity", "abc"] {
        fs::write(&file, json!({"models":{"m":{"input":raw}}}).to_string()).unwrap();
        assert!(Prices::load(&file).is_err());
    }
}

#[test]
fn single_file_bom_bad_utf8_blank_and_invalid_json_are_isolated() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("A.JSONL");
    let mut bytes = b"\xef\xbb\xbf".to_vec();
    bytes.extend(context("t", "m").to_string().as_bytes());
    bytes.extend(b"\n\xff\n\nnot json\n");
    bytes.extend(count("t", 10).to_string().as_bytes());
    fs::write(&path, bytes).unwrap();
    let report = scan(&path, || false, |_, _| {}).unwrap();
    assert_eq!(report.files(), 1);
    assert_eq!(report.sessions[0].records.len(), 1);
    assert!(report.errors[0].contains("第 2 行"));
    assert!(report.errors[1].contains("第 4 行"));
}

#[test]
fn scan_scope_metadata_only_skips_and_progress() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join(".codex");
    let nested = root.join("sessions/2026/12");
    fs::create_dir_all(&nested).unwrap();
    write(&root.join("history.jsonl"), &[count("t", 9)]);
    write(
        &nested.join("start.jsonl"),
        &[event("session_meta", json!({"id":"only-meta"}))],
    );
    write(&nested.join("other.jsonl"), &[json!({"role":"user"})]);
    write(&nested.join("a.jsonl"), &[count("t", 30)]);
    let mut steps = vec![];
    let r = scan(&root, || false, |i, total| steps.push((i, total))).unwrap();
    assert_eq!(
        (r.files(), r.empty, r.sessions.len(), r.skipped.len()),
        (3, 1, 2, 1)
    );
    assert_eq!(steps, [(0, 3), (1, 3), (2, 3), (3, 3)]);
    assert_eq!(
        scan(&root, || true, |_, _| {}).unwrap_err().kind(),
        ErrorKind::Interrupted
    );
    assert_eq!(
        scan(&root.join("missing"), || false, |_, _| {})
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn date_model_and_search_filters_are_shared_by_task_csv_and_group_totals() {
    let mut s = session(&[
        context("t", "m"),
        question("t", "用户提问"),
        question("t", "补充 abc"),
        call("m", "t", "a", 80),
        call("other", "t", "b", 200),
        call("m", "t", "c", 400),
        question("without", "无用量"),
    ]);
    let day = Local
        .with_ymd_and_hms(2026, 12, 3, 1, 0, 0)
        .single()
        .unwrap();
    s.records[0].time = day - Duration::hours(3);
    s.records[1].time = day;
    s.records[2].time = day + Duration::hours(1);
    assert_eq!(summary(&s).rows[0].turns.len(), 2);
    let filter = Filter {
        from: Some((day + Duration::days(1)).date_naive()),
        to: Some(day.date_naive()),
        query: "ABC".into(),
        model: "m".into(),
        agent: Some(false),
    };
    let data = Summary::new(std::slice::from_ref(&s), &prices(), &filter);
    assert_eq!(data.total.usage.input, 400);
    assert_eq!(data.total.calls, 1);
    assert_eq!(data.rows[0].turns.len(), 1);
    let t = &s.turns[data.rows[0].turns[0]];
    let detail = Breakdown::new(&s, &t.calls, &filter, &prices());
    assert_eq!(detail.total, data.total);
    assert_eq!(data.days[&day.date_naive()], data.total);
    assert_eq!(data.models["m"], data.total);
    assert_eq!(data.day_sessions[&day.date_naive()], 1);
    let mut csv = vec![];
    data.csv(&[s], "USD", &mut csv).unwrap();
    assert!(csv.starts_with(b"\xef\xbb\xbf"));
    let mut csv = csv::Reader::from_reader(csv.as_slice());
    assert_eq!(csv.headers().unwrap().len(), 21);
    let row = csv.records().next().unwrap().unwrap();
    assert_eq!(
        (&row[4], &row[5], &row[6], &row[12], &row[13]),
        ("m", "1", "400", "1", "0.0008")
    );
}

#[test]
fn cache_boundaries_and_evictions_are_local_to_the_session() {
    let mut s = session(&[
        call("m", "a", "1", 100),
        call("m", "a", "2", 150),
        call("m", "a", "3", 40),
        call("m", "a", "4", 25),
    ]);
    for (r, cached) in s.records.iter_mut().zip([70, 60, 30, 15]) {
        r.usage.cached = cached;
        r.usage.output = 20;
    }
    s.records[2].compacted = true;
    let other = session(&[call("m", "z", "new", 100)]);
    let data = Summary::new(&[s, other], &prices(), &Filter::default());
    let c = data.ceiling;
    assert_eq!((c.input, c.cached, c.compared), (375, 145, 4));
    assert_eq!((c.prompt, c.with_output), (195, 215));
    assert_eq!((c.gap, c.output_gap), (50, 70));
    assert_eq!((c.eviction, c.drops), (25, 2));
    assert_eq!(data.total.usage.input, 415);
}

#[test]
fn parent_and_delegated_text_are_searchable() {
    let s = session(&[
        event(
            "session_meta",
            json!({"id":"child","thread_source":"subagent","agent_nickname":"Atlas","agent_path":"/root/atlas","parent_thread_id":"parent-9"}),
        ),
        context("a", "m"),
        event(
            "inter_agent_communication_metadata",
            json!({"trigger_turn":true}),
        ),
        event(
            "response_item",
            json!({"type":"agent_message","recipient":"child","author":"/root","content":"Message Type: NEW_TASK\nPayload: 核对表格"}),
        ),
        call("m", "a", "one", 800),
    ]);
    assert_eq!(s.turns[0].title(), "核对表格");
    assert_eq!(s.title(), "子智能体 · Atlas");
    for query in ["atlas", "parent-9", "核对表格"] {
        let f = Filter {
            agent: Some(true),
            query: query.into(),
            ..Default::default()
        };
        assert_eq!(
            Summary::new(std::slice::from_ref(&s), &prices(), &f)
                .total
                .calls,
            1
        );
    }
    let mut bytes = vec![];
    summary(&s).csv(&[s], "USD", &mut bytes).unwrap();
    assert!(
        String::from_utf8(bytes)
            .unwrap()
            .contains("子智能体,parent-9,Atlas,/root/atlas")
    );
}
