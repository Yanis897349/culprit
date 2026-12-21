use crate::bisect::{BisectReport, TestOutcome};

pub fn print_bisect_report(report: &BisectReport) {
    println!("\nCulprit found");
    println!("  culprit: {}", report.culprit);
    println!("  good:    {}", report.good);
    println!("  bad:     {}", report.bad);
    println!("  command: {}", report.command);
    println!("  elapsed: {:.2?}", report.elapsed);
    if report.steps.is_empty() {
        println!("\nGit resolved the range without testing an intermediate commit.");
        return;
    }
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

pub fn print_commit_context(commit: &str, stat: &str) {
    println!("\nLocal suspect context");
    println!("  commit: {commit}");
    println!("\n{}", stat.trim());
}

pub fn print_ai_summary(summary: &str) {
    println!("\nAI suspect summary\n");
    println!("{}", summary.trim());
}
