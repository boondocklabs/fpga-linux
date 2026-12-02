use crate::tui::profile::run_input;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin},
    style::{Color, Stylize},
    text::Line,
    widgets::{Block, Clear, Paragraph},
};
use std::io;
use zeroize::Zeroizing;

pub(crate) fn draw_edit_value(
    frame: &mut Frame,
    area: ratatui::layout::Rect,
    value: &str,
    active: bool,
) {
    if area.is_empty() {
        return;
    }
    let width = usize::from(area.width.saturating_sub(u16::from(active)));
    let mut start = 0;
    while Line::from(&value[start..]).width() > width {
        start += value[start..].chars().next().map_or(0, char::len_utf8);
    }
    let line = Line::from(&value[start..]);
    if active {
        frame.set_cursor_position((area.x + line.width() as u16, area.y));
    }
    frame.render_widget(Paragraph::new(line), area);
}

pub(crate) struct PasswordDialog {
    pub(crate) root: bool,
    pub(crate) confirm: bool,
    pub(crate) values: [Zeroizing<String>; 2],
    pub(crate) error: String,
}

impl PasswordDialog {
    pub(crate) fn new(root: bool) -> Self {
        Self {
            root,
            confirm: false,
            values: [Zeroizing::new(String::new()), Zeroizing::new(String::new())],
            error: String::new(),
        }
    }

    pub(crate) fn insert(&mut self, text: &str) {
        let value = &mut self.values[usize::from(self.confirm)];
        if value.len() + text.len() <= 256 && !text.chars().any(char::is_control) {
            value.push_str(text);
            self.error.clear();
        }
    }

    pub(crate) fn hash(&self) -> io::Result<String> {
        let [password, confirm] = &self.values;
        if password.is_empty() || password.as_str() != confirm.as_str() {
            return Err(io::Error::other("Enter matching passwords of 1–256 bytes."));
        }
        let mut input = Zeroizing::new(password.as_bytes().to_vec());
        input.push(b'\n');
        let hash = run_input("openssl", &["passwd", "-6", "-stdin"], &input)?;
        let hash = std::str::from_utf8(&hash).map_err(io::Error::other)?.trim();
        if !hash.starts_with("$6$") {
            return Err(io::Error::other(
                "OpenSSL did not return a SHA-512 crypt hash.",
            ));
        }
        Ok(hash.into())
    }

    pub(crate) fn draw(&self, frame: &mut Frame) {
        let [_, area, _] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(8),
            Constraint::Fill(1),
        ])
        .areas(frame.area().inner(Margin {
            horizontal: 2,
            vertical: 0,
        }));
        frame.render_widget(Clear, area);
        let border = Block::bordered()
            .border_style(Color::Cyan)
            .title(if self.root {
                " Set root password "
            } else {
                " Set user password "
            });
        let inner = border.inner(area);
        frame.render_widget(border, area);
        let [label, password, confirm_label, confirmation, hint] =
            Layout::vertical([Constraint::Length(1); 5]).areas(inner);
        frame.render_widget(Paragraph::new("Password").cyan(), label);
        frame.render_widget(Paragraph::new("Confirm password").cyan(), confirm_label);
        draw_edit_value(
            frame,
            password,
            &"•".repeat(self.values[0].chars().count()),
            !self.confirm,
        );
        draw_edit_value(
            frame,
            confirmation,
            &"•".repeat(self.values[1].chars().count()),
            self.confirm,
        );
        let message = if self.error.is_empty() {
            "Tab Switch · Enter Continue / Apply · Esc Cancel".dim()
        } else {
            self.error.as_str().yellow()
        };
        frame.render_widget(Paragraph::new(message), hint);
    }
}
