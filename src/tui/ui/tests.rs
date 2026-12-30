use super::*;
use crate::tui::model::{Page, Row};
use ratatui::{Terminal, backend::TestBackend};

fn page(levels: &[&str]) -> Page {
    let rows = levels
        .iter()
        .map(|s| Row {
            job: "web".into(),
            level: s.to_string(),
            rule: "edge".into(),
            location: "x.ts:1".into(),
            detail: "layer → api".into(),
        })
        .collect();
    Page {
        status: "blocking".into(),
        code: 1,
        base: "base".into(),
        candidate: "candidate".into(),
        digest: "plan".into(),
        checks: Default::default(),
        rows,
    }
}
fn press(state: &mut State, key: KeyCode) -> bool {
    state.key(KeyEvent::new(key, KeyModifiers::NONE))
}

#[test]
fn comparisons_pair_duplicates_once() {
    let data = Review::new(page(&["error", "error"]), Some(page(&["error", "warn"])));
    assert_eq!(data.rows.iter().map(|r| r.mark).collect::<String>(), "=+-");
    let mut state = State::default();
    press(&mut state, KeyCode::Char('d'));
    assert_eq!(state.select(&data).len(), 1);
    press(&mut state, KeyCode::Char('d'));
    assert_eq!(state.select(&data)[0].level, "warn");
    press(&mut state, KeyCode::Char('f'));
    assert!(state.select(&data).is_empty());
    press(&mut state, KeyCode::Esc);
    assert_eq!(state.select(&data).len(), 3);
}

#[test]
fn search_includes_detail_and_accepts_literal_shortcuts() {
    let data = Review::new(page(&["error"]), None);
    let mut state = State::default();
    for c in "/APIq".chars() {
        assert!(!press(&mut state, KeyCode::Char(c)));
    }
    assert!(state.select(&data).is_empty());
    press(&mut state, KeyCode::Backspace);
    press(&mut state, KeyCode::Enter);
    assert_eq!(state.select(&data).len(), 1);
    press(&mut state, KeyCode::Tab);
    assert_eq!(state.select(&data)[0].title, "Current  revision  blocking");
}
#[test]
fn resize_clamps_scroll_and_empty_selection() {
    let data = Review::new(page(&[]), None);
    let mut state = State::default();
    let mut t = Terminal::new(TestBackend::new(40, 7)).unwrap();
    t.draw(|f| state.draw(f, &data)).unwrap();
    press(&mut state, KeyCode::End);
    press(&mut state, KeyCode::Enter);
    assert!(!state.details);
    press(&mut state, KeyCode::Char('?'));
    press(&mut state, KeyCode::End);
    t.draw(|f| state.draw(f, &data)).unwrap();
    assert!(state.offset > 0 && state.offset < 20);
    let mut wide = Terminal::new(TestBackend::new(120, 30)).unwrap();
    wide.draw(|f| state.draw(f, &data)).unwrap();
    assert_eq!(state.offset, 0);
}

#[test]
fn escapes_are_distinct_from_literal_text() {
    assert_eq!(safe("\x1b\n\u{202e}"), r"\u{1b}\u{a}\u{202e}");
    assert_ne!(safe("\x1b"), safe(r"\u{1b}"));
    assert_eq!(safe("über → 模型"), "über → 模型");
}
#[test]
fn key_release_cannot_quit() {
    let mut state = State::default();
    let mut key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
    key.kind = KeyEventKind::Release;
    assert!(!state.key(key));
    assert!(press(&mut state, KeyCode::Char('q')));
}
