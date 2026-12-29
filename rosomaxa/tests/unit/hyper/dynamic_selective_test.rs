use super::*;
use crate::example::{VectorContext, VectorObjective, VectorSolution};
use crate::helpers::example::{
    create_default_heuristic_context, create_example_objective, create_heuristic_context_with_solutions,
};
use crate::population::Greedy;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

struct Noop;

impl HeuristicSearchOperator for Noop {
    type Context = VectorContext;
    type Objective = VectorObjective;
    type Solution = VectorSolution;

    fn search(&self, _: &Self::Context, solution: &Self::Solution) -> Self::Solution {
        solution.deep_copy()
    }
}

#[test]
fn can_run_intensify_operator_without_replacing_search() {
    struct CountingIntensify {
        count: Arc<AtomicUsize>,
    }

    impl HeuristicIntensifyOperator for CountingIntensify {
        type Context = VectorContext;
        type Objective = VectorObjective;
        type Solution = VectorSolution;

        fn intensify(&self, _: &Self::Context, solution: &Self::Solution) -> Vec<Self::Solution> {
            self.count.fetch_add(1, Ordering::Relaxed);
            vec![solution.deep_copy()]
        }
    }

    let environment = Arc::new(Environment::default());
    let objective = create_example_objective();
    let solution = VectorSolution::new(vec![0., 0.], 0., vec![0., 0.]);
    let population = Box::new(Greedy::new(objective.clone(), 1, Some(solution.deep_copy())));
    let heuristic_ctx = VectorContext::new(objective, population, TelemetryMode::None, environment.clone());
    let count = Arc::new(AtomicUsize::new(0));
    let mut heuristic = DynamicSelective::<VectorContext, VectorObjective, VectorSolution>::new(
        vec![HeuristicSearchOperatorConfig::new(Arc::new(Noop), "noop", 1.)],
        environment.as_ref(),
    )
    .with_intensify_operators(vec![Arc::new(CountingIntensify { count: count.clone() })]);

    let search_offspring = heuristic.search_many(&heuristic_ctx, vec![&solution]);
    let intensify_offspring = heuristic.intensify_many(&heuristic_ctx, vec![&solution]);

    assert_eq!(search_offspring.len(), 1);
    assert_eq!(intensify_offspring.len(), 1);
    assert_eq!(count.load(Ordering::Relaxed), 1);
}

#[test]
fn can_apply_prior_policy() {
    assert_eq!(get_prior_alpha(1., 1.), 1.);
    assert_eq!(get_prior_alpha(10., 1.), PRIOR_ALPHA_MAX);
}

#[test]
fn can_group_related_operator_components() {
    let create = |name: &str, families: &[&str]| {
        HeuristicSearchOperatorConfig::new(Arc::new(Noop), name, 1.).with_families(families.iter().copied())
    };
    let configs = vec![
        create("a+x", &["ruin:a", "ruin:a", "recreate:x"]),
        create("a+y", &["ruin:a", "recreate:y"]),
        create("b+x", &["ruin:b", "recreate:x"]),
        create("independent", &[]),
    ];

    assert_eq!(configs[0].families, vec!["ruin:a", "recreate:x"]);
    assert_eq!(create_peer_groups(&configs), vec![vec![vec![1], vec![2]], vec![vec![0]], vec![vec![0]], vec![]]);
}

#[test]
fn can_weakly_blend_peer_progress() {
    let progress = BernoulliParams { alpha: 1., beta: 1., mean: 0.5, variance: 0.1, observations: 0 };

    assert_eq!(blend_progress(progress, None), progress);

    let blended = blend_progress(progress, Some(0.1));
    assert!((blended.mean - 0.46).abs() < Float::EPSILON);
    assert!((blended.variance - 0.081).abs() < Float::EPSILON);
    assert_eq!((blended.alpha, blended.beta, blended.observations), (1., 1., 0));
}

#[test]
fn can_share_progress_only_for_best_known_parents() {
    let environment = Environment::default();
    let mut agent = SearchAgent::new(
        vec![
            HeuristicSearchOperatorConfig::new(Arc::new(Noop), "first", 1.).with_families(["family"]),
            HeuristicSearchOperatorConfig::new(Arc::new(Noop), "second", 1.).with_families(["family"]),
        ],
        &environment,
    );
    for parent in [SearchState::BestKnown, SearchState::Diverse] {
        let sample = SearchSample { duration: 1, parent, is_parent_improvement: true, is_new_best: true };
        agent.update(1, &SearchFeedback { sample, slot_idx: 1, solution: None });
    }

    let samples = agent.get_params();
    let find = |state| {
        samples
            .iter()
            .find(|sample| sample.state == state && sample.name == "first")
            .expect("missing first operator telemetry")
    };
    let best = find(SearchState::BestKnown);
    let diverse = find(SearchState::Diverse);

    assert_eq!(best.progress_mean, 0.5);
    assert!((best.effective_mean - (0.5 * 0.9 + (2. / 3.) * 0.1)).abs() < Float::EPSILON);
    assert_eq!(get_peer_progress(&agent.slot_machines[&SearchState::Diverse], 0), None);
    assert_eq!((diverse.progress_mean, diverse.promotion_mean), (0.5, 0.5));
    assert_eq!(diverse.effective_mean, 0.5 * 0.5);
}

#[test]
fn can_credit_a_mixed_batch_to_the_original_parents() {
    struct Improve;

    impl HeuristicSearchOperator for Improve {
        type Context = VectorContext;
        type Objective = VectorObjective;
        type Solution = VectorSolution;

        fn search(&self, _: &VectorContext, solution: &VectorSolution) -> VectorSolution {
            VectorSolution::new(vec![], solution.fitness().next().unwrap() - 1., vec![])
        }
    }

    let objective = create_example_objective();
    let environment = Arc::new(Environment { is_experimental: true, ..Environment::default() });
    let best = VectorSolution::new(vec![], 1., vec![]);
    let near = VectorSolution::new(vec![], 1.5, vec![]);
    let far = VectorSolution::new(vec![], 3., vec![]);
    let population = Box::new(Greedy::new(objective.clone(), 1, Some(best.deep_copy())));
    let ctx = VectorContext::new(objective, population, TelemetryMode::None, environment.clone());
    let mut heuristic =
        DynamicSelective::new(vec![HeuristicSearchOperatorConfig::new(Arc::new(Improve), "improve", 1.)], &environment);

    // Both diverse children improve their parents; only the nearer one beats the pre-batch incumbent.
    heuristic.search_many(&ctx, vec![&best, &near, &far]);

    let samples = heuristic.agent.get_params();
    let best = samples.iter().find(|sample| sample.state == SearchState::BestKnown).unwrap();
    let diverse = samples.iter().find(|sample| sample.state == SearchState::Diverse).unwrap();
    assert_eq!((best.calls, best.incumbent_improvements), (1, 1));
    assert_eq!((diverse.calls, diverse.parent_improvements, diverse.incumbent_improvements), (2, 2, 1));
    assert_eq!((best.effective_mean, diverse.effective_mean), (2. / 3., 0.75 * 0.5));
}

#[test]
fn can_improve_a_diverse_parent_without_scoring_below_a_miss() {
    let operator = Arc::new(Noop);
    let score_after = |is_parent_improvement, is_new_best| {
        let mut agent = SearchAgent::<VectorContext, VectorObjective, VectorSolution>::new(
            vec![
                HeuristicSearchOperatorConfig::new(operator.clone(), "boosted", 6.).with_families(["family"]),
                HeuristicSearchOperatorConfig::new(operator.clone(), "related", 1.).with_families(["family"]),
                HeuristicSearchOperatorConfig::new(operator.clone(), "independent", 1.),
            ],
            &Environment::default(),
        );
        agent.update(
            1,
            &SearchFeedback {
                sample: SearchSample { duration: 1, parent: SearchState::Diverse, is_parent_improvement, is_new_best },
                slot_idx: 0,
                solution: None,
            },
        );
        agent
            .get_params()
            .into_iter()
            .find(|sample| sample.state == SearchState::Diverse && sample.name == "boosted")
            .unwrap()
            .effective_mean
    };

    // At the maximum prior, the two outcomes give equal joint probability: 3/4 × 1/3 and 2/4 × 1/2.
    assert_eq!(score_after(false, false), 0.25);
    assert_eq!(score_after(true, false), 0.25);
    assert_eq!(score_after(true, true), 0.5);
}

#[test]
fn can_rearm_resets_after_population_progress() {
    let mut agent = SearchAgent::<VectorContext, VectorObjective, VectorSolution>::new(vec![], &Environment::default());
    let mut observe = |generation, improvement_1000_ratio| {
        agent.reset_if_stagnant(&HeuristicStatistics { generation, improvement_1000_ratio, ..Default::default() });
        agent.next_stagnation_reset
    };

    assert_eq!(observe(999, 0.), 1000);
    assert_eq!(observe(1000, 0.), 3000);
    assert_eq!(observe(2000, 0.), 3000);
    assert_eq!(observe(3000, 0.), 6000);
    assert_eq!(observe(6000, 0.), 10000);

    // A secondary search improved the population without sending feedback to the agent.
    observe(6100, 0.001);
    observe(7099, 0.001);
    assert_eq!(observe(7100, 0.), 9100);
    assert_eq!(observe(9100, 0.), 12100);
}

parameterized_test! {can_advance_stagnation_reset, (generation, interval, expected), {
    assert_eq!(advance_stagnation_reset(generation, interval), expected);
}}

can_advance_stagnation_reset! {
    case_01: (1000, 1000, (2000, 3000)),
    case_02: (3000, 2000, (3000, 6000)),
    case_03: (usize::MAX, usize::MAX, (usize::MAX, usize::MAX)),
}

#[test]
fn can_reset_both_search_states_during_stagnation() {
    let environment = Environment::default();
    let mut heuristic = DynamicSelective::<VectorContext, VectorObjective, VectorSolution>::new(
        vec![HeuristicSearchOperatorConfig::new(Arc::new(Noop), "noop", 1.)],
        &environment,
    );
    // A strict primary win can be too small to count as population progress. Credit it without delaying the reset.
    let feedback = |parent, is_new_best| SearchFeedback {
        sample: SearchSample { duration: 1, parent, is_parent_improvement: true, is_new_best },
        slot_idx: 0,
        solution: None,
    };
    heuristic.agent.update(999, &feedback(SearchState::BestKnown, true));
    heuristic.agent.update(999, &feedback(SearchState::Diverse, false));
    assert_eq!(heuristic.agent.slot_machines[&SearchState::BestKnown][0].progress.get_params().alpha, 2.);

    heuristic.agent.reset_if_stagnant(&HeuristicStatistics {
        generation: IMPROVEMENT_WINDOW,
        improvement_1000_ratio: 0.,
        ..Default::default()
    });

    heuristic.agent.slot_machines.values().for_each(|slots| {
        let params = slots[0].progress.get_params();
        assert_eq!((params.alpha, params.beta, params.observations), (1., 1., 1));
    });
    let promotion = heuristic.agent.slot_machines[&SearchState::Diverse][0]
        .promotion
        .as_ref()
        .expect("missing promotion posterior")
        .params();
    assert_eq!((promotion.alpha, promotion.beta), (1., 1.));
}

#[test]
fn can_avoid_zero_duration_in_telemetry() {
    assert_eq!(get_duration_micros(Duration::ZERO), 1);
}

#[test]
fn can_treat_noop_as_unsuccessful_through_search_action() {
    let heuristic_ctx = create_heuristic_context_with_solutions(vec![vec![0.0, 0.0]]);
    let solution = VectorSolution::new(vec![0.0, 0.0], 1.0, vec![0.0, 0.0]);
    let action = SearchAction { operator: Arc::new(Noop) };
    let best_known = heuristic_ctx.ranked().next();
    let feedback = action.take(SearchContext {
        heuristic_ctx: &heuristic_ctx,
        best_known,
        parent: SearchState::BestKnown,
        slot_idx: 0,
        solution: &solution,
    });

    assert!(!feedback.sample.is_new_best);
    assert!(!feedback.is_success());
    assert!(feedback.sample.duration > 0);
}

#[test]
fn can_learn_diverse_progress_and_promotion_separately() {
    let environment = Environment::default();
    let mut agent =
        SearchAgent::new(vec![HeuristicSearchOperatorConfig::new(Arc::new(Noop), "noop", 1.)], &environment);
    let create_feedback = |is_parent_improvement, is_new_best| SearchFeedback {
        sample: SearchSample { duration: 1, parent: SearchState::Diverse, is_parent_improvement, is_new_best },
        slot_idx: 0,
        solution: None,
    };

    agent.update(1, &create_feedback(true, false));
    let slot = &agent.slot_machines[&SearchState::Diverse][0];
    let params = slot.progress.get_params();
    assert_eq!((params.alpha, params.beta), (2., 1.));
    let promotion = slot.promotion.as_ref().expect("missing promotion posterior").params();
    assert_eq!((promotion.alpha, promotion.beta), (1., 2.));

    agent.update(2, &create_feedback(false, false));
    let slot = &agent.slot_machines[&SearchState::Diverse][0];
    let params = slot.progress.get_params();
    assert_eq!((params.alpha, params.beta), (2., 2.));
    let promotion = slot.promotion.as_ref().expect("missing promotion posterior").params();
    assert_eq!((promotion.alpha, promotion.beta), (1., 2.));

    agent.update(3, &create_feedback(true, true));

    let slot = &agent.slot_machines[&SearchState::Diverse][0];
    let params = slot.progress.get_params();
    let promotion = slot.promotion.as_ref().expect("missing promotion posterior").params();
    assert_eq!((params.alpha, params.beta, params.observations), (3., 2., 3));
    assert_eq!((promotion.alpha, promotion.beta), (2., 2.));
}

#[test]
fn can_compute_product_variance() {
    let left = BernoulliParams { alpha: 1., beta: 1., mean: 0.5, variance: 0.1, observations: 0 };
    let right = BernoulliParams { alpha: 1., beta: 1., mean: 0.2, variance: 0.02, observations: 0 };

    assert!((product_variance(&left, &right) - 0.011).abs() < Float::EPSILON);
}

#[test]
fn can_display_heuristic_info() {
    let is_experimental = true;
    let environment = Environment { is_experimental, ..Environment::default() };
    let mut heuristic = DynamicSelective::<VectorContext, VectorObjective, VectorSolution>::new(
        vec![HeuristicSearchOperatorConfig::new(Arc::new(Noop), "noop", 1.)],
        &environment,
    );
    let solution = VectorSolution::new(vec![0., 0.], 0., vec![0., 0.]);
    heuristic.search(&create_default_heuristic_context(), &solution);
    heuristic.agent.save_params(0);

    // Test that diagnostic system is properly initialized
    assert_eq!(heuristic.agent.tracker.telemetry_enabled(), is_experimental);

    let formatted = format!("{heuristic}");

    // Should contain TELEMETRY section when experimental mode is enabled
    if is_experimental {
        assert!(formatted.contains("TELEMETRY"));
        assert!(formatted.contains("duration_us"));
        assert!(formatted.contains("0,best,noop,"));
        assert!(formatted.contains("calls,incumbent_improvements,duration_us"));
        assert!(!formatted.contains("reward"));
    } else {
        // When not experimental, should be empty or minimal
        assert!(formatted.is_empty() || !formatted.contains("thompson_diagnostics:"));
    }
}

#[test]
fn duplicate_operator_names_do_not_pool_slot_observations() {
    let ops = (0..2).map(|_| HeuristicSearchOperatorConfig::new(Arc::new(Noop), "same", 1.)).collect();
    let mut agent = SearchAgent::new(ops, &Environment { is_experimental: true, ..Environment::default() });
    agent.update(
        1,
        &SearchFeedback {
            sample: SearchSample {
                duration: 7,
                parent: SearchState::Diverse,
                is_parent_improvement: true,
                is_new_best: true,
            },
            slot_idx: 0,
            solution: None,
        },
    );
    let rows = agent
        .get_params()
        .into_iter()
        .filter(|s| s.state == SearchState::Diverse)
        .map(|s| (s.calls, s.parent_improvements, s.incumbent_improvements, s.duration))
        .collect::<Vec<_>>();
    assert_eq!(rows, vec![(1, 1, 1, 7), (0, 0, 0, 0)]);
}

#[test]
fn can_track_exact_state_specific_summary() {
    let mut tracker = HeuristicTracker::new(true);
    tracker.observe_sample(
        1,
        "operator",
        &SearchSample { duration: 10, parent: SearchState::BestKnown, is_parent_improvement: true, is_new_best: true },
    );
    tracker.observe_sample(
        2,
        "operator",
        &SearchSample {
            duration: 20,
            parent: SearchState::BestKnown,
            is_parent_improvement: false,
            is_new_best: false,
        },
    );
    tracker.observe_sample(
        2,
        "operator",
        &SearchSample { duration: 30, parent: SearchState::Diverse, is_parent_improvement: true, is_new_best: true },
    );

    let best = tracker.get_summary(&SearchState::BestKnown, "operator");
    let diverse = tracker.get_summary(&SearchState::Diverse, "operator");

    assert_eq!((best.incumbent_improvements, best.duration), (1, 30));
    assert_eq!((diverse.incumbent_improvements, diverse.duration), (1, 30));
    assert_eq!((best.parent_improvements, diverse.parent_improvements), (1, 1));
}

#[test]
fn can_compact_complete_parameter_snapshots() {
    let mut telemetry = (0..5).map(|generation| (generation, Vec::new())).collect();
    let mut recording_interval = 1;

    compact_params(&mut telemetry, &mut recording_interval, 4);

    assert_eq!(recording_interval, 2);
    assert_eq!(telemetry.into_iter().map(|(generation, _)| generation).collect::<Vec<_>>(), vec![0, 2, 4]);
}
