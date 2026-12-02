//! FPGA SD image builder and terminal configurator.

pub mod builder;
mod bundle;
pub mod sd_writer;

#[cfg(feature = "tui")]
pub mod tui;
#[cfg(feature = "tui")]
mod widgets;
