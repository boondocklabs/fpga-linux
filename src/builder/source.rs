use super::*;

/// Fetch a checksum-pinned source archive and unpack its declared top directory.
pub(super) fn unpack(
    base: &Path,
    url: &str,
    checksum: &str,
    archive_name: &str,
    directory: &str,
) -> io::Result<PathBuf> {
    for name in [archive_name, directory] {
        if name.is_empty()
            || Path::new(name).components().count() != 1
            || !matches!(
                Path::new(name).components().next(),
                Some(std::path::Component::Normal(_))
            )
        {
            return Err(io::Error::other("Invalid source archive or directory name"));
        }
    }
    let archive = base.join("downloads").join(archive_name);
    if !nonempty(&archive) {
        let partial = archive.with_extension("partial");
        println!("\n@@fpga\tdownload\t{archive_name}");
        run(Command::new("curl")
            .args(["--progress-bar", "-fL", "--retry", "3"])
            .arg(url)
            .arg("-o")
            .arg(&partial))?;
        fs::rename(partial, &archive)?;
        println!("\n@@fpga\tdownload-done");
    }
    let actual = capture(Command::new("sha256sum").arg(&archive))?;
    if actual.split_whitespace().next() != Some(checksum) {
        return Err(io::Error::other(format!(
            "Source checksum mismatch: {archive_name}"
        )));
    }
    let source = base.join("src").join(directory);
    if !source.is_dir() {
        run(Command::new("tar")
            .arg("-xf")
            .arg(&archive)
            .arg("-C")
            .arg(base.join("src")))?;
    }
    if !source.join("Makefile").is_file() {
        return Err(io::Error::other(format!(
            "Missing source Makefile: {}",
            source.display()
        )));
    }
    Ok(source)
}
