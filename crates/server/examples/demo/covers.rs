//! Placeholder covers for the demo, drawn here: the demo and the end-to-end tests never go online,
//! and the repository ships no publisher's art. They are put where a server keeps the covers it
//! fetched (`<data>/covers/<steam id>.svg`, `<data>/steam-ids.json`), so the real code serves them.

use std::path::Path;

/// The demo's Steam games: name, Steam app id, two colours. The Switch game and the custom game
/// have no Steam id and keep the tile with initials.
const GAMES: &[(&str, u32, &str, &str)] = &[
    ("ELDEN RING", 1245620, "#3b3423", "#c9a54a"),
    ("Hades II", 1145350, "#2a1236", "#d9653b"),
    ("Stardew Valley", 413150, "#1e4a2c", "#8fd16a"),
    ("Hollow Knight", 367520, "#141d2b", "#9fb8d8"),
    ("Baldur's Gate 3", 1086940, "#2b1414", "#c7483f"),
];

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('\'', "&apos;")
}

/// A 600×900 poster: a gradient, a few circles and the name.
fn svg(name: &str, dark: &str, light: &str) -> String {
    let words: Vec<&str> = name.split(' ').collect();
    let lines: String = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            format!(
                r#"<tspan x="60" dy="{}">{}</tspan>"#,
                if i == 0 { 0 } else { 84 },
                escape(w)
            )
        })
        .collect();
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 900" width="600" height="900">
<defs><linearGradient id="g" x1="0" y1="0" x2="0.4" y2="1"><stop offset="0" stop-color="{light}"/><stop offset="0.75" stop-color="{dark}"/></linearGradient></defs>
<rect width="600" height="900" fill="url(#g)"/>
<circle cx="470" cy="210" r="150" fill="{dark}" opacity="0.35"/>
<circle cx="120" cy="420" r="240" fill="#ffffff" opacity="0.06"/>
<rect x="60" y="560" width="80" height="8" fill="{light}"/>
<text x="60" y="660" font-family="sans-serif" font-size="76" font-weight="700" fill="#ffffff">{lines}</text>
</svg>"##
    )
}

pub fn write(data_dir: &Path) -> anyhow::Result<()> {
    let dir = data_dir.join("covers");
    std::fs::create_dir_all(&dir)?;
    let mut ids = serde_json::Map::new();
    for (name, id, dark, light) in GAMES {
        std::fs::write(dir.join(format!("{id}.svg")), svg(name, dark, light))?;
        ids.insert((*name).into(), (*id).into());
    }
    std::fs::write(data_dir.join("steam-ids.json"), serde_json::to_vec(&ids)?)?;
    Ok(())
}
