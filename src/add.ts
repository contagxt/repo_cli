import { dirname, isAbsolute, relative, resolve, sep } from "node:path";
import { die, usageError } from "./errors.js";
import type { Session } from "./io.js";
import { readRepo, writeRepo } from "./manifest.js";
import { expandPath, homeDir, isFile, recordPath } from "./paths.js";
import { canonicalRemote, loadRemote, remoteName } from "./remote.js";
import { applyRepo } from "./replay.js";

export interface AddRepoOptions {
  /** Checkout directory; empty means the shared cache. */
  local: string;
  /** Git remote to reference. */
  remote: string;
  /** Symlink tokens; relative ones resolve from `baseDir`. */
  symlinks?: string[];
  update?: boolean;
  /** Manifest file path, ending in `.repo`. Defaults to `./<resource>.repo`. */
  file?: string;
  /** Directory relative tokens resolve from. Defaults to the process cwd. */
  baseDir?: string;
  /** Create checkouts/symlinks now. Defaults to true; set false to only record. */
  apply?: boolean;
}

export interface AddRepoResult {
  file: string;
  remote: string;
  local: string;
  symlinks: string[];
}

// Keep checkouts inside the manifest directory relocatable.
function manifestPath(path: string, baseDir: string, session: Session): string {
  const rel = relative(baseDir, path);
  if (rel !== "" && !isAbsolute(rel)) {
    return rel.split(sep).join("/");
  }
  return recordPath(path, homeDir(session.env));
}

// Single implementation of "record a reference" shared by the CLI and library
// callers, so both entry points can never drift apart.
export function addRepo(options: AddRepoOptions, session: Session): AddRepoResult {
  const baseDir = options.baseDir ?? process.cwd();
  const update = options.update ?? false;
  const remote = canonicalRemote(options.remote);
  const local = options.local;
  const symlinks = [...(options.symlinks ?? [])];

  if (remote === "") usageError("a remote is required");
  if (local === ":auto" || local === ":global") {
    usageError("':auto' and ':global' are no longer supported; use -l <dir> or omit -l");
  }
  if (options.file !== undefined && !options.file.endsWith(".repo")) {
    usageError(`manifest file '${options.file}' must end in .repo`);
  }

  const defaultName = remoteName(loadRemote(remote, session));
  if (defaultName === "" || defaultName === "." || defaultName === "..") {
    usageError(`cannot derive a manifest file from '${remote}'`);
  }
  const file = options.file ?? `./${defaultName}.repo`;

  if (isFile(file) && readRepo(file, session).remote !== remote) {
    die(`${file} already describes a different reference; pick another file with -m`);
  }

  // -l is the checkout directory itself. No -l means the shared cache.
  const checkout = local === "" ? "" : resolve(baseDir, expandPath(local, session.env));
  const manifestDir = resolve(baseDir, dirname(file));
  const recorded = checkout === "" ? "" : manifestPath(checkout, manifestDir, session);

  if (options.apply !== false) {
    applyRepo(remote, checkout, update, symlinks, session, baseDir);
  }
  writeRepo(file, remote, recorded, update, symlinks, session);
  return { file, remote, local: recorded, symlinks };
}
