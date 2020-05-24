use git2::Repository;
use structopt::StructOpt;

#[derive(StructOpt, Clone)]
struct Args {
    /// Alternative git directory to use
    git_dir: Option<String>,
}

fn main() -> anyhow::Result<()> {
    let args = Args::from_args();
    let path = args.git_dir.as_ref().map(|s| &s[..]).unwrap_or(".");
    let repo = Repository::open(path)?;

    Ok(())
}
