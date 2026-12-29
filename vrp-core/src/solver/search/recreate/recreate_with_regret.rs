#[cfg(test)]
#[path = "../../../../tests/unit/solver/search/recreate/recreate_with_regret_test.rs"]
mod recreate_with_regret_test;

use crate::construction::heuristics::*;
use crate::construction::heuristics::{InsertionContext, InsertionResult};
use crate::models::problem::Job;
use crate::solver::RefinementContext;
use crate::solver::search::{ConfigurableRecreate, Recreate};
use rosomaxa::utils::{ParallelismPolicy, Random, parallel_collect};
use std::sync::Arc;

/// A recreate strategy which computes the difference in cost of inserting customer in its
/// best and kth best route, where `k` is a user-defined parameter. Then it inserts the
/// customer with the max difference in its least cost position.
pub struct RecreateWithRegret {
    recreate: ConfigurableRecreate,
}

impl Recreate for RecreateWithRegret {
    fn run(&self, refinement_ctx: &RefinementContext, insertion_ctx: InsertionContext) -> InsertionContext {
        self.recreate.run(refinement_ctx, insertion_ctx)
    }
}

impl RecreateWithRegret {
    /// Creates a new instance of `RecreateWithRegret`.
    pub fn new(min: usize, max: usize, random: Arc<dyn Random>) -> Self {
        Self {
            recreate: ConfigurableRecreate::new(
                Box::<AllJobSelector>::default(),
                Box::<AllRouteSelector>::default(),
                LegSelection::Stochastic(random.clone()),
                ResultSelection::Stochastic(ResultSelectorProvider::new_default(random)),
                InsertionHeuristic::new(Box::new(RegretInsertionEvaluator::new(min, max))),
            ),
        }
    }
}

struct RegretInsertionEvaluator {
    min: usize,
    max: usize,
    fallback_evaluator: PositionInsertionEvaluator,
}

impl RegretInsertionEvaluator {
    /// Creates a new instance of `RegretInsertionEvaluator`.
    pub fn new(min: usize, max: usize) -> Self {
        assert!(min > 0);
        assert!(min <= max);

        Self { min, max, fallback_evaluator: PositionInsertionEvaluator::default() }
    }
}

impl InsertionEvaluator for RegretInsertionEvaluator {
    fn evaluate_all(
        &self,
        insertion_ctx: &InsertionContext,
        jobs: &[&Job],
        routes: &[&RouteContext],
        leg_selection: &LegSelection,
        result_selector: &dyn ResultSelector,
    ) -> InsertionResult {
        let regret_rank = insertion_ctx.environment.random.uniform_int(self.min as i32, self.max as i32) as usize;

        // NOTE no need to proceed with regret, fallback to more performant reducer
        if regret_rank == 1 || jobs.len() <= 1 || routes.len() < regret_rank || insertion_ctx.solution.routes.len() < 2
        {
            return self.fallback_evaluator.evaluate_all(insertion_ctx, jobs, routes, leg_selection, result_selector);
        }

        // Each job needs its own alternatives, including routes where another job is cheaper.
        let regrets = parallel_collect(jobs, ParallelismPolicy::Default, |job| {
            let eval_ctx = EvaluationContext { goal: &insertion_ctx.problem.goal, job, leg_selection, result_selector };
            let successes = routes.iter().filter_map(|route| {
                match eval_job_insertion_in_route(
                    insertion_ctx,
                    &eval_ctx,
                    route,
                    InsertionPosition::Any,
                    InsertionResult::make_failure(),
                ) {
                    InsertionResult::Success(success) => Some(success),
                    InsertionResult::Failure(_) => None,
                }
            });

            get_regret(successes, regret_rank)
        });

        regrets
            .into_iter()
            .flatten()
            .max_by(|a, b| a.0.cmp(&b.0))
            .map(|(_, best)| InsertionResult::Success(best))
            .unwrap_or_else(|| {
                self.fallback_evaluator.evaluate_all(insertion_ctx, jobs, routes, leg_selection, result_selector)
            })
    }
}

/// Keeps only the cheapest insertion per actor among the first k alternatives.
fn get_regret(
    successes: impl IntoIterator<Item = InsertionSuccess>,
    rank: usize,
) -> Option<(InsertionCost, InsertionSuccess)> {
    let mut best = Vec::<InsertionSuccess>::with_capacity(rank);
    for success in successes {
        if best.len() == rank && success.cost >= best[rank - 1].cost {
            continue;
        }

        if let Some(idx) = best.iter().position(|other| other.actor == success.actor) {
            if best[idx].cost <= success.cost {
                continue;
            }
            best.remove(idx);
        } else if best.len() == rank {
            best.pop();
        }

        let idx = best.partition_point(|other| other.cost <= success.cost);
        best.insert(idx, success);
    }

    let regret = &best.get(rank - 1)?.cost - &best[0].cost;
    Some((regret, best.swap_remove(0)))
}
