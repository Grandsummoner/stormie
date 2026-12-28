//! The kinds of instrument that the screens know, and their tabs.

use super::*;

/// What kind of instrument a track is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Kit,
    Multisample,
    Sampler,
    Granular,
    Wavetable,
}

impl Look {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Kit => "Drum kit",
            Self::Multisample => "Multisample",
            Self::Sampler => "Sampler",
            Self::Granular => "Granular",
            Self::Wavetable => "Wavetable",
        }
    }

    /// The tabs of the Sound page: what each is called, and what it shows.
    fn tabs(self) -> &'static [(&'static str, usize)] {
        const SAMPLE: (&str, usize) = ("Sample", 0);
        const ENVELOPE: (&str, usize) = ("Envelope", ENVELOPE_TAB);
        const FILTER: (&str, usize) = ("Filter", FILTER_TAB);
        const PLAY: (&str, usize) = ("Play", PLAY_TAB);
        const PRESETS: (&str, usize) = ("Presets", PRESETS_TAB);
        match self {
            Self::Kit | Self::Sampler => &[SAMPLE, ENVELOPE, FILTER, PRESETS],
            Self::Multisample => &[SAMPLE, ENVELOPE, FILTER, PLAY, PRESETS],
            Self::Granular => &[("Grain", 0), ENVELOPE, FILTER, PLAY, PRESETS],
            Self::Wavetable => &[("Waves", 0), ENVELOPE, FILTER, PLAY, PRESETS],
        }
    }
}

impl Ui {
    pub(super) fn look(&self, project: &Project, track: usize) -> Look {
        match project.tracks[track].kind {
            DRUMS => Look::Kit,
            SAMPLER => Look::Sampler,
            GRANULAR => Look::Granular,
            WAVETABLE => Look::Wavetable,
            _ => Look::Multisample,
        }
    }

    /// The tabs of the page: what each is called, and what it shows.
    pub(super) fn tabs_of(
        &self,
        page: Page,
        project: &Project,
    ) -> &'static [(&'static str, usize)] {
        match page {
            Page::Inst => self.look(project, self.track).tabs(),
            Page::Mixer => &[("Tracks", 0), ("Sends", 1)],
            Page::Proj => &[
                ("Project", 0),
                ("System", SYSTEM_TAB),
                ("Monitor", MONITOR_TAB),
            ],
            Page::Fx => &[("Track", 0), ("Master", 1)],
            _ => &[],
        }
    }

    /// What the page shows. A tab that the chosen track doesn't have counts as the first.
    pub(super) fn shown_tab(&self, project: &Project) -> usize {
        let tab = self.tab();
        let tabs = self.tabs_of(self.page, project);
        if tabs.iter().any(|(_, shows)| *shows == tab) {
            tab
        } else {
            0
        }
    }

    pub(super) fn next_tab(&mut self, project: &Project) {
        let tabs = self.tabs_of(self.page, project);
        if tabs.is_empty() {
            return;
        }
        let tab = self.shown_tab(project);
        let at = tabs.iter().position(|(_, shows)| *shows == tab);
        let next = tabs[(at.unwrap_or(0) + 1) % tabs.len()].1;
        self.tabs[self.page as usize] = next as u8;
    }
}
