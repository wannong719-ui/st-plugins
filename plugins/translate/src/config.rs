#[derive(serde::Deserialize)]
pub struct Config {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub target: String,
    #[serde(default)]
    pub input_target: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub prompt: String,
}
