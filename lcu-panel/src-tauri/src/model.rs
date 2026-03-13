use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub title: String,
    pub severity: String, // "good" | "warn" | "info"
    pub explain: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummonerSnapshot {
    pub name: String,
    pub puuid: Option<String>,
    pub recent20_winrate: Option<f32>,
    pub tags: Vec<Tag>,
}
