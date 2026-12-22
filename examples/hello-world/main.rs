use serde_json::json;
use st_plugin_examples::run;
use std::process::ExitCode;

fn main() -> ExitCode {
    run("text", |request, _| {
        let name = request.value.ok_or("INVALID_INPUT")?;
        Ok((
            json!({"type":"text","value":format!("你好，{name}")}),
            vec![],
        ))
    })
}
