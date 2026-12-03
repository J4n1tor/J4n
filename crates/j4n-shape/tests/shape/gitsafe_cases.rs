//! The shaper's file list is read through J4n's own git: over a hostile repository ([`Hostile`]) nothing its config runs.

use crate::gitsafe_fixture::{Hostile, again_with_global};
use j4n_core::log::{Log, Opts, Scope};
use j4n_core::redact::Redactor;
use j4n_shape::state;

#[test]
fn gitsafe_the_shaper_s_file_list_over_a_hostile_repository_runs_nothing_of_its_config() {
    let h = Hostile::new("shape");
    let log = Log::open(&h.home.join("log"), Scope::Project, Opts::default(), Redactor::new()).unwrap().0;
    let f = state::facts(&log, "main", "x", &h.root, &[]);
    assert!(f.repo.contains(&"c.txt".to_string()), "{:?}", f.repo);
    h.assert_clean("the file list");
}

#[test]
fn gitsafe_the_shaper_s_wall_holds_with_a_global_config_that_walks_submodules() {
    again_with_global("gitsafe_cases::gitsafe_the_shaper_s_file_list_over_a_hostile_repository_runs_nothing_of_its_config");
}
