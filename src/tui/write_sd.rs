use std::{
    env::ArgsOs,
    io::{self, BufRead, BufReader, Read, Seek, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

use crossterm::{
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute,
};
use ratatui::{
    DefaultTerminal,
    layout::{Constraint, Layout, Margin},
    style::{Color, Stylize},
    widgets::{Block, Clear, Gauge, List, ListState, Paragraph, Wrap},
};

use crate::sd_writer::{SdCard, WriteProgress, detect_sd_cards, write_image};

pub(super) fn select_and_write(
    terminal: &mut DefaultTerminal,
    image: PathBuf,
) -> io::Result<String> {
    let cards: Vec<_> = detect_sd_cards()?
        .into_iter()
        .filter(|card| card.writable)
        .collect();
    if cards.is_empty() {
        return Err(io::Error::other(
            "No writable SD cards detected. Insert a card and select the image again.",
        ));
    }
    let mut selected = 0;
    let mut confirming = false;
    loop {
        terminal.draw(|frame| {
            let area = frame.area().inner(Margin {
                horizontal: 2,
                vertical: 1,
            });
            frame.render_widget(Clear, area);
            let title = if confirming {
                " Confirm SD card overwrite "
            } else {
                " Select SD card "
            };
            let block = Block::bordered().title(title).border_style(Color::Cyan);
            let inner = block.inner(area);
            frame.render_widget(block, area);
            let [source, content, hint] = Layout::vertical([
                Constraint::Length(2),
                Constraint::Min(0),
                Constraint::Length(2),
            ])
            .areas(inner);
            frame.render_widget(
                Paragraph::new(format!(
                    "Image  {}",
                    image
                        .file_name()
                        .unwrap_or(image.as_os_str())
                        .to_string_lossy()
                ))
                .wrap(Wrap { trim: true }),
                source,
            );
            if confirming {
                frame.render_widget(
                    Paragraph::new(format!(
                        "{}\n\nAll data on this card will be overwritten.",
                        card_label(&cards[selected])
                    ))
                    .yellow()
                    .wrap(Wrap { trim: true }),
                    content,
                );
            } else {
                let mut state = ListState::default().with_selected(Some(selected));
                frame.render_stateful_widget(
                    List::new(cards.iter().map(card_label))
                        .highlight_symbol("› ")
                        .highlight_style(Color::Cyan),
                    content,
                    &mut state,
                );
            }
            let keys = if confirming {
                "W Write SD Card · Esc Back"
            } else {
                "↑/↓ Move · Enter Select · Esc Cancel"
            };
            frame.render_widget(Paragraph::new(keys).dim(), hint);
        })?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match key.code {
            KeyCode::Esc if confirming => confirming = false,
            KeyCode::Esc => return Ok("SD card write cancelled".into()),
            KeyCode::Up if !confirming => selected = selected.saturating_sub(1),
            KeyCode::Down if !confirming => selected = (selected + 1).min(cards.len() - 1),
            KeyCode::Enter => confirming = true,
            KeyCode::Char('w' | 'W')
                if confirming
                    && !key.modifiers.intersects(
                        KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                    ) =>
            {
                break;
            }
            _ => {}
        }
    }

    let card = &cards[selected];
    let image = image.canonicalize()?;
    let executable = std::env::current_exe()?;
    // The raw device is normally writable only by root. Prompt on the normal terminal
    // before starting the progress view, and elevate only the dedicated writer process.
    execute!(io::stdout(), DisableBracketedPaste)?;
    ratatui::restore();
    let auth = (|| {
        println!("Authorize writing to {}", card_label(card));
        let status = Command::new("/usr/bin/sudo").arg("-v").status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other("SD writer authorization failed"))
        }
    })();
    crossterm::terminal::enable_raw_mode()?;
    execute!(
        io::stdout(),
        crossterm::terminal::EnterAlternateScreen,
        EnableBracketedPaste
    )?;
    terminal.clear()?;
    auth?;

    let mut command = Command::new("/usr/bin/sudo");
    command
        .arg("-n")
        .arg("--")
        .arg(executable)
        .arg("--write-sd-worker")
        .arg(&image)
        .arg(&card.device_path)
        .arg(card.registry_id().to_string());
    let (sender, updates) = mpsc::channel();
    let job = thread::spawn(move || {
        let mut errors = tempfile::tempfile()?;
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(errors.try_clone()?)
            .spawn()?;
        let stdout = BufReader::new(child.stdout.take().expect("piped writer output"));
        for line in stdout.lines().map_while(Result::ok) {
            let _ = sender.send(line);
        }
        let status = child.wait()?;
        if status.success() {
            Ok(())
        } else {
            errors.rewind()?;
            let mut message = Vec::new();
            errors.take(4096).read_to_end(&mut message)?;
            Err(io::Error::other(format!(
                "SD writer failed ({status}). {}",
                String::from_utf8_lossy(&message).trim()
            )))
        }
    });
    let mut job = Some(job);
    let mut progress = String::from("Preparing image");
    let mut result = None;
    loop {
        for line in updates.try_iter() {
            progress = line;
        }
        if job.as_ref().is_some_and(thread::JoinHandle::is_finished) {
            result = Some(
                job.take()
                    .unwrap()
                    .join()
                    .unwrap_or_else(|_| Err(io::Error::other("SD writer stopped unexpectedly"))),
            );
        }
        terminal.draw(|frame| {
            let area = frame.area().inner(Margin {
                horizontal: 2,
                vertical: 1,
            });
            frame.render_widget(Clear, area);
            let block = Block::bordered()
                .title(" Write SD Card ")
                .border_style(Color::Cyan);
            let inner = block.inner(area);
            frame.render_widget(block, area);
            let [target, meter, message] = Layout::vertical([
                Constraint::Length(2),
                Constraint::Length(1),
                Constraint::Min(0),
            ])
            .areas(inner);
            frame.render_widget(
                Paragraph::new(card_label(card)).wrap(Wrap { trim: true }),
                target,
            );
            let (percent, label) = progress
                .split_once('\t')
                .map_or((0, progress.as_str()), |(percent, label)| {
                    (percent.parse::<u16>().unwrap_or(0).min(100), label)
                });
            if let Some(result) = &result {
                let text = match result {
                    Ok(()) => {
                        "Write complete. Read-back SHA-256 matches the image.\n\nEnter or Esc Close"
                            .green()
                    }
                    Err(error) => format!("{error}\n\nEnter or Esc Close").red(),
                };
                frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), message);
            } else {
                frame.render_widget(
                    Gauge::default()
                        .percent(percent)
                        .label(label)
                        .gauge_style(Color::Cyan),
                    meter,
                );
            }
        })?;
        if event::poll(Duration::from_millis(80))?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && matches!(key.code, KeyCode::Enter | KeyCode::Esc)
            && let Some(result) = result
        {
            return Ok(match result {
                Ok(()) => format!("Wrote and verified {}", card.device_path.display()),
                Err(error) => error.to_string(),
            });
        }
    }
}

fn card_label(card: &SdCard) -> String {
    format!(
        "{}  ·  {}  ·  {:.2} GB",
        card.device_path.display(),
        card.media_name.as_deref().unwrap_or("SD card"),
        card.size_bytes as f64 / 1e9
    )
}

#[doc(hidden)]
pub fn worker(mut args: std::iter::Skip<ArgsOs>) -> io::Result<()> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "invalid SD writer arguments");
    let image = PathBuf::from(args.next().ok_or_else(invalid)?);
    let device = PathBuf::from(args.next().ok_or_else(invalid)?);
    let id: u64 = args
        .next()
        .and_then(|id| id.to_str()?.parse().ok())
        .ok_or_else(invalid)?;
    if args.next().is_some() {
        return Err(invalid());
    }
    let card = detect_sd_cards()?
        .into_iter()
        .find(|card| card.device_path == device && card.registry_id() == id)
        .ok_or_else(|| io::Error::other("selected SD card changed or was removed"))?;
    let mut previous = String::new();
    let mut stdout = io::stdout().lock();
    write_image(&image, &card, |progress| {
        let line = match progress {
            WriteProgress::Preparing => "Preparing image".into(),
            WriteProgress::Decompressing { bytes } => {
                format!("Decompressing · {} MiB", bytes / (16 * 1024 * 1024) * 16)
            }
            WriteProgress::Unmounting => "Unmounting SD card".into(),
            WriteProgress::Writing { bytes, total } => meter("Writing", bytes, total),
            WriteProgress::Flushing => "100\tFlushing device cache".into(),
            WriteProgress::Verifying { bytes, total } => meter("Verifying", bytes, total),
        };
        if line != previous {
            let _ = writeln!(stdout, "{line}");
            previous = line;
        }
    })
}

fn meter(stage: &str, bytes: u64, total: u64) -> String {
    let percent = bytes.saturating_mul(100) / total;
    format!("{percent}\t{stage} · {percent}%")
}
