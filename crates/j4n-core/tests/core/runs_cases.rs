//! The fold `runs`: a start that finds the run before it with no end, or ended by a signal, has one thing to say; an end the operator
//! chose, and a Log with no marks of its runs, have none. The doctor counts both, from the fold or from its snapshot on disk.

use crate::world::{Scratch, open_log};
use j4n_core::doctor::{Facts, report};
use j4n_core::fold::Folds;
use j4n_core::runs::{Ends, QUIT, RESTART, Runs};

/// The fold of `log` as a start finds it: added, the Log read into it.
fn runs_of(s: &Scratch, log: &j4n_core::log::Log) -> (Folds, Runs) {
    let folds = Folds::new(&s.join(".j4n/folds"));
    let runs = Runs::new();
    assert!(folds.add(Box::new(runs.clone()), log.head()).is_empty());
    folds.attach(log).expect("attached");
    (folds, runs)
}

#[test]
fn a_run_with_no_end_or_ended_by_a_signal_is_left_and_one_the_operator_ended_is_not() {
    let s = Scratch::new("runs-left");
    let (log, _clock) = open_log(&s);
    log.append(crate::world::ev("chat.say", serde_json::json!({ "text": "a Log of 0.1.x" }))).expect("written");
    let (_folds, runs) = runs_of(&s, &log);
    assert_eq!(runs.left(), None, "a Log with no marks says nothing");
    Runs::start(&log, 41, "0.1.1").expect("written");
    let left = runs.left().expect("a start with no end");
    assert_eq!((left.start.pid, left.how.clone(), left.start.build.as_str()), (41, None, "0.1.1"));
    let note = left.note(&["t3".into()]);
    assert!(note.contains("ended without `:q`") && note.contains("0.1.1") && note.contains("t3 was stopped as interrupted"), "{note}");
    // the next start: the open run is counted as an end nobody chose, and the operator's own end says nothing after it
    Runs::start(&log, 42, "0.1.1").expect("written");
    Runs::end(&log, QUIT, &["t4".into()]).expect("written");
    assert_eq!(runs.left(), None, ":q");
    Runs::start(&log, 43, "0.1.1").expect("written");
    Runs::end(&log, RESTART, &[]).expect("written");
    assert_eq!(runs.left(), None, ":restart");
    Runs::start(&log, 44, "0.1.1").expect("written");
    Runs::end(&log, "term", &["t5".into(), "t6".into()]).expect("written");
    let left = runs.left().expect("a signal's end");
    assert_eq!((left.how.as_deref(), left.stopped.clone()), (Some("term"), vec!["t5".to_string(), "t6".to_string()]));
    assert!(left.note(&[]).contains("SIGTERM") && left.note(&[]).contains("t5, t6 were stopped"), "{}", left.note(&[]));
    assert_eq!(runs.ends(), Ends { runs: 4, unclean: 1, signal: 1 });
}

#[test]
fn the_doctor_counts_the_ends_from_the_saved_fold_and_says_nothing_when_none_went_wrong() {
    let s = Scratch::new("runs-doctor");
    let (log, _clock) = open_log(&s);
    let (folds, _runs) = runs_of(&s, &log);
    Runs::start(&log, 41, "0.1.1").expect("written");
    Runs::end(&log, QUIT, &[]).expect("written");
    log.sync();
    folds.settle();
    let clean = Runs::saved(&s.join(".j4n/folds")).expect("a snapshot");
    assert_eq!(clean, Ends { runs: 1, unclean: 0, signal: 0 });
    assert!(report(&Facts { ends: clean, ..Facts::default() }).rows.iter().all(|r| r.kind != "ends"), "nothing went wrong: no row");
    Runs::start(&log, 42, "0.1.1").expect("written");
    Runs::start(&log, 43, "0.1.1").expect("written");
    Runs::end(&log, "hup", &[]).expect("written");
    log.sync();
    folds.settle();
    let ends = Runs::saved(&s.join(".j4n/folds")).expect("a snapshot");
    assert_eq!(ends, Ends { runs: 3, unclean: 1, signal: 1 });
    let r = report(&Facts { ends, ..Facts::default() });
    let row = r.rows.iter().find(|r| r.kind == "ends").expect("a row");
    assert_eq!(row.what, "3 runs · 1 ended without `:q` · 1 by a signal or a closed terminal");
    assert!(Runs::saved(&s.join("nowhere")).is_none());
}

/// A task the way out wrote as stopped and the next start stopped again (the loop did not stop it in time) is named once in the note.
#[test]
fn a_task_stopped_by_the_way_out_and_again_by_the_start_is_named_once() {
    let s = Scratch::new("runs-twice");
    let (log, _clock) = open_log(&s);
    let (_folds, runs) = runs_of(&s, &log);
    Runs::start(&log, 41, "0.1.1").expect("written");
    Runs::end(&log, "term", &["t1".into(), "t2".into()]).expect("written");
    let note = runs.left().expect("a signal's end").note(&["t1".into(), "t3".into()]);
    assert!(note.contains("t1, t2, t3 were stopped as interrupted"), "{note}");
    let one = runs.left().expect("a signal's end").note(&["t1".into()]);
    assert!(one.contains("t1, t2 were stopped") && one.matches("t1").count() == 1, "{one}");
}
