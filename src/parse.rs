//! Streaming JSONL decoding. A file owns its own response IDs, cumulative baseline and turn map.
mod turns;

use crate::ledger::*;
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use indexmap::IndexMap;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, BufRead, BufReader},
    path::Path,
};
use turns::{Prompt, group, merge_prompts};

pub const AUTO_REVIEW: &str = "codex-auto-review";

fn is_review(model: &str) -> bool {
    model.eq_ignore_ascii_case(AUTO_REVIEW)
}

fn field<'a>(v: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .filter_map(|&k| v[k].as_str())
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

fn timestamp(v: &Value) -> Option<Time> {
    if let Some(t) = v.as_i64() {
        return Local.timestamp_opt(t, 0).single();
    }
    let raw = v.as_str()?;
    if let Ok(t) = DateTime::parse_from_rfc3339(raw) {
        return Some(t.with_timezone(&Local));
    }
    let local = raw
        .parse::<NaiveDateTime>()
        .or_else(|_| NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S%.f"))
        .ok()?;
    Local.from_local_datetime(&local).earliest()
}

fn agent(v: &Value) -> Option<Agent> {
    let sub = &v["source"]["subagent"];
    let spawn = &sub["thread_spawn"];
    let get = |key: &str| {
        let found = field(spawn, &[key]);
        if found.is_empty() {
            field(v, &[key])
        } else {
            found
        }
    };
    let parent = get("parent_thread_id");
    let path = get("agent_path");
    let name = get("agent_nickname");
    let marked = sub.is_object()
        || sub.is_string()
        || v["source"] == "subagent"
        || v["thread_source"] == "subagent";
    if !marked
        && (v["thread_source"] == "user"
            || parent.is_empty()
            || (name.is_empty() && path.is_empty()))
    {
        return None;
    }
    Some(Agent {
        parent: parent.into(),
        path: path.into(),
        name: name.into(),
        role: get("agent_role").into(),
        depth: spawn.get("depth").unwrap_or(&v["depth"]).as_u64(),
    })
}

fn content(v: &Value, user: bool) -> String {
    let allowed = |s: &str| {
        !s.trim().is_empty()
            && !(user
                && [
                    "<environment_context>",
                    "<user_instructions>",
                    "# AGENTS.md instructions",
                ]
                .iter()
                .any(|p| s.trim_start().starts_with(p)))
    };
    if let Some(text) = v.as_str() {
        return if allowed(text) {
            text.to_owned()
        } else {
            String::new()
        };
    }
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| {
            if user
                && matches!(
                    part["type"].as_str(),
                    Some("input_image" | "image" | "local_image")
                )
            {
                return Some("［图片］");
            }
            part["text"].as_str().filter(|s| allowed(s))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn usage(raw: &Value) -> Usage {
    let tokens = |keys: &[&str]| keys.iter().find_map(|&k| raw[k].as_u64()).unwrap_or(0);
    Usage {
        input: tokens(&["input_tokens", "prompt_tokens"]),
        cached: tokens(&[
            "cached_input_tokens",
            "cache_read_input_tokens",
            "cached_tokens",
        ]),
        output: tokens(&["output_tokens", "completion_tokens"]),
        reasoning: tokens(&["reasoning_output_tokens"]),
    }
}

fn delta(now: Usage, prev: Usage) -> Usage {
    if now.input < prev.input || now.output < prev.output {
        return now;
    }
    Usage {
        input: now.input - prev.input,
        cached: now.cached.checked_sub(prev.cached).unwrap_or(now.cached),
        output: now.output - prev.output,
        reasoning: now.reasoning.saturating_sub(prev.reasoning),
    }
}

struct Candidate {
    record: Record,
    legacy: Option<(String, Option<Usage>)>,
    thread_total: Option<Usage>,
    from_total: bool,
    replayed: bool,
    infer_model: bool,
}

#[derive(Default)]
struct Parser {
    session: Session,
    turn: String,
    active_model: String,
    models: HashMap<String, String>,
    first_models: HashMap<String, String>,
    roots: HashMap<String, String>,
    spans: IndexMap<String, Turn>,
    prompts: IndexMap<String, Vec<Prompt>>,
    pending: Vec<Prompt>,
    responses: HashSet<String>,
    deliveries: HashSet<String>,
    baseline: Usage,
    candidates: Vec<Candidate>,
    compacted: bool,
    trigger: bool,
}

impl Parser {
    fn span(&mut self, id: &str) -> &mut Turn {
        self.spans.entry(id.to_owned()).or_insert_with(|| Turn {
            id: id.into(),
            ..Default::default()
        })
    }

    fn meta(&mut self, p: &Value, time: Option<Time>) {
        let s = &mut self.session;
        for (target, value) in [
            (&mut s.id, field(p, &["id", "session_id"])),
            (&mut s.cwd, field(p, &["cwd"])),
            (&mut s.source, field(p, &["originator", "source"])),
            (&mut self.active_model, field(p, &["model"])),
        ] {
            if !value.is_empty() {
                *target = value.into();
            }
        }
        if let Some(a) = agent(p) {
            s.agent = Some(a);
        }
        s.created = s.created.or_else(|| timestamp(&p["timestamp"])).or(time);
    }

    fn delivery(&mut self, id: &str, p: &Value, line: usize, mut starts: bool) {
        let Some(agent) = &self.session.agent else {
            return;
        };
        let from = field(p, &["author"]);
        let to = field(p, &["recipient"]);
        if id.is_empty()
            || from.is_empty()
            || to.is_empty()
            || from == to
            || (to != agent.path && to != self.session.id)
        {
            return;
        }
        let msg_id = field(p, &["id"]);
        let mut text = content(&p["content"], false);
        if text.starts_with("Message Type:")
            && let Some((head, body)) = text.split_once("\nPayload:")
        {
            starts |= head.lines().next() == Some("Message Type: NEW_TASK");
            let body = body.strip_prefix(' ').unwrap_or(body);
            text = body.strip_prefix('\n').unwrap_or(body).into();
        }
        if text.trim().is_empty() || (!msg_id.is_empty() && !self.deliveries.insert(msg_id.into()))
        {
            return;
        }
        self.span(id).messages.push(Message {
            author: from.into(),
            text,
            starts,
            line,
        });
    }

    fn boundary(&mut self, mut id: String, event: &str, p: &Value, time: Option<Time>) {
        if id.is_empty()
            && event != "task_started"
            && let Some(first) = self.pending.first()
        {
            id = format!("line-{}", first.line);
            self.prompts
                .insert(id.clone(), std::mem::take(&mut self.pending));
        }
        if id.is_empty() {
            return;
        }
        let t = self.span(&id);
        if event == "task_started" {
            t.start = t.start.or(time).or_else(|| timestamp(&p["started_at"]));
            let parent = field(&p["turn_attribution"], &["parent_turn_id"]);
            if !parent.is_empty() {
                t.parent = parent.into();
            }
        } else {
            t.end = time.or_else(|| timestamp(&p["completed_at"])).or(t.end);
            t.start = t.start.or_else(|| timestamp(&p["started_at"]));
            t.outcome = if event == "turn_aborted" {
                Outcome::Aborted
            } else {
                Outcome::Completed
            };
            t.duration_ms = p["duration_ms"].as_u64().or(t.duration_ms);
            let reply = content(&p["last_agent_message"], false);
            if !reply.is_empty() {
                t.reply = reply;
            }
            if self.turn == id {
                self.turn.clear();
            }
        }
    }

    fn consume(&mut self, event: Value, line: usize) {
        let p = &event["payload"];
        if !p.is_object() {
            return;
        }
        let kind = field(&event, &["type"]);
        if kind == "inter_agent_communication_metadata" {
            self.trigger = p["trigger_turn"] == true;
            return;
        }
        let trigger = std::mem::take(&mut self.trigger);
        let ty = if kind == "event_msg" {
            field(p, &["type"])
        } else {
            ""
        };
        let response = kind == "response_item" && p["type"] == "message";
        let delivery =
            self.session.agent.is_some() && kind == "response_item" && p["type"] == "agent_message";
        if !(matches!(
            kind,
            "session_meta" | "turn_context" | "token_usage_record" | "compacted"
        ) || matches!(
            ty,
            "task_started"
                | "task_complete"
                | "turn_aborted"
                | "context_compacted"
                | "user_message"
                | "agent_message"
                | "item_completed"
                | "token_count"
        ) || response
            || delivery)
        {
            return;
        }

        self.session.recognized = true;
        let time = timestamp(&event["timestamp"]).or_else(|| timestamp(&p["timestamp"]));
        if kind == "session_meta" {
            self.meta(p, time);
            return;
        }
        if kind == "compacted" || ty == "context_compacted" {
            self.compacted = true;
            return;
        }

        let root = field(p, &["root_turn_id"]);
        let explicit = [
            field(p, &["turn_id"]),
            field(
                &p["internal_chat_message_metadata_passthrough"],
                &["turn_id", "root_turn_id"],
            ),
            root,
        ]
        .into_iter()
        .find(|v| !v.is_empty())
        .unwrap_or("");
        if !root.is_empty() && root != explicit {
            self.roots.insert(explicit.into(), root.into());
        }
        if !explicit.is_empty() {
            if kind == "turn_context" || ty == "task_started" {
                self.turn = explicit.into();
            }
            if !self.pending.is_empty() {
                self.prompts
                    .entry(explicit.into())
                    .or_default()
                    .append(&mut self.pending);
                if self.turn.is_empty() {
                    self.turn = explicit.into();
                }
            }
        }
        let id = if explicit.is_empty() {
            self.turn.clone()
        } else {
            explicit.into()
        };
        if delivery {
            self.delivery(&id, p, line, trigger);
            return;
        }
        let mut model = field(p, &["model"]);
        if kind == "turn_context" {
            if !model.is_empty() {
                self.active_model = model.into();
                if !id.is_empty() {
                    self.models.insert(id.clone(), model.into());
                    self.first_models.entry(id).or_insert_with(|| model.into());
                }
            }
            return;
        }
        if matches!(ty, "task_started" | "task_complete" | "turn_aborted") {
            self.boundary(id, ty, p, time);
            return;
        }
        let item = if ty == "item_completed" {
            &p["item"]
        } else {
            p
        };
        let item_type = field(item, &["type"]);
        if ty == "user_message"
            || (response && p["role"] == "user")
            || matches!(item_type, "UserMessage" | "userMessage")
        {
            let mut text = content(
                if ty == "user_message" {
                    &p["message"]
                } else {
                    &item["content"]
                },
                true,
            );
            if text.is_empty()
                && ty == "user_message"
                && ["images", "local_images"]
                    .iter()
                    .any(|&k| p[k].as_array().is_some_and(|a| !a.is_empty()))
            {
                text = "［图片］".into();
            }
            if !text.is_empty() {
                let prompt = Prompt {
                    text,
                    time,
                    line,
                    source: if ty.is_empty() { kind } else { ty }.into(),
                    id: field(item, &["client_id", "message_id", "id"]).into(),
                };
                if id.is_empty() {
                    self.pending.push(prompt);
                } else {
                    if self.turn.is_empty() {
                        self.turn = id.clone();
                    }
                    self.prompts.entry(id).or_default().push(prompt);
                }
            }
            return;
        }
        if !id.is_empty() && matches!(field(item, &["phase"]), "final_answer" | "finalAnswer") {
            if ty == "agent_message"
                || (response && p["role"] == "assistant")
                || matches!(item_type, "AgentMessage" | "agentMessage")
            {
                let reply = ["text", "content", "message"]
                    .iter()
                    .map(|&k| content(&item[k], false))
                    .find(|s| !s.is_empty());
                let t = self.span(&id);
                if let Some(reply) = reply
                    && (t.outcome != Outcome::Completed || t.reply.is_empty())
                {
                    t.reply = reply;
                }
            }
            return;
        }

        let (tokens, response, legacy) = if kind == "token_usage_record" && p["usage"].is_object() {
            (usage(&p["usage"]), field(p, &["response_id"]), None)
        } else if ty == "token_count" && p["info"].is_object() {
            let info = &p["info"];
            let total = info
                .get("total_token_usage")
                .filter(|v| v.is_object())
                .map(usage);
            let tokens = if info["last_token_usage"].is_object() {
                usage(&info["last_token_usage"])
            } else if let Some(total) = total {
                delta(total, self.baseline)
            } else {
                return;
            };
            if let Some(total) = total {
                self.baseline = total;
            } else {
                self.baseline += tokens;
            }
            if model.is_empty() {
                model = field(info, &["model"]);
            }
            (tokens, "", Some((explicit.to_owned(), total)))
        } else {
            return;
        };

        if tokens.total() == 0 && tokens.cached == 0 {
            return;
        }
        let Some(time) = time else {
            self.session
                .errors
                .push(format!("第 {line} 行 · 用量记录缺少有效时间戳，已跳过"));
            return;
        };
        let replayed = !response.is_empty() && !self.responses.insert(response.into());
        let compacted = !replayed && std::mem::take(&mut self.compacted);
        if model.is_empty() {
            model = self
                .models
                .get(&id)
                .or_else(|| self.models.get(root))
                .map_or("", String::as_str);
        }
        let infer_model = model.is_empty() && !id.is_empty();
        self.candidates.push(Candidate {
            record: Record {
                time,
                line,
                usage: tokens,
                turn: id,
                compacted,
                response: if response.is_empty() {
                    format!("line-{line}")
                } else {
                    response.into()
                },
                model: if model.is_empty() {
                    self.active_model.clone()
                } else {
                    model.into()
                },
            },
            legacy,
            thread_total: p
                .get("thread_token_usage")
                .filter(|v| v.is_object())
                .map(usage),
            from_total: ty == "token_count" && !p["info"]["last_token_usage"].is_object(),
            replayed,
            infer_model,
        });
    }

    fn finish(mut self) -> Session {
        if let Some(first) = self.pending.first() {
            self.prompts.insert(
                format!("line-{}", first.line),
                std::mem::take(&mut self.pending),
            );
        }
        for (id, prompts) in std::mem::take(&mut self.prompts) {
            let t = self.span(&id);
            t.start = t.start.or_else(|| prompts.iter().find_map(|p| p.time));
            t.prompts = merge_prompts(prompts);
        }
        let s = &mut self.session;
        s.records = deduplicate(self.candidates, &self.roots, &self.first_models);
        // Keep review calls through legacy differencing and echo matching. Removing
        // them earlier can charge their tokens to the next normal model.
        let mut review_turns: HashSet<_> = self
            .models
            .iter()
            .filter(|(_, m)| is_review(m))
            .map(|(id, _)| id.clone())
            .collect();
        let mut reset = false;
        s.records.retain_mut(|r| {
            if is_review(&r.model) {
                s.ignored_reviews += 1;
                review_turns.insert(r.turn.clone());
                reset |= r.compacted;
                return false;
            }
            r.compacted |= std::mem::take(&mut reset);
            true
        });
        for r in &s.records {
            review_turns.remove(&r.turn);
        }
        self.spans.retain(|id, t| {
            !review_turns.contains(id)
                || (!t.prompts.is_empty() && self.models.get(id).is_some_and(|m| !is_review(m)))
        });
        s.review_only = s.records.is_empty()
            && (s.ignored_reviews > 0 || is_review(&self.active_model))
            && !self.models.values().any(|m| !is_review(m))
            && !self
                .spans
                .values()
                .any(|t| !t.prompts.is_empty() && !is_review(&self.active_model));
        if s.review_only {
            self.spans.clear();
        }
        s.records.sort_by_key(|r| (r.time, r.line));
        s.turns = group(self.spans, &s.records, &self.roots, s.agent.is_some());
        self.session
    }
}

/// A modern review may have no legacy echo at all. If a subsequent cumulative
/// event spans that gap, the review's thread snapshot is a more recent baseline.
/// Never sum thread snapshots, or subtract a review from an explicit "last" usage.
fn bridge_reviews(candidates: &mut [Candidate], skip: &mut HashSet<usize>) -> HashSet<usize> {
    let mut consumed = HashSet::new();
    let mut pending: Option<(usize, Usage, Usage)> = None;
    for (index, c) in candidates.iter_mut().enumerate() {
        if let Some((_, total)) = c.legacy {
            let Some((review, after, usage)) = pending.take() else {
                continue;
            };
            let Some(total) = total else {
                continue;
            };
            if !c.from_total || total.input < after.input || total.output < after.output {
                continue;
            }
            let remainder = delta(total, after);
            if c.record.usage.input.saturating_sub(remainder.input) < usage.input
                || c.record.usage.output.saturating_sub(remainder.output) < usage.output
            {
                continue;
            }
            // The thread snapshot accounts for this review even if its echo
            // arrives in a later turn. Don't match another same-size request.
            consumed.insert(review);
            if remainder.total() == 0 && remainder.cached == 0 {
                skip.insert(index);
            } else {
                c.record.usage = remainder;
            }
        } else if !c.replayed && is_review(&c.record.model) {
            pending = c.thread_total.map(|after| (index, after, c.record.usage));
        }
    }
    consumed
}

/// Each legacy echo can consume only one earlier modern call. Replays must also
/// participate in matching, so their own echoes cannot be billed separately.
fn deduplicate(
    mut candidates: Vec<Candidate>,
    roots: &HashMap<String, String>,
    models: &HashMap<String, String>,
) -> Vec<Record> {
    for c in &mut candidates {
        if c.infer_model
            && let Some(model) = models.get(&c.record.turn)
        {
            c.record.model.clone_from(model);
        }
    }
    let mut skip = HashSet::new();
    let consumed = bridge_reviews(&mut candidates, &mut skip);
    let mut unmatched: HashMap<Usage, Vec<usize>> = HashMap::new();
    let mut matched = None;
    for (i, c) in candidates.iter().enumerate() {
        let r = &c.record;
        if r.compacted {
            unmatched.clear();
            matched = None;
        }
        if skip.contains(&i) {
            matched = None;
            continue;
        }
        if c.replayed {
            skip.insert(i);
        }
        let Some((turn, total)) = &c.legacy else {
            if !consumed.contains(&i) {
                unmatched.entry(r.usage).or_default().push(i);
            }
            matched = None;
            continue;
        };
        let snapshot = total.map(|t| (turn, t, r.usage));
        if snapshot.is_some() && matched == snapshot {
            skip.insert(i);
            continue;
        }
        matched = None;
        let Some(list) = unmatched.get_mut(&r.usage) else {
            continue;
        };
        let nearest = list
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(j, &k)| {
                let other = &candidates[k].record;
                if !turn.is_empty() && turn != &other.turn && roots.get(&other.turn) != Some(turn) {
                    return None;
                }
                let distance = (other.time - r.time).abs();
                (distance <= chrono::Duration::seconds(120)).then_some((j, distance))
            })
            .min_by_key(|(_, distance)| *distance);
        if let Some((index, _)) = nearest {
            list.remove(index);
            skip.insert(i);
            matched = snapshot;
        }
    }
    candidates
        .drain(..)
        .enumerate()
        .filter_map(|(i, c)| {
            if skip.contains(&i) {
                return None;
            }
            Some(c.record)
        })
        .collect()
}

pub fn parse(path: &Path, cancelled: impl Fn() -> bool) -> io::Result<Session> {
    let mut reader = BufReader::with_capacity(64 * 1024, File::open(path)?);
    let mut parser = Parser {
        active_model: "未知模型".into(),
        ..Default::default()
    };
    parser.session.path = std::path::absolute(path)?;
    parser.session.id = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut buf = Vec::new();
    for line in 1.. {
        if cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "扫描已取消"));
        }
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let raw = if line == 1 {
            buf.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&buf)
        } else {
            &buf
        };
        if raw.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match serde_json::from_slice(raw) {
            Ok(event) => parser.consume(event, line),
            Err(e) => {
                let reason = if std::str::from_utf8(raw).is_err() {
                    "含有无效的 UTF-8 字节".into()
                } else {
                    format!("JSON 无法解析（{e}）")
                };
                parser
                    .session
                    .errors
                    .push(format!("第 {line} 行 · {reason}"));
            }
        }
    }
    Ok(parser.finish())
}
