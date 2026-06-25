mod display;
mod index;
mod parser;
mod project_path;
mod search;
mod types;

use anyhow::Result;
use clap::{CommandFactory, Parser};
use clap_complete::Shell;

#[derive(Parser)]
#[command(name = "claude-search", about = "Search Claude Code conversations")]
struct Cli {
    /// Search query (substring match)
    query: Option<String>,

    /// Search only in session titles
    #[arg(short, long)]
    title_only: bool,

    /// Max results to show
    #[arg(short = 'n', long, default_value = "20")]
    limit: i64,

    /// Output results as JSON
    #[arg(short, long)]
    json: bool,

    /// Filter by project path
    #[arg(short, long)]
    project: Option<String>,

    /// Force full re-index
    #[arg(long)]
    reindex: bool,

    /// Show index statistics
    #[arg(long)]
    stats: bool,

    /// Generate shell completions
    #[arg(long, value_name = "SHELL")]
    completions: Option<Shell>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    if let Some(shell) = cli.completions {
        clap_complete::generate(shell, &mut Cli::command(), "claude-search", &mut std::io::stdout());
        return Ok(());
    }

    let pool = index::open_db().await?;

    if cli.reindex {
        index::drop_index(&pool).await?;
    }

    let idx_stats = index::refresh_index(&pool, cli.reindex).await?;

    if cli.stats {
        println!("Sessions indexed: {}", idx_stats.total_sessions);
        println!("Updated this run: {}", idx_stats.updated);
        println!("Index time: {}ms", idx_stats.duration_ms);
        return Ok(());
    }

    let query = match cli.query {
        Some(q) => q,
        None => {
            if !cli.stats {
                eprintln!("Usage: claude-search <query>");
                eprintln!("Run claude-search --help for options");
            }
            return Ok(());
        }
    };

    let results = search::search(
        &pool,
        &query,
        cli.limit,
        cli.title_only,
        cli.project.as_deref(),
    )
    .await?;

    if cli.json {
        display::print_results_json(&results);
    } else {
        display::print_results(&results, &query);
    }

    Ok(())
}
