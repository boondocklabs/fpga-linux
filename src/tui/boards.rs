include!(concat!(env!("OUT_DIR"), "/boards.rs"));

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Board {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) image: String,
    pub(super) bundled_gateware: bool,
    #[serde(rename = "build")]
    build: toml::Table,
}

impl Board {
    pub(super) fn agilex5_boot(&self) -> bool {
        self.build.get("boot_flow").and_then(toml::Value::as_str) == Some("agilex5-qspi")
    }

    pub(super) fn litex_boot(&self) -> bool {
        self.build.get("boot_flow").and_then(toml::Value::as_str) == Some("litex-bios")
    }
}

pub(super) static BOARDS: std::sync::LazyLock<Vec<Board>> = std::sync::LazyLock::new(|| {
    BOARD_DEFINITIONS
        .iter()
        .map(|definition| toml::from_str(definition).expect("invalid bundled board definition"))
        .collect()
});
