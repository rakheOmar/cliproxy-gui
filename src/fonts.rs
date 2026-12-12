//! Confirms the app's font set registers OpenMono for the mono slot.

#[cfg(test)]
mod tests {
    use rune::{Family, text::TextSystem};

    #[test]
    fn mono_slot_resolves_to_openmono() {
        let ts = TextSystem::new(crate::app::FONTS, ("Inter", "OpenMono"));
        assert_eq!(ts.resolved_family(Family::Mono).as_deref(), Some("OpenMono"));
        assert_eq!(ts.resolved_family(Family::Sans).as_deref(), Some("Inter"));
    }
}
