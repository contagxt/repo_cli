import { addRepo } from "./add.js";
import { die, RepoError, usageError } from "./errors.js";
import { gitAvailable } from "./git.js";
import { createReporter, type Reporter, type Session } from "./io.js";
import { HOMEPAGE, VERSION } from "./manifest.js";
import { replayAll, replayRepo, reportError } from "./replay.js";

export interface RunOptions {
  env?: NodeJS.ProcessEnv;
  reporter?: Reporter;
}

interface GetOptions {
  local: string;
  symlinks: string[];
  update: boolean;
  recursive: boolean;
  manifest: string;
  positional: string[];
}

function hasValue(args: string[], index: number): boolean {
  const next = args[index + 1];
  return index + 1 < args.length && next !== undefined && next !== "" && !next.startsWith("-");
}

function helpText(): string {
  return `repo ${VERSION} - reference external repos and directories via .repo manifests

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
  -l, --local <path>      Checkout directory (default: shared cache).
  -s, --symlink <path>    Create a symlink at this path (repeatable)
  -u, --update            Fast-forward existing checkouts (stored in the .repo)
  -m, --manifest <file>   Manifest path, ending in .repo
                          (default: ./<repo>.repo in the current directory)
  -R, --recursive         Replay .repo files in subdirectories too
  -f, --force             Replace existing non-symlink files at symlink paths

Global options:
  -v, --verbose           Print debug output
  -V, --version           Show the version
  -h, --help              Show this help

.repo format (one 'key: value' per line; lines starting with '#' are comments):
  remote:  <url>[@<rev>][/<sub/path>]   required
  local:   <path>                       checkout path; absent = shared cache
  symlink: <path>                       repeatable
  flags:   update

  Relative paths are resolved from the directory containing the .repo file.
  Paths may use ~ and $VAR / \${VAR}; nothing else is expanded or executed.
  Paths under $HOME are written as ~/...; quote '$VAR' to keep it literal.

Environment:
  REPO_CACHE_ROOT      Shared checkout cache
                        (default: ~/.contagxt/repos)
  REPO_VERBOSE=1       Same as -v

Examples:
  repo get https://github.com/example/tools.git
  repo get https://github.com/example/tools.git -l ./tools -m ./config/tools.repo
  repo get https://github.com/anthropics/skills.git/skills/skill-creator \\
            -s .agents/skills/skill-creator -s .claude/skills/skill-creator
  repo get workspace.repo
  repo get -R

More: ${HOMEPAGE}
`;
}

function parseGet(args: string[], session: Session): GetOptions {
  const options: GetOptions = {
    local: "",
    symlinks: [],
    update: false,
    recursive: false,
    manifest: "",
    positional: [],
  };

  let index = 0;
  while (index < args.length) {
    const arg = args[index]!;
    switch (arg) {
      case "-l":
      case "--local":
        if (!hasValue(args, index)) usageError(`${arg} requires a checkout path`);
        options.local = args[index + 1]!;
        if (options.local === "." || options.local === "..") {
          usageError(`${arg} requires a concrete path such as ./<repo>, not '${options.local}'`);
        }
        index += 2;
        break;
      case "-s":
      case "--symlink":
        if (!hasValue(args, index)) usageError(`${arg} requires a symlink path`);
        options.symlinks.push(args[index + 1]!);
        index += 2;
        break;
      case "-m":
      case "--manifest":
        if (!hasValue(args, index)) usageError(`${arg} requires a .repo file path`);
        options.manifest = args[index + 1]!;
        if (!options.manifest.endsWith(".repo")) {
          usageError(`${arg} requires a path ending in .repo`);
        }
        index += 2;
        break;
      case "-u":
      case "--update":
        options.update = true;
        index += 1;
        break;
      case "-R":
      case "--recursive":
        options.recursive = true;
        index += 1;
        break;
      case "-f":
      case "--force":
        session.force = true;
        index += 1;
        break;
      case "--":
        options.positional.push(...args.slice(index + 1));
        index = args.length;
        break;
      default:
        if (arg.startsWith("-")) usageError(`unknown option '${arg}'`);
        options.positional.push(arg);
        index += 1;
    }
  }

  return options;
}

function cmdGet(args: string[], session: Session): number {
  const options = parseGet(args, session);
  const { positional, local } = options;
  const addOptions = local !== "" || options.symlinks.length > 0 || options.manifest !== "";

  if (positional.length > 0 && positional[0]!.endsWith(".repo")) {
    if (addOptions) {
      usageError("replaying manifests cannot be combined with -l/-s/-m");
    }
    let failed = false;
    for (const file of positional) {
      if (!file.endsWith(".repo")) usageError(`expected a .repo file, got '${file}'`);
      try {
        replayRepo(file, options.update, session);
      } catch (error) {
        reportError(session, error);
        failed = true;
      }
    }
    return failed ? 1 : 0;
  }

  if (positional.length === 0) {
    if (addOptions) {
      usageError("'get' needs a <remote> or a .repo file");
    }
    return replayAll(options.recursive, options.update, session);
  }

  if (positional.length > 1) {
    usageError("'get' accepts one <remote> or a list of .repo files");
  }
  if (options.recursive) {
    usageError("-R/--recursive only applies when replaying manifests");
  }

  addRepo(
    {
      remote: positional[0]!,
      local,
      symlinks: options.symlinks,
      update: options.update,
      ...(options.manifest !== "" ? { file: options.manifest } : {}),
    },
    session,
  );
  return 0;
}

function wantsHelp(args: string[]): boolean {
  for (const arg of args) {
    if (arg === "--") return false;
    if (arg === "-h" || arg === "--help") return true;
  }
  return false;
}

export function run(argv: string[], options: RunOptions = {}): number {
  const env = options.env ?? process.env;
  let verbose = env.REPO_VERBOSE === "1";

  const cleaned: string[] = [];
  for (const arg of argv) {
    if (arg === "-v" || arg === "--verbose") verbose = true;
    else cleaned.push(arg);
  }

  const reporter = options.reporter ?? createReporter(verbose);
  const session: Session = { env, reporter, force: false };

  try {
    if (cleaned.length === 0) {
      reporter.log(helpText());
      return 0;
    }

    const command = cleaned[0]!;
    const rest = cleaned.slice(1);

    if (command === "help" || command === "-h" || command === "--help") {
      reporter.log(helpText());
      return 0;
    }
    if (wantsHelp(rest) && command === "get") {
      reporter.log(helpText());
      return 0;
    }
    if (command === "version" || command === "-V" || command === "--version") {
      reporter.log(`repo ${VERSION}`);
      return 0;
    }
    if (!gitAvailable(session)) {
      die("git is required but was not found in PATH");
    }

    switch (command) {
      case "get":
        return cmdGet(rest, session);
      default:
        usageError(`unknown command '${command}'`);
    }
  } catch (error) {
    if (error instanceof RepoError) {
      if (error.message !== "") reporter.error(error.message);
      if (error.exitCode === 2) reporter.hint("Run 'repo help' for usage.");
      return error.exitCode;
    }
    const message = error instanceof Error ? error.message : String(error);
    reporter.error(message);
    if (env.DEBUG !== undefined && error instanceof Error && error.stack !== undefined) {
      reporter.hint(error.stack);
    }
    return 1;
  }
}
