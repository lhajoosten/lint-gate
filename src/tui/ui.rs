use super::review::{Entry, Review, safe};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Layout},
    style::{Modifier, Style},
    widgets::{Block, List, ListState, Paragraph, Wrap},
};

const GROUPS: [&str; 3] = ["engine", "severity", "location"];
const LEVELS: [&str; 4] = ["all", "error", "warn", "gap"];
const DELTAS: [char; 4] = ['*', '+', '-', '='];
const HELP: &str = "j/k or arrows move | PgUp/PgDn jump | Home/End\nTab checks & policy | Enter detail | Esc back\nf severity | g group | d differences | / search\n+ only current  - only prior  = both  * all\nA prior-only observation does not prove a fix.\nq or Ctrl-C exit | ? help";
#[derive(Default)]
pub(super) struct State {
    index: usize,
    count: usize,
    level: usize,
    group: usize,
    delta: usize,
    offset: u16,
    checks: bool,
    search: bool,
    details: bool,
    help: bool,
    filter: String,
}
impl State {
    fn select<'a>(&self, data: &'a Review) -> Vec<&'a Entry> {
        let entries = if self.checks {
            &data.checks
        } else {
            &data.rows
        };
        let query = self.filter.to_lowercase();
        let mut rows: Vec<_> = entries
            .iter()
            .filter(|e| {
                self.accept(e)
                    && (query.is_empty()
                        || e.title.to_lowercase().contains(&query)
                        || e.detail.to_lowercase().contains(&query))
            })
            .collect();
        if !self.checks {
            match self.group {
                0 => rows.sort_by_key(|e| &e.job),
                1 => rows.sort_by_key(|e| &e.level),
                _ => rows.sort_by_key(|e| &e.location),
            }
        }
        rows
    }
    fn accept(&self, e: &Entry) -> bool {
        self.checks
            || ((self.level == 0 || e.level == LEVELS[self.level])
                && (self.delta == 0 || e.mark == DELTAS[self.delta]))
    }
    fn navigate(&mut self, c: KeyCode) {
        let by = match c {
            KeyCode::Up | KeyCode::Char('k') => -1,
            KeyCode::Down | KeyCode::Char('j') => 1,
            KeyCode::PageUp => -10,
            KeyCode::PageDown => 10,
            KeyCode::Home => -65535,
            KeyCode::End => 65535,
            _ => return,
        };
        if self.details || self.help {
            self.offset = (i32::from(self.offset) + by).clamp(0, 65535) as u16;
        } else {
            self.index = self
                .index
                .saturating_add_signed(by as isize)
                .min(self.count.saturating_sub(1));
        }
    }
    pub fn key(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return false;
        }
        let c = key.code;
        if c == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return true;
        }
        if self.search {
            self.query(c);
            return false;
        }
        if c == KeyCode::Char('q') {
            return true;
        }
        if matches!(c, KeyCode::Esc | KeyCode::Char('?') | KeyCode::Enter) {
            self.toggle(c);
        } else if self.details || self.help {
            self.navigate(c)
        } else {
            self.command(c);
        }
        false
    }
    fn query(&mut self, c: KeyCode) {
        match c {
            KeyCode::Esc => {
                self.filter.clear();
                self.search = false
            }
            KeyCode::Enter => self.search = false,
            KeyCode::Backspace => {
                self.filter.pop();
            }
            KeyCode::Char(x) if !x.is_control() && self.filter.len() < 120 => self.filter.push(x),
            _ => {}
        }
        self.index = 0;
    }
    fn toggle(&mut self, c: KeyCode) {
        self.offset = 0;
        match c {
            KeyCode::Char('?') => self.help = !self.help,
            _ if self.help => self.help = false,
            KeyCode::Enter if self.count > 0 => self.details = !self.details,
            _ if self.details => self.details = false,
            _ => {
                self.level = 0;
                self.delta = 0;
                self.filter.clear();
                self.index = 0;
            }
        }
    }
    fn command(&mut self, c: KeyCode) {
        match c {
            KeyCode::Tab | KeyCode::BackTab => {
                self.checks = !self.checks;
                self.filter.clear();
            }
            KeyCode::Char('/') => self.search = true,
            KeyCode::Char('g') => self.group = (self.group + 1) % GROUPS.len(),
            KeyCode::Char('f') => self.level = (self.level + 1) % LEVELS.len(),
            KeyCode::Char('d') => self.delta = (self.delta + 1) % DELTAS.len(),
            _ => return self.navigate(c),
        }
        self.index = 0;
    }
    fn footer(&self) -> String {
        if self.search {
            return format!("Search /{} | Enter accept, Esc clear", safe(&self.filter));
        }
        format!(
            "{} / {}  {}  f:{} g:{} d:{}  /{}  ? help  q quit",
            (self.index + 1).min(self.count),
            self.count,
            if self.checks {
                "Tab findings"
            } else {
                "Tab checks"
            },
            LEVELS[self.level],
            GROUPS[self.group],
            DELTAS[self.delta],
            safe(&self.filter)
        )
    }
    pub fn draw(&mut self, f: &mut Frame, data: &Review) {
        let area = f.area();
        if area.width < 40 || area.height < 7 {
            f.render_widget(Paragraph::new("Resize to 40x7 | q quit"), area);
            return;
        }
        let rows = self.select(data);
        self.count = rows.len();
        self.index = self.index.min(self.count.saturating_sub(1));
        let [top, content, bottom] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(4),
            Constraint::Length(1),
        ])
        .areas(area);
        f.render_widget(Paragraph::new(format!("Lint Gate | {}", data.heading)), top);
        f.render_widget(Paragraph::new(self.footer()), bottom);
        let selected = rows.get(self.index);
        if self.help {
            self.offset = detail(f, content, "Keyboard", HELP, self.offset);
        } else if let Some(e) = selected.filter(|_| self.details) {
            self.offset = detail(
                f,
                content,
                "Detail",
                &format!("{}\n{}", e.title, e.detail),
                self.offset,
            );
        } else {
            self.list(f, content, &rows);
        }
    }

    fn list(&self, f: &mut Frame, content: ratatui::layout::Rect, rows: &[&Entry]) {
        let selected = rows.get(self.index);
        let list_area = if content.width >= 96 {
            let [left, right] =
                Layout::horizontal([Constraint::Percentage(53), Constraint::Percentage(47)])
                    .areas(content);
            if let Some(e) = selected {
                detail(f, right, "Evidence", &e.detail, 0);
            }
            left
        } else {
            content
        };
        let title = if rows.is_empty() {
            "No matching entries"
        } else if self.checks {
            "Checks and policy"
        } else {
            "Findings"
        };
        let list = List::new(rows.iter().map(|e| e.title.as_str()))
            .block(Block::bordered().title(title))
            .highlight_symbol("> ")
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED));
        f.render_stateful_widget(
            list,
            list_area,
            &mut ListState::default().with_selected(Some(self.index)),
        );
    }
}
fn detail(f: &mut Frame, area: ratatui::layout::Rect, title: &str, text: &str, offset: u16) -> u16 {
    let p = Paragraph::new(text)
        .wrap(Wrap { trim: false })
        .block(Block::bordered().title(title));
    let last = p
        .line_count(area.width)
        .saturating_sub(usize::from(area.height));
    let offset = offset.min(u16::try_from(last).unwrap_or(u16::MAX));
    f.render_widget(p.scroll((offset, 0)), area);
    offset
}

#[cfg(test)]
mod tests;
