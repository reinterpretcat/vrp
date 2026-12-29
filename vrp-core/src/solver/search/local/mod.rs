//! This module contains various Local Search operators.

use crate::construction::heuristics::*;
use crate::models::common::Cost;
use crate::models::problem::TravelTime;
use crate::models::solution::{Activity, Route};
use crate::solver::RefinementContext;
use rosomaxa::prelude::*;
use std::cmp::Ordering;
use std::sync::Arc;

mod exchange_inter_route;
pub use self::exchange_inter_route::*;

mod exchange_intra_route;
pub use self::exchange_intra_route::*;

mod relocate_inter_route;
pub use self::relocate_inter_route::*;

mod relocate_intra_route;
pub use self::relocate_intra_route::*;

mod exchange_sequence;
pub use self::exchange_sequence::*;

mod exchange_sequence_best;
pub use self::exchange_sequence_best::*;

mod exchange_swap_star;
pub use self::exchange_swap_star::*;

mod exchange_two_opt_star;
pub use self::exchange_two_opt_star::*;

mod variable_neighborhood_search;
pub use self::variable_neighborhood_search::*;

mod reschedule_departure;
pub use self::reschedule_departure::*;

/// Specifies behavior of a local search operator.
pub trait LocalOperator: Send + Sync {
    /// Applies local search operator to passed solution in order to explore possible
    /// small move in solution space which leads to a different solution.
    fn explore(&self, refinement_ctx: &RefinementContext, insertion_ctx: &InsertionContext)
    -> Option<InsertionContext>;
}

/// Refresh the completed move before comparing it. A changed schedule can activate conditional jobs
/// which must count as unassigned if the move did not insert them.
fn finish_local_move(mut candidate: InsertionContext) -> Option<InsertionContext> {
    candidate.problem.goal.accept_solution_state(&mut candidate.solution);
    if !candidate.solution.required.is_empty() {
        finalize_insertion_ctx(&mut candidate);
    }

    candidate.solution.required.is_empty().then_some(candidate)
}

fn get_path_cost<'a>(
    insertion_ctx: &InsertionContext,
    route: &Route,
    activities: impl IntoIterator<Item = &'a Activity>,
) -> Cost {
    let mut activities = activities.into_iter();
    let Some(first) = activities.next() else {
        return Cost::default();
    };

    activities
        .fold((Cost::default(), first), |(acc, previous), current| {
            let cost = insertion_ctx.problem.transport.cost(
                route,
                previous.place.location,
                current.place.location,
                TravelTime::Departure(previous.schedule.departure),
            );

            (acc + cost, current)
        })
        .0
}

/// Provides the way to run multiple local search operators with different probability.
pub struct CompositeLocalOperator {
    operators: Vec<Arc<dyn LocalOperator>>,
    weights: Vec<usize>,
    times: (i32, i32),
}

impl CompositeLocalOperator {
    /// Creates a new instance of `CompositeLocalOperator`.
    pub fn new(operators: Vec<(Arc<dyn LocalOperator>, usize)>, min: usize, max: usize) -> Self {
        let weights = operators.iter().map(|(_, weight)| *weight).collect();
        let operators = operators.into_iter().map(|(operator, _)| operator).collect();

        Self { operators, weights, times: (min as i32, max as i32) }
    }
}

impl LocalOperator for CompositeLocalOperator {
    fn explore(
        &self,
        refinement_ctx: &RefinementContext,
        insertion_ctx: &InsertionContext,
    ) -> Option<InsertionContext> {
        let random = insertion_ctx.environment.random.as_ref();
        let times = random.uniform_int(self.times.0, self.times.1);

        let mut old_result = insertion_ctx.deep_copy();

        for _ in 0..times {
            let index = random.weighted(self.weights.as_slice());
            let new_result = self.operators.get(index).unwrap().explore(refinement_ctx, &old_result);

            if let Some(new_result) = new_result {
                if refinement_ctx.problem.goal.total_order(insertion_ctx, &new_result) == Ordering::Greater {
                    return Some(new_result);
                } else {
                    old_result = new_result;
                }
            }
        }

        Some(old_result)
    }
}

/// Applies insertion success by creating a new route context from it.
fn apply_insertion_with_route(insertion_ctx: &mut InsertionContext, result: (InsertionSuccess, Option<RouteContext>)) {
    let (success, route_ctx) = result;

    if let Some(route_ctx) = route_ctx {
        debug_assert!(success.actor == route_ctx.route().actor);

        let route_index = insertion_ctx
            .solution
            .routes
            .iter()
            .position(|route_ctx| route_ctx.route().actor == success.actor)
            .unwrap();

        // NOTE replace existing route with a new non empty route
        insertion_ctx.solution.routes[route_index] = route_ctx;
    }

    apply_insertion_success(insertion_ctx, success)
}
