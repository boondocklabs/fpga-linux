mod boards;
mod build;
pub(crate) mod profile;
#[cfg(target_os = "macos")]
mod write_sd;
#[cfg(target_os = "macos")]
pub use write_sd::worker as write_sd_worker;

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use crate::widgets::{FilePicker, PasswordDialog, PickerKind, draw_edit_value};
use crossterm::{
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute,
};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout, Margin},
    style::{Color, Style, Stylize},
    widgets::{Block, Clear, List, ListState, Paragraph, Wrap},
};
use ratatui_explorer::Input;
use zeroize::Zeroize;

use boards::BOARDS;
use profile::validate_public_key;

const LABELS: [&str; 7] = [
    "Board",
    "Hostname",
    "Username",
    "Password",
    "Root password",
    "SSH public key",
    "Gateware",
];
const BUILD_BUTTON: usize = LABELS.len();
const SAVE_BUTTON: usize = BUILD_BUTTON + 1;
const LOAD_BUTTON: usize = SAVE_BUTTON + 1;
const WRITE_BUTTON: usize = LOAD_BUTTON + 1;
const FOCUS_COUNT: usize = WRITE_BUTTON + cfg!(target_os = "macos") as usize;
pub(crate) const PROFILE_EXTENSION: &str = "fpga-config";
pub(crate) const DEFAULT_PROFILE: &str = "image.fpga-config";

struct Form {
    board: usize,
    board_choice: Option<usize>,
    focus: usize,
    fields: [String; 5],
    password_hash: Option<String>,
    root_hash: Option<String>,
    root_enabled: bool,
    password_dialog: Option<PasswordDialog>,
    text_edit: Option<(usize, String)>,
    gateware: Option<PathBuf>,
    gateware_choice: Option<usize>,
    status: String,
    picker: Option<FilePicker>,
    selected_key: Option<PathBuf>,
}

impl Form {
    fn new(gateware: Option<PathBuf>) -> Self {
        let username = Command::new("id")
            .arg("-un")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(|name| name.trim_end().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "fpga".into());
        Self {
            password_hash: None,
            root_hash: None,
            root_enabled: false,
            password_dialog: None,
            text_edit: None,
            board: 0,
            board_choice: None,
            gateware,
            gateware_choice: None,
            focus: 0,
            fields: [
                BOARDS[0].id.clone(),
                username,
                String::new(),
                String::new(),
                String::new(),
            ],
            status: String::new(),
            picker: None,
            selected_key: None,
        }
    }

    fn draw(&self, frame: &mut Frame, options: &build::Options) {
        let area = frame.area().inner(Margin {
            horizontal: 1,
            vertical: 0,
        });
        let [header, body, footer] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(0),
            Constraint::Length(3),
        ])
        .areas(area);
        frame.render_widget(
            Paragraph::new(vec![
                "FPGA SD image builder".bold().cyan().into(),
                options.description().dim().into(),
            ]),
            header,
        );
        let [settings, actions, _] = Layout::vertical([
            Constraint::Length(LABELS.len() as u16),
            Constraint::Length(3),
            Constraint::Min(0),
        ])
        .areas(body);
        let rows = Layout::vertical([Constraint::Length(1); LABELS.len()]).split(settings);
        for (index, row) in rows.iter().copied().enumerate() {
            let input = index
                .checked_sub(1)
                .and_then(|index| self.fields.get(index))
                .map_or("", String::as_str);
            let value = match index {
                0 => BOARDS[self.board].name.clone(),
                3 => if self.password_hash.is_some() {
                    "Set"
                } else {
                    "Not set"
                }
                .into(),
                4 => match (self.root_enabled, self.root_hash.is_some()) {
                    (false, _) => "[ ] Disabled · Space to enable",
                    (true, false) => "[x] Not set · Enter to set",
                    (true, true) => "[x] Set · Enter to change · Space to disable",
                }
                .into(),
                5 if self.selected_key.is_some() => {
                    format!("{}  ✓", self.selected_key.as_ref().unwrap().display())
                }
                5 if input.is_empty() => "Password login · F2 to enter a key".into(),
                6 if BOARDS[self.board].litex_boot() => self.gateware.as_ref().map_or_else(
                    || "Select LiteX boot bundle".into(),
                    |path| path.display().to_string(),
                ),
                6 if BOARDS[self.board].agilex5_boot() => {
                    "QSPI HPS design required · see board guide".into()
                }
                6 if !BOARDS[self.board].bundled_gateware => "Use runtime FPGA loader".into(),
                6 => self.gateware.as_ref().map_or_else(
                    || "Bundled 100 MHz LiteX".into(),
                    |path| path.display().to_string(),
                ),
                _ => input.to_owned(),
            };
            let [label_area, value_area] =
                Layout::horizontal([Constraint::Length(17), Constraint::Min(0)]).areas(row);
            let label = format!(
                "{} {}",
                if index == self.focus { "›" } else { " " },
                LABELS[index]
            );
            let label = if index == self.focus {
                label.cyan().bold()
            } else {
                label.dim()
            };
            frame.render_widget(Paragraph::new(label), label_area);
            frame.render_widget(Paragraph::new(value), value_area);
        }
        let [build, save, load, write, _] = Layout::horizontal([
            Constraint::Length(11),
            Constraint::Length(16),
            Constraint::Length(16),
            Constraint::Length(if cfg!(target_os = "macos") { 17 } else { 0 }),
            Constraint::Min(0),
        ])
        .areas(actions);
        for (index, label, area) in [
            (BUILD_BUTTON, "Build", build),
            (SAVE_BUTTON, "Save profile", save),
            (LOAD_BUTTON, "Load profile", load),
            (WRITE_BUTTON, "Write SD Card", write),
        ] {
            if area.is_empty() {
                continue;
            }
            let color = if self.focus == index {
                Color::Cyan
            } else {
                Color::DarkGray
            };
            let label = if self.focus == index {
                label.black().on_cyan().bold()
            } else {
                label.into()
            };
            frame.render_widget(
                Paragraph::new(label)
                    .centered()
                    .block(Block::bordered().border_style(color)),
                area,
            );
        }
        let status = if self.status.is_empty() {
            "Tab/↑/↓ Move   Enter Edit or activate   Esc Quit".dim()
        } else {
            self.status.as_str().yellow()
        };
        frame.render_widget(Paragraph::new(status).wrap(Wrap { trim: true }), footer);
        let menu = self
            .board_choice
            .map(|choice| {
                (
                    " Choose a board ",
                    choice,
                    BOARDS
                        .iter()
                        .map(|board| board.name.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .or_else(|| {
                self.gateware_choice.map(|choice| {
                    (
                        " Choose gateware ",
                        choice,
                        vec!["Bundled default", "Browse local bundle…"],
                    )
                })
            });
        if let Some((title, choice, items)) = menu {
            let [popup, _] = Layout::vertical([
                Constraint::Length(items.len() as u16 + 3),
                Constraint::Min(0),
            ])
            .areas(body);
            frame.render_widget(Clear, popup);
            let border = Block::bordered().title(title).border_style(Color::Cyan);
            let inner = border.inner(popup);
            frame.render_widget(border, popup);
            let [list, hint] =
                Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(inner);
            let mut selection = ListState::default().with_selected(Some(choice));
            frame.render_stateful_widget(
                List::new(items)
                    .highlight_symbol("› ")
                    .highlight_style(Style::default().fg(Color::Cyan).bold()),
                list,
                &mut selection,
            );
            frame.render_widget(
                Paragraph::new("↑/↓ Move · Enter Select · Esc Back").dim(),
                hint,
            );
        }
        if let Some((field, value)) = &self.text_edit {
            let [_, area, _] = Layout::vertical([
                Constraint::Fill(1),
                Constraint::Length(5),
                Constraint::Fill(1),
            ])
            .areas(frame.area().inner(Margin {
                horizontal: 2,
                vertical: 0,
            }));
            frame.render_widget(Clear, area);
            let border = Block::bordered()
                .border_style(Color::Cyan)
                .title(format!(" Edit {} ", LABELS[*field]));
            let inner = border.inner(area);
            frame.render_widget(border, area);
            let [input, hint] =
                Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(inner);
            draw_edit_value(frame, input, value, true);
            frame.render_widget(Paragraph::new("Enter Apply · Esc Cancel").dim(), hint);
        }
        if let Some(dialog) = &self.password_dialog {
            dialog.draw(frame);
        }
        if let Some(picker) = &self.picker {
            picker.draw(frame);
        }
    }

    fn open_picker(&mut self, kind: PickerKind) {
        match FilePicker::open(kind, Path::new(DEFAULT_PROFILE)) {
            Ok(picker) => {
                self.picker = Some(picker);
                self.status.clear();
            }
            Err(error) => self.status = error.to_string(),
        }
    }
}

enum Action {
    Cancel,
    Build(Option<PathBuf>),
}

fn run(terminal: &mut DefaultTerminal, options: &mut build::Options) -> io::Result<Action> {
    let mut form = Form::new(options.gateware.clone());
    loop {
        terminal.draw(|frame| form.draw(frame, options))?;
        let key = match event::read()? {
            Event::Key(key) => key,
            Event::Paste(mut text) => {
                if let Some(picker) = &mut form.picker
                    && picker.editing_filename
                {
                    let name = text.trim_end_matches(['\r', '\n']);
                    if !name.chars().any(char::is_control) {
                        picker.filename.push_str(name);
                    }
                } else if let Some(dialog) = &mut form.password_dialog {
                    dialog.insert(text.trim_end_matches(['\r', '\n']));
                } else if let Some((_, value)) = &mut form.text_edit {
                    let text = text.trim_end_matches(['\r', '\n']);
                    if value.len() + text.len() <= 16384 && !text.chars().any(char::is_control) {
                        value.push_str(text);
                    }
                }
                text.zeroize();
                continue;
            }
            _ => continue,
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        if let Some((field, value)) = &mut form.text_edit {
            match key.code {
                KeyCode::Esc => form.text_edit = None,
                KeyCode::Enter => {
                    form.fields[*field - 1] = std::mem::take(value);
                    if *field == 5 {
                        form.selected_key = None;
                    }
                    form.text_edit = None;
                }
                KeyCode::Backspace => {
                    value.pop();
                }
                KeyCode::Char(c)
                    if !c.is_control()
                        && !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        && value.len() + c.len_utf8() <= 16384 =>
                {
                    value.push(c)
                }
                _ => {}
            }
            continue;
        }
        if let Some(dialog) = &mut form.password_dialog {
            match key.code {
                KeyCode::Esc => {
                    if dialog.root && form.root_hash.is_none() {
                        form.root_enabled = false;
                    }
                    form.password_dialog = None;
                }
                KeyCode::Tab | KeyCode::BackTab => dialog.confirm = !dialog.confirm,
                KeyCode::Enter if !dialog.confirm => dialog.confirm = true,
                KeyCode::Enter => match dialog.hash() {
                    Ok(hash) => {
                        if dialog.root {
                            form.root_hash = Some(hash);
                            form.root_enabled = true;
                        } else {
                            form.password_hash = Some(hash);
                        }
                        form.password_dialog = None;
                    }
                    Err(error) => dialog.error = error.to_string(),
                },
                KeyCode::Backspace => {
                    dialog.values[usize::from(dialog.confirm)].pop();
                    dialog.error.clear();
                }
                KeyCode::Char(c)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    dialog.insert(c.encode_utf8(&mut [0; 4]));
                }
                _ => {}
            }
            continue;
        }
        if let Some(choice) = form.board_choice {
            match key.code {
                KeyCode::Esc => form.board_choice = None,
                KeyCode::Up => form.board_choice = Some(choice.saturating_sub(1)),
                KeyCode::Down => form.board_choice = Some((choice + 1).min(BOARDS.len() - 1)),
                KeyCode::Enter => {
                    if form.fields[0] == BOARDS[form.board].id {
                        form.fields[0] = BOARDS[choice].id.clone();
                    }
                    form.board = choice;
                    form.board_choice = None;
                }
                _ => {}
            }
            continue;
        }
        if form.gateware_choice.is_some() && form.picker.is_none() {
            match key.code {
                KeyCode::Esc => form.gateware_choice = None,
                KeyCode::Up => form.gateware_choice = Some(0),
                KeyCode::Down => form.gateware_choice = Some(1),
                KeyCode::Enter if form.gateware_choice == Some(0) => {
                    form.gateware = None;
                    form.gateware_choice = None;
                }
                KeyCode::Enter => {
                    form.open_picker(PickerKind::Gateware);
                    if form.picker.is_none() {
                        form.gateware_choice = None;
                    }
                }
                _ => {}
            }
            continue;
        }
        if let Some(picker) = &mut form.picker
            && picker.kind == PickerKind::SaveProfile
        {
            match key.code {
                KeyCode::Tab | KeyCode::BackTab => {
                    picker.editing_filename = !picker.editing_filename;
                    picker.error.clear();
                    continue;
                }
                KeyCode::Enter if picker.editing_filename => {
                    let filename = Path::new(&picker.filename);
                    let valid = filename.file_name() == Some(filename.as_os_str())
                        && !picker.filename.is_empty()
                        && !picker.filename.chars().any(char::is_control);
                    if !valid {
                        picker.error = "Enter a filename without a directory path.".into();
                        continue;
                    }
                    let filename = if filename
                        .extension()
                        .is_some_and(|ext| ext == PROFILE_EXTENSION)
                    {
                        picker.filename.clone()
                    } else {
                        format!("{}.{PROFILE_EXTENSION}", picker.filename)
                    };
                    let path = picker.explorer.cwd().join(filename);
                    match form.save(&path, false) {
                        Ok(()) => {
                            form.status = format!("Saved {}", path.display());
                            options.profile = path;
                            form.picker = None;
                        }
                        Err(error) => {
                            form.picker.as_mut().unwrap().error =
                                if error.kind() == io::ErrorKind::AlreadyExists {
                                    "That file already exists. Choose another filename.".into()
                                } else {
                                    error.to_string()
                                };
                        }
                    }
                    continue;
                }
                KeyCode::Esc => {}
                code if picker.editing_filename => {
                    match code {
                        KeyCode::Backspace => {
                            picker.filename.pop();
                        }
                        KeyCode::Char(c)
                            if !c.is_control()
                                && !key
                                    .modifiers
                                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                        {
                            picker.filename.push(c)
                        }
                        _ => {}
                    }
                    picker.error.clear();
                    continue;
                }
                _ => {}
            }
        }
        if let Some(picker) = &mut form.picker {
            if key.code == KeyCode::Esc {
                form.picker = None;
                continue;
            }
            let result = match key.code {
                KeyCode::Enter | KeyCode::Right if !picker.explorer.files().is_empty() => {
                    let path = picker.explorer.current().path.clone();
                    if picker.kind == PickerKind::Gateware && key.code == KeyCode::Enter {
                        let required = if BOARDS[form.board].litex_boot() {
                            crate::builder::litex::BOOT_FILES
                        } else {
                            ["litex_hps-compressed.rbf", "litex-hps.dtbo", "litex_ddr.ko"]
                        };
                        if required.iter().all(|name| path.join(name).is_file()) {
                            form.gateware = Some(path);
                            form.gateware_choice = None;
                            form.picker = None;
                            continue;
                        }
                        Err(io::Error::other(format!(
                            "Select a folder containing {}.",
                            required.join(", ")
                        )))
                    } else if path.is_dir() {
                        picker.explorer.set_cwd(path)
                    } else if picker.kind == PickerKind::SdImage && key.code == KeyCode::Enter {
                        #[cfg(target_os = "macos")]
                        {
                            match write_sd::select_and_write(terminal, path) {
                                Ok(status) => {
                                    form.status = status;
                                    form.picker = None;
                                }
                                Err(error) => picker.error = error.to_string(),
                            }
                        }
                        continue;
                    } else if picker.kind == PickerKind::LoadProfile && key.code == KeyCode::Enter {
                        match form.load(&path) {
                            Ok(()) => {
                                form.status = format!("Loaded {}", path.display());
                                options.profile = path;
                                form.picker = None;
                            }
                            Err(error) => form.picker.as_mut().unwrap().error = error.to_string(),
                        }
                        continue;
                    } else if key.code == KeyCode::Enter {
                        match fs::read_to_string(&path).and_then(|key| validate_public_key(&key)) {
                            Ok(key) => {
                                form.fields[4] = key;
                                form.selected_key = Some(path);
                                form.focus = 5;
                                form.picker = None;
                                continue;
                            }
                            Err(error) => Err(error),
                        }
                    } else {
                        Ok(())
                    }
                }
                KeyCode::Left | KeyCode::Backspace => picker.explorer.handle(Input::Left),
                code if !picker.explorer.files().is_empty() => {
                    let input = match code {
                        KeyCode::Up => Input::Up,
                        KeyCode::Down => Input::Down,
                        KeyCode::Home => Input::Home,
                        KeyCode::End => Input::End,
                        KeyCode::PageUp => Input::PageUp,
                        KeyCode::PageDown => Input::PageDown,
                        _ => Input::None,
                    };
                    picker.explorer.handle(input)
                }
                _ => Ok(()),
            };
            picker.error = result
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default();
            continue;
        }
        match key.code {
            KeyCode::Esc => return Ok(Action::Cancel),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return Ok(Action::Cancel);
            }
            KeyCode::Enter | KeyCode::Char(' ') if form.focus == BUILD_BUTTON => {
                let board = &BOARDS[form.board];
                if board.litex_boot() && form.gateware.is_none() {
                    form.status = "Select a LiteX boot bundle first.".into();
                    continue;
                }
                let gateware = if board.bundled_gateware || board.litex_boot() {
                    form.gateware.clone()
                } else {
                    None
                };
                match form.save(&options.profile, true) {
                    Ok(()) => return Ok(Action::Build(gateware)),
                    Err(error) => form.status = error.to_string(),
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') if form.focus == WRITE_BUTTON => {
                match FilePicker::open(PickerKind::SdImage, &options.output) {
                    Ok(picker) => form.picker = Some(picker),
                    Err(error) => form.status = error.to_string(),
                }
            }
            KeyCode::Enter | KeyCode::Char(' ')
                if matches!(form.focus, SAVE_BUTTON | LOAD_BUTTON) =>
            {
                let kind = if form.focus == SAVE_BUTTON {
                    PickerKind::SaveProfile
                } else {
                    PickerKind::LoadProfile
                };
                match FilePicker::open(kind, &options.profile) {
                    Ok(picker) => {
                        form.picker = Some(picker);
                        form.status.clear();
                    }
                    Err(error) => form.status = error.to_string(),
                }
            }
            KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                form.open_picker(PickerKind::SshKey)
            }
            KeyCode::Enter | KeyCode::Char(' ') if form.focus == 0 => {
                form.board_choice = Some(form.board);
                form.status.clear();
            }
            KeyCode::Enter if matches!(form.focus, 1 | 2) => {
                form.text_edit = Some((form.focus, form.fields[form.focus - 1].clone()));
            }
            KeyCode::F(2) if form.focus == 5 => {
                form.text_edit = Some((5, form.fields[4].clone()));
            }
            KeyCode::Enter if form.focus == 3 || (form.focus == 4 && form.root_enabled) => {
                form.password_dialog = Some(PasswordDialog::new(form.focus == 4));
                form.status.clear();
            }
            KeyCode::Enter | KeyCode::Char(' ') if form.focus == 4 => {
                form.root_enabled = !form.root_enabled;
                if form.root_enabled {
                    form.password_dialog = Some(PasswordDialog::new(true));
                } else {
                    form.root_hash = None;
                }
                form.status.clear();
            }
            KeyCode::Enter if form.focus == 6 && BOARDS[form.board].litex_boot() => {
                form.open_picker(PickerKind::Gateware);
            }
            KeyCode::Enter if form.focus == 6 && BOARDS[form.board].bundled_gateware => {
                form.gateware_choice = Some(usize::from(form.gateware.is_some()));
                form.status.clear();
            }
            KeyCode::Enter if form.focus == 5 => form.open_picker(PickerKind::SshKey),
            KeyCode::Tab | KeyCode::Down | KeyCode::Enter => {
                form.focus = (form.focus + 1) % FOCUS_COUNT
            }
            KeyCode::BackTab | KeyCode::Up => {
                form.focus = (form.focus + FOCUS_COUNT - 1) % FOCUS_COUNT
            }
            _ => {}
        }
    }
}

pub fn run_app() -> io::Result<()> {
    let Some(mut options) = build::Options::parse()? else {
        return Ok(());
    };
    if options.build_only {
        return options.build_from_profile();
    }
    let action = ratatui::run(|terminal| {
        execute!(io::stdout(), EnableBracketedPaste)?;
        let result = run(terminal, &mut options);
        let restore = execute!(io::stdout(), DisableBracketedPaste);
        result.and_then(|action| restore.map(|_| action))
    })?;
    match action {
        Action::Build(gateware) => {
            options.gateware = gateware;
            options.check_local_build()?;
            let image = ratatui::run(|terminal| build::run(terminal, options))?;
            println!("Verified image: {image}");
            Ok(())
        }
        Action::Cancel => Ok(()),
    }
}
