fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    if command.as_deref() == Some(std::ffi::OsStr::new("--run-image-builder")) {
        return fpga_config::builder::entry(args);
    }
    #[cfg(target_os = "macos")]
    if command.as_deref() == Some(std::ffi::OsStr::new("--write-sd-worker")) {
        return fpga_config::tui::write_sd_worker(args);
    }
    fpga_config::tui::run_app()
}
