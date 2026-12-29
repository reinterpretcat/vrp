use super::*;
use crate::helpers::construction::heuristics::TestInsertionContextBuilder;
use crate::helpers::models::domain::TestGoalContextBuilder;
use crate::helpers::models::problem::TestSingleBuilder;
use crate::helpers::models::solution::{RouteBuilder, RouteContextBuilder};

#[test]
fn skip_best_ranks_only_feasible_insertions() {
    let route = RouteContextBuilder::default().with_route(RouteBuilder::with_default_vehicle().build()).build();
    let mut ctx = TestInsertionContextBuilder::default()
        .with_goal(TestGoalContextBuilder::with_transport_feature().build())
        .with_routes(vec![route])
        .build();
    let jobs = [1, 2, 1111, 2222].map(|location| {
        TestSingleBuilder::default().id(&location.to_string()).location(Some(location)).build_as_job_ref()
    });

    for (start, expected) in [(0, Some(&jobs[1])), (1, Some(&jobs[1])), (2, None)] {
        ctx.solution.required = jobs[start..].to_vec();
        let result = SkipBestInsertionEvaluator::new(2, 2).evaluate_all(
            &ctx,
            &ctx.solution.required.iter().collect::<Vec<_>>(),
            &[&ctx.solution.routes[0]],
            &LegSelection::Exhaustive,
            &BestResultSelector::default(),
        );

        assert_eq!(result.as_success().map(|success| &success.job), expected);
    }
}
