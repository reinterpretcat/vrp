use super::*;
use crate::helpers::models::domain::get_customer_ids_from_routes;
use crate::helpers::solver::*;
use crate::helpers::utils::create_test_environment_with_random;
use crate::helpers::utils::random::FakeRandom;
use std::sync::Arc;

parameterized_test! {can_use_exchange_inter_route_best_operator, (seed_route, seed_job, locked_ids, expected_ids), {
    can_use_exchange_inter_route_best_operator_impl(seed_route, seed_job, locked_ids, expected_ids);
}}

can_use_exchange_inter_route_best_operator! {
    case_01: (0, 2, &[], &[vec!["c0", "c2", "c3"], vec!["c1", "c4", "c5"], vec!["c6", "c7", "c8"]]),
    case_02: (2, 3, &[], &[vec!["c0", "c1", "c2"], vec!["cX", "cX", "c8"], vec!["cX", "c6", "c7"]]),
    case_03: (1, 2, &[], &[vec!["c0", "c1", "c2"], vec!["c3", "c5", "c6"], vec!["c4", "c7", "c8"]]),
    case_04: (1, 3, &[], &[vec!["c0", "c1", "c2"], vec!["c3", "c4", "c6"], vec!["c5", "c7", "c8"]]),

    case_05: (2, 3, &["c3", "c4"], &[vec!["c0", "c1", "c2"], vec!["c3", "c4", "c8"], vec!["c5", "c6", "c7"]]),
    case_06: (2, 1, &["c4", "c5"], &[vec!["c0", "c1", "c2"], vec!["c4", "c5", "c6"], vec!["c3", "c7", "c8"]]),
    case_07: (1, 1, &["c0", "c1", "c2"], &[vec!["c0", "c1", "c2"], vec!["c4", "c5", "c6"], vec!["c3", "c7", "c8"]]),
}

fn can_use_exchange_inter_route_best_operator_impl(
    seed_route: i32,
    seed_job: i32,
    locked_ids: &[&str],
    expected_ids: &[Vec<&str>],
) {
    let matrix = (3, 3);
    let ints = [seed_route, seed_job].into_iter().chain([16; 1024]).collect();
    let reals = vec![1.; 1024];

    let (problem, solution) = generate_matrix_routes_with_defaults(matrix.0, matrix.1, true);
    let insertion_ctx = promote_to_locked(
        InsertionContext::new_from_solution(
            Arc::new(problem),
            (solution, None),
            create_test_environment_with_random(Arc::new(FakeRandom::new(ints, reals))),
        ),
        locked_ids,
    );

    let new_insertion_ctx = ExchangeInterRouteBest::default()
        .explore(&create_default_refinement_ctx(insertion_ctx.problem.clone()), &insertion_ctx)
        .expect("cannot find new solution");

    compare_with_ignore(get_customer_ids_from_routes(&new_insertion_ctx).as_slice(), expected_ids, "cX");
}

#[test]
fn ranks_exchange_by_change_in_cost_in_both_reduction_paths() {
    use crate::construction::features::TransportFeatureBuilder;
    use crate::helpers::models::domain::TestGoalContextBuilder;
    use crate::helpers::models::problem::TestSingleBuilder;

    for route_count in [3, ROUTE_REMOVAL_REUSE_THRESHOLD + 1] {
        // Line distances from depot 0. Only the second job on each of the first three routes can move.
        let mut points = vec![0_i32, 10, 5, -10, 1, -10, 12];
        points.resize(2 * route_count + 1, 0);
        let (mut problem, mut solution) = generate_matrix_routes(
            2,
            route_count,
            false,
            |_, _, _| TestGoalContextBuilder::default().build(),
            |id, idx| TestSingleBuilder::default().id(id).location(idx.map(|i| i + 1)).build_shared(),
            |vehicle| vehicle,
            |_| {
                let data =
                    points.iter().flat_map(|x| points.iter().map(move |y| x.abs_diff(*y) as Float)).collect::<Vec<_>>();
                (data.clone(), data)
            },
        );
        let distance = TransportFeatureBuilder::new("distance")
            .set_transport_cost(problem.transport.clone())
            .build_minimize_distance()
            .unwrap();
        problem.goal = Arc::new(TestGoalContextBuilder::empty().add_feature(distance).build());
        for route in &mut solution.routes {
            for index in 1..=2 {
                route.tour.get_mut(index).unwrap().place.location += 1;
            }
        }
        let random = FakeRandom::new([0, 2].into_iter().chain([16; 64]).collect(), vec![1.; 1024]);
        let mut ctx = InsertionContext::new_from_solution(
            Arc::new(problem),
            (solution, None),
            create_test_environment_with_random(Arc::new(random)),
        );
        for (idx, route) in ctx.solution.routes.iter().enumerate() {
            ctx.solution.locked.extend(
                route
                    .route()
                    .tour
                    .all_activities()
                    .skip(1)
                    .take(if idx < 3 { 1 } else { 2 })
                    .filter_map(Activity::retrieve_job),
            );
        }
        let cost = |ctx: &InsertionContext| ctx.problem.goal.fitness(ctx).next().unwrap();
        assert_eq!(cost(&ctx), 86.);
        let candidate = ExchangeInterRouteBest::new(0., 0., 0.)
            .explore(&create_default_refinement_ctx(ctx.problem.clone()), &ctx)
            .unwrap();
        assert_eq!(cost(&candidate), 76., "route count {route_count}");
    }
}

#[test]
fn can_skip_locked_seed_job() {
    let ints = [0, 1].into_iter().chain([16; 1024]).collect();
    let reals = vec![1.; 1024];
    let (problem, solution) = generate_matrix_routes_with_defaults(3, 3, true);
    let insertion_ctx = promote_to_locked(
        InsertionContext::new_from_solution(
            Arc::new(problem),
            (solution, None),
            create_test_environment_with_random(Arc::new(FakeRandom::new(ints, reals))),
        ),
        &["c0"],
    );

    let new_insertion_ctx = ExchangeInterRouteBest::default()
        .explore(&create_default_refinement_ctx(insertion_ctx.problem.clone()), &insertion_ctx)
        .expect("cannot find new solution");

    assert!(get_customer_ids_from_routes(&new_insertion_ctx)[0].iter().any(|job_id| job_id == "c0"));
}

#[test]
fn can_search_many_routes_in_one_reduction() {
    let ints = [0, 1].into_iter().chain([16; 4096]).collect();
    let reals = vec![1.; 4096];
    let (problem, solution) = generate_matrix_routes_with_defaults(2, 17, true);
    let insertion_ctx = InsertionContext::new_from_solution(
        Arc::new(problem),
        (solution, None),
        create_test_environment_with_random(Arc::new(FakeRandom::new(ints, reals))),
    );

    let new_insertion_ctx = ExchangeInterRouteBest::default()
        .explore(&create_default_refinement_ctx(insertion_ctx.problem.clone()), &insertion_ctx)
        .expect("cannot find new solution");

    assert_eq!(new_insertion_ctx.solution.routes.len(), 17);
    assert_eq!(new_insertion_ctx.solution.get_jobs_amount(), insertion_ctx.solution.get_jobs_amount());
}

#[test]
fn can_reuse_route_context_for_removals() {
    let (problem, solution) = generate_matrix_routes_with_defaults(6, 1, true);
    let insertion_ctx = InsertionContext::new_from_solution(
        Arc::new(problem),
        (solution, None),
        create_test_environment_with_random(Arc::new(FakeRandom::new(vec![1; 1024], vec![1.; 1024]))),
    );
    let original = insertion_ctx.solution.routes.first().unwrap();
    let jobs = original.route().tour.jobs().cloned().collect::<Vec<_>>();
    let mut removal = RouteRemovalCursor::new(original);
    let result_selector = BestResultSelector::default();

    for job in jobs {
        let reused = removal.remove(&insertion_ctx.problem.goal, &job).unwrap();
        let mut fresh = original.deep_copy();
        assert!(fresh.route_mut().tour.remove(&job));
        insertion_ctx.problem.goal.accept_route_state(&mut fresh);

        let route_key = |route_ctx: &RouteContext| {
            route_ctx
                .route()
                .tour
                .all_activities()
                .map(|activity| {
                    (
                        activity.place.location,
                        activity.schedule.arrival.to_bits(),
                        activity.schedule.departure.to_bits(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(route_key(reused), route_key(&fresh));

        let reused_success =
            test_job_insertion(&insertion_ctx, reused, &job, &LegSelection::Exhaustive, &result_selector).unwrap();
        let fresh_success =
            test_job_insertion(&insertion_ctx, &fresh, &job, &LegSelection::Exhaustive, &result_selector).unwrap();

        assert_eq!(reused_success.cost.cmp(&fresh_success.cost), std::cmp::Ordering::Equal);
        assert_eq!(
            reused_success.activities.iter().map(|(_, index)| *index).collect::<Vec<_>>(),
            fresh_success.activities.iter().map(|(_, index)| *index).collect::<Vec<_>>()
        );
    }
}
