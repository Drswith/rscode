//! A gallery request belongs to the current Extensions query, independently of package operations.
use std::sync::Arc;

use rscode_vsix::{ExtensionId, VsixError};

use super::{ExtensionsState, WorkerRequest};
use crate::WorkbenchApp;

pub(super) struct Filters {
    pub(super) installed: bool,
    pub(super) enabled: bool,
    pub(super) disabled: bool,
    pub(super) builtin: bool,
    pub(super) themes: bool,
    pub(super) popular: bool,
}

impl Filters {
    pub(super) fn parse(query: &str) -> Self {
        let has = |token| contains_filter(query, token);
        Self {
            installed: has("@installed"),
            enabled: has("@enabled"),
            disabled: has("@disabled"),
            builtin: has("@builtin"),
            themes: has("@category:themes") || has("@category:\"themes\""),
            popular: has("@popular"),
        }
    }

    pub(super) fn local_only(&self) -> bool {
        self.installed || self.enabled || self.disabled || self.builtin || self.themes
    }
}

pub(crate) struct SearchFailure {
    pub(super) message: String,
    pub(super) offline: bool,
}

impl SearchFailure {
    // extensionsViews.ts:1135–1147. A transport failure need not mean the client is offline.
    pub(super) fn new(error: &VsixError) -> Self {
        let offline = matches!(error, VsixError::Transport(reason)
            if reason.trim().eq_ignore_ascii_case("offline"));
        let message = if offline {
            "Unable to search the Marketplace when offline, please check your network connection."
                .into()
        } else {
            format!("Error while fetching extensions. {error}")
        };
        Self { message, offline }
    }
}

impl ExtensionsState {
    // extensionsViews.ts:224–230. The worker is shared with installs: invalidate the
    // previous reply without interrupting or dropping unrelated package operations.
    pub(crate) fn invalidate_query(&mut self) {
        self.replace_query(None);
    }

    fn replace_query(&mut self, keep_id: Option<&str>) {
        self.search_seq = self.search_seq.wrapping_add(1);
        self.searching = false;
        self.search_error = None;
        self.popular_fetched = false;
        self.marketplace_rows
            .retain(|row| Some(row.dir_key.as_str()) == keep_id);
        self.marketplace_icon_urls
            .retain(|id, _| Some(id.as_str()) == keep_id);
    }
}

impl WorkbenchApp {
    /// Dispatches an asynchronous Open VSX search on the background worker.
    pub fn trigger_extensions_search(&mut self, query: &str) {
        self.extensions.invalidate_query();
        self.extensions.popular_fetched = true;
        let seq = self.extensions.search_seq;
        let waker = Arc::clone(&self.shared_waker);
        let worker = self.extensions.ensure_worker(waker);
        self.extensions.searching = worker.send(WorkerRequest::Search {
            seq,
            query: query.to_owned(),
            size: 20,
        });
        if !self.extensions.searching {
            self.extensions.search_error = Some(SearchFailure {
                message: "Unable to queue the extension search. Refresh to try again.".into(),
                offline: false,
            });
        }
    }

    pub(crate) fn search_extensions_view(&mut self, input: String) {
        self.update_extensions_view(input, false);
    }

    fn update_extensions_view(&mut self, input: String, refresh: bool) {
        let text = input.trim();
        if Filters::parse(text).local_only()
            || (text.is_empty() && !self.extensions.installed.is_empty())
        {
            self.extensions.invalidate_query();
        } else if text.eq_ignore_ascii_case("@popular") {
            self.extensions.popular_expanded = true;
            self.trigger_extensions_search("");
        } else if let Some(id) = text.strip_prefix("@id:").and_then(ExtensionId::parse) {
            // Narrow an already loaded result by identity. Refresh always bypasses this cache.
            let key = id.dir_key();
            if !refresh
                && self
                    .extensions
                    .marketplace_rows
                    .iter()
                    .any(|row| row.dir_key == key)
            {
                self.extensions.replace_query(Some(&key));
            } else {
                self.trigger_extensions_search(text);
            }
        } else if text.starts_with('@') {
            self.extensions.invalidate_query();
        } else {
            self.trigger_extensions_search(text);
        }
        self.extensions.search_query = input;
    }

    // extensionsViewlet.ts:769–771 refreshes the current result set too.
    pub(crate) fn refresh_extensions_view(&mut self) {
        self.refresh_installed_extensions();
        self.update_extensions_view(self.extensions.search_query.clone(), true);
    }
}

fn contains_filter(query: &str, token: &str) -> bool {
    query
        .split_ascii_whitespace()
        .any(|s| s.eq_ignore_ascii_case(token))
}

#[test]
fn gallery_filters_match_whole_tokens() {
    assert!(contains_filter("  @POPULAR themes", "@popular"));
    assert!(!contains_filter("@installedExtra", "@installed"));
    assert!(contains_filter("rust @enabled", "@enabled"));
}
