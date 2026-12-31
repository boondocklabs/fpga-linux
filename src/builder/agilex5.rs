//! Agilex 5 boots an SD-resident U-Boot FIT through the board's QSPI HPS SPL.
use super::*;

pub(super) fn firmware(base: &Path, settings: &Settings<'_>, output: &Path) -> io::Result<()> {
    let fetch = |prefix: &str| {
        source::unpack(
            base,
            settings.get(&format!("{prefix}_url"))?,
            settings.get(&format!("{prefix}_sha256"))?,
            settings.get(&format!("{prefix}_archive"))?,
            settings.get(&format!("{prefix}_source_dir"))?,
        )
    };
    let atf = fetch("atf")?;
    let uboot = fetch("uboot")?;
    let jobs = env::var("FPGA_BUILD_JOBS").unwrap_or_else(|_| "4".into());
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
    let cross_compile = settings.get("cross_compile")?;
    let atf_build = base.join("build").join(settings.get("atf_build")?);
    let uboot_build = base.join("build").join(settings.get("uboot_build")?);
    let platform = settings.get("atf_platform")?;
    run(Command::new("make")
        .arg("-C")
        .arg(&atf)
        .arg(format!("-j{jobs}"))
        .arg(format!("CROSS_COMPILE={cross_compile}"))
        .arg(format!("BUILD_BASE={}", atf_build.display()))
        .arg(format!("PLAT={platform}"))
        .arg("bl31"))?;
    let make = || {
        let mut command = Command::new("make");
        command
            .arg("-C")
            .arg(&uboot)
            .arg(format!("O={}", uboot_build.display()))
            .arg("ARCH=arm")
            .arg(format!("CROSS_COMPILE={cross_compile}"));
        command
    };
    run(make().arg(settings.get("uboot_defconfig")?))?;
    run(Command::new(uboot.join("scripts/kconfig/merge_config.sh"))
        .args(["-m", "-O"])
        .arg(&uboot_build)
        .arg(uboot_build.join(".config"))
        .arg(base.join(settings.get("uboot_fragment")?)))?;
    let command = fs::read_to_string(base.join(settings.get("boot_command")?))?;
    run(Command::new(uboot.join("scripts/config"))
        .arg("--file")
        .arg(uboot_build.join(".config"))
        .args([
            "--enable",
            "USE_BOOTCOMMAND",
            "--set-str",
            "BOOTCOMMAND",
            command.trim(),
        ]))?;
    run(make().arg("olddefconfig"))?;
    let bl31 = atf_build.join(platform).join("release/bl31.bin");
    fs::copy(&bl31, uboot_build.join("bl31.bin"))?;
    run(make()
        .arg(format!("-j{jobs}"))
        .arg(format!("BL31={}", bl31.display())))?;
    for (file, name) in [
        ("u-boot.itb", "u-boot.itb"),
        ("spl/u-boot-spl-dtb.hex", "u-boot-spl-dtb.hex"),
        (".config", "u-boot.config"),
    ] {
        fs::copy(uboot_build.join(file), output.join(name))?;
    }
    fs::copy(bl31, output.join("bl31.bin"))?;
    Ok(())
}

pub(super) fn extlinux(settings: &Settings<'_>) -> io::Result<String> {
    Ok(format!(
        "DEFAULT debian\nTIMEOUT 30\nMENU TITLE Debian 13 - {}\n\nLABEL debian\n  MENU LABEL Debian 13 (arm64)\n  LINUX /Image\n  INITRD /initrd.img\n  FDT /{}\n  APPEND console={},115200n8 root=PARTUUID=d3100001-02 rootwait rw net.ifnames=0 fsck.repair=yes\n",
        settings.get("dt_model")?,
        settings.get("dtb_source")?,
        settings.get("serial_console")?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de25_uses_arm64_fit_boot_without_cyclone_loader() {
        let definition: toml::Table =
            toml::from_str(include_str!("../../boards/de25-nano/board.toml")).unwrap();
        let settings = Settings::new(&definition).unwrap();
        assert!(settings.agilex5_boot());
        assert!(!settings.sd_boot().unwrap());
        assert!(!settings.overlay_loader());
        assert_eq!(settings.debian_arch(), "arm64");
        assert_eq!(
            settings.get("kernel_image").unwrap(),
            "arch/arm64/boot/Image"
        );
        let config = extlinux(&settings).unwrap();
        assert!(config.contains("  LINUX /Image\n  INITRD /initrd.img\n"));
        assert!(config.contains("  FDT /socfpga_agilex5_de25_nano.dtb\n"));
        assert!(config.contains("console=ttyS0,115200n8 root=PARTUUID=d3100001-02"));
        assert!(!config.contains("cyclone5"));
    }
}
