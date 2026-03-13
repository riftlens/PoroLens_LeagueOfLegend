use crate::model::{SummonerSnapshot, Tag};

/// Build UI tags based on recent winrate.
/// Input: player snapshot.
/// Output: tag list (may be empty).
pub fn build_tags(s: &SummonerSnapshot) -> Vec<Tag> {
    let mut out = vec![];

    if let Some(wr) = s.recent20_winrate {
        if wr >= 0.65 {
            out.push(Tag {
                id: "hot_streak".into(),
                title: "手感火热".into(),
                severity: "good".into(),
                explain: "近20场胜率较高，可考虑围绕其舒适英雄展开。".into(),
            });
        } else if wr <= 0.38 {
            out.push(Tag {
                id: "cold_streak".into(),
                title: "状态偏冷".into(),
                severity: "warn".into(),
                explain: "近20场胜率偏低，建议关注其分路压力。".into(),
            });
        }
    }

    out
}
