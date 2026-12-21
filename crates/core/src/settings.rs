//! How newo behaves on this computer. Kept in the database, but not part of the household's data:
//! restoring a backup leaves them as they are.

use crate::{Newo, Result};

const APPEARANCE: &str = "appearance";
const START_HIDDEN: &str = "start_hidden";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    /// Light or dark as the system is.
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub const fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub appearance: Appearance,
    /// Whether amounts are hidden when the app opens.
    pub start_hidden: bool,
}

impl Newo {
    pub fn settings(&self) -> Result<Settings> {
        let appearance = self.store.setting(APPEARANCE)?;
        Ok(Settings {
            appearance: Appearance::ALL.into_iter().find(|a| Some(a.key()) == appearance.as_deref()).unwrap_or_default(),
            start_hidden: self.store.setting(START_HIDDEN)?.is_some(),
        })
    }

    pub fn save_settings(&mut self, s: &Settings) -> Result<()> {
        self.store.set_setting(APPEARANCE, (s.appearance != Appearance::default()).then(|| s.appearance.key()))?;
        self.store.set_setting(START_HIDDEN, s.start_hidden.then_some("yes"))?;
        Ok(())
    }
}
