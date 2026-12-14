use super::*;

pub(super) fn compile(
    base: &Path,
    settings: &Settings<'_>,
    kernel: &Path,
    headers: &Path,
) -> io::Result<()> {
    let get = |key| settings.get(key);
    let version = get("kernel_version")?;
    let suffix = get("kernel_suffix")?;
    let revision = get("kernel_revision")?;
    let source = base.join(format!("src/linux-{version}"));
    let output = base.join("build").join(get("kernel_build")?);
    let artifacts = base.join(get("kernel_output")?);
    fs::create_dir_all(&output)?;
    fs::create_dir_all(&artifacts)?;
    let archive = base.join(format!("downloads/linux-{version}.tar.xz"));
    if !nonempty(&archive) {
        let partial = archive.with_extension("xz.partial");
        println!("\n@@fpga\tdownload\tLinux {version} source");
        run(Command::new("curl")
            .args(["--progress-bar", "-fL", "--retry", "3"])
            .arg(format!(
                "https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-{version}.tar.xz"
            ))
            .arg("-o")
            .arg(&partial))?;
        fs::rename(partial, &archive)?;
        println!("\n@@fpga\tdownload-done");
    }
    let actual = capture(Command::new("sha256sum").arg(&archive))?;
    if actual.split_whitespace().next() != Some(get("kernel_sha256")?) {
        return Err(io::Error::other("Linux source checksum mismatch"));
    }
    if !source.is_dir() {
        run(Command::new("tar")
            .arg("-xf")
            .arg(&archive)
            .args(["-C", "src"]))?;
    }

    let rustc = match env::var_os("RUSTC").filter(|value| !value.is_empty()) {
        Some(value) => value,
        None => capture(Command::new("rustup").args(["which", "--toolchain", "stable", "rustc"]))?
            .trim()
            .into(),
    };
    let make = |source: &Path, output: &Path| {
        let mut cmd = Command::new("make");
        cmd.arg("-C")
            .arg(source)
            .arg(format!("O={}", output.display()))
            .arg(format!("ARCH={}", get("kernel_arch").unwrap_or("arm")))
            .arg(format!(
                "CROSS_COMPILE={}",
                get("cross_compile").unwrap_or("arm-linux-gnueabihf-")
            ));
        if settings.litex_boot() {
            cmd.arg("KBUILD_IMAGE=arch/riscv/boot/Image");
        }
        cmd
    };
    let kbuild = || {
        let mut cmd = make(&source, &output);
        cmd.arg("LLVM=-19")
            .arg(format!("RUSTC={}", rustc.to_string_lossy()));
        cmd
    };
    run(kbuild().arg("rustavailable"))?;
    let merge = |source: &Path, output: &Path, fragment: &Path| {
        run(Command::new(source.join("scripts/kconfig/merge_config.sh"))
            .args(["-m", "-O"])
            .arg(output)
            .arg(output.join(".config"))
            .arg(fragment))
    };
    match get("kernel_seed")? {
        "upstream" => run(kbuild().arg(get("kernel_defconfig")?))?,
        "debian-socfpga" => {
            let seed = base.join("src/linux-source-6.12");
            let seed_output = base.join("build/linux");
            if !seed.is_dir() {
                run(Command::new("apt-get")
                    .current_dir("downloads")
                    .args(["download", "linux-source-6.12"]))?;
                let package = capture(Command::new("find").args([
                    "downloads",
                    "-maxdepth",
                    "1",
                    "-name",
                    "linux-source-6.12_*_all.deb",
                    "-print",
                ]))?;
                let package = package
                    .lines()
                    .max()
                    .ok_or_else(|| io::Error::other("Debian kernel source package missing"))?;
                run(Command::new("dpkg-deb").args(["-x", package, "build/kernel-source-package"]))?;
                run(Command::new("tar").args([
                    "-xf",
                    "build/kernel-source-package/usr/src/linux-source-6.12.tar.xz",
                    "-C",
                    "src",
                ]))?;
            }
            run(make(&seed, &seed_output).arg(get("kernel_defconfig")?))?;
            merge(
                &seed,
                &seed_output,
                &base.join(get("kernel_seed_fragment")?),
            )?;
            run(make(&seed, &seed_output).arg("olddefconfig"))?;
            fs::copy(seed_output.join(".config"), output.join(".config"))?;
        }
        seed => return Err(io::Error::other(format!("Unknown kernel seed {seed}"))),
    }
    run(Command::new(source.join("scripts/config"))
        .arg("--file")
        .arg(output.join(".config"))
        .args([
            "--set-str",
            "LOCALVERSION",
            suffix,
            "--disable",
            "LOCALVERSION_AUTO",
            "--enable",
            "ARCH_VIRT",
            "--enable",
            "SERIAL_AMBA_PL011",
            "--enable",
            "SERIAL_AMBA_PL011_CONSOLE",
        ]))?;
    merge(&source, &output, &base.join(get("kernel_fragment")?))?;
    run(kbuild().arg("olddefconfig"))?;
    let config = fs::read_to_string(output.join(".config"))?;
    for option in get("kernel_required")?.split_whitespace() {
        if !config
            .lines()
            .any(|line| line == format!("CONFIG_{option}=y"))
        {
            return Err(io::Error::other(format!(
                "Kernel configuration lost {option}"
            )));
        }
    }
    if !config
        .lines()
        .any(|line| line == "CONFIG_SAMPLE_RUST_MINIMAL=m")
    {
        return Err(io::Error::other(
            "Kernel configuration lost the Rust sample module",
        ));
    }

    let jobs = env::var("FPGA_BUILD_JOBS").unwrap_or_else(|_| "24".into());
    if jobs
        .parse::<usize>()
        .ok()
        .filter(|jobs| *jobs > 0)
        .is_none()
    {
        return Err(io::Error::other(
            "FPGA_BUILD_JOBS must be a positive integer",
        ));
    }
    run(kbuild().args([
        &format!("-j{jobs}"),
        &format!("KDEB_PKGVERSION={version}-{revision}"),
        &format!("KDEB_SOURCENAME=linux-{}", suffix.trim_start_matches('-')),
        "KBUILD_BUILD_USER=fpga-builder",
        "KBUILD_BUILD_HOST=local",
        "DTC_FLAGS=-@",
        "DPKG_FLAGS=-d",
        "bindeb-pkg",
    ]))?;
    for package in [kernel, headers] {
        fs::copy(
            base.join("build").join(package.file_name().unwrap()),
            package,
        )?;
    }
    fs::copy(output.join(".config"), artifacts.join("kernel.config"))?;
    fs::copy(
        output.join("samples/rust/rust_minimal.ko"),
        artifacts.join("rust_minimal.ko"),
    )?;
    let mut modules = vec!["rust_minimal.ko"];
    if !settings.litex_boot() {
        build_overlay_module(base, &artifacts, kbuild)?;
        modules.push("dtbocfg.ko");
    }
    if get("gateware_rbf").is_ok() {
        let dir = TempDir::new(&base.join("build"), "litex-ddr")?;
        let driver = base.join("boards/common/litex-ddr-driver");
        for file in ["Makefile", "litex_ddr.rs"] {
            fs::copy(driver.join(file), dir.0.join(file))?;
        }
        run(kbuild()
            .arg(format!("M={}", dir.0.display()))
            .arg("modules"))?;
        fs::copy(dir.0.join("litex_ddr.ko"), artifacts.join("litex_ddr.ko"))?;
        modules.push("litex_ddr.ko");
    }
    let release = settings.release()?;
    for module in &modules {
        let vermagic = capture(
            Command::new("modinfo")
                .args(["-F", "vermagic"])
                .arg(artifacts.join(module)),
        )?;
        if vermagic.split_whitespace().next() != Some(release.as_str()) {
            return Err(io::Error::other(format!(
                "{module} targets {vermagic:?}, expected {release}"
            )));
        }
    }
    run(Command::new("sha256sum")
        .current_dir(&artifacts)
        .arg("kernel.config")
        .args(modules)
        .arg(kernel.file_name().unwrap())
        .arg(headers.file_name().unwrap())
        .stdout(fs::File::create(artifacts.join("SHA256SUMS"))?))
}

fn build_overlay_module(
    base: &Path,
    artifacts: &Path,
    kbuild: impl Fn() -> Command,
) -> io::Result<()> {
    let commit = "06207c67bac6978a997b37d6e8843504d6f70a4b";
    let archive = base.join(format!("downloads/dtbocfg-{commit}.tar"));
    if !nonempty(&archive) {
        if !Path::new("src/dtbocfg/.git").is_dir() {
            run(Command::new("git").args([
                "clone",
                "https://github.com/ikwzm/dtbocfg.git",
                "src/dtbocfg",
            ]))?;
        }
        let partial = archive.with_extension("tar.partial");
        run(Command::new("git")
            .args(["-C", "src/dtbocfg", "archive", commit])
            .stdout(fs::File::create(&partial)?))?;
        fs::rename(partial, &archive)?;
    }
    let module = TempDir::new(&base.join("build"), "dtbocfg")?;
    run(Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(&module.0))?;
    run(Command::new("patch")
        .args(["--batch", "-p1", "-d"])
        .arg(&module.0)
        .stdin(fs::File::open("dtbocfg-fixes.patch")?))?;
    run(kbuild()
        .arg(format!("M={}", module.0.display()))
        .args(["-j8", "modules"]))?;
    fs::copy(module.0.join("dtbocfg.ko"), artifacts.join("dtbocfg.ko"))?;
    Ok(())
}
