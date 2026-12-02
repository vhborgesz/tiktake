//! Query planning: specific, artist-bound queries instead of generic ones.

#[derive(Debug, Clone)]
pub struct PlannedQuery {
    pub category: String,
    pub query: String,
}

/// (category key, UI label, templates). `{a}` = artist, `{y}` = current year, `{p}` = previous year.
pub const CATEGORIES: &[(&str, &str, &[&str])] = &[
    ("live", "Live performances", &["{a} live performance", "{a} live {y}"]),
    ("concert", "Concert footage", &["{a} concert footage", "{a} concert crowd"]),
    ("music video", "Music videos", &["{a} official music video"]),
    ("backstage", "Backstage", &["{a} backstage footage"]),
    ("interview", "Interviews", &["{a} interview"]),
    ("appearance", "Public appearances", &["{a} {y} appearance", "{a} {p} appearance"]),
    ("festival", "Festival performances", &["{a} festival performance"]),
    ("behind the scenes", "Behind the scenes", &["{a} behind the scenes"]),
    ("studio", "Studio sessions", &["{a} studio session"]),
    ("documentary", "Documentary footage", &["{a} documentary"]),
    ("photoshoot", "Photoshoots", &["{a} photoshoot"]),
    ("events", "Music events", &["{a} fashion week", "{a} red carpet"]),
];

/// Build an interleaved plan: first template of each category, then second templates…
/// so that truncating the list (API quota) still keeps variety.
pub fn build(artist: &str, categories: &[String], year: i32) -> Vec<PlannedQuery> {
    let a = artist.trim();
    let selected: Vec<_> = CATEGORIES
        .iter()
        .filter(|(k, _, _)| categories.is_empty() || categories.iter().any(|c| c.eq_ignore_ascii_case(k)))
        .collect();
    let mut out = Vec::new();
    for round in 0..3 {
        for (key, _, templates) in &selected {
            if let Some(t) = templates.get(round) {
                let q = t.replace("{a}", a).replace("{y}", &year.to_string()).replace("{p}", &(year - 1).to_string());
                out.push(PlannedQuery { category: key.to_string(), query: q });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn plan_is_specific_and_interleaved() {
        let p = super::build("Playboi Carti", &[], 2026);
        assert_eq!(p[0].query, "Playboi Carti live performance");
        assert_eq!(p[1].query, "Playboi Carti concert footage");
        assert!(p.iter().any(|q| q.query == "Playboi Carti 2026 appearance"));
        assert!(p.iter().all(|q| q.query.starts_with("Playboi Carti ")));
        let only = super::build("Yeat", &["interview".into()], 2026);
        assert_eq!(only.len(), 1);
    }
}
