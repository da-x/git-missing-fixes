use std::sync::Arc;

use git2::{Oid, Repository};
use globset::GlobMatcher;
use lazy_static::lazy_static;
use structopt::StructOpt;

#[derive(StructOpt, Clone)]
struct Args {
    /// Alternative git directory to use
    git_dir: Option<String>,

    #[structopt(name = "ref", long)]
    refs: Vec<String>,
}

enum RefKind {
    Glob(GlobMatcher),
}

fn main() -> anyhow::Result<()> {
    let args = Args::from_args();
    let path = args.git_dir.as_ref().map(|s| &s[..]).unwrap_or(".");
    let repo = Repository::open(path)?;

    println!("Resolving refs");

    let refs = resolved_user_refs(&args, &repo)?;

    Ok(())
}

fn resolved_user_refs(
    args: &Args,
    repo: &Repository,
) -> Result<Vec<(Arc<String>, Oid)>, anyhow::Error> {
    let mut refs = vec![];

    for (_idx, glob) in args.refs.iter().enumerate() {
        refs.push(RefKind::Glob(globset::Glob::new(&glob)?.compile_matcher()));
    }

    lazy_static! {
        static ref RE_REMOTES: regex::Regex = regex::Regex::new("^refs/remotes/(.+)$").unwrap();
        static ref RE_TAGS: regex::Regex = regex::Regex::new("^refs/tags/(.+)$").unwrap();
    }

    let mut resolved_refs = vec![];
    for refe in repo.references()? {
        if let Some(refname) = refe?.name() {
            let st = if let Some(caps) = RE_REMOTES.captures(&refname) {
                caps.get(1).unwrap().as_str().to_owned()
            } else {
                continue;
            };

            let revspec = repo.revparse(&refname)?;
            let mut matched = false;

            for refinfo in refs.iter() {
                match refinfo {
                    RefKind::Glob(glob_matcher) => {
                        if glob_matcher.is_match(&st) {
                            matched = true;
                            break;
                        }
                    }
                }
            }

            if matched {
                let name = Arc::new(format!("{}", st));
                resolved_refs.push((name.to_owned(), revspec.from().unwrap().id()));
            }
        }
    }

    Ok(resolved_refs)
}
