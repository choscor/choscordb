use crate::explain::{PlanReport, Step, step_count};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepTiming {
    pub time: String,
    pub share: f64,
    pub slowest: bool,
    pub rows: String,
    pub description: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RawTiming {
    pub own_ms: Option<f64>,
    pub with_children_ms: Option<f64>,
    pub rows: Option<f64>,
    pub loops: f64,
    pub defines: Option<String>,
    pub reads: Option<String>,
}

#[derive(Clone, Copy, Default)]
struct Measured {
    own: Option<f64>,
    with_children: f64,
}

fn parents(steps: &[Step]) -> Vec<Option<usize>> {
    let mut open: Vec<usize> = Vec::new();
    steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            open.truncate(step.node.depth as usize);
            let parent = open.last().copied();
            open.push(index);
            parent
        })
        .collect()
}

fn measure(steps: &[Step]) -> Vec<Measured> {
    let parents = parents(steps);
    let raw = |index: usize| steps.get(index).and_then(|step| step.raw.as_ref());
    let read: HashSet<&String> = (0..steps.len())
        .filter_map(|index| raw(index)?.reads.as_ref())
        .collect();
    let mut below = vec![0.0; steps.len()];
    let mut times = vec![Measured::default(); steps.len()];
    let mut shared: HashMap<&String, f64> = HashMap::new();
    for index in (0..steps.len()).rev() {
        let children = below.get(index).copied().unwrap_or_default();
        let timing = raw(index);
        let total = timing.and_then(|raw| raw.with_children_ms);
        let own = timing
            .and_then(|raw| raw.own_ms)
            .or_else(|| total.map(|total| (total - children).max(0.0)));
        let with_children = total.unwrap_or_else(|| own.unwrap_or_default() + children);
        if let Some(time) = times.get_mut(index) {
            *time = Measured { own, with_children };
        }
        let defines = timing
            .and_then(|raw| raw.defines.as_ref())
            .filter(|name| read.contains(name));
        if let Some(name) = defines {
            *shared.entry(name).or_default() += with_children;
        } else if let Some(sum) = parents
            .get(index)
            .copied()
            .flatten()
            .and_then(|parent| below.get_mut(parent))
        {
            *sum += with_children;
        }
    }
    for (index, time) in times.iter_mut().enumerate() {
        let left = raw(index)
            .and_then(|raw| raw.reads.as_ref())
            .and_then(|name| shared.get_mut(name));
        if let (Some(left), Some(own)) = (left, time.own.as_mut()) {
            let counted = left.min(*own);
            *own -= counted;
            *left -= counted;
        }
    }
    times
}

pub(crate) fn finish(steps: Vec<Step>, total_ms: Option<f64>) -> PlanReport {
    let times = measure(&steps);
    let work: f64 = times.iter().filter_map(|time| time.own).sum();
    let share = |own: f64| if work > 0.0 { own / work } else { 0.0 };
    let slowest = times
        .iter()
        .enumerate()
        .filter_map(|(index, time)| Some((index, time.own?)))
        .filter(|(_, own)| *own > 0.0)
        .max_by(|(_, left), (_, right)| left.total_cmp(right))
        .map(|(index, _)| index);
    let total = total_ms.unwrap_or_else(|| {
        steps
            .iter()
            .zip(&times)
            .filter(|(step, _)| step.node.depth == 0)
            .map(|(_, time)| time.with_children)
            .sum()
    });
    let mut summary = format!("{} Ran in {}.", step_count(steps.len()), time_text(total));
    let nodes = steps
        .into_iter()
        .zip(times)
        .enumerate()
        .map(|(index, (step, time))| {
            let slow = slowest == Some(index);
            let mut node = step.node;
            node.timing = step.raw.map(|raw| {
                node.rows = expected_rows(&node.rows, raw.loops);
                step_timing(&raw, time, share, slow)
            });
            node
        })
        .collect::<Vec<_>>();
    if let Some(node) = slowest.and_then(|index| nodes.get(index))
        && let Some(timing) = &node.timing
    {
        let target = match node.target.as_str() {
            "" => String::new(),
            target => format!(" on {target}"),
        };
        summary.push_str(&format!(
            " Slowest: {}{target}, {}.",
            node.operation,
            share_text(timing.share)
        ));
    }
    PlanReport { nodes, summary }
}

fn expected_rows(estimate: &str, loops: f64) -> String {
    match estimate.parse::<f64>() {
        Ok(rows) => (rows * loops.max(1.0)).round().to_string(),
        Err(_) => estimate.to_owned(),
    }
}

fn step_timing(
    raw: &RawTiming,
    time: Measured,
    share: impl Fn(f64) -> f64,
    slowest: bool,
) -> StepTiming {
    if raw.loops == 0.0 {
        return StepTiming {
            time: "Did not run".into(),
            description: "The database did not need this step.".into(),
            ..StepTiming::default()
        };
    }
    let mut description = Vec::new();
    if let Some(own) = time.own {
        let part = share_text(share(own));
        description.push(format!("This step took {}, {part}.", time_text(own)));
        if time.with_children > own {
            let all = time_text(time.with_children);
            description.push(format!("With the steps below it: {all}."));
        }
    }
    if raw.loops > 1.0 {
        description.push(format!("It ran {} times.", raw.loops.round()));
    }
    StepTiming {
        time: time.own.map(time_text).unwrap_or_default(),
        share: time.own.map(share).unwrap_or_default(),
        slowest,
        rows: raw
            .rows
            .map(|rows| rows.round().to_string())
            .unwrap_or_default(),
        description: description.join(" "),
    }
}

fn share_text(share: f64) -> String {
    let percent = share * 100.0;
    if percent > 0.0 && percent < 1.0 {
        "less than 1% of the time".into()
    } else {
        format!("{percent:.0}% of the time")
    }
}

pub(crate) fn time_text(ms: f64) -> String {
    if ms >= 59_950.0 {
        let seconds = (ms / 1000.0).round();
        return format!("{} min {} s", (seconds / 60.0).floor(), seconds % 60.0);
    }
    if ms >= 999.5 {
        return format!("{:.2} s", ms / 1000.0);
    }
    if ms >= 9.995 {
        return format!("{ms:.0} ms");
    }
    if ms >= 0.0095 || ms == 0.0 {
        return format!("{ms:.2} ms");
    }
    "< 0.01 ms".into()
}
