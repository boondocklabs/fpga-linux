use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

pub(crate) fn cache_dir() -> io::Result<PathBuf> {
    let cache = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME").map(|home| {
                PathBuf::from(home).join(if cfg!(target_os = "macos") {
                    "Library/Caches"
                } else {
                    ".cache"
                })
            })
        })
        .ok_or_else(|| io::Error::other("Set HOME or XDG_CACHE_HOME"))?;
    Ok(env::current_dir()?
        .join(cache)
        .join("fpga-linux")
        .join(BUNDLE))
}

include!(concat!(env!("OUT_DIR"), "/bundle.rs"));

pub(crate) fn install_bundle(base: &Path) -> io::Result<()> {
    use std::{io::Write, os::unix::fs::PermissionsExt};
    fs::create_dir_all(base)?;
    for (name, contents) in FILES {
        let destination = base.join(name);
        let parent = destination.parent().expect("embedded file has a parent");
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(contents)?;
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
        file.persist(destination)?;
    }
    Ok(())
}
