# Contributing to Compactor

Thank you for looking at Compactor. A bug report, a fixed typo or a new feature all help people who are out of disk space.

This guide covers what you need to get a change merged.

---

## Table of contents

- [Code of conduct](#code-of-conduct)
- [Ways to contribute](#ways-to-contribute)
- [Getting started](#getting-started)
- [Commit messages](#commit-messages)
- [Checks](#checks)
- [Test data and deleting](#test-data-and-deleting)
- [AI-assisted contributions](#ai-assisted-contributions)
- [Pull request process](#pull-request-process)
- [Reporting bugs](#reporting-bugs)
- [Suggesting features](#suggesting-features)

---

## Code of conduct

Be kind, patient and constructive. The full text lives in [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). Report violations to [hello@coderscantina.com](mailto:hello@coderscantina.com).

---

## Ways to contribute

- **Report a bug.** A clear report with steps to reproduce saves a lot of guessing.
- **Improve the docs.** If something in the briefing or a milestone is unclear, fix it.
- **Review pull requests.** Fresh eyes on a change help.
- **Add a reclaimable rule.** Folders that a tool can rebuild or download again, and that are worth a tag, are a good first contribution. See the [rules contract](docs/contracts/rules.md) for what qualifies.
- **Write code.** Bug fixes, tests and features are welcome. For a feature, open an issue first so we can agree on scope.

---

## Getting started

### 1. Fork and clone

```bash
git clone https://github.com/<your-username>/compactor.git
cd compactor
```

### 2. Read the plan

Read [docs/README.md](docs/README.md) and the [technical briefing](docs/technical-briefing.md) it links to. The briefing owns scope, and the [milestone index](docs/milestones/README.md) owns the order of work. A change that goes against either needs an issue first.

The [helper protocol](docs/contracts/helper-protocol.md) is a closed list. A change that adds a request to the root helper or loosens one of its checks needs an issue and the maintainer's agreement before any code.

### 3. Build

The Cargo workspace lands with milestone 01, so there is nothing to build yet. Until then, contributions are to the docs. Once the workspace exists, this section will list the toolchain and the build command.

### 4. Create a branch

Use a short, descriptive name with one of these prefixes: `feat/`, `fix/`, `docs/`, `refactor/`, `test/`, `chore/`.

```bash
git checkout -b fix/hard-links-counted-twice
git checkout -b feat/bun-cache-rule
```

### 5. Make your change, then open a pull request

Keep one logical change in each pull request.

---

## Commit messages

We use **[Gitmoji](https://gitmoji.dev/)** for every commit. The git log then reads as a list of what changed.

### Format

```
<emoji> <short description in lowercase, imperative present tense>

[optional body]
```

### Rules

- Start every commit with exactly one gitmoji.
- Write the subject in plain lowercase, for example `✨ count hard-linked files once per scan`.
- Use the imperative, present tense: "add" not "added".
- Keep the subject line under **72 characters**.
- Separate the subject from the body with a blank line.

### Common emojis

| Emoji | Use for                  |
| ----- | ------------------------ |
| ✨    | New feature              |
| 🐛    | Bug fix                  |
| 📝    | Documentation            |
| ♻️    | Refactoring              |
| ⚡️    | Performance improvement  |
| ✅    | Adding tests             |
| 🏗️    | Architectural change     |
| 🔧    | Config and tooling       |
| 👷    | CI                       |
| 🗑️    | Removing code or files   |
| 🔥    | Removing dead code       |
| 💄    | UI and style changes     |
| 🔒️    | Security                 |
| 🎉    | Starting a project       |

Full reference: [gitmoji.dev](https://gitmoji.dev/)

### Example

```
✨ add the bun cache to the built-in rules

Matches ~/.bun/install/cache. Deleting it loses nothing bun can't download again.
```

Commits that do not follow this format get a request to revise before merge.

---

## Checks

Milestone 01 adds the workspace and the check commands, and [AGENTS.md](AGENTS.md) lists them once they exist. Run the ones for the paths you changed before you push. CI runs the same checks.

Until the code exists, check your docs changes by hand: plain words, sentence case headings, straight quotes, no em dashes, and links that point to files that exist.

---

## Test data and deleting

Compactor deletes files, so its tests must never touch yours.

- Tests that remove, trash or apply a basket run on generated trees in a temp directory, nothing else.
- Never commit a listing of a real disk, a real file name from your machine or a scan of your home folder.
- Scanning real folders to look at the result is fine, because a scan only reads.
- Never install or register the root helper on a machine you care about from a test. Registering it asks for an admin password.

If a test needs a new kind of tree, extend the generator instead of adding files.

---

## AI-assisted contributions

We welcome AI-assisted contributions. Claude, Copilot, Cursor and similar tools are fine to use, as long as you say so.

### What we ask

**1. Disclose AI usage in your pull request.**

If an AI tool meaningfully shaped your change, say so in one line:

```
> AI assistance: Used Claude to draft the rule matcher, then reviewed and adjusted manually.
```

Autocomplete and minor one-liners do not need a disclosure. If you would credit a human pair programmer, credit the AI.

**2. Understand what you submit.**

You are responsible for the code in your pull request. Before you open it, make sure you can explain what the code does, why it is correct and how you tested it. This matters most for code that deletes.

**3. Do not submit AI output unreviewed.**

AI code often looks right and still has subtle bugs, security holes or style problems. Run the checks and read the diff.

**4. No invented dependencies.**

Check that every crate, function and API in AI-written code exists at the version we pin. Phantom imports are a common failure.

---

## Pull request process

1. **Open a draft early** if you want feedback before the work is done.
2. **Fill in the pull request template.** Describe why the change exists, not only what the diff does.
3. **Link the issue** with `Closes #123` or `Relates to #456`.
4. **Keep pull requests focused.** One logical change is easier to review and easier to revert.
5. **Respond to review comments.**
6. **Squash noise commits** such as "fix typo" before merge.

A pull request is ready to merge when:

- All CI checks pass.
- A maintainer has approved it.
- Conversations are resolved.

---

## Reporting bugs

Open a [bug report](https://github.com/coderscantina/compactor/issues/new/choose). Include:

- The Compactor version, or the commit SHA if you built from source
- Your macOS version and Mac model
- What you scanned: the file system, internal or external, roughly how many files
- Steps to reproduce, as specific as you can make them
- What you expected and what happened
- Logs or screenshots if they help, with private file names and paths hidden

Report vulnerabilities privately, as described in the [security policy](SECURITY.md).

---

## Suggesting features

Open a [feature request](https://github.com/coderscantina/compactor/issues/new/choose). A good request explains:

- The problem you want to solve, not only the solution you have in mind
- Who benefits and how
- How it fits the [technical briefing](docs/technical-briefing.md), which lists what is out of scope for the first release
- Whether you would help build it

Check the existing issues first to avoid duplicates.

---

## Questions

If you are unsure about scope, approach or conventions, ask before you write code. Open an issue and we will answer it there. We would rather answer a question early than ask for a rewrite.

---

<div align="center">
  <p>Maintained by <a href="https://github.com/badmike">badmike</a></p>
</div>
