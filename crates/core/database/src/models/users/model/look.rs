use super::*;

impl UserLook {
    const FRAMES: &'static [&'static str] = &[
        "santa",
        "globe",
        "frost",
        "dragon",
        "aquarium",
        "octopus",
        "meadow",
        "maple",
        "blossom",
        "storm",
        "flame",
        "planets",
        "headphones",
        "wings",
        "crown",
        "cat",
        "witch",
        "candy",
        "jungle",
        "hearts",
        // no longer offered
        "halo",
        "neon",
    ];
    const NAMES: &'static [&'static str] =
        &["solid", "gradient", "shine", "glow", "neon", "toon"];
    const FONTS: &'static [&'static str] =
        &["wide", "tech", "script", "comic", "classic", "pixel"];
    /// Sets that have an effect, a border and a plate each
    const THEMES: &'static [&'static str] = &[
        "christmas",
        "winter",
        "halloween",
        "valentine",
        "easter",
        "blossom",
        "maple",
        "meadow",
        "jungle",
        "ocean",
        "storm",
        "flame",
        "space",
        "royal",
        "dragon",
        "cat",
        "candy",
        "neon",
        "music",
        "heaven",
    ];
    // no longer offered, but people still have them
    const EFFECTS: &'static [&'static str] = &["snow", "embers", "stars", "petals", "rain"];
    const BORDERS: &'static [&'static str] = &["vines", "frost", "gold", "circuit", "flames"];
    const PLATES: &'static [&'static str] = &["aurora", "night", "sunset", "waves", "grid"];

    /// Whether every part of this is something the apps can show
    pub fn is_valid(&self) -> bool {
        self.colours.len() <= 2
            && self.colours.iter().all(|colour| {
                colour.len() == 7
                    && colour.starts_with('#')
                    && colour[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            && [
                (&self.frame, Self::FRAMES, &[][..]),
                (&self.name, Self::NAMES, &[]),
                (&self.font, Self::FONTS, &[]),
                (&self.effect, Self::THEMES, Self::EFFECTS),
                (&self.border, Self::THEMES, Self::BORDERS),
                (&self.plate, Self::THEMES, Self::PLATES),
            ]
            .iter()
            .all(|(chosen, known, old)| {
                chosen.as_ref().is_none_or(|chosen| {
                    known.contains(&chosen.as_str()) || old.contains(&chosen.as_str())
                })
            })
    }
}
