use std::{
    fs::OpenOptions,
    io::{self, Read, Seek, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};

use plist::{Dictionary, Value};
use sha2::{Digest, Sha256};

use super::{SdCard, WriteProgress, is_compressed_image, is_image_path};

pub(super) fn detect_sd_cards() -> io::Result<Vec<SdCard>> {
    let disks = diskutil(&["list", "-plist", "physical"])?;
    let identifiers = disks
        .get("WholeDisks")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "diskutil omitted WholeDisks"))?;

    let media = media_entries()?;
    let mut cards = Vec::new();
    for identifier in identifiers.iter().filter_map(Value::as_string) {
        if !identifier.strip_prefix("disk").is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        }) {
            continue;
        }
        let info = diskutil(&["info", "-plist", identifier])?;
        if let Some(registry_id) = registry_id(&media, identifier)
            && let Some(card) = sd_card(identifier, &info, registry_id)
        {
            cards.push(card);
        }
    }
    Ok(cards)
}

fn diskutil(args: &[&str]) -> io::Result<Dictionary> {
    match command_plist("/usr/sbin/diskutil", args)? {
        Value::Dictionary(dict) => Ok(dict),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a diskutil dictionary",
        )),
    }
}

fn command_output(program: &str, args: &[&str]) -> io::Result<Vec<u8>> {
    let output = Command::new(program).args(args).output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "{program} {} failed ({}): {}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}

fn command_plist(program: &str, args: &[&str]) -> io::Result<Value> {
    Value::from_reader(io::Cursor::new(command_output(program, args)?))
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn media_entries() -> io::Result<Vec<Value>> {
    match command_plist("/usr/sbin/ioreg", &["-a", "-r", "-c", "IOMedia", "-d", "1"])? {
        Value::Array(entries) => Ok(entries),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected an I/O Registry media list",
        )),
    }
}

fn registry_id(entries: &[Value], identifier: &str) -> Option<u64> {
    entries
        .iter()
        .filter_map(Value::as_dictionary)
        .find_map(|entry| {
            (entry.get("BSD Name")?.as_string()? == identifier)
                .then(|| entry.get("IORegistryEntryID")?.as_unsigned_integer())
                .flatten()
        })
}

fn sd_card(identifier: &str, info: &Dictionary, registry_id: u64) -> Option<SdCard> {
    let string = |key| info.get(key).and_then(Value::as_string);
    let flag = |key| info.get(key).and_then(Value::as_boolean) == Some(true);
    if !flag("WholeDisk")
        || flag("OSInternalMedia")
        || string("DeviceIdentifier") != Some(identifier)
        || string("VirtualOrPhysical") != Some("Physical")
    {
        return None;
    }
    let size_bytes = info.get("TotalSize")?.as_unsigned_integer()?;
    let block_size = info.get("DeviceBlockSize")?.as_unsigned_integer()?;
    if size_bytes == 0 || block_size == 0 {
        return None;
    }

    let media_name = string("MediaName");
    let is_sd = match string("BusProtocol") {
        Some("Secure Digital" | "SD") => true,
        Some("USB") => flag("RemovableMedia") && media_name.is_some_and(is_sd_media_name),
        _ => false,
    };
    is_sd.then(|| SdCard {
        device_path: PathBuf::from("/dev").join(identifier),
        media_name: media_name.map(str::to_owned),
        size_bytes,
        writable: flag("Writable"),
        registry_id,
        block_size,
    })
}

pub(super) fn write_image(
    path: &Path,
    card: &SdCard,
    mut progress: impl FnMut(WriteProgress),
) -> io::Result<()> {
    if !card.writable || !is_image_path(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "select a writable SD card and an .img or .img.zst file",
        ));
    }
    progress(WriteProgress::Preparing);
    let source = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    let metadata = source.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "image must be a regular file",
        ));
    }
    let mut buffer = vec![0; 1024 * 1024];
    let mut image = if is_compressed_image(path) {
        let mut decoder =
            zstd::stream::read::Decoder::new(source)?.take(card.size_bytes.saturating_add(1));
        let mut image = tempfile::tempfile()?;
        let mut bytes = 0;
        loop {
            let count = decoder.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            bytes += count as u64;
            if bytes > card.size_bytes {
                return Err(io::Error::other(
                    "decompressed image is larger than the selected SD card",
                ));
            }
            image.write_all(&buffer[..count])?;
            progress(WriteProgress::Decompressing { bytes });
        }
        image.rewind()?;
        image
    } else {
        source
    };
    let total = image.metadata()?.len();
    if total == 0
        || total > card.size_bytes
        || total % card.block_size != 0
        || buffer.len() as u64 % card.block_size != 0
    {
        return Err(io::Error::other(
            "image must fit the SD card and align to its sector size",
        ));
    }

    let identifier = card
        .device_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::other("invalid SD card device path"))?;
    let check_target = || {
        if detect_sd_cards()?.iter().any(|current| current == card) {
            Ok(())
        } else {
            Err(io::Error::other("selected SD card changed or was removed"))
        }
    };
    progress(WriteProgress::Unmounting);
    check_target()?;
    command_output("/usr/sbin/diskutil", &["unmountDisk", identifier])?;
    let mut device = OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!("/dev/r{identifier}"))?;
    check_target()?;

    copy_and_verify(
        &mut image,
        &mut device,
        total,
        &mut buffer,
        progress,
        |device| {
            // Darwin's DKIOCSYNCHRONIZECACHE is _IO('d', 22) from sys/disk.h.
            const DKIOCSYNCHRONIZECACHE: libc::c_ulong = 0x2000_6416;
            // SAFETY: The file owns a live raw device descriptor and this ioctl takes no data pointer.
            if unsafe { libc::ioctl(device.as_raw_fd(), DKIOCSYNCHRONIZECACHE) } < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        },
    )
}

fn copy_and_verify<D: Read + Write + Seek>(
    image: &mut impl Read,
    device: &mut D,
    total: u64,
    buffer: &mut [u8],
    mut progress: impl FnMut(WriteProgress),
    flush: impl FnOnce(&mut D) -> io::Result<()>,
) -> io::Result<()> {
    progress(WriteProgress::Writing { bytes: 0, total });
    let mut written = Sha256::new();
    transfer(total, buffer, |chunk, bytes| {
        image.read_exact(chunk)?;
        device.write_all(chunk)?;
        written.update(chunk);
        progress(WriteProgress::Writing { bytes, total });
        Ok(())
    })?;

    progress(WriteProgress::Flushing);
    flush(device)?;
    device.rewind()?;
    progress(WriteProgress::Verifying { bytes: 0, total });
    let mut readback = Sha256::new();
    transfer(total, buffer, |chunk, bytes| {
        device.read_exact(chunk)?;
        readback.update(chunk);
        progress(WriteProgress::Verifying { bytes, total });
        Ok(())
    })?;
    if written.finalize() != readback.finalize() {
        return Err(io::Error::other(
            "verification failed: SD card read-back SHA-256 differs from the image",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_image_and_rejects_corrupted_readback() -> io::Result<()> {
        let data: Vec<_> = (0..1536).map(|byte| (byte % 251) as u8).collect();
        let total = data.len() as u64;
        let mut device = io::Cursor::new(vec![0; 2048]);
        let mut events = Vec::new();
        copy_and_verify(
            &mut data.as_slice(),
            &mut device,
            total,
            &mut [0; 1024],
            |event| events.push(event),
            |_| Ok(()),
        )?;
        assert_eq!(&device.get_ref()[..data.len()], data);
        assert_eq!(
            events.last(),
            Some(&WriteProgress::Verifying {
                bytes: total,
                total
            })
        );

        device.rewind()?;
        let result = copy_and_verify(
            &mut data.as_slice(),
            &mut device,
            total,
            &mut [0; 1024],
            |_| {},
            |device| {
                device.get_mut()[7] ^= 1;
                Ok(())
            },
        );
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("read-back SHA-256")
        );
        Ok(())
    }
}

fn transfer(
    total: u64,
    buffer: &mut [u8],
    mut chunk: impl FnMut(&mut [u8], u64) -> io::Result<()>,
) -> io::Result<()> {
    let mut bytes = 0;
    while bytes < total {
        let size = (total - bytes).min(buffer.len() as u64) as usize;
        bytes += size as u64;
        chunk(&mut buffer[..size], bytes)?;
    }
    Ok(())
}

fn is_sd_media_name(name: &str) -> bool {
    name.split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|part| {
            matches!(
                part.to_ascii_lowercase().as_str(),
                "sd" | "sdhc"
                    | "sdxc"
                    | "sduc"
                    | "microsd"
                    | "microsdhc"
                    | "microsdxc"
                    | "microsduc"
            )
        })
}
