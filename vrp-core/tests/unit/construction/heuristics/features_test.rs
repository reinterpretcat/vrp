use crate::construction::enablers::{TotalDistanceTourState, TotalDurationTourState};
use crate::construction::features::MaxVehicleLoadTourState;
use crate::construction::heuristics::*;
use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
use crate::helpers::models::solution::{ActivityBuilder, RouteBuilder, RouteContextBuilder, RouteStateBuilder};
use crate::helpers::utils::create_test_environment_with_random;
use crate::helpers::utils::random::FakeRandom;
use crate::models::common::{Distance, Duration, Location, Profile, Schedule};
use crate::models::problem::{TransportCost, TravelTime};
use crate::models::solution::Route;
use rosomaxa::prelude::Float;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
struct TestDistance {
    approximate_calls: AtomicUsize,
}

impl TransportCost for TestDistance {
    fn duration_approx(&self, _: &Profile, _: Location, _: Location) -> Duration {
        0.
    }

    fn distance_approx(&self, _: &Profile, from: Location, to: Location) -> Distance {
        self.approximate_calls.fetch_add(1, Ordering::Relaxed);
        from.abs_diff(to) as Distance
    }

    fn duration(&self, _: &Route, _: Location, _: Location, _: TravelTime) -> Duration {
        0.
    }

    fn distance(&self, _: &Route, _: Location, _: Location, travel_time: TravelTime) -> Distance {
        match travel_time {
            TravelTime::Departure(timestamp) | TravelTime::Arrival(timestamp) => timestamp,
        }
    }

    fn size(&self) -> usize {
        1
    }
}

#[test]
fn can_group_routes_by_proximity() {
    let routes = [1, 10, 100]
        .into_iter()
        .map(|start_location| {
            let activities =
                (start_location..start_location + 3).map(ActivityBuilder::with_location).map(|mut a| a.build());
            let route = RouteBuilder::default().add_activities(activities).build();

            RouteContextBuilder::default().with_route(route).build()
        })
        .collect();
    let mut insertion_ctx = TestInsertionContextBuilder::default().with_routes(routes).build();
    insertion_ctx.environment = create_test_environment_with_random(Arc::new(FakeRandom::new(vec![], vec![0.; 12])));

    let transport = Arc::new(TestDistance::default());
    Arc::get_mut(&mut insertion_ctx.problem).unwrap().transport = transport.clone();

    let result = group_routes_by_proximity(&insertion_ctx);
    assert_eq!(transport.approximate_calls.swap(0, Ordering::Relaxed), 3 * 2 * 4 * 4);

    insertion_ctx.environment = create_test_environment_with_random(Arc::new(FakeRandom::new(vec![], vec![0.; 12])));
    let neighbors = RouteProximity::new(&insertion_ctx).neighbors(1);
    assert_eq!(transport.approximate_calls.load(Ordering::Relaxed), 2 * 4 * 4);
    assert_eq!(neighbors, result[1]);

    assert_eq!(result, vec![vec![1, 2], vec![0, 2], vec![1, 0]]);
}

#[test]
fn can_extract_rosomaxa_features() {
    let mut insertion_ctx = TestInsertionContextBuilder::default().build();
    insertion_ctx.solution.routes.extend((0..4).map(|idx| {
        let activities =
            (0..=idx).map(|activity_idx| ActivityBuilder::with_location(idx * 10 + activity_idx + 1).build());
        let route = RouteBuilder::default().add_activities(activities).build();
        let state = RouteStateBuilder::default()
            .set_route_state(|state| {
                state.set_max_vehicle_load(idx as Float / 3.);
                state.set_total_duration((idx * 3) as Float);
                state.set_total_distance((idx * 5) as Float);
            })
            .build();

        RouteContextBuilder::default().with_route(route).with_state(state).build()
    }));

    let actual = Vec::from(get_rosomaxa_solution_features(&insertion_ctx));
    let expected = [
        0.1388888888888889,
        0.5,
        0.25,
        4.5,
        0.,
        7.5,
        17.5,
        16.,
        17.5,
        12.666666666666668,
        17.5,
        1.118033988749895,
        insertion_ctx.solution.unassigned.len() as Float,
        4.,
        insertion_ctx.get_total_cost().unwrap_or_default(),
    ];

    assert_eq!(actual.len(), expected.len());
    actual.iter().zip(expected).enumerate().for_each(|(idx, (actual, expected))| {
        assert!((actual - expected).abs() < 1E-12, "unexpected feature at index {idx}: {actual} != {expected}");
    });
}

#[test]
fn uses_actual_departure_time_for_last_route_leg() {
    let mut activity = ActivityBuilder::with_location(1);
    activity.schedule(Schedule::new(10., 17.));
    let mut route = RouteBuilder::default().add_activity(activity.build()).build();
    let end_idx = route.tour.total() - 1;
    route.tour.get_mut(end_idx).unwrap().schedule = Schedule::new(100., 100.);
    let route = RouteContextBuilder::default().with_route(route).build();
    let mut insertion_ctx = TestInsertionContextBuilder::default().with_routes(vec![route]).build();
    Arc::get_mut(&mut insertion_ctx.problem).unwrap().transport = Arc::new(TestDistance::default());

    let features = Vec::from(get_rosomaxa_solution_features(&insertion_ctx));

    assert_eq!(features[8], 17.);
}

#[test]
fn can_extract_features_without_routes() {
    let insertion_ctx = TestInsertionContextBuilder::default().build();
    let actual = Vec::from(get_rosomaxa_solution_features(&insertion_ctx));
    let expected = [vec![0.; 12], vec![insertion_ctx.solution.unassigned.len() as Float, 0., 0.]].concat();

    assert_eq!(actual, expected);
}
