#[cfg(test)]
#[path = "../../../tests/unit/construction/heuristics/features_test.rs"]
mod features_test;

use crate::construction::enablers::{ScheduleActivityState, TotalDistanceTourState, TotalDurationTourState};
use crate::construction::features::MaxVehicleLoadTourState;
use crate::construction::heuristics::InsertionContext;
use crate::models::common::{Distance, Location};
use crate::models::problem::TravelTime;
use rosomaxa::prelude::*;
use rosomaxa::utils::{ParallelismPolicy, SelectionSamplingIterator, parallel_collect};
use std::cmp::Ordering;
use tinyvec::TinyVec;

/// Features used to position a solution in the Rosomaxa population.
pub(crate) struct RosomaxaSolutionFeatures {
    max_load_variance: Float,
    max_load_mean: Float,
    full_load_ratio: Float,
    duration_mean: Float,
    waiting_mean: Float,
    distance_mean: Float,
    longest_distance_between_customers_mean: Float,
    first_distance_customer_mean: Float,
    last_distance_customer_mean: Float,
    average_distance_between_depot_customer_mean: Float,
    longest_distance_between_depot_customer_mean: Float,
    customers_deviation: Float,
    unassigned_count: Float,
    route_count: Float,
    total_cost: Float,
}

impl From<RosomaxaSolutionFeatures> for Vec<Float> {
    fn from(features: RosomaxaSolutionFeatures) -> Self {
        vec![
            // load related features
            features.max_load_variance,
            features.max_load_mean,
            features.full_load_ratio,
            // time related features
            features.duration_mean,
            features.waiting_mean,
            // distance related features
            features.distance_mean,
            features.longest_distance_between_customers_mean,
            features.first_distance_customer_mean,
            features.last_distance_customer_mean,
            // depot related features
            features.average_distance_between_depot_customer_mean,
            features.longest_distance_between_depot_customer_mean,
            // tour related features
            features.customers_deviation,
            // default objective related features
            features.unassigned_count,
            features.route_count,
            features.total_cost,
        ]
    }
}

#[derive(Default)]
struct Mean {
    sum: Float,
    count: usize,
}

impl Mean {
    fn add(&mut self, value: Float) {
        self.sum += value;
        self.count += 1;
    }

    fn value(&self) -> Float {
        if self.count == 0 { 0. } else { self.sum / self.count as Float }
    }
}

/// Extracts all solution features used by Rosomaxa in two route passes.
///
/// Distance features share the same tour traversal and depot-to-activity distance calculation.
/// The second pass preserves the existing two-pass variance calculation without allocating
/// temporary vectors for route loads and customer counts.
pub(crate) fn get_rosomaxa_solution_features(insertion_ctx: &InsertionContext) -> RosomaxaSolutionFeatures {
    let routes = &insertion_ctx.solution.routes;
    let transport = insertion_ctx.problem.transport.as_ref();
    let route_count = routes.len();

    let mut max_load = Mean::default();
    let mut full_load_count = 0;
    let mut duration = Mean::default();
    let mut waiting = Mean::default();
    let mut distance = Mean::default();
    let mut longest_customer_distance = Mean::default();
    let mut first_customer_distance = Mean::default();
    let mut last_customer_distance = Mean::default();
    let mut average_depot_customer_distance = Mean::default();
    let mut longest_depot_customer_distance = Mean::default();
    let mut customer_count = Mean::default();

    for route_ctx in routes {
        let route = route_ctx.route();
        let state = route_ctx.state();
        let route_max_load = state.get_max_vehicle_load().copied().unwrap_or_default();

        max_load.add(route_max_load);
        full_load_count += usize::from(route_max_load > 0.9);
        duration.add(state.get_total_duration().copied().unwrap_or_default());
        distance.add(state.get_total_distance().copied().unwrap_or_default());
        customer_count.add(route.tour.job_count() as Float);

        if route.tour.get(1).is_some() {
            waiting.add(state.get_schedule_at(1).map(|state| state.waiting_time).unwrap_or_default());
        }

        let route_longest_customer_distance = route.tour.legs().fold(0., |acc, (activities, _)| match activities {
            [_] => acc,
            [prev, next] => transport
                .distance(
                    route,
                    prev.place.location,
                    next.place.location,
                    TravelTime::Departure(prev.schedule.departure),
                )
                .max(acc),
            _ => panic!("Unexpected route leg configuration."),
        });
        longest_customer_distance.add(route_longest_customer_distance);

        let tour_size = route.tour.total();
        if tour_size >= 2 {
            let last_idx = tour_size - 1;
            let before_last_idx = last_idx - 1;

            if let Some((activity, depot)) = route.tour.get(before_last_idx).zip(route.tour.get(last_idx)) {
                last_customer_distance.add(transport.distance(
                    route,
                    activity.place.location,
                    depot.place.location,
                    TravelTime::Departure(activity.schedule.departure),
                ));
            }
        }

        let depot = route.tour.start().expect("empty tour");
        let mut route_depot_customer_distance = Mean::default();
        let mut route_longest_depot_customer_distance = None;

        for activity in route.tour.all_activities().skip(1) {
            let distance = transport.distance(
                route,
                depot.place.location,
                activity.place.location,
                TravelTime::Departure(depot.schedule.departure),
            );

            if route_depot_customer_distance.count == 0 {
                first_customer_distance.add(distance);
            }
            route_depot_customer_distance.add(distance);
            route_longest_depot_customer_distance =
                Some(route_longest_depot_customer_distance.map_or(distance, |longest: Float| {
                    if longest.total_cmp(&distance).is_gt() { longest } else { distance }
                }));
        }

        average_depot_customer_distance.add(route_depot_customer_distance.value());
        if let Some(distance) = route_longest_depot_customer_distance {
            longest_depot_customer_distance.add(distance);
        }
    }

    let max_load_mean = max_load.value();
    let customer_count_mean = customer_count.value();
    let (max_load_first, max_load_second, customer_count_first, customer_count_second) =
        routes.iter().fold((0., 0., 0., 0.), |acc, route_ctx| {
            let max_load = route_ctx.state().get_max_vehicle_load().copied().unwrap_or_default();
            let max_load_deviation = max_load - max_load_mean;
            let customer_count_deviation = route_ctx.route().tour.job_count() as Float - customer_count_mean;

            (
                acc.0 + max_load_deviation * max_load_deviation,
                acc.1 + max_load_deviation,
                acc.2 + customer_count_deviation * customer_count_deviation,
                acc.3 + customer_count_deviation,
            )
        });
    let variance = |first: Float, second: Float| {
        if route_count == 0 { 0. } else { (first - second * second / route_count as Float) / route_count as Float }
    };

    RosomaxaSolutionFeatures {
        max_load_variance: variance(max_load_first, max_load_second),
        max_load_mean,
        full_load_ratio: if route_count == 0 { 0. } else { full_load_count as Float / route_count as Float },
        duration_mean: duration.value(),
        waiting_mean: waiting.value(),
        distance_mean: distance.value(),
        longest_distance_between_customers_mean: longest_customer_distance.value(),
        first_distance_customer_mean: first_customer_distance.value(),
        last_distance_customer_mean: last_customer_distance.value(),
        average_distance_between_depot_customer_mean: average_depot_customer_distance.value(),
        longest_distance_between_depot_customer_mean: longest_depot_customer_distance.value(),
        customers_deviation: variance(customer_count_first, customer_count_second).sqrt(),
        unassigned_count: insertion_ctx.solution.unassigned.len() as Float,
        route_count: route_count as Float,
        total_cost: insertion_ctx.get_total_cost().unwrap_or_default(),
    }
}

/// Estimates distances between all routes by sampling locations from routes and measuring
/// average distance between them.
pub fn group_routes_by_proximity(insertion_ctx: &InsertionContext) -> Vec<Vec<usize>> {
    let proximity = RouteProximity::new(insertion_ctx);
    parallel_collect(0..proximity.samples.len(), ParallelismPolicy::Default, |idx| proximity.neighbors(idx))
}

const LOCATION_SAMPLE_SIZE: usize = 4;

/// Samples each route once, so callers can rank neighbors for one anchor or for the whole solution.
pub(crate) struct RouteProximity<'a> {
    ctx: &'a InsertionContext,
    samples: Vec<TinyVec<[Location; LOCATION_SAMPLE_SIZE]>>,
}

impl<'a> RouteProximity<'a> {
    pub(crate) fn new(ctx: &'a InsertionContext) -> Self {
        let samples = ctx
            .solution
            .routes
            .iter()
            .map(|route| {
                SelectionSamplingIterator::new(
                    route.route().tour.all_activities(),
                    LOCATION_SAMPLE_SIZE,
                    ctx.environment.random.clone(),
                )
                .map(|activity| activity.place.location)
                .collect()
            })
            .collect();

        Self { ctx, samples }
    }

    /// Returns other route indices ordered by their estimated distance to the anchor.
    pub(crate) fn neighbors(&self, anchor: usize) -> Vec<usize> {
        let routes = &self.ctx.solution.routes;
        let transport = &self.ctx.problem.transport;
        let anchor_profile = &routes[anchor].route().actor.vehicle.profile;
        let targets = &self.samples[anchor];
        let mut distances = Vec::with_capacity(self.samples.len() - 1);

        for (idx, sources) in self.samples.iter().enumerate() {
            if idx == anchor {
                continue;
            }

            let profile = &routes[idx].route().actor.vehicle.profile;
            let pairs = targets.len() * sources.len();
            // The matrix can be asymmetric. Measure travel towards the anchor with both profiles.
            let distance = (pairs > 0).then(|| {
                let total = targets
                    .iter()
                    .flat_map(|&to| sources.iter().map(move |&from| (from, to)))
                    .map(|(from, to)| {
                        let distance = transport.distance_approx(profile, from, to).max(0.);
                        let other = if profile.index == anchor_profile.index {
                            distance
                        } else {
                            transport.distance_approx(anchor_profile, from, to).max(0.)
                        };
                        distance + other
                    })
                    .sum::<Distance>();
                total / 2. / pairs as Float
            });
            distances.push((idx, distance));
        }

        distances.sort_unstable_by(|(_, a), (_, b)| match (a, b) {
            (Some(a), Some(b)) => a.total_cmp(b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        });
        distances.into_iter().map(|(index, _)| index).collect()
    }
}
