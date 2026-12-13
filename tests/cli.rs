use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    root: PathBuf,
    work: PathBuf,
    env: Vec<(String, String)>,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "repo-rs-{}-{}-{}",
            name,
            std::process::id(),
            nanos + seq as u128
        ));
        let work = root.join("work");
        let home = root.join("home");
        let cache = root.join("cache");
        fs::create_dir_all(&work).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&cache).unwrap();

        let gitconfig = home.join(".gitconfig");
        fs::write(
            &gitconfig,
            "[user]\n  name = repo tests\n  email = tests@example.invalid\n\
             [init]\n  defaultBranch = main\n\
             [protocol \"file\"]\n  allow = always\n\
             [advice]\n  detachedHead = false\n",
        )
        .unwrap();

        let env = vec![
            ("HOME".into(), home.to_string_lossy().into_owned()),
            ("USERPROFILE".into(), home.to_string_lossy().into_owned()),
            ("REPO_CACHE_ROOT".into(), cache.to_string_lossy().into_owned()),
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_CONFIG_GLOBAL".into(), gitconfig.to_string_lossy().into_owned()),
        ];
        Self { root, work, env }
    }

    fn repo(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_repo"))
            .args(args)
            .current_dir(&self.work)
            .envs(self.env.iter().cloned())
            .output()
            .unwrap()
    }

    fn git(&self, args: &[&str], cwd: &Path) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(cwd)
            .envs(self.env.iter().cloned())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn make_remote(&self, name: &str) -> (PathBuf, String) {
        let dir = self.root.join("remotes").join(format!("{}.git", name));
        fs::create_dir_all(dir.join("packages/core")).unwrap();
        fs::write(dir.join("README.md"), "content\n").unwrap();
        fs::write(dir.join("packages/core/index.txt"), "core\n").unwrap();
        self.git(&["init", "-q"], &dir);
        self.git(&["add", "-A"], &dir);
        self.git(&["commit", "-qm", "init"], &dir);
        let url = file_url(&dir);
        (dir, url)
    }

    fn stdout(&self, output: &Output) -> String {
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn stderr(&self, output: &Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn file_url(path: &Path) -> String {
    let value = path.to_string_lossy().replace('\\', "/");
    if value.starts_with('/') {
        format!("file://{}", value)
    } else {
        format!("file:///{}", value)
    }
}

fn success(output: &Output) {
    assert!(
        output.status.success(),
        "command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn help_version_and_no_arguments() {
    let fixture = Fixture::new("help");
    let help = fixture.repo(&["--help"]);
    success(&help);
    assert!(fixture.stdout(&help).contains("Usage:"));
    assert!(fixture.stdout(&help).contains("repo get <remote>"));

    let version = fixture.repo(&["version"]);
    success(&version);
    assert_eq!(fixture.stdout(&version).trim(), "repo 0.2.0");

    let empty = fixture.repo(&[]);
    success(&empty);
    assert!(fixture.stdout(&empty).contains("Usage:"));
}

#[test]
fn adds_remote_to_shared_cache_and_writes_manifest() {
    let fixture = Fixture::new("cache");
    let (_, url) = fixture.make_remote("tools");

    let added = fixture.repo(&["get", &url]);
    success(&added);

    let manifest = fixture.work.join("tools.repo");
    let text = fs::read_to_string(&manifest).unwrap();
    assert!(text.contains(&format!("remote: {}", url)));
    assert!(!text.contains("local:"));
    assert!(text.starts_with("# Managed by repo - "));

    let replay = fixture.repo(&["get", "tools.repo"]);
    success(&replay);
    assert!(fixture.stderr(&replay).contains("manifest(s)") == false);
}

#[test]
fn checks_out_to_explicit_path_and_creates_multiple_symlinks() {
    let fixture = Fixture::new("links");
    let (_, url) = fixture.make_remote("skills");

    let output = fixture.repo(&[
        "get", &url, "-l", "./skills", "-s", "./a", "-s", "./b",
    ]);
    success(&output);

    assert!(fixture.work.join("skills/.git").exists());
    let expected = fs::canonicalize(fixture.work.join("skills")).unwrap();
    assert_eq!(fs::canonicalize(fixture.work.join("a")).unwrap(), expected);
    assert_eq!(fs::canonicalize(fixture.work.join("b")).unwrap(), expected);

    let text = fs::read_to_string(fixture.work.join("skills.repo")).unwrap();
    assert!(text.contains("symlink: ./a"));
    assert!(text.contains("symlink: ./b"));
}

#[test]
fn replays_all_and_recursive_manifests() {
    let fixture = Fixture::new("recursive");
    let (_, first) = fixture.make_remote("top");
    let (_, second) = fixture.make_remote("nested");

    success(&fixture.repo(&["get", &first, "-m", "./top.repo"]));
    fs::create_dir_all(fixture.work.join("sub")).unwrap();
    success(&fixture.repo(&["get", &second, "-m", "./sub/nested.repo"]));

    let normal = fixture.repo(&["get"]);
    success(&normal);
    assert!(fixture.stderr(&normal).contains("Processed 1 manifest(s)"));

    let recursive = fixture.repo(&["get", "-R"]);
    success(&recursive);
    assert!(fixture.stderr(&recursive).contains("Processed 2 manifest(s)"));
}

#[test]
fn update_fast_forwards_existing_checkout() {
    let fixture = Fixture::new("update");
    let (remote, url) = fixture.make_remote("updated");

    success(&fixture.repo(&["get", &url, "-l", "./updated", "-u"]));
    fs::write(remote.join("new.txt"), "fresh\n").unwrap();
    fixture.git(&["add", "-A"], &remote);
    fixture.git(&["commit", "-qm", "update"], &remote);

    let replay = fixture.repo(&["get", "updated.repo"]);
    success(&replay);
    assert_eq!(
        fs::read_to_string(fixture.work.join("updated/new.txt")).unwrap(),
        "fresh\n"
    );
}

#[test]
fn pins_commit_and_ignores_update() {
    let fixture = Fixture::new("pin");
    let (remote, url) = fixture.make_remote("pinned");
    let sha = fixture.git(&["rev-parse", "HEAD"], &remote);

    success(&fixture.repo(&[
        "get",
        &format!("{}@{}", url, sha),
        "-l",
        "./pinned",
        "-u",
    ]));
    let replay = fixture.repo(&["get", "pinned.repo"]);
    success(&replay);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"], &fixture.work.join("pinned")), sha);
}

#[test]
fn rejects_invalid_usage() {
    let fixture = Fixture::new("usage");
    let (_, url) = fixture.make_remote("usage");

    for args in [
        vec!["get", "-l", "./x"],
        vec!["get", "remote-a", "remote-b"],
        vec!["get", &url, "-l", "."],
        vec!["get", &url, "-m", "./x"],
        vec!["get", "a.repo", "*"],
    ] {
        let output = fixture.repo(&args);
        assert_eq!(output.status.code(), Some(2), "args: {:?}", args);
    }
}

#[test]
fn rejects_checkout_with_different_remote() {
    let fixture = Fixture::new("mismatch");
    let (_, first) = fixture.make_remote("first");
    let (_, second) = fixture.make_remote("second");

    success(&fixture.repo(&["get", &first, "-l", "./target"]));
    let output = fixture.repo(&["get", &second, "-l", "./target", "-m", "./other.repo"]);
    assert!(!output.status.success());
    assert!(fixture.stderr(&output).contains("different remote"));
    assert!(!fixture.work.join("other.repo").exists());
}

#[test]
fn rejects_manifest_without_remote() {
    let fixture = Fixture::new("no-remote");
    fs::write(
        fixture.work.join("bad.repo"),
        "local: ./source\nsymlink: ./linked\n",
    )
    .unwrap();

    let output = fixture.repo(&["get", "bad.repo"]);
    assert!(!output.status.success());
    assert!(fixture.stderr(&output).contains("has no remote"));
}
