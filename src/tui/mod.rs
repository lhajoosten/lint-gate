mod model;
mod review;
mod ui;
use ratatui::crossterm::event::{self, Event};
use std::io::{self, IsTerminal};
use std::path::PathBuf;
#[derive(clap::Args)]
pub(crate) struct Input {
    /// Saved JSON output of check or check --plan
    report: PathBuf,
    /// Compare exact observations against another report
    #[arg(long)]
    before: Option<PathBuf>,
    /// Print accessible text without terminal controls
    #[arg(long)]
    plain: bool,
}
pub(crate) fn run(input: Input) -> u8 {
    match view(input) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("lint-gate tui: {}", review::safe(&e.to_string()));
            2
        }
    }
}
fn view(input: Input) -> io::Result<u8> {
    let data = review::Review::new(
        model::read(&input.report)?,
        input.before.as_deref().map(model::read).transpose()?,
    );
    if input.plain
        || !io::stdin().is_terminal()
        || !io::stdout().is_terminal()
        || std::env::var_os("TERM").is_some_and(|x| x == "dumb")
    {
        data.print(io::stdout().lock())?
    } else {
        interactive(&data)?
    }
    Ok(data.code)
}
fn interactive(data: &review::Review) -> io::Result<()> {
    #[cfg(unix)]
    let interrupted = {
        use signal_hook::{
            consts::{SIGINT, SIGTERM},
            flag,
        };
        use std::sync::{Arc, atomic::AtomicBool};
        let stop = Arc::new(AtomicBool::new(false));
        for signal in [SIGINT, SIGTERM] {
            flag::register(signal, Arc::clone(&stop))?;
        }
        stop
    };
    #[cfg(not(unix))]
    let interrupted = std::sync::atomic::AtomicBool::new(false);
    let mut terminal = ratatui::try_init().inspect_err(|_| {
        let _ = ratatui::try_restore();
    })?;
    let result = listen(&mut terminal, data, &interrupted);
    let cursor = terminal.show_cursor();
    let restore = ratatui::try_restore();
    result.and(cursor).and(restore)
}
fn listen(
    t: &mut ratatui::DefaultTerminal,
    data: &review::Review,
    interrupted: &std::sync::atomic::AtomicBool,
) -> io::Result<()> {
    let mut state = ui::State::default();
    loop {
        t.draw(|f| state.draw(f, data))?;
        while !event::poll(std::time::Duration::from_millis(100))? {
            check_interrupt(interrupted)?;
        }
        check_interrupt(interrupted)?;
        if let Event::Key(k) = event::read()?
            && state.key(k)
        {
            return Ok(());
        }
    }
}

fn check_interrupt(stop: &std::sync::atomic::AtomicBool) -> io::Result<()> {
    if stop.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "interrupted"));
    }
    Ok(())
}
