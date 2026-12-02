use std::{
    collections::VecDeque,
    env, fs,
    io::{self, Read},
    path::PathBuf,
    process::{Command, ExitStatus, Stdio},
    sync::mpsc::{self, Sender},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    style::{Color, Style, Stylize},
    widgets::{Block, Gauge, Paragraph},
};

const STAGES: usize = 8;

pub struct Options {
    pub profile: PathBuf,
    base: PathBuf,
    pub(super) output: PathBuf,
    embedded: bool,
    pub build_only: bool,
    pub gateware: Option<PathBuf>,
}

impl Options {
    pub fn parse() -> io::Result<Option<Self>> {
        let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
        let mut args = env::args().skip(1);
        let mut profile = None;
        let mut base = None;
        let mut output = None;
        let mut build_only = false;
        let mut gateware = None;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--help" | "-h" => {
                    println!(
                        "Usage: fpga-builder [--base DIR] [--output DIR] [--gateware DIR] [--build] [profile-path]"
                    );
                    return Ok(None);
                }
                "--build" => build_only = true,
                "--gateware" => {
                    let path = args
                        .next()
                        .ok_or_else(|| invalid("--gateware requires a directory"))?;
                    gateware = Some(fs::canonicalize(path)?);
                }
                "--base" => {
                    base = Some(PathBuf::from(
                        args.next()
                            .ok_or_else(|| invalid("--base requires a directory"))?,
                    ))
                }
                "--output" => {
                    output = Some(PathBuf::from(
                        args.next()
                            .ok_or_else(|| invalid("--output requires a directory"))?,
                    ))
                }
                _ if arg.starts_with('-') || profile.is_some() => {
                    return Err(invalid("Unexpected argument; see --help"));
                }
                _ => profile = Some(PathBuf::from(arg)),
            }
        }
        let embedded = base.is_none();
        let base = match base {
            Some(path) => fs::canonicalize(path)?,
            None => crate::bundle::cache_dir()?,
        };
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_millis();
        let output = output.unwrap_or(env::current_dir()?.join(format!("output-tui-{stamp}")));
        if !base.is_absolute() || !output.is_absolute() {
            return Err(invalid("Build and output directories must be absolute"));
        }
        Ok(Some(Self {
            profile: profile.unwrap_or_else(|| super::DEFAULT_PROFILE.into()),
            base,
            output,
            embedded,
            build_only,
            gateware,
        }))
    }

    fn location(&self) -> String {
        self.output.display().to_string()
    }

    pub fn description(&self) -> String {
        format!("Build output: {}", self.location())
    }

    pub fn check_local_build(&self) -> io::Result<()> {
        if !cfg!(any(target_os = "linux", target_os = "macos")) {
            return Err(io::Error::other(
                "SD image builds require Linux or macOS with Docker Desktop",
            ));
        }
        if !self.embedded && !self.base.join("tui-build.sh").is_file() {
            return Err(io::Error::other(
                "Build scripts are missing from the selected project directory",
            ));
        }
        if self.output.exists() {
            return Err(io::Error::other("Select a new output directory"));
        }
        Ok(())
    }

    pub fn build_from_profile(&self) -> io::Result<()> {
        self.check_local_build()?;
        if self.command()?.status()?.success() {
            self.check_image(self.image_name()?)
        } else {
            Err(io::Error::other("Image build failed"))
        }
    }

    fn image_name(&self) -> io::Result<&'static str> {
        let profile = fs::read_to_string(&self.profile)?;
        let id = profile
            .lines()
            .next()
            .ok_or_else(|| io::Error::other("Empty image profile"))?;
        super::boards::BOARDS
            .iter()
            .find(|board| board.id == id)
            .map(|board| board.image.as_str())
            .ok_or_else(|| io::Error::other("Profile specifies an unknown board."))
    }

    fn check_image(&self, image: &str) -> io::Result<()> {
        for name in [image, &format!("{image}.sha256")] {
            let path = self.output.join(name);
            if !fs::metadata(&path).is_ok_and(|file| file.is_file() && file.len() > 0) {
                return Err(io::Error::other(format!(
                    "Build did not produce {}; see {}/build.log",
                    path.display(),
                    self.location()
                )));
            }
        }
        Ok(())
    }

    fn command(&self) -> io::Result<Command> {
        if self.embedded {
            crate::bundle::install_bundle(&self.base)?;
        }
        let profile = fs::canonicalize(&self.profile)?;
        let mut command = Command::new("bash");
        command
            .arg(self.base.join("tui-build.sh"))
            .args([&self.base, &self.output, &profile])
            .arg(env::current_exe()?)
            .stdin(Stdio::null())
            .env_remove("FPGA_GATEWARE_DIR");
        if let Some(path) = &self.gateware {
            command.env("FPGA_GATEWARE_DIR", path);
        }
        Ok(command)
    }
}

enum Update {
    Line(String),
    Exit(io::Result<ExitStatus>),
}

fn worker(options: Options, sender: &Sender<Update>, image: &str) -> io::Result<ExitStatus> {
    let mut command = options.command()?;
    // Capture launcher errors even before it merges the build output.
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let (read_stdout, read_stderr) = thread::scope(|scope| {
        let out = scope.spawn(|| read_lines(stdout, sender));
        let err = scope.spawn(|| read_lines(stderr, sender));
        (
            out.join().expect("stdout reader"),
            err.join().expect("stderr reader"),
        )
    });
    let status = child.wait()?;
    read_stdout?;
    read_stderr?;
    if status.success() {
        options.check_image(image)?;
    }
    Ok(status)
}

fn read_lines(mut input: impl Read, sender: &Sender<Update>) -> io::Result<()> {
    let mut line = Vec::new();
    let mut buffer = [0; 8192];
    let emit = |line: &mut Vec<u8>| {
        if !line.is_empty() {
            let value = String::from_utf8_lossy(line);
            let clean = value
                .chars()
                .filter(|&c| c == '\t' || !c.is_control())
                .collect();
            let _ = sender.send(Update::Line(clean));
            line.clear();
        }
    };
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            emit(&mut line);
            return Ok(());
        }
        for &byte in &buffer[..count] {
            if byte == b'\r' || byte == b'\n' {
                emit(&mut line);
            } else if line.len() < 16384 {
                line.push(byte);
            }
        }
    }
}

// zstd's trailing percentage is the compression ratio. The byte counts
// before it measure how much of the input has been processed.
fn compression_percent(line: &str) -> Option<f64> {
    fn size(text: &str) -> Option<f64> {
        let mut fields = text.split_whitespace();
        let number = fields.next()?.parse::<f64>().ok()?;
        let power = match fields.next()? {
            "B" => 0,
            "KiB" => 1,
            "MiB" => 2,
            "GiB" => 3,
            "TiB" => 4,
            _ => return None,
        };
        Some(number * 1024_f64.powi(power))
    }

    let (read, total) = line.strip_prefix("Read:")?.split_once('/')?;
    let total = size(total)?;
    (total > 0.0).then_some((size(read)? / total * 100.0).min(100.0))
}

struct Progress {
    stage: usize,
    stage_name: String,
    activity: String,
    meter: Option<&'static str>,
    tick: usize,
    percent: Option<f64>,
    logs: VecDeque<String>,
    scroll: usize,
    result: Option<io::Result<ExitStatus>>,
}

impl Progress {
    fn new() -> Self {
        Self {
            stage: 0,
            stage_name: "Starting local build".into(),
            activity: "Preparing the build".into(),
            meter: None,
            tick: 0,
            percent: None,
            logs: VecDeque::new(),
            scroll: 0,
            result: None,
        }
    }

    fn line(&mut self, line: String) {
        if let Some(record) = line.strip_prefix("@@fpga\t") {
            let fields: Vec<_> = record.split('\t').collect();
            match fields.as_slice() {
                ["stage", number, name] => {
                    self.stage = number.parse::<usize>().unwrap_or(0).min(STAGES);
                    self.stage_name = (*name).into();
                    self.activity = (*name).into();
                    self.meter = None;
                    self.percent = None;
                }
                ["activity" | "download" | "progress", name] => {
                    self.meter = match fields[0] {
                        "download" => Some("curl"),
                        "progress" => Some("zstd"),
                        _ => None,
                    };
                    self.activity = (*name).into();
                    self.percent = None;
                }
                ["download-done"] => self.percent = Some(100.0),
                _ => {}
            }
            return;
        }
        let percent = match self.meter {
            Some("curl") => line
                .split_whitespace()
                .last()
                .and_then(|word| word.strip_suffix('%'))
                .and_then(|value| value.parse::<f64>().ok()),
            Some("zstd") => compression_percent(&line),
            _ => None,
        };
        if let Some(percent) = percent.filter(|value| (0.0..=100.0).contains(value)) {
            self.percent = Some(percent);
            return;
        }
        if self.logs.len() == 200 {
            self.logs.pop_front();
        }
        if self.scroll > 0 {
            self.scroll = (self.scroll + 1).min(self.logs.len().saturating_sub(1));
        }
        self.logs.push_back(line);
    }

    fn draw(&self, frame: &mut Frame, location: &str, image: &str) {
        let [header, overall, activity, log, footer] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(2),
        ])
        .areas(frame.area());
        frame.render_widget(
            Paragraph::new(format!("SD image build\n{location}")).bold(),
            header,
        );
        let complete = matches!(&self.result, Some(Ok(status)) if status.success());
        let completed = if complete {
            STAGES
        } else {
            self.stage.saturating_sub(1)
        };
        let state = match &self.result {
            Some(Ok(status)) if status.success() => "Verified SD image ready".into(),
            Some(Ok(status)) => format!("Build failed ({status})"),
            Some(Err(error)) => format!("Build failed ({error})"),
            None if self.stage == 0 => self.stage_name.clone(),
            None => format!("Stage {}/{} · {}", self.stage, STAGES, self.stage_name),
        };
        frame.render_widget(
            Gauge::default()
                .block(Block::bordered().title("Build stages"))
                .gauge_style(Style::default().fg(if complete { Color::Green } else { Color::Cyan }))
                .ratio(completed as f64 / STAGES as f64)
                .label(state),
            overall,
        );
        if let Some(percent) = self.percent {
            frame.render_widget(
                Gauge::default()
                    .block(Block::bordered().title(self.activity.as_str()))
                    .gauge_style(Style::default().fg(Color::LightBlue))
                    .ratio(percent / 100.0)
                    .label(format!("{percent:.1}%")),
                activity,
            );
        } else {
            let label = if complete {
                image.to_owned()
            } else if self.result.is_some() {
                self.activity.clone()
            } else {
                let spinner = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
                format!("{} {}", spinner[self.tick % spinner.len()], self.activity)
            };
            frame.render_widget(
                Paragraph::new(label).block(Block::bordered().title("Current activity")),
                activity,
            );
        }
        let end = self.logs.len().saturating_sub(self.scroll);
        let start = end.saturating_sub(usize::from(log.height.saturating_sub(2)));
        let lines = self
            .logs
            .range(start..end)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        frame.render_widget(
            Paragraph::new(lines).block(Block::bordered().title("Build log")),
            log,
        );
        let keys = if self.result.is_some() {
            "↑/↓  Scroll   End  Follow   Enter/Esc  Close"
        } else {
            "↑/↓  Scroll   End  Follow   Full log: build.log"
        };
        frame.render_widget(Paragraph::new(keys), footer);
    }
}

pub fn run(terminal: &mut DefaultTerminal, options: Options) -> io::Result<String> {
    let location = options.location();
    let image = options.image_name()?;
    let (sender, updates) = mpsc::channel();
    thread::spawn(move || {
        let status = worker(options, &sender, image);
        let _ = sender.send(Update::Exit(status));
    });
    let mut progress = Progress::new();
    loop {
        for update in updates.try_iter() {
            match update {
                Update::Line(line) => progress.line(line),
                Update::Exit(result) => progress.result = Some(result),
            }
        }
        progress.tick = progress.tick.wrapping_add(1);
        terminal.draw(|frame| progress.draw(frame, &location, image))?;
        if event::poll(Duration::from_millis(100))?
            && let Event::Key(key) = event::read()?
            && key.kind != KeyEventKind::Release
        {
            match key.code {
                KeyCode::Up => {
                    progress.scroll =
                        (progress.scroll + 1).min(progress.logs.len().saturating_sub(1))
                }
                KeyCode::Down => progress.scroll = progress.scroll.saturating_sub(1),
                KeyCode::End => progress.scroll = 0,
                KeyCode::Esc | KeyCode::Enter if progress.result.is_some() => break,
                _ => {}
            }
        }
    }
    let result = progress.result.expect("build completed")?;
    if result.success() {
        Ok(format!("{location}/{image}"))
    } else {
        Err(io::Error::other(format!(
            "Image build failed ({result}); see {location}/build.log"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_builder_extracts_with_both_default_gateware_bundles() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let base = directory.path();
        crate::bundle::install_bundle(base)?;
        for board in ["de0-nano-soc", "de10-nano"] {
            let status = Command::new("bash")
                .args(["-ec", "if ! command -v sha256sum >/dev/null; then sha256sum() { shasum -a 256 \"$@\"; }; fi; base=$1; board=$2; source \"$base/rust-image-config.sh\"; source \"$base/f2s-assets.sh\"; f2s_verify_assets", "verify"])
                .arg(base)
                .arg(board)
                .env_remove("FPGA_GATEWARE_DIR")
                .status()?;
            assert!(status.success(), "{board}");
        }
        assert!(base.join("Dockerfile.builder").is_file());
        assert!(base.join("parallella-update-boot").is_file());
        Ok(())
    }

    #[test]
    fn progress_reads_carriage_return_meters_and_resets_between_stages() {
        let (sender, updates) = mpsc::channel();
        let output = b"@@fpga\tstage\t1\tU-Boot\n@@fpga\tdownload\tSource\n### 25.0%\r### 50.0%\r";
        read_lines(&output[..], &sender).unwrap();
        let mut progress = Progress::new();
        for update in updates.try_iter() {
            if let Update::Line(line) = update {
                progress.line(line);
            }
        }
        assert_eq!(progress.stage, 1);
        assert_eq!(progress.percent, Some(50.0));
        progress.line("@@fpga\tstage\t6\tAssemble SD image".into());
        assert_eq!(progress.percent, None);
        progress.line("@@fpga\tprogress\tCompress the image".into());
        progress.line("Read: 512 MiB / 4 GiB ==> 6%".into());
        assert_eq!(progress.percent, Some(12.5));
        progress.line("image.img : 4%   ( 4 GiB => 160 MiB )".into());
        assert_eq!(progress.percent, Some(12.5));
        assert_eq!(progress.logs.len(), 1);
    }
}
