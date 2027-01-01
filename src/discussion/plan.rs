use super::{Delivery, Discussion};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

const LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    provider: String,
    run: String,
    attempt: u64,
    head: String,
    base: String,
    tested: String,
    iteration: Option<u64>,
    summary: String,
    owned: Vec<(u64, String)>,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid discussion input")
}

impl Input {
    fn discussion(&self) -> io::Result<Discussion> {
        let revisions = [&self.head, &self.base, &self.tested];
        if self.head == self.base
            || !revisions
                .into_iter()
                .all(|v| crate::github::repository::is_object_id(v))
        {
            return Err(invalid());
        }
        let tested = match (self.provider.as_str(), self.iteration) {
            ("azure", Some(n)) if n > 0 => format!("{}-i{n}", self.tested),
            ("source" | "github", None) if self.tested == self.head => self.tested.clone(),
            _ => return Err(invalid()),
        };
        Discussion::new(
            &self.provider,
            &self.run,
            &self.head,
            &self.base,
            &tested,
            self.attempt,
        )
        .ok_or_else(invalid)
    }
}

pub(crate) fn run() -> io::Result<u8> {
    let mut bytes = Vec::new();
    io::stdin().take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid());
    }
    let input: Input = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let discussion = input.discussion()?;
    let body = discussion.render(&input.summary);
    if body.len() > 32_000 || input.summary.trim().is_empty() {
        return Err(invalid());
    }
    let owned = input.owned.iter().map(|(id, text)| (*id, text.as_str()));
    let plan = match discussion.reconcile(owned, &body) {
        Delivery::Create => json!({"action":"create","body":body}),
        Delivery::Replace(id) => json!({"action":"replace","id":id,"body":body}),
        Delivery::Unchanged => json!({"action":"unchanged"}),
        Delivery::Conflict => return Err(invalid()),
    };
    println!("{plan}");
    Ok(0)
}
