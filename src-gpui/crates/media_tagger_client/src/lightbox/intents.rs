//! The bookkeeping of the lightbox's writes, without I/O: the save intent of a tag
//! editor (`TagIntent`, `rebase` of `createLightbox.ts`) and the pending favorite and group
//! writes per asset (`createPendingWrites`).

use std::collections::HashMap;

use crate::library::{normalize_tags, Ticket};

/// Where a write of the lightbox stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WriteState {
    #[default]
    Idle,
    /// Queued or sent; the backend has not answered.
    Pending,
    /// The last write failed; Retry is offered.
    Failed,
}

/// `list` as an edit of `confirmed`, applied to `canonical`: the canonical tags without
/// the ones the edit removed, then the ones it added (`rebase`).
pub fn rebased(list: &[String], confirmed: &[String], canonical: &[String]) -> Vec<String> {
    let removed = |tag: &String| confirmed.contains(tag) && !list.contains(tag);
    let mut next: Vec<String> = canonical
        .iter()
        .filter(|tag| !removed(tag))
        .cloned()
        .collect();
    next.extend(list.iter().filter(|tag| !confirmed.contains(tag)).cloned());
    normalize_tags(next)
}

/// What one write of an intent sends: the tags to add and to remove, and the
/// category of the tags it creates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TagWrite {
    pub add: Vec<String>,
    pub remove: Vec<String>,
    pub new_tags_category: Option<i64>,
}

/// What the tag editor of one asset wants saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TagIntent {
    /// Tells this intent from a later one of the same asset (a reply of a write that
    /// an identity reset or a new intent overtook is dropped).
    pub serial: u64,
    /// The canonical tags the edit was made on.
    pub confirmed: Vec<String>,
    /// The list the editor shows and wants saved; `None` once it is saved.
    pub desired: Option<Vec<String>>,
    pub state: WriteState,
    /// The write that is on its way.
    flight: Option<Flight>,
    /// The field each added tag was typed into: `Some` for a category's field, whose
    /// new names are created in that category (plan "tags v2"); `None` for the general
    /// field. One write carries one category, so tags added in fields of different
    /// categories go in successive writes.
    categories: HashMap<String, Option<i64>>,
}

/// A tag write that was handed to the library and is not answered yet.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Flight {
    /// The canonical tags and the wanted list when the write was handed over: the
    /// library applies the difference of the two to the tags of the moment it sends.
    base: Vec<String>,
    wanted: Vec<String>,
    /// `wanted` over the canonical tags as they are now: what the backend is asked
    /// to store.
    sent: Vec<String>,
    /// The category the write creates its new tags in.
    category: Option<i64>,
}

impl TagIntent {
    pub fn new(serial: u64, canonical: &[String]) -> Self {
        Self {
            serial,
            confirmed: canonical.to_vec(),
            desired: None,
            state: WriteState::Idle,
            flight: None,
            categories: HashMap::new(),
        }
    }

    /// The editor wants `next`; the tags it adds were typed into the field of
    /// `category` (`None`: the general field).
    pub fn want(&mut self, next: Vec<String>, category: Option<i64>) {
        let before = self.desired.as_ref().unwrap_or(&self.confirmed);
        for tag in next.iter().filter(|tag| !before.contains(tag)) {
            self.categories.insert(tag.clone(), category);
        }
        self.desired = Some(next);
    }

    /// `rebase`: the canonical tags changed under an intent that is not being
    /// written.
    pub fn rebase(&mut self, canonical: &[String]) {
        if let Some(desired) = &self.desired {
            self.desired = Some(rebased(desired, &self.confirmed, canonical));
        }
        self.confirmed = canonical.to_vec();
    }

    /// The tags to add to and to remove from the canonical list, and the intent
    /// becomes pending. `None` without something to save.
    ///
    /// The tags added in fields of another category than the first added tag's wait
    /// for the next write: the backend creates the new tags of one write in one
    /// category. The write still removes everything the editor removed.
    pub fn start(&mut self) -> Option<TagWrite> {
        let desired = self.desired.clone()?;
        let category_of = |tag: &String| self.categories.get(tag).copied().flatten();
        let added: Vec<&String> = desired
            .iter()
            .filter(|tag| !self.confirmed.contains(tag))
            .collect();
        let category = added.first().and_then(|tag| category_of(tag));
        let (add, later): (Vec<&String>, Vec<&String>) = added
            .into_iter()
            .partition(|tag| category_of(tag) == category);
        let add: Vec<String> = add.into_iter().cloned().collect();
        let wanted: Vec<String> = desired
            .iter()
            .filter(|tag| !later.contains(tag))
            .cloned()
            .collect();
        let remove = self
            .confirmed
            .iter()
            .filter(|tag| !desired.contains(tag))
            .cloned()
            .collect();
        self.flight = Some(Flight {
            base: self.confirmed.clone(),
            wanted: wanted.clone(),
            sent: wanted,
            category,
        });
        self.state = WriteState::Pending;
        Some(TagWrite {
            add,
            remove,
            new_tags_category: category,
        })
    }

    /// The canonical tags changed while the write waits behind another writer: the
    /// library will apply this write's difference to them, and the editor shows the
    /// same merge (the callback of `mutations.saveTags` in `drain`). An edit made
    /// while the write waited is merged as well and saved by the next write.
    pub fn rebase_pending(&mut self, canonical: &[String]) {
        let Some(flight) = &mut self.flight else {
            return self.rebase(canonical);
        };
        let sent = rebased(&flight.wanted, &flight.base, canonical);
        self.desired = match self.desired.take() {
            Some(desired) if desired == flight.sent => Some(sent.clone()),
            Some(desired) => Some(rebased(&desired, &self.confirmed, canonical)),
            None => None,
        };
        flight.sent = sent;
        self.confirmed = canonical.to_vec();
    }

    /// The backend stored `canonical`: the intent is saved unless the editor moved on
    /// while the write ran.
    pub fn saved(&mut self, canonical: Vec<String>) {
        let sent = self.flight.take().map(|flight| flight.sent);
        self.confirmed = canonical;
        if self.desired.is_some() && self.desired == sent {
            self.desired = None;
        }
        // Only the tags still to be added keep the field they came from.
        let desired = self.desired.as_deref().unwrap_or_default();
        let confirmed = &self.confirmed;
        self.categories
            .retain(|tag, _| desired.contains(tag) && !confirmed.contains(tag));
        self.state = WriteState::Idle;
    }

    /// The write was refused or failed: the wanted list stays for Retry.
    pub fn failed(&mut self) {
        self.flight = None;
        self.state = WriteState::Failed;
    }

    /// The write failed because the category it creates its tags in no longer exists:
    /// the tags typed into that category's field stay wanted, but as tags of the
    /// general field, so Retry does not send the same category again.
    pub fn failed_without_category(&mut self) {
        let gone = self.flight.as_ref().and_then(|flight| flight.category);
        if gone.is_some() {
            self.categories.retain(|_, category| *category != gone);
        }
        self.failed();
    }
}

/// Pending favorite or group writes per asset and identity epoch; writes queue, they
/// never reject (`createPendingWrites`).
#[derive(Debug)]
pub(super) struct PendingWrites<T> {
    entries: HashMap<i64, Entry<T>>,
}

#[derive(Debug)]
struct Entry<T> {
    epoch: u64,
    count: usize,
    latest: Ticket,
    latest_failed: Option<bool>,
    value: Option<T>,
}

impl<T> Default for PendingWrites<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }
}

impl<T> PendingWrites<T> {
    pub fn has(&self, asset_id: i64, epoch: u64) -> bool {
        self.entries
            .get(&asset_id)
            .is_some_and(|entry| entry.epoch == epoch)
    }

    /// The value the newest pending write asked for, used to chain queued toggles.
    pub fn latest(&self, asset_id: i64, epoch: u64) -> Option<&T> {
        self.entries
            .get(&asset_id)
            .filter(|entry| entry.epoch == epoch)
            .and_then(|entry| entry.value.as_ref())
    }

    pub fn start(&mut self, asset_id: i64, epoch: u64, ticket: Ticket, value: Option<T>) {
        match self.entries.get_mut(&asset_id) {
            Some(entry) if entry.epoch == epoch => {
                entry.count += 1;
                entry.latest = ticket;
                entry.latest_failed = None;
                entry.value = value;
            }
            _ => {
                self.entries.insert(
                    asset_id,
                    Entry {
                        epoch,
                        count: 1,
                        latest: ticket,
                        latest_failed: None,
                        value,
                    },
                );
            }
        }
    }

    /// The settled state after the asset's last pending write, otherwise `None`.
    /// Reflects the outcome of the latest queued write for the asset rather than
    /// sticking on an earlier superseded failure. A write of another identity epoch
    /// settles on its own and releases nothing.
    pub fn finish(
        &mut self,
        asset_id: i64,
        epoch: u64,
        ticket: Ticket,
        failed: bool,
    ) -> Option<WriteState> {
        let settled = |failed| {
            Some(if failed {
                WriteState::Failed
            } else {
                WriteState::Idle
            })
        };
        let Some(entry) = self
            .entries
            .get_mut(&asset_id)
            .filter(|entry| entry.epoch == epoch)
        else {
            return settled(failed);
        };
        if entry.latest == ticket {
            entry.latest_failed = Some(failed);
        }
        entry.count = entry.count.saturating_sub(1);
        if entry.count > 0 {
            return None;
        }
        let failed = entry.latest_failed.unwrap_or(failed);
        self.entries.remove(&asset_id);
        settled(failed)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::{rebased, PendingWrites, TagIntent, TagWrite, WriteState};
    use crate::library::Ticket;

    fn list(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|tag| (*tag).to_owned()).collect()
    }

    fn write(add: &[&str], remove: &[&str], category: Option<i64>) -> Option<TagWrite> {
        Some(TagWrite {
            add: list(add),
            remove: list(remove),
            new_tags_category: category,
        })
    }

    #[test]
    fn a_rebase_keeps_what_the_edit_added_and_removed() {
        // "queues behind an external writer and rebases its intent onto the winner".
        assert_eq!(
            rebased(
                &list(&["mine"]),
                &list(&["cat"]),
                &list(&["cat", "external"])
            ),
            ["external", "mine"]
        );
        // Nothing is added twice, and a tag the edit removed stays removed.
        assert_eq!(
            rebased(
                &list(&["cat", "a", "b"]),
                &list(&["cat", "a"]),
                &list(&["a", "cat", "dog"])
            ),
            ["a", "cat", "dog", "b"]
        );
        assert_eq!(
            rebased(
                &list(&["dog"]),
                &list(&["cat", "dog"]),
                &list(&["cat", "dog", "fox"])
            ),
            ["dog", "fox"]
        );
    }

    #[test]
    fn an_intent_is_saved_when_the_editor_did_not_move_on() {
        let mut intent = TagIntent::new(1, &list(&["cat"]));
        intent.desired = Some(list(&["cat", "a"]));
        assert_eq!(intent.start(), write(&["a"], &[], None));
        assert_eq!(intent.state, WriteState::Pending);

        intent.saved(list(&["a", "cat"]));
        assert_eq!(intent.desired, None);
        assert_eq!(intent.confirmed, ["a", "cat"]);
        assert_eq!(intent.state, WriteState::Idle);
    }

    #[test]
    fn an_edit_made_while_the_write_ran_stays_wanted() {
        let mut intent = TagIntent::new(1, &list(&["cat"]));
        intent.desired = Some(list(&["cat", "a"]));
        intent.start();
        intent.desired = Some(list(&["cat", "final"]));

        intent.saved(list(&["cat", "a"]));
        assert_eq!(intent.desired, Some(list(&["cat", "final"])));
        assert_eq!(
            intent.start(),
            write(&["final"], &["a"], None),
            "the next write removes what the first one added"
        );
    }

    #[test]
    fn a_waiting_write_is_merged_onto_the_tags_of_the_writer_ahead() {
        let mut intent = TagIntent::new(1, &list(&["cat"]));
        intent.desired = Some(list(&["mine"]));
        assert_eq!(intent.start(), write(&["mine"], &["cat"], None));

        intent.rebase_pending(&list(&["cat", "external"]));
        assert_eq!(intent.desired, Some(list(&["external", "mine"])));
        assert_eq!(intent.state, WriteState::Pending);

        // Two writers ahead: merged from the tags the edit was made on, as the
        // library does when it sends.
        intent.rebase_pending(&list(&["cat", "other"]));
        assert_eq!(intent.desired, Some(list(&["other", "mine"])));

        intent.saved(list(&["mine", "other"]));
        assert_eq!(intent.desired, None);
    }

    #[test]
    fn a_failed_write_keeps_the_wanted_list_for_retry() {
        let mut intent = TagIntent::new(1, &list(&["cat"]));
        intent.desired = Some(list(&["b"]));
        intent.start();
        intent.failed();
        assert_eq!(intent.state, WriteState::Failed);
        assert_eq!(intent.desired, Some(list(&["b"])));

        intent.rebase(&list(&["cat", "dog"]));
        assert_eq!(intent.desired, Some(list(&["dog", "b"])));
    }

    /// Tags typed into fields of different categories go in successive writes, each
    /// creating its new tags in its own category; the removals go with the first.
    #[test]
    fn tags_of_different_fields_go_in_one_write_per_category() {
        let mut intent = TagIntent::new(1, &list(&["cat"]));
        intent.want(list(&["dana"]), Some(7));
        intent.want(list(&["dana", "blond"]), Some(9));
        intent.want(list(&["dana", "blond", "dog"]), None);
        intent.want(list(&["dana", "blond", "dog", "eve"]), Some(7));
        assert_eq!(intent.start(), write(&["dana", "eve"], &["cat"], Some(7)));

        intent.saved(list(&["dana", "eve"]));
        assert_eq!(intent.state, WriteState::Idle);
        assert_eq!(
            intent.desired,
            Some(list(&["dana", "blond", "dog", "eve"])),
            "the rest is still wanted"
        );
        assert_eq!(intent.start(), write(&["blond"], &[], Some(9)));
        intent.saved(list(&["dana", "eve", "blond"]));
        assert_eq!(intent.start(), write(&["dog"], &[], None));
        intent.saved(list(&["dana", "eve", "blond", "dog"]));
        assert_eq!(intent.desired, None);
        assert!(
            intent.categories.is_empty(),
            "nothing is remembered once saved"
        );
    }

    /// The category of the failed write is gone: its tags stay wanted, as tags of the
    /// general field, so Retry cannot send the gone category again.
    #[test]
    fn a_write_into_a_gone_category_is_retried_as_the_general_field() {
        let mut intent = TagIntent::new(1, &list(&["cat"]));
        intent.want(list(&["cat", "dana"]), Some(7));
        intent.want(list(&["cat", "dana", "blond"]), Some(9));
        assert_eq!(intent.start(), write(&["dana"], &[], Some(7)));
        intent.failed_without_category();
        assert_eq!(intent.state, WriteState::Failed);
        assert_eq!(intent.desired, Some(list(&["cat", "dana", "blond"])));

        // The retry takes what was typed into the gone category with the general
        // field; the other category is left alone.
        assert_eq!(intent.start(), write(&["dana"], &[], None));
        intent.failed();
        assert_eq!(intent.start(), write(&["dana"], &[], None));
        intent.saved(list(&["cat", "dana"]));
        assert_eq!(intent.start(), write(&["blond"], &[], Some(9)));
    }

    #[test]
    fn pending_writes_count_per_asset_and_identity() {
        let mut writes = PendingWrites::<bool>::default();
        assert!(!writes.has(1, 0));
        writes.start(1, 0, Ticket(1), Some(true));
        writes.start(1, 0, Ticket(2), Some(false));
        assert!(writes.has(1, 0));
        assert_eq!(writes.latest(1, 0), Some(&false));
        assert!(!writes.has(1, 1), "another identity epoch");

        // Fail then succeed: latest write succeeded, so failure does not stick.
        assert_eq!(writes.finish(1, 0, Ticket(1), true), None);
        assert_eq!(
            writes.finish(1, 0, Ticket(2), false),
            Some(WriteState::Idle)
        );
        assert!(!writes.has(1, 0));
        assert_eq!(writes.len(), 0);

        // Succeed then fail: latest write failed, so Failed is surfaced.
        writes.start(1, 0, Ticket(3), Some(true));
        writes.start(1, 0, Ticket(4), Some(false));
        assert_eq!(writes.finish(1, 0, Ticket(3), false), None);
        assert_eq!(
            writes.finish(1, 0, Ticket(4), true),
            Some(WriteState::Failed)
        );
        assert!(!writes.has(1, 0));
        assert_eq!(writes.len(), 0);

        // Out-of-order settlement (e.g. newer write refused synchronously while
        // older write is still in flight): still reflects the latest write.
        writes.start(1, 0, Ticket(5), Some(true));
        writes.start(1, 0, Ticket(6), Some(false));
        assert_eq!(writes.finish(1, 0, Ticket(6), true), None);
        assert_eq!(
            writes.finish(1, 0, Ticket(5), false),
            Some(WriteState::Failed)
        );
        assert!(!writes.has(1, 0));
    }

    #[test]
    fn a_write_of_an_older_identity_releases_nothing() {
        let mut writes = PendingWrites::<bool>::default();
        writes.start(1, 0, Ticket(1), Some(true));
        // The ID was reused in a new epoch and written again.
        writes.start(1, 1, Ticket(2), Some(true));

        assert_eq!(
            writes.finish(1, 0, Ticket(1), true),
            Some(WriteState::Failed)
        );
        assert!(writes.has(1, 1));
        assert_eq!(
            writes.finish(1, 1, Ticket(2), false),
            Some(WriteState::Idle)
        );
    }

    /// Tags typed into another category's field wait for the next write; a merge onto
    /// the writer ahead keeps them wanted.
    #[test]
    fn tags_left_for_the_next_write_survive_a_merge_onto_the_writer_ahead() {
        let mut intent = TagIntent::new(1, &[]);
        intent.want(list(&["dana"]), Some(7));
        intent.want(list(&["dana", "blond"]), Some(9));
        assert_eq!(intent.start(), write(&["dana"], &[], Some(7)));

        intent.rebase_pending(&list(&["external"]));
        assert_eq!(intent.desired, Some(list(&["external", "dana", "blond"])));
        intent.saved(list(&["external", "dana"]));
        assert_eq!(intent.start(), write(&["blond"], &[], Some(9)));
    }

    /// The library applies the write's difference to the tags of the moment it sends,
    /// so each merge starts from the tags the edit was made on, not from the last
    /// merge: a tag the write adds that a writer ahead added and another one removed
    /// is still added, and a removal stays a removal.
    #[test]
    fn every_merge_of_a_waiting_write_starts_from_the_tags_it_was_made_on() {
        let mut intent = TagIntent::new(1, &list(&["cat"]));
        intent.want(list(&["cat", "dog"]), None);
        assert_eq!(intent.start(), write(&["dog"], &[], None));
        intent.rebase_pending(&list(&["cat", "dog"]));
        intent.rebase_pending(&list(&["cat"]));
        assert_eq!(intent.desired, Some(list(&["cat", "dog"])));
        intent.saved(list(&["cat", "dog"]));
        assert_eq!(intent.desired, None);

        let mut intent = TagIntent::new(1, &list(&["cat", "dog"]));
        intent.want(list(&["cat"]), None);
        assert_eq!(intent.start(), write(&[], &["dog"], None));
        intent.rebase_pending(&list(&["cat"]));
        intent.rebase_pending(&list(&["cat", "dog"]));
        assert_eq!(intent.desired, Some(list(&["cat"])));
        intent.saved(list(&["cat"]));
        assert_eq!(intent.desired, None);
    }

    /// A tag typed into a category's field and taken off before it was saved forgets
    /// that field: when it comes back through the canonical tags, it is a tag of the
    /// general field like every other one the editor shows.
    #[test]
    fn a_tag_taken_off_before_its_save_forgets_its_field() {
        let mut intent = TagIntent::new(1, &list(&["cat"]));
        intent.want(list(&["cat", "dana"]), Some(7));
        intent.want(list(&["cat", "eve"]), None);
        assert_eq!(intent.start(), write(&["eve"], &[], None));
        intent.saved(list(&["cat", "eve"]));
        assert_eq!(intent.desired, None);

        // Another writer adds "dana"; the editor adds "fox", then "gil" while that
        // write runs, and the writer takes "dana" away again.
        intent.rebase(&list(&["cat", "eve", "dana"]));
        intent.want(list(&["cat", "eve", "dana", "fox"]), None);
        assert_eq!(intent.start(), write(&["fox"], &[], None));
        intent.want(list(&["cat", "eve", "dana", "fox", "gil"]), None);
        intent.saved(list(&["cat", "eve", "fox"]));
        assert_eq!(
            intent.start(),
            write(&["dana", "gil"], &[], None),
            "dana is no tag of category 7 any more"
        );
    }
}
