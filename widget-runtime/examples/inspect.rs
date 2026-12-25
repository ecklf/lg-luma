//! Read a widget source from stdin using the same sandbox as the paired editor.
use luma_widget_runtime::Source;

fn main() -> Result<(), String> {
    let source: Source =
        serde_json::from_reader(std::io::stdin().lock()).map_err(|e| e.to_string())?;
    serde_json::to_writer(std::io::stdout().lock(), &source.inspect()?).map_err(|e| e.to_string())
}
