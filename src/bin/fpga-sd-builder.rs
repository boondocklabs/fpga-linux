fn main() -> std::io::Result<()> {
    fpga_config::builder::cli(std::env::args_os().skip(1))
}
