# Contributing to flowctl

This file is short on purpose. The full contributor guidelines live in one place, in
[the FlowSorcery community guidelines](https://flowsorcery.com/catalog/contribute).

## Where to ask

- A question, or something to show: the FlowSorcery Discord, in `#help` or `#showcase`.
- A bug or an idea: an issue in this repository.

## Before you open a pull request

1. Open an issue first for a larger change, so the approach is agreed.
2. Write the commit message as `[type]: [brief description]`, with `feat`, `fix`, `docs` or `chore` as the type.
3. Run the repository's checks, `cargo test`, and say that they passed.
4. Keep the command's help, the manpage and `USER_GUIDE.md` in step with a change to a command.
5. Keep to the `fls-` names: `fls-` for repositories, crates and skills, and `fls_` and `FLS_` for identifiers. Take a name from what the repository already uses.

Sign off each commit with `git commit -s`. Your sign-off is the Developer Certificate of
Origin. There is no contributor licence agreement.

This project follows the Contributor Covenant 2.1. See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
