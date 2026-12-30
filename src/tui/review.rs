use super::model::{Page, Row};
use std::io::{self, Write};

pub(super) fn safe(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_control()
            || matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{feff}')
        {
            out.extend(c.escape_unicode());
        } else if c == '\\' {
            out.push_str("\\\\");
        } else {
            out.push(c);
        }
    }
    out
}

pub(super) struct Entry {
    pub mark: char,
    pub level: String,
    pub job: String,
    pub location: String,
    pub title: String,
    pub detail: String,
}
impl Entry {
    fn new(mark: char, r: Row) -> Self {
        let title = safe(&format!(
            "{mark} {}  {}  {}  {}",
            r.level, r.job, r.rule, r.location
        ));
        Self {
            mark,
            title,
            job: r.job,
            level: r.level,
            location: r.location,
            detail: safe(&r.detail),
        }
    }
}

pub(super) struct Review {
    pub heading: String,
    pub checks: Vec<Entry>,
    pub rows: Vec<Entry>,
    pub code: u8,
}
impl Review {
    pub fn new(now: Page, prior: Option<Page>) -> Self {
        let mut heading = format!(
            "{} | unverified | {}",
            safe(&now.status),
            safe(&now.candidate)
        );
        if prior.is_some() {
            heading.push_str(" | + current  - prior  = both");
        }
        let mut checks = Vec::new();
        for (label, page) in [("Current", Some(&now)), ("Prior", prior.as_ref())] {
            if let Some(p) = page {
                checks.push(summary(
                    label,
                    "revision",
                    &format!(
                        "{} | {} -> {} | plan {}",
                        p.status, p.base, p.candidate, p.digest
                    ),
                ));
                for (id, detail) in &p.checks {
                    checks.push(summary(label, id, detail));
                }
            }
        }
        let rows = match prior {
            None => now.rows.into_iter().map(|r| Entry::new(' ', r)).collect(),
            Some(old) => compare(now.rows, old.rows),
        };
        Self {
            heading,
            checks,
            rows,
            code: now.code,
        }
    }
    pub fn print(&self, mut output: impl Write) -> io::Result<()> {
        writeln!(output, "Lint Gate | {}", self.heading)?;
        for entry in self.checks.iter().chain(&self.rows) {
            writeln!(output, "{}\n  {}", entry.title, entry.detail)?;
        }
        Ok(())
    }
}
fn summary(label: &str, id: &str, detail: &str) -> Entry {
    let status = detail.split(" | ").next().unwrap_or_default();
    let title = safe(&format!(
        "{label}  {id}  {}",
        status.chars().take(80).collect::<String>()
    ));
    Entry {
        mark: ' ',
        level: String::new(),
        job: String::new(),
        location: String::new(),
        title,
        detail: safe(detail),
    }
}

// Pair exact sorted rows once so duplicates retain their multiplicity.
fn compare(current: Vec<Row>, prior: Vec<Row>) -> Vec<Entry> {
    let mut a = current.into_iter().peekable();
    let mut b = prior.into_iter().peekable();
    let mut result = Vec::new();
    loop {
        let (mark, row) = match (a.peek(), b.peek()) {
            (None, None) => break,
            (Some(x), Some(y)) if x == y => {
                b.next();
                ('=', a.next())
            }
            (Some(x), Some(y)) if x > y => ('-', b.next()),
            (None, _) => ('-', b.next()),
            _ => ('+', a.next()),
        };
        if let Some(r) = row {
            result.push(Entry::new(mark, r));
        }
    }
    result
}
