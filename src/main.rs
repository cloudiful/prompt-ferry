#[tokio::main]
async fn main() -> anyhow::Result<()> {
    #[cfg(feature = "embedded-frontend")]
    prompt_ferry::web_assets::register(include_dir::include_dir!(
        "$CARGO_MANIFEST_DIR/frontend/dist"
    ));
    prompt_ferry::app::run_cli().await
}
