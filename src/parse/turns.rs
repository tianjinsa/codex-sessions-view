use crate::ledger::*;
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};

pub(super) struct Prompt {
    pub id: String,
    pub text: String,
    pub source: String,
    pub line: usize,
    pub time: Option<Time>,
}

pub(super) fn merge_prompts(messages: Vec<Prompt>) -> Vec<String> {
    let mut result: Vec<(Prompt, HashSet<String>)> = Vec::new();
    let mut seen = HashSet::new();
    for msg in messages {
        if !msg.id.is_empty() && !seen.insert((msg.source.clone(), msg.id.clone())) {
            continue;
        }
        // Merge only nearby echoes from *different* log formats, never two actual sends.
        let echo = result
            .iter_mut()
            .rev()
            .take_while(|(prev, _)| msg.line - prev.line <= 24)
            .find(|(prev, sources)| {
                !sources.contains(&msg.source)
                    && prev.text.trim() == msg.text.trim()
                    && prev
                        .time
                        .zip(msg.time)
                        .is_none_or(|(a, b)| (a - b).abs() <= chrono::Duration::seconds(5))
            });
        if let Some((_, sources)) = echo {
            sources.insert(msg.source);
        } else {
            let sources = HashSet::from([msg.source.clone()]);
            result.push((msg, sources));
        }
    }
    result.into_iter().map(|(msg, _)| msg.text).collect()
}

fn distance(turn: &Turn, time: Time) -> chrono::Duration {
    let Some(start) = turn.start else {
        return chrono::Duration::MAX;
    };
    (start - time)
        .max(time - turn.end.unwrap_or(start))
        .max(chrono::Duration::zero())
}

pub(super) fn group(
    mut spans: IndexMap<String, Turn>,
    records: &[Record],
    roots: &HashMap<String, String>,
    agent: bool,
) -> Vec<Turn> {
    let mut unknown = Vec::new();
    for (i, r) in records.iter().enumerate() {
        if r.turn.is_empty() {
            unknown.push(i);
        } else {
            spans
                .entry(r.turn.clone())
                .or_insert_with(|| Turn {
                    id: r.turn.clone(),
                    ..Default::default()
                })
                .calls
                .push(i);
        }
    }
    if agent && spans.is_empty() && !unknown.is_empty() {
        spans.insert(String::new(), Turn::default());
    }
    let is_task = |t: &Turn| {
        !t.prompts.is_empty()
            || (agent
                && (t.start.is_some()
                    || t.outcome != Outcome::Unfinished
                    || !t.parent.is_empty()
                    || t.messages.iter().any(|m| m.starts)))
    };
    let task_ids: HashSet<_> = spans
        .values()
        .filter(|t| is_task(t))
        .map(|t| t.id.clone())
        .collect();
    for t in spans.values_mut() {
        t.start = t
            .start
            .or_else(|| t.calls.first().map(|&i| records[i].time));
    }
    for index in unknown {
        let time = records[index].time;
        if let Some(owner) = spans
            .values_mut()
            .min_by_key(|t| (distance(t, time), std::cmp::Reverse(t.start)))
        {
            owner.calls.push(index);
            owner.start.get_or_insert(time);
        }
    }
    let (mut tasks, internal): (Vec<_>, Vec<_>) = spans.into_values().partition(|t| {
        task_ids.contains(&t.id) || (agent && task_ids.is_empty() && !t.calls.is_empty())
    });
    if tasks.is_empty() {
        return tasks;
    }
    tasks.sort_by_key(|t| t.start);
    let by_id: HashMap<_, _> = tasks
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.clone(), i))
        .collect();
    for mut span in internal {
        let owner = roots
            .get(&span.id)
            .and_then(|root| by_id.get(root))
            .copied()
            .or_else(|| {
                let time = span.start?;
                Some(
                    tasks
                        .partition_point(|t| t.start <= Some(time))
                        .saturating_sub(1),
                )
            });
        if let Some(i) = owner {
            tasks[i].absorbed += 1;
            tasks[i].calls.append(&mut span.calls);
            tasks[i].messages.append(&mut span.messages);
        }
    }
    for t in &mut tasks {
        t.calls.sort_unstable();
        t.messages.sort_by_key(|m| m.line);
    }
    tasks
}
