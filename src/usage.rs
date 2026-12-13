//! Local usage analytics: parses the server's usage events, keeps a bounded history on disk and
//! rolls it up into per-model/provider/key totals plus rolling 5h/7d quota windows.

use std::collections::{BTreeMap, HashSet};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// One request recorded from the server's usage queue.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UsageEvent {
    /// When it happened, in unix seconds, when the server reported a parseable time.
    #[serde(default)]
    pub at: Option<f64>,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub input: u64,
    #[serde(default)]
    pub output: u64,
}

/// Request and token counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Totals {
    pub requests: u64,
    pub input: u64,
    pub output: u64,
}

impl Totals {
    pub fn tokens(&self) -> u64 {
        self.input.saturating_add(self.output)
    }

    fn merge(&mut self, other: Totals) {
        self.requests = self.requests.saturating_add(other.requests);
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
    }
}

/// Totals for one group (a model, provider or key).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Breakdown {
    pub label: String,
    pub totals: Totals,
}

/// The rolled-up usage shown on the Usage page.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Summary {
    pub events: usize,
    /// How many events carried a timestamp (only those count toward the windows).
    pub timed: usize,
    pub last5h: Totals,
    pub last7d: Totals,
    pub by_model: Vec<Breakdown>,
    pub by_provider: Vec<Breakdown>,
    pub by_key: Vec<Breakdown>,
}

const FIVE_HOURS: f64 = 5.0 * 3600.0;
const SEVEN_DAYS: f64 = 7.0 * 24.0 * 3600.0;
/// Events slightly in the future (clock skew) still count.
const FUTURE_SLACK: f64 = 60.0;

/// Rolls a slice of events up into the page summary as of `now` (unix seconds).
pub fn summarize(events: &[UsageEvent], now: f64) -> Summary {
    let mut s = Summary { events: events.len(), ..Summary::default() };
    let mut models: BTreeMap<String, Totals> = BTreeMap::new();
    let mut providers: BTreeMap<String, Totals> = BTreeMap::new();
    let mut keys: BTreeMap<String, Totals> = BTreeMap::new();
    for event in events {
        let totals = Totals { requests: 1, input: event.input, output: event.output };
        if let Some(at) = event.at {
            s.timed += 1;
            let age = now - at;
            if age <= FIVE_HOURS && age >= -FUTURE_SLACK {
                s.last5h.merge(totals);
            }
            if age <= SEVEN_DAYS && age >= -FUTURE_SLACK {
                s.last7d.merge(totals);
            }
        }
        models.entry(label(&event.model)).or_default().merge(totals);
        providers.entry(label(&event.provider)).or_default().merge(totals);
        keys.entry(label(&event.key)).or_default().merge(totals);
    }
    s.by_model = ranked(models);
    s.by_provider = ranked(providers);
    s.by_key = ranked(keys);
    s
}

fn label(value: &str) -> String {
    if value.trim().is_empty() { crate::t!("usage.unknown").to_string() } else { value.to_string() }
}

/// Groups sorted by requests (desc), then label, so rows are stable between frames.
fn ranked(groups: BTreeMap<String, Totals>) -> Vec<Breakdown> {
    let mut out: Vec<Breakdown> = groups.into_iter().map(|(label, totals)| Breakdown { label, totals }).collect();
    out.sort_by(|a, b| b.totals.requests.cmp(&a.totals.requests).then_with(|| a.label.cmp(&b.label)));
    out
}

/// Parses one server event, tolerating different field names and nesting.
pub fn from_value(v: &serde_json::Value) -> Option<UsageEvent> {
    let obj = v.as_object()?;
    let at = text(obj, &["timestamp", "time", "at", "created_at", "date", "ts"]).and_then(|s| parse_time(&s)).or_else(|| {
        number(obj, &["timestamp", "time", "at", "ts", "unix"]).map(normalize_epoch)
    }).filter(|at| at.is_finite());
    let model = text(obj, &["model", "model_name", "model_id"]).unwrap_or_default();
    let provider = text(obj, &["provider", "channel", "source", "type"]).unwrap_or_default();
    let key = text(obj, &["api_key", "key", "auth_index", "auth", "account"]).unwrap_or_default();
    let nested = obj.get("usage").or_else(|| obj.get("tokens"));
    let input = tokens(obj, nested, &["input_tokens", "prompt_tokens", "input", "in"]).unwrap_or(0);
    let output = tokens(obj, nested, &["output_tokens", "completion_tokens", "output", "out"]).unwrap_or(0);
    Some(UsageEvent { at, model, provider, key, input, output })
}

/// The first of `keys` present as a string, or a scalar rendered as text.
fn text(obj: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        match obj.get(*key) {
            Some(serde_json::Value::String(s)) if !s.is_empty() => return Some(s.clone()),
            Some(serde_json::Value::Number(n)) => return Some(n.to_string()),
            _ => {}
        }
    }
    None
}

fn number(obj: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| obj.get(*key).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))))
}

/// A token count, from the event itself or its nested usage/tokens object.
fn tokens(
    obj: &serde_json::Map<String, serde_json::Value>,
    nested: Option<&serde_json::Value>,
    keys: &[&str],
) -> Option<u64> {
    let direct = keys.iter().find_map(|key| obj.get(*key).and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64))));
    direct.or_else(|| {
        let inner = nested?.as_object()?;
        keys.iter().find_map(|key| inner.get(*key).and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64))))
    })
}

/// Epoch values may arrive in seconds, millis or micros.
fn normalize_epoch(v: f64) -> f64 {
    if v > 1e15 {
        v / 1e6
    } else if v > 1e12 {
        v / 1e3
    } else {
        v
    }
}

/// Parses a unix-seconds string, an RFC 3339 timestamp (`2026-01-02T03:04:05Z`,
/// optional fraction and `+HH:MM` offset) or a bare date.
pub fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim();
    if let Ok(v) = s.parse::<f64>() {
        return v.is_finite().then(|| normalize_epoch(v));
    }
    let bytes = s.as_bytes();
    if bytes.len() < 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: i64 = s.get(5..7)?.parse().ok()?;
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let days = match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if !(1..=days).contains(&day) {
        return None;
    }
    let mut unix = days_from_civil(year, month, day) as f64 * 86400.0;
    if bytes.len() == 10 {
        return Some(unix);
    }
    if bytes.len() < 19 || !matches!(bytes[10], b'T' | b't' | b' ') || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let hour: u8 = s.get(11..13)?.parse().ok()?;
    let minute: u8 = s.get(14..16)?.parse().ok()?;
    let second: u8 = s.get(17..19)?.parse().ok()?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    unix += f64::from(hour) * 3600.0 + f64::from(minute) * 60.0 + f64::from(second);
    let mut rest = s.get(19..)?;
    if let Some(digits) = rest.strip_prefix('.') {
        rest = digits.trim_start_matches(|c: char| c.is_ascii_digit());
        if rest.len() == digits.len() { return None; }
        unix += s.get(19..s.len() - rest.len())?.parse::<f64>().ok()?;
    }
    if !matches!(rest, "" | "Z" | "z") {
        let sign = match rest.as_bytes().first()? { b'+' => 1.0, b'-' => -1.0, _ => return None };
        let (h, m) = rest.get(1..)?.split_once(':')?;
        let h = h.parse::<u8>().ok()?;
        let m = m.parse::<u8>().ok()?;
        if h > 23 || m > 59 { return None; }
        unix -= sign * (f64::from(h) * 3600.0 + f64::from(m) * 60.0);
    }
    Some(unix)
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// How many events the local history keeps.
pub const MAX_EVENTS: usize = 5000;
/// Bound large raw records (headers, usage breakdowns, etc.) as well as record count.
const MAX_BYTES: usize = 32 * 1024 * 1024;

/// The local history file, next to the settings.
pub fn store_path() -> PathBuf {
    crate::profiles::path().with_file_name("usage.jsonl")
}

/// Appends raw server events to the history, skipping duplicates, and trims it to
/// [`MAX_EVENTS`]. Returns how many new events were stored.
pub fn append(values: &[serde_json::Value]) -> std::io::Result<usize> {
    append_to(&store_path(), values)
}

fn read_history(path: &Path) -> std::io::Result<String> {
    let mut file = match std::fs::File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        result => result?,
    };
    if file.metadata()?.len() > MAX_BYTES as u64 {
        use std::io::BufRead;
        // Start one byte early so that a complete first line is never discarded.
        file.seek(SeekFrom::End(-(MAX_BYTES as i64) - 1))?;
        let mut reader = std::io::BufReader::new(file);
        reader.skip_until(b'\n')?;
        return std::io::read_to_string(reader.take(MAX_BYTES as u64));
    }
    std::io::read_to_string(file.take(MAX_BYTES as u64))
}

fn recent_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<_> = text.lines().rev().filter(|l| !l.trim().is_empty()).take(MAX_EVENTS).collect();
    lines.reverse();
    lines
}

pub fn append_to(path: &Path, values: &[serde_json::Value]) -> std::io::Result<usize> {
    let text = read_history(path)?;
    let mut lines = recent_lines(&text);
    let before = lines.len();
    let mut seen: HashSet<_> = lines.iter().copied().collect();
    let incoming: Vec<_> = values.iter().map(ToString::to_string).collect();
    for line in &incoming {
        if seen.insert(line.as_str()) { lines.push(line); }
    }
    let added = lines.len() - before;
    if added == 0 { return Ok(0); }
    let mut remaining = MAX_BYTES;
    let keep = lines.iter().rev().take(MAX_EVENTS).take_while(|line| {
        let Some(left) = remaining.checked_sub(line.len() + 1) else { return false };
        remaining = left;
        true
    }).count();
    if keep == 0 { return Err(std::io::ErrorKind::FileTooLarge.into()); }
    crate::profiles::replace_file(path, |file| {
        let mut writer = BufWriter::new(file);
        for line in &lines[lines.len() - keep..] { writeln!(writer, "{line}")?; }
        writer.flush()
    })?;
    Ok(added.min(keep))
}

/// Reads the stored history back as events.
pub fn load() -> std::io::Result<Vec<UsageEvent>> {
    load_from(&store_path())
}

pub fn load_from(path: &Path) -> std::io::Result<Vec<UsageEvent>> {
    let text = read_history(path)?;
    Ok(recent_lines(&text).into_iter().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok()).filter_map(|v| from_value(&v)).collect())
}

/// Deletes the local history.
pub fn clear() -> std::io::Result<()> {
    clear_at(&store_path())
}

pub fn clear_at(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(at: Option<f64>, model: &str) -> UsageEvent {
        UsageEvent { at, model: model.into(), input: 10, output: 5, ..UsageEvent::default() }
    }

    #[test]
    fn oversized_history_keeps_only_recent_complete_records() {
        let path = std::env::temp_dir().join(format!("cliproxy-history-large-{}.jsonl", std::process::id()));
        let mut file = std::fs::File::create(&path).unwrap();
        file.seek(SeekFrom::Start(MAX_BYTES as u64)).unwrap();
        writeln!(file, "\n{}", json!({"model":"newest"})).unwrap();
        drop(file);
        assert_eq!(load_from(&path).unwrap()[0].model, "newest");
        let items: Vec<_> = (0..=MAX_EVENTS).map(|id| json!({"model":id})).collect();
        assert_eq!(append_to(&path, &items).unwrap(), MAX_EVENTS);
        let events = load_from(&path).unwrap();
        assert_eq!(events.len(), MAX_EVENTS);
        assert_eq!(events[0].model, "1");
        clear_at(&path).unwrap();
    }

    #[test]
    fn parses_flat_and_nested_events() {
        let flat = json!({"timestamp": 1_700_000_000, "model": "gpt-5", "provider": "codex",
            "input_tokens": 120, "output_tokens": 30, "api_key": "k1"});
        let e = from_value(&flat).unwrap();
        assert_eq!(e.at, Some(1_700_000_000.0));
        assert_eq!((e.model.as_str(), e.provider.as_str(), e.key.as_str()), ("gpt-5", "codex", "k1"));
        assert_eq!((e.input, e.output), (120, 30));

        let nested = json!({"time": "2026-01-02T03:04:05Z", "model_name": "claude",
            "usage": {"prompt_tokens": 7, "completion_tokens": 3}});
        let e = from_value(&nested).unwrap();
        assert_eq!(e.at, Some(1_767_323_045.0));
        assert_eq!((e.input, e.output), (7, 3));
    }

    #[test]
    fn time_parsing_accepts_epochs_and_rfc3339() {
        assert_eq!(parse_time("1700000000"), Some(1_700_000_000.0));
        assert_eq!(parse_time("1700000000000"), Some(1_700_000_000.0));
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(parse_time("1970-01-02T01:00:00+01:00"), Some(86400.0));
        assert_eq!(parse_time("not a time"), None);
        assert_eq!(parse_time("1970-01-01T00:00:00.25Z"), Some(0.25));
        assert_eq!(parse_time("2023-02-29"), None);
        assert_eq!(parse_time("2020-01-01T99:00:00Z"), None);
        assert_eq!(parse_time("NaN"), None);
    }

    #[test]
    fn oversized_token_counts_saturate() {
        let e = UsageEvent { input: u64::MAX, ..event(Some(0.0), "test") };
        assert_eq!(summarize(&[e.clone(), e], 0.0).last5h.tokens(), u64::MAX);
    }

    #[test]
    fn windows_split_at_five_hours_and_seven_days() {
        let now = 2_000_000.0;
        let events = vec![
            event(Some(now - 1000.0), "a"),           // in both windows
            event(Some(now - 6.0 * 3600.0), "a"),     // 7d only
            event(Some(now - 8.0 * 86400.0), "b"),    // neither
            event(None, "b"),                        // untimed
        ];
        let s = summarize(&events, now);
        assert_eq!(s.events, 4);
        assert_eq!(s.timed, 3);
        assert_eq!(s.last5h.requests, 1);
        assert_eq!(s.last7d.requests, 2);
        assert_eq!(s.last7d.tokens(), 2 * 15);
        assert_eq!(s.by_model.len(), 2);
        assert_eq!(s.by_model[0].label, "a");
        assert_eq!(s.by_model[0].totals.requests, 2);
    }

    #[test]
    fn store_appends_unique_bounded_lines() {
        let path = std::env::temp_dir().join(format!("cliproxy-gui-usage-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let first = vec![json!({"model": "a", "input_tokens": 1}), json!({"model": "b", "input_tokens": 2})];
        assert_eq!(append_to(&path, &first).unwrap(), 2);
        assert_eq!(append_to(&path, &first).unwrap(), 0);
        assert_eq!(append_to(&path, &[json!({"model": "c", "input_tokens": 3})]).unwrap(), 1);
        let events = load_from(&path).unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[2].model, "c");
        clear_at(&path).unwrap();
        assert!(load_from(&path).unwrap().is_empty());
    }
}
