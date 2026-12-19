//! Synthetic inputs and reference results captured from the previous decoder
//! (5848dbd, JsonlTestCase). No user logs, Python or Qt installation required.
use codex_sessions_view::parse::parse;
use serde_json::{Value, json};
use std::io::Write;

#[test]
fn parser_matches_legacy_fixtures() {
    let tmp = tempfile::tempdir().unwrap();
    let all: Value = serde_json::from_str(include_str!("fixtures/parser.json")).unwrap();
    let cases = all.as_object().unwrap();
    assert_eq!(cases.len(), 31);
    for (name, case) in cases {
        let path = tmp.path().join("sample.jsonl");
        let mut file = std::fs::File::create(&path).unwrap();
        for event in case["events"].as_array().unwrap() {
            match event.as_str() {
                Some(malformed) => writeln!(file, "{malformed}"),
                None => writeln!(file, "{event}"),
            }
            .unwrap();
        }
        drop(file);
        let s = parse(&path, || false).unwrap();
        let records = s
            .records
            .iter()
            .map(|r| {
                json!([
                    r.line,
                    r.model,
                    r.response,
                    r.usage.input,
                    r.usage.cached,
                    r.usage.output,
                    r.usage.reasoning,
                    r.compacted
                ])
            })
            .collect::<Vec<_>>();
        let turns = s
            .turns
            .iter()
            .map(|t| {
                json!([
                    t.id,
                    t.prompts.first().map_or("", String::as_str),
                    t.prompts.iter().skip(1).collect::<Vec<_>>(),
                    t.reply,
                    format!("{:?}", t.outcome).to_lowercase(),
                    t.absorbed,
                    t.calls
                        .iter()
                        .map(|&i| s.records[i].line)
                        .collect::<Vec<_>>(),
                    t.parent,
                    t.messages.iter().map(|m| &m.text).collect::<Vec<_>>()
                ])
            })
            .collect::<Vec<_>>();
        assert_eq!(
            json!({"records":records,"turns":turns,"agent":s.agent.is_some(),"errors":s.errors.len(),"recognized":s.recognized}),
            case["expected"],
            "{name}"
        );
    }
}
