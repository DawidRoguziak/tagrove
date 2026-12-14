//! Helpers shared by the test modules of this binary.

use media_tagger_client::{
    i18n::Language, library::LibraryInput, library::Mutation, library::Ticket,
    runtime::RuntimeConfig, runtime::RuntimeInput, theme::ThemeName,
};
use media_tagger_core::{
    models::ScanCompletion, models::ScanSummary, models::SetAssetTagsSummary,
    models::TagQueryImpact,
};
use std::time::Duration;

pub const DARK_EN: RuntimeConfig = RuntimeConfig {
    theme: ThemeName::Dark,
    palette: media_tagger_client::theme::Palette::Indigo,
    language: Language::En,
    motion: media_tagger_client::prefs::MotionPreference::System,
    tutorial_completed: true,
};

pub fn summary(indexed: usize) -> ScanSummary {
    ScanSummary {
        completion: ScanCompletion::Complete,
        indexed,
        removed: 0,
        failed: 0,
    }
}

pub fn list(tags: &[&str]) -> Vec<String> {
    tags.iter().map(|tag| (*tag).to_owned()).collect()
}

pub fn saved(asset_id: i64, tags: Vec<String>) -> SetAssetTagsSummary {
    SetAssetTagsSummary {
        vocabulary_changed: false,
        query_impact: TagQueryImpact::None,
        asset_id,
        changed: true,
        tags,
        revision: 2,
    }
}

pub const VERSION: &str = "0123456789abcdef";

pub const MS: fn(u64) -> Duration = Duration::from_millis;

/// A tag write on one asset, as the bulk dock sends it.
pub fn merge(ticket: u64, asset_id: i64) -> RuntimeInput {
    RuntimeInput::library(LibraryInput::Mutate {
        ticket: Ticket(ticket),
        mutation: Mutation::MergeTags {
            asset_ids: vec![asset_id],
            tags: vec!["synthetic".into()],
            new_tags_category: None,
        },
    })
}
