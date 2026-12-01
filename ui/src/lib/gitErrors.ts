// Recognises the git errors people run into all the time and turns them into
// something a dialog can explain and offer a fix for. The backend runs git with
// LC_ALL=C, so the messages are always the English ones matched here.

export type GitProblemKind =
  /** Local (or untracked) files are in the way of a merge / checkout / pull. */
  | "local-changes"
  /** The merge stopped with conflicts. */
  | "conflict"
  /** A merge is still unfinished, so git refuses to start something else. */
  | "unmerged"
  /** Push refused: the remote has commits this branch does not. */
  | "push-rejected"
  /** Pull does not know whether to merge or rebase. */
  | "divergent"
  /** Another git process holds the index lock. */
  | "locked"
  /** The server did not accept the credentials. */
  | "auth";

export interface GitProblem {
  kind: GitProblemKind;
  title: string;
  explanation: string;
  /** Files the error names, as repository-relative paths. */
  files: string[];
  /** Of `files`, the ones git called untracked. */
  untracked: string[];
  /** The git command that failed ("pull", "switch", …), if known. */
  command: string | null;
  /** The full error, for the details section. */
  raw: string;
}

/** `git pull --no-edit` failed: … → "pull" and the message. */
function split(text: string): { command: string | null; message: string } {
  const m = /^`git ([^`]*)` failed: ([\s\S]*)$/.exec(text.trim());
  if (!m) return { command: null, message: text.trim() };
  const words = m[1].split(/\s+/).filter((w) => !w.startsWith("-"));
  return { command: words[0] ?? null, message: m[2] };
}

/** The indented file list that follows a line matching `header`. */
function listAfter(lines: string[], header: RegExp): string[] {
  const files: string[] = [];
  for (let i = 0; i < lines.length; i++) {
    if (!header.test(lines[i])) continue;
    for (let j = i + 1; j < lines.length && /^\s+\S/.test(lines[j]); j++) files.push(unquote(lines[j].trim()));
  }
  return files;
}

/** git quotes names with unusual characters ("a b.txt" with quotepath=off). */
function unquote(path: string): string {
  return path.length > 1 && path.startsWith('"') && path.endsWith('"')
    ? path.slice(1, -1).replace(/\\(["\\])/g, "$1")
    : path;
}

const unique = (xs: string[]) => [...new Set(xs)];

const VERB: Record<string, string> = {
  pull: "Pull",
  push: "Push",
  fetch: "Fetch",
  merge: "Merge",
  switch: "Switch branch",
  checkout: "Checkout",
  rebase: "Rebase",
  "cherry-pick": "Cherry-pick",
  revert: "Revert",
  commit: "Commit",
  stash: "Stash",
};

/** What git was doing, for titles: "merge", "checkout", … */
function doing(command: string | null): string {
  return command === "switch" || command === "checkout" ? "switching branches" : command ? `the ${command}` : "this";
}

export function parseGitError(text: string): GitProblem | null {
  const { command, message } = split(text);
  const lines = message.split(/\r?\n/);
  const base = { command, raw: message, untracked: [] as string[] };
  const verb = command ? VERB[command] ?? `git ${command}` : "Git";

  const local = listAfter(lines, /Your local changes to the following files would be overwritten by/);
  const untracked = listAfter(lines, /untracked working tree files would be (overwritten|removed) by/);
  if (local.length || untracked.length) {
    const n = local.length + untracked.length;
    return {
      ...base,
      kind: "local-changes",
      title: `${verb} stopped: ${n === 1 ? "a file" : `${n} files`} would be overwritten`,
      explanation:
        `Git did not start ${doing(command)} because it would replace ` +
        (local.length && untracked.length
          ? "changes you have not committed and new files that are not tracked yet."
          : local.length
            ? "changes you have not committed yet."
            : "new files that are not tracked by git yet.") +
        " Put them aside (stash) and try again – they are brought back afterwards – or commit them first.",
      files: unique([...local, ...untracked]),
      untracked: unique(untracked),
    };
  }

  const conflicts = unique(
    lines.flatMap((l) => {
      const m =
        /^CONFLICT \([^)]*\): Merge conflict in (.+)$/.exec(l) ??
        /^CONFLICT \([^)]*\): (.+?) deleted in /.exec(l) ??
        /^CONFLICT \([^)]*\): .*? (?:added|renamed) in .*?: (.+)$/.exec(l) ??
        /^CONFLICT \([^)]*\): (.+?)(?: (?:added|deleted|renamed|modified) |$)/.exec(l);
      return m ? [unquote(m[1].trim())] : [];
    }),
  );
  if (conflicts.length || /Automatic merge failed|could not apply|Resolve all conflicts manually/.test(message)) {
    return {
      ...base,
      kind: "conflict",
      title: conflicts.length === 1 ? "Merge conflict in 1 file" : conflicts.length ? `Merge conflicts in ${conflicts.length} files` : "Merge conflicts",
      explanation:
        "The same lines were changed on both sides, so git could not combine them on its own. " +
        "Open each file, pick what to keep, then stage it and commit. Or abort to go back to where you were.",
      files: conflicts,
    };
  }

  if (
    /you need to resolve your current index first|because you have unmerged files|You have not concluded your (merge|cherry-pick|revert)|Exiting because of an unresolved conflict/.test(
      message,
    )
  ) {
    return {
      ...base,
      kind: "unmerged",
      title: `${verb} not possible: a merge is unfinished`,
      explanation:
        "There are still unresolved conflicts from an earlier merge. Resolve them and commit, or abort that merge first.",
      files: [],
    };
  }

  if (/\[rejected\]|\(fetch first\)|non-fast-forward|Updates were rejected because/.test(message)) {
    return {
      ...base,
      kind: "push-rejected",
      title: "Push rejected: the remote has newer commits",
      explanation:
        "Someone pushed to this branch since you last pulled. Pull their commits first, then push again.",
      files: [],
    };
  }

  if (/divergent branches|Not possible to fast-forward/.test(message)) {
    return {
      ...base,
      kind: "divergent",
      title: "Pull needs a decision: merge or rebase?",
      explanation:
        "Your branch and the remote both have new commits. Merge combines them with a merge commit; " +
        "rebase puts your commits on top of the remote ones for a straight history.",
      files: [],
    };
  }

  if (/index\.lock'?: File exists|Unable to create '.*\.lock'/.test(message)) {
    return {
      ...base,
      kind: "locked",
      title: "The repository is busy",
      explanation:
        "Another git program (an editor, a terminal, a background task) is working in this repository. " +
        "Wait until it is done, then try again. If nothing else is running, a crashed git may have left " +
        ".git/index.lock behind – delete that file.",
      files: [],
    };
  }

  if (
    /Authentication failed|could not read (Username|Password)|Permission denied \(publickey|terminal prompts disabled|returned error: 40[13]|HTTP Basic: Access denied|Invalid username or password/.test(
      message,
    )
  ) {
    return {
      ...base,
      kind: "auth",
      title: `${verb} failed: sign-in was not accepted`,
      explanation:
        "The server rejected the account or key used for this project. Check the account in Settings → Accounts, " +
        "or that your token has not expired.",
      files: [],
    };
  }

  return null;
}
