use super::draw_edit_value;
use crate::tui::{DEFAULT_PROFILE, PROFILE_EXTENSION};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin},
    style::{Color, Style, Stylize},
    widgets::{Block, Clear, FrameExt, Paragraph, Wrap},
};
use ratatui_explorer::{FileExplorer, FileExplorerBuilder, Theme};
use std::{
    env, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickerKind {
    SshKey,
    Gateware,
    SaveProfile,
    LoadProfile,
    SdImage,
}

pub(crate) struct FilePicker {
    pub(crate) kind: PickerKind,
    pub(crate) explorer: FileExplorer,
    pub(crate) filename: String,
    pub(crate) editing_filename: bool,
    pub(crate) error: String,
}

impl FilePicker {
    pub(crate) fn open(kind: PickerKind, profile: &Path) -> io::Result<Self> {
        let home =
            PathBuf::from(env::var_os("HOME").ok_or_else(|| io::Error::other("HOME is unset"))?);
        let ssh = home.join(".ssh");
        let directory = match kind {
            PickerKind::SshKey if ssh.is_dir() => ssh,
            PickerKind::SdImage if profile.is_dir() => profile.to_path_buf(),
            PickerKind::SdImage => env::current_dir()?,
            PickerKind::SaveProfile | PickerKind::LoadProfile => profile
                .parent()
                .filter(|parent| parent.is_dir())
                .map(Path::to_path_buf)
                .unwrap_or(env::current_dir()?),
            _ => home,
        };
        let mut explorer = FileExplorerBuilder::build_with_working_dir(directory)?;
        let highlight = Style::default().fg(Color::Black).bg(Color::Cyan).bold();
        explorer.set_theme(
            Theme::new()
                .with_highlight_symbol("› ")
                .with_highlight_dir_style(highlight)
                .with_highlight_item_style(highlight),
        );
        explorer.set_show_hidden(true)?;
        explorer.set_filter_map(move |mut entry| {
            let public_key =
                entry.path.extension().is_some_and(|ext| ext == "pub") && entry.path.is_file();
            entry.name.retain(|c| !c.is_control());
            (entry.is_dir
                || (kind == PickerKind::SdImage
                    && crate::sd_writer::is_image_path(&entry.path)
                    && entry.path.is_file())
                || (kind == PickerKind::SshKey && public_key)
                || (kind == PickerKind::LoadProfile
                    && entry
                        .path
                        .extension()
                        .is_some_and(|ext| ext == PROFILE_EXTENSION)
                    && entry.path.is_file()))
            .then_some(entry)
        })?;
        Ok(Self {
            kind,
            explorer,
            filename: Path::new(
                profile
                    .file_name()
                    .unwrap_or_else(|| DEFAULT_PROFILE.as_ref()),
            )
            .with_extension(PROFILE_EXTENSION)
            .to_string_lossy()
            .into_owned(),
            editing_filename: false,
            error: String::new(),
        })
    }

    pub(crate) fn draw(&self, frame: &mut Frame) {
        let area = frame.area().inner(Margin {
            horizontal: 2,
            vertical: 1,
        });
        frame.render_widget(Clear, area);
        let border = Block::bordered()
            .title(format!(
                " {} · {} ",
                match self.kind {
                    PickerKind::Gateware => "Choose gateware bundle",
                    PickerKind::SshKey => "Choose SSH public key",
                    PickerKind::SaveProfile => "Save profile",
                    PickerKind::LoadProfile => "Load profile",
                    PickerKind::SdImage => "Choose SD image",
                },
                self.explorer.cwd().display()
            ))
            .border_style(Color::Cyan);
        let inner = border.inner(area);
        frame.render_widget(border, area);
        let [list, filename, hint] = Layout::vertical([
            Constraint::Min(0),
            Constraint::Length(if self.kind == PickerKind::SaveProfile {
                1
            } else {
                0
            }),
            Constraint::Length(3),
        ])
        .areas(inner);
        if self.kind == PickerKind::SaveProfile {
            let [label, input] =
                Layout::horizontal([Constraint::Length(10), Constraint::Min(0)]).areas(filename);
            frame.render_widget(Paragraph::new("Filename").cyan(), label);
            draw_edit_value(frame, input, &self.filename, self.editing_filename);
        }
        if !self.explorer.files().is_empty() {
            frame.render_widget_ref(self.explorer.widget(), list);
        }
        let message = if !self.error.is_empty() {
            &self.error
        } else if self.kind == PickerKind::SaveProfile {
            if self.editing_filename {
                "Enter Save in this directory · Tab Browse · Esc Cancel"
            } else {
                "Enter Open folder · Tab Edit filename · ← Parent · Esc Cancel"
            }
        } else if self.kind == PickerKind::Gateware {
            "↑/↓ Move · → Open folder · Enter Select folder · ← Parent · Esc Back"
        } else {
            "↑/↓ Move · Enter Open or select · ← Parent · Esc Back"
        };
        frame.render_widget(Paragraph::new(message).wrap(Wrap { trim: true }), hint);
    }
}
