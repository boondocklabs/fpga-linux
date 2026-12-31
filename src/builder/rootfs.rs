use super::*;

fn write(root: &Path, name: &str, data: impl AsRef<[u8]>) -> io::Result<()> {
    let file = root.join(name);
    fs::create_dir_all(file.parent().unwrap())?;
    fs::write(file, data)
}

fn chroot(root: &Path) -> Command {
    let mut command = Command::new("chroot");
    command
        .arg(root)
        .env("DEBIAN_FRONTEND", "noninteractive")
        // Host build scratch directories may not exist in the target image.
        .env("TMPDIR", "/tmp");
    command
}

fn boot(root: &Path, base: &Path, settings: &Settings<'_>, stage_image: bool) -> io::Result<()> {
    if settings.litex_boot() {
        return if stage_image {
            super::litex::stage_boot(root, &settings.release()?)
        } else {
            Ok(())
        };
    }
    let get = |key| settings.get(key);
    let release = settings.release()?;
    write(
        root,
        "etc/fpga-boot-dtb",
        format!(
            "{}\n{}\n{}\n{}\n{}\n",
            get("dtb_source")?,
            get("dt_model")?,
            get("dt_compatible")?,
            get("dt_remove_node")?,
            get("dt_remove_symbol")?
        ),
    )?;
    fs::create_dir_all(root.join("boot/firmware"))?;
    let (name, source) = if settings.agilex5_boot() {
        write(
            root,
            "boot/firmware/extlinux/extlinux.conf",
            agilex5::extlinux(settings)?,
        )?;
        if stage_image {
            install(
                &base
                    .join("build")
                    .join(settings.get("uboot_build")?)
                    .join("u-boot.itb"),
                &root.join("boot/firmware/u-boot.itb"),
                "644",
            )?;
        }
        ("agilex5-update-boot", "agilex5-update-boot")
    } else if settings.sd_boot()? {
        write(
            root,
            "boot/firmware/extlinux/extlinux.conf",
            format!(
                "DEFAULT debian\nTIMEOUT 30\nMENU TITLE Debian 13 - {}\n\nLABEL debian\n  MENU LABEL Debian 13 (armhf)\n  LINUX /zImage\n  INITRD /initrd.img\n  FDT /socfpga_cyclone5_de10_nano.dtb\n  APPEND console={},115200n8 root=PARTUUID=d3100001-02 rootwait rw net.ifnames=0 fsck.repair=yes\n",
                get("dt_model")?,
                get("serial_console")?
            ),
        )?;
        ("de10-update-boot", "update-boot")
    } else if stage_image {
        install(
            &base.join(get("boot_env")?),
            &root.join("boot/firmware/uEnv.txt"),
            "644",
        )?;
        ("parallella-update-boot", "parallella-update-boot")
    } else {
        return Ok(());
    };
    let program = format!("/usr/local/sbin/{name}");
    install(
        &base.join(source),
        &root.join(program.trim_start_matches('/')),
        "755",
    )?;
    let hook = format!("etc/initramfs/post-update.d/{name}");
    // Replace older hook names when refreshing a cached filesystem.
    for old in ["de10-boot", "parallella-boot"] {
        remove(&root.join("etc/initramfs/post-update.d").join(old))?;
    }
    write(
        root,
        &hook,
        format!(
            "#!/bin/sh\nset -eu\nif mountpoint -q /boot/firmware; then\n    {program} \"$1\"\nfi\n"
        ),
    )?;
    run(Command::new("chmod").arg("755").arg(root.join(hook)))?;
    run(chroot(root).args([&program, &release]))
}

fn configure_cache(
    base: &Path,
    output: &Path,
    root: &Path,
    settings: &Settings<'_>,
) -> io::Result<()> {
    let _mounts = Mounts::new(root)?;
    if !nonempty(&root.join("etc/resolv.conf")) {
        remove(&root.join("etc/resolv.conf"))?;
        install(
            Path::new("/etc/resolv.conf"),
            &root.join("etc/resolv.conf"),
            "644",
        )?;
    }
    write(root, "etc/initramfs-tools/conf.d/rootfs", "FSTYPE=ext4\n")?;
    write(
        root,
        "etc/apt/sources.list",
        "deb https://deb.debian.org/debian trixie main non-free-firmware\ndeb https://deb.debian.org/debian trixie-updates main non-free-firmware\ndeb https://security.debian.org/debian-security trixie-security main non-free-firmware\n",
    )?;
    let policy = root.join("usr/sbin/policy-rc.d");
    write(root, "usr/sbin/policy-rc.d", "#!/bin/sh\nexit 101\n")?;
    run(Command::new("chmod").arg("755").arg(&policy))?;
    run(chroot(root).args(["apt-get", "update"]))?;
    run(chroot(root).args(["apt-get", "-y", "upgrade"]))?;
    run(chroot(root).args([
        "apt-get",
        "install",
        "-y",
        "--no-install-recommends",
        "initramfs-tools",
        "zstd",
        "systemd-sysv",
        "systemd-timesyncd",
        "openssh-server",
        "sudo",
        "dialog",
        "ifupdown",
        "isc-dhcp-client",
        "avahi-daemon",
        "iproute2",
        "iputils-ping",
        "netbase",
        "kmod",
        "less",
        "nano",
        "ethtool",
        "usbutils",
        "i2c-tools",
        "gpiod",
        "python3",
        "device-tree-compiler",
        "u-boot-tools",
        "cloud-guest-utils",
        "e2fsprogs",
    ]))?;
    let mut packages = vec![(settings.kernel_package("image")?, "/tmp/fpga-kernel.deb")];
    if settings.overlay_loader() {
        packages.push((
            Path::new("output").join(format!(
                "{}_{}_{}.deb",
                settings.get("loader_package")?,
                settings.get("loader_version")?,
                settings.debian_arch()
            )),
            "/tmp/fpga-loader.deb",
        ));
    }
    for (source, dest) in packages {
        let path = root.join(dest.trim_start_matches('/'));
        install(&base.join(source), &path, "644")?;
        run(chroot(root).args(["dpkg", "-i", dest]))?;
        remove(&path)?;
    }
    let active = format!("linux-image-{}", settings.release()?);
    let packages = capture(chroot(root).args([
        "dpkg-query",
        "-W",
        "-f=${binary:Package} ${db:Status-Status}\n",
        "linux-image-*",
    ]))?;
    let old: Vec<_> = packages
        .lines()
        .filter_map(|line| {
            let (package, state) = line.split_once(' ')?;
            (state == "installed" && package != active).then_some(package)
        })
        .collect();
    if !old.is_empty() {
        run(chroot(root).args(["apt-get", "-y", "purge"]).args(old))?;
    }
    write(root, "etc/default/locale", "LANG=C.UTF-8\n")?;
    write(
        root,
        "etc/network/interfaces",
        "auto lo\niface lo inet loopback\n\nallow-hotplug eth0\niface eth0 inet dhcp\n",
    )?;
    let dhcp = root.join("etc/dhcp/dhclient.conf");
    let config = fs::read_to_string(&dhcp)?;
    let mut config: String = config
        .lines()
        .filter(|line| {
            !line.trim_start().strip_prefix("retry").is_some_and(|tail| {
                tail.starts_with(char::is_whitespace)
                    && tail
                        .trim()
                        .strip_suffix(';')
                        .is_some_and(|value| value.trim().parse::<u64>().is_ok())
            })
        })
        .map(|line| format!("{line}\n"))
        .collect();
    config.push_str("retry 10;\n");
    fs::write(dhcp, config)?;
    write(
        root,
        "etc/fstab",
        "PARTUUID=d3100001-02 / ext4 defaults,noatime 0 1\nPARTUUID=d3100001-01 /boot/firmware vfat defaults,umask=0077 0 2\n",
    )?;
    run(chroot(root).args(["passwd", "-l", "root"]))?;
    run(chroot(root).args([
        "systemctl",
        "enable",
        "ssh.service",
        &format!("serial-getty@{}.service", settings.get("serial_console")?),
        "systemd-timesyncd.service",
        "avahi-daemon.service",
    ]))?;
    boot(root, base, settings, false)?;
    run(chroot(root).args(["/usr/sbin/visudo", "-cf", "/etc/sudoers"]))?;
    run(chroot(root).args(["dpkg", "--audit"]))?;
    run(chroot(root).args(["apt-get", "clean"]))?;
    remove(&policy)?;
    for entry in fs::read_dir(root.join("etc/ssh"))? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with("ssh_host_") {
            remove(&entry.path())?;
        }
    }
    for name in [
        "etc/machine-id",
        "var/lib/dbus/machine-id",
        "var/lib/systemd/random-seed",
    ] {
        remove(&root.join(name))?;
    }
    write(root, "etc/machine-id", "")?;
    write(
        root,
        "etc/systemd/system/ssh.service.d/host-keys.conf",
        "[Service]\nExecStartPre=\nExecStartPre=/usr/bin/ssh-keygen -A\nExecStartPre=/usr/sbin/sshd -t\n",
    )?;
    run(Command::new("find")
        .arg(root.join("var/log"))
        .args(["-type", "f", "-exec", "truncate", "-s", "0", "{}", "+"]))?;
    run(chroot(root)
        .args([
            "dpkg-query",
            "-W",
            "-f=${Package}\t${Version}\t${Architecture}\n",
        ])
        .stdout(fs::File::create(output.join("packages.tsv"))?))
}

pub(super) fn configure_image(base: &Path, profile: &Path, root: &Path) -> io::Result<()> {
    let (data, definition) = read_board(base, profile)?;
    let settings = Settings::new(&definition)?;
    let fields: Vec<_> = data.lines().collect();
    let [id, hostname, user, hash, key, rest @ ..] = fields.as_slice() else {
        return Err(io::Error::other("Invalid image profile"));
    };
    // The outer build validates the profile before passing it into the namespace.
    if root.join("etc/sudoers.d/fuzz").is_file() {
        if *user != "fuzz" && chroot(root).args(["id", "fuzz"]).output()?.status.success() {
            run(chroot(root).args(["userdel", "--remove", "fuzz"]))?;
        }
        remove(&root.join("etc/sudoers.d/fuzz"))?;
    }
    let existing = chroot(root).args(["id", "-u", *user]).output()?;
    if existing.status.success() {
        let uid = String::from_utf8_lossy(&existing.stdout)
            .trim()
            .parse::<u32>()
            .unwrap_or(0);
        if *user != "fuzz" || !(1000..60000).contains(&uid) {
            return Err(io::Error::other(format!(
                "Username already exists in image: {user}"
            )));
        }
        run(chroot(root).args(["usermod", "-aG", "sudo,dialout", *user]))?;
    } else {
        run(chroot(root).args([
            "useradd",
            "--create-home",
            "--shell",
            "/bin/bash",
            "--groups",
            "sudo,dialout",
            *user,
        ]))?;
    }
    input(
        chroot(root).args(["chpasswd", "--encrypted"]),
        &format!("{user}:{hash}\n"),
    )?;
    if let Some(hash) = rest.first().filter(|hash| !hash.is_empty()) {
        input(
            chroot(root).args(["chpasswd", "--encrypted"]),
            &format!("root:{hash}\n"),
        )?;
    } else {
        run(chroot(root).args(["passwd", "-l", "root"]))?;
    }
    write(root, "etc/fpga-board", format!("{id}\n"))?;
    write(root, "etc/hostname", format!("{hostname}\n"))?;
    write(
        root,
        "etc/hosts",
        format!(
            "127.0.0.1 localhost\n127.0.1.1 {hostname}\n::1 localhost ip6-localhost ip6-loopback\n"
        ),
    )?;
    let ssh = format!("home/{user}/.ssh");
    if key.is_empty() {
        remove(&root.join(&ssh).join("authorized_keys"))?;
    } else {
        let uid = capture(chroot(root).args(["id", "-u", *user]))?;
        let gid = capture(chroot(root).args(["id", "-g", *user]))?;
        run(Command::new("install")
            .args(["-d", "-m700", "-o", uid.trim(), "-g", gid.trim()])
            .arg(root.join(&ssh)))?;
        let keyfile = root.join(&ssh).join("authorized_keys");
        fs::write(&keyfile, format!("{key}\n"))?;
        run(Command::new("chown")
            .arg(format!("{}:{}", uid.trim(), gid.trim()))
            .arg(&keyfile))?;
        run(Command::new("chmod").arg("600").arg(&keyfile))?;
    }
    let password = if key.is_empty() { "yes" } else { "no" };
    write(
        root,
        "etc/ssh/sshd_config.d/10-image.conf",
        format!(
            "PermitRootLogin no\nPasswordAuthentication {password}\nKbdInteractiveAuthentication no\n"
        ),
    )?;
    let sudoers = "etc/sudoers.d/90-fpga-admin";
    write(
        root,
        sudoers,
        format!("{user} ALL=(ALL:ALL) NOPASSWD: ALL\n"),
    )?;
    run(Command::new("chmod").arg("440").arg(root.join(sudoers)))?;
    run(chroot(root).args(["/usr/sbin/visudo", "-cf", "/etc/sudoers"]))?;
    if !settings.sd_boot()? {
        write(
            root,
            "etc/network/interfaces",
            "auto lo\niface lo inet loopback\n\nallow-hotplug eth0\nallow-hotplug end0\niface eth0 inet dhcp\n\niface end0 inet dhcp\n",
        )?;
    }
    boot(root, base, &settings, true)
}

pub(super) fn stage_gateware(base: &Path, root: &Path, settings: &Settings<'_>) -> io::Result<()> {
    let paths = if let Some(dir) = env::var_os("FPGA_GATEWARE_DIR").filter(|dir| !dir.is_empty()) {
        let dir = PathBuf::from(dir);
        [
            dir.join("litex_hps-compressed.rbf"),
            dir.join("litex-hps.dtbo"),
            dir.join("litex_ddr.ko"),
        ]
    } else {
        [
            base.join(settings.get("gateware_rbf")?),
            base.join(settings.get("gateware_overlay")?),
            base.join(settings.get("kernel_output")?)
                .join("litex_ddr.ko"),
        ]
    };
    let release = settings.release()?;
    let module = format!("usr/lib/modules/{release}/extra/litex_ddr.ko");
    let overlay = root.join("usr/local/share/litex/litex-hps.dtbo");
    let boot = root.join("boot/firmware");
    install(&paths[0], &boot.join("litex_f2s256rw.rbf"), "644")?;
    install(&paths[1], &overlay, "644")?;
    install(&paths[2], &root.join(&module), "644")?;
    install(
        &base.join("f2s256-dtb"),
        &root.join("usr/local/libexec/f2s256-dtb"),
        "755",
    )?;
    let vermagic =
        capture(chroot(root).args(["modinfo", "-F", "vermagic", &format!("/{module}")]))?;
    if !vermagic.starts_with(&format!("{release} ")) {
        return Err(io::Error::other(
            "LiteX kernel module does not match the image kernel",
        ));
    }
    run(Command::new("depmod").arg("-b").arg(root).arg(&release))?;
    write(root, "etc/modules-load.d/litex_ddr.conf", "litex_ddr\n")?;
    run(Command::new("sh")
        .arg(base.join("f2s256-dtb"))
        .arg(boot.join("socfpga_cyclone5_de10_nano.dtb"))
        .arg(overlay)
        .arg(boot.join("socfpga_f2s256.dtb"))
        .args([settings.get("dt_model")?, settings.get("dt_compatible")?]))?;
    let extlinux = fs::read_to_string(boot.join("extlinux/extlinux.conf"))?;
    let f2s: String = extlinux
        .lines()
        .map(|line| {
            if line == "  FDT /socfpga_cyclone5_de10_nano.dtb" {
                "  FDT /socfpga_f2s256.dtb\n".into()
            } else if line.starts_with("  APPEND ") {
                format!("{line} uio_pdrv_genirq.of_id=generic-uio\n")
            } else {
                format!("{line}\n")
            }
        })
        .collect();
    write(root, "boot/firmware/extlinux/f2s.conf", f2s)
}

pub(super) fn stage_image(base: &Path, output: &Path, profile: &Path) -> io::Result<()> {
    let (data, board) = read_board(base, profile)?;
    let settings = Settings::new(&board)?;
    let id = data.lines().next().unwrap();
    let root = base.join("build").join(settings.get("rootfs_cache")?);
    let stamp = root.with_file_name(format!("{}-configured", settings.get("rootfs_cache")?));
    let release = settings.release()?;
    if !fs::read_to_string(&stamp).is_ok_and(|value| value.trim() == release)
        || !root.join("etc/debian_version").is_file()
        || !root.join("usr/bin/dialog").is_file()
        || root.join("debootstrap").is_dir()
    {
        remove(&stamp)?;
        if !root.join("etc/debian_version").is_file() || root.join("debootstrap").is_dir() {
            if root.exists() {
                return Err(io::Error::other(format!(
                    "Move incomplete rootfs aside: {}",
                    root.display()
                )));
            }
            let temporary = TempDir::new(&base.join("build"), "bootstrap")?;
            run(Command::new("tar")
                .args([
                    "--extract",
                    "--numeric-owner",
                    "--preserve-permissions",
                    "--exclude=./dev/*",
                    "--exclude=dev/*",
                    "-f",
                ])
                .arg(base.join(format!("build/debian-{}.tar", settings.debian_arch())))
                .arg("-C")
                .arg(&temporary.0))?;
            if !temporary.0.join("etc/debian_version").is_file() {
                return Err(io::Error::other(
                    "Bootstrap archive contains no Debian rootfs",
                ));
            }
            fs::rename(&temporary.0, &root)?;
        }
        println!("\n@@fpga\tactivity\tDownloading and installing Debian packages");
        configure_cache(base, output, &root, &settings)?;
        fs::write(&stamp, format!("{release}\n"))?;
    }
    stage(5, "Root filesystem checks");
    {
        let _mounts = Mounts::new(&root)?;
        let check = |name: &str, log: &str| {
            logged(
                Command::new("bash")
                    .arg(base.join(name))
                    .arg(base)
                    .arg(id)
                    .env("FPGA_ROOTFS", &root)
                    .env("FPGA_ROOTFS_STAMP", &stamp),
                &output.join(log),
            )
        };
        check("check-rootfs.sh", "rootfs-smoke.log")?;
        if settings.sd_boot()? {
            check("check-runtime.sh", "runtime-smoke.log")?;
        }
    }
    let image = board
        .get("image")
        .and_then(toml::Value::as_str)
        .and_then(|name| name.strip_suffix(".zst"))
        .filter(|name| Path::new(name).file_name() == Some(std::ffi::OsStr::new(name)))
        .ok_or_else(|| io::Error::other("Invalid board image filename"))?;
    let gateware = settings.0.contains_key("gateware_rbf")
        || (settings.sd_boot()?
            && env::var_os("FPGA_GATEWARE_DIR").is_some_and(|value| !value.is_empty()));
    assembly::assemble(
        base,
        output,
        profile,
        &root,
        image,
        settings.sd_boot()?,
        gateware,
    )
}
