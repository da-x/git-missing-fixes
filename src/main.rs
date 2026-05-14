use std::{
    collections::{BTreeMap, HashMap, HashSet, btree_map},
    sync::Arc,
};

use git2::{Oid, Repository};
use globset::GlobMatcher;
use lazy_static::lazy_static;
use structopt::StructOpt;

#[derive(StructOpt, Clone)]
struct Args {
    /// Alternative git directory to use
    #[structopt(long)]
    git_dir: Option<String>,

    /// Don't show commits older than this
    #[structopt(name = "days", long, short = "d", default_value = "720")]
    days: u64,

    #[structopt(long)]
    prefix_refs: Option<String>,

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

    println!("Resolving contains refs");

    let mapoid_to_refs_containing = resolving_ref_contains(&args, &repo, &refs)?;
    let commit_subjects_to_oid = resolve_subjects_to_oid(&repo, &mapoid_to_refs_containing);
    let commit_fixed_by = resolve_fixed_by(&repo, &mapoid_to_refs_containing);

    let refsets = refset_by_subject(&commit_subjects_to_oid, &mapoid_to_refs_containing);
    let fixer_subjects = fixer_subjects_by_subject(&commit_subjects_to_oid, &commit_fixed_by);

    find_missing_fixes(refsets, fixer_subjects);

    Ok(())
}

fn find_missing_fixes(
    refsets: HashMap<String, HashSet<Arc<String>>>,
    fixer_subjects: HashMap<String, HashSet<String>>,
) {
    let mut violations = 0;

    for (subject, fixers) in fixer_subjects.iter() {
        if let Some(commit_refset) = refsets.get(subject) {
            for fixer_subject in fixers {
                if let Some(fixer_refset) = refsets.get(fixer_subject) {
                    println!("- {:?} fixed by {:?}", subject, fixer_subject);
                    if fixer_refset.is_superset(commit_refset) {
                        continue;
                    }

                    println!(
                        "  VIOLATION: refset({}) does not contain refset({})",
                        fixer_subject, subject
                    );
                    let missing: Vec<_> = commit_refset.difference(fixer_refset).collect();
                    let mut missing_vec: Vec<_> = missing.iter().collect();
                    missing_vec.sort();
                    println!(
                        "    missing in {}: [{}]",
                        fixer_subject,
                        missing_vec
                            .iter()
                            .map(|r| r.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                    violations += 1;
                }
            }
        }
    }

    if violations == 0 {
        println!("  All fixers satisfy refset(fixer) ⊇ refset(commit)");
    } else {
        println!("\n  {} violation(s) found", violations);
    }
}

fn resolve_subjects_to_oid(
    repo: &Repository,
    mapoid_to_refs_containing: &BTreeMap<Oid, HashSet<Arc<String>>>,
) -> HashMap<String, HashSet<Oid>> {
    let mut commit_subjects_to_oid: HashMap<String, HashSet<Oid>> = Default::default();

    for (oid, _contained_in_refset) in mapoid_to_refs_containing.iter() {
        if let Ok(commit) = repo.find_commit(*oid) {
            let subject = commit.summary().unwrap_or("").to_string();
            let entry = commit_subjects_to_oid
                .entry(subject)
                .or_insert_with(HashSet::new);
            entry.insert(*oid);
        }
    }

    commit_subjects_to_oid
}

fn refset_by_subject(
    commit_subjects_to_oid: &HashMap<String, HashSet<Oid>>,
    mapoid_to_refs_containing: &BTreeMap<Oid, HashSet<Arc<String>>>,
) -> HashMap<String, HashSet<Arc<String>>> {
    let mut output: HashMap<String, HashSet<Arc<String>>> = Default::default();

    for (subject, oids) in commit_subjects_to_oid.iter() {
        let mut union_refs: HashSet<Arc<String>> = HashSet::new();
        for oid in oids {
            if let Some(refs) = mapoid_to_refs_containing.get(oid) {
                union_refs.extend(refs.iter().cloned());
            }
        }
        output.insert(subject.clone(), union_refs);
    }

    output
}

fn fixer_subjects_by_subject(
    commit_subjects_to_oid: &HashMap<String, HashSet<Oid>>,
    commit_fixed_by: &HashMap<Oid, HashSet<Oid>>,
) -> HashMap<String, HashSet<String>> {
    let mut output: HashMap<String, HashSet<String>> = Default::default();

    for (target_oid, fixer_oids) in commit_fixed_by.iter() {
        for (subject, oids) in commit_subjects_to_oid.iter() {
            if oids.contains(target_oid) {
                let entry = output.entry(subject.clone()).or_insert_with(HashSet::new);
                for fixer_oid in fixer_oids {
                    for (fixer_subject, fixer_oids) in commit_subjects_to_oid.iter() {
                        if fixer_oids.contains(fixer_oid) {
                            entry.insert(fixer_subject.clone());
                        }
                    }
                }
                break;
            }
        }
    }

    output
}

fn resolve_fixed_by(
    repo: &Repository,
    mapoid_to_refs_containing: &BTreeMap<Oid, HashSet<Arc<String>>>,
) -> HashMap<Oid, HashSet<Oid>> {
    let mut output: HashMap<Oid, HashSet<Oid>> = Default::default();

    for (oid, _contained_in_refset) in mapoid_to_refs_containing.iter() {
        if let Ok(commit) = repo.find_commit(*oid) {
            let body = commit.body().unwrap_or("");
            for line in body.lines() {
                if let Some(fixes_oid_str) = line.strip_prefix("Fixes: ") {
                    let hash = fixes_oid_str.split_whitespace().next().unwrap_or("");
                    match repo.find_commit_by_prefix(hash) {
                        Ok(fixes_commit) => {
                            let fixes_oid = fixes_commit.id();
                            let entry = output.entry(fixes_oid).or_insert_with(HashSet::new);
                            entry.insert(*oid);
                        }
                        Err(_) => {
                            // FIXME better handling of errors
                        }
                    }
                }
            }
        }
    }

    output
}

fn resolving_ref_contains(
    args: &Args,
    repo: &Repository,
    refs: &Vec<(Arc<String>, Oid)>,
) -> Result<BTreeMap<Oid, HashSet<Arc<String>>>, anyhow::Error> {
    let ref_max_age = std::time::Duration::from_secs(86400 * args.days);
    let commit_max_age = std::time::Duration::from_secs(86400 * args.days);
    let mut mapoid_to_branches = BTreeMap::new();
    for (name, oid) in refs {
        println!("Resolving contains refs for {}", name);

        if let Ok(commit) = repo.find_commit(*oid) {
            let time = commit.committer().when();
            let time = std::time::SystemTime::UNIX_EPOCH
                + std::time::Duration::from_secs(time.seconds() as u64);
            if time.elapsed().unwrap() > ref_max_age {
                continue;
            }
        }

        let mut revwalk = repo.revwalk()?;
        revwalk.push(*oid)?;

        let mut callback = |cb| {
            if let Ok(commit) = repo.find_commit(cb) {
                let time = commit.committer().when();
                let time = std::time::SystemTime::UNIX_EPOCH
                    + std::time::Duration::from_secs(time.seconds() as u64);
                if time.elapsed().unwrap() > commit_max_age {
                    return true;
                }
            }
            false
        };
        let revwalk = revwalk.with_hide_callback(&mut callback)?;

        for commit in revwalk {
            let commit = commit?;
            let item = match mapoid_to_branches.entry(commit) {
                btree_map::Entry::Vacant(v) => v.insert(HashSet::new()),
                btree_map::Entry::Occupied(o) => o.into_mut(),
            };

            item.insert(name.clone());
        }
    }
    Ok(mapoid_to_branches)
}

fn resolved_user_refs(
    args: &Args,
    repo: &Repository,
) -> Result<Vec<(Arc<String>, Oid)>, anyhow::Error> {
    let mut refs = vec![];

    for (_idx, glob) in args.refs.iter().enumerate() {
        let glob = match &args.prefix_refs {
            Some(prefix) => format!("{}{}", prefix, glob),
            None => format!("{}", glob),
        };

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
