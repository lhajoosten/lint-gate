//! One provider, repository and PR per inventory. Only pass comments by the
//! verified publishing identity. A marker is a lookup key, never attestation.

mod plan;
pub(crate) use plan::run;

#[derive(Debug, PartialEq)]
pub enum Delivery {
    Create,
    Replace(u64),
    Unchanged,
    Conflict,
}

pub struct Discussion {
    prefix: String,
    revision: String,
    attempt: u64,
}

impl Discussion {
    /// Inputs are trusted provider identifiers, not values from the scan.
    pub fn new(
        provider: &str,
        run: &str,
        head: &str,
        base: &str,
        tested: &str,
        attempt: u64,
    ) -> Option<Self> {
        if attempt == 0
            || ![provider, run, head, base, tested]
                .into_iter()
                .all(valid_id)
        {
            return None;
        }
        Some(Self {
            prefix: format!("<!-- lint-gate:discussion:v2:{provider}:{run}:"),
            revision: format!("{head}:{base}:{tested}"),
            attempt,
        })
    }

    pub fn render(&self, text: &str) -> String {
        format!(
            "{}{}:{} -->\n{text}",
            self.prefix, self.revision, self.attempt
        )
    }

    pub fn reconcile<'a>(
        &self,
        comments: impl Iterator<Item = (u64, &'a str)>,
        body: &str,
    ) -> Delivery {
        let mut matches = comments.filter(|(_, text)| text.starts_with(&self.prefix));
        let Some((id, previous)) = matches.next() else {
            return Delivery::Create;
        };
        if matches.next().is_some() || id == 0 {
            return Delivery::Conflict;
        }
        match self.previous_attempt(previous) {
            None => Delivery::Conflict,
            Some(n) if n > self.attempt || previous == body => Delivery::Unchanged,
            Some(_) => Delivery::Replace(id),
        }
    }

    fn previous_attempt(&self, body: &str) -> Option<u64> {
        body.lines()
            .next()?
            .strip_prefix(&self.prefix)?
            .strip_prefix(&self.revision)?
            .strip_prefix(':')?
            .strip_suffix(" -->")?
            .parse()
            .ok()
            .filter(|n| *n > 0)
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconcile_only_one_verified_run_in_one_pull_request() {
        let id = "12345678-1234-1234-1234-000000000001";
        let key = Discussion::new("source", id, "h", "b", "h", 1).unwrap();
        let old = key.render("incomplete");
        let new = key.render("corrected");
        let other = Discussion::new("azure", "105", "h", "b", "h", 1)
            .unwrap()
            .render("passed");
        let decide = |items: &[(u64, &str)]| key.reconcile(items.iter().copied(), &new);
        assert_eq!(decide(&[(1, &other)]), Delivery::Create);
        assert_eq!(decide(&[(1, &other), (2, &old)]), Delivery::Replace(2));
        assert_eq!(decide(&[(2, &new)]), Delivery::Unchanged);
        assert_eq!(decide(&[(2, &new), (3, &old)]), Delivery::Conflict);
        assert_eq!(decide(&[(0, &old)]), Delivery::Conflict);
        assert_eq!(decide(&[(2, &key.prefix)]), Delivery::Conflict);
        assert!(Discussion::new("x", "1:2", "h", "b", "h", 1).is_none());
        assert!(Discussion::new("x", "1", "h", "b", "h", 0).is_none());
    }
}
