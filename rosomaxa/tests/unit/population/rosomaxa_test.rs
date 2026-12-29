use super::*;
use crate::example::*;
use crate::helpers::example::create_example_objective;

type RosomaxaType = Rosomaxa<VectorRosomaxaContext, VectorObjective, VectorSolution>;

#[test]
fn can_reject_invalid_config() {
    let invalid_configs = [
        RosomaxaConfig { initial_size: 0, ..RosomaxaConfig::new_with_defaults(4) },
        RosomaxaConfig { max_network_size: 0, ..RosomaxaConfig::new_with_defaults(4) },
        RosomaxaConfig { spread_factor: 0., ..RosomaxaConfig::new_with_defaults(4) },
        RosomaxaConfig { spread_factor: 1., ..RosomaxaConfig::new_with_defaults(4) },
        RosomaxaConfig { spread_factor: Float::NAN, ..RosomaxaConfig::new_with_defaults(4) },
        RosomaxaConfig { distribution_factor: 0., ..RosomaxaConfig::new_with_defaults(4) },
        RosomaxaConfig { distribution_factor: 1., ..RosomaxaConfig::new_with_defaults(4) },
        RosomaxaConfig { distribution_factor: Float::NAN, ..RosomaxaConfig::new_with_defaults(4) },
        RosomaxaConfig { exploration_ratio: -0.1, ..RosomaxaConfig::new_with_defaults(4) },
        RosomaxaConfig { exploration_ratio: 1.1, ..RosomaxaConfig::new_with_defaults(4) },
        RosomaxaConfig { exploration_ratio: Float::NAN, ..RosomaxaConfig::new_with_defaults(4) },
    ];

    for config in invalid_configs {
        let result =
            Rosomaxa::new(VectorRosomaxaContext, create_example_objective(), Arc::new(Environment::default()), config);

        assert!(result.is_err());
    }
}

#[test]
fn can_accept_exploration_ratio_boundaries() {
    for exploration_ratio in [0., 1.] {
        let config = RosomaxaConfig { exploration_ratio, ..RosomaxaConfig::new_with_defaults(4) };
        let result =
            Rosomaxa::new(VectorRosomaxaContext, create_example_objective(), Arc::new(Environment::default()), config);

        assert!(result.is_ok());
    }
}

mod selection {
    use super::*;

    fn create_rosomaxa(initial_size: usize) -> RosomaxaType {
        create_rosomaxa_with_config(RosomaxaConfig { initial_size, ..RosomaxaConfig::new_with_defaults(4) })
    }

    fn create_rosomaxa_with_config(config: RosomaxaConfig) -> RosomaxaType {
        let env = Arc::new(Environment::default());
        let objective = create_example_objective();

        Rosomaxa::new(VectorRosomaxaContext, objective, env, config).unwrap()
    }

    #[test]
    fn can_handle_initial_population() {
        let initial_size = 4;
        let selection_size = 4;
        let elite_size = 2;
        let mut rosomaxa = create_rosomaxa(initial_size);

        // Add initial solutions
        for i in 0..initial_size {
            let solution = VectorSolution { data: vec![i as Float], weights: vec![i as Float], fitness: -(i as Float) };
            rosomaxa.add(solution);
        }

        assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Initial);
        assert_eq!(rosomaxa.select().count(), selection_size);
        assert_eq!(rosomaxa.size(), elite_size);
    }

    #[test]
    fn can_limit_initial_selection_to_best_parents() {
        let selection_size = 4;
        let mut rosomaxa = create_rosomaxa_with_config(RosomaxaConfig {
            initial_size: 16,
            selection_size,
            ..RosomaxaConfig::new_with_defaults(selection_size)
        });

        for fitness in (0..8).rev() {
            let fitness = fitness as Float;
            rosomaxa.add(VectorSolution { data: vec![fitness], weights: vec![fitness], fitness });
        }

        let selected = rosomaxa.select().map(|solution| solution.fitness).collect::<Vec<_>>();

        assert_eq!(selected, vec![0., 1., 2., 3.]);
    }

    #[test]
    fn can_select_quality_diverse_initial_data() {
        let objective = create_example_objective();
        let data = [
            (0., 1.),
            (1., 1.1),
            (2., 10.),
            // The structurally most distant solution is too weak to shape the initial map.
            (100., 1_000.),
        ]
        .into_iter()
        .map(|(fitness, weight)| VectorSolution { data: vec![weight], weights: vec![weight], fitness })
        .collect();

        let selected = RosomaxaType::select_initial_data(data, objective.as_ref(), 2)
            .into_iter()
            .map(|solution| solution.fitness)
            .collect::<Vec<_>>();

        assert_eq!(selected, vec![0., 2.]);
    }

    #[test]
    fn can_handle_less_than_four_initial_solutions() {
        for initial_size in 1..4 {
            let mut rosomaxa = create_rosomaxa(initial_size);

            for i in 1..=initial_size {
                let value = i as Float;
                rosomaxa.add(VectorSolution { data: vec![value], weights: vec![value], fitness: -value });
            }

            rosomaxa
                .on_generation(&HeuristicStatistics { termination_estimate: 0.5, ..HeuristicStatistics::default() });

            assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploration);
        }
    }

    #[test]
    fn can_handle_exploration_phase() {
        let initial_size = 4;
        let selection_size = 4;
        let mut rosomaxa = create_rosomaxa(initial_size);

        // Add solutions to trigger exploration phase
        for i in 0..=initial_size {
            let solution = VectorSolution { data: vec![i as Float], weights: vec![i as Float], fitness: -(i as Float) };
            rosomaxa.add(solution);
        }

        // Force exploration phase
        rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0.5, ..HeuristicStatistics::default() });
        assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploration);
        assert_eq!(rosomaxa.select().count(), selection_size);
    }

    #[test]
    fn can_track_exploration_inputs_and_refresh_young_network() {
        let initial_size = 4;
        let mut rosomaxa = create_rosomaxa(initial_size);

        for value in 0..initial_size {
            let value = value as Float;
            rosomaxa.add(VectorSolution { data: vec![value], weights: vec![value], fitness: -value });
        }
        rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0.5, ..Default::default() });

        let RosomaxaPhases::Exploration { maintenance, .. } = &rosomaxa.phase else { unreachable!() };
        assert_eq!(maintenance.new_input_count, 0);

        rosomaxa.add(VectorSolution { data: vec![5.], weights: vec![5.], fitness: -5. });
        rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0.5, ..Default::default() });
        let RosomaxaPhases::Exploration { maintenance, .. } = &rosomaxa.phase else { unreachable!() };
        assert_eq!(maintenance.new_input_count, 1);

        let max_network_size = rosomaxa.config.max_network_size;
        let RosomaxaPhases::Exploration { maintenance, .. } = &mut rosomaxa.phase else { unreachable!() };
        maintenance.add_observations(max_network_size);
        rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0.5, ..Default::default() });
        let RosomaxaPhases::Exploration { maintenance, .. } = &rosomaxa.phase else { unreachable!() };
        assert_eq!(maintenance.new_input_count, 0);
    }

    #[test]
    fn can_adapt_smoothing_observation_window() {
        let config = RosomaxaConfig { max_network_size: 600, node_size: 2, ..RosomaxaConfig::new_with_defaults(4) };
        let mut maintenance = NetworkMaintenance::new(&config);

        maintenance.add_observations(99);
        assert_eq!(maintenance.next_action(100), None);
        maintenance.add_observations(1);
        assert_eq!(maintenance.next_action(100), Some(NetworkMaintenanceAction::CheckDistortion));

        maintenance.on_smoothing();
        assert_eq!(maintenance.new_input_count, 0);
        maintenance.add_observations(100);
        assert_eq!(maintenance.next_action(100), Some(NetworkMaintenanceAction::RefreshNormalization));
        maintenance.add_observations(100);
        assert_eq!(maintenance.next_action(100), Some(NetworkMaintenanceAction::CheckDistortion));

        maintenance.on_smoothing();
        maintenance.on_smoothing();
        maintenance.on_smoothing();
        for _ in 0..7 {
            maintenance.add_observations(100);
            assert_eq!(maintenance.next_action(100), Some(NetworkMaintenanceAction::RefreshNormalization));
        }
        maintenance.add_observations(100);
        assert_eq!(maintenance.next_action(100), Some(NetworkMaintenanceAction::CheckDistortion));

        maintenance.on_stable_observation();
        for _ in 0..3 {
            maintenance.add_observations(100);
            assert_eq!(maintenance.next_action(100), Some(NetworkMaintenanceAction::RefreshNormalization));
        }
        maintenance.add_observations(100);
        assert_eq!(maintenance.next_action(100), Some(NetworkMaintenanceAction::CheckDistortion));
    }

    #[test]
    fn can_bound_smoothing_observation_window_for_different_node_sizes() {
        assert_eq!(get_max_smoothing_observation_multiplier(1), 4);
        assert_eq!(get_max_smoothing_observation_multiplier(2), 8);
        assert_eq!(get_max_smoothing_observation_multiplier(4), 16);
        assert_eq!(get_max_smoothing_observation_multiplier(10), 16);
    }

    #[test]
    fn can_fill_different_exploration_selection_budgets() {
        for (selection_size, node_size) in [(2, 1), (4, 2), (8, 2), (16, 4)] {
            let initial_size = 16;
            let config = RosomaxaConfig {
                initial_size,
                selection_size,
                node_size,
                ..RosomaxaConfig::new_with_defaults(selection_size)
            };
            let mut rosomaxa = create_rosomaxa_with_config(config);

            for value in 0..initial_size {
                let value = value as Float;
                rosomaxa.add(VectorSolution { data: vec![value], weights: vec![value], fitness: -value });
            }

            rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0.5, ..Default::default() });

            assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploration);
            assert_eq!(rosomaxa.select().count(), selection_size);
        }
    }

    #[test]
    fn can_identify_basin_sink() {
        let coordinate = Coordinate(0, 0);

        assert!(is_basin_sink(
            &coordinate,
            [(Coordinate(1, 0), Ordering::Less), (Coordinate(0, 1), Ordering::Equal)].into_iter()
        ));
        assert!(!is_basin_sink(&coordinate, [(Coordinate(1, 0), Ordering::Greater)].into_iter()));
        assert!(!is_basin_sink(&coordinate, [(Coordinate(-1, 0), Ordering::Equal)].into_iter()));
        assert!(is_basin_sink(&coordinate, std::iter::empty()));
    }

    #[test]
    fn can_prioritize_basins_and_keep_coverage_slot() {
        let mut coordinates = (0..8).map(|idx| Coordinate(idx, 0)).collect::<Vec<_>>();
        let basins = [5, 6, 7, 4, 3].map(|idx| BasinCandidate::new(Coordinate(idx, 0)));

        promote_basin_coordinates(&mut coordinates, &basins, 6, 1);

        assert_eq!(coordinates[..6], [5, 6, 7, 0, 4, 3].map(|idx| Coordinate(idx, 0)));
    }

    #[test]
    fn can_distribute_multiple_coverage_slots() {
        let mut coordinates = (0..12).map(|idx| Coordinate(idx, 0)).collect::<Vec<_>>();
        let basins = (3..12).rev().map(|idx| BasinCandidate::new(Coordinate(idx, 0))).collect::<Vec<_>>();

        promote_basin_coordinates(&mut coordinates, &basins, 12, 3);

        let coverage = [coordinates[2], coordinates[6], coordinates[10]];
        let prioritized = coordinates[..12]
            .iter()
            .enumerate()
            .filter(|(idx, _)| ![2, 6, 10].contains(idx))
            .map(|(_, coordinate)| *coordinate)
            .collect::<Vec<_>>();
        assert!(coverage.iter().all(|coordinate| basins.iter().all(|candidate| candidate.coordinate != *coordinate)));
        assert_eq!(prioritized, basins.iter().map(|candidate| candidate.coordinate).collect::<Vec<_>>());
    }

    #[test]
    fn can_select_structurally_different_basins() {
        let mut candidates = [0, 1, 3, 10].map(|idx| BasinCandidate::new(Coordinate(idx, 0)));
        let evaluations = std::cell::Cell::new(0);

        select_diverse_basin_candidates(&mut candidates, 3, 0, |left, right| {
            evaluations.set(evaluations.get() + 1);
            (left.0 - right.0).abs() as Float
        });

        assert_eq!(
            candidates[..3].iter().map(|candidate| candidate.coordinate).collect::<Vec<_>>(),
            [0, 10, 3].map(|idx| Coordinate(idx, 0))
        );
        assert_eq!(evaluations.get(), 5);
    }

    #[test]
    fn can_keep_incremental_basin_selection_equivalent() {
        let coordinates = [
            Coordinate(0, 0),
            Coordinate(1, 3),
            Coordinate(2, 1),
            Coordinate(4, 5),
            Coordinate(7, 2),
            Coordinate(9, 8),
        ];
        let distance = |left: &Coordinate, right: &Coordinate| {
            let dx = (left.0 - right.0) as Float;
            let dy = (left.1 - right.1) as Float;
            dx.hypot(dy)
        };

        for selected_size in 1..=coordinates.len() {
            for reference_idx in 0..coordinates.len() {
                let mut expected = coordinates;
                expected.swap(0, reference_idx);
                for selected_idx in 1..selected_size {
                    let candidate_idx = (selected_idx..expected.len())
                        .map(|candidate_idx| {
                            let min_distance = expected[..selected_idx]
                                .iter()
                                .map(|selected| distance(&expected[candidate_idx], selected))
                                .min_by(Float::total_cmp)
                                .unwrap_or_default();
                            (candidate_idx, min_distance)
                        })
                        .max_by(|(_, left), (_, right)| left.total_cmp(right))
                        .map(|(idx, _)| idx)
                        .unwrap();
                    expected.swap(selected_idx, candidate_idx);
                }

                let mut actual = coordinates.map(BasinCandidate::new);
                select_diverse_basin_candidates(&mut actual, selected_size, reference_idx, distance);

                assert_eq!(
                    actual[..selected_size].iter().map(|candidate| candidate.coordinate).collect::<Vec<_>>(),
                    expected[..selected_size]
                );
            }
        }
    }

    #[test]
    fn can_handle_exploitation_phase() {
        let initial_size = 4;
        let selection_size = 4;
        let mut rosomaxa = create_rosomaxa(initial_size);

        // Add initial solutions
        for i in 0..initial_size {
            let solution = VectorSolution { data: vec![i as Float], weights: vec![i as Float], fitness: -(i as Float) };
            rosomaxa.add(solution);
        }

        // Force exploitation phase
        rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0.95, ..HeuristicStatistics::default() });

        assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploitation);
        assert_eq!(rosomaxa.select().count(), selection_size);
    }

    #[test]
    fn exploitation_batch_uses_fixed_pre_batch_best() {
        let mut rosomaxa = create_rosomaxa(4);
        rosomaxa.add(VectorSolution { data: vec![10.], weights: vec![10.], fitness: 10. });
        rosomaxa.phase = RosomaxaPhases::Exploitation { selection_size: 4 };

        let is_improved = rosomaxa.add_all(vec![
            VectorSolution { data: vec![5.], weights: vec![5.], fitness: 5. },
            VectorSolution { data: vec![9.], weights: vec![9.], fitness: 9. },
        ]);
        let fitness = rosomaxa.ranked().map(|solution| solution.fitness).collect::<Vec<_>>();

        assert!(is_improved);
        assert_eq!(fitness, vec![5., 9.]);
    }

    #[test]
    fn can_skip_exploration_at_exact_phase_boundary() {
        let initial_size = 4;
        let mut rosomaxa = create_rosomaxa(initial_size);

        for i in 0..initial_size {
            let solution = VectorSolution { data: vec![i as Float], weights: vec![i as Float], fitness: -(i as Float) };
            rosomaxa.add(solution);
        }

        rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0.9, ..HeuristicStatistics::default() });

        assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploitation);
    }

    #[test]
    fn can_extend_exploration_while_improving() {
        let initial_size = 4;
        let mut rosomaxa = create_rosomaxa(initial_size);

        for i in 0..initial_size {
            let solution = VectorSolution { data: vec![i as Float], weights: vec![i as Float], fitness: -(i as Float) };
            rosomaxa.add(solution);
        }

        rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0.5, ..HeuristicStatistics::default() });
        rosomaxa.on_generation(&HeuristicStatistics {
            termination_estimate: 0.9,
            improvement_1000_ratio: 0.001,
            ..HeuristicStatistics::default()
        });

        assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploration);

        rosomaxa.on_generation(&HeuristicStatistics {
            termination_estimate: 0.95,
            improvement_1000_ratio: 0.001,
            ..HeuristicStatistics::default()
        });

        assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploitation);
    }

    #[test]
    fn can_fallback_to_exploitation_when_network_creation_fails() {
        let initial_size = 4;
        let mut rosomaxa = create_rosomaxa(initial_size);

        for i in 0..initial_size {
            let weights = if i == 0 { vec![i as Float] } else { vec![i as Float, i as Float] };
            rosomaxa.add(VectorSolution { data: weights.clone(), weights, fitness: -(i as Float) });
        }

        rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0.5, ..HeuristicStatistics::default() });

        assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploitation);
        assert!(rosomaxa.select().next().is_some());
    }

    #[test]
    fn can_keep_phase_boundary_when_speed_is_slow() {
        let initial_size = 4;
        let mut rosomaxa = create_rosomaxa(initial_size);

        for i in 0..initial_size {
            let solution = VectorSolution { data: vec![i as Float], weights: vec![i as Float], fitness: -(i as Float) };
            rosomaxa.add(solution);
        }

        let slow_speed = HeuristicSpeed::Slow { ratio: 0.1, average: 1., median: Some(1000) };
        rosomaxa.on_generation(&HeuristicStatistics {
            termination_estimate: 0.5,
            speed: slow_speed.clone(),
            ..HeuristicStatistics::default()
        });

        assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploration);
        assert_eq!(rosomaxa.select().count(), 1);

        rosomaxa.on_generation(&HeuristicStatistics {
            termination_estimate: 0.9,
            speed: slow_speed,
            ..HeuristicStatistics::default()
        });

        assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploitation);
    }

    #[test]
    fn can_handle_all_phases() {
        let initial_size = 4;
        let selection_size = 4;
        let mut rosomaxa = create_rosomaxa(initial_size);

        // initial phase
        for i in 0..(initial_size - 1) {
            let solution = VectorSolution { data: vec![i as Float], weights: vec![i as Float], fitness: -(i as Float) };
            rosomaxa.add(solution);
            rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0., ..HeuristicStatistics::default() });
            assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Initial);
            assert_eq!(rosomaxa.select().count(), selection_size.min(i + 1));
        }

        // exploration phase
        rosomaxa.add(VectorSolution {
            data: vec![initial_size as Float],
            weights: vec![initial_size as Float],
            fitness: 0.,
        });
        rosomaxa.on_generation(&HeuristicStatistics { termination_estimate: 0.5, ..HeuristicStatistics::default() });
        assert_eq!(rosomaxa.selection_phase(), SelectionPhase::Exploration);
        assert_eq!(rosomaxa.select().count(), selection_size);

        // stays once in exploration and switches to exploitation
        for (termination_estimate, phase) in
            [(0.7, SelectionPhase::Exploration), (0.9, SelectionPhase::Exploitation)].into_iter()
        {
            rosomaxa.on_generation(&HeuristicStatistics { termination_estimate, ..HeuristicStatistics::default() });
            assert_eq!(rosomaxa.selection_phase(), phase);
            assert_eq!(rosomaxa.select().count(), selection_size);
        }
    }

    #[test]
    fn can_handle_empty_population() {
        let initial_size = 4;
        let mut rosomaxa = create_rosomaxa(initial_size);

        // here we're stays in initial phase for long time and go directly to exploitation
        // as we're lacking solutions for exploration
        for (phase, termination_estimate) in [
            (SelectionPhase::Initial, None),
            (SelectionPhase::Initial, Some(0.7)),
            (SelectionPhase::Exploitation, Some(0.95)),
        ] {
            if let Some(termination_estimate) = termination_estimate {
                rosomaxa.on_generation(&HeuristicStatistics { termination_estimate, ..HeuristicStatistics::default() });
            }

            assert!(rosomaxa.select().next().is_none());
            assert_eq!(rosomaxa.selection_phase(), phase)
        }
    }

    #[test]
    fn can_handle_solution_deduplication() {
        let initial_size = 4;
        let mut rosomaxa = create_rosomaxa(initial_size);

        // Add duplicate solutions
        let solution = VectorSolution { data: vec![1.0], weights: vec![], fitness: -1.0 };

        rosomaxa.add(solution.clone());
        rosomaxa.add(solution);

        assert_eq!(rosomaxa.size(), 1);
    }
}

mod auxiliary {
    use super::*;

    #[test]
    fn smoothing_keeps_the_best_and_a_distinct_alternative_in_any_replay_order() {
        let context = VectorRosomaxaContext;
        let environment = Arc::new(Environment::default());
        for node_size in [1, 2] {
            let config = RosomaxaConfig { node_size, ..RosomaxaConfig::new_with_defaults(4) };
            for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
                let initial = (1..=3).map(|i| VectorSolution::new(vec![], i as Float, vec![i as Float])).collect();
                let mut network = RosomaxaType::create_network(
                    &context,
                    create_example_objective(),
                    environment.clone(),
                    &config,
                    initial,
                )
                .unwrap();
                // Replay all inputs into one distant BMU. B resembles both A and C, but A and C
                // are different enough to keep together. Control the order after shuffling.
                let next = std::cell::Cell::new(0);
                network.smooth(&context, 1, |solution| {
                    let idx = order[next.get()];
                    next.set(next.get() + 1);
                    solution.fitness = idx as Float;
                    solution.weights = vec![100. + 7. * idx as Float];
                });
                assert_eq!(next.get(), 3);
                let actual =
                    network.iter_nodes().flat_map(|node| node.storage.iter().map(|s| s.fitness)).collect::<Vec<_>>();
                assert_eq!(actual, &[0., 2.][..node_size], "order {order:?}");
            }
        }
    }

    #[test]
    fn can_create_dedup_fn() {
        let objective = create_example_objective();
        let dedup_fn = create_dedup_fn::<VectorRosomaxaContext, _, _>(0.1);

        // test equal fitness
        let solution1 = VectorSolution { data: vec![1.0], weights: vec![1.0], fitness: -1.0 };
        let solution2 = VectorSolution { data: vec![1.0], weights: vec![1.0], fitness: -1.0 };
        assert!(dedup_fn(objective.as_ref(), &solution1, &solution2));

        // Test similar weights but different fitness
        let solution3 = VectorSolution { data: vec![1.05], weights: vec![1.05], fitness: -1.5 };
        assert!(dedup_fn(objective.as_ref(), &solution1, &solution3));

        // Test different weights
        let solution4 = VectorSolution { data: vec![2.0], weights: vec![2.0], fitness: -2.0 };
        assert!(!dedup_fn(objective.as_ref(), &solution1, &solution4));
    }

    #[test]
    fn can_get_keep_size() {
        let max_network_size = 300;

        // early phase
        let size_early = get_keep_size(max_network_size, 0.0);
        assert!(size_early > max_network_size * 2 / 3);

        // mid phase
        let size_mid = get_keep_size(max_network_size, 0.5);
        assert!(size_mid > max_network_size * 2 / 3);
        assert!(size_mid < size_early);

        // late phase
        let size_late = get_keep_size(max_network_size, 0.8);
        assert!(size_late >= max_network_size * 2 / 3);
        assert!(size_late < size_mid);

        assert_eq!(get_keep_size(4, 1.), 4);
        assert_eq!(get_min_network_size(600), 200);
        assert_eq!(get_min_network_size(4), 4);
    }

    #[test]
    fn can_get_exploration_ratio() {
        assert_eq!(get_exploration_ratio(0.9, 0.), 0.9);
        assert_eq!(get_exploration_ratio(0.9, 0.001), 0.95);
        assert_eq!(get_exploration_ratio(0., 0.001), 0.);
        assert_eq!(get_exploration_ratio(0.97, 0.001), 0.97);
    }

    #[test]
    fn can_scale_elite_selection_size() {
        for selection_size in 2..=6 {
            assert_eq!(get_elite_selection_size(selection_size, 0., |_| true), 1);
        }

        assert_eq!(get_elite_selection_size(8, 0., |_| false), 2);
        assert_eq!(get_elite_selection_size(8, 0., |_| true), 4);
        assert_eq!(get_elite_selection_size(16, 0., |_| false), 4);
        assert_eq!(get_elite_selection_size(16, 0., |_| true), 8);
    }

    #[test]
    fn can_keep_enough_quality_gated_basins_for_selection() {
        assert_eq!(get_basin_candidate_size(0, 4), 0);
        assert_eq!(get_basin_candidate_size(3, 4), 3);
        assert_eq!(get_basin_candidate_size(10, 4), 5);
        assert_eq!(get_basin_candidate_size(20, 4), 10);
    }

    #[test]
    fn can_reserve_coverage_for_different_selection_sizes() {
        assert_eq!((1..=8).map(get_coverage_selection_size).collect::<Vec<_>>(), [0, 1, 1, 1, 1, 1, 1, 2]);
        assert_eq!(get_coverage_selection_size(12), 3);
    }

    #[test]
    fn can_reserve_periodic_full_map_generation() {
        assert_eq!(
            (1..=8).map(is_basin_selection_generation).collect::<Vec<_>>(),
            [true, true, true, false, true, true, true, false]
        );
        assert_eq!(
            (1..=8).map(|generation| is_basin_shoulder_selection_generation(generation, 0.2)).collect::<Vec<_>>(),
            [true, false, false, false, false, false, false, false]
        );
        assert!(is_basin_shoulder_selection_generation(17, 0.2));
        assert_eq!(
            (1..=8).map(|generation| is_basin_shoulder_selection_generation(generation, 0.1)).collect::<Vec<_>>(),
            [true, false, false, false, true, false, false, false]
        );
    }

    #[test]
    fn can_cool_node_alternative_probability() {
        assert_eq!(get_node_alternative_probability(0.), 0.05);
        assert_eq!(get_node_alternative_probability(0.5), 0.025);
        assert_eq!(get_node_alternative_probability(1.), 0.);
    }

    #[test]
    fn can_scale_exploitation_selection_size() {
        assert_eq!((1..=8).map(get_exploitation_selection_size).collect::<Vec<_>>(), [2, 2, 2, 2, 3, 3, 4, 4]);
        assert_eq!(get_exploitation_selection_size(16), 8);
        assert_eq!(get_exploitation_selection_size(64), 32);
    }

    #[test]
    fn can_get_learning_rate() {
        // test learning rate boundaries
        assert!(get_learning_rate(0.0) >= 0.1);
        assert!(get_learning_rate(1.0) >= 0.1);

        // test cosine annealing pattern
        let rate1 = get_learning_rate(0.0);
        let rate2 = get_learning_rate(0.125);
        let rate3 = get_learning_rate(0.25);

        // rate should decrease initially
        assert!(rate1 > rate2);
        // rate should increase towards the end of period
        assert!(rate2 < rate3);

        // test period cycling
        let rate_period1 = get_learning_rate(0.1);
        let rate_period2 = get_learning_rate(0.35);
        assert!((rate_period1 - rate_period2).abs() < 0.01);
    }
}
