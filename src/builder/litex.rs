use super::*;
use std::io::{Read, Seek, SeekFrom};

pub(crate) const BOOT_FILES: [&str; 3] = ["boot.toml", "soc.dtb", "fw_jump.bin"];

pub(super) fn boot_bundle() -> io::Result<PathBuf> {
    let path = env::var_os("FPGA_GATEWARE_DIR")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("Select a LiteX boot bundle or set FPGA_GATEWARE_DIR"))?;
    let path = path.canonicalize()?;
    for name in BOOT_FILES {
        if !nonempty(&path.join(name)) {
            return Err(io::Error::other(format!(
                "LiteX boot bundle is missing {name}"
            )));
        }
    }
    Ok(path)
}

pub(super) fn stage_boot(root: &Path, release: &str) -> io::Result<()> {
    let bundle = boot_bundle()?;
    let config = fs::read_to_string(bundle.join("boot.toml"))?
        .parse::<toml::Table>()
        .map_err(io::Error::other)?;
    let address = |key: &str| {
        config
            .get(key)
            .and_then(toml::Value::as_integer)
            .and_then(|value| u64::try_from(value).ok())
            .ok_or_else(|| io::Error::other(format!("boot.toml requires an integer {key}")))
    };
    let ram_start = address("ram_base")?;
    let ram_end = ram_start
        .checked_add(address("ram_size")?)
        .filter(|end| *end <= 1 << 32 && *end > ram_start)
        .ok_or_else(|| {
            io::Error::other("LiteX boot RAM must fit within the BIOS 32-bit address window")
        })?;
    let firmware = address("opensbi_address")?;
    let kernel = address("kernel_address")?;
    let dtb = address("dtb_address")?;
    if kernel % (2 << 20) != 0 || dtb % 8 != 0 || firmware % 4 != 0 {
        return Err(io::Error::other("Unaligned LiteX boot address"));
    }
    let boot = root.join("boot/firmware");
    let image = root.join(format!("boot/vmlinuz-{release}"));
    let mut header = [0_u8; 64];
    let mut file = fs::File::open(&image)?;
    file.read_exact(&mut header)?;
    if &header[56..60] != b"RSC\x05" {
        return Err(io::Error::other(
            "Expected a raw RISC-V Linux Image in the kernel package",
        ));
    }
    let image_size =
        u64::from_le_bytes(header[16..24].try_into().unwrap()).max(file.seek(SeekFrom::End(0))?);
    let dtb_out = boot.join("soc.dtb");
    install(&bundle.join("soc.dtb"), &dtb_out, "644")?;
    run(Command::new("fdtput")
        .args(["-p", "-t", "s"])
        .arg(&dtb_out)
        .args([
            "/chosen",
            "bootargs",
            "console=liteuart0,115200 root=PARTUUID=d3100001-02 rootwait rw net.ifnames=0",
        ]))?;
    // Boot directly from SD using the built-in MMC and ext4 drivers.
    let properties = capture(
        Command::new("fdtget")
            .arg("-p")
            .arg(&dtb_out)
            .arg("/chosen"),
    )?;
    for property in ["linux,initrd-start", "linux,initrd-end"] {
        if properties.lines().any(|name| name == property) {
            run(Command::new("fdtput")
                .arg("-d")
                .arg(&dtb_out)
                .args(["/chosen", property]))?;
        }
    }
    let mut regions = [
        (firmware, fs::metadata(bundle.join("fw_jump.bin"))?.len()),
        (kernel, image_size),
        (dtb, fs::metadata(&dtb_out)?.len()),
    ];
    regions.sort_unstable();
    let mut end = ram_start;
    for (start, size) in regions {
        if start < end {
            return Err(io::Error::other(
                "LiteX boot images overlap or start outside RAM",
            ));
        }
        end = start
            .checked_add(size)
            .filter(|end| *end <= ram_end)
            .ok_or_else(|| io::Error::other("LiteX boot image extends beyond RAM"))?;
    }
    install(
        &bundle.join("fw_jump.bin"),
        &boot.join("fw_jump.bin"),
        "644",
    )?;
    install(&image, &boot.join("Image"), "644")?;
    fs::write(
        boot.join("boot.json"),
        format!(
            "{{\n  \"fw_jump.bin\": \"0x{firmware:x}\",\n  \"Image\": \"0x{kernel:x}\",\n  \"soc.dtb\": \"0x{dtb:x}\",\n  \"addr\": \"0x{firmware:x}\",\n  \"r2\": \"0x{dtb:x}\"\n}}\n"
        ),
    )
}
