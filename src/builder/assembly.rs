use super::*;
use std::os::unix::fs::OpenOptionsExt;

pub(super) fn assemble(
    base: &Path,
    output: &Path,
    profile: &Path,
    root: &Path,
    image_name: &str,
    sd_boot: bool,
    gateware: bool,
) -> io::Result<()> {
    stage(6, "Assemble SD image");
    for name in ["proc", "sys", "dev"] {
        if Command::new("mountpoint")
            .arg("-q")
            .arg(root.join(name))
            .status()?
            .success()
        {
            return Err(io::Error::other("Refusing to copy a mounted rootfs cache"));
        }
    }
    let image = output.join(image_name);
    let work = TempDir::new(&base.join("build"), "image")?;
    let tree = work.0.join("root");
    let fat = work.0.join("boot.fat");
    let ext = work.0.join("root.ext4");
    fs::create_dir(&tree)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&image)?
        .set_len(4 << 30)?;
    let mut table = String::from(
        "label: dos\nlabel-id: 0xd3100001\nunit: sectors\n\nstart=16384, size=524288, type=c, bootable\nstart=540672, size=7847936, type=83\n",
    );
    if sd_boot {
        table.push_str("start=2048, size=8192, type=a2\n");
    }
    input(Command::new("sfdisk").arg(&image), &table)?;
    run(Command::new("cp").arg("-ax").arg(root.join(".")).arg(&tree))?;
    install(
        &base.join("expand-rootfs"),
        &tree.join("usr/local/sbin/expand-rootfs"),
        "755",
    )?;
    install(
        &base.join("expand-rootfs.service"),
        &tree.join("etc/systemd/system/expand-rootfs.service"),
        "644",
    )?;
    run(Command::new("systemctl")
        .arg(format!("--root={}", tree.display()))
        .args(["enable", "expand-rootfs.service"]))?;
    remove(&tree.join("var/lib/fpga-image/rootfs-expanded"))?;
    {
        let _mounts = Mounts::new(&tree)?;
        rootfs::configure_image(base, profile, &tree)?;
        if gateware {
            let (_, definition) = read_board(base, profile)?;
            rootfs::stage_gateware(base, &tree, &Settings::new(&definition)?)?;
        }
    }
    let firmware = tree.join("boot/firmware");
    run(Command::new("mkfs.fat")
        .args(["-C", "-F", "32", "-n", "DEBIANBOOT"])
        .arg(&fat)
        .arg("262144"))?;
    let files = fs::read_dir(&firmware)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    run(Command::new("mcopy")
        .args(["-s", "-i"])
        .arg(&fat)
        .args(files)
        .arg("::/"))?;
    fs::rename(&firmware, work.0.join("firmware"))?;
    fs::create_dir(&firmware)?;
    fs::File::create(&ext)?.set_len(7_847_936 * 512)?;
    run(Command::new("mke2fs")
        .args(["-q", "-F", "-t", "ext4", "-L", "rootfs", "-m", "1", "-d"])
        .arg(&tree)
        .arg(&ext))?;
    run(Command::new("fsck.fat").arg("-n").arg(&fat))?;
    run(Command::new("e2fsck").arg("-fn").arg(&ext))?;
    let copy_partition = |source: &Path, sector: u64| {
        run(Command::new("dd")
            .arg(format!("if={}", source.display()))
            .arg(format!("of={}", image.display()))
            .args([
                "bs=4M",
                "oflag=seek_bytes",
                &format!("seek={}", sector * 512),
                "conv=notrunc,sparse,fsync",
                "status=none",
            ]))
    };
    if sd_boot {
        let boot = base.join("build/u-boot/u-boot-with-spl.sfp");
        if fs::metadata(&boot)?.len() > 8192 * 512 {
            return Err(io::Error::other("SPL and U-Boot exceed their partition"));
        }
        copy_partition(&boot, 2048)?;
        fs::copy(boot, output.join("u-boot-with-spl.sfp"))?;
    }
    copy_partition(&fat, 16384)?;
    copy_partition(&ext, 540672)?;
    let compressed = format!("{image_name}.zst");
    for name in [image_name, &compressed] {
        if name == compressed {
            println!("\n@@fpga\tprogress\tCompress the image");
            run(Command::new("zstd")
                .args(["--progress", "-T8", "-10"])
                .arg(&image)
                .arg("-o")
                .arg(output.join(&compressed)))?;
        }
        run(Command::new("sha256sum")
            .current_dir(output)
            .arg(name)
            .stdout(fs::File::create(output.join(format!("{name}.sha256")))?))?;
    }
    stage(7, "Verify SD image");
    let _mounts = Mounts::new(&tree)?;
    logged(
        Command::new("bash")
            .arg(base.join("verify-image.sh"))
            .arg(base)
            .arg(output)
            .arg(profile)
            .arg(&tree)
            .arg(&fat)
            .arg(&ext),
        &output.join("verification.log"),
    )
}
