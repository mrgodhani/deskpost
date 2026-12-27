//! How far a folder has been read, without a mail server.

mod common;

use common::*;
use sortwren_core::model::*;
use sortwren_core::{Part, Reading, Store};

fn inbox(store: &Store) -> Reading {
    open(store, "a", "INBOX", FolderRole::Inbox, 1)
}

fn left(reading: &Reading) -> (Option<u32>, Option<u32>) {
    (reading.new_after, reading.days_after)
}

fn read(store: &Store, reading: &Reading, part: Part, uids: &[u32]) {
    let batch = uids.iter().map(|uid| mail(*uid, ME, "Hello")).collect();
    store
        .store_read(reading, part, batch, NOW)
        .expect("stores the batch");
}

#[test]
fn an_interrupted_reading_goes_on_where_it_stopped() {
    let store = store();
    let reading = inbox(&store);
    assert_eq!(left(&reading), (None, Some(0)), "nothing is news yet");
    read(&store, &reading, Part::Days, &[4, 6]);
    assert_eq!(left(&inbox(&store)), (None, Some(6)));
    store.finish_days(&inbox(&store), 10).expect("finishes");
    let reading = inbox(&store);
    assert_eq!(left(&reading), (Some(9), None), "older mail is not new");
    assert_eq!(store.followed_from(&reading).expect("reads"), Some(4));
}

#[test]
fn an_empty_folder_counts_as_read() {
    let store = store();
    store.finish_days(&inbox(&store), 1).expect("finishes");
    assert_eq!(left(&inbox(&store)), (Some(0), None));
    assert_eq!(store.followed_from(&inbox(&store)).expect("reads"), None);
}

#[test]
fn a_folder_that_may_hold_old_mail_does_not_count_as_read() {
    let store = store();
    // Nothing was found, and the server does not say its next number.
    store.finish_days(&inbox(&store), 0).expect("finishes");
    assert_eq!(left(&inbox(&store)), (None, Some(0)));
}

#[test]
fn asking_for_more_days_reads_again_and_other_days_start_over() {
    let store = store();
    store.finish_days(&inbox(&store), 41).expect("finishes");
    let days = |days| {
        store
            .open_folder("a", "INBOX", FolderRole::Inbox, 1, days)
            .expect("opens")
    };
    assert_eq!(left(&days(30)), (Some(40), None), "fewer days are read");
    let year = days(365);
    assert_eq!(left(&year), (Some(40), Some(0)));
    read(&store, &year, Part::Days, &[25]);
    assert_eq!(left(&days(365)), (Some(40), Some(25)));
    assert_eq!(left(&days(DAYS)), (Some(40), Some(0)));
}

#[test]
fn a_new_numbering_starts_afresh_and_ends_a_reading_under_the_old_one() {
    let store = store();
    let old = inbox(&store);
    read(&store, &old, Part::Days, &[4]);
    store.renumber_folder("a", "INBOX", 2).expect("renumbers");
    let late = store.store_read(&old, Part::New, vec![mail(5, ME, "Late")], NOW);
    assert_eq!(late.expect_err("refuses").code, "folder_changed");
    assert!(store.finish_days(&old, 10).is_err());
    let new = open(&store, "a", "INBOX", FolderRole::Inbox, 2);
    assert_eq!(left(&new), (None, Some(0)));
    assert_eq!(store.followed_from(&new).expect("reads"), None);
    assert_eq!(list(&store, View::Inbox).len(), 1, "the mail stays");
}

#[test]
fn a_batch_that_cannot_be_stored_does_not_count_as_read() {
    let store = store();
    let reading = inbox(&store);
    let mut stray = mail(5, ME, "Hello");
    stray.account_id = "nobody".into();
    let batch = vec![mail(4, ME, "Hello"), stray];
    assert!(store.store_read(&reading, Part::Days, batch, NOW).is_err());
    assert_eq!(left(&inbox(&store)), (None, Some(0)));
    assert!(list(&store, View::Inbox).is_empty());
}
