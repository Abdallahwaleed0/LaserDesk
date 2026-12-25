//! Variable text: `{serial:start=1000,width=5}`, `{date:%d/%m/%Y}`, `{line:parts.csv,col=2}` ...
//! The syntax is the same as in the Python version, so existing projects keep working.

use crate::{Error, Result, err};
use chrono::{Datelike, NaiveDateTime, NaiveTime, format::Item, format::StrftimeItems};
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// What can be written inside braces, for the help window.
pub const HELP: &str = "\
Write these inside braces in any text or code:

{serial}                  serial number, as set under Serial numbers
{serial:start=1000,step=1,width=6,every=1,reset=0,offset=0}
                          first number, step, digits (filled with zeros),
                          count on every N marks, start again after N (0 = never),
                          extra steps (used by array copies)
{count}                   marks finished so far
{date}  {date:%Y-%m-%d}   today's date
{time}  {time:%H:%M:%S}   the time now
{julian}                  day of the year (001 to 366)
{week}                    week number
{shift:A=06:00-14:00;B=14:00-22:00;C=22:00-06:00}
                          letter of the shift at this time
{line:parts.csv}          next line of a text or CSV file
{line:parts.csv,col=2,start=0,sep=,}
                          one column of a CSV file, starting at row `start`
{field:cert_no}  or  {cert_no}
                          a value sent by the website for this tag (templates)
{{  and  }}               the braces themselves

Date and time letters: %d day, %m month, %Y year, %y short year,
%H hour, %M minute, %S second, %j day of the year.";

/// The most used ones, for the list next to a text.
pub const COMMON: [(&str, &str); 8] = [
    ("Serial number", "{serial}"),
    ("Date", "{date:%d/%m/%Y}"),
    ("Time", "{time:%H:%M}"),
    ("Finished marks", "{count}"),
    ("Day of the year", "{julian}"),
    ("Week", "{week}"),
    ("Shift letter", "{shift:A=06:00-14:00;B=14:00-22:00;C=22:00-06:00}"),
    ("Value from the website", "{field:name}"),
];

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\{|\}\}|\{([a-zA-Z_][a-zA-Z0-9_]*)(?::([^{}]*))?\}").expect("valid pattern")
});
static ARG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|,)\s*([a-zA-Z_]+)=").expect("valid pattern"));

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SerialDefaults {
    pub start: i64,
    pub step: i64,
    pub width: i64,
    pub every: i64,
    pub reset: i64,
}

impl Default for SerialDefaults {
    fn default() -> Self {
        Self {
            start: 1,
            step: 1,
            width: 0,
            every: 1,
            reset: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Variables {
    /// Completed marks; drives serial numbers and data-file lines.
    pub mark_count: i64,
    pub now: NaiveDateTime,
    pub base_dir: PathBuf,
    pub serial: SerialDefaults,
    pub fields: BTreeMap<String, String>,
}

impl Default for Variables {
    fn default() -> Self {
        Self {
            mark_count: 0,
            now: chrono::Local::now().naive_local(),
            base_dir: PathBuf::new(),
            serial: SerialDefaults::default(),
            fields: BTreeMap::new(),
        }
    }
}

/// `"a=1,b=2"` as a map; text before the first `name=` is stored under `"_"`.
fn args(text: Option<&str>) -> HashMap<&str, &str> {
    let mut out = HashMap::new();
    let Some(text) = text else { return out };
    let found: Vec<_> = ARG
        .captures_iter(text)
        .filter_map(|c| Some((c.get(0)?, c.get(1)?)))
        .collect();
    let first = found.first().map_or(text.len(), |(m, _)| m.start());
    if first > 0 {
        out.insert("_", &text[..first]);
    }
    for (i, (whole, name)) in found.iter().enumerate() {
        let end = found.get(i + 1).map_or(text.len(), |(m, _)| m.start());
        out.insert(name.as_str(), &text[whole.end()..end]);
    }
    out
}

fn number(a: &HashMap<&str, &str>, key: &str, default: i64) -> Result<i64> {
    match a.get(key) {
        None => Ok(default),
        Some(v) => v
            .trim()
            .parse()
            .map_err(|_| Error(format!("\"{key}={v}\" in the variable text is not a whole number"))),
    }
}

impl Variables {
    fn serial(&self, arg: Option<&str>) -> Result<String> {
        let a = args(arg);
        let d = &self.serial;
        let (start, step) = (number(&a, "start", d.start)?, number(&a, "step", d.step)?);
        let width = number(&a, "width", d.width)?.clamp(0, 100) as usize;
        let mut n = self.mark_count / number(&a, "every", d.every)?.max(1);
        let reset = number(&a, "reset", d.reset)?;
        if reset > 0 {
            n %= reset;
        }
        n += number(&a, "offset", 0)?;
        let value = n
            .checked_mul(step)
            .and_then(|v| v.checked_add(start))
            .ok_or_else(|| Error("The serial number is too large".into()))?;
        let mut digits = match a.get("fmt").copied() {
            Some("hex") => format!("{:X}", value.unsigned_abs()),
            Some("HEX36") => base36(value.unsigned_abs()),
            _ => value.unsigned_abs().to_string(),
        };
        let sign = if value < 0 { "-" } else { "" };
        while digits.len() + sign.len() < width {
            digits.insert(0, '0');
        }
        let part = |k| a.get(k).copied().unwrap_or("");
        Ok(format!("{}{sign}{digits}{}", part("prefix"), part("suffix")))
    }

    fn time(&self, format: &str) -> Result<String> {
        let items: Vec<Item> = StrftimeItems::new(format).collect();
        let mut out = String::new();
        if items.contains(&Item::Error)
            || write!(out, "{}", self.now.format_with_items(items.iter())).is_err()
        {
            return err(format!("\"{format}\" is not a valid date or time format"));
        }
        Ok(out)
    }

    fn shift(&self, arg: Option<&str>) -> String {
        let now = self.now.time();
        let time = |s: &str| NaiveTime::parse_from_str(s.trim(), "%H:%M").ok();
        for item in arg.unwrap_or("").split(';') {
            let Some((name, (a, b))) = item
                .split_once('=')
                .and_then(|(n, r)| Some((n, r.split_once('-')?)))
            else {
                continue;
            };
            let (Some(a), Some(b)) = (time(a), time(b)) else {
                continue;
            };
            // a shift such as 22:00-06:00 runs over midnight
            let on = if a <= b {
                a <= now && now < b
            } else {
                now >= a || now < b
            };
            if on {
                return name.trim().into();
            }
        }
        String::new()
    }

    fn line(&self, arg: Option<&str>) -> Result<String> {
        let a = args(arg);
        let Some(name) = a.get("_").or_else(|| a.get("file")) else {
            return Ok(String::new());
        };
        let path = self.base_dir.join(name);
        let data = std::fs::read_to_string(&path)
            .map_err(|e| Error(format!("The data file {} could not be read: {e}", path.display())))?;
        let data = data.trim_start_matches('\u{feff}');
        let sep = a.get("sep").and_then(|s| s.chars().next()).unwrap_or(',');
        let is_csv = a.contains_key("sep")
            || Path::new(name)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
        let rows = if is_csv {
            csv_rows(data, sep)
        } else {
            data.lines().map(|l| vec![l.to_string()]).collect()
        };
        let mut i = number(&a, "start", 0)? + self.mark_count;
        if matches!(a.get("wrap").copied(), Some("1" | "true" | "yes")) && !rows.is_empty() {
            i = i.rem_euclid(rows.len() as i64);
        }
        let col = number(&a, "col", 0)?;
        Ok(usize::try_from(i)
            .ok()
            .and_then(|i| rows.get(i))
            .and_then(|r| r.get(usize::try_from(col).ok()?))
            .cloned()
            .unwrap_or_default())
    }

    fn field(&self, key: &str) -> Option<&String> {
        lookup(&self.fields, key)
    }

    fn token(&self, c: &Captures) -> Result<String> {
        let whole = &c[0];
        if whole == "{{" || whole == "}}" {
            return Ok(whole[..1].into());
        }
        let name = c[1].to_ascii_lowercase();
        let arg = c.get(2).map(|m| m.as_str());
        let value = match arg {
            Some(a) if name == "field" => self.field(a.trim()),
            None => self.field(&c[1]),
            Some(_) => None,
        };
        if let Some(v) = value {
            return Ok(v.clone());
        }
        let given = arg.filter(|a| !a.is_empty());
        Ok(match name.as_str() {
            "serial" | "sn" => self.serial(arg)?,
            "count" => self.mark_count.to_string(),
            "date" => self.time(given.unwrap_or("%Y-%m-%d"))?,
            "time" => self.time(given.unwrap_or("%H:%M:%S"))?,
            "julian" => format!("{:03}", self.now.ordinal()),
            "week" => format!("{:02}", self.now.iso_week().week()),
            "year" => self.time(if arg == Some("2") { "%y" } else { "%Y" })?,
            "shift" => self.shift(arg),
            "line" => self.line(arg)?,
            _ => whole.into(), // not ours: leave it as typed
        })
    }

    /// Replace every variable in `text`.
    pub fn expand(&self, text: &str) -> Result<String> {
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for c in TOKEN.captures_iter(text) {
            let m = c.get(0).expect("group 0 always exists");
            out.push_str(&text[last..m.start()]);
            out.push_str(&self.token(&c)?);
            last = m.end();
        }
        out.push_str(&text[last..]);
        Ok(out)
    }
}

/// Values sent by a website. `{name}` and `{field:name}` ask for them.
fn lookup<'a>(fields: &'a BTreeMap<String, String>, key: &str) -> Option<&'a String> {
    fields.get(key).or_else(|| fields.iter().find(|(k, _)| k.to_lowercase() == key.to_lowercase()).map(|(_, v)| v))
}

/// The website values a text asks for.
pub fn field_names(text: &str) -> Vec<String> {
    const OWN: [&str; 10] = ["serial", "sn", "count", "date", "time", "julian", "week", "year", "shift", "line"];
    TOKEN.captures_iter(text).filter_map(|c| {
        let (name, arg) = (c.get(1)?.as_str(), c.get(2).map(|m| m.as_str().trim()));
        match arg {
            Some(a) if name.eq_ignore_ascii_case("field") => Some(a.into()),
            None if !OWN.contains(&name.to_ascii_lowercase().as_str()) => Some(name.into()),
            _ => None,
        }
    }).collect()
}

/// Put website values into a text for good. Serial numbers and dates stay variable.
pub fn fill_fields(text: &str, fields: &BTreeMap<String, String>) -> String {
    TOKEN.replace_all(text, |c: &Captures| {
        let arg = c.get(2).map(|m| m.as_str().trim());
        let value = c.get(1).and_then(|n| match arg {
            Some(a) if n.as_str().eq_ignore_ascii_case("field") => lookup(fields, a),
            None => lookup(fields, n.as_str()),
            _ => None,
        });
        value.map_or_else(|| c[0].into(), |v| v.replace('{', "{{").replace('}', "}}"))
    }).into_owned()
}

/// Make every serial number in `text` count `n` ahead, for copies.
pub fn offset_serials(text: &str, n: i64) -> String {
    TOKEN.replace_all(text, |c: &Captures| {
        let Some(name) = c.get(1).map(|m| m.as_str()).filter(|m| ["serial", "sn"].contains(&m.to_ascii_lowercase().as_str())) else {
            return c[0].to_string();
        };
        let args = c.get(2).map_or("", |m| m.as_str());
        let mut args: Vec<_> = args.split(',').filter(|a| !a.is_empty() && !a.trim().starts_with("offset=")).map(String::from).collect();
        args.push(format!("offset={n}"));
        format!("{{{name}:{}}}", args.join(","))
    }).into_owned()
}

pub fn has_variables(text: &str) -> bool {
    TOKEN.is_match(text)
}

/// True when the text is different on every mark.
pub fn uses_mark_count(text: &str) -> bool {
    TOKEN.captures_iter(text).any(|c| {
        c.get(1).is_some_and(|n| {
            matches!(
                n.as_str().to_ascii_lowercase().as_str(),
                "serial" | "sn" | "count" | "line"
            )
        })
    })
}

fn base36(mut n: u64) -> String {
    let mut out = Vec::new();
    loop {
        out.push(char::from_digit((n % 36) as u32, 36).map_or('0', |c| c.to_ascii_uppercase()));
        n /= 36;
        if n == 0 {
            return out.iter().rev().collect();
        }
    }
}

fn csv_rows(data: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = vec![String::new()];
    let mut quoted = false;
    let mut chars = data.chars().peekable();
    while let Some(c) = chars.next() {
        let cell = row.last_mut().expect("a row always has a cell");
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            '\r' if !quoted => {}
            '\n' if !quoted => rows.push(std::mem::replace(&mut row, vec![String::new()])),
            c if c == sep && !quoted => row.push(String::new()),
            c => cell.push(c),
        }
    }
    if row.len() > 1 || !row[0].is_empty() {
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(count: i64) -> Variables {
        Variables {
            mark_count: count,
            now: chrono::NaiveDate::from_ymd_opt(2026, 3, 5)
                .unwrap()
                .and_hms_opt(23, 4, 9)
                .unwrap(),
            ..Default::default()
        }
    }

    #[test]
    fn expands_like_the_python_version() {
        let v = vars(7);
        for (text, want) in [
            ("SN-{serial:start=1000,width=6}", "SN-001007"),
            ("{serial:start=5,step=10,every=2}", "35"),
            ("{serial:start=1,reset=5}", "3"),
            ("{serial:start=250,fmt=hex}", "101"),
            ("{sn:start=1290,fmt=HEX36}", "101"),
            ("{serial:prefix=A,suffix=Z}", "A8Z"),
            ("{date} {date:%d/%m/%y} {time}", "2026-03-05 05/03/26 23:04:09"),
            ("{julian} {week} {year} {year:2}", "064 10 2026 26"),
            ("{shift:A=06:00-14:00;C=22:00-06:00}", "C"),
            ("{{x}} {unknown}", "{x} {unknown}"),
        ] {
            assert_eq!(v.expand(text).unwrap(), want, "{text}");
        }
    }

    #[test]
    fn bad_settings_are_reported() {
        assert!(vars(0).expand("{serial:width=abc}").is_err());
        assert!(vars(0).expand("{date:%Q!}").is_err());
        assert!(vars(0).expand("{line:/no/such/file.csv}").is_err());
    }

    #[test]
    fn csv_quotes() {
        let rows = csv_rows("a,\"b,\"\"c\"\"\"\r\nd,e\n", ',');
        assert_eq!(rows, [["a", "b,\"c\""], ["d", "e"]]);
    }

    #[test]
    fn website_values_are_filled_in_for_good() {
        let f = BTreeMap::from([("cert_no".to_string(), "A{1}".to_string()), ("customer".into(), "بغداد".into())]);
        let t = "No {cert_no} {{x}} {field:Customer} {serial} {phone}";
        assert_eq!(fill_fields(t, &f), "No A{{1}} {{x}} بغداد {serial} {phone}");
        assert_eq!(field_names(t), ["cert_no", "Customer", "phone"]);
    }
}
