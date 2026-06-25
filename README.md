# claude-search

A fast Rust CLI to search across all your Claude Code conversations and get the command to resume any session.

## Install

```bash
cargo install --path .
```

Or build manually:

```bash
cargo build --release
cp target/release/claude-search ~/.local/bin/
```

## Usage

```
claude-search [OPTIONS] [QUERY]

Arguments:
  [QUERY]  Search query (substring match across titles and content)

Options:
  -t, --title-only       Search only in session titles
  -n, --limit <N>        Max results to show [default: 20]
  -j, --json             Output results as JSON
  -p, --project <PATH>   Filter by project path
      --completions <SHELL>  Generate shell completions (bash, zsh, fish, elvish, powershell)
      --reindex           Force full re-index
      --stats             Show index statistics
  -h, --help             Print help
  -V, --version          Print version
```

## Examples

```bash
# Search across all conversations
claude-search "scheduler"

# Search only in titles
claude-search -t "bug"

# Filter by project
claude-search -p nova "migration"

# JSON output (pipe to jq, fzf, etc.)
claude-search -j "auth" | jq '.[] | .resume_command'

# Check index health
claude-search --stats

# Force full re-index
claude-search --reindex --stats
```

Sample output:

```
 2 results

 [1] Fix nova-scheduler restart issue
     ~/workspace/openstack/nova · 2026-06-01 · 212 msgs
     ...`nova/scheduler/driver.py`, `nova/scheduler/d...
     > claude --resume fc1d3847-a1aa-48f9-817b-61aaff8cca0f

 [2] Debug compute service connectivity
     ~/workspace/osp-nova · 2026-05-20 · 45 msgs
     ...redémarrer `nova-scheduler` et `nova-conducto...
     > claude --resume 42520a34-c177-4a4f-9efb-1e326a3145c6
```

## Shell completions

```bash
# Bash (add to ~/.bashrc)
eval "$(claude-search --completions bash)"

# Zsh (add to ~/.zshrc)
eval "$(claude-search --completions zsh)"

# Fish (add to ~/.config/fish/config.fish)
claude-search --completions fish | source
```

## How it works

Claude Code stores conversations as JSONL files in `~/.claude/projects/`. claude-search builds a SQLite FTS5 index with trigram tokenization for instant substring search across all sessions.

- **Index location**: `~/.cache/claude-search/index.db`
- **Incremental indexing**: only re-parses modified files (typically <50ms)
- **Cold start**: ~1s for ~50 sessions
- **Search**: ~55ms per query

## License

Apache License 2.0 — see [LICENSE](LICENSE).
