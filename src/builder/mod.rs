mod agilex5;
mod assembly;
mod kernel;
pub(crate) mod litex;
mod rootfs;
mod source;

use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn command_environment(command: &mut Command) -> io::Result<()> {
    let mut paths = vec![PathBuf::from("/usr/sbin"), PathBuf::from("/sbin")];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    command.env("PATH", env::join_paths(paths).map_err(io::Error::other)?);
    command.env("FPGA_BUILD_UI", "1");
    command.env("DEBIAN_FRONTEND", "noninteractive");
    Ok(())
}

fn success(command: &Command, status: std::process::ExitStatus) -> io::Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{:?} exited with {status}",
            command.get_program()
        )))
    }
}

fn run(command: &mut Command) -> io::Result<()> {
    command_environment(command)?;
    let status = command.status()?;
    success(command, status)
}

fn capture(command: &mut Command) -> io::Result<String> {
    command_environment(command)?;
    let result = command.stderr(Stdio::inherit()).output()?;
    success(command, result.status)?;
    String::from_utf8(result.stdout).map_err(io::Error::other)
}

fn input(command: &mut Command, data: &str) -> io::Result<()> {
    command_environment(command)?;
    let mut child = command.stdin(Stdio::piped()).spawn()?;
    let written = child.stdin.take().unwrap().write_all(data.as_bytes());
    success(command, child.wait()?)?;
    written
}

fn logged(command: &mut Command, log: &Path) -> io::Result<()> {
    // Spool to a single file descriptor so stdout and stderr retain their order.
    let file = fs::File::create(log)?;
    command.stdout(file.try_clone()?).stderr(file);
    let result = run(command);
    let mut file = fs::File::open(log)?;
    io::copy(&mut file, &mut io::stdout().lock())?;
    result
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn install(source: &Path, destination: &Path, mode: &str) -> io::Result<()> {
    run(Command::new("install")
        .arg("-D")
        .arg("-m")
        .arg(mode)
        .arg(source)
        .arg(destination))
}

struct TempDir(PathBuf);
impl TempDir {
    fn new(parent: &Path, name: &str) -> io::Result<Self> {
        let template = parent.join(format!("{name}.XXXXXX"));
        let path = capture(Command::new("mktemp").arg("-d").arg(template))?;
        Ok(Self(PathBuf::from(path.trim_end_matches('\n'))))
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("Could not remove {}: {error}", self.0.display());
        }
    }
}

struct Mounts(Vec<PathBuf>);
impl Mounts {
    fn new(root: &Path) -> io::Result<Self> {
        let mut mounts = Self(Vec::new());
        for (source, option) in [("proc", "--bind"), ("sys", "--rbind"), ("dev", "--rbind")] {
            let target = root.join(source);
            fs::create_dir_all(&target)?;
            run(Command::new("mount")
                .arg(option)
                .arg(format!("/{source}"))
                .arg(&target))?;
            mounts.0.push(target);
        }
        Ok(mounts)
    }
}
impl Drop for Mounts {
    fn drop(&mut self) {
        for target in self.0.iter().rev() {
            if let Err(error) = run(Command::new("umount").arg("-l").arg(target)) {
                eprintln!("Could not unmount {}: {error}", target.display());
            }
        }
    }
}

struct Settings<'a>(&'a toml::Table);
impl<'a> Settings<'a> {
    fn new(definition: &'a toml::Table) -> io::Result<Self> {
        definition
            .get("build")
            .and_then(toml::Value::as_table)
            .map(Self)
            .ok_or_else(|| io::Error::other("Board definition has no build settings"))
    }

    fn get(&self, key: &str) -> io::Result<&'a str> {
        self.0
            .get(key)
            .and_then(toml::Value::as_str)
            .ok_or_else(|| io::Error::other(format!("Missing board build setting {key}")))
    }

    fn sd_boot(&self) -> io::Result<bool> {
        match self.get("boot_flow")? {
            "socfpga-extlinux" => Ok(true),
            "qspi-uenv" | "litex-bios" | "agilex5-qspi" => Ok(false),
            flow => Err(io::Error::other(format!("Unknown boot flow {flow}"))),
        }
    }

    fn litex_boot(&self) -> bool {
        self.get("boot_flow").ok() == Some("litex-bios")
    }

    fn agilex5_boot(&self) -> bool {
        self.get("boot_flow").ok() == Some("agilex5-qspi")
    }

    fn overlay_loader(&self) -> bool {
        !self.litex_boot() && !self.agilex5_boot()
    }

    fn debian_arch(&self) -> &str {
        self.get("debian_arch").unwrap_or("armhf")
    }

    fn release(&self) -> io::Result<String> {
        Ok(format!(
            "{}{}",
            self.get("kernel_version")?,
            self.get("kernel_suffix")?
        ))
    }

    fn kernel_package(&self, kind: &str) -> io::Result<PathBuf> {
        Ok(Path::new(self.get("kernel_output")?).join(format!(
            "linux-{kind}-{}_{}-{}_{}.deb",
            self.release()?,
            self.get("kernel_version")?,
            self.get("kernel_revision")?,
            self.debian_arch()
        )))
    }
}

fn stage(number: u8, title: &str) {
    println!("\n@@fpga\tstage\t{number}\t{title}");
}

fn nonempty(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|info| info.is_file() && info.len() > 0)
}

fn read_board(base: &Path, profile: &Path) -> io::Result<(String, toml::Table)> {
    let data = fs::read_to_string(profile)?;
    let id = data
        .lines()
        .next()
        .filter(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
        .ok_or_else(|| io::Error::other("Invalid board ID in profile"))?;
    let board_file = base.join("boards").join(id).join("board.toml");
    let definition: toml::Table =
        toml::from_str(&fs::read_to_string(board_file)?).map_err(io::Error::other)?;
    if definition.get("id").and_then(toml::Value::as_str) != Some(id) {
        return Err(io::Error::other("Board definition does not match profile"));
    }
    Ok((data, definition))
}

fn build(base: &Path, output: &Path, profile: &Path) -> io::Result<()> {
    let (data, definition) = read_board(base, profile)?;
    let id = data.lines().next().unwrap();
    let settings = Settings::new(&definition)?;
    let get = |key| settings.get(key);
    let sd_boot = settings.sd_boot()?;
    if settings.litex_boot() {
        litex::boot_bundle()?;
    }
    fs::create_dir_all(base.join("build"))?;
    let lock = if env::var_os("FPGA_BUILD_LOCK_HELD").as_deref() == Some(std::ffi::OsStr::new("1"))
    {
        None
    } else {
        let file = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(base.join("build/.image-build.lock"))?;
        file.try_lock().map_err(|error| {
            io::Error::other(format!("Cannot lock the build directory: {error}"))
        })?;
        Some(file)
    };
    env::set_current_dir(base)?;
    for dir in ["downloads", "src", "output", "logs"] {
        fs::create_dir_all(dir)?;
    }
    fs::create_dir_all(output)?;
    // Keep the shell profile validator and manifest in use for the staging helpers.
    run(Command::new("bash")
        .args([
            "-ec",
            r#"
        base=$1
        source "$base/image-profile.sh"
        load_image_profile "$2"
        source "$base/f2s-assets.sh"
        if f2s_enabled; then f2s_verify_assets; fi
    "#,
            "validate",
        ])
        .arg(base)
        .arg(profile))?;
    run(Command::new("arch-test").arg(settings.debian_arch()))?;
    let privileged = Command::new("id").arg("-u").output()?.stdout == b"0\n";
    let mut namespace = vec!["--mount", "--pid", "--fork", "--mount-proc"];
    if !privileged {
        namespace.extend(["--map-root-user", "--map-auto"]);
    }
    run(Command::new("unshare").args(&namespace).arg("true"))?;

    stage(1, "Boot firmware");
    if sd_boot {
        run(Command::new("bash")
            .arg("build-uboot.sh")
            .arg(base)
            .arg(base.join("build/u-boot"))
            .arg(id))?;
    } else if settings.agilex5_boot() {
        agilex5::firmware(base, &settings, output)?;
    } else if settings.litex_boot() {
        println!("\n@@fpga\tactivity\tUse LiteX BIOS and supplied OpenSBI");
    } else {
        println!("\n@@fpga\tactivity\tUse onboard QSPI U-Boot");
    }

    stage(2, "Linux kernel");
    let artifacts = Path::new(get("kernel_output")?);
    let kernel = settings.kernel_package("image")?;
    let headers = settings.kernel_package("headers")?;
    let required = [&kernel, &headers, &artifacts.join("SHA256SUMS")];
    if required.iter().any(|path| !nonempty(path))
        || (settings.overlay_loader() && !nonempty(&artifacts.join("dtbocfg.ko")))
        || (get("gateware_rbf").is_ok() && !nonempty(&artifacts.join("litex_ddr.ko")))
    {
        kernel::compile(base, &settings, &kernel, &headers)?;
    }
    run(Command::new("sha256sum")
        .current_dir(artifacts)
        .args(["-c", "SHA256SUMS"]))?;
    for path in [kernel, headers, artifacts.join("kernel.config")] {
        fs::copy(
            &path,
            output.join(path.file_name().expect("artifact filename")),
        )?;
    }

    stage(3, "FPGA loader");
    if settings.overlay_loader() {
        run(Command::new("bash")
            .arg("build-loader.sh")
            .arg(base)
            .arg(id))?;
    }

    stage(4, "Debian root filesystem");
    let bootstrap = PathBuf::from(format!("build/debian-{}.tar", settings.debian_arch()));
    let rootfs = Path::new("build").join(get("rootfs_cache")?);
    if !rootfs.join("etc/debian_version").is_file() && !nonempty(&bootstrap) {
        println!("\n@@fpga\tactivity\tDownloading Debian base packages");
        let partial = bootstrap.with_extension("tar.partial");
        if partial.exists() {
            fs::remove_file(&partial)?;
        }
        run(Command::new("mmdebstrap")
            .args([
                if privileged {
                    "--mode=root"
                } else {
                    "--mode=unshare"
                },
                "--format=tar",
                "--variant=minbase",
                "--include=ca-certificates,debian-archive-keyring",
                "trixie",
            ])
            .arg(format!("--architectures={}", settings.debian_arch()))
            .arg(&partial)
            .arg("https://deb.debian.org/debian"))?;
        fs::rename(partial, bootstrap)?;
    }
    let executable = env::current_exe()?;
    let mut child = Command::new("unshare");
    child.args(&namespace).arg(executable);
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--run-image-builder")) {
        child.arg("--run-image-builder");
    }
    run(child
        .arg("--stage-rootfs")
        .arg(base)
        .arg(output)
        .arg(profile))?;

    stage(8, "Package build outputs");
    let board_readme = format!("boards/{id}/README.md");
    fs::copy(
        if Path::new(&board_readme).is_file() {
            &board_readme
        } else {
            "README.md"
        },
        output.join("README.md"),
    )?;
    if sd_boot {
        fs::copy("build/u-boot/.config", output.join("u-boot.config"))?;
        fs::copy("fpga-runtime.md", output.join("fpga-runtime.md"))?;
    }
    let mut sources = fs::read_dir("downloads")?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()?;
    sources.sort();
    run(Command::new("sha256sum")
        .args(sources)
        .stdout(Stdio::from(fs::File::create(
            output.join("sources.sha256"),
        )?)))?;
    run(Command::new("bash")
        .args([
            "-ec",
            r#"
        base=$1
        board=$2
        source "$base/rust-image-config.sh"
        source "$base/f2s-assets.sh"
        if f2s_enabled; then
            sha256sum "$f2s_rbf" "$f2s_overlay" "$f2s_module" > "$3/gateware.sha256"
        fi
    "#,
            "checksums",
        ])
        .arg(base)
        .arg(id)
        .arg(output))?;

    let result = run(Command::new("tar")
        .arg("-czf")
        .arg(output.join("build-scripts.tar.gz"))
        .arg("-C")
        .arg(base)
        .arg("--")
        .args([
            "build-progress.sh",
            "tui-build.sh",
            "docker-build.sh",
            "docker-entrypoint.sh",
            "Dockerfile.builder",
            "f2s-assets.sh",
            "image-profile.sh",
            "parallella-update-boot",
            "agilex5-update-boot",
            "f2s-boot.c",
            "f2s256-dtb",
            "build.sh",
            "build-uboot.sh",
            "rust-image-config.sh",
            "build-loader.sh",
            "check-rootfs.sh",
            "expand-rootfs",
            "expand-rootfs.service",
            "verify-image.sh",
            "update-boot",
            "fpga-load",
            "dtbocfg-fixes.patch",
            "README.md",
            "fpga-runtime.md",
            "boards",
            "board-settings.sh",
            "rust-project",
            "examples",
            "verify-runtime.sh",
            "check-runtime.sh",
            "test-loader.py",
            "run-qemu-test.sh",
            "build-qemu-test.sh",
        ]));
    drop(lock);
    result
}

pub fn entry(args: impl Iterator<Item = std::ffi::OsString>) -> io::Result<()> {
    let mut args: Vec<PathBuf> = args.map(PathBuf::from).collect();
    let stage = args
        .first()
        .is_some_and(|arg| arg == Path::new("--stage-rootfs"));
    if stage {
        args.remove(0);
    }
    let [base, output, profile] = args.as_slice() else {
        return Err(io::Error::other(
            "Usage: fpga-sd-builder BASE OUTPUT PROFILE",
        ));
    };
    let base = fs::canonicalize(base)?;
    let profile = fs::canonicalize(profile)?;
    let output = env::current_dir()?.join(output);
    if stage {
        // Revalidate the input before using it to create accounts as namespace root.
        run(Command::new("bash")
            .args([
                "-ec",
                r#"base=$1; source "$base/image-profile.sh"; load_image_profile "$2""#,
                "validate",
            ])
            .arg(&base)
            .arg(&profile))?;
        rootfs::stage_image(&base, &output, &profile)
    } else {
        build(&base, &output, &profile)
    }
}

/// Launch a build using the board definitions and build files bundled in this executable.
pub fn cli(args: impl Iterator<Item = std::ffi::OsString>) -> io::Result<()> {
    let mut args: Vec<PathBuf> = args.map(PathBuf::from).collect();
    let usage = "Usage: fpga-sd-builder PROFILE OUTPUT_DIRECTORY\n       fpga-sd-builder --kernel-only BOARD OUTPUT_DIRECTORY\n       fpga-sd-builder --firmware-only BOARD OUTPUT_DIRECTORY";
    match args.first().and_then(|arg| arg.to_str()) {
        Some("--kernel-only" | "--firmware-only") => {
            let firmware = args[0] == Path::new("--firmware-only");
            let [_, board, output] = args.as_slice() else {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, usage));
            };
            let board = board
                .to_str()
                .filter(|id| {
                    !id.is_empty()
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                })
                .ok_or_else(|| io::Error::other("Invalid board ID"))?;
            let base = crate::bundle::cache_dir()?;
            crate::bundle::install_bundle(&base)?;
            let output = env::current_dir()?.join(output);
            if firmware {
                return build_firmware_only(&base, board, &output);
            }
            return build_kernel_only(&base, board, &output);
        }
        Some("--internal-base") => {
            args.remove(0);
            return entry(args.into_iter().map(PathBuf::into_os_string));
        }
        Some("--stage-rootfs") => return entry(args.into_iter().map(PathBuf::into_os_string)),
        Some("--help" | "-h") => {
            println!("{usage}");
            return Ok(());
        }
        _ => {}
    }
    // Keep the explicit-base form for existing extracted bundles and launchers.
    if args.len() == 3 {
        return entry(args.into_iter().map(PathBuf::into_os_string));
    }
    let [profile, output] = args.as_slice() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, usage));
    };
    let profile = fs::canonicalize(profile)?;
    let output = env::current_dir()?.join(output);
    if output.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Select a new output directory",
        ));
    }
    let base = crate::bundle::cache_dir()?;
    crate::bundle::install_bundle(&base)?;
    run(Command::new("bash")
        .arg(base.join("tui-build.sh"))
        .arg(&base)
        .arg(&output)
        .arg(&profile)
        .arg(env::current_exe()?)
        .arg("--internal-base"))
}

fn build_firmware_only(base: &Path, board: &str, output: &Path) -> io::Result<()> {
    let definition: toml::Table = toml::from_str(&fs::read_to_string(
        base.join("boards").join(board).join("board.toml"),
    )?)
    .map_err(io::Error::other)?;
    let settings = Settings::new(&definition)?;
    if !settings.agilex5_boot() {
        return Err(io::Error::other(
            "Firmware-only builds currently require an Agilex 5 board",
        ));
    }
    for dir in ["build", "downloads", "src"] {
        fs::create_dir_all(base.join(dir))?;
    }
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(base.join("build/.image-build.lock"))?;
    lock.try_lock()
        .map_err(|error| io::Error::other(format!("Cannot lock firmware build: {error}")))?;
    fs::create_dir_all(output)?;
    env::set_current_dir(base)?;
    agilex5::firmware(base, &settings, output)?;
    let sources = output.join("sources");
    fs::create_dir_all(&sources)?;
    for key in ["atf_archive", "uboot_archive"] {
        let archive = settings.get(key)?;
        fs::copy(base.join("downloads").join(archive), sources.join(archive))?;
    }
    fs::write(
        output.join("board.toml"),
        toml::to_string(&definition).map_err(io::Error::other)?,
    )?;
    Ok(())
}

fn build_kernel_only(base: &Path, board: &str, output: &Path) -> io::Result<()> {
    let mut definition: toml::Table = toml::from_str(&fs::read_to_string(
        base.join("boards").join(board).join("board.toml"),
    )?)
    .map_err(io::Error::other)?;
    if let Ok(revision) = env::var("FPGA_KERNEL_REVISION") {
        if revision.is_empty()
            || !revision
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+.~".contains(&b))
        {
            return Err(io::Error::other("Invalid FPGA_KERNEL_REVISION"));
        }
        definition
            .get_mut("build")
            .and_then(toml::Value::as_table_mut)
            .ok_or_else(|| io::Error::other("Missing build settings"))?
            .insert("kernel_revision".into(), revision.into());
    }
    let settings = Settings::new(&definition)?;
    for dir in ["build", "downloads", "src", "logs", "output"] {
        fs::create_dir_all(base.join(dir))?;
    }
    fs::create_dir_all(output)?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(base.join("build/.image-build.lock"))?;
    lock.try_lock()
        .map_err(|error| io::Error::other(format!("Cannot lock kernel build: {error}")))?;
    env::set_current_dir(base)?;
    let kernel = settings.kernel_package("image")?;
    let headers = settings.kernel_package("headers")?;
    kernel::compile(base, &settings, &kernel, &headers)?;
    let artifacts = base.join(settings.get("kernel_output")?);
    run(Command::new("sha256sum")
        .current_dir(&artifacts)
        .args(["-c", "SHA256SUMS"]))?;
    for entry in fs::read_dir(artifacts)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            fs::copy(entry.path(), output.join(entry.file_name()))?;
        }
    }
    // Preserve the exact board settings, including the CI package revision.
    fs::write(
        output.join("board.toml"),
        toml::to_string(&definition).map_err(io::Error::other)?,
    )?;
    let sources = output.join("sources");
    fs::create_dir_all(&sources)?;
    for entry in fs::read_dir(base.join("downloads"))? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && !entry.file_name().to_string_lossy().ends_with(".partial")
        {
            fs::copy(entry.path(), sources.join(entry.file_name()))?;
        }
    }
    fs::copy(
        base.join("dtbocfg-fixes.patch"),
        sources.join("dtbocfg-fixes.patch"),
    )?;
    Ok(())
}
