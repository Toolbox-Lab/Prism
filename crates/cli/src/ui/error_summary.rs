use grat_core::types::report::DiagnosticReport;

pub struct ErrorSummaryList;

impl ErrorSummaryList {
    pub fn render(summary: &[(String, Vec<DiagnosticReport>)]) {
        println!("Batch Decoding Summary");
        println!("======================");
        let mut total_reports = 0usize;
        for (label, reports) in summary {
            total_reports += reports.len();
            println!("{label}: {} report(s)", reports.len());
            for report in reports {
                println!(
                    "  [{}] {}: {}",
                    report.error_category, report.error_name, report.summary
                );
            }
        }
        println!(
            "Total: {} transaction(s), {} report(s)",
            summary.len(),
            total_reports
        );
    }
}
