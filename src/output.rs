use crate::{
    ai::CommitContext,
    bisect::{BisectReport, TestOutcome},
};

pub fn print_bisect_report(report: &BisectReport) {
    println!("\nCulprit found");
    println!("  culprit: {}", report.culprit);
    println!("  good:    {}", report.good);
    println!("  bad:     {}", report.bad);
    println!("  command: {}", report.command);
    println!("  elapsed: {:.2?}", report.elapsed);
    println!("\nTested commits:");

    for step in &report.steps {
        let marker = match step.outcome {
            TestOutcome::Good => "GOOD",
            TestOutcome::Bad => "BAD ",
            TestOutcome::Skip => "SKIP",
        };
        println!("  {marker} {}", step.commit);
    }
}

pub fn print_commit_context(context: &CommitContext) {
    println!("\nLocal suspect context");
    println!("  commit: {}", context.commit);
    println!("\n{}", context.stat.trim());
}

pub fn print_ai_summary(summary: &str) {
    println!("\nAI suspect summary\n");
    println!("{}", summary.trim());
}
