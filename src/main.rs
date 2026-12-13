use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};

const VERSION: &str = "0.2.0";
const HEADER_PREFIX: &str = "# Managed by repo - ";
const HEADER: &str = "# Managed by repo - https://github.com/contagxt/repo_cli";

#[derive(Debug, Clone)]
struct AppError {
    message: String,
    code: i32,
}

type CliResult<T> = Result<T, AppError>;

fn die<T>(message: impl Into<String>) -> CliResult<T> {
    Err(AppError {
        message: message.into(),
        code: 1,
    })
}

fn usage<T>(message: impl Into<String>) -> CliResult<T> {
    Err(AppError {
        message: message.into(),
        code: 2,
    })
}

#[derive(Debug)]
enum Action {
    Help,
    Version,
    Get(GetArgs),
}

#[derive(Debug, Default)]
struct GetArgs {
    positionals: Vec<String>,
    local: String,
    symlinks: Vec<String>,
    manifest: String,
    update: bool,
    recursive: bool,
    force: bool,
    verbose: bool,
}

fn help_text() -> &'static str {
    r#"repo 0.2.0 - reference external repos and directories via .repo manifests

Usage:
  repo get <remote> [-l <path>] [-s <path>]... [-u] [-m <file.repo>]
  repo get <file.repo> [<file.repo>...] [-u] [-R]
  repo get [-u] [-R]
  repo help | version

The first argument decides the mode: a .repo file replays manifests, anything
else is the git remote to reference. The checkout goes to the shared cache
unless -l <path> is given; -l is the checkout directory itself (use -l ./<repo>,
not -l .). -m <file.repo> sets the manifest path. With no file arguments,
'get' restores every .repo in this directory.

Commands:
  get        Clone/link a repo and write <name>.repo, or replay manifests
  help       Show this help
  version    Show the version

Options for 'get':
  -l, --local <path>      Checkout directory (default: shared cache)
  -s, --symlink <path>    Create a symlink at this path (repeatable)
  -u, --update            Fast-forward existing checkouts (stored in the .repo)
  -m, --manifest <file>   Manifest path, ending in .repo (default: ./<repo>.repo)
  -R, --recursive         Replay .repo files in subdirectories too
  -f, --force             Replace existing non-symlink files at symlink paths

Global options:
  -v, --verbose           Print debug output
  -V, --version           Show the version
  -h, --help              Show this help

Environment:
  REPO_CACHE_ROOT         Shared checkout cache (default: ~/.contagxt/repos)
  REPO_VERBOSE=1          Same as -v
"#
}

fn has_value(args: &[String], index: usize) -> bool {
    match args.get(index + 1) {
        Some(value) => !value.is_empty() && !value.starts_with('-'),
        None => false,
    }
}

fn parse_args() -> CliResult<Action> {
    let mut verbose = env::var("REPO_VERBOSE").map(|v| v == "1").unwrap_or(false);
    let mut cleaned = Vec::new();
    for arg in env::args().skip(1) {
        if arg == "-v" || arg == "--verbose" {
            verbose = true;
        } else {
            cleaned.push(arg);
        }
    }

    let first = match cleaned.first() {
        Some(value) => value.as_str(),
        None => return Ok(Action::Help),
    };
    match first {
        "help" | "-h" | "--help" => Ok(Action::Help),
        "version" | "-V" | "--version" => Ok(Action::Version),
        "get" => Ok(Action::Get(parse_get(&cleaned[1..], verbose)?)),
        other => usage(format!("unknown command '{}'", other)),
    }
}

fn parse_get(args: &[String], verbose: bool) -> CliResult<GetArgs> {
    let mut options = GetArgs {
        verbose,
        ..GetArgs::default()
    };
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "-h" | "--help" => return Err(AppError { message: String::new(), code: 3 }),
            "-l" | "--local" => {
                if !has_value(args, index) {
                    return usage(format!("{} requires a checkout path", arg));
                }
                options.local = args[index + 1].clone();
                if options.local == "." || options.local == ".." {
                    return usage(format!(
                        "{} requires a concrete path such as ./<repo>, not '{}'",
                        arg, options.local
                    ));
                }
                index += 2;
            }
            "-s" | "--symlink" => {
                if !has_value(args, index) {
                    return usage(format!("{} requires a symlink path", arg));
                }
                options.symlinks.push(args[index + 1].clone());
                index += 2;
            }
            "-m" | "--manifest" => {
                if !has_value(args, index) {
                    return usage(format!("{} requires a .repo file path", arg));
                }
                options.manifest = args[index + 1].clone();
                if !options.manifest.ends_with(".repo") {
                    return usage(format!("{} requires a path ending in .repo", arg));
                }
                index += 2;
            }
            "-u" | "--update" => {
                options.update = true;
                index += 1;
            }
            "-R" | "--recursive" => {
                options.recursive = true;
                index += 1;
            }
            "-f" | "--force" => {
                options.force = true;
                index += 1;
            }
            "--" => {
                options.positionals.extend_from_slice(&args[index + 1..]);
                break;
            }
            other if other.starts_with('-') => return usage(format!("unknown option '{}'", other)),
            other => {
                options.positionals.push(other.to_string());
                index += 1;
            }
        }
    }
    Ok(options)
}

#[derive(Debug, Clone)]
struct ParsedRemote {
    url: String,
    rev: String,
    subpath: String,
}

fn canonical_remote(input: &str) -> String {
    if let Some(rest) = input.strip_prefix("ssh://git@github-") {
        if let Some(slash) = rest.find('/') {
            return format!("git@github.com:{}", &rest[slash + 1..]);
        }
    }
    if let Some(rest) = input.strip_prefix("git@github-") {
        if let Some(colon) = rest.find(':') {
            return format!("git@github.com:{}", &rest[colon + 1..]);
        }
    }
    if let Some(rest) = input.strip_prefix("github-") {
        if let Some(colon) = rest.find(':') {
            return format!("git@github.com:{}", &rest[colon + 1..]);
        }
    }
    input.to_string()
}

fn is_git_url(value: &str) -> bool {
    if value.starts_with("http://")
        || value.starts_with("https://")
        || value.starts_with("ssh://")
        || value.starts_with("git://")
        || value.starts_with("file://")
    {
        return true;
    }
    if value.starts_with('-') {
        return false;
    }
    if let Some(at) = value.find('@') {
        if value.find(':').map(|c| c > at).unwrap_or(false) {
            return true;
        }
    }
    value.ends_with(".git") || value.contains(".git/") || value.contains(".git@")
}

fn parse_remote(input: &str) -> CliResult<ParsedRemote> {
    let at_index = input.find(".git@");
    let slash_index = input.find(".git/");
    let at = at_index.map(|i| &input[..i]).unwrap_or(input);
    let slash = slash_index.map(|i| &input[..i]).unwrap_or(input);
    let mut url = input.to_string();
    let mut rev = String::new();
    let mut subpath = String::new();

    if at != input && (slash == input || at.len() <= slash.len()) {
        url = format!("{}.git", at);
        let rest = &input[url.len() + 1..];
        if let Some(separator) = rest.find('/') {
            rev = rest[..separator].to_string();
            subpath = rest[separator + 1..].to_string();
        } else {
            rev = rest.to_string();
        }
    } else if slash != input {
        url = format!("{}.git", slash);
        subpath = input[url.len() + 1..].to_string();
    }

    while subpath.ends_with('/') {
        subpath.pop();
    }
    Ok(ParsedRemote { url, rev, subpath })
}

fn load_remote(remote: &str) -> CliResult<ParsedRemote> {
    let canonical = canonical_remote(remote);
    if !is_git_url(&canonical) {
        return usage(format!(
            "invalid remote '{}' (expected a git URL such as https://host/user/repo.git)",
            remote
        ));
    }
    let parsed = parse_remote(&canonical)?;
    if parsed.rev.is_empty() && (canonical.ends_with(".git@") || canonical.contains(".git@/")) {
        return die(format!("empty revision after '@' in remote '{}'", remote));
    }
    if parsed.subpath.split('/').any(|part| part == "..") {
        return die("sub path must not contain '..'");
    }
    Ok(parsed)
}

fn repo_name(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    let after_slash = trimmed.rsplit('/').next().unwrap_or(trimmed);
    let after_colon = after_slash.rsplit(':').next().unwrap_or(after_slash);
    after_colon.strip_suffix(".git").unwrap_or(after_colon).to_string()
}

fn is_commit_sha(value: &str) -> bool {
    (7..=40).contains(&value.len()) && value.chars().all(|c| c.is_ascii_hexdigit())
}

fn home_dir() -> CliResult<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or_else(|| AppError { message: "HOME is not set".into(), code: 1 })
}

fn repos_root() -> CliResult<PathBuf> {
    if let Ok(root) = env::var("REPO_CACHE_ROOT") {
        if !root.is_empty() {
            return Ok(PathBuf::from(root));
        }
    }
    Ok(home_dir()?.join(".contagxt").join("repos"))
}

fn global_checkout_dir(url: &str) -> CliResult<PathBuf> {
    let mut path = match url.find("://") {
        Some(index) => &url[index + 3..],
        None => url,
    };
    let first = path.split('/').next().unwrap_or("");
    if first.contains('@') {
        path = &path[path.find('@').unwrap() + 1..];
    }
    path = path.trim_end_matches('/');
    if let Some(stripped) = path.strip_suffix(".git") {
        path = stripped;
    }
    let normalized = path.replace(':', "/").trim_start_matches('/').to_string();
    if normalized.is_empty() || normalized.split('/').any(|part| part == "..") {
        return die(format!("cannot derive a safe cache path from remote '{}'", url));
    }
    Ok(repos_root()?.join(normalized))
}

fn expand_path(input: &str) -> CliResult<String> {
    let home = home_dir()?.to_string_lossy().into_owned();
    let mut source = input.to_string();
    if source == "~" {
        return Ok(home);
    }
    if let Some(rest) = source.strip_prefix("~/") {
        source = format!("{}/{}", home.trim_end_matches('/'), rest);
    }

    let bytes = source.as_bytes();
    let mut output = String::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'$' {
            let ch = source[index..].chars().next().unwrap();
            output.push(ch);
            index += ch.len_utf8();
            continue;
        }
        index += 1;
        let (name, consumed) = if bytes.get(index) == Some(&b'{') {
            let start = index + 1;
            let end = source[start..]
                .find('}')
                .ok_or_else(|| AppError { message: format!("unterminated variable in '{}'", input), code: 1 })?
                + start;
            (&source[start..end], end + 1 - index)
        } else {
            let start = index;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            (&source[start..index], index - start)
        };
        if name.is_empty() {
            return die(format!("invalid variable in path '{}'", input));
        }
        let value = env::var(name)
            .map_err(|_| AppError { message: format!("environment variable ${} is not set (in path '{}')", name, input), code: 1 })?;
        output.push_str(&value);
        index += consumed;
    }
    Ok(output)
}

fn resolve_path(base: &Path, token: &str) -> CliResult<PathBuf> {
    let expanded = expand_path(token)?;
    let path = PathBuf::from(&expanded);
    Ok(if path.is_absolute() { path } else { base.join(path) })
}

fn record_path(path: &Path) -> String {
    let value = path.to_string_lossy().into_owned();
    if let Ok(home) = home_dir() {
        let home_value = home.to_string_lossy().into_owned();
        if value == home_value {
            return "~".to_string();
        }
        if let Some(rest) = value.strip_prefix(&format!("{}/", home_value.trim_end_matches('/'))) {
            return format!("~/{}", rest);
        }
    }
    value
}

fn manifest_path(path: &Path, manifest_dir: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(manifest_dir) {
        let value = rel.to_string_lossy().replace('\\', "/");
        if !value.is_empty() {
            return value;
        }
    }
    record_path(path)
}

fn run_git(args: &[&str], verbose: bool) -> std::io::Result<std::process::Output> {
    if verbose {
        eprintln!("[debug] git {}", args.join(" "));
    }
    ProcessCommand::new("git")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
}

fn git_output(args: &[&str], verbose: bool) -> CliResult<String> {
    let output = run_git(args, verbose).map_err(|e| AppError { message: format!("failed to run git: {}", e), code: 1 })?;
    if !output.status.success() {
        return die(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn checkout_remotes(dir: &Path, verbose: bool) -> CliResult<Vec<String>> {
    let names = match run_git(&["-C", &dir.to_string_lossy(), "remote"], verbose) {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>(),
        _ => return Ok(Vec::new()),
    };
    let mut urls = Vec::new();
    for name in names {
        if let Ok(output) = run_git(
            &["-C", &dir.to_string_lossy(), "remote", "get-url", &name],
            verbose,
        ) {
            if output.status.success() {
                let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !url.is_empty() {
                    urls.push(url);
                }
            }
        }
    }
    Ok(urls)
}

fn ensure_checkout(
    remote: &ParsedRemote,
    checkout: &Path,
    update: bool,
    verbose: bool,
) -> CliResult<()> {
    let git_marker = checkout.join(".git");
    if git_marker.exists() {
        let expected = canonical_remote(&remote.url).trim_end_matches('/').to_string();
        let remotes = checkout_remotes(checkout, verbose)?;
        if !remotes.iter().any(|value| {
            canonical_remote(value).trim_end_matches('/') == expected.as_str()
        }) {
            return die(format!(
                "'{}' is already a checkout of a different remote ({}); expected {}",
                checkout.display(),
                if remotes.is_empty() { "unknown".to_string() } else { remotes.join(", ") },
                remote.url
            ));
        }
        if update && !remote.rev.is_empty() && is_commit_sha(&remote.rev) {
            eprintln!("Skipping update of {} (pinned to a fixed revision)", checkout.display());
        } else if update {
            eprintln!("Updating {}", checkout.display());
            let output = run_git(
                &["-C", &checkout.to_string_lossy(), "pull", "--ff-only", "--quiet"],
                verbose,
            )
            .map_err(|e| AppError { message: e.to_string(), code: 1 })?;
            if !output.status.success() {
                eprintln!(
                    "warning: could not fast-forward {}; leaving it as is",
                    checkout.display()
                );
            }
        }
        return Ok(());
    }

    if checkout.exists() {
        let empty = fs::read_dir(checkout)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(false);
        if !empty {
            return die(format!("'{}' already exists and is not a git checkout", checkout.display()));
        }
    }
    if let Some(parent) = checkout.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError { message: e.to_string(), code: 1 })?;
    }
    eprintln!(
        "Cloning {}{} into {}",
        remote.url,
        if remote.rev.is_empty() { String::new() } else { format!(" ({})", remote.rev) },
        checkout.display()
    );
    let dir = checkout.to_string_lossy().into_owned();
    if !remote.rev.is_empty() && is_commit_sha(&remote.rev) {
        git_output(&["clone", "--", &remote.url, &dir], verbose)?;
        git_output(
            &["-C", &dir, "-c", "advice.detachedHead=false", "checkout", "--quiet", &remote.rev],
            verbose,
        )?;
    } else if !remote.rev.is_empty() {
        git_output(&["clone", "--branch", &remote.rev, "--", &remote.url, &dir], verbose)?;
    } else {
        git_output(&["clone", "--", &remote.url, &dir], verbose)?;
    }
    Ok(())
}

fn checkout_target(checkout: &Path, remote: &ParsedRemote) -> CliResult<PathBuf> {
    let absolute = fs::canonicalize(checkout)
        .map_err(|_| AppError { message: format!("cannot resolve {}", checkout.display()), code: 1 })?;
    if remote.subpath.is_empty() {
        return Ok(absolute);
    }
    let target = absolute.join(&remote.subpath);
    if !target.exists() {
        return die(format!(
            "sub path '{}' does not exist in {}",
            remote.subpath, remote.url
        ));
    }
    Ok(target)
}

fn gitignore_add(path: &Path, verbose: bool) -> CliResult<()> {
    let dir = match path.parent() {
        Some(value) => value,
        None => return Ok(()),
    };
    let name = match path.file_name() {
        Some(value) => value.to_string_lossy().into_owned(),
        None => return Ok(()),
    };
    let inside = match run_git(&["-C", &dir.to_string_lossy(), "rev-parse", "--is-inside-work-tree"], verbose) {
        Ok(output) => output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "true",
        Err(_) => false,
    };
    if !inside {
        if verbose {
            eprintln!("[debug] {} is not in a git work tree; not touching .gitignore", dir.display());
        }
        return Ok(());
    }
    let file = dir.join(".gitignore");
    if let Ok(content) = fs::read_to_string(&file) {
        let candidates = [name.as_str(), &format!("{}/", name), &format!("/{}", name), &format!("/{}/", name)];
        if content.lines().any(|line| candidates.contains(&line)) {
            return Ok(());
        }
    }
    if let Ok(output) = run_git(&["-C", &dir.to_string_lossy(), "check-ignore", "-q", "--", &name], verbose) {
        if output.status.success() {
            return Ok(());
        }
    }
    let mut prefix = String::new();
    if let Ok(content) = fs::read_to_string(&file) {
        if !content.is_empty() && !content.ends_with('\n') {
            prefix.push('\n');
        }
    }
    let mut handle = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .map_err(|e| AppError { message: e.to_string(), code: 1 })?;
    handle
        .write_all(format!("{}/{}\n", prefix, name).as_bytes())
        .map_err(|e| AppError { message: e.to_string(), code: 1 })?;
    eprintln!("Added /{} to {}", name, file.display());
    Ok(())
}

#[cfg(unix)]
fn create_symlink(link: &Path, target: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn create_symlink(link: &Path, target: &Path) -> std::io::Result<()> {
    if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

fn remove_path(path: &Path) -> std::io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn make_link(link: &Path, target: &Path, force: bool, verbose: bool) -> CliResult<()> {
    if let Ok(metadata) = fs::symlink_metadata(link) {
        if metadata.file_type().is_symlink() {
            if fs::read_link(link).map(|value| value == target).unwrap_or(false) {
                eprintln!("Up to date: {} -> {}", link.display(), target.display());
                return gitignore_add(link, verbose);
            }
            remove_path(link).map_err(|e| AppError { message: e.to_string(), code: 1 })?;
        } else if force {
            eprintln!("replacing existing '{}' (--force)", link.display());
            remove_path(link).map_err(|e| AppError { message: e.to_string(), code: 1 })?;
        } else {
            return die(format!("'{}' already exists and is not a symlink; move it away or re-run with --force", link.display()));
        }
    }
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError { message: e.to_string(), code: 1 })?;
    }
    create_symlink(link, target).map_err(|e| {
        AppError {
            message: format!("cannot create symlink {} ({}); on Windows enable Developer Mode or run as Administrator", link.display(), e),
            code: 1,
        }
    })?;
    eprintln!("Linked {} -> {}", link.display(), target.display());
    gitignore_add(link, verbose)
}

#[derive(Debug, Default)]
struct Manifest {
    remote: String,
    local: String,
    symlinks: Vec<String>,
    update: bool,
}

fn read_manifest(file: &Path) -> CliResult<Manifest> {
    let content = fs::read_to_string(file)
        .map_err(|_| AppError { message: format!("manifest '{}' does not exist", file.display()), code: 1 })?;
    let mut manifest = Manifest::default();
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(separator) = line.find(':') else { continue };
        let key = &line[..separator];
        let value = line[separator + 1..].trim();
        match key {
            "remote" => manifest.remote = value.to_string(),
            "local" => {
                if value == ":auto" || value == ":global" {
                    return die(format!("'{}' is no longer supported for 'local'", value));
                }
                manifest.local = value.to_string();
            }
            "symlink" => {
                if value == ":auto" || value == ":global" {
                    return die(format!("'{}' is no longer supported for 'symlink'", value));
                }
                if !value.is_empty() {
                    manifest.symlinks.push(value.to_string());
                }
            }
            "flags" => {
                for flag in value.split_whitespace() {
                    match flag {
                        "update" => manifest.update = true,
                        "global" => return die("'flags: global' is no longer supported; omit 'local' for the shared cache"),
                        _ => eprintln!("warning: unknown flag '{}'", flag),
                    }
                }
            }
            _ => eprintln!("warning: ignoring unknown key '{}'", key),
        }
    }
    if manifest.remote.is_empty() {
        return die(format!("manifest '{}' has no remote", file.display()));
    }
    Ok(manifest)
}

fn write_manifest(
    file: &Path,
    remote: &str,
    local: &str,
    symlinks: &[String],
    update: bool,
) -> CliResult<()> {
    let mut header = HEADER.to_string();
    if let Ok(existing) = fs::read_to_string(file) {
        for line in existing.lines() {
            if line.starts_with('#') && !line.starts_with(HEADER_PREFIX) {
                header.push('\n');
                header.push_str(line);
            }
        }
    }
    let mut lines = vec![header, String::new(), format!("remote: {}", canonical_remote(remote))];
    if !local.is_empty() {
        lines.push(format!("local: {}", local));
    }
    for link in symlinks {
        lines.push(format!("symlink: {}", link));
    }
    if update {
        lines.push("flags: update".to_string());
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError { message: e.to_string(), code: 1 })?;
    }
    fs::write(file, format!("{}\n", lines.join("\n")))
        .map_err(|e| AppError { message: e.to_string(), code: 1 })?;
    eprintln!("Wrote {}", file.display());
    Ok(())
}

fn refresh_header(file: &Path) -> CliResult<()> {
    let Ok(content) = fs::read_to_string(file) else { return Ok(()) };
    let updated = content
        .lines()
        .map(|line| if line.starts_with(HEADER_PREFIX) { HEADER } else { line })
        .collect::<Vec<_>>()
        .join("\n");
    if updated != content.trim_end_matches('\n') {
        fs::write(file, format!("{}\n", updated))
            .map_err(|e| AppError { message: e.to_string(), code: 1 })?;
    }
    Ok(())
}

fn find_refs(base: &Path, recursive: bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if !recursive {
        if let Ok(entries) = fs::read_dir(base) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file()
                    && path.extension().map(|v| v == "repo").unwrap_or(false)
                {
                    found.push(path);
                }
            }
        }
        found.sort();
        return found;
    }
    fn walk(dir: &Path, root: bool, found: &mut Vec<PathBuf>) {
        if !root && dir.join(".git").exists() {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" {
                continue;
            }
            if path.is_dir() {
                walk(&path, false, found);
            } else if path.extension().map(|v| v == "repo").unwrap_or(false) {
                found.push(path);
            }
        }
    }
    walk(base, true, &mut found);
    found.sort();
    found
}

fn resolve_checkout(local: &str, remote: &ParsedRemote, base: &Path) -> CliResult<(PathBuf, bool)> {
    if local.is_empty() {
        return Ok((global_checkout_dir(&remote.url)?, true));
    }
    let path = resolve_path(base, local)?;
    if path == base || (path.parent() == Some(path.as_path())) {
        return die(format!("checkout path '{}' must be a concrete directory such as './<repo>'", local));
    }
    Ok((path, false))
}

fn apply_remote(
    manifest: &Manifest,
    base: &Path,
    update: bool,
    force: bool,
    verbose: bool,
) -> CliResult<()> {
    let remote = load_remote(&manifest.remote)?;
    let (checkout, global) = resolve_checkout(&manifest.local, &remote, base)?;
    ensure_checkout(&remote, &checkout, update, verbose)?;
    let target = checkout_target(&checkout, &remote)?;

    let mut seen: Vec<String> = Vec::new();
    for token in &manifest.symlinks {
        let normalized = PathBuf::from(token)
            .to_string_lossy()
            .replace('\\', "/");
        if seen.contains(&normalized) {
            return usage(format!("duplicate symlink path '{}'", normalized));
        }
        seen.push(normalized);
        let link = resolve_path(base, token)?;
        make_link(&link, &target, force, verbose)?;
    }

    if !global && checkout != base {
        gitignore_add(&checkout, verbose)?;
    }
    if !remote.subpath.is_empty() && manifest.symlinks.is_empty() {
        eprintln!(
            "warning: no symlink requested; '{}' is only reachable inside {} (add -s)",
            remote.subpath,
            checkout.display()
        );
    }
    Ok(())
}

fn replay_manifest(file: &Path, update_override: bool, force: bool, verbose: bool) -> CliResult<()> {
    let manifest = read_manifest(file)?;
    let base = file.parent().unwrap_or(Path::new(".")).to_path_buf();
    let update = update_override || manifest.update;
    apply_remote(&manifest, &base, update, force, verbose)?;
    refresh_header(file)
}

fn add_remote(args: &GetArgs, remote_value: &str) -> CliResult<()> {
    let remote = canonical_remote(remote_value);
    let parsed = load_remote(&remote)?;
    let base = env::current_dir().map_err(|e| AppError { message: e.to_string(), code: 1 })?;
    let default_name = repo_name(&parsed.url);
    if default_name.is_empty() || default_name == "." || default_name == ".." {
        return usage(format!("cannot derive a manifest file from '{}'", remote));
    }
    let file = if args.manifest.is_empty() {
        PathBuf::from(format!("{}.repo", default_name))
    } else {
        PathBuf::from(&args.manifest)
    };
    if file.exists() && read_manifest(&file)?.remote != remote {
        return die(format!(
            "{} already describes a different reference; pick another file with -m",
            file.display()
        ));
    }
    let (checkout, global) = resolve_checkout(&args.local, &parsed, &base)?;
    let manifest_dir = file.parent().unwrap_or(Path::new("."));
    let manifest_base = if manifest_dir.is_absolute() {
        manifest_dir.to_path_buf()
    } else {
        base.join(manifest_dir)
    };
    let recorded = if global {
        String::new()
    } else {
        manifest_path(&checkout, &manifest_base)
    };

    let manifest = Manifest {
        remote: remote.clone(),
        local: recorded.clone(),
        symlinks: args.symlinks.clone(),
        update: args.update,
    };
    apply_remote(&manifest, &base, args.update, args.force, args.verbose)?;
    write_manifest(&file, &remote, &recorded, &args.symlinks, args.update)
}

fn get_command(args: GetArgs) -> CliResult<i32> {
    let add_options = !args.local.is_empty()
        || !args.symlinks.is_empty()
        || !args.manifest.is_empty();

    if let Some(first) = args.positionals.first() {
        if first.ends_with(".repo") {
            if add_options {
                return usage("replaying manifests cannot be combined with -l/-s/-m");
            }
            let mut failed = false;
            for file in &args.positionals {
                if !file.ends_with(".repo") {
                    return usage(format!("expected a .repo file, got '{}'", file));
                }
                if let Err(error) = replay_manifest(Path::new(file), args.update, args.force, args.verbose) {
                    if !error.message.is_empty() {
                        eprintln!("repo: error: {}", error.message);
                    }
                    failed = true;
                }
            }
            return Ok(if failed { 1 } else { 0 });
        }
    }

    if args.positionals.is_empty() {
        if add_options {
            return usage("'get' needs a <remote> or a .repo file");
        }
        let base = env::current_dir().map_err(|e| AppError { message: e.to_string(), code: 1 })?;
        let files = find_refs(&base, args.recursive);
        if files.is_empty() {
            eprintln!("No .repo files found in this directory{}", if args.recursive { " or below" } else { "" });
            return Ok(0);
        }
        let mut failed = 0;
        for file in &files {
            eprintln!("==> {}", file.display());
            if let Err(error) = replay_manifest(file, args.update, args.force, args.verbose) {
                if !error.message.is_empty() {
                    eprintln!("repo: error: {}", error.message);
                }
                failed += 1;
            }
        }
        if failed > 0 {
            eprintln!("{} of {} manifest(s) failed", failed, files.len());
            return Ok(1);
        }
        eprintln!("Processed {} manifest(s)", files.len());
        return Ok(0);
    }

    if args.positionals.len() > 1 {
        return usage("'get' accepts one <remote> or a list of .repo files");
    }
    if args.recursive {
        return usage("-R/--recursive only applies when replaying manifests");
    }
    add_remote(&args, &args.positionals[0])?;
    Ok(0)
}

fn main() {
    let code = match parse_args() {
        Ok(Action::Help) => {
            print!("{}", help_text());
            0
        }
        Ok(Action::Version) => {
            println!("repo {}", VERSION);
            0
        }
        Ok(Action::Get(args)) => match get_command(args) {
            Ok(code) => code,
            Err(error) => {
                if !error.message.is_empty() {
                    eprintln!("repo: error: {}", error.message);
                }
                if error.code == 2 {
                    eprintln!("Run 'repo help' for usage.");
                }
                error.code
            }
        },
        Err(error) => {
            if error.code == 3 {
                print!("{}", help_text());
                0
            } else {
                if !error.message.is_empty() {
                    eprintln!("repo: error: {}", error.message);
                }
                error.code
            }
        }
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalizes_github_ssh_aliases() {
        assert_eq!(
            canonical_remote("git@github-chitootoo:chitootoo/agentxagent.git"),
            "git@github.com:chitootoo/agentxagent.git"
        );
        assert_eq!(
            canonical_remote("git@github-truthgravity:contagxt/repo_cli.git@v1/sub"),
            "git@github.com:contagxt/repo_cli.git@v1/sub"
        );
        assert_eq!(
            canonical_remote("ssh://git@github-truthgravity/contagxt/repo_cli.git"),
            "git@github.com:contagxt/repo_cli.git"
        );
        assert_eq!(
            canonical_remote("https://github.com/contagxt/repo_cli.git"),
            "https://github.com/contagxt/repo_cli.git"
        );
    }

    #[test]
    fn parses_remote_parts() {
        let parsed = parse_remote("https://github.com/o/r.git@v1.2.0/packages/ui").unwrap();
        assert_eq!(parsed.url, "https://github.com/o/r.git");
        assert_eq!(parsed.rev, "v1.2.0");
        assert_eq!(parsed.subpath, "packages/ui");
    }

    #[test]
    fn derives_repo_names() {
        assert_eq!(repo_name("https://github.com/u/r.git/"), "r");
        assert_eq!(repo_name("git@github.com:u/r.git"), "r");
    }
}
