//! How much an agent may do in 10 minutes and before the user has looked.

use super::*;
use crate::store::agents::TEN_MINUTES;
use crate::store::agents::limits::{CHANGES, DRAFTS, READS, SEARCHES, UNREVIEWED};

const SECOND: Millis = 1000;

fn count(
    store: &Store,
    id: AgentId,
    tool: AgentTool,
    amount: u32,
    now: Millis,
) -> Option<AgentStop> {
    store
        .count_agent_work(id, tool, amount, now)
        .expect("counts")
}

fn counts(store: &Store, id: AgentId, now: Millis) -> AgentCounts {
    store.agent_counts(id, now).expect("reads the counts")
}

fn until(at: Millis) -> Option<AgentStop> {
    Some(AgentStop::Until { at })
}

#[test]
fn the_limits_are_the_ones_that_were_decided() {
    assert_eq!(
        (SEARCHES, READS, CHANGES, DRAFTS, UNREVIEWED),
        (60, 200, 500, 50, 2000)
    );
    assert_eq!(TEN_MINUTES, 10 * MINUTE);
}

#[test]
fn the_61st_search_in_10_minutes_is_refused() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    for n in 0..60 {
        let at = NOW + n * SECOND;
        assert_eq!(count(&store, id, AgentTool::Search, 1, at), None, "{n}");
    }
    let now = NOW + MINUTE;
    assert_eq!(counts(&store, id, now).searches, 60);
    // The first of them is 10 minutes old at the time that is named.
    let next = NOW + TEN_MINUTES;
    assert_eq!(count(&store, id, AgentTool::Search, 1, now), until(next));
    assert_eq!(
        counts(&store, id, now).searches,
        60,
        "a refusal counts for nothing"
    );
    assert_eq!(
        count(&store, id, AgentTool::Search, 1, next - 1),
        until(next)
    );
    assert_eq!(count(&store, id, AgentTool::Search, 1, next), None);
    assert_eq!(
        count(&store, id, AgentTool::Search, 1, next),
        until(next + SECOND)
    );
    // The other limits are counted apart.
    assert_eq!(count(&store, id, AgentTool::Read, 1, now), None);
    assert_eq!(count(&store, id, AgentTool::WriteDraft, 1, now), None);
    assert_eq!(count(&store, id, AgentTool::Change, 50, now), None);
}

#[test]
fn the_201st_read_in_10_minutes_is_refused() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    for n in 0..200 {
        assert_eq!(count(&store, id, AgentTool::Read, 1, NOW + n), None, "{n}");
    }
    let stopped = count(&store, id, AgentTool::Read, 1, NOW + MINUTE);
    assert_eq!(stopped, until(NOW + TEN_MINUTES));
    assert_eq!(counts(&store, id, NOW + MINUTE).reads, 200);
    assert_eq!(count(&store, id, AgentTool::Search, 1, NOW + MINUTE), None);
}

#[test]
fn the_51st_draft_in_10_minutes_is_refused_written_or_changed() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    for n in 0..50 {
        let tool = if n % 2 == 0 {
            AgentTool::WriteDraft
        } else {
            AgentTool::ChangeDraft
        };
        assert_eq!(count(&store, id, tool, 1, NOW + n), None, "{n}");
    }
    for tool in [AgentTool::WriteDraft, AgentTool::ChangeDraft] {
        let stopped = count(&store, id, tool, 1, NOW + MINUTE);
        assert_eq!(stopped, until(NOW + TEN_MINUTES));
    }
    assert_eq!(counts(&store, id, NOW + MINUTE).drafts, 50);
}

#[test]
fn a_change_that_would_pass_500_in_10_minutes_is_refused_whole() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    // 480 conversations, of which the first 30 are the oldest.
    assert_eq!(count(&store, id, AgentTool::Change, 30, NOW), None);
    for n in 1..=9 {
        let at = NOW + n * MINUTE / 2;
        assert_eq!(count(&store, id, AgentTool::Change, 50, at), None, "{n}");
    }
    let now = NOW + 5 * MINUTE;
    assert_eq!(counts(&store, id, now).changes, 480);

    let stopped = count(&store, id, AgentTool::Change, 21, now);
    assert_eq!(
        stopped,
        until(NOW + TEN_MINUTES),
        "when the first 30 are old"
    );
    assert_eq!(counts(&store, id, now).changes, 480, "nothing of it counts");
    // Asking does not count either.
    let asked = store.agent_stop(id, AgentTool::Change, 21, now);
    assert_eq!(asked.expect("asks"), until(NOW + TEN_MINUTES));
    assert_eq!(
        store
            .agent_stop(id, AgentTool::Change, 20, now)
            .expect("asks"),
        None
    );
    assert_eq!(counts(&store, id, now).changes, 480);

    assert_eq!(count(&store, id, AgentTool::Change, 20, now), None);
    assert_eq!(counts(&store, id, now).changes, 500);
    // One more has to wait for the first 30, and 31 more for the next 50 too.
    assert_eq!(
        count(&store, id, AgentTool::Change, 1, now),
        until(NOW + TEN_MINUTES)
    );
    let later = NOW + MINUTE / 2 + TEN_MINUTES;
    assert_eq!(count(&store, id, AgentTool::Change, 31, now), until(later));
    // Undo is not held back and counts for nothing.
    assert_eq!(count(&store, id, AgentTool::Undo, 50, now), None);
    assert_eq!(counts(&store, id, now).changes, 500);
    assert_eq!(counts(&store, id, now).changes_since_review, 500);
}

/// What the settings show: an agent is refused a call that would pass a
/// limit, so they ask for the largest change one call can make.
#[test]
fn the_largest_change_of_one_call_is_what_is_asked_for_the_settings() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let asked = |now| store.agent_changes_stop(id, now).expect("asks");
    for n in 0..9 {
        assert_eq!(count(&store, id, AgentTool::Change, 50, NOW + n), None);
    }
    assert_eq!(asked(NOW + MINUTE), None, "450 and 50 more pass");
    assert_eq!(count(&store, id, AgentTool::Change, 1, NOW + 9), None);
    assert_eq!(asked(NOW + MINUTE), until(NOW + TEN_MINUTES));
    assert_eq!(asked(NOW + TEN_MINUTES), None);
    assert_eq!(
        counts(&store, id, NOW + MINUTE).changes,
        451,
        "asking counts nothing"
    );

    // Before a review: from 1,951 on.
    for n in 1..=30 {
        let at = NOW + n * 2 * TEN_MINUTES;
        assert_eq!(count(&store, id, AgentTool::Change, 50, at), None);
    }
    let later = NOW + 100 * TEN_MINUTES;
    assert_eq!(counts(&store, id, later).changes_since_review, 1951);
    assert_eq!(asked(later), Some(AgentStop::Review));
    store.agents_reviewed().expect("notes the look");
    assert_eq!(asked(later), None);
}

#[test]
fn what_is_older_than_10_minutes_counts_no_more() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    assert_eq!(count(&store, id, AgentTool::Change, 50, NOW), None);
    assert_eq!(count(&store, id, AgentTool::Change, 7, NOW + MINUTE), None);
    assert_eq!(counts(&store, id, NOW + TEN_MINUTES - 1).changes, 57);
    assert_eq!(counts(&store, id, NOW + TEN_MINUTES).changes, 7);
    assert_eq!(counts(&store, id, NOW + 11 * MINUTE).changes, 0);
    // What no longer counts is not kept.
    assert_eq!(
        count(&store, id, AgentTool::Change, 1, NOW + 11 * MINUTE),
        None
    );
    assert_eq!(rows(&store, "agent_counts"), 1);
    assert_eq!(
        counts(&store, id, NOW + 11 * MINUTE).changes_since_review,
        58
    );
}

#[test]
fn after_2000_changes_they_are_refused_until_the_list_is_opened() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let (other, _) = added(&store, "Codex");
    // 40 calls of 50, never more than 500 in 10 minutes.
    let mut now = NOW;
    for n in 0..40 {
        now = NOW + n * MINUTE;
        assert_eq!(count(&store, id, AgentTool::Change, 50, now), None, "{n}");
    }
    assert_eq!(counts(&store, id, now).changes_since_review, 2000);
    // Waiting does not help.
    for now in [now, now + 60 * MINUTE] {
        let stopped = count(&store, id, AgentTool::Change, 1, now);
        assert_eq!(stopped, Some(AgentStop::Review));
        let asked = store.agent_stop(id, AgentTool::Change, 1, now);
        assert_eq!(asked.expect("asks"), Some(AgentStop::Review));
    }
    now += 60 * MINUTE;
    assert_eq!(counts(&store, id, now).changes_since_review, 2000);
    // It can still read, and undo. Another agent has a count of its own.
    for tool in [AgentTool::Search, AgentTool::Read, AgentTool::Undo] {
        assert_eq!(count(&store, id, tool, 1, now), None, "{tool:?}");
    }
    assert_eq!(count(&store, other, AgentTool::Change, 50, now), None);

    store
        .agents_reviewed()
        .expect("notes that the list was opened");
    assert_eq!(counts(&store, id, now).changes_since_review, 0);
    assert_eq!(counts(&store, other, now).changes_since_review, 0);
    assert_eq!(
        counts(&store, other, now).changes,
        50,
        "the 10 minutes go on"
    );
    assert_eq!(count(&store, id, AgentTool::Change, 50, now), None);
    assert_eq!(counts(&store, id, now).changes_since_review, 50);
}

#[test]
fn a_change_that_would_pass_2000_before_a_review_is_refused_whole() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    for n in 0..39 {
        let at = NOW + n * MINUTE;
        assert_eq!(count(&store, id, AgentTool::Change, 50, at), None, "{n}");
    }
    let now = NOW + 60 * MINUTE;
    assert_eq!(count(&store, id, AgentTool::Change, 30, now), None);
    assert_eq!(
        count(&store, id, AgentTool::Change, 21, now),
        Some(AgentStop::Review)
    );
    assert_eq!(counts(&store, id, now).changes_since_review, 1980);
    assert_eq!(counts(&store, id, now).changes, 30);
    assert_eq!(count(&store, id, AgentTool::Change, 20, now), None);
}

#[test]
fn a_restart_resets_no_limit() {
    let (_folder, path, store) = on_file();
    let (id, _) = added(&store, "Claude Code");
    for n in 0..60 {
        assert_eq!(count(&store, id, AgentTool::Search, 1, NOW + n), None);
    }
    for n in 0..10 {
        assert_eq!(count(&store, id, AgentTool::Change, 50, NOW + n), None);
    }
    assert_eq!(count(&store, id, AgentTool::Read, 1, NOW), None);
    assert_eq!(count(&store, id, AgentTool::ChangeDraft, 1, NOW), None);
    let before = counts(&store, id, NOW + MINUTE);
    store.close().expect("closes");

    let store = Store::open(&path, &file_key(1)).expect("opens");
    assert_eq!(counts(&store, id, NOW + MINUTE), before);
    let expected = AgentCounts {
        searches: 60,
        reads: 1,
        changes: 500,
        drafts: 1,
        changes_since_review: 500,
    };
    assert_eq!(before, expected);
    let next = until(NOW + TEN_MINUTES);
    assert_eq!(count(&store, id, AgentTool::Search, 1, NOW + MINUTE), next);
    assert_eq!(count(&store, id, AgentTool::Change, 1, NOW + MINUTE), next);
}

#[test]
fn each_agent_has_limits_of_its_own_and_a_removed_one_leaves_no_count() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let (other, _) = added(&store, "Codex");
    for n in 0..60 {
        assert_eq!(count(&store, id, AgentTool::Search, 1, NOW + n), None);
    }
    assert_eq!(count(&store, id, AgentTool::Change, 5, NOW), None);
    assert_eq!(
        count(&store, other, AgentTool::Search, 1, NOW + MINUTE),
        None
    );
    assert_eq!(counts(&store, other, NOW + MINUTE).searches, 1);

    store.remove_agent(id).expect("removes");
    assert_eq!(counts(&store, id, NOW + MINUTE), AgentCounts::default());
    assert_eq!(rows(&store, "agent_counts"), 1);
    assert_eq!(rows(&store, "agent_reviews"), 0);
    assert_eq!(counts(&store, other, NOW + MINUTE).searches, 1);
}

#[test]
fn nothing_is_counted_for_an_agent_that_does_not_exist_or_for_no_work() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    let gone = store.count_agent_work(id + 1, AgentTool::Search, 1, NOW);
    assert_eq!(code(gone), "not_found");
    assert_eq!(
        store
            .agent_stop(id + 1, AgentTool::Search, 1, NOW)
            .expect("asks"),
        None
    );
    assert_eq!(count(&store, id, AgentTool::Change, 0, NOW), None);
    assert_eq!(counts(&store, id, NOW), AgentCounts::default());
    assert_eq!(rows(&store, "agent_counts"), 0);
}

#[test]
fn erasing_everything_leaves_no_count() {
    let store = store();
    let (id, _) = added(&store, "Claude Code");
    assert_eq!(count(&store, id, AgentTool::Change, 50, NOW), None);
    assert_eq!(count(&store, id, AgentTool::Search, 1, NOW), None);
    store.erase_all(&[]).expect("erases");
    for table in ["agent_counts", "agent_reviews"] {
        assert_eq!(rows(&store, table), 0, "{table}");
    }
    // The first agent of the new mailbox starts from nothing.
    add_account(&store, "a", ME, MailProvider::Custom);
    let (new, _) = added(&store, "Claude Code");
    assert_eq!(counts(&store, new, NOW), AgentCounts::default());
}

/// What tells people of the limits reads them here.
#[test]
fn the_limits_are_told_as_they_are_kept() {
    use crate::store::agents::limits::AGENT_LIMITS as TOLD;
    assert_eq!(
        (TOLD.searches, TOLD.reads, TOLD.changes, TOLD.drafts),
        (SEARCHES, READS, CHANGES, DRAFTS)
    );
    assert_eq!(TOLD.changes_before_review, UNREVIEWED);
    assert_eq!(
        (TOLD.minutes, TOLD.undo_hours, TOLD.listed),
        (10, 24, 10_000)
    );
}
