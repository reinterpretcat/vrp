use super::*;
use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
use crate::helpers::models::domain::TestGoalContextBuilder;
use crate::helpers::models::problem::*;
use crate::helpers::models::solution::{RouteBuilder, RouteContextBuilder, test_actor_with_profile};
use crate::models::problem::Actor;
use rosomaxa::prelude::Float;
use std::sync::Arc;

#[test]
fn can_choose_max_regret_even_when_the_job_is_not_cheapest_on_any_route() {
    let vehicle = |id, depot| {
        let mut detail = test_vehicle_detail();
        detail.start.as_mut().unwrap().location = depot;
        detail.end.as_mut().unwrap().location = depot;
        TestVehicleBuilder::default().id(id).details(vec![detail]).build()
    };
    let fleet = FleetBuilder::default()
        .add_driver(test_driver_with_costs(empty_costs()))
        .add_vehicle(vehicle("a", 10))
        .add_vehicle(vehicle("b", 20))
        .build();
    let routes = ["a", "b"]
        .iter()
        .map(|id| {
            let route = RouteBuilder::default().with_vehicle(&fleet, id).build();
            RouteContextBuilder::default().with_route(route).build()
        })
        .collect();
    let mut ctx = TestInsertionContextBuilder::default()
        .with_goal(TestGoalContextBuilder::with_transport_feature().build())
        .with_routes(routes)
        .build();

    // Round-trip distances for the three jobs are (6, 26), (2, 18), (4, 16).
    // The first has the largest regret with both two and three jobs in the pool.
    let jobs = [7, 11, 12].map(|location| {
        TestSingleBuilder::default().id(&location.to_string()).location(Some(location)).build_as_job_ref()
    });
    let routes = ctx.solution.routes.iter().collect::<Vec<_>>();
    for count in [2, 3] {
        ctx.solution.required = jobs[..count].to_vec();
        let result = RegretInsertionEvaluator::new(2, 2).evaluate_all(
            &ctx,
            &ctx.solution.required.iter().collect::<Vec<_>>(),
            &routes,
            &LegSelection::Exhaustive,
            &BestResultSelector::default(),
        );
        let success = result.as_success().unwrap();
        assert_eq!(success.job, ctx.solution.required[0]);
        assert_eq!(success.actor, ctx.solution.routes[0].route().actor);
    }

    // Only the first actor can reach these jobs in time. Fall back to the cheaper insertion.
    ctx.solution.required = [7, 11]
        .map(|location| {
            TestSingleBuilder::default()
                .location(Some(location))
                .times(vec![crate::models::common::TimeWindow::new(0., 5.)])
                .build_as_job_ref()
        })
        .to_vec();
    let result = RegretInsertionEvaluator::new(2, 2).evaluate_all(
        &ctx,
        &ctx.solution.required.iter().collect::<Vec<_>>(),
        &routes,
        &LegSelection::Exhaustive,
        &BestResultSelector::default(),
    );
    assert_eq!(result.as_success().unwrap().job, ctx.solution.required[1]);
}

#[test]
fn can_compute_regret_using_distinct_routes() {
    let actor_a = test_actor_with_profile(0);
    let actor_b = test_actor_with_profile(1);
    let successes =
        vec![create_success(1., actor_a.clone()), create_success(100., actor_a.clone()), create_success(5., actor_b)];

    let (regret, best) = get_regret(successes, 2).expect("cannot compute regret");

    assert_eq!(regret, InsertionCost::new(&[4.]));
    assert!(Arc::ptr_eq(&best.actor, &actor_a));
}

#[test]
fn can_compute_regret_when_number_of_routes_equals_rank() {
    let actor_a = test_actor_with_profile(0);
    let actor_b = test_actor_with_profile(1);
    let successes = vec![create_success(1., actor_a.clone()), create_success(5., actor_b)];

    let (regret, best) = get_regret(successes, 2).expect("cannot compute regret");

    assert_eq!(regret, InsertionCost::new(&[4.]));
    assert!(Arc::ptr_eq(&best.actor, &actor_a));
}

#[test]
fn can_replace_an_actor_in_a_full_regret_ranking() {
    let a = test_actor_with_profile(0);
    let b = test_actor_with_profile(1);
    let c = test_actor_with_profile(2);
    let successes =
        [create_success(6., a.clone()), create_success(4., b), create_success(1., a.clone()), create_success(3., c)];

    let (regret, best) = get_regret(successes, 2).unwrap();
    assert_eq!(regret, InsertionCost::new(&[2.]));
    assert_eq!(best.actor, a);
    assert!(get_regret([create_success(1., a.clone()), create_success(2., a)], 2).is_none());
}

fn create_success(cost: Float, actor: Arc<Actor>) -> InsertionSuccess {
    InsertionSuccess {
        cost: InsertionCost::new(&[cost]),
        job: TestSingleBuilder::default().build_as_job_ref(),
        activities: Vec::default(),
        actor,
    }
}
