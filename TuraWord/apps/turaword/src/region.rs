//! The system region new documents follow (#838): the paper File › New starts on, the default
//! measurement unit and the decimal separator.
//!
//! `TURAWORD_REGION` names a region outright; otherwise it is the system's regional format,
//! read once for desktop and web by [`turaword_ui_egui::i18n::system_region`].

/// The system region.
pub fn system() -> turaword_engine::Region {
    let named = turaword_control_key::env_var("TURAWORD_REGION").filter(|v| !v.trim().is_empty());
    // Runs without preferences (agents' and screenshot runs) behave the same on every machine:
    // en-US unless `TURAWORD_REGION` says otherwise.
    if turaword_control_key::env_var_os("TURAWORD_NO_PREFS").is_some() && named.is_none() {
        return turaword_engine::Region::default();
    }
    if let Some(tag) = named {
        return turaword_engine::Region::from_tag(&tag);
    }
    turaword_ui_egui::i18n::system_region()
}
