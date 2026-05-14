## `git-missing-fixes`

A tool for verifying that commits with `Fixes:` trailer tags are properly included in the same refs (branches/tags) as the commits they fix.

### Purpose

Git commits can reference related commits using the `Fixes:` trailer in their commit message body:

```
fix: clamp values to prevent overflow

This ensures the value stays within valid bounds.

Fixes: 52bb8a88036d ("correct overflow")
```

This tool checks that every ref containing a fixed commit also contains the fixer commit — flagging cases where a fix is missing from a branch or tag where the original commit exists.

### How it works

1. Resolves user-specified ref patterns to concrete branch/tag references
2. Walks each ref's history to build a mapping of commits to the refs that contain them
3. Parses `Fixes:` trailers from commit messages to find fixer relationships
4. Compares 'refsets' for each fixer, checks whether it contains all the refs that contain the commit it fixes
5. Reports violations where a fix is missing from a ref that has the original commit

### Usage

```
git-missing-fixes [OPTIONS] [REFS]...
```

#### Options

| Flag | Description | Default |
|------|-------------|---------|
| `-d, --days <days>` | Only consider refs/commits newer than this many days | `720` |
| `--git-dir <dir>` | Alternative git directory to use | `.` |
| `--prefix-refs <prefix>` | Prefix to prepend to all ref patterns | *(none)* |

#### Arguments

| Argument | Description |
|----------|-------------|
| `REFS` | Ref glob patterns to analyze (e.g., `stable/*`, `release-*`) |

### Examples

Check all commits reachable from `stable/\*` and `main`:

```bash
git-missing-fixes stable/\* main
```

Check only refs newer than 30 days, with a custom prefix:

```bash
git-missing-fixes --days 30 --prefix-refs "origin/" stable/\*
```

Check a specific remote branch pattern:

```bash
git-missing-fixes --git-dir /path/to/repo.git 'v1.*/release'
```

### Output

The tool prints each fix relationship and reports violations:

```
- "fix: resolve null pointer" fixed by "fix: handle edge case"
- "fix: correct overflow" fixed by "fix: clamp values"
  VIOLATION: refset(fix: clamp values) does not contain refset(fix: correct overflow)
    missing in fix: clamp values: stable/v1.2, release-1.2.0

2 violation(s) found
```

If no violations are found:

```
  All fixers satisfy refset(fixer) ⊇ refset(commit)
```
